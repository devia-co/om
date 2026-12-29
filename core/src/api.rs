//! The client of the server's API.
//!
//! Every way a request can fail is told apart here, once, so that each app
//! only has to choose words for it.

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::entry::{Entry, NewEntry, Page};

/// Why a request did not do what was asked.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The six digits were not right.
    WrongCode,
    /// Too many wrong codes: sign-in is closed for this long.
    Locked { retry_after_seconds: u64 },
    /// The session is missing, ended or unknown.
    NotSignedIn,
    /// No answer: no network, or the server is down.
    Unreachable,
    /// The file is larger than the server accepts.
    TooLarge,
    /// The server understood and said no, for the reason it names, such as
    /// `not_flac`, `unknown_blob` or `id_taken`. Trying again will not help.
    Refused { status: u16, reason: String },
    /// Anything else: a fault in the server, or an answer this client does
    /// not understand.
    Unexpected { status: u16 },
}

/// The largest file the server accepts: 64 MiB.
pub const LARGEST_FILE: usize = 64 * 1024 * 1024;

/// Talks to one om server.
#[derive(Debug, Clone)]
pub struct Client {
    base: String,
    http: reqwest::Client,
}

#[derive(Deserialize)]
struct Refusal {
    error: String,
    #[serde(default)]
    retry_after_seconds: Option<u64>,
}

#[derive(Deserialize)]
struct Session {
    token: String,
}

/// The SHA-256 of `bytes`, in hexadecimal: the address of a file.
pub fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Client {
    /// - `base`: the server's address, such as `https://om.devia.co`.
    pub fn new(base: &str) -> Client {
        Client {
            base: base.trim_end_matches('/').to_string(),
            http: reqwest::Client::new(),
        }
    }

    /// Exchanges a code from the authenticator app for a session.
    pub async fn sign_in(&self, code: &str) -> Result<String, Error> {
        let request = self
            .http
            .post(format!("{}/session", self.base))
            .json(&serde_json::json!({ "code": code }));
        let (status, json) = json(request).await?;
        // JSON of another shape is an answer this client does not understand.
        match serde_json::from_value::<Session>(json) {
            Ok(session) => Ok(session.token),
            Err(_) => Err(Error::Unexpected { status }),
        }
    }

    /// Ends the session on the server.
    pub async fn sign_out(&self, token: &str) -> Result<(), Error> {
        let request = self.http.delete(format!("{}/session", self.base));
        answer(request.bearer_auth(token)).await.map(drop)
    }

    /// One page of the timeline, newest first.
    ///
    /// - `before`: the `next` of the page before, for older entries.
    /// - `search`: only entries that mention these words.
    pub async fn entries(
        &self,
        token: &str,
        before: Option<&str>,
        search: Option<&str>,
    ) -> Result<Page, Error> {
        let mut query = Vec::new();
        if let Some(before) = before {
            query.push(("before", before));
        }
        if let Some(search) = search.filter(|words| !words.trim().is_empty()) {
            query.push(("q", search));
        }
        let request = self
            .http
            .get(format!("{}/entries", self.base))
            .query(&query);
        let (status, json) = json(request.bearer_auth(token)).await?;
        serde_json::from_value(json)
            .ok()
            .ok_or(Error::Unexpected { status })
    }

    /// Stores a file under the hash of its contents, and returns that hash.
    /// Storing the same file twice is harmless.
    pub async fn store(&self, file: Vec<u8>, mime: &str, token: &str) -> Result<String, Error> {
        // Not even sent: the server would only read it to refuse it.
        if file.len() > LARGEST_FILE {
            return Err(Error::TooLarge);
        }
        let hash = hash(&file);
        let request = self
            .http
            .put(format!("{}/blobs/{hash}", self.base))
            .header("Content-Type", mime)
            .body(file);
        answer(request.bearer_auth(token)).await?;
        Ok(hash)
    }

    /// Fetches a stored file.
    pub async fn blob(&self, hash: &str, token: &str) -> Result<Vec<u8>, Error> {
        let request = self.http.get(format!("{}/blobs/{hash}", self.base));
        let answer = answer(request.bearer_auth(token)).await?;
        let status = answer.status().as_u16();
        match answer.bytes().await {
            Ok(bytes) => Ok(bytes.to_vec()),
            Err(_) => Err(Error::Unexpected { status }),
        }
    }

    /// Creates an entry. Asking twice with the same entry gives the same
    /// entry, not two.
    pub async fn create_entry(&self, entry: &NewEntry, token: &str) -> Result<Entry, Error> {
        let request = self.http.post(format!("{}/entries", self.base)).json(entry);
        let (status, json) = json(request.bearer_auth(token)).await?;
        serde_json::from_value(json)
            .ok()
            .ok_or(Error::Unexpected { status })
    }
}

/// Sends a request and tells success from each kind of refusal.
async fn answer(request: reqwest::RequestBuilder) -> Result<reqwest::Response, Error> {
    let Ok(answer) = request.send().await else {
        return Err(Error::Unreachable);
    };
    let status = answer.status().as_u16();
    if answer.status().is_success() {
        return Ok(answer);
    }
    if status == 413 {
        return Err(Error::TooLarge);
    }
    // The server says why in a small JSON object. Anything else, such as a
    // page from something in between, is not an answer from it.
    let Ok(refusal) = answer.json::<Refusal>().await else {
        return Err(Error::Unexpected { status });
    };
    Err(match (status, refusal.error.as_str()) {
        (401, "wrong_code") => Error::WrongCode,
        (401, _) => Error::NotSignedIn,
        (429, "locked") => Error::Locked {
            retry_after_seconds: refusal.retry_after_seconds.unwrap_or(0),
        },
        (400..=499, _) => Error::Refused {
            status,
            reason: refusal.error,
        },
        _ => Error::Unexpected { status },
    })
}

/// Sends a request and reads the body of a successful answer as JSON, with
/// the answer's status. Each caller checks the JSON's shape.
async fn json(request: reqwest::RequestBuilder) -> Result<(u16, serde_json::Value), Error> {
    let answer = answer(request).await?;
    let status = answer.status().as_u16();
    match answer.json().await {
        Ok(json) => Ok((status, json)),
        Err(_) => Err(Error::Unexpected { status }),
    }
}
