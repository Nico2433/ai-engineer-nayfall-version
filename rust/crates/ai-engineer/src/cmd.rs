//! Non-interactive subcommands (console parity): `status`, `model`, `key`, `rcon`, `config`.
//! Each returns an exit code and its output; no secret value is ever printed.
use crate::commands::load_plain;
use engineer_core::catalog::{Picked, Profiles, listing, pick};
use engineer_core::config::*;
use engineer_core::credentials::Slot;
use engineer_core::rcon::Rcon;
use serde_json::json;
use std::collections::HashMap;

pub struct Out {
    pub code: i32,
    pub text: String,
}

pub(crate) fn ok(text: impl Into<String>) -> Out {
    Out {
        code: 0,
        text: text.into(),
    }
}

pub(crate) fn fail(text: impl Into<String>) -> Out {
    Out {
        code: 1,
        text: text.into(),
    }
}

pub const COMMANDS: [&str; 6] = ["status", "model", "key", "rcon", "config", "cli"];

const USAGE_HEAD: &str = "Usage:
  ai-engineer status [--json]
  ai-engineer config path
  ai-engineer model list
  ai-engineer model set <provider> [model]
  ai-engineer key status
  ai-engineer key set <provider>      (the key is read from the terminal without echo, or from stdin)
  ai-engineer key remove <provider>
  ai-engineer rcon check
  ai-engineer cli status              (which coding CLIs are installed and usable: path, version, policy)
Providers for keys: claude, openai, local, rcon.";

fn usage() -> String {
    format!("{USAGE_HEAD}\n{}", crate::appcmd::USAGE)
}

fn slot_of(name: &str) -> Option<Slot> {
    let name = name.to_lowercase();
    if name == "rcon" {
        return Some(Slot::Rcon);
    }
    // (A key is named as its entry in the lists, or by the settings' word for its provider.)
    let row = API_PROVIDERS
        .iter()
        .find(|p| p.name == name || p.id == name);
    row.map(|p| p.slot)
}

fn slot_name(s: Slot) -> &'static str {
    ApiProvider::by_slot(s).map_or("rcon", |p| p.name)
}

/// Settings read without touching any credential.
pub(crate) fn need_config(opts: &ConfigOptions) -> Result<Config, String> {
    load_plain(opts)?.ok_or_else(|| {
        format!(
            "No settings in {}. Run ai-engineer once in a terminal (or with --setup) first.",
            config_path_text(opts)
        )
    })
}

fn key_states(config: &Config) -> Vec<(Slot, &'static str)> {
    [Slot::Anthropic, Slot::Openai, Slot::Local, Slot::Rcon]
        .into_iter()
        .map(|s| {
            let state = match config.credentials.as_ref().and_then(|c| c.get(&s)) {
                Some(b) => match b.source {
                    Source::Saved => "saved",
                    Source::Env => "env",
                    Source::None => "none",
                },
                None => "none",
            };
            (s, state)
        })
        .collect()
}

fn status(opts: &ConfigOptions, json_out: bool, port: u16) -> Out {
    let running = engineer_core::instance::running(port);
    let config = match load_plain(opts) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let path = config_path_text(opts);
    let Some(config) = config else {
        let v = json!({"version": engineer_core::VERSION, "configured": false, "configPath": path, "running": running});
        return ok(if json_out {
            v.to_string()
        } else {
            format!(
                "AI Engineer {} · not configured ({path})",
                engineer_core::VERSION
            )
        });
    };
    let active = engineer_core::profiles::active_name(&config);
    let keys: Vec<(Slot, &str)> = key_states(&config);
    let rcon = config
        .rcon
        .as_ref()
        .map(|r| json!({"host": r.host, "port": r.port}));
    if json_out {
        let mut k = serde_json::Map::new();
        for (s, st) in &keys {
            k.insert(slot_name(*s).into(), json!(st));
        }
        return ok(json!({
            "version": engineer_core::VERSION,
            "configured": true,
            "running": running,
            "configPath": path,
            "provider": config.provider,
            "model": config.model,
            "activeProfile": active,
            // (The model in use's own; null: its default.)
            "effort": engineer_core::catalog::list_profiles(&config, &opts.env())
                .iter()
                .find(|p| p.name() == active)
                .and_then(|p| engineer_core::settings::effort_choice(p).own),
            "humor": config.manner.level(),
            "rcon": rcon,
            "keys": k,
        })
        .to_string());
    }
    let mut lines = vec![
        format!("AI Engineer {}", engineer_core::VERSION),
        format!("Running: {}", if running { "yes" } else { "no" }),
        format!("Settings: {path}"),
        format!("Active model: {active}"),
    ];
    if let Some(r) = &config.rcon {
        lines.push(format!("RCON: {}:{}", r.host, r.port));
    }
    for (s, st) in keys {
        lines.push(format!("Key {}: {st}", slot_name(s)));
    }
    ok(lines.join("\n"))
}

/// What this machine offers, looked at now (the coding CLIs installed, the configured servers' models, what a signed-in OpenCode
/// lists): the same list the game's dropdown and the window show, not only the models saved in the settings.
async fn detected(
    config: &Config,
    opts: &ConfigOptions,
) -> std::rc::Rc<dyn engineer_core::detect::DetectionSource> {
    let catalog = crate::opencode::detection(config.clone(), opts);
    catalog.refresh().await;
    std::rc::Rc::new(catalog)
}

async fn model(args: &[&str], opts: &ConfigOptions) -> Out {
    let config = match need_config(opts) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let found = detected(&config, opts).await;
    let profiles = Profiles::with_detection(config, opts.clone(), found);
    match args.first().copied() {
        Some("list") | None => {
            let list = profiles.choices();
            ok(listing(&list, &profiles.active(), None).join("\n"))
        }
        Some("set") => {
            let name = match pick(&profiles.choices(), &args[1..]) {
                Picked::Name(n) => n,
                Picked::Problem(p) => return fail(p),
                Picked::Models { models, provider } => {
                    let names: Vec<&str> = models.iter().map(|m| m.model.as_str()).collect();
                    return fail(format!("Say which {provider} model: {}.", names.join(", ")));
                }
            };
            let backend = match profiles.prepare_sync(&name) {
                Ok(b) => b,
                Err(e) => return fail(e),
            };
            match profiles.commit_sync(&backend) {
                Ok(()) => ok(format!("Active model: {name}")),
                Err(e) => fail(e),
            }
        }
        _ => fail(usage()),
    }
}

fn key(
    args: &[&str],
    opts: &ConfigOptions,
    read_secret: &mut dyn FnMut(&str) -> Option<String>,
) -> Out {
    let mut config = match need_config(opts) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    match args {
        ["status"] | [] => ok(key_states(&config)
            .into_iter()
            .map(|(s, st)| format!("{}: {st}", slot_name(s)))
            .collect::<Vec<_>>()
            .join("\n")),
        [verb @ ("set" | "remove"), who] => {
            let Some(slot) = slot_of(who) else {
                return fail(format!(
                    "There's no key for \"{who}\". Use claude, openai, local or rcon."
                ));
            };
            let change = if *verb == "set" {
                match read_secret(&format!("{} key: ", slot_name(slot))) {
                    Some(v) if !v.trim().is_empty() => Change::Value(v.trim().into()),
                    _ => return fail("No key was given; nothing changed."),
                }
            } else {
                Change::Remove
            };
            let previous = Some(config.clone());
            let mut changes = HashMap::new();
            changes.insert(slot, change);
            let save = SaveOptions {
                config: opts.clone(),
                previous,
                changes,
                ..Default::default()
            };
            match save_config(&mut config, &save) {
                Ok(()) => ok(format!(
                    "{} key {}.",
                    slot_name(slot),
                    if *verb == "set" { "saved" } else { "removed" }
                )),
                Err(e) => fail(e.to_string()),
            }
        }
        _ => fail(usage()),
    }
}

async fn rcon_check(opts: &ConfigOptions) -> Out {
    // The password is read from its credential only here.
    let mut config = match load_config(&ConfigOptions {
        read_only: true,
        slots: Some(vec![Slot::Rcon]),
        ..opts.clone()
    }) {
        Ok(Some(c)) => c,
        Ok(None) => return fail(format!("No settings in {}.", config_path_text(opts))),
        Err(e) => return fail(e.to_string()),
    };
    if let Err(e) = ensure_usable_slots(&mut config, opts) {
        return fail(e);
    }
    let Some(r) = &config.rcon else {
        return fail("No RCON settings. Run --setup.");
    };
    let mut rcon = match r.options() {
        Ok(options) => Rcon::new(options),
        Err(e) => return fail(e),
    };
    match rcon.connect().await {
        Ok(()) => ok(format!("RCON connected to {}:{}", r.host, r.port)),
        Err(e) => fail(engineer_core::connections::with_port_warning(
            format!("RCON: {e}"),
            r.port,
        )),
    }
}

fn ensure_usable_slots(config: &mut Config, opts: &ConfigOptions) -> Result<(), String> {
    ensure_usable(
        config,
        &ConfigOptions {
            slots: Some(vec![Slot::Rcon]),
            ..opts.clone()
        },
    )
    .map_err(|e| e.to_string())
}

/// Each coding CLI as the app would use it: its path and version, or why it isn't usable. Starts nothing but `--version`.
fn cli_status(path: Option<&str>) -> Out {
    use engineer_core::cli::resolve::{ResolveOptions, resolve_cli};
    let lines: Vec<String> = CLI_KINDS
        .iter()
        .map(|k| {
            let o = ResolveOptions {
                path: path.map(String::from),
                ..Default::default()
            };
            match resolve_cli(*k, &o) {
                Ok(r) => {
                    let notes = if r.warnings.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", r.warnings.join(" "))
                    };
                    format!(
                        "{}: {} {} at {}{notes}",
                        k.as_str(),
                        k.label(),
                        r.version,
                        r.path
                    )
                }
                Err(e) => format!("{}: not usable: {e}", k.as_str()),
            }
        })
        .collect();
    ok(lines.join("\n"))
}

const HELP_FLAGS: [&str; 3] = ["--help", "-h", "help"];
const VERSION_FLAGS: [&str; 2] = ["--version", "-V"];

/// `args` (after the program name) when it names a subcommand, else `None`.
pub fn is_command(args: &[String]) -> bool {
    args.first().is_some_and(|a| {
        HELP_FLAGS.contains(&a.as_str())
            || VERSION_FLAGS.contains(&a.as_str())
            || COMMANDS.contains(&a.as_str())
            || (crate::appcmd::COMMANDS.contains(&a.as_str()) && a != "run")
    })
}

pub async fn run(
    args: &[String],
    opts: &ConfigOptions,
    read_secret: &mut dyn FnMut(&str) -> Option<String>,
) -> Out {
    run_with(args, opts, read_secret, &crate::appcmd::Hooks::default()).await
}

pub async fn run_with(
    args: &[String],
    opts: &ConfigOptions,
    read_secret: &mut dyn FnMut(&str) -> Option<String>,
    hooks: &crate::appcmd::Hooks<'_>,
) -> Out {
    use crate::appcmd as app;
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["status"] => status(opts, false, hooks.port),
        ["status", "--json"] => status(opts, true, hooks.port),
        ["config", "path"] => ok(config_path_text(opts)),
        ["model", rest @ ..] => model(rest, opts).await,
        ["key", rest @ ..] => key(rest, opts, read_secret),
        ["rcon", "check"] => rcon_check(opts).await,
        ["cli", "status"] => cli_status(None),
        ["settings", "game", rest @ ..] => {
            crate::games::console(rest, opts, hooks.port, read_secret)
        }
        ["settings", rest @ ..] => {
            // (A model's levels are what its program says: asked first, as no running app has.)
            if matches!(rest.first(), Some(&"effort" | &"model-effort"))
                && let Ok(config) = need_config(opts)
            {
                let deps = crate::opencode::real_deps(opts.clone());
                let _ = engineer_core::detect::detect(&config, &deps).await;
            }
            app::settings(rest, opts)
        }
        ["autostart", rest @ ..] => app::autostart(rest, opts),
        ["opencode", rest @ ..] => app::opencode(rest, opts),
        ["integrate", rest @ ..] => app::integrate(rest, opts),
        ["update", rest @ ..] => app::update(rest, opts, hooks).await,
        ["logs", rest @ ..] => app::logs(rest, opts),
        ["activity", rest @ ..] => app::activity(rest, opts),
        ["pair", rest @ ..] => app::pair(rest, opts, hooks).await,
        ["unpair", rest @ ..] => app::unpair(rest, opts, hooks).await,
        ["stop"] => app::stop(opts, hooks),
        ["mod", rest @ ..] => app::mod_cmd(rest, hooks),
        [h] if HELP_FLAGS.contains(h) => ok(usage()),
        [v] if VERSION_FLAGS.contains(v) => ok(format!("ai-engineer {}", engineer_core::VERSION)),
        ["version"] => ok(format!("ai-engineer {}", engineer_core::VERSION)),
        _ => fail(usage()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use engineer_core::store::SecretStore;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Mem(Mutex<HashMap<String, String>>);
    impl SecretStore for Mem {
        fn get(&self, n: &str) -> Result<Option<String>, String> {
            Ok(self.0.lock().unwrap().get(n).cloned())
        }
        fn set(&self, n: &str, v: &str) -> Result<(), String> {
            self.0.lock().unwrap().insert(n.into(), v.into());
            Ok(())
        }
        fn delete(&self, n: &str) -> Result<bool, String> {
            Ok(self.0.lock().unwrap().remove(n).is_some())
        }
    }

    struct Fx {
        dir: std::path::PathBuf,
        store: Arc<Mem>,
        opts: ConfigOptions,
    }

    impl Fx {
        fn new(tag: &str, config: Option<&str>) -> Fx {
            let dir = std::env::temp_dir().join(format!("aie-cmd-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            if let Some(c) = config {
                std::fs::write(dir.join("config.json"), c).unwrap();
            }
            let store = Arc::new(Mem::default());
            let opts = ConfigOptions {
                store: Some(store.clone()),
                env: Some(engineer_core::credentials::Env::default()),
                warn: Some(Arc::new(|_| {})),
                data_dir: Some(dir.clone()),
                // (No coding CLI is looked for on the real PATH: the tests are about the saved settings.)
                cli_path: Some(dir.join("no-programs").to_string_lossy().into_owned()),
                ..Default::default()
            };
            Fx { dir, store, opts }
        }
        fn run(&self, args: &[&str], secret: Option<&str>) -> Out {
            let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
            let secret = secret.map(String::from);
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async { run(&args, &self.opts, &mut |_| secret.clone()).await })
        }
    }

    impl Drop for Fx {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn saved_games_are_listed_chosen_added_and_removed_and_no_password_is_shown() {
        let fx = Fx::new("games", Some(CLAUDE));
        let run = |args: &[&str], secret| {
            let mut all = vec!["settings", "game"];
            all.extend_from_slice(args);
            fx.run(&all, secret)
        };
        // (The password goes to the store first, as the app's start moves it.)
        assert_eq!(fx.run(&["key", "set", "rcon"], Some("TEST-rcon")).code, 0);
        assert_eq!(run(&["list"], None).text, "* This PC  127.0.0.1:27015");
        let add = ["add", "Ana", "10.0.0.12", "27015"];
        assert_eq!(run(&add, None).code, 1);
        let added = run(&add, Some("TEST-friend"));
        assert_eq!(added.code, 0, "{}", added.text);
        assert_eq!(run(&["use", "Ana"], None).code, 0);
        let list = run(&[], None).text;
        assert_eq!(list, "  This PC  127.0.0.1:27015\n* Ana  10.0.0.12:27015");
        assert_eq!(run(&["remove", "Ana"], None).code, 1);
        assert_eq!(run(&["rename", "Ana", "Friend"], None).code, 0);
        assert_eq!(run(&["use", "This PC"], None).code, 0);
        assert_eq!(run(&["remove", "Friend"], None).code, 0);
        let kept = fx.store.0.lock().unwrap().clone();
        assert!(!kept.values().any(|v| v == "TEST-friend"), "{}", kept.len());
        assert!(kept.values().any(|v| v == "TEST-rcon"));
        // Factorio's own settings, once taken, are followed when they change.
        let mut found = engineer_core::config::RconSettings {
            host: "127.0.0.1".into(),
            port: 27015,
            password: "TEST-ini".into(),
        };
        crate::games::use_factorio(&fx.opts, &found, false).unwrap();
        assert!(!crate::games::follow_factorio(&fx.opts, &found).unwrap());
        (found.port, found.password) = (30000, "TEST-ini-new".into());
        assert!(crate::games::follow_factorio(&fx.opts, &found).unwrap());
        assert_eq!(run(&[], None).text, "* This PC  127.0.0.1:30000");
        let kept = fx.store.0.lock().unwrap().clone();
        assert!(kept.values().any(|v| v == "TEST-ini-new"));
        assert!(!kept.values().any(|v| v == "TEST-ini"), "{}", kept.len());
    }

    const CLAUDE: &str = r#"{"provider":"anthropic","model":"sonnet","effort":"high","humor":2,"rcon":{"host":"127.0.0.1","port":27015,"password":"TEST-rcon"},"appId":"app"}"#;

    #[test]
    fn config_path_is_the_data_dir_file() {
        let fx = Fx::new("path", None);
        let out = fx.run(&["config", "path"], None);
        assert_eq!(out.code, 0);
        assert_eq!(out.text, fx.dir.join("config.json").display().to_string());
    }

    #[test]
    fn status_without_settings_says_so() {
        let fx = Fx::new("nostatus", None);
        let out = fx.run(&["status", "--json"], None);
        assert_eq!(out.code, 0);
        let v: serde_json::Value = serde_json::from_str(&out.text).unwrap();
        assert_eq!(v["configured"], false);
    }

    #[test]
    fn status_json_has_no_secret_values() {
        let fx = Fx::new("status", Some(CLAUDE));
        let out = fx.run(&["status", "--json"], None);
        assert_eq!(out.code, 0, "{}", out.text);
        assert!(!out.text.contains("TEST-rcon"));
        let v: serde_json::Value = serde_json::from_str(&out.text).unwrap();
        assert_eq!(v["configured"], true);
        assert_eq!(v["rcon"]["port"], 27015);
        assert!(v["keys"].is_object());
    }

    #[test]
    fn key_set_stores_it_without_printing_and_remove_drops_it() {
        let fx = Fx::new("key", Some(CLAUDE));
        let out = fx.run(&["key", "set", "claude"], Some("TEST-sk-sentinel"));
        assert_eq!(out.code, 0, "{}", out.text);
        assert!(!out.text.contains("TEST-sk-sentinel"));
        let stored: Vec<String> = fx.store.0.lock().unwrap().values().cloned().collect();
        assert!(stored.iter().any(|v| v == "TEST-sk-sentinel"));
        let config = std::fs::read_to_string(fx.dir.join("config.json")).unwrap();
        assert!(!config.contains("TEST-sk-sentinel"));
        let status = fx.run(&["key", "status"], None);
        assert!(status.text.contains("claude: saved"), "{}", status.text);
        let out = fx.run(&["key", "remove", "claude"], None);
        assert_eq!(out.code, 0, "{}", out.text);
        assert!(
            !fx.store
                .0
                .lock()
                .unwrap()
                .values()
                .any(|v| v == "TEST-sk-sentinel")
        );
    }

    #[test]
    fn key_set_without_a_key_or_with_an_unknown_provider_fails() {
        let fx = Fx::new("keybad", Some(CLAUDE));
        assert_eq!(fx.run(&["key", "set", "claude"], None).code, 1);
        assert_eq!(fx.run(&["key", "set", "nope"], Some("TEST-x")).code, 1);
    }

    #[test]
    fn each_keys_name_on_the_command_line_is_what_it_was() {
        // (A key is saved for the address it is for, so each server has one.)
        let mut config: serde_json::Value = serde_json::from_str(CLAUDE).unwrap();
        config["openai"] = serde_json::json!({"url": "https://api.openai.com/v1", "model": "m"});
        config["local"] = serde_json::json!({"url": "http://127.0.0.1:8080", "model": "m"});
        let fx = Fx::new("keynames", Some(&config.to_string()));
        for (given, told) in [
            ("claude", "claude"),
            ("Anthropic", "claude"),
            ("openai", "openai"),
            ("local", "local"),
        ] {
            let out = fx.run(&["key", "set", given], Some("sk-ant-TEST-0000000000000000"));
            assert_eq!(out.code, 0, "{}", out.text);
            let status = fx.run(&["key", "status"], None).text;
            assert!(status.contains(&format!("{told}: saved")), "{status}");
        }
        // (The settings' own ids for the list aren't key names.)
        assert_eq!(fx.run(&["key", "set", "nope"], Some("x")).code, 1);
    }

    #[test]
    fn every_provider_has_its_key_name_in_the_usage_and_the_command_takes_it() {
        let named = USAGE_HEAD
            .split("Providers for keys: ")
            .nth(1)
            .expect("the line");
        for row in &API_PROVIDERS {
            assert!(named.contains(row.name), "{}: {named}", row.name);
            assert_eq!(slot_of(row.name), Some(row.slot));
            assert_eq!(slot_name(row.slot), row.name);
        }
    }

    #[test]
    fn model_list_names_the_active_model_and_unknown_choices_fail() {
        let fx = Fx::new("model", Some(CLAUDE));
        let out = fx.run(&["model", "list"], None);
        assert_eq!(out.code, 0, "{}", out.text);
        assert!(out.text.to_lowercase().contains("sonnet"), "{}", out.text);
        assert_eq!(fx.run(&["model", "set", "nope"], None).code, 1);
    }

    #[cfg(unix)]
    #[test]
    fn the_models_listing_includes_what_a_signed_in_opencode_offers_and_marks_the_free_quota_ones()
    {
        use std::os::unix::fs::PermissionsExt;
        let fx = Fx::new("modeldetected", Some(CLAUDE));
        let bin = fx.dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(
            bin.join("opencode"),
            "#!/bin/sh\ncase \"$1\" in --version) echo 'opencode v2.4.3';; models) printf 'opencode/big-pickle\\nopencode/deepseek-v4.1-flash-free\\nopencode-go/glm-5\\n';; auth) echo '[]';; esac\n",
        )
        .unwrap();
        std::fs::set_permissions(bin.join("opencode"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        let mut fx = fx;
        fx.opts.cli_path = Some(bin.to_string_lossy().into_owned());
        let out = fx.run(&["model", "list"], None);
        assert_eq!(out.code, 0, "{}", out.text);
        assert!(
            out.text.contains("glm-5"),
            "the signed-in plan's model is listed: {}",
            out.text
        );
        let free_line = out
            .text
            .lines()
            .find(|l| l.contains("deepseek"))
            .unwrap_or("");
        assert!(free_line.contains("(free quota)"), "{}", out.text);
        let paid_line = out.text.lines().find(|l| l.contains("glm-5")).unwrap_or("");
        assert!(!paid_line.contains("free quota"), "{}", out.text);
        // And it can be chosen from the console too (it is saved as the profile choosing it in game would make).
        let set = fx.run(&["model", "set", "opencode", "glm-5"], None);
        assert_eq!(set.code, 0, "{}", set.text);
    }

    #[test]
    fn model_set_openai_switches_to_the_saved_openai_compatible_model() {
        const OPENAI: &str = r#"{"provider":"openai","model":"sonnet","effort":"high","humor":2,"rcon":{"host":"127.0.0.1","port":27015,"password":"TEST-rcon"},"appId":"app","openai":{"url":"https://api.openai.com/v1","model":"gpt-x","context":64000,"effort":"low"}}"#;
        let fx = Fx::new("modelsetopenai", Some(OPENAI));
        let listed = fx.run(&["model", "list"], None);
        assert!(
            listed.text.contains("OpenAI-compatible API") && listed.text.contains("gpt-x"),
            "{}",
            listed.text
        );
        assert_eq!(
            fx.run(&["key", "set", "openai"], Some("TEST-openai")).code,
            0
        );
        let out = fx.run(&["model", "set", "openai", "gpt-x"], None);
        assert_eq!(out.code, 0, "{}", out.text);
        assert!(out.text.contains("openai"), "{}", out.text);
        // A model the API was never set up with isn't invented.
        assert_eq!(fx.run(&["model", "set", "openai", "nope"], None).code, 1);
    }

    #[test]
    fn model_set_switches_the_saved_profile() {
        let fx = Fx::new("modelset", Some(CLAUDE));
        assert_eq!(fx.run(&["key", "set", "claude"], Some("TEST-sk")).code, 0);
        let out = fx.run(&["model", "set", "claude", "haiku"], None);
        assert_eq!(out.code, 0, "{}", out.text);
        let status: serde_json::Value =
            serde_json::from_str(&fx.run(&["status", "--json"], None).text).unwrap();
        assert!(
            status["model"].as_str().unwrap().contains("haiku"),
            "{status}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn cli_status_lists_each_cli_with_its_version_or_why_it_cant_be_used() {
        use std::os::unix::fs::PermissionsExt;
        let fx = Fx::new("cli", None);
        std::fs::write(
            fx.dir.join("claude"),
            "#!/bin/sh\necho \"2.1.332 (Claude Code)\"\n",
        )
        .unwrap();
        std::fs::set_permissions(
            fx.dir.join("claude"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::fs::write(
            fx.dir.join("codex"),
            "#!/bin/sh\necho \"codex-cli 0.9.0\"\n",
        )
        .unwrap();
        std::fs::set_permissions(fx.dir.join("codex"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        let out = cli_status(Some(&fx.dir.to_string_lossy()));
        assert_eq!(out.code, 0);
        let lines: Vec<&str> = out.text.lines().collect();
        assert!(
            lines[0].starts_with("claude-code: Claude Code 2.1.332 at "),
            "{}",
            out.text
        );
        assert!(
            lines[1].contains("not usable") && lines[1].contains("older"),
            "{}",
            out.text
        );
        assert!(lines[2].contains("isn't installed"), "{}", out.text);
        assert!(is_command(&["cli".to_string(), "status".to_string()]));
    }

    #[test]
    fn unknown_commands_print_usage() {
        let fx = Fx::new("usage", Some(CLAUDE));
        let out = fx.run(&["key", "frobnicate"], None);
        assert_eq!(out.code, 1);
        assert!(out.text.contains("Usage"));
        assert!(!is_command(&["--setup".to_string()]));
        assert!(is_command(&["status".to_string()]));
    }

    #[test]
    fn rcon_check_fails_cleanly_when_nothing_listens() {
        // Port 1 on loopback refuses at once.
        let cfg = CLAUDE.replace("27015", "1");
        let fx = Fx::new("rcon", Some(&cfg));
        fx.store
            .0
            .lock()
            .unwrap()
            .insert("unused".into(), "TEST".into());
        let out = fx.run(&["rcon", "check"], None);
        assert_eq!(out.code, 1);
        assert!(!out.text.contains("TEST-rcon"));
    }

    #[test]
    fn help_and_version_flags_print_and_exit_zero_instead_of_starting_the_app() {
        let fx = Fx::new("flags", None);
        for flag in ["--help", "-h"] {
            assert!(is_command(&[flag.to_string()]), "{flag}");
            let out = fx.run(&[flag], None);
            assert_eq!(out.code, 0, "{flag}");
            assert!(out.text.starts_with("Usage:") && out.text.contains("ai-engineer update"));
        }
        for flag in ["--version", "-V"] {
            assert!(is_command(&[flag.to_string()]), "{flag}");
            let out = fx.run(&[flag], None);
            assert_eq!(out.code, 0, "{flag}");
            assert_eq!(out.text, format!("ai-engineer {}", engineer_core::VERSION));
        }
    }
}
