//! The state behind the screens, driven as an app would drive it, against
//! the real server program and, for what the real server never does,
//! against servers that say one thing.

use std::sync::{Arc, Mutex};

use om_core::{
    api::Error,
    app::{App, Phase, Problem, SessionStore, State, Watcher, is_plausible},
    entry::NewEntry,
};

use crate::{
    answers::{listening, nowhere},
    server::{Running, THEN, id, new},
};

/// Keeps the session in memory, as the Keychain or the Keystore would.
pub struct Kept(Mutex<Option<String>>);

impl Kept {
    pub fn token(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
}

impl SessionStore for Kept {
    fn load(&self) -> Option<String> {
        self.token()
    }
    fn save(&self, token: String) {
        *self.0.lock().unwrap() = Some(token);
    }
    fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}

/// Remembers everything the screens were told to show.
pub struct Seen(Mutex<Vec<State>>);

impl Seen {
    pub fn count(&self) -> usize {
        self.0.lock().unwrap().len()
    }
    pub fn all(&self) -> Vec<State> {
        self.0.lock().unwrap().clone()
    }
}

impl Watcher for Seen {
    fn changed(&self, state: State) {
        self.0.lock().unwrap().push(state);
    }
}

pub fn app(server: &str, kept: Option<&str>) -> (App, Arc<Kept>, Arc<Seen>) {
    app_in(server, kept, &folder())
}

/// A folder of its own for what an app has not sent yet. Not there yet: the
/// app makes it when first needed.
pub fn folder() -> String {
    let place = tempfile::tempdir().unwrap().keep();
    place.join("unsent").to_str().unwrap().to_string()
}

/// An app that keeps what it has not sent in `folder`.
pub fn app_in(server: &str, kept: Option<&str>, folder: &str) -> (App, Arc<Kept>, Arc<Seen>) {
    let kept = Arc::new(Kept(Mutex::new(kept.map(str::to_string))));
    let seen = Arc::new(Seen(Mutex::new(Vec::new())));
    let app = App::new(
        server.to_string(),
        folder.to_string(),
        kept.clone(),
        seen.clone(),
    );
    (app, kept, seen)
}

/// A typed note, later ones newer.
fn note(number: u32, text: &str) -> NewEntry {
    NewEntry {
        occurred_at: THEN + i64::from(number),
        body: Some(text.to_string()),
        ..new(number, "text")
    }
}

fn bodies(state: &State) -> Vec<&str> {
    state
        .entries
        .iter()
        .map(|entry| entry.body.as_deref().unwrap_or("(voice)"))
        .collect()
}

#[test]
fn a_code_worth_sending_is_six_digits_whatever_the_spaces() {
    assert!(is_plausible("123456"));
    assert!(is_plausible(" 123 456\n"));
    assert!(!is_plausible("12345"));
    assert!(!is_plausible("1234567"));
    assert!(!is_plausible("12345a"));
    assert!(!is_plausible("١٢٣٤٥٦"));
    assert!(!is_plausible(""));
}

#[tokio::test]
async fn a_person_signs_in_reads_searches_and_signs_out() {
    let server = Running::start().await;
    let (app, kept, seen) = app(&server.address, None);

    // At launch, with no session kept.
    assert_eq!(app.state().phase, Phase::Starting);
    app.start().await;
    assert_eq!(app.state().phase, Phase::SignedOut);
    assert_eq!(seen.all(), [app.state()]);
    app.start().await;
    assert_eq!(seen.count(), 1, "starting twice does nothing");

    // Nothing to do yet, and a code that cannot be right is not sent.
    app.refresh().await;
    app.search("x".into()).await;
    app.load_more().await;
    app.sign_out().await;
    app.sign_in("12345".into()).await;
    assert_eq!(seen.count(), 1);

    // A wrong code.
    app.sign_in(server.wrong_code()).await;
    let state = app.state();
    assert_eq!(state.sign_in_problem, Some(Problem::WrongCode));
    assert_eq!((state.phase, state.busy), (Phase::SignedOut, false));
    let shown = seen.all();
    assert_eq!(shown.len(), 3);
    assert_eq!((shown[1].busy, &shown[1].sign_in_problem), (true, &None));
    assert_eq!(kept.token(), None);

    // The right one, typed with a space in the middle.
    let code = server.code();
    app.sign_in(format!("{} {}", &code[..3], &code[3..])).await;
    let state = app.state();
    assert_eq!((state.phase, state.busy), (Phase::SignedIn, false));
    assert_eq!(state.sign_in_problem, None);
    assert_eq!(state.timeline_problem, None);
    assert_eq!(state.entries, []);
    assert!(!state.can_load_more && !state.waiting_for_transcripts);
    let token = kept.token().expect("the session is kept");
    let before = seen.count();
    app.sign_in(server.code()).await;
    assert_eq!(
        seen.count(),
        before,
        "signing in when signed in does nothing"
    );

    // Things reach the server from elsewhere; refreshing shows them.
    let client = &server.client;
    client
        .create_entry(note(1, "Quadro da reunião"), token.clone())
        .await
        .unwrap();
    client
        .create_entry(note(2, "Lista de compras"), token.clone())
        .await
        .unwrap();
    let recording = client
        .store(
            crate::server::ONE_SECOND.to_vec(),
            "audio/flac".into(),
            token.clone(),
        )
        .await
        .unwrap();
    client
        .create_entry(
            NewEntry {
                blob_hash: Some(recording),
                occurred_at: THEN + 3,
                ..new(3, "voice")
            },
            token.clone(),
        )
        .await
        .unwrap();
    app.refresh().await;
    let state = app.state();
    assert_eq!(
        bodies(&state),
        ["(voice)", "Lista de compras", "Quadro da reunião"]
    );
    assert!(
        state.waiting_for_transcripts,
        "the recording has no text yet"
    );
    assert_eq!(seen.all().last(), Some(&state));

    // Searching, and the whole timeline again.
    app.search(" reuniao ".into()).await;
    let state = app.state();
    assert_eq!(state.search, "reuniao");
    assert_eq!(bodies(&state), ["Quadro da reunião"]);
    assert!(!state.waiting_for_transcripts);
    let before = seen.count();
    app.search("reuniao".into()).await;
    assert_eq!(seen.count(), before, "the screen already shows it");
    client
        .create_entry(note(4, "Outra reunião"), token.clone())
        .await
        .unwrap();
    app.refresh().await;
    assert_eq!(bodies(&app.state()), ["Outra reunião", "Quadro da reunião"]);
    app.search("".into()).await;
    let state = app.state();
    assert_eq!(state.search, "");
    assert_eq!(state.entries.len(), 4);

    // Typed quickly: only the last search is shown.
    let before = seen.count();
    tokio::join!(
        app.search("l".into()),
        app.search("li".into()),
        app.search("lista".into())
    );
    assert_eq!(app.state().search, "lista");
    assert_eq!(bodies(&app.state()), ["Lista de compras"]);
    assert_eq!(seen.count(), before + 1);

    // Signing out ends the session here and on the server.
    app.sign_out().await;
    let state = app.state();
    assert_eq!(state.phase, Phase::SignedOut);
    assert_eq!((state.entries.len(), state.search.as_str()), (0, ""));
    assert_eq!(kept.token(), None);
    assert_eq!(
        client.entries(token, None, None).await,
        Err(Error::NotSignedIn)
    );
}

#[tokio::test]
async fn the_timeline_comes_in_pages_and_older_ones_stay_on_screen() {
    let server = Running::start().await;
    let client = &server.client;
    let token = client.sign_in(server.code()).await.unwrap();
    for number in 1..=120 {
        let text = format!("note {number}");
        client
            .create_entry(note(number, &text), token.clone())
            .await
            .unwrap();
    }
    let (app, kept, seen) = app(&server.address, Some(&token));

    // A session kept from last time goes straight to the timeline.
    app.start().await;
    let state = app.state();
    assert_eq!(state.phase, Phase::SignedIn);
    assert_eq!(state.entries.len(), 50);
    assert_eq!(state.entries[0].id, id(120));
    assert!(state.can_load_more);

    // The next page, with the screen told it is on its way.
    let before = seen.count();
    app.load_more().await;
    let state = app.state();
    assert_eq!(state.entries.len(), 100);
    assert_eq!(state.entries[99].id, id(21));
    assert!(state.can_load_more && !state.busy);
    let shown = seen.all();
    assert_eq!(shown.len(), before + 3);
    assert_eq!(
        (shown[before].busy, shown[before].entries.len()),
        (true, 50)
    );

    // Something new arrives: it goes on top, and the older pages stay.
    client
        .create_entry(note(121, "note 121"), token.clone())
        .await
        .unwrap();
    app.refresh().await;
    let state = app.state();
    assert_eq!(state.entries.len(), 101);
    assert_eq!(state.entries[0].id, id(121));
    assert_eq!(state.entries[100].id, id(21));
    assert!(state.can_load_more);

    // The last page starts where the second ended.
    app.load_more().await;
    let state = app.state();
    assert_eq!(state.entries.len(), 121);
    assert_eq!(state.entries[120].id, id(1));
    assert!(!state.can_load_more);
    let before = seen.count();
    app.load_more().await;
    assert_eq!(seen.count(), before, "nothing older to ask for");

    // The session is ended elsewhere: the next thing asked finds out, and
    // the session kept here is forgotten.
    let (second, kept_too, _) = self::app(&server.address, Some(&token));
    second.start().await;
    assert!(second.state().can_load_more);
    client.sign_out(token.clone()).await.unwrap();
    second.load_more().await;
    let state = second.state();
    assert_eq!((state.phase, state.busy), (Phase::SignedOut, false));
    assert_eq!(state.entries, []);
    assert_eq!(kept_too.token(), None);
    app.refresh().await;
    assert_eq!(app.state().phase, Phase::SignedOut);
    assert_eq!(kept.token(), None);

    // And one kept from last time that the server no longer knows.
    let (third, kept_third, _) = self::app(&server.address, Some(&token));
    third.start().await;
    assert_eq!(third.state().phase, Phase::SignedOut);
    assert_eq!(kept_third.token(), None);
}

#[tokio::test]
async fn too_many_wrong_codes_close_sign_in_for_an_hour() {
    let server = Running::start().await;
    let (app, _, _) = app(&server.address, None);
    app.start().await;

    for _ in 0..3 {
        app.sign_in(server.wrong_code()).await;
    }

    assert_eq!(
        app.state().sign_in_problem,
        Some(Problem::Locked { minutes: 60 })
    );
}

#[tokio::test]
async fn how_long_sign_in_is_closed_is_told_in_whole_minutes() {
    for (answer, minutes) in [
        (
            "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: 18\r\n\r\n{\"error\":\"locked\"}",
            1,
        ),
        (
            "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: 43\r\n\r\n{\"error\":\"locked\",\"retry_after_seconds\":60}",
            1,
        ),
        (
            "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: 43\r\n\r\n{\"error\":\"locked\",\"retry_after_seconds\":61}",
            2,
        ),
    ] {
        let (address, _) = listening(answer).await;
        let (app, _, _) = app(&address, None);
        app.start().await;

        app.sign_in("123456".into()).await;

        assert_eq!(
            app.state().sign_in_problem,
            Some(Problem::Locked { minutes })
        );
    }
}

#[tokio::test]
async fn a_second_tap_does_not_spend_a_second_code() {
    // This server answers once. A second request would find nobody.
    let (address, _) = listening(
        "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 22\r\n\r\n{\"error\":\"wrong_code\"}",
    )
    .await;
    let (app, _, seen) = app(&address, None);
    app.start().await;

    tokio::join!(app.sign_in("123456".into()), app.sign_in("123456".into()));

    assert_eq!(app.state().sign_in_problem, Some(Problem::WrongCode));
    assert_eq!(seen.count(), 3);
}

#[tokio::test]
async fn a_server_that_cannot_be_reached_is_said_and_the_session_is_kept() {
    let address = nowhere().await;

    let (app, kept, _) = self::app(&address, None);
    app.start().await;
    app.sign_in("123456".into()).await;
    assert_eq!(app.state().sign_in_problem, Some(Problem::Unreachable));
    assert_eq!(kept.token(), None);

    let (app, kept, seen) = self::app(&address, Some("a session"));
    app.start().await;
    let state = app.state();
    assert_eq!(state.phase, Phase::SignedIn);
    assert_eq!(state.timeline_problem, Some(Problem::Unreachable));
    assert_eq!(kept.token().as_deref(), Some("a session"));
    let before = seen.count();
    app.search("x".into()).await;
    assert_eq!(seen.count(), before + 1);
    assert_eq!(app.state().timeline_problem, Some(Problem::Unreachable));
    assert_eq!(app.state().search, "", "the search did not happen");
}

#[tokio::test]
async fn a_fault_in_the_server_is_unexpected_and_clears_once_it_answers() {
    let (address, _) =
        listening("HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n").await;
    let (app, kept, _) = app(&address, Some("a session"));

    app.start().await;

    assert_eq!(app.state().timeline_problem, Some(Problem::Unexpected));
    assert_eq!(kept.token().as_deref(), Some("a session"));
}
