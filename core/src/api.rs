//! The client of the server's API.
//!
//! Every way a request can fail is told apart here, once, so that each app
//! only has to choose words for it.

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{
    entry::{Entry, NewEntry, Page, Usage},
    reading::Reading,
};

/// Why a request did not do what was asked.
#[derive(Debug, Clone, PartialEq, uniffi::Error)]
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

/// Other languages need words for an error they did not expect. These are
/// for logs, not for people: each app chooses its own words.
impl std::fmt::Display for Error {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(to, "{self:?}")
    }
}

impl std::error::Error for Error {}

/// The largest file the server accepts: 64 MiB.
pub const LARGEST_FILE: usize = 64 * 1024 * 1024;

/// Talks to one om server.
#[derive(Debug, Clone, uniffi::Object)]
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
#[uniffi::export]
pub fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[uniffi::export(async_runtime = "tokio")]
impl Client {
    /// - `base`: the server's address, such as `https://om.devia.co`.
    #[uniffi::constructor]
    pub fn new(base: String) -> Client {
        Client {
            base: base.trim_end_matches('/').to_string(),
            http: http(),
        }
    }

    /// Exchanges a code from the authenticator app for a session.
    pub async fn sign_in(&self, code: String) -> Result<String, Error> {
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
    pub async fn sign_out(&self, token: String) -> Result<(), Error> {
        let request = self.http.delete(format!("{}/session", self.base));
        answer(request.bearer_auth(token)).await.map(drop)
    }

    /// One page of the timeline, newest first.
    ///
    /// - `before`: the `next` of the page before, for older entries.
    /// - `search`: only entries that mention these words.
    pub async fn entries(
        &self,
        token: String,
        before: Option<String>,
        search: Option<String>,
    ) -> Result<Page, Error> {
        self.entries_within(token, before, search, None).await
    }

    /// One page of the timeline as [`Client::entries`] gives it, and only
    /// the entries that are in `scope` now when one is named.
    pub async fn entries_within(
        &self,
        token: String,
        before: Option<String>,
        search: Option<String>,
        scope: Option<String>,
    ) -> Result<Page, Error> {
        let mut query = Vec::new();
        if let Some(before) = before {
            query.push(("before", before));
        }
        // Only spaces is no search.
        if let Some(search) = search
            && !search.trim().is_empty()
        {
            query.push(("q", search));
        }
        if let Some(scope) = scope {
            query.push(("scope", scope));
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

    /// One page of the entries that are in `scope` now, newest first.
    pub async fn entries_in_scope(
        &self,
        token: String,
        scope: String,
        before: Option<String>,
    ) -> Result<Page, Error> {
        self.entries_within(token, before, None, Some(scope)).await
    }

    /// Stores a file under the hash of its contents, and returns that hash.
    /// Storing the same file twice is harmless.
    pub async fn store(&self, file: Vec<u8>, mime: String, token: String) -> Result<String, Error> {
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
    pub async fn blob(&self, hash: String, token: String) -> Result<Vec<u8>, Error> {
        let request = self.http.get(format!("{}/blobs/{hash}", self.base));
        let answer = answer(request.bearer_auth(token)).await?;
        let status = answer.status().as_u16();
        match answer.bytes().await {
            Ok(bytes) => Ok(bytes.to_vec()),
            Err(_) => Err(Error::Unexpected { status }),
        }
    }

    /// The names of the scopes entries are in, in alphabetical order.
    pub async fn scopes(&self, token: String) -> Result<Vec<String>, Error> {
        #[derive(serde::Deserialize)]
        struct Scopes {
            scopes: Vec<String>,
        }
        let request = self.http.get(format!("{}/scopes", self.base));
        let (status, json) = json(request.bearer_auth(token)).await?;
        serde_json::from_value(json)
            .map(|answer: Scopes| answer.scopes)
            .ok()
            .ok_or(Error::Unexpected { status })
    }

    /// What the account keeps and what was spent on it.
    pub async fn usage(&self, token: String) -> Result<Usage, Error> {
        let request = self.http.get(format!("{}/usage", self.base));
        let (status, json) = json(request.bearer_auth(token)).await?;
        serde_json::from_value(json)
            .ok()
            .ok_or(Error::Unexpected { status })
    }

    /// Creates an entry. Asking twice with the same entry gives the same
    /// entry, not two.
    pub async fn create_entry(&self, entry: NewEntry, token: String) -> Result<Entry, Error> {
        self.create(serde_json::json!(entry), token).await
    }

    /// Creates the entry of a picture that is left unread: the server has
    /// nothing describe it until that is asked for.
    pub async fn create_picture_unread(
        &self,
        entry: NewEntry,
        token: String,
    ) -> Result<Entry, Error> {
        let mut entry = serde_json::json!(entry);
        entry["read"] = false.into();
        self.create(entry, token).await
    }
}

/// What a video is called and who made it, asked of the place that says
/// (`at`, which is YouTube), the way any page that embeds a video asks.
/// Nothing when it does not say in time: the link is kept without.
pub async fn known_of_video(at: &str, address: &str) -> Option<(String, Option<String>)> {
    let request = http()
        .get(format!("{at}/oembed"))
        .query(&[("url", address), ("format", "json")])
        .timeout(std::time::Duration::from_secs(5));
    let said: serde_json::Value = request.send().await.ok()?.json().await.ok()?;
    let text = |name: &str| said[name].as_str().map(str::to_string);
    Some((text("title")?, text("author_name")))
}

impl Client {
    async fn create(&self, entry: serde_json::Value, token: String) -> Result<Entry, Error> {
        let request = self
            .http
            .post(format!("{}/entries", self.base))
            .json(&entry);
        let (status, json) = json(request.bearer_auth(token)).await?;
        serde_json::from_value(json)
            .ok()
            .ok_or(Error::Unexpected { status })
    }

    /// Tells the server what a picture shows, as a reader saw it. The
    /// picture then no longer waits to be read.
    pub async fn describe(&self, id: &str, reading: &Reading, token: String) -> Result<(), Error> {
        let request = self
            .http
            .put(format!("{}/entries/{id}/description", self.base))
            .json(reading);
        answer(request.bearer_auth(token)).await.map(|_| ())
    }
}

impl Client {
    /// Makes a document say `body`, and gives it back as it is then.
    pub async fn write_document(
        &self,
        id: &str,
        body: &str,
        token: String,
    ) -> Result<Entry, Error> {
        let request = self
            .http
            .put(format!("{}/entries/{id}/document", self.base))
            .json(&serde_json::json!({ "body": body }));
        let (status, json) = json(request.bearer_auth(token)).await?;
        serde_json::from_value(json)
            .ok()
            .ok_or(Error::Unexpected { status })
    }

    /// Asks for a picture to be read again. Until it is, it shows what it
    /// showed before.
    pub async fn read_again(&self, id: &str, token: String) -> Result<(), Error> {
        let request = self
            .http
            .post(format!("{}/entries/{id}/reading", self.base));
        answer(request.bearer_auth(token)).await.map(|_| ())
    }
}

/// The HTTP client, set up the same way on every platform: the certificate
/// authorities trusted are the list Mozilla keeps, carried inside the core,
/// not the device's own list, which each platform reaches differently.
fn http() -> reqwest::Client {
    let authorities =
        rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("the provider supports the default versions of TLS")
    .with_root_certificates(authorities)
    .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .build()
        .expect("a client with a complete configuration")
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
