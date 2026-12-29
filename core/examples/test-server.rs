//! The real server, with a real database and file store and one person
//! enrolled, for end-to-end tests that are not written in Rust: the Android
//! app's run on an emulator and reach it over the network (ADR 0041).
//!
//! Everything in it is thrown away when it stops. It prints the secret for
//! the authenticator, then where it listens, and serves until told to stop.
//! `OM_TEST_LISTEN` names the address; the default is port 8787 on every
//! interface, which an Android emulator reaches as `10.0.2.2:8787`.

#[path = "../../backend/tests/common/mod.rs"]
mod common;

use common::{Database, Storage};
use om_backend::auth;
use tokio::{
    net::TcpListener,
    signal::unix::{SignalKind, signal},
};

#[tokio::main]
async fn main() {
    let address = std::env::var("OM_TEST_LISTEN").unwrap_or_else(|_| "0.0.0.0:8787".to_string());
    let database = Database::start().await;
    let storage = Storage::start().await;
    let enrolment = auth::enrol(&database.owner).await.unwrap();
    let listener = TcpListener::bind(&address).await.unwrap();
    let mut stop = signal(SignalKind::terminate()).unwrap();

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
