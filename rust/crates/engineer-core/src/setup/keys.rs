//! Setup's questions about keys.
use super::*;

pub type Changes = HashMap<Slot, Change>;

#[derive(Clone, Debug, PartialEq)]
pub enum KeyChoice {
    Keep,
    Remove,
    Value(Secret),
}

#[derive(Debug, PartialEq)]
pub struct KeepOption {
    /// None when the saved one stays as it is; `Env` when it's the slot's variable already authorized for this
    /// endpoint (never copied into storage); `Value` for a plaintext one still to be stored.
    pub change: Option<Change>,
    pub value: Option<Secret>,
    pub label: String,
}

/// The slot's variable may be used for `endpoint` without asking: bound to it in setup, or the default endpoint unbound.
pub(super) fn env_authorized(previous: Option<&Config>, slot: Slot, endpoint: &str) -> bool {
    let binding = previous
        .and_then(|p| p.credentials.as_ref())
        .and_then(|c| c.get(&slot));
    let Some(b) = binding else {
        return endpoint == default_endpoint(slot);
    };
    if b.endpoint != endpoint || b.source == Source::None {
        return false;
    }
    b.source == Source::Env || b.env_allowed == Some(true) || endpoint == default_endpoint(slot)
}

/// What Enter keeps for a slot's credential at `endpoint`, or None when there's nothing to keep. A removed key stays
/// removed, and Enter never carries a key (saved or from a variable) over to another address.
pub fn keep_option(
    previous: Option<&Config>,
    slot: Slot,
    endpoint: &str,
    env: &Env,
) -> Option<KeepOption> {
    let same = previous.is_some_and(|p| endpoint_of(p, slot).as_deref() == Some(endpoint));
    let binding = previous
        .and_then(|p| p.credentials.as_ref())
        .and_then(|c| c.get(&slot));
    let value = previous.and_then(|p| secret_of(p, slot));
    let from_env = env
        .get(slot.env_var())
        .filter(|v| !v.is_empty())
        .map(Secret::from);
    let bound = binding.filter(|b| b.endpoint == endpoint);
    if same && bound.is_some_and(|b| b.source == Source::None) {
        return None;
    }
    if same && bound.is_some_and(|b| b.source == Source::Saved) {
        let label = if value.is_some() {
            "the saved one"
        } else {
            "the saved one, which can't be read right now"
        };
        return Some(KeepOption {
            change: None,
            value,
            label: label.into(),
        });
    }
    if env_authorized(previous, slot, endpoint)
        && let Some(e) = &from_env
        && (value.is_none() || value.as_ref() == Some(e))
    {
        return Some(KeepOption {
            change: Some(Change::Env),
            value: Some(e.clone()),
            label: format!("using {}", slot.env_var()),
        });
    }
    if same && let Some(v) = value {
        return Some(KeepOption {
            change: Some(Change::Value(v.clone())),
            value: Some(v),
            label: "the saved one".into(),
        });
    }
    None
}

/// Asks before a slot's variable is first used for an endpoint it isn't authorized for.
pub fn confirm_env(
    previous: Option<&Config>,
    slot: Slot,
    endpoint: &str,
    env: &Env,
    confirm: &mut dyn FnMut(&str) -> bool,
) -> Option<Secret> {
    let from_env = env.get(slot.env_var()).filter(|v| !v.is_empty())?;
    if env_authorized(previous, slot, endpoint) {
        return None;
    }
    confirm(&format!(
        "{} is set. Send it as the key for {}?",
        slot.env_var(),
        redact_url(endpoint)
    ))
    .then(|| Secret::from(from_env))
}

pub(super) fn confirm_env_host(
    host: &mut dyn Host,
    previous: Option<&Config>,
    slot: Slot,
    endpoint: &str,
    env: &Env,
) -> Option<Secret> {
    confirm_env(previous, slot, endpoint, env, &mut |q| {
        yes_no(host, q, Some(false))
    })
}

/// Asks for a server address until it has no credentials or query in it.
pub(super) fn ask_url(host: &mut dyn Host, question: &str, fallback: &str) -> String {
    loop {
        let url = trim_url(&ask(host, question, fallback));
        match url_problem(&url) {
            None => return url,
            Some(problem) => host.say(&format!("That address can't be used: {problem}.")),
        }
    }
}

/// Asks for a credential without ever showing it: Enter keeps `keep` (when there's one), "-" removes it (when
/// `removable`), anything else replaces it. With nothing to keep, Enter means none.
pub fn ask_secret(
    question: &str,
    keep: Option<&str>,
    removable: bool,
    answer: &mut dyn FnMut(&str) -> String,
) -> KeyChoice {
    let hint = match keep {
        Some(k) => format!(
            " [Enter keeps {k}{}]",
            if removable { ", - removes it" } else { "" }
        ),
        None => String::new(),
    };
    let typed = answer(&format!("{question}{hint}: ")).trim().to_string();
    if typed.is_empty() {
        return if keep.is_some() {
            KeyChoice::Keep
        } else {
            KeyChoice::Remove
        };
    }
    if typed == "-" && removable {
        return KeyChoice::Remove;
    }
    KeyChoice::Value(Secret::new(typed))
}

pub(super) fn ask_secret_host(
    host: &mut dyn Host,
    question: &str,
    keep: Option<&str>,
    removable: bool,
) -> KeyChoice {
    ask_secret(question, keep, removable, &mut |q| {
        host.read_secret(q).trim().to_string()
    })
}

/// Asks for a slot's credential and records the decision in `changes`; the second value is the one to use this run.
#[allow(clippy::too_many_arguments)]
pub(super) fn ask_key(
    host: &mut dyn Host,
    env: &Env,
    question: &str,
    previous: Option<&Config>,
    slot: Slot,
    endpoint: &str,
    removable: bool,
    changes: &mut Changes,
) -> (KeyChoice, Option<Secret>) {
    let offer = keep_option(previous, slot, endpoint, env);
    if offer.is_none()
        && let Some(confirmed) = confirm_env_host(host, previous, slot, endpoint, env)
    {
        changes.insert(slot, Change::Env);
        return (KeyChoice::Keep, Some(confirmed));
    }
    let choice = ask_secret_host(
        host,
        question,
        offer.as_ref().map(|o| o.label.as_str()),
        removable,
    );
    match &choice {
        KeyChoice::Keep => {
            match offer.as_ref().and_then(|o| o.change.clone()) {
                Some(c) => changes.insert(slot, c),
                None => changes.remove(&slot),
            };
            (choice, offer.and_then(|o| o.value))
        }
        KeyChoice::Remove => {
            changes.insert(slot, Change::Remove);
            (choice, None)
        }
        KeyChoice::Value(v) => {
            changes.insert(slot, Change::Value(v.clone()));
            let now = Some(v.clone());
            (choice, now)
        }
    }
}

pub(super) fn ask_api_key(
    host: &mut dyn Host,
    env: &Env,
    previous: Option<&Config>,
    changes: &mut Changes,
) -> Secret {
    let first = keep_option(previous, Slot::Anthropic, ANTHROPIC_ENDPOINT, env).is_none();
    explain(
        host,
        first,
        &[
            "\nYour engineer uses Claude through your own Anthropic API key (usage is billed to your account).",
            "Create one at https://console.anthropic.com/settings/keys",
            "Tip: make it in a workspace with a spend limit, just for this app.\n",
        ],
    );
    let shape = regex::Regex::new(r"^sk-ant-[A-Za-z0-9_-]{20,}$").unwrap();
    loop {
        // The saved key was checked when it was entered, so keeping it needs no request.
        let (choice, now) = ask_key(
            host,
            env,
            "Anthropic API key",
            previous,
            Slot::Anthropic,
            ANTHROPIC_ENDPOINT,
            false,
            changes,
        );
        match choice {
            KeyChoice::Keep => return now.unwrap_or_default(),
            KeyChoice::Remove => {
                changes.remove(&Slot::Anthropic);
                continue;
            }
            KeyChoice::Value(key) => {
                if !shape.is_match(key.expose()) {
                    host.say(
                        "That doesn't look like an Anthropic API key (they start with sk-ant-).",
                    );
                    changes.remove(&Slot::Anthropic);
                    continue;
                }
                match host.check_anthropic_key(key.expose()) {
                    Ok(()) => return key,
                    Err(KeyCheck::Rejected) => {
                        host.say("Anthropic rejected that key. Check it and try again.")
                    }
                    Err(KeyCheck::Other(e)) => {
                        host.say(&format!("Couldn't check the key ({e}). Try again."))
                    }
                }
            }
        }
    }
}
