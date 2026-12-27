//! The database: connecting to it and bringing its schema up to date.

use sqlx::{
    PgPool,
    migrate::{MigrateError, Migrator},
};

/// The migrations in `backend/migrations`, compiled into the program so the
/// deployed binary carries its own schema.
static MIGRATIONS: Migrator = sqlx::migrate!("./migrations");

/// Opens a pool of connections to the database at `url`
/// (`postgres://user:password@host/database`).
pub async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPool::connect(url).await
}

/// Applies every migration that has not been applied yet. Must run as the
/// database owner, not as the application role.
pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    MIGRATIONS.run(pool).await
}
