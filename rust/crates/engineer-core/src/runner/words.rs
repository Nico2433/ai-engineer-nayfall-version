//! What the game's chat is told when a model didn't answer: the only place that words it.
use crate::agent::AgentError;
use crate::cli::driver::{CHAT_FAILURE, login_hint};
use crate::config::CliKind;
use crate::failure::{FailureKind, Front};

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
