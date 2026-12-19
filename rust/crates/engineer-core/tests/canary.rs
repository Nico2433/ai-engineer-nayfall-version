//! No secret in any `Debug` output, any message or the app log: a canary value is used as every credential, every config and
//! options type is formatted with `{:?}` and `{:#?}`, a save and a load run against fakes (the credential store failing, so
//! the private credentials.json holds it too), and everything that is printed or written is searched for the canary.
mod common;
use common::*;
use engineer_core::applog;
use engineer_core::cli::backends::LocalServer;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Resolved, Slot};
use engineer_core::rcon::RconOptions;
use engineer_core::secret::Secret;
use engineer_core::setup::{Changes, KeepOption, KeyChoice, confirm_env, keep_option};
use std::sync::Arc;

const CANARY: &str = "CANARY-5f0c1d9e-do-not-print";

fn canary_config() -> Config {
    let block = |url: &str| LocalModel {
        url: Some(url.into()),
        model: Some("m".into()),
        api_key: Some(CANARY.into()),
        ..Default::default()
    };
    Config {
        provider: Some("local".into()),
        api_key: CANARY.into(),
        local: Some(block("http://localhost:8080")),
        openai: Some(block("https://api.example.com/v1")),
        rcon: Some(RconSettings {
            host: "127.0.0.1".into(),
            port: 27015,
            password: CANARY.into(),
        }),
        app_id: "app-canary".into(),
        ..Default::default()
    }
}

#[test]
fn no_config_or_options_type_prints_a_credential_with_debug() {
    let config = canary_config();
    let env = Env::default().with(Slot::Anthropic.env_var(), CANARY);
    let resolved = Resolved {
        value: Some(CANARY.into()),
        ..Default::default()
    };
    let found = Found {
        value: Some(CANARY.into()),
        missing: None,
    };
    let keep = KeepOption {
        change: Some(Change::Value(CANARY.into())),
        value: Some(CANARY.into()),
        label: "the saved one".into(),
    };
    let mut changes: Changes = Changes::new();
    changes.insert(Slot::Local, Change::Value(CANARY.into()));
    let shown = [
        format!("{config:?}{config:#?}"),
        format!("{:?}{:#?}", config.rcon, config.local),
        format!("{:?}", RconOptions::new("h", 1, CANARY)),
        format!(
            "{:?}",
            LocalServer {
                url: "u".into(),
                key: Some(CANARY.into()),
                ..Default::default()
            }
        ),
        format!("{env:?}{env:#?}"),
        format!("{resolved:?}{found:?}"),
        format!("{keep:?}{changes:?}{:?}", KeyChoice::Value(CANARY.into())),
        format!("{}", Secret::new(CANARY)),
    ];
    for text in shown {
        assert!(
            !text.contains(CANARY),
            "a credential reached a Debug/Display output: {text}"
        );
    }
    // The values themselves are still there for the code that asks for them.
    assert_eq!(config.api_key.expose(), CANARY);
    assert_eq!(
        confirm_env(
            None,
            Slot::Anthropic,
            "https://other.example.com",
            &env,
            &mut |_| true
        )
        .unwrap()
        .expose(),
        CANARY
    );
    let _ = keep_option(Some(&config), Slot::Local, "http://localhost:8080", &env);
}

#[test]
fn a_saved_and_loaded_configuration_and_the_log_never_hold_the_credential_outside_its_private_files()
 {
    let fx = Fx::new();
    // The OS store is down: the credential goes to the private credentials.json (with consent).
    *fx.store.fail.lock().unwrap() = Some("no keyring here".into());
    let mut config = canary_config();
    config.provider = Some("openai".into());
    let mut changes = Changes::new();
    changes.insert(Slot::Anthropic, Change::Value(CANARY.into()));
    changes.insert(Slot::Rcon, Change::Value(CANARY.into()));
    changes.insert(Slot::Openai, Change::Value(CANARY.into()));
    let options = SaveOptions {
        config: fx.opts(),
        changes,
        allow_fallback: Some(Arc::new(|_| true)),
        ..Default::default()
    };
    save_config(&mut config, &options).unwrap();
    let loaded = load_config(&fx.opts()).unwrap().unwrap();

    // What the app prints or logs while it runs: errors, the loaded settings, the log lines a caller might pass along.
    let opts = fx.opts();
    applog::session_start(&opts);
    applog::append(&opts, &format!("config: {loaded:?}"));
    applog::append(&opts, &format!("rcon: {:?}", loaded.rcon));
    applog::append(
        &opts,
        &format!("request failed: Authorization: Bearer {CANARY}"),
    );
    applog::append(&opts, &format!("x-api-key sk-ant-api03-{CANARY}"));
    for w in fx.warning_list() {
        assert!(!w.contains(CANARY), "a warning holds the credential: {w}");
    }

    // Every file of the data folder: only the credential file may hold it, and it is owner-only.
    let mut files = vec![];
    let mut stack = vec![fx.dir.path().to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                files.push(p);
            }
        }
    }
    assert!(!files.is_empty());
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        if name == "credentials.json" {
            #[cfg(unix)]
            assert_eq!(mode(&file), 0o600, "credentials.json must be owner-only");
        } else {
            assert!(
                !text.contains(CANARY),
                "{name} holds the credential: {text}"
            );
        }
        #[cfg(unix)]
        if name == "ai-engineer.log" {
            assert_eq!(mode(&file), 0o600, "the log must be owner-only");
        }
    }
    assert!(!applog::tail(&opts, 100).join("\n").contains(CANARY));
    assert!(fx.creds_file().exists(), "the fallback file was used");
}
