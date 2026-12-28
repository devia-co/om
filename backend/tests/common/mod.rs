//! Shared by the integration tests: a real Postgres started for each test.
//!
//! Every test gets its own server, with the migrations applied by the owner
//! and a second connection as `om_app`, the role the backend uses.

// Each test file uses a different part of this.
#![allow(dead_code)]

use om_backend::db;
use sqlx::{PgPool, Row};
use testcontainers_modules::{
    postgres::Postgres,
    testcontainers::{ContainerAsync, ImageExt, runners::AsyncRunner},
};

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
