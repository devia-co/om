//! Storing recordings and building the timeline, over the HTTP routes, with a
//! real Postgres and a real S3-compatible file store.

mod common;

use std::sync::Arc;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::*;
use http_body_util::BodyExt;
use om_backend::{MAX_BLOB_BYTES, auth, blobs::BlobStore};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use time::OffsetDateTime;
use totp_rs::Totp;
use tower::ServiceExt;

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A different valid recording each time: the fixture with `tag` appended.
/// Decoders ignore what follows the audio, and the hash changes.
fn recording(tag: &str) -> Vec<u8> {
    [ONE_SECOND, tag.as_bytes()].concat()
}

struct Reply {
    status: StatusCode,
    content_type: Option<String>,
    bytes: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).expect("a JSON reply")
    }
}

/// The owner, signed in, talking to a server with working stores.
struct Client {
    database: Database,
    storage: Storage,
    store: Arc<dyn BlobStore>,
    bearer: Option<String>,
}

impl Client {
    async fn signed_in() -> Client {
        let database = Database::start().await;
        let storage = Storage::start().await;
        let enrolment = auth::enrol(&database.owner).await.unwrap();
        let now = OffsetDateTime::now_utc();
        let code = Totp::from_url(&enrolment.url)
            .unwrap()
            .generate(now.unix_timestamp() as u64)
            .to_string();
        let auth::SignIn::SignedIn { token } =
            auth::sign_in(&database.app, now, &code).await.unwrap()
        else {
            panic!("the right code signs in");
        };
        let store = storage.store();
        Client {
            database,
            storage,
            store,
            bearer: Some(format!("Bearer {token}")),
        }
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        content_type: Option<&str>,
        body: Vec<u8>,
    ) -> Reply {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(bearer) = &self.bearer {
            request = request.header("Authorization", bearer);
        }
        if let Some(content_type) = content_type {
            request = request.header("Content-Type", content_type);
        }
        let response = om_backend::router(self.database.app.clone(), self.store.clone())
            .oneshot(request.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        assert_documented(method, path, response.status().as_u16());
        Reply {
            status: response.status(),
            content_type: response
                .headers()
                .get("Content-Type")
                .map(|value| value.to_str().unwrap().to_string()),
            bytes: response
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes()
                .to_vec(),
        }
    }

    async fn get(&self, path: &str) -> Reply {
        self.send("GET", path, None, Vec::new()).await
    }

    async fn upload(&self, file: &[u8]) -> Reply {
        let path = format!("/blobs/{}", sha256(file));
        self.send("PUT", &path, Some("audio/flac"), file.to_vec())
            .await
    }

    async fn create(&self, entry: Value) -> Reply {
        self.send(
            "POST",
            "/entries",
            Some("application/json"),
            entry.to_string().into_bytes(),
        )
        .await
    }

    /// Uploads a new recording and creates a voice entry for it at
    /// `occurred_at`. Returns the entry's id.
    async fn record(&self, number: u32, occurred_at: &str) -> String {
        let file = recording(&number.to_string());
        assert_eq!(self.upload(&file).await.status, StatusCode::CREATED);
        let id = format!("019b0000-0000-7000-8000-{number:012}");
        let reply = self
            .create(json!({ "id": id, "kind": "voice", "occurred_at": occurred_at, "blob_hash": sha256(&file) }))
            .await;
        assert_eq!(
            reply.status,
            StatusCode::CREATED,
            "{}",
            String::from_utf8_lossy(&reply.bytes)
        );
        id
    }

    /// The ids on one page of the timeline, and the cursor for the next.
    async fn page(&self, query: &str) -> (Vec<String>, Option<String>) {
        let reply = self.get(&format!("/entries{query}")).await;
        assert_eq!(reply.status, StatusCode::OK);
        let body = reply.json();
        let ids = body["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["id"].as_str().unwrap().to_string())
            .collect();
        (ids, body["next"].as_str().map(str::to_string))
    }
}

const ID: &str = "019b0000-0000-7000-8000-000000000001";

fn voice_entry(file: &[u8]) -> Value {
    json!({ "id": ID, "kind": "voice", "occurred_at": "2026-12-27T10:15:30.25Z", "blob_hash": sha256(file) })
}

#[tokio::test]
async fn a_recording_is_stored_becomes_an_entry_and_plays_back_unchanged() {
    let client = Client::signed_in().await;
    let hash = sha256(ONE_SECOND);

    let uploaded = client.upload(ONE_SECOND).await;
    let created = client.create(voice_entry(ONE_SECOND)).await;

    assert_eq!(uploaded.status, StatusCode::CREATED);
    assert_eq!(created.status, StatusCode::CREATED);
    // The timeline shows it, waiting to be transcribed.
    let timeline = client.get("/entries").await.json();
    assert_eq!(timeline["next"], Value::Null);
    let entries = timeline["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(
        *entry,
        created.json(),
        "creating returns what the timeline shows"
    );
    assert_eq!(entry["id"], ID);
    assert_eq!(entry["kind"], "voice");
    assert_eq!(entry["occurred_at"], "2026-12-27T10:15:30.25Z");
    assert_eq!(
        entry["blob"],
        json!({ "hash": hash, "mime": "audio/flac", "bytes": ONE_SECOND.len(), "duration_ms": 1000 })
    );
    assert_eq!(entry["transcript"], Value::Null);
    assert_eq!(entry["transcription"], "waiting");
    let recorded_at = entry["recorded_at"].as_str().unwrap();
    assert!(
        recorded_at.starts_with(&OffsetDateTime::now_utc().year().to_string()),
        "{recorded_at}"
    );
    // The audio comes back byte for byte.
    let audio = client.get(&format!("/blobs/{hash}")).await;
    assert_eq!(audio.status, StatusCode::OK);
    assert_eq!(audio.content_type.as_deref(), Some("audio/flac"));
    assert_eq!(audio.bytes, ONE_SECOND);
    // And it really is in the bucket, named by its hash.
    assert_eq!(client.storage.store().get(&hash).await.unwrap(), ONE_SECOND);
}

#[tokio::test]
async fn uploading_the_same_file_twice_stores_it_once() {
    let client = Client::signed_in().await;

    let first = client.upload(ONE_SECOND).await;
    let second = client.upload(ONE_SECOND).await;

    assert_eq!(first.status, StatusCode::CREATED);
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(count(&client.database.owner, "blobs").await, 1);
}

#[tokio::test]
async fn a_damaged_or_unsuitable_upload_is_refused_and_leaves_nothing() {
    let client = Client::signed_in().await;
    let hash = sha256(ONE_SECOND);
    let path = format!("/blobs/{hash}");
    let mut damaged = ONE_SECOND.to_vec();
    damaged[100] ^= 1;
    let text = b"this is not audio".to_vec();

    let cases = [
        (
            "damaged on the way",
            client.send("PUT", &path, Some("audio/flac"), damaged).await,
            422,
            "hash_mismatch",
        ),
        (
            "not FLAC",
            client
                .send(
                    "PUT",
                    &format!("/blobs/{}", sha256(&text)),
                    Some("audio/flac"),
                    text,
                )
                .await,
            422,
            "not_flac",
        ),
        (
            "another type",
            client
                .send("PUT", &path, Some("audio/mpeg"), ONE_SECOND.to_vec())
                .await,
            415,
            "unsupported_type",
        ),
        (
            "no type",
            client.send("PUT", &path, None, ONE_SECOND.to_vec()).await,
            415,
            "unsupported_type",
        ),
    ];

    for (case, reply, status, reason) in cases {
        assert_eq!(reply.status.as_u16(), status, "{case}");
        assert_eq!(reply.json(), json!({ "error": reason }), "{case}");
    }
    assert_eq!(count(&client.database.owner, "blobs").await, 0);
    assert!(
        client.storage.store().get(&hash).await.is_err(),
        "nothing reached the bucket"
    );
}

#[tokio::test]
async fn a_file_over_the_size_limit_is_refused() {
    let client = Client::signed_in().await;
    let mut huge = ONE_SECOND.to_vec();
    huge.resize(MAX_BLOB_BYTES + 1, 0);

    let reply = client.upload(&huge).await;

    assert_eq!(reply.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(count(&client.database.owner, "blobs").await, 0);
    assert_eq!(MAX_BLOB_BYTES, 64 * 1024 * 1024);
}

#[tokio::test]
async fn nothing_works_without_signing_in() {
    let mut client = Client::signed_in().await;
    client.record(1, "2026-12-27T10:00:00Z").await;
    let hash = sha256(&recording("1"));
    client.bearer = None;

    let replies = [
        client.upload(ONE_SECOND).await,
        client.get(&format!("/blobs/{hash}")).await,
        client.create(voice_entry(&recording("1"))).await,
        client.get("/entries").await,
        client.get("/scopes").await,
        client
            .send("POST", &format!("/entries/{ID}/reading"), None, Vec::new())
            .await,
    ];

    for reply in replies {
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        assert_eq!(reply.json(), json!({ "error": "not_signed_in" }));
    }
    assert_eq!(count(&client.database.owner, "blobs").await, 1);
    assert_eq!(count(&client.database.owner, "entries").await, 1);
}

#[tokio::test]
async fn sending_the_same_entry_again_changes_nothing() {
    let client = Client::signed_in().await;
    client.upload(ONE_SECOND).await;

    let first = client.create(voice_entry(ONE_SECOND)).await;
    let again = client.create(voice_entry(ONE_SECOND)).await;

    assert_eq!(first.status, StatusCode::CREATED);
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json(), first.json());
    assert_eq!(count(&client.database.owner, "entries").await, 1);
    assert_eq!(count(&client.database.owner, "jobs").await, 1);
}

#[tokio::test]
async fn an_id_cannot_be_reused_for_a_different_entry() {
    let client = Client::signed_in().await;
    client.upload(ONE_SECOND).await;
    client.upload(&recording("other")).await;
    let original = client.create(voice_entry(ONE_SECOND)).await.json();

    let mut another_time = voice_entry(ONE_SECOND);
    another_time["occurred_at"] = json!("2026-12-27T10:15:31Z");
    let another_file = voice_entry(&recording("other"));

    for different in [another_time, another_file] {
        let reply = client.create(different).await;
        assert_eq!(reply.status, StatusCode::CONFLICT);
        assert_eq!(reply.json(), json!({ "error": "id_taken" }));
    }
    assert_eq!(
        client.get("/entries").await.json()["entries"],
        json!([original])
    );
    assert_eq!(count(&client.database.owner, "jobs").await, 1);
}

#[tokio::test]
async fn an_entry_that_makes_no_sense_is_refused() {
    let client = Client::signed_in().await;
    client.upload(ONE_SECOND).await;

    let never_stored = client.create(voice_entry(b"never uploaded")).await;
    assert_eq!(never_stored.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(never_stored.json(), json!({ "error": "unknown_blob" }));

    let mut other_kind = voice_entry(ONE_SECOND);
    other_kind["kind"] = json!("drawing");
    let other_kind = client.create(other_kind).await;
    assert_eq!(other_kind.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(other_kind.json(), json!({ "error": "unsupported_kind" }));

    for (field, value) in [
        ("id", json!("not-an-id")),
        ("occurred_at", json!("yesterday")),
        ("occurred_at", json!("2026-12-27 10:15:30")),
        ("blob_hash", Value::Null),
    ] {
        let mut malformed = voice_entry(ONE_SECOND);
        malformed[field] = value.clone();
        let reply = client.create(malformed).await;
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{field} = {value}"
        );
    }
    assert_eq!(count(&client.database.owner, "entries").await, 0);
    assert_eq!(count(&client.database.owner, "jobs").await, 0);
}

#[tokio::test]
async fn the_timeline_is_ordered_by_when_things_happened_not_when_they_arrived() {
    let client = Client::signed_in().await;
    let noon = client.record(1, "2026-12-27T12:00:00Z").await;
    let morning = client.record(2, "2026-12-27T08:00:00Z").await;
    let evening = client.record(3, "2026-12-27T20:00:00Z").await;
    // Said in another time zone, an hour after `noon`.
    let abroad = client.record(4, "2026-12-27T08:00:00-05:00").await;

    let (ids, next) = client.page("").await;

    assert_eq!(ids, [evening, abroad, noon, morning]);
    assert_eq!(next, None);
}

#[tokio::test]
async fn the_timeline_comes_in_pages_that_neither_repeat_nor_skip() {
    let client = Client::signed_in().await;
    let mut expected = Vec::new();
    for number in 1..=5 {
        // Entries 2, 3 and 4 share a moment; the page boundary falls among them.
        let time = match number {
            1 => "2026-12-27T09:00:00Z",
            5 => "2026-12-27T11:00:00Z",
            _ => "2026-12-27T10:00:00Z",
        };
        expected.push(client.record(number, time).await);
    }
    expected.reverse();

    let (first, after_first) = client.page("?limit=2").await;
    let (second, after_second) = client
        .page(&format!("?limit=2&before={}", after_first.clone().unwrap()))
        .await;
    let (third, after_third) = client
        .page(&format!(
            "?limit=2&before={}",
            after_second.clone().unwrap()
        ))
        .await;

    assert_eq!([first, second, third].concat(), expected);
    assert_eq!(after_third, None);
    // A page that ends exactly at the end has no next page either.
    let (all, after_all) = client.page("?limit=5").await;
    assert_eq!(all, expected);
    assert_eq!(after_all, None);
}

#[tokio::test]
async fn the_page_size_is_kept_within_bounds_and_a_bad_cursor_is_refused() {
    let client = Client::signed_in().await;
    for number in 1..=3 {
        client.record(number, "2026-12-27T10:00:00Z").await;
    }

    assert_eq!(client.page("?limit=0").await.0.len(), 1);
    assert_eq!(client.page("?limit=-5").await.0.len(), 1);
    assert_eq!(client.page("?limit=100000").await.0.len(), 3);
    for query in ["?before=nonsense", "?before=", "?limit=abc"] {
        let reply = client.get(&format!("/entries{query}")).await;
        assert!(reply.status.is_client_error(), "{query}: {}", reply.status);
    }
    assert_eq!(
        client.get("/entries?before=nonsense").await.json(),
        json!({ "error": "bad_cursor" })
    );
}

#[tokio::test]
async fn no_more_than_two_hundred_entries_come_back_at_once() {
    let client = Client::signed_in().await;
    client.upload(ONE_SECOND).await;
    sqlx::query(
        "INSERT INTO entries (id, owner_id, occurred_at, kind, blob_hash)
         SELECT uuidv7(), (SELECT id FROM owners), now() - make_interval(secs => n), 'voice', $1
         FROM generate_series(1, 201) AS n",
    )
    .bind(sha256(ONE_SECOND))
    .execute(&client.database.app)
    .await
    .unwrap();

    let (default_page, _) = client.page("").await;
    let (largest_page, next) = client.page("?limit=100000").await;

    assert_eq!(default_page.len(), 50);
    assert_eq!(largest_page.len(), 200);
    let (rest, end) = client
        .page(&format!("?limit=200&before={}", next.unwrap()))
        .await;
    assert_eq!(rest.len(), 1);
    assert_eq!(end, None);
}

#[tokio::test]
async fn the_timeline_shows_the_newest_transcript_and_the_state_of_the_job() {
    let client = Client::signed_in().await;
    let id = client.record(1, "2026-12-27T10:00:00Z").await;
    for (model, text, seconds_ago) in [
        ("whisper-small", "ola mundo", 60),
        ("whisper-large", "Olá, mundo.", 0),
    ] {
        sqlx::query(
            "INSERT INTO derivations (entry_id, kind, model, content, detail, created_at)
             VALUES ($1::uuid, 'transcript', $2, $3, '{\"language\": \"pt\"}', now() - make_interval(secs => $4))",
        )
        .bind(&id)
        .bind(model)
        .bind(text)
        .bind(seconds_ago)
        .execute(&client.database.app)
        .await
        .unwrap();
    }
    // Another kind of derivation is not mistaken for the transcript.
    sqlx::query("INSERT INTO derivations (entry_id, kind, model, content) VALUES ($1::uuid, 'summary', 'm', 'later')")
        .bind(&id)
        .execute(&client.database.app)
        .await
        .unwrap();
    execute(&client.database.app, "UPDATE jobs SET status = 'done'")
        .await
        .unwrap();

    let entry = client.get("/entries").await.json()["entries"][0].clone();

    assert_eq!(
        entry["transcript"],
        json!({ "text": "Olá, mundo.", "model": "whisper-large", "detail": { "language": "pt" } })
    );
    assert_eq!(entry["transcription"], "done");
}

#[tokio::test]
async fn another_owners_entries_and_files_stay_out_of_sight() {
    let client = Client::signed_in().await;
    let mine = client.record(1, "2026-12-27T10:00:00Z").await;
    // Someone else, with an entry and a file of their own, put there directly.
    let theirs = recording("theirs");
    let their_hash = sha256(&theirs);
    client
        .store
        .put(&their_hash, theirs.clone().into())
        .await
        .unwrap();
    let other_owner = client.database.add_owner().await;
    client.database.add_blob(&their_hash).await;
    let their_entry = client
        .database
        .add_entry(&other_owner, "voice", Some(&their_hash), None)
        .await
        .unwrap();

    assert_eq!(client.page("").await.0, [mine]);
    let their_file = client.get(&format!("/blobs/{their_hash}")).await;
    assert_eq!(their_file.status, StatusCode::NOT_FOUND);
    assert_eq!(their_file.json(), json!({ "error": "not_found" }));
    assert_eq!(
        client
            .get(&format!("/blobs/{}", "0".repeat(64)))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    // Their entry's id is taken, and trying it reveals and changes nothing.
    let mut clash = voice_entry(&recording("1"));
    clash["id"] = json!(their_entry);
    assert_eq!(client.create(clash).await.status, StatusCode::CONFLICT);
    let owner_of_their_entry: String =
        sqlx::query("SELECT owner_id::text FROM entries WHERE id = $1::uuid")
            .bind(&their_entry)
            .fetch_one(&client.database.owner)
            .await
            .unwrap()
            .get(0);
    assert_eq!(owner_of_their_entry, other_owner);
}

#[tokio::test]
async fn when_the_file_store_is_down_nothing_is_recorded_and_a_retry_succeeds() {
    let mut client = Client::signed_in().await;
    let working = client.store.clone();
    client.store = Arc::new(BrokenStore);

    let failed = client.upload(ONE_SECOND).await;

    assert_eq!(failed.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failed.json(), json!({ "error": "internal" }));
    assert_eq!(count(&client.database.owner, "blobs").await, 0);
    // The store comes back; the same upload now goes through.
    client.store = working;
    assert_eq!(client.upload(ONE_SECOND).await.status, StatusCode::CREATED);
    client.create(voice_entry(ONE_SECOND)).await;
    // And if it goes down again, playing the file fails cleanly.
    client.store = Arc::new(BrokenStore);
    let playback = client.get(&format!("/blobs/{}", sha256(ONE_SECOND))).await;
    assert_eq!(playback.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(playback.json(), json!({ "error": "internal" }));
}

#[tokio::test]
async fn an_entry_without_a_file_shows_in_the_timeline_with_nothing_to_play_or_transcribe() {
    let client = Client::signed_in().await;
    // The API does not create such entries yet; the data model allows them.
    let owner: String = sqlx::query("SELECT id::text FROM owners")
        .fetch_one(&client.database.app)
        .await
        .unwrap()
        .get(0);
    let note = client
        .database
        .add_entry(&owner, "text", None, None)
        .await
        .unwrap();

    let entry = client.get("/entries").await.json()["entries"][0].clone();

    assert_eq!(entry["id"], note);
    assert_eq!(entry["kind"], "text");
    assert_eq!(entry["blob"], Value::Null);
    assert_eq!(entry["transcript"], Value::Null);
    assert_eq!(entry["transcription"], Value::Null);
}

/// Gives an entry a transcript, as the background job would.
async fn transcribe(client: &Client, id: &str, text: &str, seconds_ago: i32) {
    sqlx::query(
        "INSERT INTO derivations (entry_id, kind, model, content, created_at)
         VALUES ($1::uuid, 'transcript', 'test', $2, now() - make_interval(secs => $3))",
    )
    .bind(id)
    .bind(text)
    .bind(seconds_ago)
    .execute(&client.database.app)
    .await
    .unwrap();
}

#[tokio::test]
async fn search_finds_words_whatever_their_accents_capitals_or_endings() {
    let client = Client::signed_in().await;
    let server = client.record(1, "2026-12-27T10:00:00Z").await;
    let coffee = client.record(2, "2026-12-27T11:00:00Z").await;
    let silent = client.record(3, "2026-12-27T12:00:00Z").await;
    transcribe(
        &client,
        &server,
        "A gravação fica no servidor, na Alemanha.",
        0,
    )
    .await;
    transcribe(
        &client,
        &coffee,
        "Remember to buy coffee for the server room.",
        0,
    )
    .await;
    let _ = silent;

    let found = |query: &'static str| {
        let client = &client;
        async move { client.page(&format!("?q={query}")).await.0 }
    };

    // One word, in either language. Newest first.
    assert_eq!(found("coffee").await, [coffee.as_str()]);
    assert_eq!(found("alemanha").await, [server.as_str()]);
    // Without the accent, with it (gravação), and in capitals.
    assert_eq!(found("gravacao").await, [server.as_str()]);
    assert_eq!(found("grava%C3%A7%C3%A3o").await, [server.as_str()]);
    assert_eq!(found("GRAVACAO").await, [server.as_str()]);
    // The beginning of a word is enough: "serv" finds "servidor" and "server".
    assert_eq!(found("serv").await, [coffee.as_str(), server.as_str()]);
    // Every word must be there, in any order, whatever separates them.
    assert_eq!(found("room%20coffee").await, [coffee.as_str()]);
    assert_eq!(found("coffee,+server").await, [coffee.as_str()]);
    assert_eq!(found("coffee%20alemanha").await, [] as [String; 0]);
    // Nothing matches.
    assert_eq!(found("tea").await, [] as [String; 0]);
    // Punctuation that would mean something to the database is just text.
    assert_eq!(
        found("coffee%20%26%20!server%20%7C%20('").await,
        [coffee.as_str()]
    );
    assert_eq!(
        found("%3A*").await,
        [silent.clone(), coffee.clone(), server.clone()]
    );
    // Nothing to look for: the whole timeline.
    assert_eq!(
        found("").await,
        [silent.clone(), coffee.clone(), server.clone()]
    );
    assert_eq!(found("%20%20").await, [silent, coffee, server]);
    assert_documented("get", "/entries", 200);
}

#[tokio::test]
async fn search_looks_only_at_the_newest_transcript_and_at_typed_text() {
    let client = Client::signed_in().await;
    let id = client.record(1, "2026-12-27T10:00:00Z").await;
    // A better model corrected "whether" to "weather".
    transcribe(&client, &id, "The whether is nice.", 60).await;
    transcribe(&client, &id, "The weather is nice.", 0).await;
    // Another kind of derivation is not searched.
    sqlx::query("INSERT INTO derivations (entry_id, kind, model, content) VALUES ($1::uuid, 'summary', 'm', 'sunshine')")
        .bind(&id)
        .execute(&client.database.app)
        .await
        .unwrap();
    // A typed note, which the API does not create yet.
    let note: String = sqlx::query(
        "INSERT INTO entries (id, owner_id, occurred_at, kind, body)
         SELECT uuidv7(), id, '2026-12-27T09:00:00Z', 'text', 'Ligar ao João amanhã' FROM owners
         RETURNING id::text",
    )
    .fetch_one(&client.database.app)
    .await
    .unwrap()
    .get(0);

    assert_eq!(client.page("?q=weather").await.0, [id.as_str()]);
    assert_eq!(client.page("?q=whether").await.0, [] as [String; 0]);
    assert_eq!(client.page("?q=sunshine").await.0, [] as [String; 0]);
    assert_eq!(client.page("?q=joao").await.0, [note]);
}

#[tokio::test]
async fn search_results_come_in_pages_too() {
    let client = Client::signed_in().await;
    let mut matching = Vec::new();
    for number in 1..=5 {
        let id = client
            .record(number, &format!("2026-12-27T10:0{number}:00Z"))
            .await;
        // The even ones mention something else.
        let text = if number % 2 == 1 {
            "about the project"
        } else {
            "about lunch"
        };
        transcribe(&client, &id, text, 0).await;
        if number % 2 == 1 {
            matching.insert(0, id);
        }
    }

    let (first, next) = client.page("?q=project&limit=2").await;
    let (second, end) = client
        .page(&format!("?q=project&limit=2&before={}", next.unwrap()))
        .await;

    assert_eq!([first, second].concat(), matching);
    assert_eq!(end, None);
}

#[tokio::test]
async fn search_stays_within_the_owners_own_entries() {
    let client = Client::signed_in().await;
    let mine = client.record(1, "2026-12-27T10:00:00Z").await;
    transcribe(&client, &mine, "my secret plan", 0).await;
    let other = client.database.add_owner().await;
    let theirs = client
        .database
        .add_entry(&other, "voice", None, None)
        .await
        .unwrap();
    transcribe(&client, &theirs, "their secret plan", 0).await;

    assert_eq!(client.page("?q=secret").await.0, [mine]);
}

// Pictures, typed text and annotations.

/// The beginnings of a picture of each accepted type. The server looks only
/// at how a file begins.
fn picture(mime: &str, salt: &str) -> Vec<u8> {
    let start: &[u8] = match mime {
        "image/jpeg" => &[0xFF, 0xD8, 0xFF, 0xE0],
        "image/png" => b"\x89PNG\r\n\x1a\n",
        "image/webp" => b"RIFF\x24\0\0\0WEBP",
        "image/heic" => b"\0\0\0\x18ftypheic",
        other => panic!("no picture of type {other}"),
    };
    [start, salt.as_bytes()].concat()
}

impl Client {
    async fn upload_as(&self, mime: &str, file: &[u8]) -> Reply {
        let path = format!("/blobs/{}", sha256(file));
        self.send("PUT", &path, Some(mime), file.to_vec()).await
    }

    /// Creates an entry that must be accepted, and returns it as the server
    /// describes it.
    async fn created(&self, entry: Value) -> Value {
        let reply = self.create(entry).await;
        assert_eq!(
            reply.status,
            StatusCode::CREATED,
            "{}",
            String::from_utf8_lossy(&reply.bytes)
        );
        reply.json()
    }

    /// Why an entry was refused.
    async fn refused(&self, entry: Value) -> Value {
        let reply = self.create(entry).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        reply.json()["error"].clone()
    }
}

fn id(number: u32) -> String {
    format!("019b0000-0000-7000-8000-{number:012}")
}

#[tokio::test]
async fn a_picture_of_each_accepted_type_is_stored_and_comes_back_as_that_type() {
    let client = Client::signed_in().await;

    for (number, mime) in ["image/jpeg", "image/png", "image/heic", "image/webp"]
        .into_iter()
        .enumerate()
    {
        let file = picture(mime, "a photograph");
        assert_eq!(
            client.upload_as(mime, &file).await.status,
            StatusCode::CREATED,
            "{mime}"
        );
        let entry = client
            .created(json!({
                "id": id(number as u32), "kind": "image",
                "occurred_at": "2026-12-29T15:00:00Z", "blob_hash": sha256(&file),
            }))
            .await;

        assert_eq!(entry["kind"], "image");
        assert_eq!(
            entry["blob"],
            json!({ "hash": sha256(&file), "mime": mime, "bytes": file.len(), "duration_ms": null })
        );
        let fetched = client.get(&format!("/blobs/{}", sha256(&file))).await;
        assert_eq!(fetched.content_type.as_deref(), Some(mime));
        assert_eq!(fetched.bytes, file);
    }
    // A picture is not transcribed: each waits to be read instead.
    let kinds: Vec<String> = sqlx::query_scalar("SELECT kind FROM jobs")
        .fetch_all(&client.database.owner)
        .await
        .unwrap();
    assert_eq!(kinds, ["read"; 4]);
}

/// Stores a description of entry `id` as a reader would have left it.
async fn describe(client: &Client, id: &str, model: &str, searched: &str, detail: Value) {
    sqlx::query(
        "INSERT INTO derivations (entry_id, kind, model, content, detail)
         VALUES ($1::uuid, 'description', $2, $3, $4)",
    )
    .bind(id)
    .bind(model)
    .bind(searched)
    .bind(detail)
    .execute(&client.database.app)
    .await
    .unwrap();
}

#[tokio::test]
async fn a_picture_left_unread_is_not_queued_to_be_read_until_that_is_asked() {
    let client = Client::signed_in().await;
    let file = picture("image/png", "a photograph");
    client.upload_as("image/png", &file).await;
    let waiting = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM jobs WHERE kind = 'read'")
            .fetch_one(&client.database.app)
            .await
            .unwrap()
    };
    let new = |number: u32, read: Value| {
        json!({
            "id": id(number), "kind": "image", "occurred_at": "2026-12-29T15:00:00Z",
            "blob_hash": sha256(&file), "read": read,
        })
    };

    let unread = client.created(new(1, json!(false))).await;
    assert_eq!(
        (&unread["reading"], &unread["description"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(waiting().await, 0);
    // Sent again, it is the same entry and is still left alone.
    let again = client.create(new(1, json!(false))).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json()["reading"], Value::Null);
    assert_eq!(waiting().await, 0);

    // Said to be read, or nothing said: it waits at once.
    assert_eq!(
        client.created(new(2, json!(true))).await["reading"],
        "waiting"
    );
    assert_eq!(
        client.created(new(3, Value::Null)).await["reading"],
        "waiting"
    );
    assert_eq!(waiting().await, 2);

    // Asked for later, the unread one waits like the others.
    let asked = client
        .send(
            "POST",
            &format!("/entries/{}/reading", id(1)),
            None,
            Vec::new(),
        )
        .await;
    assert_eq!(asked.status, StatusCode::NO_CONTENT);
    assert_eq!(waiting().await, 3);
}

async fn a_picture(client: &Client, number: u32) -> String {
    let file = picture("image/png", &format!("picture {number}"));
    assert_eq!(
        client.upload_as("image/png", &file).await.status,
        StatusCode::CREATED
    );
    let entry = client
        .created(json!({
            "id": id(number), "kind": "image",
            "occurred_at": "2026-12-30T10:00:00Z", "blob_hash": sha256(&file),
        }))
        .await;
    // Not read yet, and never transcribed.
    assert_eq!(entry["reading"], "waiting");
    assert_eq!(entry["description"], Value::Null);
    assert_eq!(entry["transcription"], Value::Null);
    assert_eq!(entry["transcript"], Value::Null);
    id(number)
}

#[tokio::test]
async fn a_picture_that_was_read_comes_back_with_what_it_shows() {
    let client = Client::signed_in().await;
    let picture = a_picture(&client, 1).await;
    let diagram = json!({
        "size": [800.0, 600.0],
        "shapes": [
            { "id": "app", "at": [40.0, 40.0, 240.0, 120.0], "outline": "rectangle",
              "lines": ["App"], "group": false, "dashed": false, "fill": null, "stroke": null },
            { "id": "db", "at": [440.0, 40.0, 640.0, 120.0], "outline": "cylinder",
              "lines": ["Quokka store"], "group": false, "dashed": true,
              "fill": "#e7f3e8", "stroke": "#2e7d32" },
        ],
        "links": [
            { "from": "app", "to": "db", "route": [[240.0, 80.0], [440.0, 80.0]],
              "arrow": "end", "dashed": false, "text": "HTTPS", "stroke": null },
        ],
        // One whose width the reader gave, and one from before readers did.
        "texts": [
            { "at": [400.0, 300.0], "width": 60.0, "text": "draft", "colour": null },
            { "at": [10.0, 20.0], "text": "v1", "colour": null },
        ],
    });
    describe(
        &client,
        &picture,
        "reader-1",
        "A sketch of two boxes.\nApp\nQuokka store\nHTTPS\ndraft",
        json!({ "description": "A sketch of two boxes.", "diagram": diagram, "doubts": ["a smudge"] }),
    )
    .await;
    sqlx::query("UPDATE jobs SET status = 'done'")
        .execute(&client.database.app)
        .await
        .unwrap();

    let entry = client.get("/entries").await.json()["entries"][0].clone();

    assert_eq!(entry["reading"], "done");
    assert_eq!(
        entry["description"],
        json!({ "text": "A sketch of two boxes.", "model": "reader-1", "diagram": diagram, "doubts": ["a smudge"] })
    );
    assert_eq!(entry["transcript"], Value::Null);
    assert_eq!(entry["transcription"], Value::Null);

    // A word written on a box finds the picture, though the prose left it out.
    let found = [picture];
    assert_eq!(client.page("?q=quokka").await.0, found);
    assert_eq!(client.page("?q=sketch").await.0, found);
    assert!(client.page("?q=wombat").await.0.is_empty());
}

#[tokio::test]
async fn an_app_that_had_a_picture_read_says_what_it_shows() {
    let client = Client::signed_in().await;
    let picture = a_picture(&client, 1).await;
    let voice = client.record(2, "2026-12-29T10:00:00Z").await;
    let path = format!("/entries/{picture}/description");
    let diagram = json!({
        "size": [400.0, 240.0],
        "shapes": [
            { "id": "kettle", "at": [40.0, 90.0, 160.0, 160.0], "outline": "rectangle",
              "lines": ["Numbat kettle"], "group": false, "dashed": false, "fill": null, "stroke": null },
        ],
        "links": [],
        "texts": [],
    });
    let sent = json!({
        "model": "reader on the Mac",
        "description": "A sketch of making tea.",
        "diagram": diagram,
        "doubts": ["a smudge"],
    });
    let put = |path: String, body: Value| {
        let client = &client;
        async move {
            client
                .send(
                    "PUT",
                    &path,
                    Some("application/json"),
                    body.to_string().into_bytes(),
                )
                .await
        }
    };
    let jobs = || async {
        sqlx::query_as::<_, (String, String)>("SELECT kind, status FROM jobs ORDER BY kind")
            .fetch_all(&client.database.app)
            .await
            .unwrap()
    };
    assert_eq!(
        jobs().await,
        [
            ("read".to_string(), "waiting".to_string()),
            ("transcribe".to_string(), "waiting".to_string())
        ]
    );

    let kept = put(path.clone(), sent.clone()).await;

    assert_eq!(kept.status, StatusCode::NO_CONTENT);
    assert!(kept.bytes.is_empty());
    let entry = client.get("/entries").await.json()["entries"][0].clone();
    assert_eq!(entry["id"], picture.as_str());
    assert_eq!(entry["reading"], "done");
    assert_eq!(
        entry["description"],
        json!({ "text": "A sketch of making tea.", "model": "reader on the Mac", "diagram": diagram, "doubts": ["a smudge"] })
    );
    // Sent with how it held up against the picture, that comes back too.
    let check = json!({
        "matches": false, "differences": ["the arrow from the kettle is missing"],
        "model": "checker on the Mac", "corrections": 2,
    });
    let mut checked = sent.clone();
    checked["check"] = check.clone();
    assert_eq!(
        put(path.clone(), checked).await.status,
        StatusCode::NO_CONTENT
    );
    let entry = client.get("/entries").await.json()["entries"][0].clone();
    assert_eq!(entry["description"]["check"], check);
    assert_eq!(entry["description"]["text"], "A sketch of making tea.");
    // Sent again without, the newest says nothing of a check.
    assert_eq!(
        put(path.clone(), sent.clone()).await.status,
        StatusCode::NO_CONTENT
    );
    let entry = client.get("/entries").await.json()["entries"][0].clone();
    assert_eq!(entry["description"].get("check"), None);
    // The picture no longer waits; the recording's own job is untouched.
    assert_eq!(
        jobs().await,
        [
            ("read".to_string(), "done".to_string()),
            ("transcribe".to_string(), "waiting".to_string())
        ]
    );
    // Found by a word on a box, as when the server reads.
    let found = [picture.clone()];
    assert_eq!(client.page("?q=numbat").await.0, found);

    // Sent again, by a better reader and with the least a reading can
    // have: the newest is shown.
    sqlx::query("UPDATE derivations SET created_at = now() - interval '1 minute'")
        .execute(&client.database.owner)
        .await
        .unwrap();
    let again = put(
        path.clone(),
        json!({ "model": "reader-2", "description": "A kettle." }),
    )
    .await;
    assert_eq!(again.status, StatusCode::NO_CONTENT);
    let entry = client.get("/entries").await.json()["entries"][0].clone();
    assert_eq!(
        entry["description"],
        json!({ "text": "A kettle.", "model": "reader-2", "diagram": null, "doubts": [] })
    );
    // Every one sent is kept: the first, the two around the check, this.
    assert_eq!(count(&client.database.app, "derivations").await, 4);

    // Not a picture, no such entry, not an id, not a reading: nothing kept.
    for (path, status) in [
        (
            format!("/entries/{voice}/description"),
            StatusCode::NOT_FOUND,
        ),
        (
            "/entries/019b0000-0000-7000-8000-00000000ffff/description".to_string(),
            StatusCode::NOT_FOUND,
        ),
        (
            "/entries/the-first/description".to_string(),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        assert_eq!(put(path, sent.clone()).await.status, status);
    }
    assert_eq!(
        put(path.clone(), json!({ "model": "reader-3" }))
            .await
            .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(count(&client.database.app, "derivations").await, 4);

    // And nobody signed in.
    let stranger = Client {
        bearer: None,
        ..client
    };
    let refused = stranger
        .send(
            "PUT",
            &path,
            Some("application/json"),
            sent.to_string().into_bytes(),
        )
        .await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_account_is_told_what_it_keeps_and_what_its_readings_spent() {
    let client = Client::signed_in().await;
    let usage = || async { client.get("/usage").await };

    // Nothing yet: nothing kept, nothing spent, no first day.
    let empty = usage().await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(
        empty.json(),
        json!({
            "bytes": 0, "pictures": 0, "recordings": 0, "notes": 0,
            "tokens": 0, "tokens_per_day": 0, "since": null,
        })
    );

    let picture = a_picture(&client, 1).await;
    client.record(2, "2026-12-29T10:00:00Z").await;
    client.record(3, "2026-12-29T11:00:00Z").await;
    let note = json!({
        "id": id(4), "kind": "text", "occurred_at": "2026-12-29T12:00:00Z",
        "body": "About the picture", "parent_id": picture,
    });
    client.created(note).await;
    // A mark that puts an entry in a scope is none of the three.
    let mark = json!({
        "id": id(5), "kind": "scope", "occurred_at": "2026-12-29T12:00:00Z",
        "body": "garden", "parent_id": picture,
    });
    client.created(mark).await;

    let kept = usage().await.json();
    assert_eq!(
        (&kept["pictures"], &kept["recordings"], &kept["notes"]),
        (&json!(1), &json!(2), &json!(1))
    );
    // Every file once, however many entries use it.
    let stored: i64 = sqlx::query_scalar("SELECT SUM(bytes)::bigint FROM blobs")
        .fetch_one(&client.database.app)
        .await
        .unwrap();
    assert!(stored > 0);
    assert_eq!(kept["bytes"], json!(stored));
    assert_eq!(kept["tokens"], 0);
    assert!(kept["since"].is_string());

    // A reading says what it cost; one that says nothing adds nothing; and
    // one that was replaced was still paid for.
    for tokens in [json!(900), Value::Null, json!(300)] {
        let sent = json!({
            "model": "reader on the Mac", "description": "A sketch.", "tokens": tokens,
        });
        let reply = client
            .send(
                "PUT",
                &format!("/entries/{picture}/description"),
                Some("application/json"),
                sent.to_string().into_bytes(),
            )
            .await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT);
    }
    let spent = usage().await.json();
    // The first day: all of it was spent today.
    assert_eq!(
        (&spent["tokens"], &spent["tokens_per_day"]),
        (&json!(1200), &json!(1200))
    );

    // An account whose first entry is nine and a half days old is in its
    // tenth day.
    sqlx::query(
        "INSERT INTO entries (id, owner_id, occurred_at, recorded_at, kind, body)
         SELECT uuidv7(), id, now(), now() - interval '9 days 12 hours', 'text', 'old'
         FROM owners",
    )
    .execute(&client.database.app)
    .await
    .unwrap();
    let later = usage().await.json();
    assert_eq!(
        (&later["tokens"], &later["tokens_per_day"]),
        (&json!(1200), &json!(120))
    );
    assert_eq!(later["notes"], 2);

    // Another account's files and readings are not this one's. There is
    // only one owner for now, so this is seen from who is not signed in.
    let stranger = Client {
        bearer: None,
        ..client
    };
    let refused = stranger.get("/usage").await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(refused.json()["error"], "not_signed_in");
    assert_documented("get", "/usage", 200);
    assert_documented("get", "/usage", 401);
}

#[tokio::test]
async fn a_picture_is_read_again_when_asked_and_keeps_what_it_showed_meanwhile() {
    let client = Client::signed_in().await;
    let picture = a_picture(&client, 1).await;
    let voice = client.record(2, "2026-12-29T10:00:00Z").await;
    let ask = |id: String| {
        let client = &client;
        async move {
            client
                .send("POST", &format!("/entries/{id}/reading"), None, Vec::new())
                .await
        }
    };
    let jobs = || async {
        sqlx::query_as::<_, (String,)>(
            "SELECT status FROM jobs WHERE kind = 'read' ORDER BY created_at, id",
        )
        .fetch_all(&client.database.app)
        .await
        .unwrap()
        .into_iter()
        .map(|job| job.0)
        .collect::<Vec<_>>()
    };
    let shown = || async {
        let page = client.get("/entries").await.json();
        let entries = page["entries"].as_array().unwrap().clone();
        entries
            .into_iter()
            .find(|entry| entry["id"] == picture.as_str())
            .unwrap()
    };

    // Still waiting for its first reading: asking changes nothing.
    assert_eq!(ask(picture.clone()).await.status, StatusCode::NO_CONTENT);
    assert_eq!(jobs().await, ["waiting"]);

    // Read, it can be asked for again, and shows what it showed meanwhile.
    let sent =
        json!({ "model": "reader-1", "description": "A kettle.", "diagram": null, "doubts": [] });
    let path = format!("/entries/{picture}/description");
    let kept = client
        .send(
            "PUT",
            &path,
            Some("application/json"),
            sent.to_string().into_bytes(),
        )
        .await;
    assert_eq!(kept.status, StatusCode::NO_CONTENT);
    assert_eq!(shown().await["reading"], "done");
    assert_eq!(ask(picture.clone()).await.status, StatusCode::NO_CONTENT);
    assert_eq!(jobs().await, ["done", "waiting"]);
    let entry = shown().await;
    assert_eq!(entry["reading"], "waiting");
    assert_eq!(entry["description"]["text"], "A kettle.");
    // Asked twice, it still waits once.
    assert_eq!(ask(picture.clone()).await.status, StatusCode::NO_CONTENT);
    assert_eq!(jobs().await, ["done", "waiting"]);

    // Only the owner's own pictures: not a recording, not somebody else's
    // picture, not one that does not exist.
    let other = client.database.add_owner().await;
    let their_hash = sha256(b"their picture");
    client.database.add_blob(&their_hash).await;
    let theirs = client
        .database
        .add_entry(&other, "image", Some(&their_hash), None)
        .await
        .unwrap();
    for id in [voice, theirs, id(99)] {
        let reply = ask(id).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND);
        assert_eq!(reply.json(), json!({ "error": "not_found" }));
    }
    assert_eq!(
        ask("not-an-id".into()).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(jobs().await, ["done", "waiting"]);
}

#[tokio::test]
async fn a_description_stored_in_another_shape_still_comes_back() {
    // Derivations can be rewritten by a later version: one whose detail has
    // no prose, a diagram that no longer fits, or doubts that are not a
    // list, is shown with what can be made of it.
    let client = Client::signed_in().await;
    let picture = a_picture(&client, 1).await;
    describe(
        &client,
        &picture,
        "reader-0",
        "A cat on a sofa.",
        json!({ "diagram": { "boxes": "many" }, "doubts": "none" }),
    )
    .await;

    let entry = client.get("/entries").await.json()["entries"][0].clone();

    assert_eq!(
        entry["description"],
        json!({ "text": "A cat on a sofa.", "model": "reader-0", "diagram": null, "doubts": [] })
    );
}

#[tokio::test]
async fn the_newest_description_of_a_picture_is_the_one_shown() {
    let client = Client::signed_in().await;
    let picture = a_picture(&client, 1).await;
    describe(
        &client,
        &picture,
        "reader-1",
        "Blurry.",
        json!({ "description": "Blurry." }),
    )
    .await;
    sqlx::query("UPDATE derivations SET created_at = now() - interval '1 minute'")
        .execute(&client.database.owner)
        .await
        .unwrap();
    describe(
        &client,
        &picture,
        "reader-2",
        "A whiteboard.",
        json!({ "description": "A whiteboard." }),
    )
    .await;

    let entry = client.get("/entries").await.json()["entries"][0].clone();

    assert_eq!(entry["description"]["text"], "A whiteboard.");
    assert_eq!(entry["description"]["model"], "reader-2");
}

#[tokio::test]
async fn a_file_that_is_not_the_picture_it_claims_to_be_is_refused() {
    let client = Client::signed_in().await;
    let png = picture("image/png", "x");

    for (said, file) in [
        ("image/jpeg", png.clone()),
        ("image/png", ONE_SECOND.to_vec()),
        ("image/heic", b"just text".to_vec()),
    ] {
        let reply = client.upload_as(said, &file).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{said}");
        assert_eq!(reply.json(), json!({ "error": "not_an_image" }), "{said}");
    }
    // And a picture is not a recording.
    let reply = client.upload_as("audio/flac", &png).await;
    assert_eq!(reply.json(), json!({ "error": "not_flac" }));
    // Types that are not accepted at all.
    for said in ["image/gif", "image/svg+xml", "video/mp4"] {
        let reply = client.upload_as(said, &png).await;
        assert_eq!(reply.status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{said}");
    }
    assert_eq!(count(&client.database.owner, "blobs").await, 0);
}

#[tokio::test]
async fn a_picture_keeps_what_was_typed_with_it_and_is_found_by_those_words() {
    let client = Client::signed_in().await;
    let file = picture("image/jpeg", "whiteboard");
    client.upload_as("image/jpeg", &file).await;

    let entry = client
        .created(json!({
            "id": id(1), "kind": "image", "occurred_at": "2026-12-29T15:00:00Z",
            "blob_hash": sha256(&file), "body": "Quadro da reunião de arquitetura",
        }))
        .await;
    let silent = picture("image/jpeg", "nothing typed");
    client.upload_as("image/jpeg", &silent).await;
    let unlabelled = client
        .created(json!({
            "id": id(2), "kind": "image", "occurred_at": "2026-12-29T16:00:00Z",
            "blob_hash": sha256(&silent), "body": "   ",
        }))
        .await;

    assert_eq!(entry["body"], "Quadro da reunião de arquitetura");
    assert_eq!(entry["parent_id"], Value::Null);
    // Nothing but spaces is nothing typed.
    assert_eq!(unlabelled["body"], Value::Null);
    assert_eq!(client.page("").await.0, [id(2), id(1)]);
    assert_eq!(client.page("?q=reuniao").await.0, [id(1)]);
}

#[tokio::test]
async fn typed_text_is_an_entry_of_its_own() {
    let client = Client::signed_in().await;

    let note = client
        .created(json!({
            "id": id(1), "kind": "text", "occurred_at": "2026-12-29T15:00:00Z",
            "body": "Ligar ao senhorio amanhã.",
        }))
        .await;

    assert_eq!(note["kind"], "text");
    assert_eq!(note["body"], "Ligar ao senhorio amanhã.");
    assert_eq!(note["blob"], Value::Null);
    assert_eq!(note["transcription"], Value::Null);
    assert_eq!(count(&client.database.owner, "jobs").await, 0);
    assert_eq!(client.page("?q=senhorio").await.0, [id(1)]);
}

#[tokio::test]
async fn an_entry_can_annotate_an_earlier_one_by_text_or_by_voice() {
    let client = Client::signed_in().await;
    let file = picture("image/png", "screenshot");
    client.upload_as("image/png", &file).await;
    client
        .created(json!({
            "id": id(1), "kind": "image", "occurred_at": "2026-12-29T15:00:00Z",
            "blob_hash": sha256(&file),
        }))
        .await;
    client.upload(ONE_SECOND).await;

    let typed = client
        .created(json!({
            "id": id(2), "kind": "text", "occurred_at": "2026-12-29T15:01:00Z",
            "body": "O erro aparece depois do login.", "parent_id": id(1),
        }))
        .await;
    let spoken = client
        .created(json!({
            "id": id(3), "kind": "voice", "occurred_at": "2026-12-29T15:02:00Z",
            "blob_hash": sha256(ONE_SECOND), "parent_id": id(1),
        }))
        .await;

    assert_eq!(typed["parent_id"], id(1));
    assert_eq!(spoken["parent_id"], id(1));
    // The spoken one is transcribed like any recording.
    assert_eq!(spoken["transcription"], "waiting");
    // Two jobs: this transcription, and the reading of the picture annotated.
    assert_eq!(count(&client.database.owner, "jobs").await, 2);
    // All three are in the timeline, each a fact of its own.
    assert_eq!(client.page("").await.0, [id(3), id(2), id(1)]);
}

#[tokio::test]
async fn an_entry_is_put_in_a_scope_by_a_mark_and_the_newest_mark_counts() {
    let client = Client::signed_in().await;
    let note = |number: u32, minute: u32, body: &str| json!({ "id": id(number), "kind": "text", "occurred_at": format!("2026-12-29T15:{minute:02}:00Z"), "body": body });
    let mark = |number: u32, minute: u32, about: u32, name: Option<&str>| {
        json!({
            "id": id(number), "kind": "scope", "occurred_at": format!("2026-12-29T16:{minute:02}:00Z"),
            "parent_id": id(about), "body": name,
        })
    };
    let scope_of = |page: &Value, number: u32| {
        let entries = page["entries"].as_array().unwrap();
        entries
            .iter()
            .find(|entry| entry["id"] == id(number))
            .unwrap()["scope"]
            .clone()
    };
    client.created(note(1, 1, "Prune the roses.")).await;
    client.created(note(2, 2, "Varnish the hull.")).await;
    client.created(note(3, 3, "Buy stamps.")).await;
    assert_eq!(client.get("/scopes").await.json(), json!({ "scopes": [] }));

    // The mark comes back as what it is, and says nothing about itself.
    let marked = client.created(mark(10, 1, 1, Some("  garden "))).await;
    assert_eq!(
        (&marked["kind"], &marked["body"]),
        (&json!("scope"), &json!("garden"))
    );
    assert_eq!(marked["parent_id"], id(1));
    client.created(mark(11, 2, 2, Some("garden"))).await;

    let page = client.get("/entries").await.json();
    assert_eq!(scope_of(&page, 1), "garden");
    assert_eq!(scope_of(&page, 2), "garden");
    assert_eq!(scope_of(&page, 3), Value::Null);
    // Marks are not rows of the timeline, and are not found by their name.
    assert_eq!(client.page("").await.0, [id(3), id(2), id(1)]);
    assert!(client.page("?q=garden").await.0.is_empty());

    // The newest mark counts, by when it was made and not by when it
    // arrived; and a mark that names nothing takes the entry out.
    // Asked for one scope, only what is in it comes back, in pages like
    // the rest; it can be searched too, and only spaces is no scope.
    assert_eq!(client.page("?scope=garden").await.0, [id(2), id(1)]);
    let (first, next) = client.page("?scope=garden&limit=1").await;
    assert_eq!(first, [id(2)]);
    let older = format!("?scope=garden&limit=1&before={}", next.unwrap());
    assert_eq!(client.page(&older).await.0, [id(1)]);
    assert_eq!(client.page("?scope=garden&q=roses").await.0, [id(1)]);
    assert!(client.page("?scope=shed").await.0.is_empty());
    assert_eq!(client.page("?scope=%20").await.0, [id(3), id(2), id(1)]);

    client.created(mark(12, 5, 2, Some("boat"))).await;
    client.created(mark(13, 4, 2, Some("shed"))).await;
    client.created(mark(14, 6, 1, None)).await;
    let page = client.get("/entries").await.json();
    assert_eq!(scope_of(&page, 2), "boat");
    assert_eq!(scope_of(&page, 1), Value::Null);
    client.created(mark(15, 7, 3, Some("attic"))).await;
    // Only the names in use now, in order: not "garden" or "shed", which
    // no entry is in any more.
    assert_eq!(
        client.get("/scopes").await.json(),
        json!({ "scopes": ["attic", "boat"] })
    );

    // Somebody else's scopes are theirs.
    let other = client.database.add_owner().await;
    let theirs = client
        .database
        .add_entry(&other, "text", None, None)
        .await
        .unwrap();
    sqlx::query("INSERT INTO entries (id, owner_id, occurred_at, kind, body, parent_id) VALUES (uuidv7(), $1::uuid, now(), 'scope', 'cellar', $2::uuid)")
        .bind(&other)
        .bind(&theirs)
        .execute(&client.database.app)
        .await
        .unwrap();
    assert_eq!(
        client.get("/scopes").await.json(),
        json!({ "scopes": ["attic", "boat"] })
    );
}

#[tokio::test]
async fn a_mark_that_is_about_nothing_or_carries_a_file_is_refused() {
    let client = Client::signed_in().await;
    client.upload(ONE_SECOND).await;
    let at = "2026-12-29T15:00:00Z";
    client
        .created(
            json!({ "id": id(1), "kind": "text", "occurred_at": at, "body": "Prune the roses." }),
        )
        .await;

    let cases = [
        (
            json!({ "id": id(2), "kind": "scope", "occurred_at": at, "body": "garden" }),
            "unknown_parent",
        ),
        (
            json!({ "id": id(2), "kind": "scope", "occurred_at": at, "body": "garden", "parent_id": id(9) }),
            "unknown_parent",
        ),
        (
            json!({
                "id": id(2), "kind": "scope", "occurred_at": at, "body": "garden", "parent_id": id(1),
                "blob_hash": sha256(ONE_SECOND),
            }),
            "wrong_blob_type",
        ),
    ];
    for (entry, error) in cases {
        let reply = client.create(entry).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(reply.json(), json!({ "error": error }));
    }
    assert_eq!(count(&client.database.owner, "entries").await, 1);
}

#[tokio::test]
async fn an_entry_whose_parts_do_not_fit_its_kind_is_refused() {
    let client = Client::signed_in().await;
    let photo = picture("image/jpeg", "photo");
    client.upload_as("image/jpeg", &photo).await;
    client.upload(ONE_SECOND).await;
    let at = "2026-12-29T15:00:00Z";
    // Somebody else's entry cannot be annotated, nor one that does not exist.
    let other_owner = client.database.add_owner().await;
    let theirs = client
        .database
        .add_entry(&other_owner, "text", None, None)
        .await
        .unwrap();

    let cases = [
        (
            "a picture made of a recording",
            json!({ "id": id(1), "kind": "image", "occurred_at": at, "blob_hash": sha256(ONE_SECOND) }),
            "wrong_blob_type",
        ),
        (
            "a recording made of a picture",
            json!({ "id": id(1), "kind": "voice", "occurred_at": at, "blob_hash": sha256(&photo) }),
            "wrong_blob_type",
        ),
        (
            "typed text with a file",
            json!({ "id": id(1), "kind": "text", "occurred_at": at, "body": "x", "blob_hash": sha256(&photo) }),
            "wrong_blob_type",
        ),
        (
            "a picture without a file",
            json!({ "id": id(1), "kind": "image", "occurred_at": at, "body": "x" }),
            "unknown_blob",
        ),
        (
            "a recording without a file",
            json!({ "id": id(1), "kind": "voice", "occurred_at": at }),
            "unknown_blob",
        ),
        (
            "typed text with nothing typed",
            json!({ "id": id(1), "kind": "text", "occurred_at": at }),
            "empty_text",
        ),
        (
            "typed text of spaces",
            json!({ "id": id(1), "kind": "text", "occurred_at": at, "body": " \n\t" }),
            "empty_text",
        ),
        (
            "an annotation of nothing",
            json!({ "id": id(1), "kind": "text", "occurred_at": at, "body": "x", "parent_id": id(99) }),
            "unknown_parent",
        ),
        (
            "an annotation of somebody else's entry",
            json!({ "id": id(1), "kind": "text", "occurred_at": at, "body": "x", "parent_id": theirs }),
            "unknown_parent",
        ),
        (
            "a kind that does not exist, with a file",
            json!({ "id": id(1), "kind": "drawing", "occurred_at": at, "blob_hash": sha256(&photo) }),
            "unsupported_kind",
        ),
        (
            "a kind that does not exist, without one",
            json!({ "id": id(1), "kind": "drawing", "occurred_at": at, "body": "x" }),
            "unsupported_kind",
        ),
    ];

    for (case, entry, reason) in cases {
        assert_eq!(client.refused(entry).await, reason, "{case}");
    }
    assert_eq!(
        count(&client.database.owner, "entries").await,
        1,
        "only theirs"
    );
    assert_eq!(count(&client.database.owner, "jobs").await, 0);
}

#[tokio::test]
async fn the_same_entry_again_means_the_same_text_and_the_same_parent() {
    let client = Client::signed_in().await;
    let at = "2026-12-29T15:00:00Z";
    client
        .created(json!({ "id": id(1), "kind": "text", "occurred_at": at, "body": "first" }))
        .await;
    let note = json!({ "id": id(2), "kind": "text", "occurred_at": at, "body": "about the first", "parent_id": id(1) });
    client.created(note.clone()).await;

    // Sent again, unchanged: nothing happens.
    assert_eq!(client.create(note.clone()).await.status, StatusCode::OK);
    // The id with other words, or pointing elsewhere, is another entry.
    for (field, value) in [
        ("body", json!("about something else")),
        ("parent_id", Value::Null),
        ("parent_id", json!(id(2))),
    ] {
        let mut changed = note.clone();
        changed[field] = value.clone();
        let reply = client.create(changed).await;
        assert_eq!(reply.status, StatusCode::CONFLICT, "{field} = {value}");
        assert_eq!(reply.json(), json!({ "error": "id_taken" }));
    }
    assert_eq!(count(&client.database.owner, "entries").await, 2);
}

#[tokio::test]
async fn a_link_is_kept_with_what_is_known_of_it_and_notes_say_which_stretch_they_are_about() {
    let client = Client::signed_in().await;
    let at = |minute: u32| format!("2027-01-01T10:{minute:02}:00Z");
    let video = json!({
        "id": id(1), "kind": "link", "occurred_at": at(1), "body": "Watch again before pruning.",
        "link": { "url": "  https://videos.example/watch?v=roses ", "title": " Pruning climbing roses ", "author": "  " },
    });

    // The address and the title come back tidied; an empty author is none.
    let kept = client.created(video.clone()).await;
    assert_eq!(kept["kind"], "link");
    assert_eq!(
        kept["link"],
        json!({ "url": "https://videos.example/watch?v=roses", "title": "Pruning climbing roses" })
    );
    assert_eq!(kept["span"], Value::Null);
    assert_eq!(kept["blob"], Value::Null);
    // Sent again it is the same entry; with another address it is not.
    assert_eq!(client.create(video.clone()).await.status, StatusCode::OK);
    let mut other = video.clone();
    other["link"]["url"] = json!("https://videos.example/watch?v=tulips");
    let taken = client.create(other).await;
    assert_eq!(taken.status, StatusCode::CONFLICT);

    // A note about a stretch of it, one about a moment, and one about all.
    let note = |number: u32, span: Value| {
        json!({
            "id": id(number), "kind": "text", "occurred_at": at(number), "parent_id": id(1),
            "body": format!("Note {number}"), "span": span,
        })
    };
    let stretch = client
        .created(note(2, json!({ "from_ms": 83_000, "to_ms": 125_500 })))
        .await;
    assert_eq!(
        stretch["span"],
        json!({ "from_ms": 83_000, "to_ms": 125_500 })
    );
    assert_eq!(stretch["link"], Value::Null);
    let moment = client.created(note(3, json!({ "from_ms": 0 }))).await;
    assert_eq!(moment["span"], json!({ "from_ms": 0 }));
    assert_eq!(
        client.created(note(4, Value::Null)).await["span"],
        Value::Null
    );
    // The same note about another stretch is another note.
    let moved = client.create(note(2, json!({ "from_ms": 84_000 }))).await;
    assert_eq!(moved.status, StatusCode::CONFLICT);

    // The timeline gives them back the same, and search finds the link by
    // its title.
    let page = client.get("/entries").await.json();
    let listed = |number: u32| {
        let entries = page["entries"].as_array().unwrap();
        entries
            .iter()
            .find(|entry| entry["id"] == id(number))
            .unwrap()
            .clone()
    };
    assert_eq!(listed(1)["link"], kept["link"]);
    assert_eq!(listed(2)["span"], stretch["span"]);
    let found = client.get("/entries?q=climbing").await.json();
    let found: Vec<&Value> = found["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| &entry["id"])
        .collect();
    assert_eq!(found, vec![&json!(id(1))]);

    // What is refused.
    let refused = |entry: Value| async {
        let reply = client.create(entry).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
        reply.json()["error"].clone()
    };
    let link = |number: u32, link: Value| json!({ "id": id(number), "kind": "link", "occurred_at": at(9), "link": link });
    assert_eq!(
        refused(json!({ "id": id(20), "kind": "link", "occurred_at": at(9) })).await,
        "bad_link"
    );
    assert_eq!(
        refused(link(21, json!({ "url": "ftp://files.example/roses" }))).await,
        "bad_link"
    );
    assert_eq!(
        refused(link(22, json!({ "url": "https://" }))).await,
        "bad_link"
    );
    assert_eq!(
        refused(link(23, json!({ "url": "https://videos.example/a b" }))).await,
        "bad_link"
    );
    assert_eq!(
        refused(link(
            24,
            json!({ "url": format!("https://videos.example/{}", "a".repeat(2048)) })
        ))
        .await,
        "bad_link"
    );
    // An address on an entry that is not a link.
    let mut text = note(25, Value::Null);
    text["link"] = json!({ "url": "https://videos.example/watch?v=roses" });
    assert_eq!(refused(text).await, "bad_link");
    // A link is not a file.
    let file = recording("link");
    assert_eq!(client.upload(&file).await.status, StatusCode::CREATED);
    let mut with_file = link(26, json!({ "url": "http://videos.example/roses" }));
    with_file["blob_hash"] = json!(sha256(&file));
    assert_eq!(refused(with_file).await, "wrong_blob_type");
    // A stretch of nothing, or one that ends before it starts.
    assert_eq!(
        refused(json!({ "id": id(27), "kind": "text", "occurred_at": at(9), "body": "Alone", "span": { "from_ms": 5 } })).await,
        "bad_span"
    );
    assert_eq!(
        refused(note(28, json!({ "from_ms": 9_000, "to_ms": 9_000 }))).await,
        "bad_span"
    );
    // The longest address taken is 2048 characters, and not one more.
    let long = |length: usize| format!("https://videos.example/{}", "a".repeat(length - 23));
    client.created(link(30, json!({ "url": long(2048) }))).await;
    assert_eq!(
        refused(link(31, json!({ "url": long(2049) }))).await,
        "bad_link"
    );
    // A plain http address is taken.
    client
        .created(link(29, json!({ "url": "http://videos.example/roses" })))
        .await;
}

impl Client {
    /// Makes a document say `body`.
    async fn write(&self, number: u32, body: &str) -> Reply {
        let sent = serde_json::to_vec(&json!({ "body": body })).unwrap();
        self.send(
            "PUT",
            &format!("/entries/{}/document", id(number)),
            Some("application/json"),
            sent,
        )
        .await
    }

    /// What the server keeps of what documents said before, oldest first.
    async fn kept(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT body FROM document_versions ORDER BY kept_at, id")
            .fetch_all(&self.database.owner)
            .await
            .unwrap()
    }
}

fn document(number: u32, body: Option<&str>) -> Value {
    json!({ "id": id(number), "kind": "document", "occurred_at": "2027-01-01T10:00:00Z", "body": body })
}

#[tokio::test]
async fn a_document_is_started_as_an_entry_and_says_what_was_last_written() {
    let client = Client::signed_in().await;

    // Started with nothing in it, or with some text.
    let empty = client.created(document(1, None)).await;
    assert_eq!(
        (&empty["kind"], &empty["body"]),
        (&json!("document"), &json!(""))
    );
    assert!(empty["changed_at"].is_string());
    let started = client
        .created(document(2, Some("# Harbour\n\nFirst thoughts.")))
        .await;
    assert_eq!(started["body"], "# Harbour\n\nFirst thoughts.");
    // Sent again it is the same entry, and a file is not a document's.
    assert_eq!(
        client
            .create(document(2, Some("# Harbour\n\nFirst thoughts.")))
            .await
            .status,
        StatusCode::OK
    );
    let file = recording("document");
    client.upload(&file).await;
    let mut with_file = document(3, None);
    with_file["blob_hash"] = json!(sha256(&file));
    assert_eq!(client.refused(with_file).await, "wrong_blob_type");
    // Other entries say nothing of when they changed: they do not.
    let note = client
        .created(json!({ "id": id(4), "kind": "text", "occurred_at": "2027-01-01T09:00:00Z", "body": "A note." }))
        .await;
    assert!(note["changed_at"].is_null());

    // Written, it says the new text: in the reply and in the timeline, at
    // the moment it was started.
    let reply = client.write(2, "# Harbour\n\nThe tide decides.").await;
    assert_eq!(reply.status, StatusCode::OK);
    let written = reply.json();
    assert_eq!(written["body"], "# Harbour\n\nThe tide decides.");
    assert_eq!(written["occurred_at"], started["occurred_at"]);
    assert!(written["changed_at"].as_str() >= started["changed_at"].as_str());
    let (ids, _) = client.page("").await;
    assert_eq!(ids, [id(2), id(1), id(4)]);

    // Search finds what it says now, and no longer what it said.
    assert_eq!(client.page("?q=tide").await.0, [id(2)]);
    assert!(client.page("?q=thoughts").await.0.is_empty());

    // It is put in a scope like any entry.
    client
        .created(json!({ "id": id(9), "kind": "scope", "occurred_at": "2027-01-01T11:00:00Z", "parent_id": id(2), "body": "sea" }))
        .await;
    assert_eq!(client.page("?scope=sea").await.0, [id(2)]);

    // A long document is taken; one past 2 MiB is refused whole.
    let long = "tide ".repeat(300_000);
    assert_eq!(client.write(1, &long).await.status, StatusCode::OK);
    let too_long = "tide ".repeat(420_000);
    assert_eq!(
        client.write(1, &too_long).await.status,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(client.page("").await.0.len(), 3);

    // Only a document is written: not a note, and not what is not there.
    for number in [4, 77] {
        let reply = client.write(number, "No.").await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND);
        assert_eq!(reply.json()["error"], "not_found");
    }
    let signed_out = Client {
        bearer: None,
        ..client
    };
    assert_eq!(
        signed_out.write(2, "No.").await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn what_a_document_said_before_is_kept_at_most_once_a_day() {
    let client = Client::signed_in().await;
    client.created(document(1, None)).await;

    // Nothing is kept of a document that said nothing.
    client.write(1, "One.").await;
    assert!(client.kept().await.is_empty());
    // The first change keeps what it said; saving the same text changes
    // nothing; further changes that day keep nothing more.
    client.write(1, "One. Two.").await;
    client.write(1, "One. Two.").await;
    client.write(1, "One. Two. Three.").await;
    assert_eq!(client.kept().await, ["One."]);

    // A day later the next change keeps what it says by then.
    sqlx::query("UPDATE document_versions SET kept_at = kept_at - interval '25 hours'")
        .execute(&client.database.owner)
        .await
        .unwrap();
    client.write(1, "Four.").await;
    assert_eq!(client.kept().await, ["One.", "One. Two. Three."]);

    // The application itself can neither change nor remove what was kept.
    for sql in [
        "UPDATE document_versions SET body = ''",
        "DELETE FROM document_versions",
        "DELETE FROM documents",
    ] {
        assert!(
            sqlx::query(sql)
                .execute(&client.database.app)
                .await
                .is_err(),
            "{sql}"
        );
    }
}
