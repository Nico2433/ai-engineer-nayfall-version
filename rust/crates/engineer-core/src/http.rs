//! The HTTP client the model backends share (reqwest on rustls with the `ring` provider).
use crate::api::ApiError;
use std::future::Future;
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

/// How often a request that failed for a moment is sent, and how long after the first failure.
#[derive(Clone, Copy, Debug)]
pub struct Retry {
    pub tries: u32,
    pub first: Duration,
}

impl Default for Retry {
    fn default() -> Retry {
        Retry {
            tries: 4,
            first: Duration::from_millis(500),
        }
    }
}

impl Retry {
    pub const ONCE: Retry = Retry {
        tries: 1,
        first: Duration::ZERO,
    };
}

/// The longest wait inside a turn; a server that asks for more ends it (the runner waits, runner/pause.rs).
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// Sends a model request, again when the failure may pass in a moment: after 0.5, 2 and 8 seconds, or when the server says.
pub async fn send_again<T, F: Future<Output = Result<T, ApiError>>>(
    retry: Retry,
    mut attempt: impl FnMut() -> F,
) -> Result<T, ApiError> {
    let mut pause = retry.first;
    for _ in 1..retry.tries {
        let failed = match attempt().await {
            Err(ApiError::Failed(f)) if f.again => f,
            done => return done,
        };
        let wait = failed.wait.unwrap_or(pause);
        if wait > LONGEST_WAIT {
            return Err(ApiError::Failed(failed));
        }
        tokio::time::sleep(wait).await;
        pause *= 4;
    }
    attempt().await
}
