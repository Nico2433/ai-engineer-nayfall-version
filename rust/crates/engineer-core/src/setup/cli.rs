//! Setup's questions about the model, the provider and a coding CLI.
use super::*;

pub(super) fn ask_model(host: &mut dyn Host, previous: Option<&str>) -> String {
    let keys = MODEL_KEYS;
    let current = previous.unwrap_or(DEFAULT_MODEL);
    let start = keys
        .iter()
        .position(|k| *k == current)
        .map(|i| i + 1)
        .unwrap_or(0)
        .to_string();
    host.say("\nWhich Claude model should play? Everything the engineer does is paid for with your API key.");
    for (i, m) in MODEL_INFO.iter().enumerate() {
        host.say(&format!("  {}. {}", i + 1, m.label));
    }
    let answer = ask(
        host,
        &format!("Choose 1-{} [{start}]: ", keys.len()),
        &start,
    );
    pick(&keys, number(&answer), 1)
        .map(String::from)
        .or_else(|| previous.map(String::from))
        .unwrap_or(DEFAULT_MODEL.into())
}

pub(super) fn ask_effort(host: &mut dyn Host, previous: Option<&str>) -> String {
    let levels = EFFORTS;
    let current = previous.filter(|p| !p.is_empty());
    let start = levels
        .iter()
        .position(|l| Some(*l) == Some(current.unwrap_or("medium")))
        .map(|i| i + 1)
        .unwrap_or(0)
        .to_string();
    host.say("\nHow hard should Claude think before acting?");
    explain(
        host,
        current.is_none(),
        &["More effort makes fewer mistakes but each action costs more and takes longer."],
    );
    host.say("  1. Low  2. Medium (recommended)  3. High");
    let answer = ask(host, &format!("Choose 1-3 [{start}]: "), &start);
    pick(&levels, number(&answer), 1)
        .map(String::from)
        .or_else(|| current.map(String::from))
        .unwrap_or("medium".into())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Provider {
    Api(&'static str),
    Cli(CliKind),
}

pub(super) fn ask_provider(host: &mut dyn Host, previous: Option<&Config>) -> Provider {
    host.say("\nWho should play your engineer?");
    for line in [
        "  1. Claude, through your Anthropic API key (recommended)",
        "  2. A local model on this computer, through Ollama or llama.cpp's llama-server (free, much less capable)",
        "  3. Any OpenAI-compatible API (OpenAI, OpenRouter, llama.cpp, vLLM, LM Studio...)",
    ] {
        host.say(line);
    }
    // The coding CLIs follow, from 4 on.
    for (i, kind) in CLI_KINDS.iter().enumerate() {
        let uses = match kind {
            CliKind::ClaudeCode => "; it uses your subscription",
            CliKind::Codex | CliKind::OpenCode => "",
        };
        host.say(&format!(
            "  {}. {}, on your own login (no API key{uses})",
            4 + i,
            kind.label()
        ));
    }
    let cli = previous.and_then(cli_active);
    let fallback = match (cli, previous.and_then(|p| p.provider.as_deref())) {
        (Some(c), _) => (4 + CLI_KINDS.iter().position(|k| *k == c.backend).unwrap()).to_string(),
        (None, Some("local")) => "2".into(),
        (None, Some("openai")) => "3".into(),
        _ => "1".into(),
    };
    let last = 3 + CLI_KINDS.len();
    let choice = ask(host, &format!("Choose 1-{last} [{fallback}]: "), &fallback);
    match choice.as_str() {
        "2" => Provider::Api("local"),
        "3" => Provider::Api("openai"),
        _ => match pick(&CLI_KINDS, number(&choice), 4) {
            Some(k) => Provider::Cli(k),
            None => Provider::Api("anthropic"),
        },
    }
}

/// Machine-wide settings a CLI reads whatever its home is (the machine administrator's policy).
pub fn managed_settings(kind: CliKind, exists: &dyn Fn(&str) -> bool) -> Vec<String> {
    let program_data = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
    let join = |dir: &str| format!("{program_data}\\{dir}");
    let candidates: Vec<String> = match kind {
        CliKind::ClaudeCode => vec![
            "/etc/claude-code/managed-settings.json".into(),
            "/etc/claude-code/managed-settings.d".into(),
            "/etc/claude-code/managed-mcp.json".into(),
            "/etc/claude-code".into(),
            "/Library/Application Support/ClaudeCode".into(),
            join("ClaudeCode"),
            "C:\\Program Files\\ClaudeCode".into(),
        ],
        CliKind::Codex => vec!["/etc/codex".into(), join("codex")],
        CliKind::OpenCode => vec![
            "/etc/opencode".into(),
            "/Library/Application Support/opencode".into(),
            join("opencode"),
        ],
    };
    candidates.into_iter().filter(|p| exists(p)).collect()
}

pub(super) struct CliChoice {
    pub(super) profiles: Vec<CliProfile>,
    pub(super) active: CliProfile,
}

/// A coding CLI as the engineer: its model is optional (OpenCode needs one, provider/model). Reuses the profile set up
/// before for the same CLI and model, else adds one named after the CLI.
pub(super) fn ask_cli(host: &mut dyn Host, kind: CliKind, previous: Option<&Config>) -> CliChoice {
    let before: Vec<CliProfile> = previous
        .and_then(|p| p.cli_profiles.clone())
        .unwrap_or_default();
    let active_cli = previous
        .and_then(cli_active)
        .filter(|c| c.backend == kind)
        .cloned();
    let current = active_cli.or_else(|| before.iter().find(|p| p.backend == kind).cloned());
    let intro = if kind == CliKind::OpenCode {
        "\nOpenCode plays the engineer; it needs no account (its free models, or a local server, work without one).".to_string()
    } else {
        format!(
            "\n{} plays the engineer on your own login: log in with `{}` first if you haven't.",
            kind.label(),
            kind.command()
        )
    };
    explain(
        host,
        current.is_none(),
        &[
            &intro,
            "The app serves the game's tools to it over a local connection that only exists while the app runs, and leaves it",
            "no shell, files or web. Its usage counts against your subscription or account, like any other use of it.",
        ],
    );
    let command = kind.command();
    let found = host.which(command);
    match &found {
        None => host.say(&format!(
            "({command} isn't installed or isn't on the PATH yet: install it before starting.)"
        )),
        Some(path) => {
            for line in host.cli_found(kind, path) {
                host.say(&line);
            }
        }
    }
    let mut model: Option<String> = None;
    let mut opencode_local: Option<OpencodeLocal> = None;
    let cli_check = |model: Option<&str>, local: Option<&OpencodeLocal>| {
        let mut v = json!({"name": "x", "backend": kind.as_str()});
        if let Some(m) = model {
            v["model"] = json!(m);
        }
        if let Some(l) = local {
            v["opencodeLocal"] = json!({ "url": l.url });
        }
        check_cli_profile(&v).is_ok()
    };
    if kind == CliKind::OpenCode {
        host.say("\nWhich model should OpenCode use?");
        host.say("  1. One of OpenCode's free models (no account or login)");
        host.say("  2. A model on a local OpenAI-compatible server (llama-server, Ollama, LM Studio, vLLM)");
        host.say("  3. A provider you sign in to (opencode auth login). The API keys you saved in your own OpenCode are used as they are; a sign-in account (OAuth) needs one sign-in for the app.");
        let cur_model = current.as_ref().and_then(|c| c.model.clone());
        let start = if current.as_ref().is_some_and(|c| c.opencode_local.is_some()) {
            "2"
        } else if cur_model
            .as_ref()
            .is_some_and(|m| !m.starts_with("opencode/"))
        {
            "3"
        } else {
            "1"
        };
        let choice = ask(host, &format!("Choose 1-3 [{start}]: "), start);
        if choice == "2" {
            let url_start = current
                .as_ref()
                .and_then(|c| c.opencode_local.as_ref())
                .map(|l| l.url.clone())
                .unwrap_or("http://127.0.0.1:8080/v1".into());
            let url = ask_url(
                host,
                &format!(
                    "Server address, including /v1 [{}]: ",
                    redact_url(&url_start)
                ),
                &url_start,
            );
            let local_model = cur_model
                .as_ref()
                .filter(|m| m.starts_with("local/"))
                .map(|m| m[6..].to_string());
            let id = ask(
                host,
                &format!(
                    "Model name the server serves{}: ",
                    local_model
                        .as_ref()
                        .map(|m| format!(" [{m}]"))
                        .unwrap_or_default()
                ),
                &local_model.clone().unwrap_or_default(),
            );
            let m = format!("local/{id}");
            let l = OpencodeLocal {
                url: trim_url(&url),
            };
            if cli_check(Some(&m), Some(&l)) {
                host.say("(If the server wants a key, it's the key you gave for the local model at the same address.)");
                model = Some(m);
                opencode_local = Some(l);
            } else {
                host.say("That model name or address can't be used; run --setup again.");
            }
        } else {
            if choice == "3"
                && let Some(path) = &found
                && !host.opencode_signed_in(path)
            {
                host.say(
                    "OpenCode isn't signed in; only the models that need no login are listed.",
                );
            }
            let models = found
                .as_ref()
                .map(|p| host.opencode_models(p))
                .unwrap_or_default();
            let everything = models.clone();
            let free: Vec<String> = if choice == "3" {
                models
            } else {
                models
                    .into_iter()
                    .filter(|m| m.starts_with("opencode/"))
                    .collect()
            };
            if free.is_empty() {
                host.say("(Couldn't list OpenCode's models: type one as provider/model.)");
            }
            let fallback = match &cur_model {
                Some(m) if !m.starts_with("local/") => m.clone(),
                _ => free.first().cloned().unwrap_or_default(),
            };
            for (i, m) in free.iter().enumerate() {
                host.say(&format!("  {}. {m}", i + 1));
            }
            loop {
                let answer = ask(
                    host,
                    &format!(
                        "Model (number or name){}: ",
                        if fallback.is_empty() {
                            String::new()
                        } else {
                            format!(" [{fallback}]")
                        }
                    ),
                    &fallback,
                );
                let chosen = pick(&free, number(&answer), 1).unwrap_or(answer);
                // What OpenCode is given is the exact provider/model: a name without a provider is looked up in its list.
                let chosen = match crate::opencode_model::resolve(&chosen, &everything) {
                    Ok(id) => {
                        if id != chosen.trim() {
                            host.say(&format!("(OpenCode's model {chosen} is {id}.)"));
                        }
                        id
                    }
                    Err(why) => {
                        host.say(&why);
                        continue;
                    }
                };
                if !chosen.is_empty() && cli_check(Some(&chosen), None) {
                    model = Some(chosen);
                    break;
                }
                host.say("That isn't a model name (provider/model, no spaces).");
            }
        }
    } else {
        loop {
            let start = current
                .as_ref()
                .and_then(|c| c.model.clone())
                .unwrap_or_default();
            let answer = ask(
                host,
                &format!(
                    "Model (Enter for {}'s own default){}: ",
                    kind.label(),
                    if start.is_empty() {
                        String::new()
                    } else {
                        format!(" [{start}]")
                    }
                ),
                &start,
            );
            model = (!answer.is_empty()).then_some(answer);
            if model.is_none() || cli_check(model.as_deref(), None) {
                break;
            }
            host.say("That isn't a model name (no spaces).");
        }
    }
    // Administrator policy files for the CLI can't be turned off: it isn't used unless the owner accepts them.
    let managed = managed_settings(kind, &|p| host.exists(p));
    let allow_managed = if managed.is_empty() {
        false
    } else {
        let q = format!(
            "{} reads machine-wide settings ({}) that the app can't turn off and that may add tools or instructions to the engineer. Use it anyway?",
            kind.label(),
            managed.join(", ")
        );
        yes_no(
            host,
            &q,
            Some(
                current
                    .as_ref()
                    .is_some_and(|c| c.allow_managed_policy == Some(true)),
            ),
        )
    };
    let cheats = ask_cheats(
        host,
        current.as_ref().is_none_or(|c| c.cheats.is_none()),
        current.as_ref().and_then(|c| c.cheats),
        &[
            "(run_lua is arbitrary Lua: leave cheats off for a coding CLI unless you really want it.)",
        ],
    );
    let effort_question = if kind == CliKind::OpenCode {
        "Effort (OpenCode takes it as a model variant, provider/model#effort, which only some models have; none otherwise)".to_string()
    } else {
        format!(
            "{}'s own reasoning effort; none: the one in the app's settings",
            kind.label()
        )
    };
    let effort = ask_reasoning(
        host,
        &effort_question,
        current.as_ref().and_then(|c| c.effort.as_deref()),
    );
    let same = before.iter().find(|p| {
        p.backend == kind
            && p.model == model
            && p.opencode_local.as_ref().map(|l| &l.url) == opencode_local.as_ref().map(|l| &l.url)
            && (p.allow_managed_policy == Some(true)) == allow_managed
            && (p.cheats == Some(true)) == cheats
            && p.effort == effort
    });
    let mut taken: HashSet<String> = before.iter().map(|p| p.name.clone()).collect();
    taken.extend(
        previous
            .and_then(|p| p.profiles.as_ref())
            .into_iter()
            .flatten()
            .map(|p| p.name.clone()),
    );
    let active = match same {
        Some(s) => s.clone(),
        None => {
            let mut name = kind.as_str().to_string();
            let mut i = 2;
            while taken.contains(&name) {
                name = format!("{}-{i}", kind.as_str());
                i += 1;
            }
            CliProfile {
                name,
                backend: kind,
                model,
                allow_managed_policy: allow_managed.then_some(true),
                cheats: cheats.then_some(true),
                effort,
                opencode_local,
            }
        }
    };
    let profiles = if same.is_some() {
        before
    } else {
        let mut v = before;
        v.push(active.clone());
        v
    };
    CliChoice { profiles, active }
}
