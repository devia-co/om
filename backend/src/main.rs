//! The om backend program.
//!
//! - `om-backend` serves requests. Needs `OM_LISTEN` and `OM_DATABASE_URL`
//!   (connecting as the application role, `om_app`).
//! - `om-backend migrate` brings the database schema up to date.
//! - `om-backend enrol` creates the secret for the owner's authenticator app
//!   and shows it once.
//!
//! `migrate` and `enrol` need `OM_DATABASE_URL` connecting as the database
//! owner; the application role is not allowed to do either.

use std::error::Error;

use om_backend::{auth, db};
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

async fn serve() -> Result<(), Box<dyn Error>> {
    // The address to listen on, for example `127.0.0.1:8080`. Required, so the
    // program never opens a port nobody asked for.
    let address = setting("OM_LISTEN", "the address to listen on")?;
    let db = database().await?;
    let listener = TcpListener::bind(&address).await?;
    // Printed so whoever started the process (a person, the deploy, a test)
    // learns the real port when the configured one was 0 ("any free port").
    println!("listening on {}", listener.local_addr()?);

    // Registered before serving, so a signal that arrives early is not lost.
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;

    om_backend::serve(listener, db, async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
    })
    .await?;
    Ok(())
}

async fn migrate() -> Result<(), Box<dyn Error>> {
    db::migrate(&database().await?).await?;
    println!("the database is up to date");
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
