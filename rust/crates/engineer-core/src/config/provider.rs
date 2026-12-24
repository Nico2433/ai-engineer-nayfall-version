//! The API providers, one row each: what every surface says of them. How a request is made to one is the backends' own.
use super::{Backend, ProviderKind};
use crate::credentials::Slot;

pub struct ApiProvider {
    pub kind: ProviderKind,
    /// `provider` in config.json.
    pub id: &'static str,
    /// Its entry in the model lists, and its key's name on the command line.
    pub name: &'static str,
    pub slot: Slot,
    /// The heading its models are listed under.
    pub label: &'static str,
    /// What its key is called in a sentence ("The … key was saved.").
    pub short: &'static str,
    /// Its line in the console setup's menu.
    pub menu: &'static str,
    /// Why it is greyed while none of its models can be chosen; None: it isn't listed then.
    pub missing: Option<&'static str>,
}

/// In the order of the console setup's menu.
pub const API_PROVIDERS: [ApiProvider; 3] = [
    ApiProvider {
        kind: ProviderKind::Anthropic,
        id: "anthropic",
        name: "claude",
        slot: Slot::Anthropic,
        label: "Claude API",
        short: "Claude",
        menu: "Claude, through your Anthropic API key (recommended)",
        missing: Some("needs an API key"),
    },
    ApiProvider {
        kind: ProviderKind::Local,
        id: "local",
        name: "local",
        slot: Slot::Local,
        label: "Local server",
        short: "local server",
        menu: "A local model on this computer, through Ollama or llama.cpp's llama-server (free, much less capable)",
        missing: None,
    },
    ApiProvider {
        kind: ProviderKind::Openai,
        id: "openai",
        name: "openai",
        slot: Slot::Openai,
        label: "OpenAI-compatible API",
        short: "OpenAI-compatible",
        menu: "Any OpenAI-compatible API (OpenAI, OpenRouter, llama.cpp, vLLM, LM Studio...)",
        missing: Some("set it up below"),
    },
];

impl ApiProvider {
    /// The row `provider` names in the settings.
    pub fn by_id(id: &str) -> Option<&'static ApiProvider> {
        API_PROVIDERS.iter().find(|p| p.id == id)
    }

    /// The row whose key is in `slot` (None: the game's password).
    pub fn by_slot(slot: Slot) -> Option<&'static ApiProvider> {
        API_PROVIDERS.iter().find(|p| p.slot == slot)
    }

    pub fn of_server(backend: Backend) -> &'static ApiProvider {
        match backend {
            Backend::Local => &API_PROVIDERS[1],
            Backend::Openai => &API_PROVIDERS[2],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_row_is_found_by_what_names_it() {
        for row in &API_PROVIDERS {
            // Nothing a surface shows of it is missing, and no two are named alike.
            assert!(!row.menu.is_empty() && !row.label.is_empty() && !row.short.is_empty());
            let named = |p: &&ApiProvider| p.name == row.name || p.id == row.id;
            assert_eq!(API_PROVIDERS.iter().filter(named).count(), 1, "{}", row.id);
            assert_eq!(ProviderKind::of(Some(row.id)), row.kind);
            assert_eq!(row.kind.slot(), row.slot);
            assert_eq!(ApiProvider::by_slot(row.slot).map(|p| p.id), Some(row.id));
            if let Some(backend) = row.kind.server() {
                assert_eq!(ApiProvider::of_server(backend).id, row.id);
            }
        }
    }
}
