//! Having a picture read: what a reader is asked, what is made of its
//! answer, and the app's part in between, against the real server.

use om_core::{
    app::Phase,
    entry::{Check, NewEntry},
    reading::{
        Diagram, Label, Link, Reading, Shape, Verdict, asking, checking, comparison, correction,
        corrections_allowed, corrects, drawing, question, understood, verdict,
    },
};
use serde_json::{Value, json};

use crate::{
    app::app,
    server::{Running, new},
};

fn now() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}

/// A reader's answer about a picture twice as wide as it is tall.
fn answer() -> Value {
    json!({
        "description": "A sketch of making tea.",
        "is_diagram": true,
        "shapes": [
            { "id": "kitchen", "left": 10, "top": 20, "right": 990, "bottom": 980, "outline": "rounded",
              "lines": ["Kitchen"], "line_colours": [" "], "group": true, "dashed": true, "fill": "", "stroke": " " },
            { "id": "kettle", "left": 100, "top": 400, "right": 400, "bottom": 600, "outline": "rectangle",
              "lines": ["Kettle", "2 L"], "line_colours": ["", "#0000cc"], "group": false, "dashed": false, "fill": "#fff3c4", "stroke": "#333333" },
        ],
        "links": [
            { "from": "kettle", "to": "", "route": [{ "x": 400, "y": 500 }, { "x": 700, "y": 500 }],
              "arrow": "end", "dashed": true, "text": "fills", "text_x": 550, "text_y": 480, "text_fill": "#202020",
              "stroke": "#cc0000" },
            // With no words, where they are and what they sit on mean nothing.
            { "from": "", "to": "", "route": [], "arrow": "none", "dashed": false, "text": "", "text_x": 5, "text_y": 6,
              "text_fill": "#202020", "stroke": "" },
        ],
        "texts": [
            { "left": 440, "right": 560, "y": 900, "text": "5 minutes", "colour": "#cc0000" },
            { "left": 2, "right": 0, "y": 2, "text": "x", "colour": "" },
        ],
        "doubts": ["a word under the kettle", "  "],
    })
}

#[test]
fn a_reader_is_told_what_to_do_and_in_what_shape_to_answer() {
    let asked = asking();

    assert!(asked.instructions.contains("exactly as written"));
    assert!(asked.instructions.contains("thousandths"));
    // The shape is a schema a reader can be held to, and the answer the
    // tests use is of that shape: every part it names is asked for.
    let schema: Value = serde_json::from_str(&asked.schema).unwrap();
    assert_eq!(schema["type"], "object");
    let named = |schema: &Value| {
        let mut names: Vec<String> = schema["properties"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        names.sort();
        names
    };
    let given = |value: &Value| {
        let mut names: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        names.sort();
        names
    };
    let answer = answer();
    assert_eq!(named(&schema), given(&answer));
    for part in ["shapes", "links", "texts"] {
        let items = &schema["properties"][part]["items"];
        assert_eq!(named(items), given(&answer[part][0]), "{part}");
        assert_eq!(items["additionalProperties"], false);
    }
    assert_eq!(schema["additionalProperties"], false);

    assert_eq!(
        question("/tmp/a picture.png".into()),
        "Read the picture in the file /tmp/a picture.png and write down what it shows."
    );
}

#[test]
fn an_answer_becomes_a_diagram_with_the_proportions_of_the_picture() {
    let reading = understood(&answer().to_string(), "reader-1".into(), 800, 400).unwrap();

    // Down the picture a thousandth of the height is half a unit, the
    // picture being half as tall as it is wide.
    assert_eq!(
        reading,
        Reading {
            model: "reader-1".into(),
            description: "A sketch of making tea.".into(),
            diagram: Some(Diagram {
                size: [1000.0, 500.0],
                shapes: vec![
                    Shape {
                        id: "kitchen".into(),
                        at: [10.0, 10.0, 990.0, 490.0],
                        outline: "rounded".into(),
                        lines: vec!["Kitchen".into()],
                        // Every line the usual colour: nothing is kept.
                        line_colours: vec![],
                        group: true,
                        dashed: true,
                        fill: None,
                        stroke: None,
                    },
                    Shape {
                        id: "kettle".into(),
                        at: [100.0, 200.0, 400.0, 300.0],
                        outline: "rectangle".into(),
                        lines: vec!["Kettle".into(), "2 L".into()],
                        line_colours: vec![None, Some("#0000cc".into())],
                        group: false,
                        dashed: false,
                        fill: Some("#fff3c4".into()),
                        stroke: Some("#333333".into()),
                    },
                ],
                links: vec![
                    Link {
                        from: Some("kettle".into()),
                        to: None,
                        route: vec![[400.0, 250.0], [700.0, 250.0]],
                        arrow: "end".into(),
                        dashed: true,
                        text: Some("fills".into()),
                        text_at: Some([550.0, 240.0]),
                        text_fill: Some("#202020".into()),
                        stroke: Some("#cc0000".into()),
                    },
                    Link {
                        from: None,
                        to: None,
                        route: vec![],
                        arrow: "none".into(),
                        dashed: false,
                        text: None,
                        text_at: None,
                        text_fill: None,
                        stroke: None,
                    },
                ],
                texts: vec![
                    Label {
                        at: [500.0, 450.0],
                        width: 120.0,
                        text: "5 minutes".into(),
                        colour: Some("#cc0000".into()),
                    },
                    Label {
                        // Ends before it begins: no width at all.
                        at: [1.0, 1.0],
                        width: 0.0,
                        text: "x".into(),
                        colour: None,
                    },
                ],
            }),
            doubts: vec!["a word under the kettle".into()],
            check: None,
            tokens: None,
        }
    );
    // As the server takes it: the reader's name beside what it saw.
    let sent = serde_json::to_value(&reading).unwrap();
    assert_eq!(sent["model"], "reader-1");
    assert_eq!(
        sent["diagram"]["shapes"][1]["at"],
        json!([100.0, 200.0, 400.0, 300.0])
    );
    assert_eq!(
        sent["diagram"]["links"][0]["route"],
        json!([[400.0, 250.0], [700.0, 250.0]])
    );
    assert_eq!(sent["diagram"]["texts"][1]["colour"], Value::Null);
}

#[test]
fn an_answer_that_is_no_diagram_or_no_answer_is_taken_for_what_it_is() {
    let with = |change: fn(&mut Value)| {
        let mut answer = answer();
        change(&mut answer);
        understood(&answer.to_string(), "r".into(), 0, 0)
    };

    // A photograph of a cat: prose and nothing to draw.
    let cat = with(|answer| answer["is_diagram"] = json!(false)).unwrap();
    assert_eq!(
        (cat.diagram, cat.description.as_str()),
        (None, "A sketch of making tea.")
    );
    // Called a diagram, with nothing drawn in it: none either.
    let empty = with(|answer| {
        answer["shapes"] = json!([]);
        answer["links"] = json!([]);
    })
    .unwrap();
    assert_eq!(empty.diagram, None);
    // Only lines, or only shapes, is still a drawing; and a picture whose
    // size is not known is taken as square.
    let lines = with(|answer| answer["shapes"] = json!([])).unwrap();
    assert_eq!(lines.diagram.unwrap().size, [1000.0, 1000.0]);
    assert!(
        with(|answer| answer["links"] = json!([]))
            .unwrap()
            .diagram
            .is_some()
    );

    // Nothing said, a part missing, and no JSON at all.
    assert_eq!(with(|answer| answer["description"] = json!(" \n")), None);
    assert_eq!(with(|answer| answer["doubts"] = Value::Null), None);
    assert_eq!(understood("I see a kettle.", "r".into(), 800, 400), None);
}

#[tokio::test]
async fn the_app_has_the_newest_waiting_picture_read_and_tells_the_server() {
    let server = Running::start().await;
    let (app, kept, _) = app(&server.address, None);
    app.start().await;
    assert_eq!(app.next_to_read(), None);
    app.sign_in(server.code()).await;
    let token = kept.token().unwrap();
    let client = &server.client;
    let png = |words: &str| [b"\x89PNG\r\n\x1a\n".as_slice(), words.as_bytes()].concat();
    for (number, words) in [(1, "older"), (2, "newer")] {
        let hash = client
            .store(png(words), "image/png".into(), token.clone())
            .await
            .unwrap();
        let picture = NewEntry {
            blob_hash: Some(hash),
            occurred_at: crate::server::THEN + i64::from(number),
            ..new(number, "image")
        };
        client.create_entry(picture, token.clone()).await.unwrap();
    }
    // A note and a recording wait for no reader.
    let note = NewEntry {
        body: Some("typed".into()),
        occurred_at: crate::server::THEN + 9,
        ..new(3, "text")
    };
    client.create_entry(note, token.clone()).await.unwrap();
    app.refresh().await;
    let (older, newer) = (crate::server::id(1), crate::server::id(2));

    // The newest first. A reader that gave no answer, or one that cannot
    // be understood: the picture is left for another day, and the next
    // one comes up.
    assert_eq!(
        app.next_to_read().map(|entry| entry.id),
        Some(newer.clone())
    );
    app.read(newer.clone(), "reader-1".into(), None, 800, 400)
        .await;
    assert_eq!(
        app.next_to_read().map(|entry| entry.id),
        Some(older.clone())
    );
    app.read(
        older.clone(),
        "reader-1".into(),
        Some("no idea".into()),
        800,
        400,
    )
    .await;
    assert_eq!(app.next_to_read(), None);
    assert!(
        app.state()
            .entries
            .iter()
            .all(|entry| entry.description.is_none())
    );

    // An answer: the server is told, and the screen shows it.
    app.read(
        older.clone(),
        "reader-1".into(),
        Some(answer().to_string()),
        800,
        400,
    )
    .await;
    let state = app.state();
    let read = state
        .entries
        .iter()
        .find(|entry| entry.id == older)
        .unwrap();
    assert_eq!(read.reading.as_deref(), Some("done"));
    let shown = read.description.clone().unwrap();
    // Nothing compared it with the picture, and nothing says so.
    assert_eq!(shown.check, None);
    assert_eq!(
        (shown.text.as_str(), shown.model.as_str()),
        ("A sketch of making tea.", "reader-1")
    );
    assert_eq!(shown.doubts, ["a word under the kettle"]);
    let diagram = shown.diagram.unwrap();
    assert_eq!((diagram.width, diagram.height), (1000.0, 500.0));
    assert_eq!(diagram.shapes[1].fill, Some(0xfff3c4));
    assert_eq!(app.next_to_read(), None);

    // Asked to be read again, it waits once more and shows what it showed
    // until then. The one that no reader could read gets another try too.
    app.read_again(older.clone()).await;
    let state = app.state();
    let waiting = state
        .entries
        .iter()
        .find(|entry| entry.id == older)
        .unwrap();
    assert_eq!(waiting.reading.as_deref(), Some("waiting"));
    assert_eq!(waiting.description.as_ref().unwrap().model, "reader-1");
    assert_eq!(
        app.next_to_read().map(|entry| entry.id),
        Some(older.clone())
    );
    app.read_again(newer.clone()).await;
    assert_eq!(
        app.next_to_read().map(|entry| entry.id),
        Some(newer.clone())
    );
    app.read_checked(
        older.clone(),
        "reader-2".into(),
        Some(answer().to_string()),
        800,
        400,
        Some(Check {
            matches: false,
            differences: vec!["the lid is missing".into()],
            model: "checker-1".into(),
            corrections: 2,
        }),
    )
    .await;
    let checked = app
        .state()
        .entries
        .iter()
        .find(|entry| entry.id == older)
        .unwrap()
        .clone();
    assert_eq!(
        checked.description.unwrap().check,
        Some(Check {
            matches: false,
            differences: vec!["the lid is missing".into()],
            model: "checker-1".into(),
            corrections: 2,
        })
    );
    let state = app.state();
    let again = state
        .entries
        .iter()
        .find(|entry| entry.id == older)
        .unwrap();
    assert_eq!(again.reading.as_deref(), Some("done"));
    assert_eq!(again.description.as_ref().unwrap().model, "reader-2");
    // One the server does not know is said, and the next reading of the
    // timeline clears it.
    app.read_again(crate::server::id(77)).await;
    assert!(app.state().timeline_problem.is_some());
    app.refresh().await;
    assert_eq!(app.state().timeline_problem, None);
    app.read(newer.clone(), "reader-1".into(), None, 800, 400)
        .await;

    // A picture the server does not know: said no, and nothing changes.
    app.read(
        crate::server::id(77),
        "reader-1".into(),
        Some(answer().to_string()),
        800,
        400,
    )
    .await;
    assert_eq!(app.state().phase, Phase::SignedIn);

    // The session ended elsewhere: the app goes back to signing in, and
    // after that has nobody to tell.
    client.sign_out(token).await.unwrap();
    app.read(
        newer.clone(),
        "reader-1".into(),
        Some(answer().to_string()),
        800,
        400,
    )
    .await;
    assert_eq!(app.state().phase, Phase::SignedOut);
    assert_eq!(kept.token(), None);
    // Signed out, nothing is asked.
    app.read_again(newer.clone()).await;
    app.read(
        newer,
        "reader-1".into(),
        Some(answer().to_string()),
        800,
        400,
    )
    .await;
    assert_eq!(app.state().phase, Phase::SignedOut);
}

#[tokio::test]
async fn the_account_is_told_what_it_keeps_and_what_its_readings_spent() {
    let server = Running::start().await;
    let (app, kept, _) = app(&server.address, None);
    app.start().await;
    // Not signed in: nothing to ask with.
    assert_eq!(app.usage().await, None);
    app.sign_in(server.code()).await;
    let nothing = app.usage().await.unwrap();
    assert_eq!(
        (
            nothing.bytes,
            nothing.pictures,
            nothing.tokens,
            nothing.since
        ),
        (0, 0, 0, None)
    );

    let token = kept.token().unwrap();
    let file = [b"\x89PNG\r\n\x1a\n".as_slice(), b"a kettle"].concat();
    let size = file.len() as i64;
    let hash = server
        .client
        .store(file, "image/png".into(), token.clone())
        .await
        .unwrap();
    let picture = NewEntry {
        blob_hash: Some(hash),
        ..new(1, "image")
    };
    let picture = server
        .client
        .create_entry(picture, token.clone())
        .await
        .unwrap();
    app.add_note("Buy tea".into(), None).await;
    // A reading that says what it cost, and one that does not.
    for tokens in [Some(700), None] {
        app.read_counted(
            picture.id.clone(),
            "reader-1".into(),
            Some(answer().to_string()),
            800,
            400,
            None,
            tokens,
        )
        .await;
    }

    let usage = app.usage().await.unwrap();
    assert_eq!(
        (usage.bytes, usage.pictures, usage.recordings, usage.notes),
        (size, 1, 0, 1)
    );
    // The first day: what was spent was spent today.
    assert_eq!((usage.tokens, usage.tokens_per_day), (700, 700));
    let first = usage.since.unwrap();
    assert!((now() - 60_000..=now()).contains(&first));

    // The server gone: nothing to show.
    drop(server);
    assert_eq!(app.usage().await, None);
}

#[tokio::test]
async fn a_picture_left_unread_waits_for_no_reader_until_that_is_asked() {
    let server = Running::start().await;
    let (app, _, _) = app(&server.address, None);
    app.start().await;
    app.sign_in(server.code()).await;
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), b"a photograph"].concat();

    app.add_picture_unread(png, Some(crate::server::THEN), Some(" The harbour ".into()))
        .await;

    let picture = app.state().entries[0].clone();
    assert_eq!(
        (picture.kind.as_str(), picture.body.as_deref()),
        ("image", Some("The harbour"))
    );
    assert_eq!((picture.reading.clone(), picture.description), (None, None));
    assert!(app.state().unsent.is_empty());
    assert_eq!(app.next_to_read(), None);

    // Asked for, it waits like any other.
    app.read_again(picture.id.clone()).await;
    let waiting = app.next_to_read().unwrap();
    assert_eq!(
        (waiting.id, waiting.reading.as_deref()),
        (picture.id, Some("waiting"))
    );
}

#[test]
fn a_checker_is_asked_to_compare_the_picture_with_the_drawing_and_answers_in_one_shape() {
    let asked = checking();
    assert!(
        asked
            .instructions
            .contains("These are not differences: typefaces")
    );
    assert!(asked.instructions.contains("even by one letter"));
    assert!(
        asked
            .instructions
            .contains("Do not write `same` without having found it.")
    );
    let schema: Value = serde_json::from_str(&asked.schema).unwrap();
    assert_eq!(
        schema["required"],
        json!(["inventory", "only_in_drawing", "differences", "same"])
    );
    assert_eq!(
        schema["properties"]["inventory"]["items"]["properties"]["in_drawing"]["enum"],
        json!(["same", "different", "missing"])
    );
    assert_eq!(schema["additionalProperties"], false);
    // It is not what a reader is asked.
    assert_ne!(asked, asking());

    assert_eq!(
        comparison("/tmp/picture.png".into(), "/tmp/drawn.png".into()),
        "Compare the original picture in the file /tmp/picture.png with the drawing made from its description in the file /tmp/drawn.png."
    );
    let again = correction(
        "/tmp/picture.png".into(),
        "/tmp/earlier.json".into(),
        vec![
            "the lid is missing".into(),
            "arrow 3 points the other way".into(),
        ],
    );
    assert!(again.starts_with("Read the picture in the file /tmp/picture.png again"));
    assert!(again.contains("Your earlier answer is in the file /tmp/earlier.json."));
    assert!(again.contains(
        "were found:\n- the lid is missing\n- arrow 3 points the other way\nPut them right"
    ));
    assert_eq!(corrections_allowed(), 2);
}

#[test]
fn a_checkers_answer_matches_only_when_it_says_so_and_names_no_difference() {
    let said = |answer: Value| verdict(answer.to_string());
    assert_eq!(
        said(json!({ "same": true, "differences": [] })),
        Some(Verdict {
            matches: true,
            differences: vec![]
        })
    );
    // Blank differences are none.
    assert_eq!(
        said(json!({ "same": true, "differences": ["  "] })),
        Some(Verdict {
            matches: true,
            differences: vec![]
        })
    );
    assert_eq!(
        said(json!({ "same": false, "differences": ["the lid is missing"] })),
        Some(Verdict {
            matches: false,
            differences: vec!["the lid is missing".into()]
        })
    );
    // Saying "same" while naming a difference is not a match.
    assert_eq!(
        said(json!({ "same": true, "differences": ["the lid is missing"] })),
        Some(Verdict {
            matches: false,
            differences: vec!["the lid is missing".into()]
        })
    );
    assert_eq!(
        said(json!({ "same": false, "differences": [] })),
        Some(Verdict {
            matches: false,
            differences: vec![]
        })
    );
    // Read again only with something to put right, and twice at most.
    let differing = Verdict {
        matches: false,
        differences: vec!["the lid is missing".into()],
    };
    assert!(corrects(differing.clone(), 0));
    assert!(corrects(differing.clone(), 1));
    assert!(!corrects(differing, 2));
    assert!(!corrects(
        Verdict {
            matches: true,
            differences: vec![]
        },
        0
    ));
    assert!(!corrects(
        Verdict {
            matches: false,
            differences: vec![]
        },
        0
    ));
    // What it listed on the way is not looked at.
    assert_eq!(
        said(json!({
            "inventory": [{ "thing": "Kettle", "in_drawing": "same", "note": "" }],
            "only_in_drawing": [], "same": true, "differences": [],
        })),
        Some(Verdict {
            matches: true,
            differences: vec![]
        })
    );
    assert_eq!(verdict("They look alike.".into()), None);
    assert_eq!(said(json!({ "same": true })), None);
}

#[test]
fn the_drawing_to_check_by_is_the_answers_diagram_as_the_apps_draw_it() {
    let drawn = drawing(answer().to_string(), 800, 400).unwrap();
    assert_eq!((drawn.width, drawn.height), (1000.0, 500.0));
    assert_eq!(
        drawn
            .shapes
            .iter()
            .map(|shape| shape.id.as_str())
            .collect::<Vec<_>>(),
        ["kitchen", "kettle"]
    );
    assert_eq!(drawn.links[0].text.as_deref(), Some("fills"));

    // No diagram, or no answer to speak of: nothing to check by.
    let mut photograph = answer();
    photograph["is_diagram"] = json!(false);
    assert_eq!(drawing(photograph.to_string(), 800, 400), None);
    assert_eq!(drawing("no idea".into(), 800, 400), None);
}

#[test]
fn a_reader_that_gave_no_answer_says_why_in_its_own_words() {
    use om_core::reading::{Unread, why_unread};

    let why = |said: Value| why_unread(said.to_string());
    // What Claude Code prints with nobody signed in.
    assert_eq!(
        why(
            json!({"is_error": true, "result": "Not logged in · Please run /login", "api_error_status": null})
        ),
        Unread::NotSignedIn
    );
    assert_eq!(
        why(json!({"is_error": true, "result": "Invalid API key"})),
        Unread::NotSignedIn
    );
    // The allowance used up: said in words, or by the status alone.
    assert_eq!(
        why(
            json!({"is_error": true, "result": "Claude usage limit reached. Your limit will reset at 3pm."})
        ),
        Unread::OutOfAllowance
    );
    assert_eq!(
        why(json!({"is_error": true, "result": "API Error", "api_error_status": 429})),
        Unread::OutOfAllowance
    );
    // Anything else is not guessed at: other words, no words, no JSON.
    assert_eq!(
        why(json!({"is_error": true, "result": "Overloaded", "api_error_status": 529})),
        Unread::Unknown
    );
    assert_eq!(why(json!({})), Unread::Unknown);
    assert_eq!(why_unread(String::new()), Unread::Unknown);
}
