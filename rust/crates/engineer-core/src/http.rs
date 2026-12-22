//! The HTTP client the model backends share (reqwest on rustls with the `ring` provider).
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// How long a model server may go without sending a byte: generous, a slow local model may take minutes to the first one.
pub const IDLE_LIMIT: Duration = Duration::from_secs(600);

static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static IDLE: Mutex<Vec<(Duration, reqwest::Client)>> = Mutex::new(Vec::new());

fn builder() -> reqwest::ClientBuilder {
    // Installed once; a second install (another crate got there first) is fine.
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        // No redirect is ever followed: an `x-api-key` (which reqwest doesn't strip across origins) or any other
        // credential goes only to the address it was made for, never to wherever an answer points.
        .redirect(reqwest::redirect::Policy::none())
}

/// One client for the process (connection pooling); built on first use.
pub fn client() -> reqwest::Client {
    CLIENT
        .get_or_init(|| builder().build().expect("an HTTP client"))
        .clone()
}

/// The client of the model requests: fails a request only when nothing arrives for `limit`, however long the reply is.
pub fn client_idle(limit: Duration) -> reqwest::Client {
    let mut made = IDLE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, c)) = made.iter().find(|(l, _)| *l == limit) {
        return c.clone();
    }
    let c = builder()
        .read_timeout(limit)
        .build()
        .expect("an HTTP client");
    made.push((limit, c.clone()));
    c
}

/// The same client under another name, for call sites that must say they rely on there being no redirects.
pub fn no_redirect_client() -> reqwest::Client {
    client()
}
