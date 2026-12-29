//! Signing in with authenticator-app codes, against a real Postgres: first
//! the rules themselves, with the clock under the test's control, then the
//! HTTP routes on top of them.

mod common;

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use common::*;
use http_body_util::BodyExt;
use om_backend::auth::{self, Enrolment, SESSION_IDLE_LIMIT, SignIn};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use time::{Duration, OffsetDateTime};
use totp_rs::Totp;
use tower::ServiceExt;

/// A fixed moment, so the rules can be tested without waiting.
fn noon() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

/// The code the owner's authenticator app would show at `moment`.
fn code_at(enrolment: &Enrolment, moment: OffsetDateTime) -> String {
    Totp::from_url(&enrolment.url)
        .unwrap()
        .generate(moment.unix_timestamp() as u64)
        .to_string()
}

/// A code that is certainly not the right one at `moment`.
fn wrong_code_at(enrolment: &Enrolment, moment: OffsetDateTime) -> String {
    let valid: Vec<String> = [-30, 0, 30]
        .map(|seconds| code_at(enrolment, moment + Duration::seconds(seconds)))
        .to_vec();
    ["000000", "111111", "222222", "333333"]
        .into_iter()
        .find(|code| !valid.contains(&code.to_string()))
        .unwrap()
        .to_string()
}

fn token_of(outcome: SignIn) -> String {
    match outcome {
        SignIn::SignedIn { token } => token,
        other => panic!("expected to be signed in, got {other:?}"),
    }
}

/// A database with the owner enrolled.
async fn enrolled() -> (Database, Enrolment) {
    let database = Database::start().await;
    let enrolment = auth::enrol(&database.owner).await.unwrap();
    (database, enrolment)
}

async fn guard_state(pool: &PgPool) -> (i32, Option<OffsetDateTime>) {
    let row = sqlx::query("SELECT failed_attempts, locked_until FROM totp_credentials")
        .fetch_one(pool)
        .await
        .unwrap();
    (row.get(0), row.get(1))
}

// ---- The rules ----

#[tokio::test]
async fn the_right_code_starts_a_session() {
    let (database, enrolment) = enrolled().await;

    let outcome = auth::sign_in(&database.app, noon(), &code_at(&enrolment, noon()))
        .await
        .unwrap();

    let token = token_of(outcome);
    let owner = auth::authenticate(&database.app, noon(), &token)
        .await
        .unwrap();
    let only_owner: uuid::Uuid = sqlx::query("SELECT id FROM owners")
        .fetch_one(&database.app)
        .await
        .unwrap()
        .get(0);
    assert_eq!(owner, Some(only_owner));
}

#[tokio::test]
async fn the_token_itself_is_not_stored() {
    let (database, enrolment) = enrolled().await;
    let token = token_of(
        auth::sign_in(&database.app, noon(), &code_at(&enrolment, noon()))
            .await
            .unwrap(),
    );

    let stored: Vec<u8> = sqlx::query("SELECT token_hash FROM sessions")
        .fetch_one(&database.owner)
        .await
        .unwrap()
        .get(0);

    assert_eq!(stored.len(), 32);
    assert_ne!(stored, token.as_bytes());
    let as_text: String = stored.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_ne!(as_text, token);
}

#[tokio::test]
async fn a_wrong_code_is_refused_and_starts_nothing() {
    let (database, enrolment) = enrolled().await;

    let outcome = auth::sign_in(&database.app, noon(), &wrong_code_at(&enrolment, noon()))
        .await
        .unwrap();

    assert_eq!(outcome, SignIn::WrongCode);
    assert_eq!(count(&database.owner, "sessions").await, 0);
    // Nor is anything that is not six digits, however often it is tried.
    // (Two days apart each, so that the lock is not what refuses them.)
    let mut moment = noon();
    for nonsense in ["", "12345", "1234567", "abcdef", "' OR 1=1 --"] {
        moment += Duration::days(2);
        let outcome = auth::sign_in(&database.app, moment, nonsense)
            .await
            .unwrap();
        assert!(!matches!(outcome, SignIn::SignedIn { .. }), "{nonsense:?}");
    }
    assert_eq!(count(&database.owner, "sessions").await, 0);
}

#[tokio::test]
async fn nobody_can_sign_in_before_the_owner_is_enrolled() {
    let database = Database::start().await;

    let outcome = auth::sign_in(&database.app, noon(), "123456")
        .await
        .unwrap();

    assert_eq!(outcome, SignIn::WrongCode);
}

#[tokio::test]
async fn a_code_works_only_once() {
    let (database, enrolment) = enrolled().await;
    let code = code_at(&enrolment, noon());
    token_of(auth::sign_in(&database.app, noon(), &code).await.unwrap());

    let again = auth::sign_in(&database.app, noon(), &code).await.unwrap();
    // Nor does an older code, once a newer one has been used.
    let older = code_at(&enrolment, noon() - Duration::seconds(30));
    let earlier = auth::sign_in(&database.app, noon(), &older).await.unwrap();

    assert_eq!(again, SignIn::WrongCode);
    assert_eq!(earlier, SignIn::WrongCode);
    assert_eq!(count(&database.owner, "sessions").await, 1);
}

#[tokio::test]
async fn a_code_from_the_neighbouring_half_minute_is_accepted_but_no_older() {
    let (database, enrolment) = enrolled().await;

    let stale = code_at(&enrolment, noon() - Duration::seconds(90));
    assert_eq!(
        auth::sign_in(&database.app, noon(), &stale).await.unwrap(),
        SignIn::WrongCode
    );
    let previous = code_at(&enrolment, noon() - Duration::seconds(30));
    token_of(
        auth::sign_in(&database.app, noon(), &previous)
            .await
            .unwrap(),
    );
}

#[tokio::test]
async fn three_wrong_codes_lock_sign_in_even_for_the_right_code() {
    let (database, enrolment) = enrolled().await;
    let wrong = wrong_code_at(&enrolment, noon());

    assert_eq!(
        auth::sign_in(&database.app, noon(), &wrong).await.unwrap(),
        SignIn::WrongCode
    );
    assert_eq!(
        auth::sign_in(&database.app, noon(), &wrong).await.unwrap(),
        SignIn::WrongCode
    );
    let third = auth::sign_in(&database.app, noon(), &wrong).await.unwrap();

    let until = noon() + Duration::minutes(1);
    assert_eq!(third, SignIn::Locked { until });
    // The right code is refused too, and trying does not extend the lock.
    let almost = until - Duration::seconds(1);
    assert_eq!(
        auth::sign_in(&database.app, almost, &code_at(&enrolment, almost))
            .await
            .unwrap(),
        SignIn::Locked { until }
    );
    assert_eq!(guard_state(&database.owner).await, (3, Some(until)));
    assert_eq!(count(&database.owner, "sessions").await, 0);
}

#[tokio::test]
async fn after_a_lock_each_further_wrong_code_locks_for_twice_as_long() {
    let (database, enrolment) = enrolled().await;
    let wrong = wrong_code_at(&enrolment, noon());
    for _ in 0..3 {
        auth::sign_in(&database.app, noon(), &wrong).await.unwrap();
    }

    let mut moment = noon() + Duration::minutes(1);
    for minutes in [2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 1440, 1440] {
        let wrong = wrong_code_at(&enrolment, moment);
        let outcome = auth::sign_in(&database.app, moment, &wrong).await.unwrap();
        let until = moment + Duration::minutes(minutes);
        assert_eq!(outcome, SignIn::Locked { until }, "{minutes} minutes");
        moment = until;
    }
}

#[tokio::test]
async fn the_right_code_after_a_lock_clears_the_count() {
    let (database, enrolment) = enrolled().await;
    let wrong = wrong_code_at(&enrolment, noon());
    for _ in 0..3 {
        auth::sign_in(&database.app, noon(), &wrong).await.unwrap();
    }
    let later = noon() + Duration::minutes(1);

    token_of(
        auth::sign_in(&database.app, later, &code_at(&enrolment, later))
            .await
            .unwrap(),
    );

    assert_eq!(guard_state(&database.owner).await, (0, None));
    // So the next slip is a plain wrong code again, not a lock.
    let wrong = wrong_code_at(&enrolment, later);
    assert_eq!(
        auth::sign_in(&database.app, later, &wrong).await.unwrap(),
        SignIn::WrongCode
    );
}

#[tokio::test]
async fn guesses_sent_at_the_same_time_are_all_counted() {
    let (database, enrolment) = enrolled().await;
    let wrong = wrong_code_at(&enrolment, noon());

    let outcomes = tokio::join!(
        auth::sign_in(&database.app, noon(), &wrong),
        auth::sign_in(&database.app, noon(), &wrong),
        auth::sign_in(&database.app, noon(), &wrong),
        auth::sign_in(&database.app, noon(), &wrong),
        auth::sign_in(&database.app, noon(), &wrong),
    );

    let outcomes = [outcomes.0, outcomes.1, outcomes.2, outcomes.3, outcomes.4].map(Result::unwrap);
    let plain_refusals = outcomes
        .iter()
        .filter(|outcome| **outcome == SignIn::WrongCode)
        .count();
    assert_eq!(plain_refusals, 2, "{outcomes:?}");
    assert_eq!(guard_state(&database.owner).await.0, 3);
}

#[tokio::test]
async fn a_session_lasts_while_it_is_used_and_ends_after_thirty_idle_days() {
    let (database, enrolment) = enrolled().await;
    let token = token_of(
        auth::sign_in(&database.app, noon(), &code_at(&enrolment, noon()))
            .await
            .unwrap(),
    );
    let almost = SESSION_IDLE_LIMIT - Duration::seconds(1);

    // Used every 30 days less a second: keeps working well past 30 days.
    let first_use = noon() + almost;
    assert!(
        auth::authenticate(&database.app, first_use, &token)
            .await
            .unwrap()
            .is_some()
    );
    let second_use = first_use + almost;
    assert!(
        auth::authenticate(&database.app, second_use, &token)
            .await
            .unwrap()
            .is_some()
    );

    // Then left alone for 30 days: over, and stays over.
    let too_late = second_use + SESSION_IDLE_LIMIT;
    assert_eq!(
        auth::authenticate(&database.app, too_late, &token)
            .await
            .unwrap(),
        None
    );
    assert_eq!(SESSION_IDLE_LIMIT, Duration::days(30));
}

#[tokio::test]
async fn an_unknown_token_is_nobody() {
    let (database, enrolment) = enrolled().await;
    token_of(
        auth::sign_in(&database.app, noon(), &code_at(&enrolment, noon()))
            .await
            .unwrap(),
    );

    for token in ["", "nope", &"0".repeat(64)] {
        assert_eq!(
            auth::authenticate(&database.app, noon(), token)
                .await
                .unwrap(),
            None,
            "{token:?}"
        );
    }
}

#[tokio::test]
async fn signing_out_ends_that_session_only() {
    let (database, enrolment) = enrolled().await;
    let laptop = token_of(
        auth::sign_in(&database.app, noon(), &code_at(&enrolment, noon()))
            .await
            .unwrap(),
    );
    let later = noon() + Duration::minutes(1);
    let desktop = token_of(
        auth::sign_in(&database.app, later, &code_at(&enrolment, later))
            .await
            .unwrap(),
    );

    auth::sign_out(&database.app, later, &laptop).await.unwrap();

    assert_eq!(
        auth::authenticate(&database.app, later, &laptop)
            .await
            .unwrap(),
        None
    );
    assert!(
        auth::authenticate(&database.app, later, &desktop)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn enrolling_again_replaces_the_secret_and_lifts_the_lock() {
    let (database, old) = enrolled().await;
    let token = token_of(
        auth::sign_in(&database.app, noon(), &code_at(&old, noon()))
            .await
            .unwrap(),
    );
    let later = noon() + Duration::minutes(5);
    for _ in 0..3 {
        auth::sign_in(&database.app, later, &wrong_code_at(&old, later))
            .await
            .unwrap();
    }

    let new = auth::enrol(&database.owner).await.unwrap();

    assert_ne!(new.secret, old.secret);
    assert_eq!(guard_state(&database.owner).await, (0, None));
    // The new phone works straight away, whatever step the old one had reached.
    token_of(
        auth::sign_in(&database.app, later, &code_at(&new, later))
            .await
            .unwrap(),
    );
    // The old phone does not. (A minute on, so this code was never used.)
    let next = later + Duration::minutes(1);
    if code_at(&old, next) != code_at(&new, next) {
        assert_eq!(
            auth::sign_in(&database.app, next, &code_at(&old, next))
                .await
                .unwrap(),
            SignIn::WrongCode
        );
    }
    // Still one owner, and devices already signed in stay signed in.
    assert_eq!(count(&database.owner, "owners").await, 1);
    assert_eq!(count(&database.owner, "totp_credentials").await, 1);
    assert!(
        auth::authenticate(&database.app, later, &token)
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn enrolling_keeps_an_owner_who_already_has_entries() {
    let database = Database::start().await;
    database.record_voice_entry().await;

    auth::enrol(&database.owner).await.unwrap();

    let same: bool = sqlx::query(
        "SELECT (SELECT owner_id FROM totp_credentials) = (SELECT owner_id FROM entries)",
    )
    .fetch_one(&database.owner)
    .await
    .unwrap()
    .get(0);
    assert!(same);
    assert_eq!(count(&database.owner, "owners").await, 1);
}

#[tokio::test]
async fn what_enrolment_shows_can_be_given_to_an_authenticator_app() {
    let (_database, enrolment) = enrolled().await;

    // The address names the service and carries the same secret as the text.
    assert!(
        enrolment.url.starts_with("otpauth://totp/om:om.devia.co?"),
        "{}",
        enrolment.url
    );
    assert!(
        enrolment
            .url
            .contains(&format!("secret={}", enrolment.secret))
    );
    assert!(enrolment.url.contains("issuer=om"));
    // 160 random bits, written in base32.
    assert_eq!(enrolment.secret.len(), 32);
    // The QR code is a square of block characters, each two rows tall.
    let qr = enrolment.qr();
    let rows: Vec<&str> = qr.lines().collect();
    let width = rows[0].chars().count();
    assert!(width >= 29, "{width}");
    assert!(rows.iter().all(|row| row.chars().count() == width));
    assert!(rows.len() >= width / 2);
    assert!(qr.chars().all(|character| " ▀▄█\n".contains(character)));
}

#[tokio::test]
async fn the_application_cannot_enrol_or_tamper_with_credentials_and_sessions() {
    let (database, enrolment) = enrolled().await;
    token_of(
        auth::sign_in(&database.app, noon(), &code_at(&enrolment, noon()))
            .await
            .unwrap(),
    );

    let error = auth::enrol(&database.app)
        .await
        .err()
        .expect("enrolling as the application");
    assert_eq!(code::<()>(Err(error)), INSUFFICIENT_PRIVILEGE);
    for statement in [
        "UPDATE totp_credentials SET secret = '\\x00'",
        "DELETE FROM totp_credentials",
        "UPDATE sessions SET token_hash = '\\x00'",
        "UPDATE sessions SET owner_id = owner_id",
        "DELETE FROM sessions",
    ] {
        assert_eq!(
            code(execute(&database.app, statement).await),
            INSUFFICIENT_PRIVILEGE,
            "{statement}"
        );
    }
}

// ---- The HTTP routes ----

struct Reply {
    status: StatusCode,
    body: Value,
}

async fn send(
    database: &Database,
    method: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let mut request = Request::builder().method(method).uri("/session");
    if let Some(token) = token {
        // From bytes, so that tests can send values no well-behaved client would.
        let value = axum::http::HeaderValue::from_bytes(token.as_bytes()).unwrap();
        request = request.header("Authorization", value);
    }
    let request = match body {
        Some(body) => request
            .header("Content-Type", "application/json")
            .body(Body::from(body.to_string())),
        None => request.body(Body::empty()),
    }
    .unwrap();
    let response = om_backend::router(database.app.clone(), std::sync::Arc::new(BrokenStore))
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    assert_documented(method, "/session", status.as_u16());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Reply { status, body }
}

async fn sign_in_over_http(database: &Database, enrolment: &Enrolment) -> String {
    let code = code_at(enrolment, OffsetDateTime::now_utc());
    let reply = send(database, "POST", None, Some(json!({ "code": code }))).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    format!("Bearer {}", reply.body["token"].as_str().unwrap())
}

#[tokio::test]
async fn over_http_a_code_buys_a_token_that_works_until_signing_out() {
    let (database, enrolment) = enrolled().await;

    let bearer = sign_in_over_http(&database, &enrolment).await;

    assert_eq!(bearer.len(), "Bearer ".len() + 64);
    assert_eq!(
        send(&database, "GET", Some(&bearer), None).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&database, "DELETE", Some(&bearer), None).await.status,
        StatusCode::NO_CONTENT
    );
    let after = send(&database, "GET", Some(&bearer), None).await;
    assert_eq!(after.status, StatusCode::UNAUTHORIZED);
    assert_eq!(after.body, json!({ "error": "not_signed_in" }));
}

#[tokio::test]
async fn over_http_wrong_codes_are_refused_and_then_locked_out() {
    let (database, enrolment) = enrolled().await;
    let wrong = json!({ "code": wrong_code_at(&enrolment, OffsetDateTime::now_utc()) });

    for _ in 0..2 {
        let reply = send(&database, "POST", None, Some(wrong.clone())).await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
        assert_eq!(reply.body, json!({ "error": "wrong_code" }));
    }
    let third = send(&database, "POST", None, Some(wrong)).await;

    assert_eq!(third.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(third.body["error"], "locked");
    let wait = third.body["retry_after_seconds"].as_i64().unwrap();
    assert!((50..=60).contains(&wait), "{wait}");
    // The right code is told to wait as well.
    let code = code_at(&enrolment, OffsetDateTime::now_utc());
    let right = send(&database, "POST", None, Some(json!({ "code": code }))).await;
    assert_eq!(right.status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn over_http_nothing_behind_sign_in_answers_without_a_good_token() {
    let (database, enrolment) = enrolled().await;
    let bearer = sign_in_over_http(&database, &enrolment).await;
    let bare_token = bearer.strip_prefix("Bearer ").unwrap().to_string();
    let unknown = format!("Bearer {}", "0".repeat(64));

    for method in ["GET", "DELETE"] {
        for header in [
            None,
            Some(bare_token.as_str()),
            Some("Basic abc"),
            Some("Bearer"),
            Some(unknown.as_str()),
            Some("Bearer \u{e9}"),
        ] {
            let reply = send(&database, method, header, None).await;
            assert_eq!(
                reply.status,
                StatusCode::UNAUTHORIZED,
                "{method} {header:?}"
            );
            assert_eq!(
                reply.body,
                json!({ "error": "not_signed_in" }),
                "{method} {header:?}"
            );
        }
    }
    // None of that disturbed the real session.
    assert_eq!(
        send(&database, "GET", Some(&bearer), None).await.status,
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn over_http_a_malformed_sign_in_is_rejected_without_counting_as_a_guess() {
    let (database, _enrolment) = enrolled().await;

    let no_code = send(&database, "POST", None, Some(json!({ "pin": "123456" }))).await;
    let no_body = send(&database, "POST", None, None).await;

    assert_eq!(no_code.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(no_body.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(guard_state(&database.owner).await, (0, None));
}

#[tokio::test]
async fn over_http_a_database_failure_is_reported_without_detail() {
    let (database, enrolment) = enrolled().await;
    let bearer = sign_in_over_http(&database, &enrolment).await;
    database.app.close().await;

    let sign_in = send(&database, "POST", None, Some(json!({ "code": "123456" }))).await;
    let check = send(&database, "GET", Some(&bearer), None).await;

    for reply in [sign_in, check] {
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(reply.body, json!({ "error": "internal" }));
    }
}

#[tokio::test]
async fn health_needs_no_session_and_unknown_paths_are_not_found() {
    let database = Database::start().await;
    let get = |path: &'static str| {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        om_backend::router(database.app.clone(), std::sync::Arc::new(BrokenStore)).oneshot(request)
    };

    let health = get("/health").await.unwrap();
    let unknown = get("/nope").await.unwrap();

    assert_eq!(health.status(), StatusCode::OK);
    let body = health.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({ "status": "ok", "version": "dev" })
    );
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}
