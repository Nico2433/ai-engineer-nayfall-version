//! Console front end (milestone 2): single instance, settings and credentials, `--setup`, `--check`.
//! The runner, agent and providers arrive in later milestones.
mod cmd;
mod host;
mod session;

use engineer_core::catalog::Profiles;
use engineer_core::config::*;
use engineer_core::instance::{Claim, PORT, claim_instance};
use engineer_core::rcon::{Rcon, RconOptions};
use engineer_core::setup::{Host, run_setup};
use host::ConsoleHost;
use session::Shell;
use std::io::IsTerminal;

fn log(line: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() % 86400)
        .unwrap_or(0);
    println!(
        "[{:02}:{:02}:{:02}] {line}",
        now / 3600,
        now / 60 % 60,
        now % 60
    );
}

fn options() -> ConfigOptions {
    ConfigOptions {
        warn: Some(std::sync::Arc::new(log)),
        ..Default::default()
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
    let setup = args.iter().any(|a| a == "--setup");
    let check_rcon = args.iter().any(|a| a == "--check-rcon");
    let mut host = ConsoleHost::new();
    let _guard = match claim_instance(PORT) {
        Claim::Other => {
            println!(
                "AI Engineer is already running in another window. Use that one, or close it first."
            );
            host.read_line("Press Enter to close.");
            std::process::exit(1);
        }
        Claim::Held(g) => Some(g),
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
            config_path(&opts).display()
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
        config_path(&opts).display()
    ));
    if check_rcon {
        let Some(r) = &config.rcon else { return };
        let mut rcon = Rcon::new(RconOptions::new(&r.host, r.port as u16, &r.password));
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
