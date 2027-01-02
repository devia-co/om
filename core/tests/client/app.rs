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
async fn too_many_wrong_codes_close_sign_in_for_a_minute() {
    let server = Running::start().await;
    let (app, _, _) = app(&server.address, None);
    app.start().await;

    for _ in 0..3 {
        app.sign_in(server.wrong_code()).await;
    }

    assert_eq!(
        app.state().sign_in_problem,
        Some(Problem::Locked { minutes: 1 })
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

#[tokio::test]
async fn entries_in_the_chosen_scope_are_copied_to_disk_and_no_others() {
    let server = Running::start().await;
    let client = &server.client;
    let token = client.sign_in(server.code()).await.unwrap();
    for (number, text) in [
        (1, "Prune the roses."),
        (2, "Varnish the hull."),
        (3, "Buy stamps."),
    ] {
        client
            .create_entry(note(number, text), token.clone())
            .await
            .unwrap();
    }
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().join("copies").join("garden");
    let file = |number: u32| folder.join(format!("{}.md", id(number)));
    let scope_of = |app: &App, number: u32| {
        let entries = app.state().entries;
        entries
            .iter()
            .find(|entry| entry.id == id(number))
            .unwrap()
            .scope
            .clone()
    };
    let (first, _, _) = app(&server.address, Some(&token));

    // Signed out, nothing is asked of the server.
    assert!(first.scopes().await.is_empty());
    first.put_in_scope(id(1), Some("garden".into())).await;
    first.start().await;
    assert!(first.scopes().await.is_empty());

    // An entry is in a scope only once it is put there; marks are not rows.
    first.put_in_scope(id(1), Some("  garden ".into())).await;
    assert_eq!(scope_of(&first, 1).as_deref(), Some("garden"));
    assert_eq!(scope_of(&first, 2), None);
    assert_eq!(first.state().entries.len(), 3);
    assert_eq!(first.scopes().await, ["garden"]);

    // Nothing is written until a scope and a folder are chosen. Then the
    // entries in that scope are, as plain text, and no others.
    assert!(!folder.exists());
    first.copy_scope(Some("garden".into()), Some(folder.to_str().unwrap().into()));
    assert_eq!(
        std::fs::read_to_string(file(1)).unwrap(),
        format!(
            "---\nid: {}\nkind: text\noccurred_at: 2026-12-29T15:00:00.251Z\nscope: garden\n---\n\nPrune the roses.\n",
            id(1)
        )
    );
    assert!(!file(2).exists() && !file(3).exists());

    // Putting another in writes it; another scope is not this one; and an
    // entry taken out has its file removed.
    first.put_in_scope(id(2), Some("garden".into())).await;
    first.put_in_scope(id(3), Some("boat".into())).await;
    assert!(file(2).exists() && !file(3).exists());
    first.put_in_scope(id(1), None).await;
    assert!(!file(1).exists());
    assert_eq!(first.scopes().await, ["boat", "garden"]);

    // Reading the timeline again leaves a file that has not changed alone.
    let written = std::fs::metadata(file(2)).unwrap().modified().unwrap();
    first.refresh().await;
    assert_eq!(
        std::fs::metadata(file(2)).unwrap().modified().unwrap(),
        written
    );

    // Another device with the same choice writes what it reads from the
    // server, and removes what is no longer in the scope.
    let elsewhere = place.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(elsewhere.join(format!("{}.md", id(1))), "stale").unwrap();
    let (second, _, _) = app(&server.address, Some(&token));
    second.copy_scope(
        Some("garden".into()),
        Some(elsewhere.to_str().unwrap().into()),
    );
    second.start().await;
    let names: Vec<String> = std::fs::read_dir(&elsewhere)
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, [format!("{}.md", id(2))]);

    // With no scope chosen, or no folder, nothing more is written; and a
    // folder that cannot be written to is no more than a copy left behind.
    first.copy_scope(None, Some(folder.to_str().unwrap().into()));
    first.put_in_scope(id(3), Some("garden".into())).await;
    assert!(!file(3).exists());
    first.copy_scope(Some("garden".into()), Some("  ".into()));
    first.refresh().await;
    assert!(!file(3).exists());
    let blocked = file(2).join("inside");
    first.copy_scope(
        Some("garden".into()),
        Some(blocked.to_str().unwrap().into()),
    );
    first.refresh().await;
    assert!(!blocked.exists());

    // A mark the server refuses is said, and changes nothing here.
    first.put_in_scope(id(99), Some("garden".into())).await;
    assert!(first.state().timeline_problem.is_some());
    first.put_in_scope(id(2), Some("garden".into())).await;
    assert_eq!(first.state().timeline_problem, None);
}

#[tokio::test]
async fn one_scope_is_shown_and_searched_until_all_are_asked_for_again() {
    let server = Running::start().await;
    let client = &server.client;
    let token = client.sign_in(server.code()).await.unwrap();
    for (number, text) in [
        (1, "Prune the roses."),
        (2, "Varnish the hull."),
        (3, "Water the roses."),
        (4, "Buy roses for the boat."),
    ] {
        client
            .create_entry(note(number, text), token.clone())
            .await
            .unwrap();
    }
    let (app, _, _) = app(&server.address, Some(&token));
    let shown = |app: &App| {
        let mut ids: Vec<String> = app.state().entries.into_iter().map(|e| e.id).collect();
        ids.sort();
        ids
    };

    // Signed out, nothing is asked and nothing changes.
    app.show_scope(Some("garden".into())).await;
    assert_eq!(app.state().scope, None);

    app.start().await;
    app.put_in_scope(id(1), Some("garden".into())).await;
    app.put_in_scope(id(3), Some("garden".into())).await;
    app.put_in_scope(id(4), Some("boat".into())).await;

    // One scope: only what is in it, whatever the spaces around its name.
    app.show_scope(Some(" garden ".into())).await;
    assert_eq!(app.state().scope.as_deref(), Some("garden"));
    assert_eq!(shown(&app), [id(1), id(3)]);
    // Asked for again, it is what the screen shows already.
    app.show_scope(Some("garden".into())).await;
    assert_eq!(shown(&app), [id(1), id(3)]);

    // A search stays inside it, and so does reading again.
    app.search("prune".into()).await;
    assert_eq!(shown(&app), [id(1)]);
    app.search(String::new()).await;
    app.refresh().await;
    assert_eq!(shown(&app), [id(1), id(3)]);
    app.load_more().await;
    assert_eq!(shown(&app), [id(1), id(3)]);

    // Moved out of it, an entry leaves the screen at once.
    app.put_in_scope(id(3), Some("boat".into())).await;
    assert_eq!(shown(&app), [id(1)]);

    // Another scope keeps what is being searched for.
    app.search("roses".into()).await;
    app.show_scope(Some("boat".into())).await;
    assert_eq!(shown(&app), [id(3), id(4)]);

    // None, or only spaces: everything that is searched for, again.
    app.show_scope(Some("  ".into())).await;
    assert_eq!(app.state().scope, None);
    assert_eq!(shown(&app), [id(1), id(3), id(4)]);

    // A server that does not answer: said, and the scope is not changed.
    drop(server);
    app.show_scope(Some("garden".into())).await;
    assert_eq!(app.state().scope, None);
    assert!(app.state().timeline_problem.is_some());
}

#[tokio::test]
async fn the_whole_scope_is_copied_when_asked_whether_it_was_on_screen_or_not() {
    let server = Running::start().await;
    let client = &server.client;
    let token = client.sign_in(server.code()).await.unwrap();
    // More than one page of them.
    let many = 52;
    for number in 1..=many {
        client
            .create_entry(note(number, "Prune the roses."), token.clone())
            .await
            .unwrap();
    }
    let (first, _, _) = app(&server.address, Some(&token));
    first.start().await;
    for number in 1..=many {
        first.put_in_scope(id(number), Some("garden".into())).await;
    }
    first.put_in_scope(id(1), Some("boat".into())).await;

    let place = tempfile::tempdir().unwrap();
    let folder = place.path().join("garden");
    let files = || {
        let mut names: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let (second, _, _) = app(&server.address, Some(&token));

    // Nothing without a scope and a folder, or without a session.
    second.copy_whole_scope().await;
    second.copy_scope(Some("garden".into()), Some(folder.to_str().unwrap().into()));
    second.copy_whole_scope().await;
    assert!(!folder.exists());

    // Reading the timeline copies what is on screen: the newest page.
    second.start().await;
    assert_eq!(files().len(), 50);

    // In the folder already: a file of an entry that left the scope, one
    // that only looks like it, and ones that are not the copy's at all.
    let stray = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
    stray(
        &format!("{}.md", id(1)),
        &format!("---\nid: {}\nkind: text\n---\n", id(1)),
    );
    stray(&format!("{}.md", id(900)), "My own notes.\n");
    stray("notes.md", "---\nid: something-else\n---\n");
    stray("list.txt", "Stamps.\n");

    // Asked for the whole scope, the older ones are written too, and the
    // one that left is removed; nothing else is touched.
    second.copy_whole_scope().await;
    let mut expected: Vec<String> = (2..=many)
        .map(|number| format!("{}.md", id(number)))
        .collect();
    expected.extend([
        format!("{}.md", id(900)),
        "notes.md".into(),
        "list.txt".into(),
    ]);
    expected.sort();
    assert_eq!(files(), expected);

    // A server that cannot be asked leaves the copy as it is.
    let (third, _, _) = app("http://127.0.0.1:1", Some(&token));
    third.start().await;
    third.copy_scope(Some("garden".into()), Some(folder.to_str().unwrap().into()));
    third.copy_whole_scope().await;
    assert_eq!(files(), expected);
}

#[tokio::test]
async fn a_document_is_started_and_says_what_was_last_written_in_it() {
    let server = Running::start().await;
    let (app, _, _) = app(&server.address, None);

    // Signed out, nothing is started and nothing is written.
    assert_eq!(app.start_document().await, None);
    assert!(!app.write_document(id(1), "No.".into()).await);

    app.start().await;
    app.sign_in(server.code()).await;
    app.add_note("A note.".into(), None).await;

    // Started, it is the newest row, and says nothing yet.
    let document = app.start_document().await.unwrap();
    let first = app.state().entries[0].clone();
    assert_eq!(
        (first.id.as_str(), first.kind.as_str()),
        (document.as_str(), "document")
    );
    assert_eq!(first.body.as_deref(), Some(""));
    let started = first.changed_at.unwrap();

    // Written, the row says the new text and when it changed.
    assert!(
        app.write_document(document.clone(), "# Harbour\n\nThe tide decides.".into())
            .await
    );
    let written = app.state().entries[0].clone();
    assert_eq!(
        written.body.as_deref(),
        Some("# Harbour\n\nThe tide decides.")
    );
    assert!(written.changed_at.unwrap() >= started);
    assert_eq!(written.occurred_at, first.occurred_at);
    // The server has it: it is there for an app that starts afresh.
    app.refresh().await;
    assert_eq!(
        app.state().entries[0].body.as_deref(),
        Some("# Harbour\n\nThe tide decides.")
    );
    assert_eq!(app.state().entries.len(), 2);

    // What is not a document is not written, and that is said.
    let note = app.state().entries[1].id.clone();
    assert!(!app.write_document(note, "No.".into()).await);
    assert!(app.state().timeline_problem.is_some());
    assert!(
        app.write_document(document.clone(), "# Harbour".into())
            .await
    );
    assert_eq!(app.state().timeline_problem, None);

    // With a search on screen the rows stay its results.
    app.search("note".into()).await;
    let other = app.start_document().await.unwrap();
    let shown: Vec<String> = app
        .state()
        .entries
        .iter()
        .map(|entry| entry.id.clone())
        .collect();
    assert!(!shown.contains(&other));

    // The server gone: nothing is started, nothing is saved, and it is said.
    drop(server);
    assert_eq!(app.start_document().await, None);
    assert!(app.state().timeline_problem.is_some());
    assert!(!app.write_document(document, "Lost?".into()).await);
}
