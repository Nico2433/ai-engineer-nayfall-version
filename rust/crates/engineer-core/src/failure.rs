//! Why a model didn't answer, for every provider: the kinds a player can act on, how an answer or a coding CLI's words are read as
//! one, and the only place that words them for the game's chat.
use crate::agent::AgentError;
use crate::cli::driver::{CHAT_FAILURE, login_hint};
use crate::config::CliKind;
use regex::Regex;
use std::sync::OnceLock;

/// What went wrong, as far as a player can do something about it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FailureKind {
    /// Too many requests, or a plan's allowance used up: it comes back by itself.
    Limit,
    /// OpenCode's free models: signing in to a provider is the way out.
    FreeLimit,
    /// The money or the spending limit of the account.
    Credit,
    /// The key or the login.
    Key,
    /// No such model (for this account).
    Model,
    /// The conversation doesn't fit the model.
    TooLong,
    /// The provider won't answer this request.
    Refused,
    /// No connection, or a service in trouble.
    Unreachable,
    #[default]
    Other,
}

impl FailureKind {
    /// Whether the same request may be answered later, with nothing said by anyone.
    pub fn passes(self) -> bool {
        !matches!(
            self,
            FailureKind::TooLong | FailureKind::Refused | FailureKind::Other
        )
    }
}

macro_rules! text {
    ($name:ident, $re:literal) => {
        fn $name(text: &str) -> bool {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| Regex::new(concat!("(?i)", $re)).unwrap())
                .is_match(text)
        }
    };
}

// The providers' own words, for the answers without a code: Anthropic, OpenAI, llama.cpp, vLLM and the like (OpenCode keeps a longer
// list, packages/ai/src/provider-error.ts), Claude Code (code.claude.com/docs/en/errors) and Codex (codex-rs/protocol/src/error.rs).
text!(
    says_too_long,
    r"(prompt|input) is too long|prompt too long|context[ _](length|window|size)|maximum (context|prompt) length|context limit|too many tokens|reduce the length of the messages"
);
text!(
    says_credit,
    r"credit balance|insufficient[ _-]?(quota|balance|credits?|funds)|quota exceeded|exceeded your current quota|spend(ing)? limit|budget limit|specified api usage limits"
);
text!(
    says_limit,
    r"(hit|reached) your .{0,30}limit|usage limit|rate[ _-]?limit|too many requests|temporarily limiting requests"
);
text!(
    says_key,
    r"log ?in\b|logged in|\bauth|credential|unauthori[sz]ed|api key"
);
text!(
    says_model,
    r"model\b.{0,60}(not found|does not exist|doesn't exist|not available|not supported)|unknown model|issue with the selected model"
);
text!(
    says_unreachable,
    r"overloaded|at capacity|connection|disconnected|timed? ?out|unavailable|unable to connect|network"
);

/// The kind of a failure from what was answered: the HTTP status, the provider's own codes (`type`, `code`...) and its message.
pub fn classify(status: Option<u16>, codes: &[&str], message: &str) -> FailureKind {
    use FailureKind::*;
    // (A coding CLI gives the status inside its text.)
    static STATUS: OnceLock<Regex> = OnceLock::new();
    let status = status.or_else(|| {
        STATUS
            .get_or_init(|| {
                Regex::new(r"(?i)(?:last status:|unexpected status|api error:) (\d{3})\b").unwrap()
            })
            .captures(message)?[1]
            .parse()
            .ok()
    });
    let code = |any: &[&str]| codes.iter().any(|c| any.contains(c));
    let ends = |tail: &str| codes.iter().any(|c| c.ends_with(tail));
    // (The words only count where the status leaves the question open.)
    let open = status.is_none_or(|s| matches!(s, 400 | 402 | 403 | 422 | 429));
    let throttled = status == Some(429);
    if code(&[
        "context_length_exceeded",
        "exceed_context_size_error",
        "request_too_large",
    ]) || status == Some(413)
        || (!throttled
            && (open || status == Some(500))
            && !says_limit(message)
            && says_too_long(message))
    {
        TooLong
    } else if code(&[
        "content_policy_violation",
        "content_filter",
        "refusal",
        "cyber_policy",
    ]) {
        Refused
    } else if status == Some(402)
        || code(&[
            "billing_error",
            "insufficient_quota",
            "credit_balance_exhausted",
            "enforced_spend_limit_reached",
            "organization_usage_limit_exceeded",
            "payment_required",
            "openrouter_guardrail_budget",
            "openrouter_workspace_budget",
            "openrouter_key_limit",
        ])
        || ends("spend_limit_exceeded")
        || (open && says_credit(message))
    {
        Credit
    } else if throttled
        || code(&["rate_limit_error", "rate_limit_exceeded"])
        || (open && says_limit(message))
    {
        Limit
    } else if status == Some(404)
        || code(&["not_found_error", "model_not_found"])
        // (OpenAI: a model that takes tool calls only through its other API.)
        || (open && message.contains("/v1/responses"))
    {
        Model
    } else if matches!(status, Some(401 | 403))
        || code(&[
            "authentication_error",
            "permission_error",
            "invalid_api_key",
        ])
        || (open && says_key(message) && !says_model(message))
    {
        Key
    } else if open && says_model(message) {
        Model
    } else if status.is_some_and(|s| s >= 500 || matches!(s, 408 | 409))
        || code(&["overloaded_error", "api_error", "server_error"])
        || (status.is_none() && says_unreachable(message))
    {
        Unreachable
    } else {
        Other
    }
}

/// Which program the player has in front of them: where its keys and models are changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    Console,
    Window,
}

static FRONT: OnceLock<Front> = OnceLock::new();

impl Front {
    /// Said once, by the program that starts (the console says nothing).
    pub fn set(self) {
        let _ = FRONT.set(self);
    }

    pub fn current() -> Front {
        FRONT.get().copied().unwrap_or(Front::Console)
    }

    /// "Set its key ...": where the settings are.
    pub fn settings(self) -> &'static str {
        match self {
            Front::Console => "with --setup",
            Front::Window => "in Model & keys",
        }
    }

    /// Where the game's address and password are.
    pub fn game_settings(self) -> &'static str {
        match self {
            Front::Console => self.settings(),
            Front::Window => "in Settings, under Game connection",
        }
    }

    /// The same as an instruction of its own.
    fn open_settings(self) -> &'static str {
        match self {
            Front::Console => "Restart the AI Engineer app with --setup",
            Front::Window => "Open Model & keys in the AI Engineer app",
        }
    }
}

/// What to tell the owner when a request fails. `server`: the address of a model that isn't Claude.
pub fn friendly(
    error: &AgentError,
    server: Option<&str>,
    model: Option<&str>,
    front: Front,
) -> String {
    use FailureKind::*;
    let settings = front.open_settings();
    // (A coding CLI's own words stay in the app's log: other players read the game's chat.)
    let cli = match error {
        AgentError::Cli(e) => e.cli,
        _ => None,
    };
    let status = match error {
        AgentError::Api(e) => e.status(),
        _ => None,
    };
    let who = match (cli, server) {
        (Some(c), _) => c.label().to_string(),
        (None, Some(s)) => format!("The model server at {s}"),
        (None, None) => "Anthropic".into(),
    };
    match error.kind() {
        Limit if cli.is_some() => format!(
            "{who}'s usage limit is reached (the app's log has its own words). Another model works meanwhile: /ai model."
        ),
        Limit => format!("{who} is limiting how much I may ask for now."),
        FreeLimit => format!(
            "OpenCode's free quota is used up. Sign in to a provider for OpenCode ({}), or use it with your local server.",
            match front {
                Front::Console => "`ai-engineer opencode login`",
                Front::Window => "Model & keys in the AI Engineer app",
            }
        ),
        Credit => format!(
            "{who} says the account's credit or spending limit is used up. Add credit or raise the limit there, or give me another model: /ai model."
        ),
        Key => match cli {
            Some(CliKind::OpenCode) => {
                format!("OpenCode isn't signed in to its provider. {settings} and sign in.")
            }
            Some(c) => format!(
                "{who} isn't signed in. Run `{}` in a terminal and sign in.",
                login_hint(c)
            ),
            None if status == Some(403) => format!(
                "{who} doesn't let my key use this model. {settings} and give me another key or model."
            ),
            None => format!("{who} rejected my API key. {settings} and enter the right one."),
        },
        Model => {
            let mine = model.map_or("My model".into(), |m| format!("My model {m}"));
            let another = format!("{settings} and choose another, or pick one here: /ai model.");
            match server {
                _ if cli.is_some() => format!(
                    "{who} doesn't have my model for this account. Choose another: /ai model."
                ),
                _ if error.to_string().contains("/v1/responses") => format!(
                    "{mine} takes tool calls only through OpenAI's Responses API, which I don't speak. {another}"
                ),
                Some(s) => format!(
                    "{mine} wasn't found at {s}: retired or misspelled (with Ollama, maybe not downloaded). {another}"
                ),
                None => format!("{mine} isn't there for this account. {another}"),
            }
        }
        TooLong => "Our conversation is too long for my model, even shortened. Start a new one (/ai clear; my memory and goals stay), or give me a model with more context: /ai model.".into(),
        Refused => "My model's provider won't answer that request. Ask me in other words.".into(),
        Unreachable => match (cli, status, server) {
            (Some(_), ..) => format!(
                "{who} isn't getting an answer from its model. If it keeps happening, check its provider (the app's log says more)."
            ),
            (_, Some(s), _) => format!("{who} is in trouble (error {s})."),
            (_, _, Some(s)) => format!(
                "I can't reach my AI model at {s}. Check that its server (llama-server, Ollama...) is running there."
            ),
            _ => "I can't reach my AI model. Check this computer's internet connection.".into(),
        },
        Other => match error {
            AgentError::Cli(_) => CHAT_FAILURE.into(),
            AgentError::Api(_) => "My model answered with something I can't use. Ask me again; the app's log has the details.".into(),
            AgentError::Other(_) => "Something went wrong in the app, so I stopped. Its log says what (a full disk does this).".into(),
        },
    }
}
