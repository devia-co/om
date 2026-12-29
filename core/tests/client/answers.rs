//! How the client reads answers the real server gives only when something
//! is wrong around it: no answer at all, a page from something in between,
//! a body cut short. Each is played by a tiny server that says one thing.

use om_core::{
    api::{Client, Error, LARGEST_FILE, hash},
    entry::NewEntry,
};
use time::OffsetDateTime;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::oneshot,
};
use uuid::Uuid;

/// A server that answers one request with `answer`, as written, and tells
/// what the request's first line was.
async fn saying(answer: &'static str) -> (Client, oneshot::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (heard, request) = oneshot::channel();
    tokio::spawn(async move {
        let (mut connection, _) = listener.accept().await.unwrap();
        let mut read = vec![0; 4096];
        let count = connection.read(&mut read).await.unwrap();
        let text = String::from_utf8_lossy(&read[..count]).to_string();
        let _ = heard.send(text.lines().next().unwrap_or_default().to_string());
        connection.write_all(answer.as_bytes()).await.unwrap();
        connection.shutdown().await.unwrap();
    });
    (Client::new(&format!("http://{address}")), request)
}

/// An address where nothing listens.
async fn nobody() -> Client {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    Client::new(&format!("http://{address}"))
}

#[test]
fn a_file_is_addressed_by_the_sha_256_of_its_contents() {
    assert_eq!(
        hash(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hash(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[tokio::test]
async fn no_answer_means_unreachable() {
    let client = nobody().await;

    assert_eq!(client.sign_in("123456").await, Err(Error::Unreachable));
    assert_eq!(
        client.entries("t", None, None).await,
        Err(Error::Unreachable)
    );
    assert_eq!(client.blob("abc", "t").await, Err(Error::Unreachable));
}

#[tokio::test]
async fn a_file_past_the_limit_is_not_even_sent() {
    let client = nobody().await;

    // Nobody is listening, so "too large" can only have been decided here.
    assert_eq!(
        client
            .store(vec![0; LARGEST_FILE + 1], "audio/flac", "t")
            .await,
        Err(Error::TooLarge)
    );
    // At the limit it is sent.
    assert_eq!(
        client.store(vec![0; LARGEST_FILE], "audio/flac", "t").await,
        Err(Error::Unreachable)
    );
}

#[tokio::test]
async fn the_server_finding_a_file_too_large_says_so() {
    let (client, _) = saying("HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\n\r\n").await;

    assert_eq!(
        client.store(vec![1, 2, 3], "audio/flac", "t").await,
        Err(Error::TooLarge)
    );
}

#[tokio::test]
async fn the_timeline_is_asked_for_by_page_and_by_words() {
    let (client, request) = saying(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 27\r\n\r\n{\"entries\":[],\"next\":\"abc\"}",
    )
    .await;

    let page = client
        .entries("t", Some("cursor 1"), Some("café"))
        .await
        .unwrap();

    assert_eq!(page.next.as_deref(), Some("abc"));
    assert_eq!(
        request.await.unwrap(),
        "GET /entries?before=cursor+1&q=caf%C3%A9 HTTP/1.1"
    );
}

#[tokio::test]
async fn answers_that_are_not_the_servers_are_unexpected() {
    // A fault, with a page instead of a reason.
    let (client, _) =
        saying("HTTP/1.1 500 Internal Server Error\r\nContent-Length: 6\r\n\r\n<html>").await;
    assert_eq!(
        client.sign_in("123456").await,
        Err(Error::Unexpected { status: 500 })
    );

    // A fault that does give a reason is still a fault.
    let (client, _) = saying(
        "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: 16\r\n\r\n{\"error\":\"busy\"}",
    )
    .await;
    assert_eq!(
        client.entries("t", None, None).await,
        Err(Error::Unexpected { status: 503 })
    );

    // Success, but not the JSON it should be.
    let (client, _) = saying("HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\nwelcome").await;
    assert_eq!(
        client.sign_in("123456").await,
        Err(Error::Unexpected { status: 200 })
    );

    // JSON, but of another shape: for a session, the timeline and an entry.
    let (client, _) =
        saying("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}")
            .await;
    assert_eq!(
        client.sign_in("123456").await,
        Err(Error::Unexpected { status: 200 })
    );
    let (client, _) =
        saying("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}")
            .await;
    assert_eq!(
        client.entries("t", None, None).await,
        Err(Error::Unexpected { status: 200 })
    );
    let (client, _) = saying(
        "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
    )
    .await;
    let entry = NewEntry {
        id: Uuid::nil(),
        kind: "text".to_string(),
        occurred_at: OffsetDateTime::UNIX_EPOCH,
        blob_hash: None,
        body: Some("x".to_string()),
        parent_id: None,
    };
    assert_eq!(
        client.create_entry(&entry, "t").await,
        Err(Error::Unexpected { status: 201 })
    );

    // A file that stops before its end.
    let (client, _) = saying("HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nonly this").await;
    assert_eq!(
        client.blob("abc", "t").await,
        Err(Error::Unexpected { status: 200 })
    );
}

#[tokio::test]
async fn refusals_are_read_by_status_and_reason() {
    // Closed, without saying for how long.
    let (client, _) = saying(
        "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: 18\r\n\r\n{\"error\":\"locked\"}",
    )
    .await;
    assert_eq!(
        client.sign_in("123456").await,
        Err(Error::Locked {
            retry_after_seconds: 0
        })
    );

    // 429 for another reason is a refusal like any other.
    let (client, _) = saying(
        "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: 16\r\n\r\n{\"error\":\"slow\"}",
    )
    .await;
    assert_eq!(
        client.sign_in("123456").await,
        Err(Error::Refused {
            status: 429,
            reason: "slow".to_string()
        })
    );
}
