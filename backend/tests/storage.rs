//! The S3 file store against a real S3-compatible server.

mod common;

use bytes::Bytes;
use common::*;

#[tokio::test]
async fn a_stored_file_comes_back_unchanged() {
    let storage = Storage::start().await;
    let store = storage.store();

    store
        .put("abc123", Bytes::from_static(ONE_SECOND))
        .await
        .unwrap();

    assert_eq!(store.get("abc123").await.unwrap(), ONE_SECOND);
}

#[tokio::test]
async fn storing_the_same_file_again_is_harmless() {
    let storage = Storage::start().await;
    let store = storage.store();

    store
        .put("abc123", Bytes::from_static(b"same"))
        .await
        .unwrap();
    store
        .put("abc123", Bytes::from_static(b"same"))
        .await
        .unwrap();

    assert_eq!(store.get("abc123").await.unwrap(), "same");
}

#[tokio::test]
async fn asking_for_a_file_that_was_never_stored_is_an_error() {
    let storage = Storage::start().await;

    let error = storage.store().get("missing").await.unwrap_err();

    assert!(error.to_string().contains("sha256/missing"), "{error}");
}

#[tokio::test]
async fn files_survive_a_new_connection_to_the_store() {
    let storage = Storage::start().await;
    storage
        .store()
        .put("abc123", Bytes::from_static(b"kept"))
        .await
        .unwrap();

    assert_eq!(storage.store().get("abc123").await.unwrap(), "kept");
}
