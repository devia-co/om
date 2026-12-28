//! The database schema, tested against a real Postgres started for each test.

mod common;

use common::*;
use om_backend::db;
use sqlx::{Row, postgres::PgSslMode};

#[tokio::test]
async fn migrations_can_be_applied_again_without_effect() {
    let database = Database::start().await;
    database.record_voice_entry().await;

    db::migrate(&database.owner).await.unwrap();

    assert_eq!(count(&database.owner, "entries").await, 1);
}

#[tokio::test]
async fn connecting_with_an_unusable_address_fails() {
    assert!(db::connect("this is not a database address").await.is_err());
}

#[test]
fn a_database_on_another_machine_is_always_verified() {
    for asked in [
        "",
        "?sslmode=require",
        "?sslmode=disable",
        "?sslmode=prefer",
    ] {
        let options =
            db::connect_options(&format!("postgres://om:secret@db.example.com/om{asked}")).unwrap();

        assert!(
            matches!(options.get_ssl_mode(), PgSslMode::VerifyFull),
            "{asked:?} was not turned into full verification"
        );
    }
}

#[test]
fn a_database_on_this_machine_is_left_as_the_address_asks() {
    for host in ["localhost", "127.0.0.1", "[::1]"] {
        let options =
            db::connect_options(&format!("postgres://om:secret@{host}/om?sslmode=disable"))
                .unwrap();

        assert!(
            matches!(options.get_ssl_mode(), PgSslMode::Disable),
            "{host} was not left alone"
        );
    }
}

#[tokio::test]
async fn a_database_on_another_machine_without_a_certificate_is_refused() {
    let database = Database::start().await;
    // The same test database, reached by a name that is not this machine's:
    // it offers no certificate, so the connection must not be made.
    let (_, port) = database.server.address.rsplit_once(':').unwrap();
    let url = format!("postgres://postgres:postgres@localhost.:{port}/postgres");

    let refusal = db::connect(&url).await.unwrap_err();

    assert!(matches!(refusal, sqlx::Error::Tls(_)), "{refusal}");
}

#[tokio::test]
async fn the_application_can_record_and_read_a_voice_entry() {
    let database = Database::start().await;

    let entry_id = database.record_voice_entry().await;

    let row = sqlx::query(
        "SELECT e.kind, e.source, e.thread, e.body, e.meta::text, b.mime, b.bytes, b.duration_ms,
                e.recorded_at >= e.occurred_at
         FROM entries e JOIN blobs b ON b.hash = e.blob_hash
         WHERE e.id = $1::uuid",
    )
    .bind(&entry_id)
    .fetch_one(&database.app)
    .await
    .unwrap();
    assert_eq!(row.get::<String, _>(0), "voice");
    assert_eq!(row.get::<String, _>(1), "manual");
    assert_eq!(row.get::<Option<String>, _>(2), None);
    assert_eq!(row.get::<Option<String>, _>(3), None);
    assert_eq!(row.get::<String, _>(4), "{}");
    assert_eq!(row.get::<String, _>(5), "audio/flac");
    assert_eq!(row.get::<i64, _>(6), 1024);
    assert_eq!(row.get::<Option<i64>, _>(7), Some(2500));
    assert!(row.get::<bool, _>(8));
}

#[tokio::test]
async fn the_application_cannot_change_or_remove_facts() {
    let database = Database::start().await;
    database.record_voice_entry().await;

    for statement in [
        "UPDATE entries SET body = 'rewritten'",
        "DELETE FROM entries",
        "TRUNCATE entries CASCADE",
        "UPDATE blobs SET bytes = 1",
        "DELETE FROM blobs",
        "TRUNCATE blobs CASCADE",
        "UPDATE owners SET created_at = now()",
        "DELETE FROM owners",
        "TRUNCATE owners CASCADE",
    ] {
        assert_eq!(
            code(execute(&database.app, statement).await),
            INSUFFICIENT_PRIVILEGE,
            "{statement}"
        );
    }
    assert_eq!(count(&database.owner, "entries").await, 1);
    assert_eq!(count(&database.owner, "blobs").await, 1);
    assert_eq!(count(&database.owner, "owners").await, 1);
}

#[tokio::test]
async fn not_even_the_owner_can_change_or_remove_facts() {
    let database = Database::start().await;
    database.record_voice_entry().await;

    for statement in [
        "UPDATE entries SET body = 'rewritten'",
        "DELETE FROM entries",
        "TRUNCATE entries CASCADE",
        "UPDATE blobs SET bytes = 1",
        "DELETE FROM blobs",
        "TRUNCATE blobs CASCADE",
        "UPDATE owners SET created_at = now()",
        "DELETE FROM owners",
        "TRUNCATE owners CASCADE",
    ] {
        let result = execute(&database.owner, statement).await;
        let message = result.as_ref().unwrap_err().to_string();
        assert!(
            message.contains("facts are immutable"),
            "{statement}: {message}"
        );
        assert_eq!(code(result), RESTRICT_VIOLATION, "{statement}");
    }
    assert_eq!(count(&database.owner, "entries").await, 1);
}

#[tokio::test]
async fn the_owner_can_remove_a_fact_only_by_lifting_the_guard_on_purpose() {
    let database = Database::start().await;
    database.record_voice_entry().await;

    execute(
        &database.owner,
        "ALTER TABLE entries DISABLE TRIGGER entries_immutable",
    )
    .await
    .unwrap();
    let removed = execute(&database.owner, "DELETE FROM entries")
        .await
        .unwrap();
    execute(
        &database.owner,
        "ALTER TABLE entries ENABLE TRIGGER entries_immutable",
    )
    .await
    .unwrap();

    assert_eq!(removed, 1);
    // The application cannot lift the guard itself.
    assert_eq!(
        code(
            execute(
                &database.app,
                "ALTER TABLE entries DISABLE TRIGGER entries_immutable"
            )
            .await
        ),
        INSUFFICIENT_PRIVILEGE
    );
}

#[tokio::test]
async fn a_correction_is_a_new_entry_that_points_at_the_original() {
    let database = Database::start().await;
    let owner_id = database.add_owner().await;
    let original = database
        .add_entry(&owner_id, "text", None, None)
        .await
        .unwrap();

    let correction = database
        .add_entry(&owner_id, "text", None, Some(&original))
        .await
        .unwrap();

    let parent: String = sqlx::query("SELECT parent_id::text FROM entries WHERE id = $1::uuid")
        .bind(&correction)
        .fetch_one(&database.app)
        .await
        .unwrap()
        .get(0);
    assert_eq!(parent, original);
    assert_eq!(count(&database.app, "entries").await, 2);
}

#[tokio::test]
async fn sending_the_same_entry_twice_is_refused() {
    let database = Database::start().await;
    let entry_id = database.record_voice_entry().await;

    let again = sqlx::query(
        "INSERT INTO entries (id, owner_id, occurred_at, kind)
         SELECT id, owner_id, occurred_at, kind FROM entries WHERE id = $1::uuid",
    )
    .bind(&entry_id)
    .execute(&database.app)
    .await;

    assert_eq!(code(again), UNIQUE_VIOLATION);
}

#[tokio::test]
async fn an_entry_must_refer_to_things_that_exist() {
    let database = Database::start().await;
    let owner_id = database.add_owner().await;
    let nobody = "00000000-0000-7000-8000-000000000000";

    assert_eq!(
        code(
            database
                .add_entry(&owner_id, "voice", Some(HASH_A), None)
                .await
        ),
        FOREIGN_KEY_VIOLATION,
        "a file that was never stored"
    );
    assert_eq!(
        code(
            database
                .add_entry(&owner_id, "text", None, Some(nobody))
                .await
        ),
        FOREIGN_KEY_VIOLATION,
        "a parent that does not exist"
    );
    assert_eq!(
        code(database.add_entry(nobody, "text", None, None).await),
        FOREIGN_KEY_VIOLATION,
        "an owner that does not exist"
    );
    assert_eq!(
        code(database.add_entry(&owner_id, "", None, None).await),
        CHECK_VIOLATION,
        "an empty kind"
    );
    assert_eq!(
        code(
            sqlx::query(
                "INSERT INTO entries (id, owner_id, kind) VALUES (uuidv7(), $1::uuid, 'text')"
            )
            .bind(&owner_id)
            .execute(&database.app)
            .await
        ),
        NOT_NULL_VIOLATION,
        "no time of occurrence"
    );
}

#[tokio::test]
async fn a_blob_must_be_named_by_a_sha256_hash() {
    let database = Database::start().await;

    for hash in [
        "",
        "abc",
        &HASH_A.to_uppercase(),
        &format!("{HASH_A}a"),
        &HASH_A.replace('a', "g"),
    ] {
        let result =
            sqlx::query("INSERT INTO blobs (hash, mime, bytes) VALUES ($1, 'audio/flac', 1)")
                .bind(hash)
                .execute(&database.app)
                .await;
        assert_eq!(code(result), CHECK_VIOLATION, "{hash:?}");
    }
    assert_eq!(
        code(
            sqlx::query("INSERT INTO blobs (hash, mime, bytes) VALUES ($1, 'audio/flac', -1)")
                .bind(HASH_A)
                .execute(&database.app)
                .await
        ),
        CHECK_VIOLATION,
        "a negative size"
    );
}

#[tokio::test]
async fn derivations_can_be_replaced_but_not_edited() {
    let database = Database::start().await;
    let entry_id = database.record_voice_entry().await;
    let add = |model: &'static str, content: &'static str| {
        sqlx::query(
            "INSERT INTO derivations (entry_id, kind, model, content, detail)
             VALUES ($1::uuid, 'transcript', $2, $3, '{\"language\": \"pt\"}')",
        )
        .bind(&entry_id)
        .bind(model)
        .bind(content)
        .execute(&database.app)
    };
    add("whisper-small", "ola mundo").await.unwrap();
    add("whisper-large", "Olá, mundo.").await.unwrap();

    // The newest one is the one shown.
    let latest = sqlx::query(
        "SELECT model, content, detail->>'language' FROM derivations
         WHERE entry_id = $1::uuid AND kind = 'transcript'
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(&entry_id)
    .fetch_one(&database.app)
    .await
    .unwrap();
    assert_eq!(latest.get::<String, _>(0), "whisper-large");
    assert_eq!(latest.get::<String, _>(1), "Olá, mundo.");
    assert_eq!(latest.get::<String, _>(2), "pt");

    // An old one can be dropped; none can be edited in place.
    let dropped = execute(
        &database.app,
        "DELETE FROM derivations WHERE model = 'whisper-small'",
    )
    .await
    .unwrap();
    assert_eq!(dropped, 1);
    assert_eq!(
        code(execute(&database.app, "UPDATE derivations SET content = 'edited'").await),
        INSUFFICIENT_PRIVILEGE
    );
    // Dropping derivations leaves the fact untouched.
    assert_eq!(count(&database.app, "entries").await, 1);
}

#[tokio::test]
async fn a_job_moves_through_its_states() {
    let database = Database::start().await;
    let entry_id = database.record_voice_entry().await;

    let row = sqlx::query(
        "INSERT INTO jobs (entry_id, kind) VALUES ($1::uuid, 'transcribe')
         RETURNING id::text, status, attempts",
    )
    .bind(&entry_id)
    .fetch_one(&database.app)
    .await
    .unwrap();
    let job_id: String = row.get(0);
    assert_eq!(row.get::<String, _>(1), "waiting");
    assert_eq!(row.get::<i32, _>(2), 0);

    let failed = sqlx::query(
        "UPDATE jobs SET status = 'failed', attempts = attempts + 1, last_error = 'model crashed', updated_at = now()
         WHERE id = $1::uuid RETURNING status, attempts, last_error, updated_at >= created_at",
    )
    .bind(&job_id)
    .fetch_one(&database.app)
    .await
    .unwrap();
    assert_eq!(failed.get::<String, _>(0), "failed");
    assert_eq!(failed.get::<i32, _>(1), 1);
    assert_eq!(
        failed.get::<Option<String>, _>(2).as_deref(),
        Some("model crashed")
    );
    assert!(failed.get::<bool, _>(3));

    assert_eq!(
        code(execute(&database.app, "UPDATE jobs SET status = 'paused'").await),
        CHECK_VIOLATION,
        "a state that does not exist"
    );
    assert_eq!(
        code(execute(&database.app, "UPDATE jobs SET attempts = -1").await),
        CHECK_VIOLATION
    );
}

#[tokio::test]
async fn the_application_role_cannot_alter_the_database() {
    let database = Database::start().await;

    for statement in [
        "CREATE TABLE scratch (id int)",
        "DROP TABLE entries",
        "ALTER TABLE entries ADD COLUMN extra text",
        "CREATE ROLE intruder",
    ] {
        assert_eq!(
            code(execute(&database.app, statement).await),
            INSUFFICIENT_PRIVILEGE,
            "{statement}"
        );
    }

    // Granting itself more is not an error in Postgres, only a warning that
    // nothing was granted. Check that nothing was.
    execute(&database.app, "GRANT UPDATE, DELETE ON entries TO om_app")
        .await
        .unwrap();
    let can_change: bool = sqlx::query(
        "SELECT has_table_privilege('om_app', 'entries', 'UPDATE')
             OR has_table_privilege('om_app', 'entries', 'DELETE')",
    )
    .fetch_one(&database.owner)
    .await
    .unwrap()
    .get(0);
    assert!(!can_change);
}

#[tokio::test]
async fn migrating_refuses_an_application_role_with_too_much_power() {
    // What Neon does to a role created through its console or API: it becomes
    // able to write to every table whatever the grants say.
    let server = Server::start().await;
    let owner = server.owner().await;
    execute(&owner, "CREATE ROLE om_app LOGIN").await.unwrap();
    execute(&owner, "GRANT pg_write_all_data TO om_app")
        .await
        .unwrap();

    let error = db::migrate(&owner).await.unwrap_err().to_string();

    assert!(error.contains("om_app has more privileges"), "{error}");
    // Nothing was created.
    let tables: i64 = sqlx::query("SELECT count(*) FROM pg_tables WHERE tablename = 'entries'")
        .fetch_one(&owner)
        .await
        .unwrap()
        .get(0);
    assert_eq!(tables, 0);
}
