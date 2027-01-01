//! How the client reads answers the real server gives only when something
//! is wrong around it: no answer at all, a page from something in between,
//! a body cut short. Each is played by a tiny server that says one thing.

use om_core::{
    api::{Client, Error, LARGEST_FILE, hash},
    entry::{Diagram, Label, Link, NewEntry, Point, Shape},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::oneshot,
};

/// A server that answers one request with `answer`, as written, and tells
/// what the request's first line was. Returns its address.
pub async fn listening(answer: &'static str) -> (String, oneshot::Receiver<String>) {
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
    (format!("http://{address}"), request)
}

async fn saying(answer: &'static str) -> (Client, oneshot::Receiver<String>) {
    let (address, request) = listening(answer).await;
    (Client::new(address), request)
}

/// An address where nothing listens.
pub async fn nowhere() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{address}")
}

async fn nobody() -> Client {
    Client::new(nowhere().await)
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

#[test]
fn an_error_has_words_for_a_log() {
    assert_eq!(Error::WrongCode.to_string(), "WrongCode");
    assert_eq!(
        Error::Refused {
            status: 422,
            reason: "not_flac".to_string()
        }
        .to_string(),
        r#"Refused { status: 422, reason: "not_flac" }"#
    );
}

#[tokio::test]
async fn no_answer_means_unreachable() {
    let client = nobody().await;

    assert_eq!(
        client.sign_in("123456".into()).await,
        Err(Error::Unreachable)
    );
    assert_eq!(
        client.entries("t".into(), None, None).await,
        Err(Error::Unreachable)
    );
    assert_eq!(
        client.blob("abc".into(), "t".into()).await,
        Err(Error::Unreachable)
    );
}

#[tokio::test]
async fn a_file_past_the_limit_is_not_even_sent() {
    let client = nobody().await;

    // Nobody is listening, so "too large" can only have been decided here.
    assert_eq!(
        client
            .store(vec![0; LARGEST_FILE + 1], "audio/flac".into(), "t".into())
            .await,
        Err(Error::TooLarge)
    );
    // At the limit it is sent.
    assert_eq!(
        client
            .store(vec![0; LARGEST_FILE], "audio/flac".into(), "t".into())
            .await,
        Err(Error::Unreachable)
    );
}

#[tokio::test]
async fn the_server_finding_a_file_too_large_says_so() {
    let (client, _) = saying("HTTP/1.1 413 Payload Too Large\r\nContent-Length: 0\r\n\r\n").await;

    assert_eq!(
        client
            .store(vec![1, 2, 3], "audio/flac".into(), "t".into())
            .await,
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
        .entries("t".into(), Some("cursor 1".into()), Some("café".into()))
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
        client.sign_in("123456".into()).await,
        Err(Error::Unexpected { status: 500 })
    );

    // A fault that does give a reason is still a fault.
    let (client, _) = saying(
        "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: 16\r\n\r\n{\"error\":\"busy\"}",
    )
    .await;
    assert_eq!(
        client.entries("t".into(), None, None).await,
        Err(Error::Unexpected { status: 503 })
    );

    // Success, but not the JSON it should be.
    let (client, _) = saying("HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\nwelcome").await;
    assert_eq!(
        client.sign_in("123456".into()).await,
        Err(Error::Unexpected { status: 200 })
    );

    // JSON, but of another shape: for a session, the timeline and an entry.
    let (client, _) =
        saying("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}")
            .await;
    assert_eq!(
        client.sign_in("123456".into()).await,
        Err(Error::Unexpected { status: 200 })
    );
    let (client, _) =
        saying("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}")
            .await;
    assert_eq!(
        client.entries("t".into(), None, None).await,
        Err(Error::Unexpected { status: 200 })
    );
    let (client, _) = saying(
        "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}",
    )
    .await;
    let entry = NewEntry {
        id: "019b0000-0000-7000-8000-000000000001".to_string(),
        kind: "text".to_string(),
        occurred_at: 0,
        blob_hash: None,
        body: Some("x".to_string()),
        parent_id: None,
        link: None,
        span: None,
    };
    assert_eq!(
        client.create_entry(entry, "t".into()).await,
        Err(Error::Unexpected { status: 201 })
    );

    // A file that stops before its end.
    let (client, _) = saying("HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nonly this").await;
    assert_eq!(
        client.blob("abc".into(), "t".into()).await,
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
        client.sign_in("123456".into()).await,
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
        client.sign_in("123456".into()).await,
        Err(Error::Refused {
            status: 429,
            reason: "slow".to_string()
        })
    );
}

#[test]
fn a_moment_is_milliseconds_here_and_text_for_the_server() {
    let entry = |occurred_at| NewEntry {
        id: "019b0000-0000-7000-8000-000000000001".to_string(),
        kind: "text".to_string(),
        occurred_at,
        blob_hash: None,
        body: Some("x".to_string()),
        parent_id: None,
        link: None,
        span: None,
    };
    let sent = |occurred_at| serde_json::to_value(entry(occurred_at)).unwrap();

    assert_eq!(
        sent(1_798_556_400_250),
        serde_json::json!({
            "id": "019b0000-0000-7000-8000-000000000001",
            "kind": "text",
            "occurred_at": "2026-12-29T15:00:00.25Z",
            "body": "x",
        })
    );
    assert_eq!(sent(0)["occurred_at"], "1970-01-01T00:00:00Z");
    assert_eq!(sent(-1)["occurred_at"], "1969-12-31T23:59:59.999Z");
    // Text holds the years 0 to 9999: anything beyond is the nearest of them.
    assert_eq!(sent(i64::MAX)["occurred_at"], "9999-12-31T23:59:59.999Z");
    assert_eq!(sent(i64::MIN)["occurred_at"], "0000-01-01T00:00:00Z");
}

#[tokio::test]
async fn a_moment_the_server_writes_is_read_to_the_millisecond() {
    let (client, _) = saying(concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 250\r\n\r\n",
        r#"{"entries":[{"id":"019b0000-0000-7000-8000-000000000001","kind":"text","#,
        r#""occurred_at":"2026-12-29T16:00:00.250999+01:00","recorded_at":"1970-01-01T00:00:00Z","#,
        r#""body":"x","parent_id":null,"blob":null,"transcript":null,"transcription":null}],"next":null}"#,
    ))
    .await;

    let page = client.entries("t".into(), None, None).await.unwrap();

    assert_eq!(page.entries[0].occurred_at, 1_798_556_400_250);
    assert_eq!(page.entries[0].recorded_at, 0);
}

#[tokio::test]
async fn the_language_a_transcript_was_heard_in_is_read_when_the_model_says() {
    let entry = |number: u8, transcript: &str| {
        format!(
            concat!(
                r#"{{"id":"019b0000-0000-7000-8000-00000000000{}","kind":"voice","#,
                r#""occurred_at":"1970-01-01T00:00:00Z","recorded_at":"1970-01-01T00:00:00Z","#,
                r#""blob":null,"transcript":{},"transcription":"done"}}"#
            ),
            number, transcript
        )
    };
    let body = format!(
        r#"{{"entries":[{},{},{}],"next":null}}"#,
        entry(
            1,
            r#"{"text":"Olá","model":"m","detail":{"language":"pt","segments":[]}}"#
        ),
        // A detail of another shape, and none at all: the entry is still read.
        entry(2, r#"{"text":"Hello","model":"m","detail":[1]}"#),
        entry(3, r#"{"text":"Hallo","model":"m"}"#),
    );
    let answer = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    // Kept for as long as the test runs, which is what the listener asks.
    let (client, _) = saying(answer.leak()).await;

    let page = client.entries("t".into(), None, None).await.unwrap();

    let heard = |index: usize| page.entries[index].transcript.clone().unwrap().language;
    assert_eq!(heard(0).as_deref(), Some("pt"));
    assert_eq!((heard(1), heard(2)), (None, None));
    assert_eq!(page.entries[0].transcript.as_ref().unwrap().text, "Olá");
}

/// The diagram of the one picture a server answers with.
async fn drawn(diagram: &str) -> Diagram {
    let body = format!(
        concat!(
            r#"{{"entries":[{{"id":"019b0000-0000-7000-8000-000000000001","kind":"image","#,
            r#""occurred_at":"1970-01-01T00:00:00Z","recorded_at":"1970-01-01T00:00:10Z","#,
            r#""blob":null,"transcript":null,"transcription":null,"reading":"done","#,
            r#""description":{{"text":"A sketch.","model":"reader-1","diagram":{}}}}}],"next":null}}"#
        ),
        diagram
    );
    let answer = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let (client, _) = saying(answer.leak()).await;
    let page = client.entries("t".into(), None, None).await.unwrap();
    let description = page.entries[0].description.clone().unwrap();
    description.diagram.unwrap()
}

#[tokio::test]
async fn the_words_of_a_diagram_are_sized_to_fit_where_they_were() {
    let near = |size: f32, wanted: f32| (size - wanted).abs() < 0.01;

    // Boxes with words say how large words are: the size that fits the
    // middle one of them. A letter is taken as 0.57 of its height wide and
    // a line as 1.25 of it tall, with a little room left over.
    let boxes = drawn(concat!(
        r##"{"size":[1000.0,500.0],"shapes":["##,
        r##"{"id":"hall","at":[5.0,0.0,15.0,400.0],"outline":"rectangle","lines":["A very long title here"],"group":true},"##,
        // As large as its width allows, as its height allows, and far
        // larger than either: the middle one of the three is the usual.
        r##"{"id":"kettle","at":[100.0,100.0,150.0,200.0],"outline":"rectangle","lines":["Kettle"]},"##,
        r##"{"id":"teapot","at":[100.0,100.0,300.0,140.0],"outline":"rectangle","lines":["Teapot","green"]},"##,
        r##"{"id":"table","at":[100.0,100.0,500.0,400.0],"outline":"rectangle","lines":["x"]},"##,
        r##"{"id":"upside","at":[50.0,50.0,10.0,10.0],"outline":"rectangle","lines":["down"]}],"##,
        r##""texts":[{"at":[1.0,1.0],"width":57.0,"text":"0123456789"},"##,
        r##"{"at":[1.0,1.0],"width":500.0,"text":"ab"},"##,
        r##"{"at":[1.0,1.0],"text":"loose"}]}"##,
    ))
    .await;
    let sizes: Vec<f32> = boxes.shapes.iter().map(|shape| shape.text_size).collect();
    assert!(near(boxes.text_size, 13.6), "{}", boxes.text_size);
    // A title no wider than its group; words that fill their box across,
    // and down; words in a large box no more than a fifth larger than the
    // rest; and none at all in a box drawn inside out.
    assert!(near(sizes[0], 0.7177), "{sizes:?}");
    assert!(near(sizes[1], 13.158) && near(sizes[2], 13.6), "{sizes:?}");
    assert!(near(sizes[3], 16.32), "{sizes:?}");
    assert_eq!(sizes[4], 0.0);

    // Words on a dark fill are written in white. Dark is under half as
    // bright as white, green counting most and blue least.
    let fills = [
        ("#808080", false),
        ("#7f7f7f", true),
        ("#ff8000", false),
        ("#00ff00", false),
        ("#7070ff", false),
        ("#0000ff", true),
        ("#ff0000", true),
    ];
    let filled: Vec<String> = fills
        .iter()
        .map(|(fill, _)| {
            format!(
                r##"{{"id":"a","at":[0.0,0.0,1.0,1.0],"outline":"rectangle","fill":"{fill}"}}"##
            )
        })
        .collect();
    let shades = drawn(&format!(
        r##"{{"size":[10.0,10.0],"shapes":[{}]}}"##,
        filled.join(",")
    ))
    .await;
    let light: Vec<bool> = shades
        .shapes
        .iter()
        .map(|shape| shape.light_words)
        .collect();
    assert_eq!(light, fills.map(|(_, dark)| dark));
    // Loose words are as wide as they were in the picture, a heading at
    // most two and a half times the rest, and the usual size when the
    // reader did not say.
    let loose: Vec<f32> = boxes.texts.iter().map(|label| label.size).collect();
    assert!(
        near(loose[0], 10.0) && near(loose[1], 34.0) && near(loose[2], 13.6),
        "{loose:?}"
    );

    // With no words in boxes, loose words that were measured say it.
    let measured = drawn(concat!(
        r##"{"size":[100.0,100.0],"texts":[{"at":[1.0,1.0],"width":5.7,"text":"0123456789"},"##,
        r##"{"at":[1.0,1.0],"text":"unmeasured"}]}"##,
    ))
    .await;
    assert!(near(measured.text_size, 1.0), "{}", measured.text_size);
    assert!(near(measured.texts[1].size, 1.0));

    // Never so small or so large that the drawing cannot be read: between
    // a hundred-and-sixtieth and a thirtieth of its width.
    let tiny = drawn(
        r##"{"size":[1600.0,100.0],"texts":[{"at":[1.0,1.0],"width":0.57,"text":"0123456789"}]}"##,
    )
    .await;
    assert!(near(tiny.text_size, 10.0), "{}", tiny.text_size);
    let huge = drawn(
        r##"{"size":[300.0,100.0],"texts":[{"at":[1.0,1.0],"width":570.0,"text":"0123456789"}]}"##,
    )
    .await;
    assert!(near(huge.text_size, 10.0), "{}", huge.text_size);
}

#[tokio::test]
async fn what_a_picture_shows_is_read_with_its_diagram() {
    let entry = |number: u8, description: &str, reading: &str| {
        format!(
            concat!(
                r#"{{"id":"019b0000-0000-7000-8000-00000000000{}","kind":"image","#,
                r#""occurred_at":"1970-01-01T00:00:00Z","recorded_at":"1970-01-01T00:00:10Z","#,
                r#""blob":null,"transcript":null,"transcription":null,"#,
                r#""description":{},"reading":{}}}"#
            ),
            number, description, reading
        )
    };
    let diagram = concat!(
        r#"{"size":[800.0,600.0],"#,
        r##""shapes":[{"id":"app","at":[40.0,50.0,240.0,120.0],"outline":"cylinder","lines":["App","v2"],"line_colours":["#0000cc",null],"##,
        r##""group":true,"dashed":true,"fill":"#e7f3e8","stroke":null},"##,
        // Only what a shape and a link cannot do without.
        // and colours that are none: a name, too few digits, no digits.
        r##"{"id":"b","at":[1.0,2.0,3.0,4.0],"outline":"rectangle","fill":"red","stroke":"#12345"}],"##,
        r##""links":[{"from":"app","to":"b","route":[[240.0,80.0],[440.5,80.0]],"arrow":"both","##,
        r##""dashed":true,"text":"HTTPS","text_at":[340.0,70.0],"text_fill":"#202020","stroke":"#cc0000"},"##,
        r#"{"route":[[0.0,0.0],[5.0,5.0]],"arrow":"none"}],"#,
        r##""texts":[{"at":[400.0,300.0],"text":"draft","colour":"#cc0000"},{"at":[1.0,2.0],"text":"x","colour":"#+12345"}]}"##,
    );
    let body = format!(
        r#"{{"entries":[{},{},{}],"next":null}}"#,
        entry(
            1,
            &format!(
                r#"{{"text":"A sketch.","model":"reader-1","diagram":{diagram},"doubts":["a smudge"]}}"#
            ),
            r#""done""#
        ),
        // No diagram and no doubts, and a diagram with nothing in it.
        entry(2, r#"{"text":"A cat.","model":"reader-1"}"#, r#""done""#),
        entry(
            3,
            r#"{"text":"Blank.","model":"reader-1","diagram":{"size":[10.0,20.0]},"doubts":[]}"#,
            r#""waiting""#
        ),
    );
    let answer = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let (client, _) = saying(answer.leak()).await;

    let page = client.entries("t".into(), None, None).await.unwrap();

    let sketch = page.entries[0].description.clone().unwrap();
    assert_eq!(page.entries[0].reading.as_deref(), Some("done"));
    assert_eq!(
        (sketch.text.as_str(), sketch.model.as_str()),
        ("A sketch.", "reader-1")
    );
    assert_eq!(sketch.doubts, ["a smudge"]);
    let none = || None::<String>;
    let usual = None::<u32>;
    let got = sketch.diagram.clone().unwrap();
    assert_eq!(
        sketch.diagram,
        Some(Diagram {
            width: 800.0,
            height: 600.0,
            shapes: vec![
                Shape {
                    id: "app".into(),
                    left: 40.0,
                    top: 50.0,
                    right: 240.0,
                    bottom: 120.0,
                    outline: "cylinder".into(),
                    lines: vec!["App".into(), "v2".into()],
                    line_colours: vec![Some(0x0000cc), None],
                    group: true,
                    dashed: true,
                    fill: Some(0xe7f3e8),
                    stroke: usual,
                    // Nothing here says how large words are, so they take
                    // a size that reads on a drawing this wide.
                    text_size: 16.0,
                    light_words: false,
                },
                Shape {
                    id: "b".into(),
                    left: 1.0,
                    top: 2.0,
                    right: 3.0,
                    bottom: 4.0,
                    outline: "rectangle".into(),
                    lines: vec![],
                    line_colours: vec![],
                    group: false,
                    dashed: false,
                    fill: usual,
                    stroke: usual,
                    text_size: got.shapes[1].text_size,
                    light_words: false,
                },
            ],
            links: vec![
                Link {
                    from: Some("app".into()),
                    to: Some("b".into()),
                    route: vec![Point { x: 240.0, y: 80.0 }, Point { x: 440.5, y: 80.0 }],
                    arrow: "both".into(),
                    dashed: true,
                    text: Some("HTTPS".into()),
                    // On a dark mark, where the reader said: written in white.
                    text_at: Some(Point { x: 340.0, y: 70.0 }),
                    text_fill: Some(0x202020),
                    light_text: true,
                    stroke: Some(0xcc0000),
                },
                Link {
                    from: none(),
                    to: none(),
                    route: vec![Point { x: 0.0, y: 0.0 }, Point { x: 5.0, y: 5.0 }],
                    arrow: "none".into(),
                    dashed: false,
                    text: none(),
                    text_at: None,
                    text_fill: usual,
                    light_text: false,
                    stroke: usual,
                },
            ],
            texts: vec![
                Label {
                    at: Point { x: 400.0, y: 300.0 },
                    text: "draft".into(),
                    colour: Some(0xcc0000),
                    size: 16.0,
                },
                Label {
                    at: Point { x: 1.0, y: 2.0 },
                    text: "x".into(),
                    colour: usual,
                    size: 16.0,
                },
            ],
            text_size: 16.0,
        })
    );

    let cat = page.entries[1].description.clone().unwrap();
    assert_eq!((cat.diagram, cat.doubts), (None, vec![]));
    let blank = page.entries[2]
        .description
        .clone()
        .unwrap()
        .diagram
        .unwrap();
    assert_eq!((blank.width, blank.height), (10.0, 20.0));
    assert!(blank.shapes.is_empty() && blank.links.is_empty() && blank.texts.is_empty());

    // A reading is waited for only for a while after the picture arrived
    // (here, at second 10): a server with no reader never finishes one.
    let waiting = &page.entries[2];
    assert!(waiting.is_awaited(10_000));
    assert!(waiting.is_awaited(10_000 + 10 * 60 * 1000 - 1));
    assert!(!waiting.is_awaited(10_000 + 10 * 60 * 1000));
    // One that is done is not waited for at all.
    assert!(!page.entries[0].is_awaited(10_000));
}

#[tokio::test]
async fn a_moment_that_is_not_one_is_an_answer_not_understood() {
    let (client, _) = saying(concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 227\r\n\r\n",
        r#"{"entries":[{"id":"019b0000-0000-7000-8000-000000000001","kind":"text","#,
        r#""occurred_at":"yesterday","recorded_at":"1970-01-01T00:00:00Z","#,
        r#""body":"x","parent_id":null,"blob":null,"transcript":null,"transcription":null}],"next":null}"#,
    ))
    .await;

    assert_eq!(
        client.entries("t".into(), None, None).await,
        Err(Error::Unexpected { status: 200 })
    );
}

#[tokio::test]
async fn a_document_written_is_given_back_or_the_answer_is_not_understood() {
    let (client, asked) = saying(concat!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 14\r\n\r\n",
        r#"{"kind":"odd"}"#,
    ))
    .await;

    assert_eq!(
        client.write_document("abc", "# Plan", "t".into()).await,
        Err(Error::Unexpected { status: 200 })
    );
    let asked = asked.await.unwrap();
    assert!(asked.starts_with("PUT /entries/abc/document "), "{asked}");
}

/// Run by hand, with `cargo test -- --ignored`: the only test that leaves
/// this machine. It shows that the certificate of the real server is
/// accepted, by asking for the timeline without a session.
#[tokio::test]
#[ignore = "talks to the real server"]
async fn the_real_server_is_reached_over_https() {
    let client = Client::new("https://om.devia.co".into());

    assert_eq!(
        client.entries("not a session".into(), None, None).await,
        Err(Error::NotSignedIn)
    );
}
