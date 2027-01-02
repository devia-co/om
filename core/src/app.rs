//! The state behind the screens: the session and the timeline. Each app
//! shows what this says and tells it what the person did.
//!
//! Whatever the person adds (a picture, a recording, a typed note) is kept
//! on disk first and sent after, and stays on disk until the server has it.
//!
//! One thing happens at a time. What is asked while something else is on
//! its way waits its turn, except signing in, which is simply ignored: a
//! second tap must not spend a second code.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use uuid::Uuid;

pub use crate::foreign::{SessionStore, Watcher};
use crate::{
    api::{Client, Error, known_of_video},
    copy::Copying,
    entry::{Entry, NewEntry, Page, Span, Usage, WebLink, video, web_address},
    outbox::{Kept, Outbox},
    picture::picture_type,
    reading::{Reading, understood},
    recording::Recorder,
    take::{self, Begun, Journal},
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
    /// The file is larger than the server accepts. This is its size.
    TooLarge {
        megabytes: u64,
    },
    /// Not a picture, or not of a kind the server takes.
    NotAPicture,
    /// The server could not read the recording.
    NotARecording,
    /// The server understood and said no. Trying again will not help.
    Refused {
        status: u16,
    },
    /// It could not be written to this device's disk.
    CouldNotKeep,
    /// Its file is gone from this device's disk.
    Missing,
}

/// Something that has not reached the server yet.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Unsent {
    pub id: String,
    /// Milliseconds since 1970.
    pub occurred_at: i64,
    /// `voice`, `image` or `text`.
    pub kind: String,
    /// The media type of its file. Nothing for a typed note.
    pub mime: Option<String>,
    /// The entry it is about, for an annotation.
    pub parent_id: Option<String>,
    /// Typed words.
    pub body: Option<String>,
    /// A picture that is not to be read until that is asked for.
    pub leave_unread: bool,
    /// For a link: its address and what is known of where it leads.
    #[uniffi(default = None)]
    pub link: Option<WebLink>,
    /// The stretch of the entry it is about that it is about.
    #[uniffi(default = None)]
    pub span: Option<Span>,
    /// On its way right now.
    pub sending: bool,
    /// Why the last attempt failed.
    pub problem: Option<Problem>,
}

/// A voice recording under way.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Recording {
    /// Whole seconds recorded so far.
    pub seconds: u32,
    /// How loud the microphone is right now, from 0 to 1.
    pub level: f32,
    /// The entry it is said about, for an annotation.
    pub about: Option<String>,
}

/// A voice recording that was stopped and is not in the log yet: it can be
/// listened to, and then added or thrown away.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Review {
    /// How long it is, in whole seconds.
    pub seconds: u32,
    /// The entry it is said about, for an annotation.
    pub about: Option<String>,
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
    /// Only entries in this scope are shown, and searched. None: all of them.
    pub scope: Option<String>,
    /// Some text is still being produced: worth refreshing in a while.
    pub waiting_for_transcripts: bool,
    /// What has not reached the server yet, oldest first.
    pub unsent: Vec<Unsent>,
    /// Why the last thing added was not even kept.
    pub adding_problem: Option<Problem>,
    /// The voice recording being made, if one is.
    pub recording: Option<Recording>,
    /// The voice recording waiting to be added or thrown away, if one is.
    pub review: Option<Review>,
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

/// Typed words worth keeping: with something in them, and no space around.
fn tidy(words: Option<String>) -> Option<String> {
    words
        .map(|words| words.trim().to_string())
        .filter(|words| !words.is_empty())
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

fn waiting(id: String, kept: Kept) -> Unsent {
    Unsent {
        id,
        occurred_at: kept.occurred_at,
        kind: kept.kind,
        mime: kept.mime,
        parent_id: kept.parent_id,
        body: kept.body,
        leave_unread: kept.leave_unread,
        link: kept.link,
        span: kept.span,
        sending: false,
        problem: None,
    }
}

/// Why something could not be sent. `bytes` is the size of its file.
fn sending_problem(error: Error, bytes: usize) -> Problem {
    match error {
        Error::TooLarge => Problem::TooLarge {
            megabytes: (bytes as u64).div_ceil(1024 * 1024),
        },
        Error::Refused { reason, .. } if reason == "not_flac" => Problem::NotARecording,
        Error::Refused { status, .. } => Problem::Refused { status },
        other => problem(other),
    }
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

/// A recording under way, and what will be said of it when it is added.
struct Take {
    recorder: Recorder,
    /// The same samples on disk, in case the app is closed meanwhile.
    journal: Journal,
    started_at: i64,
    about: Option<String>,
}

/// A recording that was stopped, whole, until it is added or thrown away.
struct Stopped {
    file: Vec<u8>,
    started_at: i64,
    about: Option<String>,
}

struct Inner {
    state: State,
    take: Option<Take>,
    stopped: Option<Stopped>,
    token: Option<String>,
    /// Where the next, older page starts.
    next: Option<String>,
    /// The search asked for last, which may not be on screen yet.
    wanted: String,
    /// Pictures a reading was tried for and not kept, since the app
    /// started: not tried again until it starts again.
    unread: std::collections::HashSet<String>,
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
                scope: None,
                waiting_for_transcripts: false,
                unsent: Vec::new(),
                adding_problem: None,
                recording: None,
                review: None,
            },
            take: None,
            stopped: None,
            token: None,
            next: None,
            wanted: String::new(),
            unread: std::collections::HashSet::new(),
        }
    }
}

#[derive(uniffi::Object)]
pub struct App {
    client: Client,
    sessions: Arc<dyn SessionStore>,
    watcher: Arc<dyn Watcher>,
    outbox: Outbox,
    /// Where the recording under way is written down as it is heard.
    folder: PathBuf,
    /// The scope copied to disk, when one is.
    copying: Mutex<Option<Copying>>,
    /// Where it is asked what a video is called.
    videos: Mutex<String>,
    inner: Mutex<Inner>,
    /// Held while something is on its way to the server.
    turn: tokio::sync::Mutex<()>,
}

#[uniffi::export(async_runtime = "tokio")]
impl App {
    /// - `server`: the server's address, such as `https://om.devia.co`.
    /// - `folder`: a folder of this app's own, where what has not been sent
    ///   yet is kept. It is created when first needed.
    #[uniffi::constructor]
    pub fn new(
        server: String,
        folder: String,
        sessions: Arc<dyn SessionStore>,
        watcher: Arc<dyn Watcher>,
    ) -> App {
        let mut inner = Inner::signed_out();
        inner.state.phase = Phase::Starting;
        App {
            client: Client::new(server),
            sessions,
            watcher,
            outbox: Outbox::new(folder.clone()),
            folder: PathBuf::from(folder),
            copying: Mutex::new(None),
            videos: Mutex::new("https://www.youtube.com".to_string()),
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
                let unsent = self.kept();
                self.change(|inner| {
                    inner.token = Some(kept);
                    inner.state.phase = Phase::SignedIn;
                    inner.state.unsent = unsent;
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
                let unsent = self.kept();
                self.change(|inner| {
                    inner.token = Some(token);
                    inner.state.phase = Phase::SignedIn;
                    inner.state.busy = false;
                    inner.state.unsent = unsent;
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
        let (token, wanted, shown, scope) = {
            let inner = self.inner();
            (
                inner.token.clone(),
                inner.wanted.clone(),
                inner.state.search.clone(),
                inner.state.scope.clone(),
            )
        };
        // Something else was typed while this waited its turn, or this is
        // what the screen already shows.
        let Some(token) = token.filter(|_| wanted == words && shown != words) else {
            return;
        };
        let page = self
            .client
            .entries_within(token, None, Some(words.clone()), scope)
            .await;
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
        self.copy();
    }

    /// Shows only the entries in this scope, or all of them again when
    /// none is named. What is searched for stays, within the scope.
    pub async fn show_scope(&self, scope: Option<String>) {
        let scope = tidy(scope);
        let _turn = self.turn.lock().await;
        let (token, search, shown) = {
            let inner = self.inner();
            (
                inner.token.clone(),
                inner.state.search.clone(),
                inner.state.scope.clone(),
            )
        };
        // Signed out, or what the screen already shows.
        let Some(token) = token.filter(|_| shown != scope) else {
            return;
        };
        let page = self
            .client
            .entries_within(token, None, Some(search), scope.clone())
            .await;
        match page {
            Ok(page) => self.change(|inner| {
                inner.state.scope = scope;
                inner.state.entries = page.entries;
                inner.next = page.next;
                inner.state.timeline_problem = None;
            }),
            Err(error) => self.failed(error),
        }
        self.copy();
    }

    /// Fetches the next, older page.
    pub async fn load_more(&self) {
        let _turn = self.turn.lock().await;
        let (token, before, search, scope) = {
            let inner = self.inner();
            (
                inner.token.clone(),
                inner.next.clone(),
                inner.state.search.clone(),
                inner.state.scope.clone(),
            )
        };
        let (Some(token), Some(before)) = (token, before) else {
            return;
        };
        self.change(|inner| inner.state.busy = true);
        let page = self
            .client
            .entries_within(token, Some(before), Some(search), scope)
            .await;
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
        self.copy();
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

    /// Adds a picture to the log, with words about it if any were typed.
    /// - `taken_at`: when it was taken, if the device knows, in
    ///   milliseconds since 1970. Otherwise it counts as happening now.
    pub async fn add_picture(&self, file: Vec<u8>, taken_at: Option<i64>, words: Option<String>) {
        self.picture(file, taken_at, words, false).await;
    }

    /// Adds a picture as [`App::add_picture`] does, and leaves it unread:
    /// nothing describes it until [`App::read_again`] asks for that.
    pub async fn add_picture_unread(
        &self,
        file: Vec<u8>,
        taken_at: Option<i64>,
        words: Option<String>,
    ) {
        self.picture(file, taken_at, words, true).await;
    }
}

impl App {
    async fn picture(
        &self,
        file: Vec<u8>,
        taken_at: Option<i64>,
        words: Option<String>,
        leave_unread: bool,
    ) {
        let Some(mime) = picture_type(&file) else {
            self.change(|inner| inner.state.adding_problem = Some(Problem::NotAPicture));
            return;
        };
        let kept = Kept {
            occurred_at: taken_at.unwrap_or_else(now),
            kind: "image".to_string(),
            mime: Some(mime),
            parent_id: None,
            body: tidy(words),
            leave_unread,
            link: None,
            span: None,
        };
        self.add(kept, Some(file)).await;
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl App {
    /// Adds a voice recording (FLAC) to the log.
    /// - `started_at`: when the recording began, in milliseconds since 1970.
    /// - `about`: the entry it is said about, for an annotation.
    pub async fn add_recording(&self, file: Vec<u8>, started_at: i64, about: Option<String>) {
        let kept = Kept {
            occurred_at: started_at,
            kind: "voice".to_string(),
            mime: Some("audio/flac".to_string()),
            parent_id: about,
            body: None,
            leave_unread: false,
            link: None,
            span: None,
        };
        self.add(kept, Some(file)).await;
    }

    /// Starts a voice recording. The device then hands over what its
    /// microphone hears, with [`App::heard`], until the recording is stopped
    /// or cancelled. Ignored while signed out, while one is under way, and
    /// for a sample rate no recording can have.
    /// - `sample_rate`: samples a second, as the microphone gives them.
    /// - `about`: the entry it is said about, for an annotation.
    pub fn start_recording(&self, sample_rate: u32, about: Option<String>) {
        let idle = |inner: &Inner| {
            inner.state.phase == Phase::SignedIn && inner.take.is_none() && inner.stopped.is_none()
        };
        if !idle(&self.inner()) {
            return;
        }
        let Some(recorder) = Recorder::new(sample_rate) else {
            return;
        };
        let started_at = now();
        let begun = Begun {
            sample_rate,
            started_at,
            about: about.clone(),
        };
        let journal = Journal::begin(&self.folder, &begun);
        self.change(|inner| {
            inner.state.recording = Some(Recording {
                seconds: 0,
                level: 0.0,
                about: about.clone(),
            });
            inner.take = Some(Take {
                recorder,
                journal,
                started_at,
                about,
            });
        });
    }

    /// What the microphone heard next: one channel, sixteen bits a sample.
    /// The watcher is told once for each call, so how often the device calls
    /// is how often the screen can move.
    pub fn heard(&self, samples: Vec<i16>) {
        let state = {
            let mut inner = self.inner();
            let Some(take) = inner.take.as_mut() else {
                return;
            };
            take.recorder.hear(&samples);
            take.journal.write(&samples);
            let shown = Recording {
                seconds: take.recorder.seconds(),
                level: take.recorder.level(),
                about: take.about.clone(),
            };
            inner.state.recording = Some(shown);
            inner.state.clone()
        };
        self.watcher.changed(state);
    }

    /// Ends the recording and adds it to the log. One in which nothing was
    /// heard is dropped.
    pub async fn stop_recording(&self) {
        let Some(take) = self.end_recording() else {
            return;
        };
        if let Some(file) = take.recorder.finish() {
            self.add_recording(file, take.started_at, take.about).await;
        }
        // Kept as a recording now, or with nothing in it to keep.
        take::forget(&self.folder);
    }

    /// Ends the recording without adding it to the log yet: it waits, to
    /// be listened to, and then added with [`App::keep_reviewed`] or thrown
    /// away with [`App::discard_reviewed`]. Nothing else can be recorded
    /// meanwhile. One in which nothing was heard is dropped.
    pub fn finish_recording(&self) {
        let Some(take) = self.end_recording() else {
            return;
        };
        let seconds = take.recorder.seconds();
        let Some(file) = take.recorder.finish() else {
            take::forget(&self.folder);
            return;
        };
        // What was written down stays until the recording is added or
        // thrown away: closed before that, the app finds it again.
        self.change(|inner| {
            inner.state.review = Some(Review {
                seconds,
                about: take.about.clone(),
            });
            inner.stopped = Some(Stopped {
                file,
                started_at: take.started_at,
                about: take.about,
            });
        });
    }

    /// The recording that is waiting, as a file to be played. Nothing when
    /// none is.
    pub fn reviewed(&self) -> Option<Vec<u8>> {
        let inner = self.inner();
        inner.stopped.as_ref().map(|stopped| stopped.file.clone())
    }

    /// Adds the recording that is waiting to the log.
    pub async fn keep_reviewed(&self) {
        let Some(stopped) = self.end_review() else {
            return;
        };
        self.add_recording(stopped.file, stopped.started_at, stopped.about)
            .await;
        take::forget(&self.folder);
    }

    /// Throws away the recording that is waiting.
    pub fn discard_reviewed(&self) {
        self.end_review();
        take::forget(&self.folder);
    }

    /// Ends the recording and throws it away.
    pub fn cancel_recording(&self) {
        self.end_recording();
        take::forget(&self.folder);
    }

    /// Adds a typed note to the log. Only spaces is no note.
    /// - `about`: the entry it is written about, for an annotation.
    pub async fn add_note(&self, words: String, about: Option<String>) {
        self.add_note_about(words, about, None).await;
    }

    /// Adds a typed note as [`App::add_note`] does, about a stretch of the
    /// entry it is written about: from one moment of a video to another.
    /// A stretch of no entry, or one that ends before it starts, is left
    /// out and the note is about the whole.
    pub async fn add_note_about(&self, words: String, about: Option<String>, span: Option<Span>) {
        let Some(body) = tidy(Some(words)) else {
            return;
        };
        let span =
            span.filter(|span| about.is_some() && span.to_ms.is_none_or(|to| to > span.from_ms));
        let kept = Kept {
            occurred_at: now(),
            kind: "text".to_string(),
            mime: None,
            parent_id: about,
            body: Some(body),
            leave_unread: false,
            link: None,
            span,
        };
        self.add(kept, None).await;
    }

    /// Asks somewhere other than YouTube what a video is called: the
    /// apps' own tests, which depend on nothing outside them.
    pub fn look_up_videos_at(&self, place: String) {
        *self.videos.lock().unwrap() = place;
    }

    /// What the video at an address is called and who made it, for an app
    /// to show before the address is kept: what is shared from a video's
    /// page is sometimes the advertisement before it. Nothing for what is
    /// not a video, or when it is not said in time.
    pub async fn about_link(&self, address: String) -> Option<WebLink> {
        let url = web_address(address)?;
        video(url.clone())?;
        let place = self.videos.lock().unwrap().clone();
        let (title, author) = known_of_video(&place, &url).await?;
        Some(WebLink {
            url,
            title: tidy(Some(title)),
            author: tidy(author),
        })
    }

    /// Adds an address on the web to the log, such as a video, with words
    /// about it if any were typed. What is not an address on the web is not
    /// added; the answer says whether it was. For a video, what it is
    /// called and who made it are asked for and kept with it, if that is
    /// said in time.
    pub async fn add_link(&self, address: String, words: Option<String>) -> bool {
        let Some(url) = web_address(address) else {
            return false;
        };
        if self.inner().state.phase != Phase::SignedIn {
            return false;
        }
        let known = match video(url.clone()) {
            Some(_) => {
                let place = self.videos.lock().unwrap().clone();
                known_of_video(&place, &url).await
            }
            None => None,
        };
        let (title, author) = match known {
            Some((title, author)) => (Some(title), author),
            None => (None, None),
        };
        let kept = Kept {
            occurred_at: now(),
            kind: "link".to_string(),
            mime: None,
            parent_id: None,
            body: tidy(words),
            leave_unread: false,
            link: Some(WebLink {
                url,
                title: tidy(title),
                author: tidy(author),
            }),
            span: None,
        };
        self.add(kept, None).await;
        true
    }

    /// Tries again to send something that is waiting.
    pub async fn send(&self, id: String) {
        let _turn = self.turn.lock().await;
        let (token, waiting) = {
            let inner = self.inner();
            let waiting = inner.state.unsent.iter().find(|unsent| unsent.id == id);
            (inner.token.clone(), waiting.cloned())
        };
        let (Some(token), Some(waiting)) = (token, waiting) else {
            return;
        };
        self.settle(&id, true, None);
        let file = match waiting.mime.as_ref().map(|_| self.outbox.contents(&id)) {
            Some(Ok(file)) => Some(file),
            Some(Err(_)) => return self.settle(&id, false, Some(Problem::Missing)),
            None => None,
        };
        let bytes = file.as_ref().map_or(0, Vec::len);
        match self.deliver(&waiting, file, token).await {
            Ok(entry) => self.arrived(&id, entry).await,
            Err(Error::NotSignedIn) => self.forget_session(),
            Err(error) => self.settle(&id, false, Some(sending_problem(error, bytes))),
        }
    }

    /// Throws away something that was never sent. It exists only on this
    /// device, so this is the end of it. Ignored while it is on its way.
    pub fn discard(&self, id: String) {
        let idle = |unsent: &Unsent| unsent.id == id && !unsent.sending;
        if !self.inner().state.unsent.iter().any(idle) {
            return;
        }
        self.outbox.remove(&id);
        self.change(|inner| inner.state.unsent.retain(|unsent| unsent.id != id));
    }

    /// Starts a document, with nothing in it, and says which entry it is.
    /// Nothing when it could not be started: a document is written on the
    /// server, so one is not started without it.
    pub async fn start_document(&self) -> Option<String> {
        let _turn = self.turn.lock().await;
        let token = self.inner().token.clone()?;
        let new = NewEntry {
            id: Uuid::now_v7().to_string(),
            kind: "document".to_string(),
            occurred_at: now(),
            blob_hash: None,
            body: None,
            parent_id: None,
            link: None,
            span: None,
        };
        match self.client.create_entry(new, token).await {
            Ok(entry) => {
                let id = entry.id.clone();
                self.change(|inner| {
                    // With a search on screen the rows are its results.
                    if inner.state.search.is_empty() {
                        inner.state.entries.insert(0, entry);
                    }
                    inner.state.timeline_problem = None;
                });
                Some(id)
            }
            Err(error) => {
                self.failed(error);
                None
            }
        }
    }

    /// Makes a document say `text`: what saving it is. Says whether the
    /// server has it; when not, the app still holds the text and asks
    /// again.
    pub async fn write_document(&self, id: String, text: String) -> bool {
        let _turn = self.turn.lock().await;
        let Some(token) = self.inner().token.clone() else {
            return false;
        };
        match self.client.write_document(&id, &text, token).await {
            Ok(written) => {
                self.change(|inner| {
                    for entry in inner
                        .state
                        .entries
                        .iter_mut()
                        .filter(|entry| entry.id == id)
                    {
                        entry.body = written.body.clone();
                        entry.changed_at = written.changed_at;
                    }
                    inner.state.timeline_problem = None;
                });
                self.copy();
                true
            }
            Err(error) => {
                self.failed(error);
                false
            }
        }
    }

    /// Puts an entry in a scope, or in none. The server is told with a
    /// mark, a new entry about this one; the entry itself is not changed.
    pub async fn put_in_scope(&self, id: String, scope: Option<String>) {
        let _turn = self.turn.lock().await;
        let Some(token) = self.inner().token.clone() else {
            return;
        };
        let scope = tidy(scope);
        let mark = NewEntry {
            id: Uuid::now_v7().to_string(),
            kind: "scope".to_string(),
            occurred_at: now(),
            blob_hash: None,
            body: scope.clone(),
            parent_id: Some(id.clone()),
            link: None,
            span: None,
        };
        match self.client.create_entry(mark, token).await {
            Ok(_) => {
                self.change(|inner| {
                    for entry in inner
                        .state
                        .entries
                        .iter_mut()
                        .filter(|entry| entry.id == id)
                    {
                        entry.scope = scope.clone();
                    }
                    only_shown(&mut inner.state);
                    inner.state.timeline_problem = None;
                });
                self.copy();
            }
            Err(error) => self.failed(error),
        }
    }

    /// The names of the scopes entries are in. None when they cannot be
    /// had right now.
    pub async fn scopes(&self) -> Vec<String> {
        let Some(token) = self.inner().token.clone() else {
            return Vec::new();
        };
        self.client.scopes(token).await.unwrap_or_default()
    }

    /// What the account keeps and what was spent on it, as the server adds
    /// it up. Nothing when it cannot be had right now.
    pub async fn usage(&self) -> Option<Usage> {
        let token = self.inner().token.clone()?;
        self.client.usage(token).await.ok()
    }

    /// Says which scope is copied to disk and into which folder: from now
    /// on, entries read from the server that are in it are written there as
    /// plain text, and ones no longer in it are removed from there. With no
    /// scope, or no folder, nothing more is written.
    pub fn copy_scope(&self, scope: Option<String>, folder: Option<String>) {
        let copying = match (tidy(scope), tidy(folder)) {
            (Some(scope), Some(folder)) => Some(Copying {
                scope,
                folder: PathBuf::from(folder),
            }),
            _ => None,
        };
        *self
            .copying
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = copying;
        self.copy();
    }

    /// What the timeline lists, newest first: every entry on screen that is
    /// not a note about another, which is shown with the entry it is about.
    /// While searching, every result, notes too: a note that was found is
    /// what was looked for.
    pub fn rows(&self) -> Vec<Entry> {
        let inner = self.inner();
        let searching = !inner.state.search.is_empty();
        let listed = |entry: &&Entry| searching || entry.parent_id.is_none();
        inner.state.entries.iter().filter(listed).cloned().collect()
    }

    /// What has been written or said about an entry, oldest first, among
    /// the entries on screen.
    pub fn notes_about(&self, id: String) -> Vec<Entry> {
        let inner = self.inner();
        let about = |entry: &&Entry| entry.parent_id.as_deref() == Some(id.as_str());
        let mut notes: Vec<Entry> = inner.state.entries.iter().filter(about).cloned().collect();
        notes.sort_by_key(|note| note.occurred_at);
        notes
    }

    /// A stored file, such as a picture to show. Nothing when it cannot be
    /// had right now.
    pub async fn file(&self, hash: String) -> Option<Vec<u8>> {
        let token = self.inner().token.clone()?;
        match self.client.blob(hash, token).await {
            Ok(file) => Some(file),
            Err(error) => {
                if error == Error::NotSignedIn {
                    self.forget_session();
                }
                None
            }
        }
    }

    /// The file of something that is waiting, such as a picture to show.
    pub fn unsent_file(&self, id: String) -> Option<Vec<u8>> {
        self.outbox.contents(&id).ok()
    }

    /// The picture to have read next, for an app that has a reader: the
    /// newest on screen that still waits. Nothing when none does. One whose
    /// reading was tried and not kept is left out until the app starts
    /// again, so that a picture no reader can read is not tried for ever.
    pub fn next_to_read(&self) -> Option<Entry> {
        let inner = self.inner();
        let waits = |entry: &&Entry| {
            entry.kind == "image"
                && entry.blob.is_some()
                && entry.reading.as_deref() == Some("waiting")
                && !inner.unread.contains(&entry.id)
        };
        inner.state.entries.iter().find(waits).cloned()
    }

    /// Takes what a reader answered about the picture `id`, which is
    /// `width` by `height` pixels, and tells the server what it shows.
    /// - `model`: what read it.
    /// - `answer`: the reader's answer in the shape asked for, or nothing
    ///   when it gave none.
    pub async fn read(
        &self,
        id: String,
        model: String,
        answer: Option<String>,
        width: u32,
        height: u32,
    ) {
        self.read_checked(id, model, answer, width, height, None)
            .await;
    }

    /// As `read`, with how the answer held up when the diagram drawn from
    /// it was compared with the picture, when that was done (ADR 0063).
    pub async fn read_checked(
        &self,
        id: String,
        model: String,
        answer: Option<String>,
        width: u32,
        height: u32,
        check: Option<crate::entry::Check>,
    ) {
        self.read_counted(id, model, answer, width, height, check, None)
            .await;
    }

    /// As `read_checked`, with the tokens the reading cost, checking and
    /// correcting included, when the reader said. The server adds them up.
    #[allow(clippy::too_many_arguments)]
    pub async fn read_counted(
        &self,
        id: String,
        model: String,
        answer: Option<String>,
        width: u32,
        height: u32,
        check: Option<crate::entry::Check>,
        tokens: Option<u32>,
    ) {
        let reading = answer
            .and_then(|answer| understood(&answer, model, width, height))
            .map(|reading| Reading {
                check,
                tokens,
                ..reading
            });
        let token = self.inner().token.clone();
        let kept = match (reading, token) {
            (Some(reading), Some(token)) => self.client.describe(&id, &reading, token).await,
            _ => Err(Error::Unreachable),
        };
        match kept {
            Ok(()) => self.refresh().await,
            Err(error) => {
                self.inner().unread.insert(id);
                if error == Error::NotSignedIn {
                    self.forget_session();
                }
            }
        }
    }
}

#[uniffi::export(async_runtime = "tokio")]
impl App {
    /// Brings the copy on disk in line with everything in the copied scope,
    /// whether it has been on screen or not: every entry in it is written,
    /// and files of entries no longer in it are removed. Does nothing
    /// without a scope and a folder, or without a session; and leaves the
    /// copy as it is when the server cannot be asked, which it is allowed
    /// to be.
    pub async fn copy_whole_scope(&self) {
        let copying = self
            .copying
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let token = self.inner().token.clone();
        let (Some(copying), Some(token)) = (copying, token) else {
            return;
        };
        let mut all = Vec::new();
        let mut before = None;
        loop {
            let page = self
                .client
                .entries_in_scope(token.clone(), copying.scope.clone(), before)
                .await;
            let Ok(Page { entries, next }) = page else {
                return;
            };
            all.extend(entries);
            if next.is_none() {
                break;
            }
            before = next;
        }
        copying.keep_all(&all);
    }

    /// Asks for the picture `id` to be read again: it waits once more, for
    /// this device's reader or another, and shows what it showed until
    /// then. One that could not be read earlier gets another try too.
    pub async fn read_again(&self, id: String) {
        let Some(token) = self.inner().token.clone() else {
            return;
        };
        match self.client.read_again(&id, token).await {
            Ok(()) => {
                self.inner().unread.remove(&id);
                self.refresh().await;
            }
            Err(error) => self.failed(error),
        }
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
            // A transcript or, for a while, a picture's description.
            let now = now();
            inner.state.waiting_for_transcripts = inner
                .state
                .entries
                .iter()
                .any(|entry| entry.is_awaited(now));
            inner.state.clone()
        };
        self.watcher.changed(state);
    }

    /// Takes the recording under way out of the state, if there is one.
    fn end_recording(&self) -> Option<Take> {
        self.inner().take.as_ref()?;
        let mut ended = None;
        self.change(|inner| {
            ended = inner.take.take();
            inner.state.recording = None;
        });
        ended
    }

    /// Takes the recording that is waiting out of the state, if there is one.
    fn end_review(&self) -> Option<Stopped> {
        self.inner().stopped.as_ref()?;
        let mut ended = None;
        self.change(|inner| {
            ended = inner.stopped.take();
            inner.state.review = None;
        });
        ended
    }

    /// A recording that was never stopped, because the app was closed
    /// while it was being made, joins what is waiting to be sent.
    fn recover(&self) {
        let Some((begun, heard)) = take::found(&self.folder) else {
            return;
        };
        let Some(mut recorder) = Recorder::new(begun.sample_rate) else {
            return;
        };
        recorder.hear(&heard);
        let Some(file) = recorder.finish() else {
            return;
        };
        let kept = Kept {
            occurred_at: begun.started_at,
            kind: "voice".to_string(),
            mime: Some("audio/flac".to_string()),
            parent_id: begun.about,
            body: None,
            leave_unread: false,
            link: None,
            span: None,
        };
        let id = Uuid::now_v7().to_string();
        let _ = self.outbox.keep(&id, &kept, Some(&file));
    }

    /// What is waiting on disk.
    fn kept(&self) -> Vec<Unsent> {
        self.recover();
        let all = self.outbox.all().into_iter();
        all.map(|(id, kept)| waiting(id, kept)).collect()
    }

    /// Keeps something on disk, shows it as waiting, and sends it.
    async fn add(&self, kept: Kept, file: Option<Vec<u8>>) {
        if self.inner().state.phase != Phase::SignedIn {
            return;
        }
        let id = Uuid::now_v7().to_string();
        if self.outbox.keep(&id, &kept, file.as_deref()).is_err() {
            self.change(|inner| inner.state.adding_problem = Some(Problem::CouldNotKeep));
            return;
        }
        self.change(|inner| {
            inner.state.adding_problem = None;
            inner.state.unsent.push(waiting(id.clone(), kept));
        });
        self.send(id).await;
    }

    /// Stores the file, if there is one, and enters the entry. Either can
    /// be asked again with the same result, so trying again never makes two.
    async fn deliver(
        &self,
        waiting: &Unsent,
        file: Option<Vec<u8>>,
        token: String,
    ) -> Result<Entry, Error> {
        let blob_hash = match (file, &waiting.mime) {
            (Some(file), Some(mime)) => {
                Some(self.client.store(file, mime.clone(), token.clone()).await?)
            }
            _ => None,
        };
        let entry = NewEntry {
            id: waiting.id.clone(),
            kind: waiting.kind.clone(),
            occurred_at: waiting.occurred_at,
            blob_hash,
            body: waiting.body.clone(),
            parent_id: waiting.parent_id.clone(),
            link: waiting.link.clone(),
            span: waiting.span,
        };
        if waiting.leave_unread {
            self.client.create_picture_unread(entry, token).await
        } else {
            self.client.create_entry(entry, token).await
        }
    }

    /// The server has it: off the disk, and to the head of the timeline,
    /// where the person sees that it arrived. While searching it might not
    /// match and so be lost from view: back to the whole timeline.
    async fn arrived(&self, id: &str, entry: Entry) {
        self.outbox.remove(id);
        let searching = !self.inner().state.search.is_empty();
        self.change(|inner| {
            inner.state.unsent.retain(|unsent| unsent.id != id);
            if searching {
                inner.wanted.clear();
                inner.state.search.clear();
                inner.state.entries.clear();
                inner.next = None;
            }
            inner.state.entries.retain(|shown| shown.id != entry.id);
            inner.state.entries.insert(0, entry);
        });
        if searching {
            self.read_newest().await;
        }
    }

    /// Marks something that is waiting as on its way, or as stopped with
    /// the reason.
    fn settle(&self, id: &str, sending: bool, problem: Option<Problem>) {
        self.change(|inner| {
            for unsent in inner
                .state
                .unsent
                .iter_mut()
                .filter(|unsent| unsent.id == id)
            {
                unsent.sending = sending;
                unsent.problem = problem.clone();
            }
        });
    }

    /// Brings the copy on disk in line with the entries on screen.
    fn copy(&self) {
        let copying = self
            .copying
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(copying) = copying {
            let entries = self.inner().state.entries.clone();
            copying.keep(&entries);
        }
    }

    async fn read_newest(&self) {
        let (token, search, scope) = {
            let inner = self.inner();
            (
                inner.token.clone(),
                inner.state.search.clone(),
                inner.state.scope.clone(),
            )
        };
        let Some(token) = token else {
            return;
        };
        match self
            .client
            .entries_within(token, None, Some(search), scope)
            .await
        {
            Ok(Page { entries, next }) => self.change(|inner| {
                let older = unseen(std::mem::take(&mut inner.state.entries), &entries);
                // Only the newest page is on screen: it says where the next
                // one starts. Otherwise the older pages already did.
                if older.is_empty() {
                    inner.next = next;
                }
                inner.state.entries = entries;
                inner.state.entries.extend(older);
                only_shown(&mut inner.state);
                inner.state.timeline_problem = None;
            }),
            Err(error) => self.failed(error),
        }
        self.copy();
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
        // A recording under way ends with the session, and is not kept.
        take::forget(&self.folder);
        self.change(|inner| *inner = Inner::signed_out());
    }
}

/// While one scope is shown, drops what is on screen and not in it: an
/// entry that was moved out, or one added since and never put there.
fn only_shown(state: &mut State) {
    if let Some(scope) = state.scope.clone() {
        state
            .entries
            .retain(|entry| entry.scope.as_deref() == Some(scope.as_str()));
    }
}

/// Those of `entries` that are not among `shown`.
fn unseen(entries: Vec<Entry>, shown: &[Entry]) -> Vec<Entry> {
    entries
        .into_iter()
        .filter(|entry| !shown.iter().any(|other| other.id == entry.id))
        .collect()
}
