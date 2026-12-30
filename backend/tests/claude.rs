//! The reader that asks Claude, against the library's stand-in for the API:
//! what is sent, and what is made of each kind of answer. Nothing here
//! reaches the real service.

use std::io::Cursor;

use anthropic::{
    transport::mock::MockHttpClient,
    types::{beta::messages::BetaMessage, shared::ErrorType},
};
use base64::Engine;
use bytes::Bytes;
use image::{DynamicImage, ImageEncoder, ImageFormat, Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use om_backend::{
    claude::{Claude, fitted, prepare, size_seen},
    reading::{Diagram, Label, Link, PictureReader, Shape},
};
use serde_json::{Value, json};

/// A plain picture: white, with a dark square in its top left corner so
/// that which way is up can be told.
fn drawing(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| {
        if x < width / 4 && y < height / 4 {
            Rgb([20, 20, 20])
        } else {
            Rgb([250, 250, 250])
        }
    })
}

fn file(image: RgbImage, format: ImageFormat) -> Bytes {
    let mut bytes = Vec::new();
    DynamicImage::from(image)
        .write_to(&mut Cursor::new(&mut bytes), format)
        .unwrap();
    Bytes::from(bytes)
}

/// The picture inside a request, decoded, and the type it was sent as.
fn sent_picture(request: &Value) -> (DynamicImage, String) {
    let source = &request["messages"][0]["content"][0]["source"];
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(source["data"].as_str().unwrap())
        .unwrap();
    (
        image::load_from_memory(&bytes).unwrap(),
        source["media_type"].as_str().unwrap().to_string(),
    )
}

fn answer(seen: Value) -> BetaMessage {
    BetaMessage::mock(seen.to_string())
}

fn a_cat() -> Value {
    json!({
        "description": "A cat asleep on a sofa.", "is_diagram": false,
        "shapes": [], "links": [], "texts": [], "doubts": [],
    })
}

#[tokio::test]
async fn a_diagram_comes_back_with_everything_where_it_was_drawn() {
    let api = MockHttpClient::new();
    api.push_message_stream(answer(json!({
        "description": "A sketch: the app saves to a store.",
        "is_diagram": true,
        "shapes": [
            { "id": "all", "left": 10, "top": 10, "right": 390, "bottom": 290, "outline": "rounded",
              "lines": ["Home"], "group": true, "dashed": true, "fill": "", "stroke": "#888888" },
            { "id": "app", "left": 40, "top": 60, "right": 160, "bottom": 120, "outline": "rectangle",
              "lines": ["App", "[illegible]"], "group": false, "dashed": false, "fill": "#fff3c4", "stroke": "" },
            { "id": "store", "left": 240, "top": 60, "right": 360, "bottom": 120, "outline": "cylinder",
              "lines": ["Store"], "group": false, "dashed": false, "fill": " ", "stroke": "" },
        ],
        "links": [
            { "from": "app", "to": "store", "route": [{ "x": 160, "y": 90 }, { "x": 240, "y": 90 }],
              "arrow": "end", "dashed": false, "text": "saves", "stroke": "" },
            { "from": "", "to": "", "route": [{ "x": 0, "y": 200 }, { "x": 400, "y": 200 }],
              "arrow": "none", "dashed": true, "text": "", "stroke": "#cc0000" },
        ],
        "texts": [{ "x": 200, "y": 250, "text": "v2", "colour": "#cc0000" }],
        "doubts": ["the second line in App is smudged"],
    })));
    let claude = Claude::new(api.client(), "claude-opus-5-6");

    let reading = claude
        .read(file(drawing(400, 300), ImageFormat::Png), "image/png")
        .await
        .unwrap();

    assert_eq!(claude.model(), "claude-opus-5-6");
    assert_eq!(reading.description, "A sketch: the app saves to a store.");
    assert_eq!(reading.doubts, ["the second line in App is smudged"]);
    let shape = |id: &str,
                 at,
                 outline: &str,
                 lines: &[&str],
                 group,
                 dashed,
                 fill: Option<&str>,
                 stroke: Option<&str>| Shape {
        id: id.to_string(),
        at,
        outline: outline.to_string(),
        lines: lines.iter().map(|line| line.to_string()).collect(),
        group,
        dashed,
        fill: fill.map(str::to_string),
        stroke: stroke.map(str::to_string),
    };
    assert_eq!(
        reading.diagram,
        Some(Diagram {
            // Positions are measured against the picture as it was sent.
            size: [400.0, 300.0],
            shapes: vec![
                shape(
                    "all",
                    [10.0, 10.0, 390.0, 290.0],
                    "rounded",
                    &["Home"],
                    true,
                    true,
                    None,
                    Some("#888888")
                ),
                shape(
                    "app",
                    [40.0, 60.0, 160.0, 120.0],
                    "rectangle",
                    &["App", "[illegible]"],
                    false,
                    false,
                    Some("#fff3c4"),
                    None
                ),
                // A colour that is only spaces is no colour.
                shape(
                    "store",
                    [240.0, 60.0, 360.0, 120.0],
                    "cylinder",
                    &["Store"],
                    false,
                    false,
                    None,
                    None
                ),
            ],
            links: vec![
                Link {
                    from: Some("app".to_string()),
                    to: Some("store".to_string()),
                    route: vec![[160.0, 90.0], [240.0, 90.0]],
                    arrow: "end".to_string(),
                    dashed: false,
                    text: Some("saves".to_string()),
                    stroke: None,
                },
                Link {
                    from: None,
                    to: None,
                    route: vec![[0.0, 200.0], [400.0, 200.0]],
                    arrow: "none".to_string(),
                    dashed: true,
                    text: None,
                    stroke: Some("#cc0000".to_string()),
                },
            ],
            texts: vec![Label {
                at: [200.0, 250.0],
                text: "v2".to_string(),
                colour: Some("#cc0000".to_string()),
            }],
        })
    );

    // What was asked: this model, the picture as a PNG of its own size, its
    // size in words, an answer in a fixed shape, and another model if this
    // one declines.
    let asked = api.last_request();
    assert!(
        asked
            .header("anthropic-beta")
            .unwrap()
            .contains("server-side-fallback-2026-07-01"),
        "{:?}",
        asked.header("anthropic-beta")
    );
    let request = asked.json();
    assert_eq!(request["model"], "claude-opus-5-6");
    assert_eq!(request["max_tokens"], 32000);
    assert_eq!(request["fallbacks"], "default");
    assert!(
        request["system"]
            .to_string()
            .contains("drawn again in the same arrangement")
    );
    let (picture, media) = sent_picture(&request);
    assert_eq!(media, "image/png");
    assert_eq!((picture.width(), picture.height()), (400, 300));
    assert_eq!(
        request["messages"][0]["content"][1]["text"],
        "The picture is 400 pixels wide and 300 pixels high."
    );
    assert_eq!(request["output_config"]["effort"], "high");
    let format = &request["output_config"]["format"];
    assert_eq!(format["type"], "json_schema");
    let schema = format["schema"].to_string();
    for field in [
        "description",
        "is_diagram",
        "shapes",
        "links",
        "texts",
        "doubts",
        "route",
        "outline",
    ] {
        assert!(
            schema.contains(&format!("\"{field}\"")),
            "{field} in {schema}"
        );
    }
}

#[tokio::test]
async fn a_picture_that_is_not_a_diagram_has_none() {
    let api = MockHttpClient::new();
    // A model can list shapes and still say it is no diagram: its word on
    // that is what counts.
    let mut seen = a_cat();
    seen["texts"] = json!([{ "x": 1, "y": 1, "text": "IKEA", "colour": "" }]);
    api.push_message_stream(answer(seen));
    let claude = Claude::new(api.client(), "claude-opus-5-6");

    let reading = claude
        .read(file(drawing(64, 48), ImageFormat::WebP), "image/webp")
        .await
        .unwrap();

    assert_eq!(reading.description, "A cat asleep on a sofa.");
    assert_eq!(reading.diagram, None);
    assert!(reading.doubts.is_empty());
    // A WebP goes as a JPEG.
    assert_eq!(sent_picture(&api.last_request().json()).1, "image/jpeg");
}

#[tokio::test]
async fn a_large_photograph_is_sent_at_the_size_the_model_sees() {
    let api = MockHttpClient::new();
    api.push_message_stream(answer(a_cat()));
    let claude = Claude::new(api.client(), "claude-opus-5-6");

    claude
        .read(file(drawing(4000, 3000), ImageFormat::Jpeg), "image/jpeg")
        .await
        .unwrap();

    let request = api.last_request().json();
    let (picture, media) = sent_picture(&request);
    assert_eq!(media, "image/jpeg");
    let size = (picture.width(), picture.height());
    assert_eq!(size, size_seen(4000, 3000));
    assert!(size.0 < 4000 && size.0 > 2000, "{size:?}");
    assert_eq!(
        request["messages"][0]["content"][1]["text"],
        format!(
            "The picture is {} pixels wide and {} pixels high.",
            size.0, size.1
        )
    );
}

#[test]
fn a_photograph_taken_with_the_phone_on_its_side_is_made_upright() {
    // Stored 40 wide and 20 high, with a note (EXIF orientation 6) that the
    // top of the scene is on the right: upright, it is 20 wide and 40 high.
    let stored = drawing(40, 20);
    let note: &[u8] = &[
        b'I', b'I', 0x2A, 0, 8, 0, 0, 0, // little-endian TIFF, first list at 8
        1, 0, // one entry
        0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, // orientation = 6
        0, 0, 0, 0, // no further list
    ];
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 95);
    encoder.set_exif_metadata(note.to_vec()).unwrap();
    encoder
        .write_image(&stored, 40, 20, image::ExtendedColorType::Rgb8)
        .unwrap();

    let prepared = prepare(&bytes, "image/jpeg").unwrap();

    assert_eq!(prepared.size, (20, 40));
    assert!(!prepared.png);
    let upright = image::load_from_memory(&prepared.bytes)
        .unwrap()
        .into_rgb8();
    assert_eq!((upright.width(), upright.height()), (20, 40));
    // The dark corner was top left as stored; turned, it is top right.
    assert!(
        upright.get_pixel(18, 2).0[0] < 100,
        "{:?}",
        upright.get_pixel(18, 2)
    );
    assert!(
        upright.get_pixel(2, 2).0[0] > 200,
        "{:?}",
        upright.get_pixel(2, 2)
    );
}

#[test]
fn the_size_the_model_sees_follows_the_published_rule() {
    // The two worked examples in Anthropic's guide, for its smaller limits.
    assert_eq!(fitted(1920, 1080, 1568, 1568), (1456, 819));
    assert_eq!(fitted(1075, 1520, 1568, 1568), (924, 1307));
    // Within the limits, nothing changes.
    assert_eq!(size_seen(1600, 1200), (1600, 1200));
    assert_eq!(size_seen(1, 1), (1, 1));
    // Too long on one side, though small in area.
    let (width, height) = size_seen(6000, 100);
    assert!(
        width <= 2576 && width > 2500 && height >= 1,
        "{width}x{height}"
    );
    // Tall pictures are treated as wide ones are.
    let (wide, tall) = (size_seen(4000, 3000), size_seen(3000, 4000));
    assert_eq!((wide.0, wide.1), (tall.1, tall.0));
    assert!(wide.0.div_ceil(28) * wide.1.div_ceil(28) <= 4784);
}

#[tokio::test]
async fn a_picture_that_cannot_be_prepared_is_not_sent() {
    let api = MockHttpClient::new();
    let claude = Claude::new(api.client(), "claude-opus-5-6");

    let heic = claude
        .read(Bytes::from_static(b"\0\0\0\x18ftypheic"), "image/heic")
        .await
        .unwrap_err();
    assert_eq!(
        heic.to_string(),
        "a picture of type image/heic cannot be read yet"
    );

    for cut_short in [
        &b"\x89PNG\r\n\x1a\nnot a picture"[..],
        // A real start, so that the damage is found only when the pixels are read.
        &file(drawing(64, 64), ImageFormat::Png)[..60],
    ] {
        let damaged = claude
            .read(Bytes::copy_from_slice(cut_short), "image/png")
            .await
            .unwrap_err();
        assert!(
            damaged.to_string().starts_with("the picture is damaged: "),
            "{damaged}"
        );
    }
    assert!(api.requests().is_empty());
}

#[tokio::test]
async fn a_refusal_by_the_service_is_the_reason_the_picture_was_not_read() {
    let api = MockHttpClient::new();
    api.push_api_error(400, ErrorType::InvalidRequest, "the schema is not accepted");
    let claude = Claude::new(api.client(), "claude-opus-5-6");

    let error = claude
        .read(file(drawing(64, 48), ImageFormat::Png), "image/png")
        .await
        .unwrap_err();

    let said = error.to_string();
    assert!(said.starts_with("asking claude-opus-5-6: "), "{said}");
    assert!(said.contains("the schema is not accepted"), "{said}");
}

#[tokio::test]
async fn an_answer_that_is_cut_short_or_not_in_shape_is_not_kept() {
    let api = MockHttpClient::new();
    let mut cut_short = answer(a_cat());
    cut_short.stop_reason = Some(anthropic::types::beta::messages::BetaStopReason::MaxTokens);
    api.push_message_stream(cut_short);
    api.push_message_stream(BetaMessage::mock("I see a cat."));
    let claude = Claude::new(api.client(), "claude-opus-5-6");
    let picture = file(drawing(64, 48), ImageFormat::Png);

    for expected in ["max_tokens", "claude-opus-5-6 gave no usable answer: "] {
        let error = claude.read(picture.clone(), "image/png").await.unwrap_err();
        let said = error.to_string();
        assert!(
            said.starts_with("claude-opus-5-6 gave no usable answer: "),
            "{said}"
        );
        assert!(said.contains(expected), "{said}");
    }
}

#[tokio::test]
async fn an_answer_that_stops_arriving_midway_is_not_kept() {
    let api = MockHttpClient::new();
    let mut opening = serde_json::to_value(answer(a_cat())).unwrap();
    opening["content"] = json!([]);
    // Every attempt opens the message and then loses the connection.
    for _ in 0..4 {
        api.push_events_then_error(
            [(
                "message_start",
                json!({ "type": "message_start", "message": opening }),
            )],
            anthropic::transport::TransportError::io("the line went dead"),
        );
    }
    let claude = Claude::new(api.client(), "claude-opus-5-6");

    let error = claude
        .read(file(drawing(64, 48), ImageFormat::Png), "image/png")
        .await
        .unwrap_err();

    assert!(
        error.to_string().starts_with("asking claude-opus-5-6: "),
        "{error}"
    );
    assert!(!api.requests().is_empty());
}
