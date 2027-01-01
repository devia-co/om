//! Shared by the integration tests: a real Postgres started for each test.
//!
//! Every test gets its own server, with the migrations applied by the owner
//! and a second connection as `om_app`, the role the backend uses.

// Each test file uses a different part of this.
#![allow(dead_code)]

use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use om_backend::{
    blobs::{BlobError, BlobStore, S3BlobStore, S3Settings},
    db,
};
use sqlx::{PgPool, Row};
use testcontainers_modules::{
    minio::MinIO,
    postgres::Postgres,
    testcontainers::{ContainerAsync, ImageExt, runners::AsyncRunner},
};

/// A one-second recording: FLAC, mono, 16 kHz.
pub const ONE_SECOND: &[u8] = include_bytes!("../fixtures/one-second.flac");

/// A local S3-compatible server with one empty bucket. Tests never touch
/// Backblaze.
pub struct Storage {
    _container: ContainerAsync<MinIO>,
    pub endpoint: String,
}

impl Storage {
    pub const BUCKET: &str = "om-test";
    pub const REGION: &str = "us-east-1";
    pub const KEY_ID: &str = "minioadmin";
    pub const KEY: &str = "minioadmin";

    pub async fn start() -> Storage {
        let container = MinIO::default()
            // A folder in the server's data directory is a bucket.
            .with_copy_to(format!("/data/{}/.keep", Self::BUCKET), Vec::new())
            // As root, so that the server may write into that folder.
            .with_user("0")
            .start()
            .await
            .unwrap();
        let host = container.get_host().await.unwrap();
        let port = container.get_host_port_ipv4(9000).await.unwrap();
        Storage {
            _container: container,
            endpoint: format!("http://{host}:{port}"),
        }
    }

    pub fn store(&self) -> Arc<dyn BlobStore> {
        Arc::new(
            S3BlobStore::new(S3Settings {
                endpoint: self.endpoint.clone(),
                region: Self::REGION.to_string(),
                bucket: Self::BUCKET.to_string(),
                key_id: Self::KEY_ID.to_string(),
                key: Self::KEY.to_string(),
            })
            .unwrap(),
        )
    }
}

/// A file store that is down: every call fails.
pub struct BrokenStore;

#[async_trait]
impl BlobStore for BrokenStore {
    async fn put(&self, _hash: &str, _bytes: Bytes) -> Result<(), BlobError> {
        Err(BlobError("the store is down".to_string()))
    }

    async fn get(&self, _hash: &str) -> Result<Bytes, BlobError> {
        Err(BlobError("the store is down".to_string()))
    }
}

/// Postgres error codes the tests expect.
pub const INSUFFICIENT_PRIVILEGE: &str = "42501";
pub const RESTRICT_VIOLATION: &str = "23001";
pub const UNIQUE_VIOLATION: &str = "23505";
pub const FOREIGN_KEY_VIOLATION: &str = "23503";
pub const CHECK_VIOLATION: &str = "23514";
pub const NOT_NULL_VIOLATION: &str = "23502";

pub const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

pub struct Server {
    // Kept so the server lives as long as the test.
    pub _container: ContainerAsync<Postgres>,
    pub address: String,
}

impl Server {
    /// Starts an empty Postgres of the version used in production.
    pub async fn start() -> Server {
        let container = Postgres::default().with_tag("18").start().await.unwrap();
        let host = container.get_host().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        Server {
            _container: container,
            address: format!("{host}:{port}"),
        }
    }

    /// The address to connect with as `user`.
    pub fn url_as(&self, user: &str, password: &str) -> String {
        format!("postgres://{user}:{password}@{}/postgres", self.address)
    }

    pub async fn connect_as(&self, user: &str, password: &str) -> PgPool {
        db::connect(&self.url_as(user, password)).await.unwrap()
    }

    pub fn owner_url(&self) -> String {
        self.url_as("postgres", "postgres")
    }

    pub async fn owner(&self) -> PgPool {
        self.connect_as("postgres", "postgres").await
    }
}

pub struct Database {
    pub server: Server,
    /// The database owner: runs migrations, may do anything.
    pub owner: PgPool,
    /// The role the backend connects as.
    pub app: PgPool,
}

impl Database {
    /// A migrated database with both connections ready.
    pub async fn start() -> Database {
        let server = Server::start().await;
        let owner = server.owner().await;
        db::migrate(&owner).await.unwrap();
        // Migrations create the role without a password; setting one is a
        // separate step, here as in production.
        execute(&owner, "ALTER ROLE om_app LOGIN PASSWORD 'app'")
            .await
            .unwrap();
        let app = server.connect_as("om_app", "app").await;
        Database { server, owner, app }
    }

    /// Adds an owner, a blob and a voice entry as the application would, and
    /// returns the entry's id.
    pub async fn record_voice_entry(&self) -> String {
        let owner_id = self.add_owner().await;
        self.add_blob(HASH_A).await;
        self.add_entry(&owner_id, "voice", Some(HASH_A), None)
            .await
            .unwrap()
    }

    pub async fn add_owner(&self) -> String {
        sqlx::query("INSERT INTO owners DEFAULT VALUES RETURNING id::text")
            .fetch_one(&self.app)
            .await
            .unwrap()
            .get(0)
    }

    pub async fn add_blob(&self, hash: &str) {
        sqlx::query("INSERT INTO blobs (hash, mime, bytes, duration_ms) VALUES ($1, 'audio/flac', 1024, 2500)")
            .bind(hash)
            .execute(&self.app)
            .await
            .unwrap();
    }

    pub async fn add_entry(
        &self,
        owner_id: &str,
        kind: &str,
        blob_hash: Option<&str>,
        parent_id: Option<&str>,
    ) -> Result<String, sqlx::Error> {
        sqlx::query(
            "INSERT INTO entries (id, owner_id, occurred_at, kind, blob_hash, parent_id)
             VALUES (uuidv7(), $1::uuid, now(), $2, $3, $4::uuid)
             RETURNING id::text",
        )
        .bind(owner_id)
        .bind(kind)
        .bind(blob_hash)
        .bind(parent_id)
        .fetch_one(&self.app)
        .await
        .map(|row| row.get(0))
    }
}

pub async fn execute(pool: &PgPool, sql: &'static str) -> Result<u64, sqlx::Error> {
    sqlx::query(sql)
        .execute(pool)
        .await
        .map(|done| done.rows_affected())
}

/// `table` is always one of the fixed names used in this file.
pub async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
        .get(0)
}

/// The Postgres error code of a failed statement.
pub fn code<T: std::fmt::Debug>(result: Result<T, sqlx::Error>) -> String {
    let error = result.expect_err("the statement should have been refused");
    error
        .as_database_error()
        .expect("a database error")
        .code()
        .expect("an error code")
        .into_owned()
}

/// Fails unless the API's documentation says that `method path` can answer
/// with `status`. Called for every reply the HTTP tests receive, so that the
/// documentation cannot fall behind what the server does.
pub fn assert_documented(method: &str, path: &str, status: u16) {
    // Any request can fail with 500; that is said once, not per route.
    if status == 500 {
        return;
    }
    let document: serde_json::Value = serde_json::from_str(&om_backend::openapi()).unwrap();
    let path = path.split('?').next().unwrap();
    let described = path.starts_with("/entries/") && path.ends_with("/description");
    let read_again = path.starts_with("/entries/") && path.ends_with("/reading");
    let written = path.starts_with("/entries/") && path.ends_with("/document");
    let template = match path.strip_prefix("/blobs/") {
        Some(_) => "/blobs/{hash}",
        None if described => "/entries/{id}/description",
        None if read_again => "/entries/{id}/reading",
        None if written => "/entries/{id}/document",
        None => path,
    };
    let responses = &document["paths"][template][method.to_lowercase()]["responses"];
    assert!(
        responses.get(status.to_string()).is_some(),
        "{method} {template} answered {status}, which the API documentation does not mention"
    );
}

/// Where the smallest Whisper model is (`scripts/fetch-test-model.sh`
/// downloads it). `OM_TEST_MODELS` names another folder, for runs that build
/// a copy of this project elsewhere, as mutation testing does.
pub fn test_model() -> String {
    let folder = std::env::var("OM_TEST_MODELS")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/target/test-models").into());
    format!("{folder}/ggml-tiny-q5_1.bin")
}
