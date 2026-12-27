//! Runs the real program, the way the deploy does, and talks to it over TCP.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, ExitStatus, Stdio},
};

struct Server {
    process: Child,
    address: String,
}

impl Server {
    /// Starts the program on `listen` and waits until it says where it listens.
    fn start(listen: &str) -> Server {
        let mut process = Command::new(env!("CARGO_BIN_EXE_om-backend"))
            .env("OM_LISTEN", listen)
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

        Server { process, address }
    }

    fn get(&self, path: &str) -> String {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: om\r\nConnection: close\r\n\r\n"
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

#[test]
fn serves_health_and_exits_cleanly_on_terminate() {
    let server = Server::start("127.0.0.1:0");

    let response = server.get("/health");
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with(r#"{"status":"ok"}"#), "{response}");

    assert!(server.stop_with("-TERM").success());
}

#[test]
fn exits_cleanly_on_interrupt() {
    let server = Server::start("127.0.0.1:0");

    assert!(server.stop_with("-INT").success());
}

#[test]
fn fails_when_the_address_is_not_valid() {
    let output = Command::new(env!("CARGO_BIN_EXE_om-backend"))
        .env("OM_LISTEN", "not an address")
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
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("OM_LISTEN"), "{message}");
}
