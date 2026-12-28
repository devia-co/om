//! Runs the real program, the way the deploy and the owner do, against a real
//! Postgres, and talks to it over TCP.

mod common;

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, ExitStatus, Output, Stdio},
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

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A database prepared the way production is: migrated by the program as the
/// owner, with a password then set for the application role.
struct Prepared {
    server: Server,
}

impl Prepared {
    async fn start() -> Prepared {
        let server = Server::start().await;
        let migrated = run("migrate", &server.owner_url());
        assert!(migrated.status.success(), "{}", stderr(&migrated));
        execute(
            &server.owner().await,
            "ALTER ROLE om_app LOGIN PASSWORD 'app'",
        )
        .await
        .unwrap();
        Prepared { server }
    }

    fn app_url(&self) -> String {
        self.server.url_as("om_app", "app")
    }
}

struct Program {
    process: Child,
    address: String,
}

impl Program {
    /// Starts the server on any free port and waits until it says where it
    /// listens.
    fn start(database_url: &str) -> Program {
        let mut process = Command::new(env!("CARGO_BIN_EXE_om-backend"))
            .env("OM_LISTEN", "127.0.0.1:0")
            .env("OM_DATABASE_URL", database_url)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();

        let mut first_line = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut first_line)
            .unwrap();
        let address = first_line
            .trim()
            .strip_prefix("listening on ")
            .expect("the program announces its address first")
            .to_string();

        Program { process, address }
    }

    /// Sends one HTTP request and returns the whole reply as text.
    fn request(&self, method: &str, path: &str, headers: &str, body: &str) -> String {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: om\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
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

    let server = Program::start(&prepared.app_url());
    let health = server.request("GET", "/health", "", "");
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");
    assert!(health.ends_with(r#"{"status":"ok"}"#), "{health}");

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

    assert!(server.stop_with("-TERM").success());
}

#[tokio::test]
async fn exits_cleanly_on_interrupt() {
    let prepared = Prepared::start().await;
    let server = Program::start(&prepared.app_url());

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
async fn fails_when_the_address_is_not_valid() {
    let prepared = Prepared::start().await;

    let output = Command::new(env!("CARGO_BIN_EXE_om-backend"))
        .env("OM_LISTEN", "not an address")
        .env("OM_DATABASE_URL", prepared.app_url())
        .output()
        .unwrap();

    assert!(!output.status.success());
}

#[test]
fn fails_when_no_address_is_given() {
    let output = Command::new(env!("CARGO_BIN_EXE_om-backend"))
        .env_remove("OM_LISTEN")
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(stderr(&output).contains("OM_LISTEN"), "{}", stderr(&output));
}

#[test]
fn fails_when_no_database_is_given() {
    for command in [None, Some("migrate"), Some("enrol")] {
        let output = Command::new(env!("CARGO_BIN_EXE_om-backend"))
            .args(command)
            .env("OM_LISTEN", "127.0.0.1:0")
            .env_remove("OM_DATABASE_URL")
            .output()
            .unwrap();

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
    let output = Command::new(env!("CARGO_BIN_EXE_om-backend"))
        .env("OM_LISTEN", "127.0.0.1:0")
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
