//! A model ready to use: what the catalog builds, the queue of a local server gates and the runner plays.
use crate::api::MessagesApi;
use crate::cli::driver::CliHandle;
use crate::config::AgentConfig;
use std::rc::Rc;

/// How a model's requests are written: with Anthropic's extensions, or plain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Claude,
    Plain,
}

impl Format {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Format::Claude => "claude",
            Format::Plain => "plain",
        }
    }
}

/// A backend ready to use: its client and the agent's settings for it.
#[derive(Clone)]
pub struct Backend {
    pub name: String,
    pub label: String,
    pub family: Format,
    pub api: Rc<dyn MessagesApi>,
    pub settings: AgentConfig,
    pub cli: Option<Rc<dyn CliHandle>>,
    /// Something the owner should be told when this backend is activated.
    pub notice: Option<String>,
    /// The key the profile was prepared with (for the commit).
    pub key: Option<String>,
}

impl std::fmt::Debug for Backend {
    // Never prints the key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Backend({} {:?})", self.name, self.family)
    }
}
