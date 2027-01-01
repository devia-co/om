//! What has not reached the server yet, kept on disk until it has: closing
//! the app, or losing the network, loses nothing.
//!
//! Each thing is a small description, `<id>.json`, and for a recording or a
//! picture the file itself, `<id>.file`. The description is written last
//! and in one step: a thing counts as kept only once its description
//! exists.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::entry::{Span, WebLink};

/// The description of one thing that is waiting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// Milliseconds since 1970.
    pub occurred_at: i64,
    /// `voice`, `image` or `text`.
    pub kind: String,
    /// The media type of the file. Nothing for a typed note, which has none.
    pub mime: Option<String>,
    /// The entry this is about, for an annotation.
    pub parent_id: Option<String>,
    /// Typed words.
    pub body: Option<String>,
    /// A picture that is not to be read until that is asked for.
    #[serde(default)]
    pub leave_unread: bool,
    /// For a link: its address and what is known of where it leads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<WebLink>,
    /// The stretch of the entry this is about that it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
}

pub struct Outbox {
    folder: PathBuf,
}

impl Outbox {
    pub fn new(folder: String) -> Outbox {
        Outbox {
            folder: PathBuf::from(folder),
        }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.file"))
    }

    fn description(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.json"))
    }

    pub fn keep(&self, id: &str, kept: &Kept, file: Option<&[u8]>) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        if let Some(file) = file {
            fs::write(self.file(id), file)?;
        }
        let unfinished = self.folder.join(format!("{id}.part"));
        fs::write(&unfinished, serde_json::to_vec(kept).unwrap_or_default())?;
        fs::rename(unfinished, self.description(id))
    }

    /// Everything that is waiting, oldest first.
    pub fn all(&self) -> Vec<(String, Kept)> {
        let mut all: Vec<(String, Kept)> = fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|found| self.read(&found.path()))
            .collect();
        all.sort_by(|one, other| (one.1.occurred_at, &one.0).cmp(&(other.1.occurred_at, &other.0)));
        all
    }

    fn read(&self, description: &Path) -> Option<(String, Kept)> {
        let id = description.file_name()?.to_str()?.strip_suffix(".json")?;
        let kept: Kept = serde_json::from_slice(&fs::read(description).ok()?).ok()?;
        // A file that was promised and is gone: nothing left to send.
        (kept.mime.is_none() || self.file(id).exists()).then(|| (id.to_string(), kept))
    }

    pub fn contents(&self, id: &str) -> io::Result<Vec<u8>> {
        fs::read(self.file(id))
    }

    pub fn remove(&self, id: &str) {
        let _ = fs::remove_file(self.description(id));
        let _ = fs::remove_file(self.file(id));
    }
}
