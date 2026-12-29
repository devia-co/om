//! The state behind the screens: the session and the timeline. Each app
//! shows what this says and tells it what the person did.
//!
//! One thing happens at a time. What is asked while something else is on
//! its way waits its turn, except signing in, which is simply ignored: a
//! second tap must not spend a second code.

use std::sync::{Arc, Mutex};

pub use crate::foreign::{SessionStore, Watcher};
use crate::{
    api::{Client, Error},
    entry::{Entry, Page},
};

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum Phase {
    /// Not known yet whether there is a session.
    Starting,
    SignedOut,
    SignedIn,
}

/// What to tell the person when something did not work.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Problem {
    WrongCode,
    /// Sign-in is closed for about this many minutes.
    Locked {
        minutes: u64,
    },
    Unreachable,
    Unexpected,
}

/// Everything the screens show.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct State {
    pub phase: Phase,
    pub sign_in_problem: Option<Problem>,
    pub timeline_problem: Option<Problem>,
    /// A code is being checked, or older entries are being fetched.
    pub busy: bool,
    /// Newest first.
    pub entries: Vec<Entry>,
    /// There are older entries to ask for.
    pub can_load_more: bool,
    /// The entries are the results of this search. Empty: the whole timeline.
    pub search: String,
    /// Some text is still being produced: worth refreshing in a while.
    pub waiting_for_transcripts: bool,
}

/// Six digits, ignoring spaces: worth sending to the server.
#[uniffi::export]
pub fn is_plausible(code: &str) -> bool {
    let digits = digits(code);
    digits.len() == 6 && digits.chars().all(|digit| digit.is_ascii_digit())
}

fn digits(code: &str) -> String {
    code.chars().filter(|char| !char.is_whitespace()).collect()
}

fn problem(error: Error) -> Problem {
    match error {
        Error::WrongCode => Problem::WrongCode,
        Error::Locked {
            retry_after_seconds,
        } => Problem::Locked {
            minutes: retry_after_seconds.div_ceil(60).max(1),
        },
        Error::Unreachable => Problem::Unreachable,
        _ => Problem::Unexpected,
    }
}

struct Inner {
    state: State,
    token: Option<String>,
    /// Where the next, older page starts.
    next: Option<String>,
    /// The search asked for last, which may not be on screen yet.
    wanted: String,
}

impl Inner {
    fn signed_out() -> Inner {
        Inner {
            state: State {
                phase: Phase::SignedOut,
                sign_in_problem: None,
                timeline_problem: None,
                busy: false,
                entries: Vec::new(),
                can_load_more: false,
                search: String::new(),
                waiting_for_transcripts: false,
            },
            token: None,
            next: None,
            wanted: String::new(),
        }
    }
}

#[derive(uniffi::Object)]
pub struct App {
    client: Client,
    sessions: Arc<dyn SessionStore>,
    watcher: Arc<dyn Watcher>,
    inner: Mutex<Inner>,
    /// Held while something is on its way to the server.
    turn: tokio::sync::Mutex<()>,
}

#[uniffi::export(async_runtime = "tokio")]
impl App {
    /// - `server`: the server's address, such as `https://om.devia.co`.
    #[uniffi::constructor]
    pub fn new(server: String, sessions: Arc<dyn SessionStore>, watcher: Arc<dyn Watcher>) -> App {
        let mut inner = Inner::signed_out();
        inner.state.phase = Phase::Starting;
        App {
            client: Client::new(server),
            sessions,
            watcher,
            inner: Mutex::new(inner),
            turn: tokio::sync::Mutex::new(()),
        }
    }

    /// What the screens should show right now.
    pub fn state(&self) -> State {
        self.inner().state.clone()
    }

    /// Call once at launch: goes straight to the timeline when a session was
    /// kept from last time.
    pub async fn start(&self) {
        let _turn = self.turn.lock().await;
        if self.inner().state.phase != Phase::Starting {
            return;
        }
        match self.sessions.load() {
            Some(kept) => {
                self.change(|inner| {
                    inner.token = Some(kept);
                    inner.state.phase = Phase::SignedIn;
                });
                self.read_newest().await;
            }
            None => self.change(|inner| inner.state.phase = Phase::SignedOut),
        }
    }

    /// Exchanges a code from the authenticator app for a session. Ignored
    /// while anything else is on its way, when already signed in, and when
    /// the code cannot be right.
    pub async fn sign_in(&self, code: String) {
        let Ok(_turn) = self.turn.try_lock() else {
            return;
        };
        if self.inner().state.phase != Phase::SignedOut || !is_plausible(&code) {
            return;
        }
        self.change(|inner| {
            inner.state.busy = true;
            inner.state.sign_in_problem = None;
        });
        match self.client.sign_in(digits(&code)).await {
            Ok(token) => {
                self.sessions.save(token.clone());
                self.change(|inner| {
                    inner.token = Some(token);
                    inner.state.phase = Phase::SignedIn;
                    inner.state.busy = false;
                });
                self.read_newest().await;
            }
            Err(error) => self.change(|inner| {
                inner.state.sign_in_problem = Some(problem(error));
                inner.state.busy = false;
            }),
        }
    }

    /// Reads the newest page again, keeping older pages already on screen.
    pub async fn refresh(&self) {
        let _turn = self.turn.lock().await;
        self.read_newest().await;
    }

    /// Shows the entries that mention these words, or the whole timeline
    /// again when there are none.
    pub async fn search(&self, words: String) {
        let words = words.trim().to_string();
        self.inner().wanted = words.clone();
        let _turn = self.turn.lock().await;
        let (token, wanted, shown) = {
            let inner = self.inner();
            (
                inner.token.clone(),
                inner.wanted.clone(),
                inner.state.search.clone(),
            )
        };
        // Something else was typed while this waited its turn, or this is
        // what the screen already shows.
        let Some(token) = token.filter(|_| wanted == words && shown != words) else {
            return;
        };
        let page = self.client.entries(token, None, Some(words.clone())).await;
        // Something else was typed while this was on its way.
        if self.inner().wanted != words {
            return;
        }
        match page {
            Ok(page) => self.change(|inner| {
                inner.state.search = words;
                inner.state.entries = page.entries;
                inner.next = page.next;
                inner.state.timeline_problem = None;
            }),
            Err(error) => self.failed(error),
        }
    }

    /// Fetches the next, older page.
    pub async fn load_more(&self) {
        let _turn = self.turn.lock().await;
        let (token, before, search) = {
            let inner = self.inner();
            (
                inner.token.clone(),
                inner.next.clone(),
                inner.state.search.clone(),
            )
        };
        let (Some(token), Some(before)) = (token, before) else {
            return;
        };
        self.change(|inner| inner.state.busy = true);
        let page = self.client.entries(token, Some(before), Some(search)).await;
        self.change(|inner| inner.state.busy = false);
        match page {
            Ok(page) => self.change(|inner| {
                let older = unseen(page.entries, &inner.state.entries);
                inner.state.entries.extend(older);
                inner.next = page.next;
                inner.state.timeline_problem = None;
            }),
            Err(error) => self.failed(error),
        }
    }

    /// Ends the session here whatever the server says: a session that could
    /// not be ended there expires by itself.
    pub async fn sign_out(&self) {
        let _turn = self.turn.lock().await;
        let Some(token) = self.inner().token.clone() else {
            return;
        };
        let _ = self.client.sign_out(token).await;
        self.forget_session();
    }
}

impl App {
    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        // A panic while holding it would be a bug of ours; the state itself
        // is still whole, so carry on with it.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Changes the state and tells the watcher what it is now.
    fn change(&self, change: impl FnOnce(&mut Inner)) {
        let state = {
            let mut inner = self.inner();
            change(&mut inner);
            inner.state.can_load_more = inner.next.is_some();
            inner.state.waiting_for_transcripts =
                inner.state.entries.iter().any(|entry| {
                    matches!(entry.transcription.as_deref(), Some("waiting" | "running"))
                });
            inner.state.clone()
        };
        self.watcher.changed(state);
    }

    async fn read_newest(&self) {
        let (token, search) = {
            let inner = self.inner();
            (inner.token.clone(), inner.state.search.clone())
        };
        let Some(token) = token else {
            return;
        };
        match self.client.entries(token, None, Some(search)).await {
            Ok(Page { entries, next }) => self.change(|inner| {
                let older = unseen(std::mem::take(&mut inner.state.entries), &entries);
                // Only the newest page is on screen: it says where the next
                // one starts. Otherwise the older pages already did.
                if older.is_empty() {
                    inner.next = next;
                }
                inner.state.entries = entries;
                inner.state.entries.extend(older);
                inner.state.timeline_problem = None;
            }),
            Err(error) => self.failed(error),
        }
    }

    fn failed(&self, error: Error) {
        if error == Error::NotSignedIn {
            self.forget_session();
        } else {
            self.change(|inner| inner.state.timeline_problem = Some(problem(error)));
        }
    }

    fn forget_session(&self) {
        self.sessions.clear();
        self.change(|inner| *inner = Inner::signed_out());
    }
}

/// Those of `entries` that are not among `shown`.
fn unseen(entries: Vec<Entry>, shown: &[Entry]) -> Vec<Entry> {
    entries
        .into_iter()
        .filter(|entry| !shown.iter().any(|other| other.id == entry.id))
        .collect()
}
