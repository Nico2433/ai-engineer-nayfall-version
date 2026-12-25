//! Setup's questions about a local or OpenAI-compatible server.
use super::*;

pub(super) fn ask_local(
    host: &mut dyn Host,
    env: &Env,
    previous_config: Option<&Config>,
    changes: &mut Changes,
) -> LocalModel {
    let previous = previous_config.and_then(|c| c.local.as_ref());
    let start = previous
        .cloned()
        .unwrap_or_default()
        .with_defaults(local_defaults());
    let start_url = start.url.clone().unwrap();
    explain(
        host,
        previous.is_none(),
        &[
            "\nA local model runs free on your own computer, using Ollama (https://ollama.com) or llama.cpp's llama-server",
            "(started with --jinja, for tool calls).",
            "It plays far worse than Claude: expect more mistakes, and slow turns without a graphics card.",
        ],
    );
    host.say("");
    let url = ask_url(
        host,
        &format!("Model server address [{}]: ", redact_url(&start_url)),
        &start_url,
    );
    // A key belongs to its server: a new address never gets the old one, and nothing is sent there unconfirmed.
    let mut api_key: Option<Secret>;
    if keep_option(previous_config, Slot::Local, &url, env).is_some() {
        api_key = ask_key(
            host,
            env,
            "The server's API key",
            previous_config,
            Slot::Local,
            &url,
            true,
            changes,
        )
        .1;
    } else {
        api_key = confirm_env_host(host, previous_config, Slot::Local, &url, env);
        changes.insert(
            Slot::Local,
            if api_key.is_some() {
                Change::Env
            } else {
                Change::Remove
            },
        );
    }
    let installed = loop {
        match host.local_models(&url, api_key.as_ref().map(Secret::expose)) {
            Ok(models) => break models,
            Err(ModelsError::KeyNeeded) => {
                // llama-server started with --api-key (or LLAMA_API_KEY) wants it on every request.
                let choice = ask_secret_host(
                    host,
                    "The server asks for an API key (llama-server's --api-key or LLAMA_API_KEY). Key",
                    None,
                    false,
                );
                api_key = if let KeyChoice::Value(v) = choice {
                    Some(v)
                } else {
                    None
                };
                changes.insert(
                    Slot::Local,
                    api_key.clone().map(Change::Value).unwrap_or(Change::Remove),
                );
            }
            Err(ModelsError::Other(_)) => {
                ask(
                    host,
                    &format!(
                        "Couldn't reach a model server at {}. Start Ollama or llama-server, then press Enter to try again.",
                        redact_url(&url)
                    ),
                    "",
                );
            }
        }
    };
    if !installed.is_empty() {
        host.say("Installed models:");
        for (i, name) in installed.iter().enumerate() {
            host.say(&format!("  {}. {name}", i + 1));
        }
    } else {
        host.say("No models installed yet.");
    }
    let start_model = start.model.clone().unwrap();
    let mut model;
    loop {
        let answer = ask(
            host,
            &format!("Model (number or name) [{start_model}]: "),
            &start_model,
        );
        model = pick(&installed, number(&answer), 1).unwrap_or(answer);
        if installed.contains(&model) || installed.contains(&format!("{model}:latest")) {
            break;
        }
        host.say(&format!("{model} isn't served there. With Ollama, download it with   ollama pull {model}   (llama-server serves the model it was started with)."));
        if ask(host, "Use it anyway (after downloading)? [y/N] ", "n")
            .to_lowercase()
            .starts_with('y')
        {
            break;
        }
    }
    let detected = match host.detect_local_api(&url, api_key.as_ref().map(Secret::expose)) {
        Ok(api) => {
            host.say(&format!("Detected server API: {}.", api.label()));
            api
        }
        Err(problem) => {
            host.say(&problem);
            if url == start_url {
                start.local_api
            } else {
                LocalApi::default()
            }
        }
    };
    host.say("Server API: 1. Messages  2. Chat Completions (Enter keeps the default)");
    let default_api = match detected {
        LocalApi::Messages => "1",
        LocalApi::ChatCompletions => "2",
    };
    let local_api = loop {
        match ask(host, &format!("Server API [{default_api}]: "), default_api).as_str() {
            "1" => break LocalApi::Messages,
            "2" => break LocalApi::ChatCompletions,
            _ => host.say("Choose 1 or 2."),
        }
    };
    explain(
        host,
        previous.is_none(),
        &[
            "\nThe engineer needs at least 32K tokens of context, and 48K or more to remember well. More needs more graphics memory.",
            "Ollama defaults to 4K: raise it in its app (Settings > Context length) or with OLLAMA_CONTEXT_LENGTH.",
            "llama-server takes it with -c (e.g. -c 49152).",
        ],
    );
    let start_context = start.context.unwrap();
    let context = number(&ask(
        host,
        &format!("Context length the server runs the model with [{start_context}]: "),
        &start_context.to_string(),
    ));
    let context = valid_context(host, context, start_context);
    explain(
        host,
        previous.is_none(),
        &[
            "\nThinking lets the model reason before each action. It makes far fewer mistakes, but each action",
            "can take a minute or more. Without it, the engineer acts in seconds but often gets things wrong.",
            "(Some models always think.)",
        ],
    );
    // (The switches are the chosen model's own, not those of the one in use.)
    let own =
        previous_config.and_then(|c| crate::profiles::saved_model(c, Backend::Local, &url, &model));
    let start_think = own
        .as_ref()
        .map_or(local_defaults().think.unwrap(), |p| p.think);
    let think = !ask(
        host,
        &format!(
            "Let the model think? [{}] ",
            if start_think { "Y/n" } else { "y/N" }
        ),
        if start_think { "y" } else { "n" },
    )
    .to_lowercase()
    .starts_with('n');
    if let Some(w) = crate::room::form_warning(context, think) {
        host.say(&format!("\n{w}"));
    }
    explain(
        host,
        previous.is_none_or(|p| p.cheats.is_none()),
        &[
            "\nCheats let the engineer spawn items and run any Lua command in your game, which makes up for a",
            "small model's mistakes. Only your own requests can use them, and the map setting \"Allow cheats\" must be on.",
            "(Who else may talk to the engineer is a map setting too: Settings > Mod settings > Map, in game.)",
        ],
    );
    let cheats = yes_no(
        host,
        "Offer cheats to the model?",
        own.and_then(|p| p.cheats),
    );
    LocalModel {
        local_api,
        url: Some(url),
        model: Some(model),
        api_key,
        context: Some(context),
        think: Some(think),
        cheats: Some(cheats),
        ..Default::default()
    }
}

/// The context for the answer: one below the minimum is said so and the shown one kept.
fn valid_context(host: &mut dyn Host, entered: Option<f64>, fallback: i64) -> i64 {
    let Some(tokens) = entered.filter(|c| c.fract() == 0.0) else {
        return fallback;
    };
    match context_problem(tokens as i64) {
        Some(problem) => {
            host.say(&format!("{problem} Keeping {fallback}."));
            fallback
        }
        None => tokens as i64,
    }
}

pub(super) fn ask_openai(
    host: &mut dyn Host,
    env: &Env,
    previous_config: Option<&Config>,
    changes: &mut Changes,
) -> LocalModel {
    let previous = previous_config.and_then(|c| c.openai.as_ref());
    let start = previous
        .cloned()
        .unwrap_or_default()
        .with_defaults(openai_defaults());
    let start_url = start.url.clone().unwrap();
    explain(
        host,
        previous.is_none(),
        &[
            "\nAny server with OpenAI's Chat Completions API and tool calls: OpenAI, OpenRouter, or your own",
            "(llama.cpp's llama-server with --jinja, vLLM, LM Studio). Its address includes /v1.",
            "With an API key, every response is billed to that key, and automatic turns are limited like with Claude.",
        ],
    );
    host.say("");
    let url = ask_url(
        host,
        &format!("API address [{}]: ", redact_url(&start_url)),
        &start_url,
    );
    // A key belongs to its server: a new address never gets the old one.
    let keep = keep_option(previous_config, Slot::Openai, &url, env).is_some();
    let api_key = ask_key(
        host,
        env,
        if keep {
            "API key"
        } else {
            "API key (Enter for none)"
        },
        previous_config,
        Slot::Openai,
        &url,
        true,
        changes,
    )
    .1;
    let mut offered: Vec<String> =
        match host.openai_models(&url, api_key.as_ref().map(Secret::expose)) {
            Ok(m) => m,
            Err(_) => {
                host.say(&format!(
                    "Couldn't list the models at {}; type the model's name.",
                    redact_url(&url)
                ));
                vec![]
            }
        };
    offered.sort();
    if !offered.is_empty() && offered.len() <= 40 {
        for (i, name) in offered.iter().enumerate() {
            host.say(&format!("  {}. {name}", i + 1));
        }
    } else if !offered.is_empty() {
        host.say(&format!(
            "{} models available; type the name of one.",
            offered.len()
        ));
    }
    let start_model = start.model.clone().unwrap();
    let answer = ask(
        host,
        &format!("Model (number or name) [{start_model}]: "),
        &start_model,
    );
    let model = pick(&offered, number(&answer), 1).unwrap_or(answer);
    let start_context = start.context.unwrap();
    let context = number(&ask(
        host,
        &format!("Context length the model gets, in tokens [{start_context}]: "),
        &start_context.to_string(),
    ));
    let context = valid_context(host, context, start_context);
    let own = previous_config
        .and_then(|c| crate::profiles::saved_model(c, Backend::Openai, &url, &model));
    let think = own
        .as_ref()
        .map_or(openai_defaults().think.unwrap(), |p| p.think);
    explain(
        host,
        previous.is_none_or(|p| p.cheats.is_none()),
        &[
            "\nCheats let the engineer spawn items and run any Lua in your game, only on your own requests, and only",
            "when the map setting \"Allow cheats\" is on too.",
        ],
    );
    if let Some(w) = crate::room::form_warning(context, think) {
        host.say(&format!("\n{w}"));
    }
    let cheats = yes_no(
        host,
        "Offer cheats to the model?",
        own.and_then(|p| p.cheats),
    );
    explain(
        host,
        previous.is_none_or(|p| p.effort.is_none()),
        &[
            "\nSome models take a reasoning effort (OpenAI's reasoning_effort). Leave it at none for servers that don't.",
        ],
    );
    let effort = ask_reasoning(host, "Reasoning effort to ask for", start.effort.as_deref());
    LocalModel {
        url: Some(url),
        model: Some(model),
        api_key,
        context: Some(context),
        think: Some(think),
        cheats: Some(cheats),
        effort,
        ..Default::default()
    }
}
