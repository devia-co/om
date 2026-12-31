//! The real server, with a real database and file store and one person
//! enrolled, for end-to-end tests that are not written in Rust: the Android
//! app's run on an emulator and reach it over the network (ADR 0041).
//!
//! Pictures are read by a stand-in that sees the same small sketch in every
//! one, so that the apps have a description and a diagram to show.
//!
//! Everything in it is thrown away when it stops. It prints the secret for
//! the authenticator, then where it listens, and serves until told to stop.
//! `OM_TEST_LISTEN` names the address; the default is port 8787 on every
//! interface, which an Android emulator reaches as `10.0.2.2:8787`.

#[path = "../../backend/tests/common/mod.rs"]
mod common;

use std::{sync::Arc, time::Duration};

use common::{Database, Storage};
use om_backend::{
    auth,
    reading::{self, Diagram, Label, Link, PictureReader, ReadError, Reading, Shape},
};
use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};

/// Sees a kettle that fills a teapot, whatever the picture.
struct Sketch;

fn shape(id: &str, at: [f32; 4], outline: &str, lines: &[&str], group: bool) -> Shape {
    Shape {
        id: id.to_string(),
        at,
        outline: outline.to_string(),
        lines: lines.iter().map(|line| line.to_string()).collect(),
        line_colours: vec![],
        group,
        dashed: group,
        fill: (!group).then(|| "#fff3c4".to_string()),
        stroke: None,
    }
}

#[async_trait::async_trait]
impl PictureReader for Sketch {
    fn model(&self) -> &str {
        "stand-in reader"
    }

    async fn read(&self, _picture: bytes::Bytes, _mime: &str) -> Result<Reading, ReadError> {
        Ok(Reading {
            description: "A sketch of making tea: the kettle fills the teapot.".to_string(),
            diagram: Some(Diagram {
                size: [400.0, 240.0],
                shapes: vec![
                    shape(
                        "kitchen",
                        [10.0, 10.0, 390.0, 230.0],
                        "rounded",
                        &["Kitchen"],
                        true,
                    ),
                    shape(
                        "kettle",
                        [40.0, 90.0, 160.0, 160.0],
                        "rectangle",
                        &["Kettle"],
                        false,
                    ),
                    shape(
                        "teapot",
                        [250.0, 90.0, 360.0, 160.0],
                        "ellipse",
                        &["Teapot"],
                        false,
                    ),
                ],
                links: vec![Link {
                    from: Some("kettle".to_string()),
                    to: Some("teapot".to_string()),
                    route: vec![[160.0, 125.0], [250.0, 125.0]],
                    arrow: "end".to_string(),
                    dashed: false,
                    text: Some("fills".to_string()),
                    text_at: Some([205.0, 112.0]),
                    text_fill: Some("#202020".to_string()),
                    stroke: None,
                }],
                texts: vec![Label {
                    at: [200.0, 205.0],
                    width: Some(60.0),
                    text: "5 minutes".to_string(),
                    colour: Some("#cc0000".to_string()),
                }],
            }),
            doubts: vec!["a word under the teapot".to_string()],
        })
    }
}

#[tokio::main]
async fn main() {
    let address = std::env::var("OM_TEST_LISTEN").unwrap_or_else(|_| "0.0.0.0:8787".to_string());
    let database = Database::start().await;
    let storage = Storage::start().await;
    let enrolment = auth::enrol(&database.owner).await.unwrap();
    let listener = TcpListener::bind(&address).await.unwrap();
    let mut stop = signal(SignalKind::terminate()).unwrap();

    // Never told to stop: it ends with the program.
    tokio::spawn(reading::run(
        database.app.clone(),
        storage.store(),
        Arc::new(Sketch),
        Duration::from_millis(300),
        std::future::pending(),
    ));

    println!("secret {}", enrolment.secret);
    println!("listening on {}", listener.local_addr().unwrap());

    om_backend::serve(
        listener,
        database.app.clone(),
        storage.store(),
        async move {
            stop.recv().await;
        },
    )
    .await
    .unwrap();
}
