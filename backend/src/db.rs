//! The database: connecting to it and bringing its schema up to date.

use sqlx::{
    PgPool,
    migrate::{MigrateError, Migrator},
    postgres::{PgConnectOptions, PgSslMode},
};

/// The migrations in `backend/migrations`, compiled into the program so the
/// deployed binary carries its own schema.
static MIGRATIONS: Migrator = sqlx::migrate!("./migrations");

/// How to connect to the database at `url`
/// (`postgres://user:password@host/database`).
///
/// A database on another machine is always reached over an encrypted
/// connection whose certificate is checked, both that a known authority
/// signed it and that it names the host asked for. This holds whatever the
/// address says: `sslmode=require` on its own encrypts but accepts any
/// certificate, so anyone between this program and the database could pose
/// as the database. See ADR 0023.
///
/// A database on this machine, as in tests and local development, is left
/// as the address asks.
pub fn connect_options(url: &str) -> Result<PgConnectOptions, sqlx::Error> {
    let options: PgConnectOptions = url.parse()?;
    if matches!(
        options.get_host(),
        "localhost" | "127.0.0.1" | "::1" | "[::1]"
    ) {
        Ok(options)
    } else {
        Ok(options.ssl_mode(PgSslMode::VerifyFull))
    }
}

/// Opens a pool of connections to the database at `url`.
pub async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPool::connect_with(connect_options(url)?).await
}

/// Applies every migration that has not been applied yet. Must run as the
/// database owner, not as the application role.
pub async fn migrate(pool: &PgPool) -> Result<(), MigrateError> {
    MIGRATIONS.run(pool).await
}

/// Why the application role's password was not set.
#[derive(Debug)]
pub enum PasswordError {
    /// The password is not one this program will put into a statement.
    Unsuitable,
    Database(sqlx::Error),
}

impl std::fmt::Display for PasswordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PasswordError::Unsuitable => write!(
                f,
                "the password must be at least 32 characters, letters and digits only"
            ),
            PasswordError::Database(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for PasswordError {}

impl From<sqlx::Error> for PasswordError {
    fn from(error: sqlx::Error) -> Self {
        PasswordError::Database(error)
    }
}

/// Lets the application role, `om_app`, sign in to the database with
/// `password`. The first migration creates that role unable to sign in
/// (ADR 0018); the deploy runs this after migrating. Must run as the
/// database owner. Setting the same password again is harmless.
///
/// Postgres does not take a password as a bound parameter, so it has to be
/// written into the statement. Only long passwords made of letters and
/// digits are accepted, which leaves nothing that could end the quoted text.
pub async fn set_app_password(pool: &PgPool, password: &str) -> Result<(), PasswordError> {
    if password.len() < 32 || !password.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(PasswordError::Unsuitable);
    }
    let statement = format!("ALTER ROLE om_app LOGIN PASSWORD '{password}'");
    sqlx::query(sqlx::AssertSqlSafe(statement))
        .execute(pool)
        .await?;
    Ok(())
}
