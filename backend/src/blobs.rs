//! Where files (recordings, later images) are kept. Files are named by the
//! SHA-256 of their contents, so a file is stored once and can be verified.

use async_trait::async_trait;
use bytes::Bytes;
use object_store::{ObjectStore, ObjectStoreExt, aws::AmazonS3Builder, path::Path};

/// A failure of the file store, as text for the server's log.
#[derive(Debug)]
pub struct BlobError(pub String);

impl std::fmt::Display for BlobError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for BlobError {}

impl From<object_store::Error> for BlobError {
    fn from(error: object_store::Error) -> Self {
        BlobError(error.to_string())
    }
}

/// The file store, as the rest of the backend sees it. Production uses
/// Backblaze B2; tests use a local S3-compatible server, or a stand-in that
/// fails on purpose.
#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Stores `bytes` under `hash`. Storing the same file again is harmless.
    async fn put(&self, hash: &str, bytes: Bytes) -> Result<(), BlobError>;

    /// The file stored under `hash`. Asking for one that is not there is an
    /// error: callers only ask for files the database says exist.
    async fn get(&self, hash: &str) -> Result<Bytes, BlobError>;
}

/// How to reach an S3-compatible bucket.
pub struct S3Settings {
    /// For example `https://s3.eu-central-003.backblazeb2.com`.
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub key_id: String,
    pub key: String,
}

/// A bucket in any S3-compatible service.
pub struct S3BlobStore {
    bucket: Box<dyn ObjectStore>,
}

impl S3BlobStore {
    pub fn new(settings: S3Settings) -> Result<S3BlobStore, BlobError> {
        let bucket = AmazonS3Builder::new()
            // Plain HTTP only when the address itself asks for it: a local
            // server in tests. Production addresses are HTTPS.
            .with_allow_http(settings.endpoint.starts_with("http://"))
            .with_endpoint(settings.endpoint)
            .with_region(settings.region)
            .with_bucket_name(settings.bucket)
            .with_access_key_id(settings.key_id)
            .with_secret_access_key(settings.key)
            .build()?;
        Ok(S3BlobStore {
            bucket: Box::new(bucket),
        })
    }
}

/// Where in the bucket a file lives.
fn location(hash: &str) -> Path {
    Path::from(format!("sha256/{hash}"))
}

#[async_trait]
impl BlobStore for S3BlobStore {
    async fn put(&self, hash: &str, bytes: Bytes) -> Result<(), BlobError> {
        self.bucket.put(&location(hash), bytes.into()).await?;
        Ok(())
    }

    async fn get(&self, hash: &str) -> Result<Bytes, BlobError> {
        Ok(self.bucket.get(&location(hash)).await?.bytes().await?)
    }
}
