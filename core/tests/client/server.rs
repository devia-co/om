//! The core's client against the real server program, with a real database
//! and a real file store. This is the check that a client and the server
//! understand each other, which no test could make while clients were
//! tested against a stand-in (ADRs 0028 and 0039).

#[path = "../../../backend/tests/common/mod.rs"]
mod common;

use std::future::pending;

pub use common::ONE_SECOND;
use common::{Database, Storage};
use om_backend::auth;
use om_core::{
    api::{Client, Error, hash},
    entry::NewEntry,
};
use time::OffsetDateTime;
use tokio::net::TcpListener;
use totp_rs::Totp;

/// The real server, listening on this machine, with one person enrolled.
pub struct Running {
    // Kept so that the database and the file store live as long as the test.
    _database: Database,
    _storage: Storage,
    pub client: Client,
    pub address: String,
    enrolment_url: String,
}

impl Running {
    pub async fn start() -> Running {
        let database = Database::start().await;
        let storage = Storage::start().await;
        let enrolment = auth::enrol(&database.owner).await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(om_backend::serve(
            listener,
            database.app.clone(),
            storage.store(),
            pending(),
        ));
        Running {
            _database: database,
            _storage: storage,
            // With a slash at the end, as a person might type it.
            client: Client::new(format!("http://{address}/")),
            address: format!("http://{address}"),
            enrolment_url: enrolment.url,
        }
    }

    /// What the authenticator app shows right now.
    pub fn code(&self) -> String {
        Totp::from_url(&self.enrolment_url)
            .unwrap()
            .generate(OffsetDateTime::now_utc().unix_timestamp() as u64)
            .to_string()
    }

    /// Six digits that are not the right ones.
    pub fn wrong_code(&self) -> String {
        let right = self.code();
        if right == "000000" {
            "111111"
        } else {
            "000000"
        }
        .to_string()
    }
}

pub fn id(number: u32) -> String {
    format!("019b0000-0000-7000-8000-{number:012}")
}

/// 29 December 2026 at 15:00:00.25 UTC.
pub const THEN: i64 = 1798556400250;

pub fn new(number: u32, kind: &str) -> NewEntry {
    NewEntry {
        id: id(number),
        kind: kind.to_string(),
        occurred_at: THEN,
        blob_hash: None,
        body: None,
        parent_id: None,
        link: None,
        span: None,
    }
}

fn refused(status: u16, reason: &str) -> Error {
    Error::Refused {
        status,
        reason: reason.to_string(),
    }
}

#[tokio::test]
async fn a_person_signs_in_keeps_a_log_and_signs_out() {
    let server = Running::start().await;
    let client = &server.client;

    // Signing in.
    assert_eq!(
        client.sign_in(server.wrong_code()).await,
        Err(Error::WrongCode)
    );
    let token = client.sign_in(server.code()).await.unwrap();
    assert_eq!(
        client.entries("not a session".into(), None, None).await,
        Err(Error::NotSignedIn)
    );
    assert_eq!(
        client
            .entries(token.clone(), None, None)
            .await
            .unwrap()
            .entries,
        []
    );

    // A recording, stored twice and entered twice: one file, one entry.
    let recording = client
        .store(ONE_SECOND.to_vec(), "audio/flac".into(), token.clone())
        .await
        .unwrap();
    assert_eq!(recording, hash(ONE_SECOND));
    assert_eq!(
        client
            .store(ONE_SECOND.to_vec(), "audio/flac".into(), token.clone())
            .await,
        Ok(recording.clone())
    );
    let voice = NewEntry {
        blob_hash: Some(recording.clone()),
        ..new(1, "voice")
    };
    let spoken = client
        .create_entry(voice.clone(), token.clone())
        .await
        .unwrap();
    assert_eq!(
        client.create_entry(voice.clone(), token.clone()).await,
        Ok(spoken.clone())
    );
    assert_eq!(spoken.id, id(1));
    assert_eq!(spoken.kind, "voice");
    assert_eq!(spoken.occurred_at, THEN);
    let now = (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64;
    assert!((now - 60_000..=now).contains(&spoken.recorded_at));
    assert_eq!(spoken.transcription.as_deref(), Some("waiting"));
    assert_eq!(spoken.transcript, None);
    let file = spoken.blob.clone().unwrap();
    assert_eq!(
        (file.hash.as_str(), file.mime.as_str(), file.bytes),
        (recording.as_str(), "audio/flac", ONE_SECOND.len() as i64)
    );
    assert!(
        file.duration_ms
            .is_some_and(|length| (900..=1100).contains(&length))
    );
    assert_eq!(
        client.blob(recording.clone(), token.clone()).await.unwrap(),
        ONE_SECOND
    );

    // A picture with typed text, and a typed note about it.
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), b"a screenshot"].concat();
    let picture = client
        .store(png.clone(), "image/png".into(), token.clone())
        .await
        .unwrap();
    let shown = client
        .create_entry(
            NewEntry {
                blob_hash: Some(picture.clone()),
                body: Some("Quadro da reunião".to_string()),
                ..new(2, "image")
            },
            token.clone(),
        )
        .await
        .unwrap();
    assert_eq!(shown.body.as_deref(), Some("Quadro da reunião"));
    assert_eq!(
        shown.blob.as_ref().map(|blob| blob.mime.as_str()),
        Some("image/png")
    );
    assert_eq!(shown.transcription, None);
    // A picture waits to be read, as a recording waits to be transcribed.
    assert_eq!(shown.reading.as_deref(), Some("waiting"));
    assert_eq!(shown.description, None);
    assert_eq!(spoken.reading, None);
    let note = client
        .create_entry(
            NewEntry {
                body: Some("The error shows after login.".to_string()),
                parent_id: Some(id(2)),
                ..new(3, "text")
            },
            token.clone(),
        )
        .await
        .unwrap();
    assert_eq!(note.parent_id, Some(id(2)));
    assert_eq!(note.blob, None);

    // The timeline, whole and searched. All three happened at the same
    // moment, so the newest id comes first.
    let timeline = client.entries(token.clone(), None, None).await.unwrap();
    assert_eq!(
        timeline.entries,
        [note.clone(), shown.clone(), spoken.clone()]
    );
    assert_eq!(timeline.next, None);
    let found = client
        .entries(token.clone(), None, Some("reuniao".into()))
        .await
        .unwrap();
    assert_eq!(found.entries, [shown]);
    // Only spaces is no search.
    let all = client
        .entries(token.clone(), None, Some("  ".into()))
        .await
        .unwrap();
    assert_eq!(all.entries.len(), 3);

    // What the server refuses, and why.
    assert_eq!(
        client
            .store(png.clone(), "audio/flac".into(), token.clone())
            .await,
        Err(refused(422, "not_flac"))
    );
    assert_eq!(
        client.store(png, "image/gif".into(), token.clone()).await,
        Err(refused(415, "unsupported_type"))
    );
    assert_eq!(
        client
            .create_entry(
                NewEntry {
                    body: Some("x".to_string()),
                    ..new(1, "text")
                },
                token.clone()
            )
            .await,
        Err(refused(409, "id_taken"))
    );
    assert_eq!(
        client.create_entry(new(4, "voice"), token.clone()).await,
        Err(refused(422, "unknown_blob"))
    );
    assert_eq!(
        client.blob("0".repeat(64), token.clone()).await,
        Err(refused(404, "not_found"))
    );

    // Signing out ends the session for good.
    assert_eq!(client.sign_out(token.clone()).await, Ok(()));
    assert_eq!(
        client.entries(token.clone(), None, None).await,
        Err(Error::NotSignedIn)
    );
    assert_eq!(
        client.sign_out(token.clone()).await,
        Err(Error::NotSignedIn)
    );
    assert_eq!(
        client
            .store(ONE_SECOND.to_vec(), "audio/flac".into(), token.clone())
            .await,
        Err(Error::NotSignedIn)
    );
    assert_eq!(
        client.blob(recording.clone(), token.clone()).await,
        Err(Error::NotSignedIn)
    );
    assert_eq!(
        client.create_entry(voice.clone(), token.clone()).await,
        Err(Error::NotSignedIn)
    );
}

#[tokio::test]
async fn wrong_codes_close_sign_in_for_a_minute() {
    let server = Running::start().await;
    let wrong = server.wrong_code();

    let mut last = Ok(String::new());
    for _ in 0..4 {
        last = server.client.sign_in(wrong.clone()).await;
        if last != Err(Error::WrongCode) {
            break;
        }
    }

    let Err(Error::Locked {
        retry_after_seconds,
    }) = last
    else {
        panic!("sign-in is closed, but: {last:?}");
    };
    assert!(
        (30..=60).contains(&retry_after_seconds),
        "{retry_after_seconds}"
    );
    // Closed even to the right code.
    assert!(matches!(
        server.client.sign_in(server.code()).await,
        Err(Error::Locked { .. })
    ));
}
