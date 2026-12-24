//! What the agent needs from a model backend: one streamed Messages-style request with a final message, cancellable.
//! The backends (Claude, a local server's Messages API, an OpenAI-compatible server through a translation) implement
//! `MessagesApi`; tests substitute a scripted one.
use crate::failure::{FailureKind, classify};
use async_trait::async_trait;
use reqwest::header::HeaderMap;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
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

/// Why a request failed.
#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// What a server answered, or why it couldn't be reached: reported.
    Failed(Failure),
    /// Anything else, which the agent retries a couple of times (a tool call whose arguments weren't valid JSON, say).
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub kind: FailureKind,
    pub status: Option<u16>,
    /// The server's own words, for the log.
    pub message: String,
    /// Whether the same request may well be answered in a moment.
    pub again: bool,
    /// How long the server asks to wait first.
    pub wait: Option<Duration>,
}

impl ApiError {
    /// An error of the server: its status (None: inside a reply that had begun), its body and headers.
    pub fn answered(status: Option<u16>, body: &str, headers: Option<&HeaderMap>) -> ApiError {
        let json: Value = crate::wire::parse(body).unwrap_or(Value::Null);
        let e = &json["error"];
        let message = e["message"]
            .as_str()
            .or(e.as_str())
            .map(String::from)
            .unwrap_or_else(|| crate::wire::slice(body, 0, Some(300)));
        let codes: Vec<&str> = [
            &e["type"],
            &e["code"],
            &e["error_type"],
            &e["details"]["error_code"],
            &e["metadata"]["error_type"],
            &e["metadata"]["limit_source"],
        ]
        .iter()
        .filter_map(|c| c.as_str())
        .collect();
        // (OpenRouter gives the status of a failure inside a reply as its code.)
        let status = status.or_else(|| u16::try_from(e["code"].as_u64()?).ok());
        let kind = classify(status, &codes, &message);
        let header = |name: &str| headers?.get(name)?.to_str().ok();
        ApiError::Failed(Failure {
            kind,
            status,
            message: match status {
                Some(s) => format!("{s} {message}"),
                None => message,
            },
            again: matches!(kind, FailureKind::Limit | FailureKind::Unreachable)
                && header("x-should-retry") != Some("false"),
            wait: header("retry-after")
                .and_then(|w| w.trim().parse::<f64>().ok())
                .and_then(|s| Duration::try_from_secs_f64(s).ok()),
        })
    }

    /// The request got no answer. (One that waited for its whole time isn't sent again: a slow model would be asked for hours.)
    pub fn unreachable(e: reqwest::Error) -> ApiError {
        let again = e.is_connect() || !e.is_timeout();
        ApiError::lost(&e.without_url().to_string(), again)
    }

    /// A reply that broke off: what it had said is dropped.
    pub fn cut_off(why: &str) -> ApiError {
        ApiError::lost(why, false)
    }

    fn lost(why: &str, again: bool) -> ApiError {
        ApiError::Failed(Failure {
            kind: FailureKind::Unreachable,
            status: None,
            message: format!("Connection error: {why}"),
            again,
            wait: None,
        })
    }

    pub fn kind(&self) -> FailureKind {
        match self {
            ApiError::Failed(f) => f.kind,
            ApiError::Other(_) => FailureKind::Other,
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Failed(f) => f.status,
            ApiError::Other(_) => None,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Failed(Failure { message, .. }) | ApiError::Other(message) => {
                f.write_str(message)
            }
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
