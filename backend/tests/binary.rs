//! Runs the real program, the way the deploy and the owner do, against a real
//! Postgres, and talks to it over TCP.

mod common;

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{Arc, Mutex},
};

use common::*;
use time::OffsetDateTime;
use totp_rs::Totp;

/// Runs `om-backend <command>` to the end against the database at `url`.
fn run(command: &str, url: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_om-backend"))
        .arg(command)
        .env("OM_DATABASE_URL", url)
        .output()
        .unwrap()
}

/// A password of the kind the deploy generates: long, letters and digits.
/// A short spoken recording, and the smallest Whisper model to transcribe
/// it with (`scripts/fetch-test-model.sh` downloads it).
const ENGLISH: &[u8] = include_bytes!("fixtures/english-44k-mono.flac");

const APP_PASSWORD: &str = "Zx81Spectrum48kAmstradCpc464Msx2";

/// Runs `om-backend app-password` against the database at `url`.
fn set_app_password(url: &str, password: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_om-backend"))
        .arg("app-password")
        .env("OM_DATABASE_URL", url)
        .env("OM_APP_PASSWORD", password)
        .output()
        .unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A database prepared the way production is: migrated by the program as the
/// owner, with a password then set for the application role.
struct Prepared {
    server: Server,
    storage: Storage,
}

impl Prepared {
    async fn start() -> Prepared {
        let server = Server::start().await;
        let migrated = run("migrate", &server.owner_url());
        assert!(migrated.status.success(), "{}", stderr(&migrated));
        let allowed = set_app_password(&server.owner_url(), APP_PASSWORD);
        assert!(allowed.status.success(), "{}", stderr(&allowed));
        let storage = Storage::start().await;
        Prepared { server, storage }
    }

    fn app_url(&self) -> String {
        self.server.url_as("om_app", APP_PASSWORD)
    }

    /// The server program, set up to use this database and file store but
    /// not yet started.
    fn server_command(&self) -> Command {
        let mut command = server_command();
        command
            .env("OM_DATABASE_URL", self.app_url())
            .env("OM_BLOB_ENDPOINT", &self.storage.endpoint);
        command
    }
}

/// The server program with every setting except the addresses of the
/// database and of the file store.
fn server_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_om-backend"));
    command
        .env("OM_LISTEN", "127.0.0.1:0")
        .env("OM_BLOB_ENDPOINT", "http://127.0.0.1:9")
        .env("OM_BLOB_REGION", Storage::REGION)
        .env("OM_BLOB_BUCKET", Storage::BUCKET)
        .env("OM_BLOB_KEY_ID", Storage::KEY_ID)
        .env("OM_BLOB_KEY", Storage::KEY)
        .env_remove("OM_WHISPER_MODEL")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .env_remove("ANTHROPIC_PROFILE")
        .env_remove("ANTHROPIC_BASE_URL")
        .env_remove("OM_READER_MODEL")
        .env_remove("OM_DATABASE_URL");
    command
}

struct Program {
    process: Child,
    address: String,
    /// What it said about reading pictures when it started.
    reading: String,
}

impl Program {
    /// Starts the server on any free port and waits until it says where it
    /// listens.
    fn start(prepared: &Prepared) -> Program {
        Program::start_command(prepared.server_command()).0
    }

    /// Starts `command` and waits until it says where it listens. Also
    /// returns the line it prints next, about transcription; the one after,
    /// about reading pictures, is kept in `reading`.
    fn start_command(mut command: Command) -> (Program, String) {
        // What the program says is wrong goes to a file, so that a start
        // that fails can be explained. A pipe nobody reads would fill up.
        static STARTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let complaints =
            std::env::temp_dir().join(format!("om-backend-{}-{number}.err", std::process::id()));
        let mut process = command
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(&complaints).unwrap())
            .spawn()
            .unwrap();

        let mut output = BufReader::new(process.stdout.take().unwrap());
        let mut first_line = String::new();
        output.read_line(&mut first_line).unwrap();
        let Some(address) = first_line.trim().strip_prefix("listening on ") else {
            let ended = process.wait().unwrap();
            let said = std::fs::read_to_string(&complaints).unwrap_or_default();
            panic!(
                "the program did not announce its address: it printed {first_line:?}, ended with {ended}, and complained:\n{said}"
            );
        };
        let address = address.to_string();
        let mut second_line = String::new();
        output.read_line(&mut second_line).unwrap();

        let mut third_line = String::new();
        output.read_line(&mut third_line).unwrap();

        let program = Program {
            process,
            address,
            reading: third_line.trim().to_string(),
        };
        (program, second_line.trim().to_string())
    }

    /// Sends one HTTP request and returns the whole reply, as bytes.
    fn request_bytes(&self, method: &str, path: &str, headers: &str, body: &[u8]) -> Vec<u8> {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: om\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        response
    }

    /// Sends one HTTP request and returns the whole reply as text.
    fn request(&self, method: &str, path: &str, headers: &str, body: &str) -> String {
        String::from_utf8(self.request_bytes(method, path, headers, body.as_bytes())).unwrap()
    }

    /// Sends a Unix signal, as `docker stop` or Ctrl-C would, and waits for exit.
    fn stop_with(mut self, signal: &str) -> ExitStatus {
        let sent = Command::new("kill")
            .args([signal, &self.process.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        self.process.wait().unwrap()
    }
}

/// A test that fails partway must not leave its server running: under
/// mutation testing, where failing is the point, they piled up by the dozen.
impl Drop for Program {
    fn drop(&mut self) {
        // Already stopped, when the test did so itself: then neither matters.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[tokio::test]
async fn the_owner_enrols_signs_in_and_the_server_stops_cleanly_on_terminate() {
    let prepared = Prepared::start().await;

    // The owner runs `enrol` once and gives what it prints to their phone.
    let enrolled = run("enrol", &prepared.server.owner_url());
    assert!(enrolled.status.success(), "{}", stderr(&enrolled));
    let shown = String::from_utf8(enrolled.stdout).unwrap();
    assert!(shown.contains('█'), "a QR code is drawn");
    assert!(shown.contains("by hand: "), "{shown}");
    let address = shown
        .lines()
        .find_map(|line| line.strip_prefix("The same, as an address: "))
        .expect("the address is printed");
    let phone = Totp::from_url(address).unwrap();

    let server = Program::start(&prepared);
    let health = server.request("GET", "/health", "", "");
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");
    assert!(
        health.ends_with(r#"{"status":"ok","version":"dev"}"#),
        "{health}"
    );

    // The code on the phone signs in.
    let code = phone.generate(OffsetDateTime::now_utc().unix_timestamp() as u64);
    let signed_in = server.request(
        "POST",
        "/session",
        "Content-Type: application/json\r\n",
        &format!(r#"{{"code":"{code}"}}"#),
    );
    assert!(signed_in.starts_with("HTTP/1.1 201"), "{signed_in}");
    let token = signed_in
        .rsplit_once(r#"{"token":""#)
        .expect("a token is returned")
        .1
        .trim_end_matches(r#""}"#);

    // The token opens what is behind sign-in; no token does not.
    let with_token = server.request(
        "GET",
        "/session",
        &format!("Authorization: Bearer {token}\r\n"),
        "",
    );
    assert!(with_token.starts_with("HTTP/1.1 204"), "{with_token}");
    let without = server.request("GET", "/session", "", "");
    assert!(without.starts_with("HTTP/1.1 401"), "{without}");

    // A recording goes up, becomes an entry, shows in the timeline and
    // comes back down unchanged.
    let authorization = format!("Authorization: Bearer {token}\r\n");
    let hash = "cceba6ffb6bcdc54a2b8061ecb7961b6b4a59fdd2f3c8636d8ec30c343d6a7a8";
    let uploaded = server.request_bytes(
        "PUT",
        &format!("/blobs/{hash}"),
        &format!("{authorization}Content-Type: audio/flac\r\n"),
        ONE_SECOND,
    );
    assert!(
        uploaded.starts_with(b"HTTP/1.1 201"),
        "{}",
        String::from_utf8_lossy(&uploaded)
    );
    let created = server.request(
        "POST",
        "/entries",
        &format!("{authorization}Content-Type: application/json\r\n"),
        &format!(
            r#"{{"id":"019b0000-0000-7000-8000-000000000001","kind":"voice","occurred_at":"2026-12-27T10:00:00Z","blob_hash":"{hash}"}}"#
        ),
    );
    assert!(created.starts_with("HTTP/1.1 201"), "{created}");
    let timeline = server.request("GET", "/entries", &authorization, "");
    assert!(timeline.starts_with("HTTP/1.1 200"), "{timeline}");
    assert!(
        timeline.contains(r#""id":"019b0000-0000-7000-8000-000000000001""#),
        "{timeline}"
    );
    assert!(
        timeline.contains(r#""transcription":"waiting""#),
        "{timeline}"
    );
    let audio = server.request_bytes("GET", &format!("/blobs/{hash}"), &authorization, b"");
    assert!(audio.starts_with(b"HTTP/1.1 200"));
    assert!(
        audio.ends_with(ONE_SECOND),
        "the audio comes back byte for byte"
    );

    assert!(server.stop_with("-TERM").success());
}

#[tokio::test]
async fn a_recording_sent_to_the_server_is_transcribed_in_the_background() {
    let prepared = Prepared::start().await;
    let enrolled = run("enrol", &prepared.server.owner_url());
    let shown = String::from_utf8(enrolled.stdout).unwrap();
    let address = shown
        .lines()
        .find_map(|line| line.strip_prefix("The same, as an address: "))
        .expect("the address is printed");
    let phone = Totp::from_url(address).unwrap();

    let mut command = prepared.server_command();
    command.env("OM_WHISPER_MODEL", test_model());
    let (server, said) = Program::start_command(command);
    assert_eq!(said, "transcribing with whisper.cpp ggml-tiny-q5_1");

    let code = phone.generate(OffsetDateTime::now_utc().unix_timestamp() as u64);
    let signed_in = server.request(
        "POST",
        "/session",
        "Content-Type: application/json\r\n",
        &format!(r#"{{"code":"{code}"}}"#),
    );
    let token = signed_in
        .rsplit_once(r#"{"token":""#)
        .expect("a token is returned")
        .1
        .trim_end_matches(r#""}"#);
    let authorization = format!("Authorization: Bearer {token}\r\n");

    let hash = "c2b975157c77f94807080f076dc555f78a9bfe954203e80ef9a657a282bf6a76";
    let uploaded = server.request_bytes(
        "PUT",
        &format!("/blobs/{hash}"),
        &format!("{authorization}Content-Type: audio/flac\r\n"),
        ENGLISH,
    );
    assert!(
        uploaded.starts_with(b"HTTP/1.1 201"),
        "{}",
        String::from_utf8_lossy(&uploaded)
    );
    let created = server.request(
        "POST",
        "/entries",
        &format!("{authorization}Content-Type: application/json\r\n"),
        &format!(
            r#"{{"id":"019b0000-0000-7000-8000-000000000002","kind":"voice","occurred_at":"2026-12-28T10:00:00Z","blob_hash":"{hash}"}}"#
        ),
    );
    assert!(created.starts_with("HTTP/1.1 201"), "{created}");

    // The worker looks for work every two seconds and the smallest model
    // needs about one for this recording.
    let mut timeline = String::new();
    for _ in 0..120 {
        timeline = server.request("GET", "/entries", &authorization, "");
        if timeline.contains(r#""transcription":"done""#) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let shown = timeline.to_lowercase();
    assert!(shown.contains("thinking about the project"), "{timeline}");
    assert!(shown.contains(r#""language":"en""#), "{timeline}");
    assert!(
        timeline.contains(r#""model":"whisper.cpp ggml-tiny-q5_1""#),
        "{timeline}"
    );

    assert!(server.stop_with("-TERM").success());
}

#[tokio::test]
async fn says_that_transcription_is_off_when_no_model_is_given() {
    let prepared = Prepared::start().await;

    let (server, said) = Program::start_command(prepared.server_command());

    assert_eq!(said, "transcription is off: OM_WHISPER_MODEL is not set");
    assert_eq!(
        server.reading,
        "reading pictures is off: ANTHROPIC_API_KEY is not set"
    );
    assert!(server.stop_with("-TERM").success());
    // A key that is empty is no key.
    let mut command = prepared.server_command();
    command.env("ANTHROPIC_API_KEY", "");
    let (server, _) = Program::start_command(command);
    assert_eq!(
        server.reading,
        "reading pictures is off: ANTHROPIC_API_KEY is not set"
    );
    assert!(server.stop_with("-TERM").success());
}

/// Something that answers on this machine as the Claude API would, always
/// with `seen`, and keeps what it was asked. Returns its address.
fn stand_in_for_claude(seen: serde_json::Value) -> (String, Arc<Mutex<Vec<String>>>) {
    // The reply arrives as a stream of events: the message opens empty,
    // its text follows, and the reason it stopped comes last.
    let mut message =
        serde_json::to_value(anthropic::types::beta::messages::BetaMessage::mock("")).unwrap();
    message["content"] = serde_json::json!([]);
    let events = [
        serde_json::json!({ "type": "message_start", "message": message }),
        serde_json::json!({ "type": "content_block_start", "index": 0,
                            "content_block": { "type": "text", "text": "" } }),
        serde_json::json!({ "type": "content_block_delta", "index": 0,
                            "delta": { "type": "text_delta", "text": seen.to_string() } }),
        serde_json::json!({ "type": "content_block_stop", "index": 0 }),
        serde_json::json!({ "type": "message_delta",
                            "delta": { "stop_reason": "end_turn", "stop_sequence": null },
                            "usage": { "output_tokens": 1 } }),
        serde_json::json!({ "type": "message_stop" }),
    ];
    let reply: String = events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let heard = asked.clone();
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            let mut connection = connection.unwrap();
            // The headers, then as many bytes of body as they announce.
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") {
                connection.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            let headers = String::from_utf8_lossy(&request).to_lowercase();
            let length: usize = headers
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .expect("a request with a body")
                .trim()
                .parse()
                .unwrap();
            let mut body = vec![0u8; length];
            connection.read_exact(&mut body).unwrap();
            heard
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&body).into_owned());
            write!(
                connection,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
        }
    });
    (address, asked)
}

#[tokio::test]
async fn a_picture_sent_to_the_server_is_read_in_the_background() {
    let prepared = Prepared::start().await;
    let enrolled = run("enrol", &prepared.server.owner_url());
    let shown = String::from_utf8(enrolled.stdout).unwrap();
    let address = shown
        .lines()
        .find_map(|line| line.strip_prefix("The same, as an address: "))
        .expect("the address is printed");
    let phone = Totp::from_url(address).unwrap();
    let (claude, asked) = stand_in_for_claude(serde_json::json!({
        "description": "A whiteboard with one box.",
        "is_diagram": true,
        "shapes": [{ "id": "a", "left": 4, "top": 4, "right": 40, "bottom": 30, "outline": "rectangle",
                     "lines": ["Platypus"], "group": false, "dashed": false, "fill": "", "stroke": "" }],
        "links": [], "texts": [], "doubts": [],
    }));

    let mut command = prepared.server_command();
    command
        .env("ANTHROPIC_API_KEY", "not-a-real-key")
        .env("ANTHROPIC_BASE_URL", &claude)
        .env("OM_READER_MODEL", "claude-test-reader");
    let (server, _) = Program::start_command(command);
    assert_eq!(server.reading, "reading pictures with claude-test-reader");

    let code = phone.generate(OffsetDateTime::now_utc().unix_timestamp() as u64);
    let signed_in = server.request(
        "POST",
        "/session",
        "Content-Type: application/json\r\n",
        &format!(r#"{{"code":"{code}"}}"#),
    );
    let token = signed_in
        .rsplit_once(r#"{"token":""#)
        .expect("a token is returned")
        .1
        .trim_end_matches(r#""}"#);
    let authorization = format!("Authorization: Bearer {token}\r\n");

    let mut picture = Vec::new();
    image::DynamicImage::new_rgb8(64, 48)
        .write_to(
            &mut std::io::Cursor::new(&mut picture),
            image::ImageFormat::Png,
        )
        .unwrap();
    let hash: String = <sha2::Sha256 as sha2::Digest>::digest(&picture)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let uploaded = server.request_bytes(
        "PUT",
        &format!("/blobs/{hash}"),
        &format!("{authorization}Content-Type: image/png\r\n"),
        &picture,
    );
    assert!(
        uploaded.starts_with(b"HTTP/1.1 201"),
        "{}",
        String::from_utf8_lossy(&uploaded)
    );
    let created = server.request(
        "POST",
        "/entries",
        &format!("{authorization}Content-Type: application/json\r\n"),
        &format!(
            r#"{{"id":"019b0000-0000-7000-8000-000000000003","kind":"image","occurred_at":"2026-12-30T10:00:00Z","blob_hash":"{hash}"}}"#
        ),
    );
    assert!(created.starts_with("HTTP/1.1 201"), "{created}");

    // The worker looks for work every two seconds.
    let mut timeline = String::new();
    for _ in 0..120 {
        timeline = server.request("GET", "/entries", &authorization, "");
        if timeline.contains(r#""reading":"done""#) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    assert!(
        timeline.contains(r#""text":"A whiteboard with one box.""#),
        "{timeline}"
    );
    assert!(
        timeline.contains(r#""model":"claude-test-reader""#),
        "{timeline}"
    );
    assert!(timeline.contains(r#""lines":["Platypus"]"#), "{timeline}");
    assert!(timeline.contains(r#""size":[64.0,48.0]"#), "{timeline}");
    // The word on the box finds the picture.
    let found = server.request("GET", "/entries?q=platypus", &authorization, "");
    assert!(
        found.contains("019b0000-0000-7000-8000-000000000003"),
        "{found}"
    );
    // One question was asked, of the model that was named.
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0].contains(r#""model":"claude-test-reader""#),
        "{}",
        &asked[0][..200]
    );
    drop(asked);

    assert!(server.stop_with("-TERM").success());

    // Asked to read everything again, the picture waits once more.
    let again = Command::new(env!("CARGO_BIN_EXE_om-backend"))
        .arg("read-again")
        .env("OM_DATABASE_URL", prepared.app_url())
        .output()
        .unwrap();
    assert!(again.status.success(), "{}", stderr(&again));
    assert_eq!(
        String::from_utf8_lossy(&again.stdout),
        "1 pictures will be read again\n"
    );
    let (server, _) = Program::start_command(prepared.server_command());
    let timeline = server.request("GET", "/entries", &authorization, "");
    assert!(timeline.contains(r#""reading":"waiting""#), "{timeline}");
    // What was read before is still shown until the new reading is done.
    assert!(
        timeline.contains(r#""text":"A whiteboard with one box.""#),
        "{timeline}"
    );
    assert!(server.stop_with("-TERM").success());
}

#[tokio::test]
async fn fails_when_the_model_cannot_be_loaded() {
    let prepared = Prepared::start().await;

    let output = prepared
        .server_command()
        .env("OM_WHISPER_MODEL", "/nowhere/ggml-missing.bin")
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "it must not start listening");
}

#[tokio::test]
async fn exits_cleanly_on_interrupt() {
    let prepared = Prepared::start().await;
    let server = Program::start(&prepared);

    assert!(server.stop_with("-INT").success());
}

#[tokio::test]
async fn migrating_twice_is_harmless() {
    let prepared = Prepared::start().await;

    let again = run("migrate", &prepared.server.owner_url());

    assert!(again.status.success(), "{}", stderr(&again));
    assert!(String::from_utf8_lossy(&again.stdout).contains("up to date"));
}

#[tokio::test]
async fn the_application_role_can_neither_enrol_nor_migrate() {
    let prepared = Prepared::start().await;

    let enrolled = run("enrol", &prepared.app_url());
    assert!(!enrolled.status.success());
    assert!(
        stderr(&enrolled).contains("permission denied"),
        "{}",
        stderr(&enrolled)
    );
    assert!(enrolled.stdout.is_empty(), "no secret is shown");

    // A second server, never migrated, where om_app would have to create
    // the tables itself.
    let fresh = Server::start().await;
    execute(
        &fresh.owner().await,
        "CREATE ROLE om_app LOGIN PASSWORD 'app'",
    )
    .await
    .unwrap();
    let migrated = run("migrate", &fresh.url_as("om_app", "app"));
    assert!(!migrated.status.success());
}

#[tokio::test]
async fn the_application_role_cannot_sign_in_until_it_is_given_a_password() {
    let server = Server::start().await;
    assert!(run("migrate", &server.owner_url()).status.success());
    let url = server.url_as("om_app", APP_PASSWORD);
    assert!(sqlx::PgPool::connect(&url).await.is_err());

    let allowed = set_app_password(&server.owner_url(), APP_PASSWORD);
    assert!(allowed.status.success(), "{}", stderr(&allowed));
    assert_eq!(
        String::from_utf8_lossy(&allowed.stdout),
        "the application role can sign in\n"
    );
    let app = sqlx::PgPool::connect(&url).await.unwrap();
    assert_eq!(count(&app, "entries").await, 0);

    // Every deploy sets it again.
    let again = set_app_password(&server.owner_url(), APP_PASSWORD);
    assert!(again.status.success(), "{}", stderr(&again));
    assert!(sqlx::PgPool::connect(&url).await.is_ok());
}

#[tokio::test]
async fn refuses_a_password_that_could_not_be_written_into_a_statement_safely() {
    let server = Server::start().await;
    assert!(run("migrate", &server.owner_url()).status.success());
    let short = "abc123";
    let quoted = "Zx81Spectrum48kAmstradCpc464Msx2' SUPERUSER PASSWORD 'x";
    for password in [short, quoted] {
        let refused = set_app_password(&server.owner_url(), password);
        assert!(!refused.status.success());
        assert!(
            stderr(&refused).contains("at least 32 characters, letters and digits only"),
            "{}",
            stderr(&refused)
        );
    }
    let owner = server.owner().await;
    let row = sqlx::query("SELECT rolcanlogin, rolsuper FROM pg_roles WHERE rolname = 'om_app'")
        .fetch_one(&owner)
        .await
        .unwrap();
    use sqlx::Row;
    assert!(!row.get::<bool, _>("rolcanlogin"));
    assert!(!row.get::<bool, _>("rolsuper"));
}

#[tokio::test]
async fn the_application_role_cannot_change_its_own_way_in() {
    let prepared = Prepared::start().await;
    let other = "Msx2Zx81Spectrum48kAmstradCpc464";
    let refused = set_app_password(&prepared.app_url(), other);
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("permission denied"),
        "{}",
        stderr(&refused)
    );
    let url = prepared.server.url_as("om_app", other);
    assert!(sqlx::PgPool::connect(&url).await.is_err());
}

#[test]
fn fails_when_no_application_password_is_given() {
    let output = run("app-password", "postgres://nobody@127.0.0.1:1/none");
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("set OM_APP_PASSWORD"),
        "{}",
        stderr(&output)
    );
}

#[tokio::test]
async fn fails_when_the_address_is_not_valid() {
    let prepared = Prepared::start().await;

    let output = prepared
        .server_command()
        .env("OM_LISTEN", "not an address")
        .output()
        .unwrap();

    assert!(!output.status.success());
}

#[test]
fn fails_when_no_address_is_given() {
    let output = server_command().env_remove("OM_LISTEN").output().unwrap();

    assert!(!output.status.success());
    assert!(stderr(&output).contains("OM_LISTEN"), "{}", stderr(&output));
}

#[test]
fn fails_when_a_file_store_setting_is_missing() {
    for name in [
        "OM_BLOB_ENDPOINT",
        "OM_BLOB_REGION",
        "OM_BLOB_BUCKET",
        "OM_BLOB_KEY_ID",
        "OM_BLOB_KEY",
    ] {
        let output = server_command().env_remove(name).output().unwrap();

        assert!(!output.status.success(), "{name}");
        assert!(
            stderr(&output).contains(&format!("set {name} to")),
            "{name}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn fails_when_the_file_store_address_makes_no_sense() {
    let output = server_command()
        .env("OM_BLOB_ENDPOINT", "not an address")
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "it never claims to be listening");
}

#[test]
fn fails_when_no_database_is_given() {
    let commands: [&[&str]; 3] = [&[], &["migrate"], &["enrol"]];
    for command in commands {
        let output = server_command().args(command).output().unwrap();

        assert!(!output.status.success(), "{command:?}");
        assert!(
            stderr(&output).contains("OM_DATABASE_URL"),
            "{command:?}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn fails_when_the_database_cannot_be_reached() {
    let output = server_command()
        .env(
            "OM_DATABASE_URL",
            "postgres://nobody:secret-word@127.0.0.1:9/none",
        )
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "it never claims to be listening");
    assert!(
        !stderr(&output).contains("secret-word"),
        "the password is not echoed"
    );
}

#[test]
fn refuses_a_command_it_does_not_know() {
    let output = run("destroy", "postgres://unused");

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("unknown command: destroy"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn prints_the_page_of_the_api_that_is_kept_in_the_repository() {
    let output = Command::new(env!("CARGO_BIN_EXE_om-backend"))
        .arg("api-page")
        .env_remove("OM_LISTEN")
        .env_remove("OM_DATABASE_URL")
        .output()
        .unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        String::from_utf8(output.stdout).unwrap() == include_str!("../../docs/api/index.html"),
        "docs/api/index.html is out of date: run `cargo run -- api-page > ../docs/api/index.html` in backend/"
    );
}

#[test]
fn prints_the_description_of_the_api_that_is_kept_in_the_repository() {
    let output = Command::new(env!("CARGO_BIN_EXE_om-backend"))
        .arg("openapi")
        .env_remove("OM_LISTEN")
        .env_remove("OM_DATABASE_URL")
        .output()
        .unwrap();

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        include_str!("../../docs/api/openapi.json"),
        "docs/api/openapi.json is out of date: run `cargo run -- openapi > ../docs/api/openapi.json` in backend/"
    );
}
