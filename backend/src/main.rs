//! The om backend program.
//!
//! - `om-backend` serves requests. Needs `OM_LISTEN`, `OM_DATABASE_URL`
//!   (connecting as the application role, `om_app`) and the file store:
//!   `OM_BLOB_ENDPOINT`, `OM_BLOB_REGION`, `OM_BLOB_BUCKET`, `OM_BLOB_KEY_ID`
//!   and `OM_BLOB_KEY`.
//! - `om-backend migrate` brings the database schema up to date.
//! - `om-backend enrol` creates the secret for the owner's authenticator app
//!   and shows it once.
//!
//! - `om-backend openapi` prints the description of the API, which is kept
//!   in `docs/api/openapi.json`. Needs no settings.
//! - `om-backend api-page` prints the same description as a page to read in
//!   a browser, kept in `docs/api/index.html`. Needs no settings.
//!
//! - `om-backend app-password` lets the application role sign in to the
//!   database with the password in `OM_APP_PASSWORD`. The deploy runs it
//!   after `migrate`.
//!
//! Serving also takes `OM_WHISPER_MODEL`, the path of a Whisper model file.
//! With it, waiting recordings are transcribed in the background; without
//! it the server says so when it starts and recordings stay waiting.
//!
//! Serving also takes `ANTHROPIC_API_KEY`, a key for the Claude API. With
//! it, waiting pictures are read in the background by the model named in
//! `OM_READER_MODEL` (`claude-opus-5-6` if unset); without it the server
//! says so when it starts and pictures stay waiting.
//!
//! - `om-backend read-again` asks for every picture to be read again, by
//!   whichever reader the server has when it gets to them.
//!
//! `migrate`, `enrol` and `app-password` need `OM_DATABASE_URL` connecting as
//! the database owner; the application role is not allowed to do any of them.

use std::{error::Error, sync::Arc, time::Duration};

use om_backend::{
    auth,
    blobs::{BlobStore, S3BlobStore, S3Settings},
    claude::Claude,
    db, reading, transcription,
    whisper::Whisper,
};
use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    match std::env::args().nth(1).as_deref() {
        None => serve().await,
        Some("migrate") => migrate().await,
        Some("enrol") => enrol().await,
        Some("app-password") => app_password().await,
        Some("read-again") => read_again().await,
        Some("openapi") => {
            print!("{}", om_backend::openapi());
            Ok(())
        }
        Some("api-page") => {
            print!("{}", om_backend::api_page());
            Ok(())
        }
        Some(other) => Err(format!("unknown command: {other}").into()),
    }
}

/// A required setting, read from the environment.
fn setting(name: &str, meaning: &str) -> Result<String, Box<dyn Error>> {
    match std::env::var(name) {
        Ok(value) => Ok(value),
        Err(_) => Err(format!("set {name} to {meaning}").into()),
    }
}

async fn database() -> Result<sqlx::PgPool, Box<dyn Error>> {
    let url = setting("OM_DATABASE_URL", "the address of the database")?;
    Ok(db::connect(&url).await?)
}

/// The file store, from its five settings.
fn blob_store() -> Result<S3BlobStore, Box<dyn Error>> {
    let settings = S3Settings {
        endpoint: setting(
            "OM_BLOB_ENDPOINT",
            "the address of the S3-compatible file store",
        )?,
        region: setting("OM_BLOB_REGION", "the file store's region")?,
        bucket: setting("OM_BLOB_BUCKET", "the name of the bucket for files")?,
        key_id: setting("OM_BLOB_KEY_ID", "the id of the file store's access key")?,
        key: setting("OM_BLOB_KEY", "the file store's access key")?,
    };
    Ok(S3BlobStore::new(settings)?)
}

/// How many processor threads a transcription may use: all of the server's.
const WHISPER_THREADS: i32 = 2;

/// The model that reads pictures unless `OM_READER_MODEL` names another.
const READER_MODEL: &str = "claude-opus-5-6";

/// How often a worker looks for something to do when idle.
const LOOK_FOR_WORK_EVERY: Duration = Duration::from_secs(2);

async fn serve() -> Result<(), Box<dyn Error>> {
    // The address to listen on, for example `127.0.0.1:8080`. Required, so the
    // program never opens a port nobody asked for.
    let address = setting("OM_LISTEN", "the address to listen on")?;
    let blobs: Arc<dyn BlobStore> = Arc::new(blob_store()?);
    let db = database().await?;
    // Loaded before listening: a server that cannot transcribe when it was
    // asked to should not start at all.
    let whisper = match std::env::var("OM_WHISPER_MODEL") {
        Ok(path) => match Whisper::load(&path, WHISPER_THREADS) {
            Ok(whisper) => Some(whisper),
            Err(failure) => {
                return Err(format!("the model at {path} cannot be loaded: {failure}").into());
            }
        },
        Err(_) => None,
    };
    let listener = TcpListener::bind(&address).await?;
    // Printed so whoever started the process (a person, the deploy, a test)
    // learns the real port when the configured one was 0 ("any free port").
    println!("listening on {}", listener.local_addr()?);

    // The workers, beside the server: each is a way to stop it and the task.
    let mut workers = Vec::new();
    match whisper {
        Some(whisper) => {
            println!(
                "transcribing with {}",
                transcription::Transcriber::model(&whisper)
            );
            let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
            let task = tokio::spawn(transcription::run(
                db.clone(),
                blobs.clone(),
                Arc::new(whisper),
                LOOK_FOR_WORK_EVERY,
                async move {
                    // Either a message or the sender going away means stop.
                    let _ = stopped.await;
                },
            ));
            workers.push((stop, task));
        }
        None => println!("transcription is off: OM_WHISPER_MODEL is not set"),
    }
    // An empty key is no key: a settings file can hold the name alone.
    match std::env::var("ANTHROPIC_API_KEY").map(|key| !key.is_empty()) {
        Ok(true) => {
            let model = std::env::var("OM_READER_MODEL").unwrap_or(READER_MODEL.to_string());
            println!("reading pictures with {model}");
            let reader = Claude::new(anthropic::Client::from_env()?, model);
            let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
            let task = tokio::spawn(reading::run(
                db.clone(),
                blobs.clone(),
                Arc::new(reader),
                LOOK_FOR_WORK_EVERY,
                async move {
                    let _ = stopped.await;
                },
            ));
            workers.push((stop, task));
        }
        _ => println!("reading pictures is off: ANTHROPIC_API_KEY is not set"),
    }

    // Registered before serving, so a signal that arrives early is not lost.
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;

    om_backend::serve(listener, db, blobs, async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
    })
    .await?;

    // Work in progress is abandoned; the next start picks its job up again
    // (ADR 0025).
    for (stop, task) in workers {
        drop(stop);
        task.await?;
    }
    Ok(())
}

async fn migrate() -> Result<(), Box<dyn Error>> {
    db::migrate(&database().await?).await?;
    println!("the database is up to date");
    Ok(())
}

async fn app_password() -> Result<(), Box<dyn Error>> {
    let password = setting(
        "OM_APP_PASSWORD",
        "the password the application role signs in with",
    )?;
    // Turned into its text so the reason is printed in words.
    if let Err(error) = db::set_app_password(&database().await?, &password).await {
        return Err(error.to_string().into());
    }
    println!("the application role can sign in");
    Ok(())
}

async fn read_again() -> Result<(), Box<dyn Error>> {
    let asked = reading::read_all_again(&database().await?).await?;
    println!("{asked} pictures will be read again");
    Ok(())
}

async fn enrol() -> Result<(), Box<dyn Error>> {
    let enrolment = auth::enrol(&database().await?).await?;
    println!("Scan this with your authenticator app:\n");
    println!("{}", enrolment.qr());
    println!("Or type the secret in by hand: {}", enrolment.secret);
    println!("The same, as an address: {}", enrolment.url);
    println!("\nThis is shown only once. Any earlier secret has stopped working.");
    Ok(())
}
