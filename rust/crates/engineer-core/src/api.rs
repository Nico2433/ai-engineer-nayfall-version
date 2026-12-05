//! What the agent needs from a model backend: one streamed Messages-style request with a final message, cancellable.
//! The backends (Claude, a local server's Messages API, an OpenAI-compatible server through a translation) implement
//! `MessagesApi`; tests substitute a scripted one.
use async_trait::async_trait;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use tokio::sync::Notify;

/// An abort flag a running turn watches (the runner's Stop, a shutdown). Cheap to clone.
#[derive(Clone, Default)]
pub struct Signal(Rc<SignalInner>);

#[derive(Default)]
struct SignalInner {
    aborted: Cell<bool>,
    /// A request of this turn is in line for a slot of a shared inference queue.
    waiting: Cell<bool>,
    notify: Notify,
}

impl Signal {
    pub fn new() -> Signal {
        Signal::default()
    }
    pub fn abort(&self) {
        self.0.aborted.set(true);
        self.0.notify.notify_waiters();
    }
    pub fn aborted(&self) -> bool {
        self.0.aborted.get()
    }
    /// Whether this turn's request is waiting for the model server's slot (set by the inference queue).
    pub fn waiting(&self) -> bool {
        self.0.waiting.get()
    }
    pub fn set_waiting(&self, on: bool) {
        self.0.waiting.set(on);
    }
    /// Resolves once aborted (immediately if it already is).
    pub async fn cancelled(&self) {
        loop {
            let waiting = self.0.notify.notified();
            if self.aborted() {
                return;
            }
            waiting.await;
        }
    }
}

/// Why a request failed. The first kinds are what a server answered or why it couldn't be reached (the agent reports
/// them instead of retrying); `Other` is anything else, which the agent retries a couple of times (a tool call whose
/// arguments weren't valid JSON, say).
#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    Authentication(String),
    PermissionDenied(String),
    RateLimit(String),
    Connection(String),
    NotFound(String),
    /// Any other HTTP status.
    Status(u16, String),
    Other(String),
}

impl ApiError {
    /// An error answered by (or about reaching) the API: `error instanceof Anthropic.APIError`.
    pub fn is_api(&self) -> bool {
        !matches!(self, ApiError::Other(_))
    }

    /// `Anthropic.APIError.generate`: the error class for an HTTP status.
    pub fn from_status(status: u16, message: &str) -> ApiError {
        let m = format!("{status} {message}");
        match status {
            401 => ApiError::Authentication(m),
            403 => ApiError::PermissionDenied(m),
            404 => ApiError::NotFound(m),
            429 => ApiError::RateLimit(m),
            s => ApiError::Status(s, m),
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Authentication(_) => Some(401),
            ApiError::PermissionDenied(_) => Some(403),
            ApiError::NotFound(_) => Some(404),
            ApiError::RateLimit(_) => Some(429),
            ApiError::Status(s, _) => Some(*s),
            _ => None,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Authentication(m)
            | ApiError::PermissionDenied(m)
            | ApiError::RateLimit(m)
            | ApiError::NotFound(m)
            | ApiError::Other(m)
            | ApiError::Status(_, m) => f.write_str(m),
            ApiError::Connection(m) => write!(
                f,
                "Connection error{}",
                if m.is_empty() {
                    String::new()
                } else {
                    format!(": {m}")
                }
            ),
        }
    }
}

impl std::error::Error for ApiError {}

/// A model backend: sends `request` (Anthropic Messages format, as the agent builds it) and returns the final message
/// (`{content: [...], stop_reason, usage, model, ...}`).
#[async_trait(?Send)]
pub trait MessagesApi {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError>;
}
