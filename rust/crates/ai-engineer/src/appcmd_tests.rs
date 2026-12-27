//! Tests of the subcommands in appcmd.rs (settings, autostart, update, logs, activity, pair, stop), through `run_with`.
use crate::appcmd::{Hooks, Pairing, pair_flow, unpair_flow};
use crate::cmd::{Out, run_with};
use async_trait::async_trait;
use engineer_core::applog;
use engineer_core::config::*;
use engineer_core::instance::Claim;
use engineer_core::store::SecretStore;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
    opts: ConfigOptions,
}

impl Fx {
    fn new(tag: &str, config: Option<&str>) -> Fx {
        let dir = std::env::temp_dir().join(format!("aie-appcmd-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(c) = config {
            std::fs::write(dir.join("config.json"), c).unwrap();
        }
        let opts = ConfigOptions {
            store: Some(Arc::new(Mem::default())),
            env: Some(engineer_core::credentials::Env::default()),
            warn: Some(Arc::new(|_| {})),
            data_dir: Some(dir.clone()),
            // Start-with-the-OS files go under here, never the real home.
            os_home: Some(dir.join("home")),
            // (No coding CLI is looked for on the real PATH.)
            cli_path: Some(dir.join("no-programs").to_string_lossy().into_owned()),
            ..Default::default()
        };
        Fx { dir, opts }
    }

    fn run(&self, args: &[&str], hooks: &Hooks<'_>) -> Out {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async { run_with(&args, &self.opts, &mut |_| None, hooks).await })
    }

    fn go(&self, args: &[&str]) -> Out {
        self.run(args, &Hooks::default())
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const CONFIG: &str = r#"{"provider":"local","local":{"url":"http://127.0.0.1:9999","model":"qwen3:4b","context":32768,"think":true},"model":"sonnet","effort":"medium","humor":2,"rcon":{"host":"127.0.0.1","port":27015},"appId":"app"}"#;

#[test]
fn settings_show_and_change_behaviour_and_it_stays_saved() {
    let with_codex = CONFIG.replace(
        "\"appId\"",
        "\"cliProfiles\":[{\"name\":\"codex\",\"backend\":\"codex\"}],\"appId\"",
    );
    let fx = Fx::new("settings", Some(&with_codex));
    let shown = fx.go(&["settings"]);
    assert_eq!(shown.code, 0, "{}", shown.text);
    assert!(
        shown.text.contains("humor: 2")
            && shown.text.contains("codex: cheats off, effort medium")
            && shown.text.contains("local-qwen3-4b: cheats off, think on"),
        "{}",
        shown.text
    );
    assert!(!shown.text.contains("127.0.0.1"));
    assert_eq!(fx.go(&["settings", "humor", "0"]).code, 0);
    assert_eq!(
        fx.go(&["settings", "model-effort", "codex", "high"]).code,
        0
    );
    // (`effort` is the model in use's: a local server's only toggles reasoning.)
    assert_eq!(fx.go(&["settings", "effort", "high"]).code, 1);
    assert_eq!(
        fx.go(&["settings", "cheats", "local-qwen3-4b", "on"]).code,
        0
    );
    assert_eq!(
        fx.go(&["settings", "think", "local-qwen3-4b", "off"]).code,
        0
    );
    let after = fx.go(&["settings", "show"]).text;
    assert!(
        after.contains("humor: 0")
            && after.contains("codex: cheats off, effort high")
            && after.contains("local-qwen3-4b: cheats on, think off"),
        "{after}"
    );
    let disk = std::fs::read_to_string(fx.dir.join("config.json")).unwrap();
    assert!(
        disk.contains("\"humor\": 0") || disk.contains("\"humor\":0"),
        "{disk}"
    );
    // Wrong values are refused and change nothing.
    assert_eq!(fx.go(&["settings", "humor", "9"]).code, 1);
    assert_eq!(fx.go(&["settings", "humor", "lots"]).code, 1);
    assert_eq!(fx.go(&["settings", "effort", "max"]).code, 1);
    assert_eq!(
        fx.go(&["settings", "cheats", "local-qwen3-4b", "maybe"])
            .code,
        1
    );
    let unknown = fx.go(&["settings", "cheats", "nope", "on"]);
    assert!(
        unknown.code == 1 && unknown.text.contains("no model called"),
        "{}",
        unknown.text
    );
    assert!(fx.go(&["settings", "name"]).text.contains("/ai name"));
    assert!(fx.go(&["settings", "humor", "3"]).text.contains("humor: 3"));
}

#[cfg(target_os = "linux")]
#[test]
fn autostart_adds_and_removes_our_own_entry_under_the_test_home() {
    let fx = Fx::new("autostart", Some(CONFIG));
    assert!(fx.go(&["autostart"]).text.contains("off"));
    let on = fx.go(&["autostart", "on"]);
    assert_eq!(on.code, 0, "{}", on.text);
    let entry = fx.dir.join("home/.config/autostart/ai-engineer.desktop");
    assert!(entry.exists());
    assert!(fx.go(&["autostart", "status"]).text.contains("on"));
    assert!(fx.go(&["settings"]).text.contains("start with the OS: on"));
    assert_eq!(fx.go(&["autostart", "off"]).code, 0);
    assert!(!entry.exists());
    assert_eq!(fx.go(&["autostart", "sometimes"]).code, 1);
    // A systemd user service for the app: refused, nothing written.
    let service = fx.dir.join("home/.config/systemd/user/ai-engineer.service");
    std::fs::create_dir_all(service.parent().unwrap()).unwrap();
    std::fs::write(&service, "").unwrap();
    let refused = fx.go(&["autostart", "on"]);
    assert!(
        refused.code == 1 && refused.text.contains("systemd") && !entry.exists(),
        "{}",
        refused.text
    );
}

#[cfg(target_os = "linux")]
#[test]
fn integrate_writes_and_removes_the_launcher_under_the_test_home() {
    let fx = Fx::new("integrate", Some(CONFIG));
    let entry = fx
        .dir
        .join("home/.local/share/applications/ai-engineer.desktop");
    assert_eq!(fx.go(&["integrate", "sideways"]).code, 1);
    // (The test binary has no desktop program next to it: a clear error, nothing written.)
    let on = fx.go(&["integrate"]);
    assert!(on.code == 1 || entry.exists(), "{}", on.text);
    if on.code == 1 {
        assert!(on.text.contains("ai-engineer-desktop") && !entry.exists());
    }
    assert_eq!(fx.go(&["integrate", "--remove"]).code, 0);
    assert!(!entry.exists());
}

#[cfg(unix)]
#[test]
fn opencode_status_login_and_logout_use_the_apps_own_home_never_the_owners() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new("opencode", Some(CONFIG));
    let bin = fx.dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let seen = fx.dir.join("seen");
    let signed = fx.dir.join("signed");
    std::fs::write(
        bin.join("opencode"),
        format!(
            "#!/bin/sh\necho \"$1 $2 HOME=$HOME DB=$OPENCODE_DB\" >> {seen}\ncase \"$1 $2\" in\n  \"auth list\") [ -f {signed} ] && echo '[{{\"name\":\"OpenRouter\",\"connections\":[{{\"id\":\"c\"}}]}}]' || echo '[]';;\n  \"auth login\") touch {signed};;\n  \"auth logout\") rm -f {signed};;\nesac\n",
            seen = seen.display(),
            signed = signed.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(bin.join("opencode"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut opts = fx.opts.clone();
    opts.cli_path = Some(bin.to_string_lossy().into_owned());
    let go = |args: &[&str]| {
        let a: Vec<&str> = args.to_vec();
        crate::appcmd::opencode(&a, &opts)
    };
    assert!(go(&["status"]).text.contains("no provider signed in"));
    let login = go(&["login"]);
    assert_eq!(login.code, 0, "{}", login.text);
    assert!(
        login.text.contains("signed in to OpenRouter"),
        "{}",
        login.text
    );
    let out = go(&["logout"]);
    assert!(out.text.contains("no provider signed in"), "{}", out.text);
    assert_eq!(go(&["sideways"]).code, 1);
    // Every run had OpenCode's own home and database under the test's data folder, not the real home.
    let log = std::fs::read_to_string(&seen).unwrap();
    let own = fx.dir.join("cli/login/opencode");
    assert!(
        log.lines().all(
            |l| l.contains(&format!("HOME={}", own.join("home").display()))
                && l.contains(&format!("DB={}", own.join("opencode.db").display()))
        ),
        "{log}"
    );
    assert!(log.contains("auth login"), "{log}");
    // No opencode on the PATH: said, nothing run.
    let mut none = fx.opts.clone();
    none.cli_path = Some(fx.dir.join("empty").to_string_lossy().into_owned());
    assert!(
        crate::appcmd::opencode(&["status"], &none)
            .text
            .contains("isn't installed")
    );
}

fn release(tag: &str) -> Hooks<'static> {
    Hooks {
        release: Some(Ok(
            json!({"tag_name": tag, "html_url": "https://github.com/Nico2433/ai-engineer-nayfall-version/releases/tag/x"}),
        )),
        ..Hooks::default()
    }
}

#[test]
fn update_check_reads_the_release_and_the_policy_is_kept() {
    let fx = Fx::new("update", None);
    let newer = fx.run(&["update", "check"], &release("v99.0.0"));
    assert!(
        newer.code == 0
            && newer.text.contains("99.0.0 is available")
            && newer.text.contains("https://github.com/"),
        "{}",
        newer.text
    );
    assert!(
        fx.run(&["update"], &release("v0.0.1"))
            .text
            .contains("Up to date")
    );
    let failed = fx.run(
        &["update", "check"],
        &Hooks {
            release: Some(Err("GitHub answered 403.".into())),
            ..Hooks::default()
        },
    );
    assert!(
        failed.code == 1 && failed.text.contains("403"),
        "{}",
        failed.text
    );
    assert!(fx.go(&["update", "policy"]).text.contains("notify"));
    assert_eq!(fx.go(&["update", "policy", "auto"]).code, 0);
    assert!(fx.go(&["update", "policy"]).text.contains("auto"));
    assert_eq!(fx.go(&["update", "policy", "sometimes"]).code, 1);
    // With updates off nothing is looked up (the hook has no release: a lookup would go to the network).
    fx.go(&["update", "policy", "off"]);
    let off = fx.go(&["update", "check"]);
    assert!(
        off.code == 0 && off.text.contains("Updates are off"),
        "{}",
        off.text
    );
}

#[test]
fn logs_and_activity_read_the_log_file() {
    let fx = Fx::new("logs", None);
    assert!(
        fx.go(&["logs", "path"])
            .text
            .ends_with("logs/ai-engineer.log")
            || fx
                .go(&["logs", "path"])
                .text
                .ends_with("logs\\ai-engineer.log")
    );
    assert_eq!(fx.go(&["activity"]).text, "Nothing yet in this run.");
    applog::append(&fx.opts, "before");
    applog::session_start(&fx.opts);
    for i in 1..=30 {
        applog::append(&fx.opts, &format!("line {i}"));
    }
    let tail = fx.go(&["logs", "tail", "3"]).text;
    assert_eq!(tail, "line 28\nline 29\nline 30");
    assert_eq!(fx.go(&["logs"]).text.lines().count(), 32);
    let activity = fx.go(&["activity", "2"]).text;
    assert_eq!(activity, "line 29\nline 30");
    assert_eq!(fx.go(&["activity"]).text.lines().count(), 20);
    assert_eq!(fx.go(&["logs", "tail", "0"]).code, 1);
    assert_eq!(fx.go(&["activity", "x"]).code, 1);
}

#[test]
fn stop_asks_the_running_copy_with_its_token_and_says_so_when_nothing_runs() {
    let fx = Fx::new("stop", None);
    // Nothing running: said plainly, not an error.
    let nothing = fx.run(
        &["stop"],
        &Hooks {
            port: 1,
            ..Hooks::default()
        },
    );
    assert!(
        nothing.code == 0 && nothing.text.contains("isn't running"),
        "{}",
        nothing.text
    );
    let Claim::Held(guard) = engineer_core::settings::claim_app(&fx.opts, 0) else {
        panic!("no claim")
    };
    let hooks = Hooks {
        port: guard.port(),
        ..Hooks::default()
    };
    let status = fx.run(&["status", "--json"], &hooks);
    assert_eq!(
        serde_json::from_str::<Value>(&status.text).unwrap()["running"],
        true
    );
    let stopped = fx.run(&["stop"], &hooks);
    assert!(
        stopped.code == 0 && stopped.text.contains("Asked"),
        "{}",
        stopped.text
    );
    assert!(guard.stop_requested());
    // A copy that left no token for this user can't be asked: told to stop it by hand.
    std::fs::remove_file(engineer_core::settings::stop_token_path(&fx.opts).unwrap()).unwrap();
    let no_token = fx.run(&["stop"], &hooks);
    assert!(
        no_token.code == 1 && no_token.text.contains("stop it yourself"),
        "{}",
        no_token.text
    );
}

struct Game {
    hellos: RefCell<Vec<Value>>,
    paired_codes: RefCell<Vec<String>>,
    polls: Cell<usize>,
    unpairs: Cell<usize>,
    unpair_answer: RefCell<Result<(), String>>,
    /// The code the mod says stands (none: a mod of 0.2.79, which says nothing of it).
    standing: RefCell<Option<String>>,
}

impl Game {
    fn new(hellos: Vec<Value>) -> Game {
        Game {
            hellos: RefCell::new(hellos),
            paired_codes: RefCell::default(),
            polls: Cell::new(0),
            unpairs: Cell::new(0),
            unpair_answer: RefCell::new(Ok(())),
            standing: RefCell::new(None),
        }
    }
}

#[async_trait(?Send)]
impl Pairing for Game {
    async fn hello(&self) -> Result<Value, String> {
        self.polls.set(self.polls.get() + 1);
        let mut h = self.hellos.borrow_mut();
        if h.len() > 1 {
            Ok(h.remove(0))
        } else {
            h.first().cloned().ok_or_else(|| "no answer".to_string())
        }
    }
    async fn pair(&self, code: &str) -> Result<Value, String> {
        self.paired_codes.borrow_mut().push(code.to_string());
        match self.standing.borrow().as_ref() {
            Some(c) => Ok(json!({"waiting": true, "code": c})),
            None => Ok(json!({})),
        }
    }
    async fn unpair(&self) -> Result<(), String> {
        self.unpairs.set(self.unpairs.get() + 1);
        self.unpair_answer.borrow().clone()
    }
}

fn hello(paired: bool) -> Value {
    json!({"protocol": engineer_core::game::PROTOCOL, "paired": paired, "owner": "Alex", "session": "save-1"})
}

#[tokio::test(flavor = "current_thread")]
async fn pairing_says_who_it_is_paired_with_or_the_code_to_type_and_can_wait_for_it() {
    let tick = Duration::from_millis(5);
    let mut next = || "123456".to_string();
    // Already paired: nothing new is issued.
    let g = Game::new(vec![hello(true)]);
    let out = pair_flow(&g, Duration::ZERO, tick, &mut next).await;
    assert!(
        out.code == 0 && out.text == "Paired with Alex (save save-1).",
        "{}",
        out.text
    );
    assert!(g.paired_codes.borrow().is_empty());
    // Not paired: a code is registered and told, without waiting.
    let g = Game::new(vec![hello(false)]);
    let out = pair_flow(&g, Duration::ZERO, tick, &mut next).await;
    assert!(
        out.code == 0 && out.text.contains("/ai-pair 123456"),
        "{}",
        out.text
    );
    assert_eq!(*g.paired_codes.borrow(), ["123456"]);
    // Waiting: pairs when the owner types it.
    let g = Game::new(vec![hello(false), hello(false), hello(false), hello(true)]);
    let out = pair_flow(&g, Duration::from_secs(5), tick, &mut next).await;
    assert!(
        out.code == 0 && out.text.starts_with("Paired with Alex"),
        "{}",
        out.text
    );
    // Waiting, never paired: says the code again, exit 1.
    let g = Game::new(vec![hello(false)]);
    let out = pair_flow(&g, Duration::from_millis(60), tick, &mut next).await;
    assert!(
        out.code == 1 && out.text.contains("Still not paired") && out.text.contains("123456"),
        "{}",
        out.text
    );
    // A mod of another protocol, and a game that doesn't answer.
    let g = Game::new(vec![
        json!({"protocol": engineer_core::game::PROTOCOL - 1, "paired": false}),
    ]);
    let out = pair_flow(&g, Duration::ZERO, tick, &mut next).await;
    assert!(
        out.code == 1 && out.text.contains("Update the mod"),
        "{}",
        out.text
    );
    assert!(g.paired_codes.borrow().is_empty());
    let out = pair_flow(&Game::new(vec![]), Duration::ZERO, tick, &mut next).await;
    assert!(
        out.code == 1 && out.text.contains("didn't answer"),
        "{}",
        out.text
    );
}

#[tokio::test(flavor = "current_thread")]
async fn the_terminal_shows_the_code_that_stands() {
    let tick = Duration::from_millis(5);
    let mut next = || "123456".to_string();
    let g = Game::new(vec![hello(false)]);
    *g.standing.borrow_mut() = Some("654321".into());
    let out = pair_flow(&g, Duration::ZERO, tick, &mut next).await;
    assert!(
        out.code == 0 && out.text.contains("/ai-pair 654321"),
        "{}",
        out.text
    );
}

#[test]
fn the_pair_command_takes_a_wait_in_seconds_and_nothing_else() {
    let fx = Fx::new("pairargs", Some(CONFIG));
    assert_eq!(fx.go(&["pair", "--wait", "soon"]).code, 1);
    assert_eq!(fx.go(&["pair", "--wait", "99999"]).code, 1);
    assert_eq!(fx.go(&["pair", "now"]).code, 1);
    let g = Game::new(vec![hello(true)]);
    let out = fx.run(
        &["pair"],
        &Hooks {
            pairing: Some(&g),
            ..Hooks::default()
        },
    );
    assert!(
        out.code == 0 && out.text.contains("Paired with Alex"),
        "{}",
        out.text
    );
    assert!(fx.go(&["version"]).text.starts_with("ai-engineer "));
}

#[test]
fn mod_commands_install_report_and_write_the_zip_in_a_temp_mods_folder() {
    let fx = Fx::new("mod", None);
    let mods = fx.dir.join("mods");
    let hooks = Hooks {
        mods: Some(mods.clone()),
        ..Hooks::default()
    };
    let missing = fx.run(&["mod", "install"], &hooks);
    assert!(
        missing.code == 1 && missing.text.contains("No Factorio mods folder"),
        "{}",
        missing.text
    );
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("ai-engineer-nayfall_0.0.1.zip"), b"old").unwrap();
    let before = fx.run(&["mod", "status"], &hooks);
    assert!(
        before.code == 0
            && before.text.contains("0.0.1")
            && before.text.contains("protocol mismatch"),
        "{}",
        before.text
    );
    let done = fx.run(&["mod", "install"], &hooks);
    let v = engineer_core::VERSION;
    assert!(
        done.code == 0
            && done.text.contains("Restart Factorio to load it")
            && done.text.contains(&format!("ai-engineer-nayfall_{v}.zip"))
            && done.text.contains("Removed"),
        "{}",
        done.text
    );
    let after = fx.run(&["mod", "status"], &hooks);
    assert!(
        after.code == 0 && !after.text.contains("protocol mismatch") && after.text.contains(v),
        "{}",
        after.text
    );
    // Default subcommand is status; the zip goes where asked.
    assert_eq!(fx.run(&["mod"], &hooks).text, after.text);
    let out = fx.dir.join("friends.zip");
    let zip = fx.run(&["mod", "zip", out.to_str().unwrap()], &hooks);
    assert!(
        zip.code == 0 && zip.text.contains("friends.zip"),
        "{}",
        zip.text
    );
    assert_eq!(
        std::fs::read(&out).unwrap(),
        engineer_core::modinstall::MOD_ZIP
    );
    assert_eq!(fx.run(&["mod", "bogus"], &hooks).code, 1);
}

#[tokio::test(flavor = "current_thread")]
async fn unpair_lets_a_paired_app_go_and_says_so_when_there_is_nothing_to_let_go() {
    // Paired: the one op is sent, and the answer names who was let go.
    let g = Game::new(vec![hello(true)]);
    let out = unpair_flow(&g).await;
    assert!(
        out.code == 0 && out.text.contains("Let go of Alex") && g.unpairs.get() == 1,
        "{}",
        out.text
    );
    // Not paired: nothing is sent.
    let g = Game::new(vec![hello(false)]);
    let out = unpair_flow(&g).await;
    assert!(
        out.code == 0 && out.text.contains("isn't paired") && g.unpairs.get() == 0,
        "{}",
        out.text
    );
    // A mod without the op (older than 0.2.79) or any other refusal: exit 1 with the game's words.
    let g = Game::new(vec![hello(true)]);
    *g.unpair_answer.borrow_mut() = Err("older than 0.2.79".into());
    let out = unpair_flow(&g).await;
    assert!(
        out.code == 1 && out.text.contains("older than 0.2.79"),
        "{}",
        out.text
    );
    // Another protocol, and a game that doesn't answer, never reach the op.
    let g = Game::new(vec![
        json!({"protocol": engineer_core::game::PROTOCOL - 1, "paired": true}),
    ]);
    assert_eq!(unpair_flow(&g).await.code, 1);
    assert_eq!(g.unpairs.get(), 0);
    assert_eq!(unpair_flow(&Game::new(vec![])).await.code, 1);
}

#[test]
fn the_unpair_command_takes_no_arguments_and_goes_through_the_game_hook() {
    let fx = Fx::new("unpairargs", Some(CONFIG));
    assert_eq!(fx.go(&["unpair", "now"]).code, 1);
    let g = Game::new(vec![hello(true)]);
    let out = fx.run(
        &["unpair"],
        &Hooks {
            pairing: Some(&g),
            ..Hooks::default()
        },
    );
    assert!(out.code == 0 && g.unpairs.get() == 1, "{}", out.text);
}

#[test]
fn settings_game_warns_of_the_players_port_and_says_when_a_turn_was_cut() {
    let line = engineer_core::connections::port_warning(34197).unwrap();
    let fx = Fx::new("games", Some(CONFIG));
    let claim = engineer_core::instance::claim_instance_with(0, None);
    let Claim::Held(guard) = claim else {
        panic!("{claim:?}")
    };
    let hooks = Hooks {
        port: guard.port(),
        ..Default::default()
    };
    let run = |args: &[&str], secret: &str| {
        let args: Vec<String> = ["settings", "game"]
            .iter()
            .chain(args)
            .map(|s| s.to_string())
            .collect();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let out = rt.block_on(run_with(
            &args,
            &fx.opts,
            &mut |_| Some(secret.into()),
            &hooks,
        ));
        assert!(!out.text.contains("TEST-pw"), "{}", out.text);
        out
    };
    // (The private file isn't allowed from the console: the harness's store takes the password.)
    let added = run(&["add", "Late", "127.0.0.1", "34197"], "TEST-pw");
    assert_eq!(added.code, 0, "{}", added.text);
    assert!(added.text.ends_with(&line), "{}", added.text);
    let marker = crate::games::turn_marker(&fx.opts);
    crate::games::mark_turn(marker.as_deref(), true);
    let cut = "The turn under way was stopped.";
    // Choosing the one in use moves nothing.
    assert!(!run(&["use", "This PC"], "").text.contains(cut));
    let moved = run(&["use", "Late"], "").text;
    assert!(moved.ends_with(cut), "{moved}");
    crate::games::mark_turn(marker.as_deref(), false);
    assert!(!run(&["use", "This PC"], "").text.contains(cut));
    run(&["use", "Late"], "");
    let check = fx.run(&["rcon", "check"], &hooks);
    assert!(
        check.code == 1 && check.text.ends_with(&line),
        "{}",
        check.text
    );
}
