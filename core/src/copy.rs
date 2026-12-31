//! A copy on disk of the entries in one scope, for other tools on the same
//! device to read (ADR 0061). It goes one way only: nothing is read back.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::entry::{Entry, moment};

/// Which scope is copied, and to where.
#[derive(Debug, Clone, PartialEq)]
pub struct Copying {
    pub scope: String,
    pub folder: PathBuf,
}

impl Copying {
    /// Brings the folder in line with these entries: each one in the scope
    /// is written as a file named after it, and each one that is not has
    /// its file removed. Entries not among these are left as they are.
    ///
    /// Done as well as it can be: a folder that cannot be written to leaves
    /// the copy behind, which it is allowed to be.
    pub fn keep(&self, entries: &[Entry]) {
        for entry in entries {
            let file = self.folder.join(format!("{}.md", entry.id));
            if entry.scope.as_deref() == Some(self.scope.as_str()) {
                // The folder is made when there is first something for it.
                let _ = fs::create_dir_all(&self.folder);
                write(&file, &text(entry));
            } else {
                let _ = fs::remove_file(file);
            }
        }
    }
}

impl Copying {
    /// Brings the folder in line with the whole scope: `entries` is
    /// everything in it. Each is written, and a file this copy wrote
    /// earlier for an entry that is no longer among them is removed. Files
    /// that are not this copy's are left alone.
    pub fn keep_all(&self, entries: &[Entry]) {
        self.keep(entries);
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let left_behind = name.strip_suffix(".md").is_some_and(|id| {
                !entries.iter().any(|entry| entry.id == id)
                    && fs::read_to_string(file.path())
                        .is_ok_and(|text| text.starts_with(&format!("---\nid: {id}\n")))
            });
            if left_behind {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

/// Writes a file only when it would change, so that tools watching the
/// folder are not told of changes that are none.
fn write(file: &Path, text: &str) {
    if fs::read_to_string(file).is_ok_and(|there| there == text) {
        return;
    }
    let _ = fs::write(file, text);
}

/// An entry as plain text: what it is at the top, then everything that can
/// be read of it.
pub fn text(entry: &Entry) -> String {
    let mut text = format!(
        "---\nid: {}\nkind: {}\noccurred_at: {}\n",
        entry.id,
        entry.kind,
        moment::written(entry.occurred_at)
    );
    if let Some(scope) = &entry.scope {
        text.push_str(&format!("scope: {scope}\n"));
    }
    if let Some(about) = &entry.parent_id {
        text.push_str(&format!("about: {about}\n"));
    }
    text.push_str("---\n");
    if let Some(body) = &entry.body {
        text.push_str(&format!("\n{body}\n"));
    }
    if let Some(transcript) = &entry.transcript {
        text.push_str(&format!("\n## Transcript\n\n{}\n", transcript.text));
    }
    if let Some(description) = &entry.description {
        text.push_str(&format!(
            "\n## What the picture shows\n\n{}\n",
            description.text
        ));
        for doubt in &description.doubts {
            text.push_str(&format!("\nUnsure: {doubt}\n"));
        }
    }
    text
}
