//! Console setup through a scripted `Host` (port of setup.test.ts' RCON test, plus the whole question flow the TS suite
//! only covers indirectly).
mod common;
use common::*;
use engineer_core::config::*;
use engineer_core::credentials::Slot;
use engineer_core::secret::Secret;
use engineer_core::setup::*;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Script {
    answers: VecDeque<String>,
    questions: Vec<String>,
    /// Questions asked through the hidden reader (keys, the RCON password): never through `read_line`.
    secret_questions: Vec<String>,
    said: Vec<String>,
    ini: Option<PathBuf>,
    models: VecDeque<Result<Vec<String>, ()>>, // Err = key needed
    keys_seen: Vec<Option<String>>,
    key_check: Option<Result<(), ()>>,
    factorio_running: u32,
}

struct Scripted(Arc<Mutex<Script>>);

impl Host for Scripted {
    fn read_line(&mut self, q: &str) -> String {
        let mut s = self.0.lock().unwrap();
        s.questions.push(q.to_string());
        // A script that runs out of answers must not turn into an endless loop of empty Enters (memory!).
        assert!(
            s.questions.len() < 200,
            "setup asked more than 200 questions: the scripted answers are misaligned; last: {q}"
        );
        s.answers.pop_front().unwrap_or_default()
    }
    fn read_secret(&mut self, q: &str) -> String {
        let mut s = self.0.lock().unwrap();
        s.secret_questions.push(q.to_string());
        assert!(s.secret_questions.len() < 200, "asked over and over: {q}");
        s.answers.pop_front().unwrap_or_default()
    }
    fn say(&mut self, line: &str) {
        self.0.lock().unwrap().said.push(line.to_string());
    }
    fn which(&self, _: &str) -> Option<String> {
        None
    }
    fn factorio_config_path(&self) -> Option<PathBuf> {
        self.0.lock().unwrap().ini.clone()
    }
    fn factorio_running(&self) -> bool {
        let mut s = self.0.lock().unwrap();
        if s.factorio_running > 0 {
            s.factorio_running -= 1;
            return true;
        }
        false
    }
    fn exists(&self, _: &str) -> bool {
        false
    }
    fn check_anthropic_key(&self, _: &str) -> Result<(), KeyCheck> {
        match self.0.lock().unwrap().key_check.take() {
            Some(Err(())) => Err(KeyCheck::Rejected),
            _ => Ok(()),
        }
    }
    fn local_models(&self, _: &str, key: Option<&str>) -> Result<Vec<String>, ModelsError> {
        let mut s = self.0.lock().unwrap();
        s.keys_seen.push(key.map(String::from));
        match s.models.pop_front() {
            Some(Ok(m)) => Ok(m),
            Some(Err(())) => Err(ModelsError::KeyNeeded),
            None => Ok(vec!["qwen3:4b".into(), "llama3".into()]),
        }
    }
    fn openai_models(&self, _: &str, _: Option<&str>) -> Result<Vec<String>, String> {
        Ok(vec!["gpt-b".into(), "gpt-a".into()])
    }
}

fn host(answers: &[&str]) -> (Scripted, Arc<Mutex<Script>>) {
    let s = Arc::new(Mutex::new(Script {
        answers: answers.iter().map(|a| a.to_string()).collect(),
        ..Default::default()
    }));
    (Scripted(s.clone()), s)
}

fn save_options(fx: &Fx) -> SaveOptions<'static> {
    SaveOptions {
        config: fx.opts(),
        ..Default::default()
    }
}

const KEY: &str = concat!("sk", "-ant-api03-abcdefghijklmnopqrstuvwxyz");

#[test]
fn rcon_settings_are_added_to_factorios_config_ini_without_touching_other_lines() {
    let ini = "[path]\r\nread-data=__PATH__executable__/../../data\r\n\r\n[other]\r\n; local-rcon-socket=\r\ncheck-updates=true\r\n";
    let out = write_rcon(ini, "127.0.0.1:27015", "secret");
    assert!(out.contains("local-rcon-socket=127.0.0.1:27015\r\n"));
    assert!(out.contains("[other]\r\nlocal-rcon-password=secret"));
    assert!(out.contains("check-updates=true"));
    assert_eq!(
        read_rcon(&out),
        Some(RconSettings {
            host: "127.0.0.1".into(),
            port: 27015,
            password: "secret".into()
        })
    );
    assert_eq!(read_rcon("[other]\n; local-rcon-socket=1.2.3.4:1\n"), None);
    // LF files stay LF, and a missing [other] section is added.
    let lf = write_rcon("[path]\nx=1\n", "h:1", "p");
    assert!(!lf.contains('\r') && lf.contains("[other]\nlocal-rcon-password=p"));
    assert_eq!(
        read_rcon("local-rcon-socket=:5\nlocal-rcon-password=x\n")
            .unwrap()
            .host,
        "127.0.0.1"
    );
    assert_eq!(
        read_rcon("local-rcon-socket=h:abc\nlocal-rcon-password=x\n"),
        None
    );
}

#[test]
fn first_run_with_a_local_model_asks_in_order_and_saves_secret_free_settings() {
    let fx = Fx::new();
    // Provider, URL, model, API, context, thinking, cheats, humor, host, port, password.
    let (mut h, script) = host(&["2", "", "1", "", "", "", "", "", "", "", "pw-rcon"]);
    let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
    assert_eq!(config.provider.as_deref(), Some("local"));
    let local = config.local.as_ref().unwrap();
    assert_eq!(
        (
            local.url.as_deref(),
            local.model.as_deref(),
            local.context,
            local.think,
            local.cheats
        ),
        (
            Some(LOCAL_URL),
            Some("qwen3:4b"),
            Some(LOCAL_CONTEXT),
            Some(true),
            Some(false)
        )
    );
    assert_eq!(config.active_profile.as_deref(), Some("local-qwen3-4b"));
    assert_eq!(config.profiles.as_ref().unwrap()[0].name, "local-qwen3-4b");
    assert_eq!(config.manner.humor, Some(2));
    let q = script.lock().unwrap().questions.clone();
    assert!(q[0].starts_with("Choose 1-6 [1]"));
    assert!(
        q.iter()
            .any(|x| x.starts_with("Model server address [http://localhost:11434]"))
    );
    // The RCON password is asked through the hidden reader, never as a plain line.
    assert!(
        script
            .lock()
            .unwrap()
            .secret_questions
            .last()
            .unwrap()
            .starts_with("Password")
    );
    assert!(q.iter().all(|x| !x.starts_with("Password")));
    // On disk: no secrets, the RCON password in the store under a generation, bound to its endpoint.
    expect_secret_free(&fx.on_disk(), &["pw-rcon"]);
    let disk = fx.disk_json();
    assert_eq!(disk["credentials"]["rcon"]["endpoint"], "127.0.0.1:27015");
    assert_eq!(disk["activeProfile"], "local-qwen3-4b");
    assert!(!disk["appId"].as_str().unwrap().is_empty());
    let again = load_config(&fx.opts()).unwrap().unwrap();
    assert_eq!(again.rcon.unwrap().password, "pw-rcon");
}

#[test]
fn first_run_with_claude_checks_the_key_and_enter_through_a_second_run_keeps_everything() {
    let fx = Fx::new();
    // provider Enter (1), a malformed key, then the real one, model Enter, cheats Enter, effort Enter, humor Enter, rcon manual.
    let (mut h, script) = host(&["", "not-a-key", KEY, "", "", "", "", "", "", "pw"]);
    let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
    assert_eq!(config.provider.as_deref(), Some("anthropic"));
    assert_eq!(config.api_key, KEY);
    assert_eq!(config.model, "sonnet");
    assert_eq!(config.active_profile.as_deref(), Some("claude-sonnet"));
    assert!(
        script
            .lock()
            .unwrap()
            .said
            .iter()
            .any(|l| l.starts_with("That doesn't look like an Anthropic API key"))
    );
    let first = fx.on_disk();
    expect_secret_free(&first, &[KEY, "pw"]);
    let disk = fx.disk_json();
    assert_eq!(disk["profileCheats"]["claude-sonnet"], false);
    assert_eq!(disk["credentials"]["anthropic"]["source"], "saved");
    assert_eq!(disk["credentials"]["anthropic"]["envAllowed"], true);

    // A second run: Enter through every question keeps the same file byte for byte.
    let saved = load_config(&fx.opts()).unwrap().unwrap();
    let (mut h2, script2) = host(&[]);
    let kept = run_setup(&mut h2, Some(&saved), &save_options(&fx)).unwrap();
    assert_eq!(fx.on_disk(), first);
    assert_eq!(kept.api_key, KEY);
    // Keys and the password go through the hidden reader (a plain line would echo them), and nothing shows them.
    let (q, hidden) = {
        let s = script2.lock().unwrap();
        (s.questions.clone(), s.secret_questions.clone())
    };
    assert!(
        hidden
            .iter()
            .any(|x| x == "Anthropic API key [Enter keeps the saved one]: ")
    );
    assert!(
        hidden
            .iter()
            .any(|x| x == "Password [Enter keeps the saved one]: ")
    );
    assert!(
        q.iter()
            .all(|x| !x.contains("API key") && !x.starts_with("Password") && !x.contains(KEY))
    );
    assert!(hidden.iter().all(|x| !x.contains(KEY)));
}

#[test]
fn a_rejected_claude_key_asks_again() {
    let fx = Fx::new();
    let (mut h, script) = host(&["", KEY, KEY, "", "", "", "", "", "", "pw"]);
    script.lock().unwrap().key_check = Some(Err(()));
    run_setup(&mut h, None, &save_options(&fx)).unwrap();
    assert!(
        script
            .lock()
            .unwrap()
            .said
            .iter()
            .any(|l| l == "Anthropic rejected that key. Check it and try again.")
    );
}

#[test]
fn a_local_server_that_asks_for_a_key_gets_it_and_it_is_stored_not_written_to_config() {
    let fx = Fx::new();
    let (mut h, script) = host(&[
        "2",
        "http://127.0.0.1:8080/",
        "SERVER-KEY",
        "1",
        "2",
        "",
        "",
        "",
        "",
        "",
        "",
        "pw",
    ]);
    script.lock().unwrap().models = VecDeque::from([Err(()), Ok(vec!["m1".into()])]);
    let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
    assert_eq!(
        config.local.as_ref().unwrap().local_api,
        LocalApi::ChatCompletions
    );
    assert_eq!(
        config.local.as_ref().unwrap().url.as_deref(),
        Some("http://127.0.0.1:8080")
    );
    assert_eq!(
        config.local.as_ref().unwrap().api_key.as_deref(),
        Some("SERVER-KEY")
    );
    assert_eq!(
        script.lock().unwrap().keys_seen,
        vec![None, Some("SERVER-KEY".to_string())]
    );
    expect_secret_free(&fx.on_disk(), &["SERVER-KEY"]);
    let id = fx.disk_json()["credentials"]["local"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let name = engineer_core::credentials::credential_name(
        &config.app_id,
        Slot::Local,
        "http://127.0.0.1:8080",
        Some(&id),
    );
    assert_eq!(fx.store.value(&name).as_deref(), Some("SERVER-KEY"));
}

#[test]
fn an_unlisted_local_model_is_refused_unless_used_anyway() {
    let fx = Fx::new();
    let (mut h, script) = host(&["2", "", "nope", "n", "1", "", "", "", "", "", "", "", "pw"]);
    let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
    assert_eq!(config.local.unwrap().model.as_deref(), Some("qwen3:4b"));
    assert!(
        script
            .lock()
            .unwrap()
            .said
            .iter()
            .any(|l| l.contains("ollama pull nope"))
    );
}

#[test]
fn a_coding_cli_as_the_engineer_keeps_the_api_settings_and_needs_no_key() {
    let fx = Fx::new();
    // provider 5 (Codex), model Enter (own default), cheats Enter, effort Enter, humor Enter, rcon manual.
    let (mut h, script) = host(&["5", "", "", "", "", "", "", "pw"]);
    let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
    assert_eq!(config.active_profile.as_deref(), Some("codex"));
    assert_eq!(
        config.cli_profiles.as_ref().unwrap()[0].backend,
        CliKind::Codex
    );
    assert_eq!(config.provider, None);
    assert!(
        script
            .lock()
            .unwrap()
            .said
            .iter()
            .any(|l| l.contains("codex isn't installed"))
    );
    let disk = fx.disk_json();
    assert_eq!(disk["activeProfile"], "codex");
    assert!(disk.get("provider").is_none());
    assert!(load_config(&fx.opts()).unwrap().is_some());
}

#[test]
fn factorios_own_rcon_settings_are_reused_before_asking() {
    let fx = Fx::new();
    let ini = fx.dir.join("config.ini");
    std::fs::write(
        &ini,
        "[other]\nlocal-rcon-socket=127.0.0.1:34000\nlocal-rcon-password=from-ini\n",
    )
    .unwrap();
    let (mut h, script) = host(&["2", "", "1", "", "", "", "", ""]);
    script.lock().unwrap().ini = Some(ini);
    let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
    let rcon = config.rcon.unwrap();
    assert_eq!(
        (rcon.host.as_str(), rcon.port, rcon.password.expose()),
        ("127.0.0.1", 34000, "from-ini")
    );
    assert!(
        script
            .lock()
            .unwrap()
            .said
            .iter()
            .any(|l| l.starts_with("Found RCON settings in"))
    );
    expect_secret_free(&fx.on_disk(), &["from-ini"]);
}

#[test]
fn turning_on_rcon_waits_for_factorio_to_close_backs_up_and_writes_a_loopback_socket() {
    let fx = Fx::new();
    let ini = fx.dir.join("config.ini");
    std::fs::write(&ini, "[other]\ncheck-updates=true\n").unwrap();
    let (mut h, script) = host(&["2", "", "1", "", "", "", "", "", "", "", ""]);
    {
        let mut s = script.lock().unwrap();
        s.ini = Some(ini.clone());
        s.factorio_running = 2;
    }
    let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
    let rcon = config.rcon.unwrap();
    assert_eq!((rcon.host.as_str(), rcon.port), ("127.0.0.1", 27015));
    assert_eq!(rcon.password.len(), 32);
    let text = std::fs::read_to_string(&ini).unwrap();
    assert!(
        text.contains("local-rcon-socket=127.0.0.1:27015")
            && text.contains(&format!("local-rcon-password={}", rcon.password.expose()))
    );
    assert_eq!(
        std::fs::read_to_string(fx.dir.join("config.ini.ai-engineer-backup")).unwrap(),
        "[other]\ncheck-updates=true\n"
    );
    assert_eq!(
        script
            .lock()
            .unwrap()
            .questions
            .iter()
            .filter(|q| q.starts_with("Close Factorio completely first"))
            .count(),
        2
    );
}

#[cfg(unix)]
fn mode_of(p: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[test]
#[cfg(unix)]
fn the_ini_backup_is_owner_only_and_the_ini_keeps_its_own_mode() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    let ini = fx.dir.join("config.ini");
    std::fs::write(&ini, "[other]\ncheck-updates=true\n").unwrap();
    std::fs::set_permissions(&ini, std::fs::Permissions::from_mode(0o644)).unwrap();
    let rcon = RconSettings {
        host: "127.0.0.1".into(),
        port: 27015,
        password: "pw-canary".into(),
    };
    let backup =
        engineer_core::setup::enable_rcon_in_ini(&ini, "[other]\ncheck-updates=true\n", &rcon)
            .unwrap();
    assert_eq!(mode_of(std::path::Path::new(&backup)), 0o600);
    assert_eq!(mode_of(&ini), 0o644);
    assert!(
        std::fs::read_to_string(&ini)
            .unwrap()
            .contains("local-rcon-password=pw-canary")
    );
}

#[test]
#[cfg(unix)]
fn a_config_ini_that_cannot_be_written_is_an_error_and_leaves_the_ini_and_no_backup() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new();
    let folder = fx.dir.join("factorio");
    std::fs::create_dir(&folder).unwrap();
    let ini = folder.join("config.ini");
    std::fs::write(&ini, "[other]\ncheck-updates=true\n").unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o500)).unwrap();
    let rcon = RconSettings {
        host: "127.0.0.1".into(),
        port: 27015,
        password: "pw".into(),
    };
    let result =
        engineer_core::setup::enable_rcon_in_ini(&ini, "[other]\ncheck-updates=true\n", &rcon);
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(&ini).unwrap(),
        "[other]\ncheck-updates=true\n"
    );
    assert!(!folder.join("config.ini.ai-engineer-backup").exists());
}

#[test]
fn a_context_below_the_minimum_is_refused_aloud_and_the_default_kept() {
    let fx = Fx::new();
    let (mut h, script) = host(&["2", "", "1", "", "4096", "", "", "", "", "", "pw-rcon"]);
    let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
    assert_eq!(config.local.unwrap().context, Some(LOCAL_CONTEXT));
    let said = script.lock().unwrap().said.join("\n");
    assert!(said.contains("at least 8192 tokens"), "{said}");
}

#[test]
fn a_saved_server_that_differs_from_factorios_own_settings_is_replaced_only_when_asked() {
    let fx = Fx::new();
    let ini = fx.dir.join("config.ini");
    std::fs::write(
        &ini,
        "[other]\nlocal-rcon-socket=127.0.0.1:34000\nlocal-rcon-password=from-ini\n",
    )
    .unwrap();
    let server = RconSettings {
        host: "192.168.1.9".into(),
        port: 27015,
        password: Secret::new("the-servers".to_string()),
    };
    let saved = Config {
        rcon: Some(server),
        ..Default::default()
    };
    let run = |answers: &[&str]| {
        let (mut h, script) = host(answers);
        script.lock().unwrap().ini = Some(ini.clone());
        let config = run_setup(&mut h, Some(&saved), &save_options(&fx)).unwrap();
        let asked = script.lock().unwrap().questions.clone();
        let rcon = config.rcon.unwrap();
        (
            rcon.host,
            rcon.port,
            rcon.password.expose().to_string(),
            asked,
        )
    };
    let (at, port, password, asked) = run(&["5"]);
    assert_eq!(
        (at.as_str(), port, password.as_str()),
        ("192.168.1.9", 27015, "the-servers")
    );
    // Said no to keeping it: Factorio's own.
    let question = asked
        .iter()
        .position(|q| q.starts_with("Keep the saved server"));
    let mut answers = vec![""; question.expect("asked")];
    answers[0] = "5";
    answers.push("n");
    let (at, port, password, _) = run(&answers);
    assert_eq!(
        (at.as_str(), port, password.as_str()),
        ("127.0.0.1", 34000, "from-ini")
    );
}

#[test]
fn another_providers_model_name_is_not_offered_cut_as_the_local_servers() {
    let fx = Fx::new();
    let free = check_cli_profile(&serde_json::json!(
        {"name": "opencode", "backend": "opencode", "model": "xai/grok-4"}
    ))
    .unwrap();
    let saved = Config {
        active_profile: Some(free.name.clone()),
        cli_profiles: Some(vec![free]),
        ..Default::default()
    };
    // OpenCode, on a local server; Enter through the rest (Factorio's own RCON settings are there).
    let ini = fx.dir.join("config.ini");
    std::fs::write(
        &ini,
        "[other]\nlocal-rcon-socket=127.0.0.1:34000\nlocal-rcon-password=from-ini\n",
    )
    .unwrap();
    let (mut h, script) = host(&["6", "2"]);
    script.lock().unwrap().ini = Some(ini);
    let config = run_setup(&mut h, Some(&saved), &save_options(&fx)).unwrap();
    let models: Vec<_> = config
        .cli_profiles
        .into_iter()
        .flatten()
        .filter_map(|p| p.model)
        .collect();
    assert!(
        models.iter().all(|m| !m.starts_with("local/")),
        "{models:?}"
    );
}

#[test]
fn a_port_that_is_no_port_is_not_taken() {
    let fx = Fx::new();
    // Codex (no key), Enter up to the RCON details: host, then a port above 65535 and the password.
    let (mut h, _) = host(&["5", "", "", "", "", "", "92551", "pw"]);
    let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
    assert_eq!(config.rcon.unwrap().port, i64::from(RCON_PORT));
}

/// The menu as it is read, and each number's answer: a coding CLI is offered again at the number it was chosen by.
#[test]
fn the_menu_of_who_plays_reads_as_before_and_each_number_gives_its_cli() {
    let menu = [
        "\nWho should play your engineer?",
        "  1. Claude, through your Anthropic API key (recommended)",
        "  2. A local model on this computer, through Ollama or llama.cpp's llama-server (free, much less capable)",
        "  3. Any OpenAI-compatible API (OpenAI, OpenRouter, llama.cpp, vLLM, LM Studio...)",
        "  4. Claude Code, on your own login (no API key; it uses your subscription)",
        "  5. Codex, on your own login (no API key)",
        "  6. OpenCode, on your own login (no API key)",
    ];
    for (number, kind) in [
        ("4", CliKind::ClaudeCode),
        ("5", CliKind::Codex),
        ("6", CliKind::OpenCode),
    ] {
        let fx = Fx::new();
        // (OpenCode is also asked where its model comes from: a provider signed in to, and its name.)
        let mut answers = vec![number];
        if kind == CliKind::OpenCode {
            answers.extend(["3", "a/b"]);
        } else {
            answers.push("");
        }
        answers.extend(["", "", "", "", "27015", "pw"]);
        let (mut h, script) = host(&answers);
        let config = run_setup(&mut h, None, &save_options(&fx)).unwrap();
        let chosen = |c: &Config| {
            let name = c.active_profile.clone().expect("a CLI profile");
            let list = c.cli_profiles.clone().unwrap_or_default();
            list.iter().find(|p| p.name == name).expect("named").backend
        };
        assert_eq!(chosen(&config), kind);
        let said = script.lock().unwrap().said.clone();
        assert!(said.windows(menu.len()).any(|w| w == menu), "{said:#?}");

        // Enter keeps it.
        let (mut h, script) = host(&["", "", "", "", "", "", "", ""]);
        let again = run_setup(&mut h, Some(&config), &save_options(&fx)).unwrap();
        assert_eq!(chosen(&again), kind);
        let asked = script.lock().unwrap().questions[0].clone();
        assert!(
            asked.starts_with(&format!("Choose 1-6 [{number}]")),
            "{asked}"
        );
    }
}

#[test]
fn the_saved_provider_is_the_menus_default() {
    for (provider, number) in [("anthropic", "1"), ("local", "2"), ("openai", "3")] {
        let fx = Fx::new();
        let block = |url: &str, model: &str| {
            serde_json::from_value(
                serde_json::json!({"url": url, "model": model, "context": 16384}),
            )
            .unwrap()
        };
        let saved = Config {
            provider: Some(provider.into()),
            api_key: KEY.into(),
            local: Some(block("http://localhost:11434", "qwen3:4b")),
            openai: Some(block("https://api.openai.com/v1", "gpt-a")),
            ..Default::default()
        };
        let (mut h, script) = host(&["", "", "", "", "", "", "", "", "", "", "", "pw"]);
        run_setup(&mut h, Some(&saved), &save_options(&fx)).unwrap();
        let asked = script.lock().unwrap().questions[0].clone();
        let expected = format!("Choose 1-6 [{number}]");
        assert!(asked.starts_with(&expected), "{provider}: {asked}");
    }
}
