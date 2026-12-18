//! The console front end (what `ai-engineer` runs, and what the desktop program runs as `<program> cli <args>`): single instance, settings and credentials, `--setup`, `--check`, the subcommands, and the
//! runner that plays each engineer through the chosen provider.
use crate::host::ConsoleHost;
use crate::session::Shell;
use crate::{cmd, session};
use engineer_core::catalog::Profiles;
use engineer_core::config::*;
use engineer_core::instance::{Claim, PORT};
use engineer_core::rcon::{Rcon, RconOptions};
use engineer_core::setup::{Host, run_setup};
use std::io::IsTerminal;

use crate::events::log;

fn options() -> ConfigOptions {
    ConfigOptions {
        warn: Some(std::sync::Arc::new(log)),
        ..Default::default()
    }
}

/// Runs the console with `args` (the program's arguments after its own name). Ends the process itself for the subcommands
/// and on a fatal error; returns when the run loop ends.
pub async fn run(mut args: Vec<String>) {
    // `run` is the default: connect, pair and play.
    if args == ["run"] {
        args.clear();
    }
    // The updater mode (started by `update apply` / `update rollback` / the window, from the staged or previous copy): waits for
    // that process to end, then puts the new bundle in place. Not a command anyone types.
    if let [mode, pid, bundle, work, rest @ ..] = args.as_slice()
        && mode == "update-switch"
        && let Ok(pid) = pid.parse::<u32>()
    {
        let repair = rest == ["repair"];
        let out = engineer_core::updater::run_switch(bundle.into(), work.into(), pid, repair);
        std::process::exit(if out.is_ok() { 0 } else { 1 });
    }
    if cmd::is_command(&args) {
        let mut secret = |prompt: &str| -> Option<String> {
            if std::io::stdin().is_terminal() {
                rpassword::prompt_password(prompt).ok()
            } else {
                let mut line = String::new();
                std::io::stdin().read_line(&mut line).ok()?;
                Some(line.trim_end_matches(['\r', '\n']).to_string())
            }
        };
        let out = cmd::run(&args, &ConfigOptions::default(), &mut secret).await;
        if out.code == 0 {
            println!("{}", out.text);
        } else {
            eprintln!("{}", out.text);
        }
        std::process::exit(out.code);
    }
    // Coding CLIs (children of this app) end with it: on a panic, Ctrl-C or SIGTERM, and a crash leaves a watchdog to
    // do it. Run directories an earlier app left behind are removed.
    engineer_core::cli::proc::install_panic_hook();
    engineer_core::cli::proc::remove_stale(&std::env::temp_dir());
    tokio::spawn(async {
        #[cfg(unix)]
        {
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = async { match term.as_mut() { Some(t) => { t.recv().await; } None => std::future::pending::<()>().await } } => {}
            }
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
        engineer_core::cli::proc::kill_all();
        std::process::exit(130);
    });
    engineer_core::applog::session_start(&ConfigOptions::default());
    let setup = args.iter().any(|a| a == "--setup");
    let check_rcon = args.iter().any(|a| a == "--check-rcon");
    let mut host = ConsoleHost::new();
    // The token a later `ai-engineer stop` needs to ask this copy to stop (a file only this user can read).
    let stop_token = engineer_core::settings::make_stop_token(&ConfigOptions::default()).ok();
    let _guard = match engineer_core::instance::claim_instance_with(PORT, stop_token) {
        Claim::Other => {
            println!(
                "AI Engineer is already running in another window. Use that one, or close it first."
            );
            host.read_line("Press Enter to close.");
            std::process::exit(1);
        }
        Claim::Held(g) => {
            let asked = g.requested_flag();
            tokio::spawn(async move {
                while !asked.load(std::sync::atomic::Ordering::SeqCst) {
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
                log("Stopped by `ai-engineer stop`.");
                engineer_core::cli::proc::kill_all();
                std::process::exit(0);
            });
            Some(g)
        }
        Claim::Foreign => None,
    };

    let tty = std::io::stdin().is_terminal();
    let opts = options();
    let saved = match load_config(&opts) {
        Ok(c) => c,
        Err(e @ ConfigError::Credential { .. }) => {
            log(&e.to_string());
            if !setup || !tty {
                std::process::exit(1);
            }
            load_config(&ConfigOptions {
                lenient: true,
                ..options()
            })
            .unwrap_or(None)
        }
        Err(e) => {
            log(&e.to_string());
            std::process::exit(1);
        }
    };
    if saved.is_none() && !tty {
        log(&format!(
            "No valid settings in {}. Run the app once in a terminal to set it up.",
            engineer_core::config::config_path_text(&opts)
        ));
        std::process::exit(1);
    }
    let config = match (saved, setup) {
        (Some(c), false) => c,
        (saved, _) => {
            let save = SaveOptions {
                config: opts.clone(),
                ..Default::default()
            };
            let mut config = match run_setup(&mut host, saved.as_ref(), &save) {
                Ok(c) => c,
                Err(e) => {
                    log(&e.to_string());
                    std::process::exit(1);
                }
            };
            // Setup reads leniently: the active backend's key and the RCON password must really be there.
            if let Err(e) = ensure_usable(&mut config, &opts) {
                log(&e.to_string());
                std::process::exit(1);
            }
            config
        }
    };
    let humor = HUMOR_LABELS[config.humor.unwrap_or(DEFAULT_HUMOR).clamp(0, 3) as usize]
        .split(':')
        .next()
        .unwrap_or("");
    let model_label = match (cli_active(&config), config.provider.as_deref()) {
        (Some(c), _) => format!("{} as a coding CLI", c.backend.label()),
        (None, Some("local")) => {
            let l = config.local.clone().unwrap_or_default();
            format!(
                "local model {} ({} tokens of context)",
                l.model.unwrap_or_default(),
                l.context.unwrap_or(0)
            )
        }
        (None, Some("openai")) => {
            let o = config.openai.clone().unwrap_or_default();
            format!(
                "{} at {} ({} tokens of context)",
                o.model.unwrap_or_default(),
                redact_url(&o.url.unwrap_or_default()),
                o.context.unwrap_or(0)
            )
        }
        _ => model_info(&config.model).label.to_string(),
    };
    log(&format!(
        "AI Engineer {} (Rust) · {model_label} · humor: {humor} · settings in {} (edit it, or start with --setup)",
        engineer_core::VERSION,
        engineer_core::config::config_path_text(&opts)
    ));
    if check_rcon {
        let Some(r) = &config.rcon else { return };
        let mut rcon = Rcon::new(RconOptions::new(
            &r.host,
            r.port as u16,
            r.password.expose(),
        ));
        match rcon.connect().await {
            Ok(()) => log(&format!("RCON connected to {}:{}", r.host, r.port)),
            Err(e) => {
                log(&format!("RCON: {e}"));
                std::process::exit(1);
            }
        }
        return;
    }
    // The active profile's backend: Claude, a local server's Messages API, or an OpenAI-compatible server.
    let backend = match Profiles::new(config.clone(), opts.clone()).current() {
        Ok(b) => b,
        Err(e) => {
            log(&e);
            std::process::exit(1);
        }
    };
    if let Some(n) = &backend.notice {
        log(&format!("warning: {n}"));
    }
    let commands = if tty {
        log(
            "Type \"model\" here to list the providers and models you can switch to, \"model <provider> <model>\" to switch.",
        );
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Some(rx)
    } else {
        None
    };
    let shell = Shell::new(config, opts.clone(), backend);
    tokio::task::LocalSet::new()
        .run_until(session::run_forever(shell, opts, commands))
        .await;
}
