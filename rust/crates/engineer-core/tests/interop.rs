//! Cross-checks with the Bun app (the reference): settings and credentials written by the TS app load identically
//! here and vice versa, and the single-instance claim sees across implementations. Needs `bun` on the PATH (skipped
//! otherwise). The keyring test is `#[ignore]`: it talks to the real Secret Service with a TEST service name and
//! deletes its sentinels; run it by hand with `-- --ignored`.
mod common;
use common::*;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot};
use engineer_core::instance::{Claim, claim_instance};
use engineer_core::store::{NoStore, os_store};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

fn bun() -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join("bun"))
            .find(|c| c.is_file())
    })
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn run_ts(script: &str, home: &TempDir) -> Value {
    let mut cmd = Command::new(bun().unwrap());
    cmd.arg(fixture(script)).current_dir(root()).env_clear();
    cmd.env("PATH", std::env::var_os("PATH").unwrap());
    cmd.env("HOME", home.path());
    cmd.env("AI_ENGINEER_HOME", home.path());
    cmd.env("AI_ENGINEER_NO_KEYRING", "1");
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{script}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{script}: {e}: {}", String::from_utf8_lossy(&out.stdout)))
}

fn rust_options(home: &TempDir) -> ConfigOptions {
    ConfigOptions {
        store: Some(Arc::new(NoStore)),
        env: Some(Env::default().with("AI_ENGINEER_NO_KEYRING", "1")),
        warn: Some(Arc::new(|_| {})),
        data_dir: Some(home.0.clone()),
        slots: Some(vec![Slot::Anthropic, Slot::Openai, Slot::Local, Slot::Rcon]),
        ..Default::default()
    }
}

#[test]
fn a_config_and_credentials_written_by_the_ts_app_load_identically_in_rust() {
    if bun().is_none() {
        eprintln!("bun not found: skipped");
        return;
    }
    let home = TempDir::new("interop-ts");
    let ts_loaded = run_ts("ts-save.ts", &home);
    // The files the TS app left: no secrets in config.json, four generations in credentials.json.
    let text = std::fs::read_to_string(home.join("config.json")).unwrap();
    expect_secret_free(
        &text,
        &["ts-local-key", "ts-openai-key", "ts-rcon-pass", "sk-ant-ts"],
    );
    let rust = load_config(&rust_options(&home))
        .unwrap()
        .expect("a config");
    assert_eq!(serde_json::to_value(&rust).unwrap(), ts_loaded);
    assert_eq!(rust.api_key, "sk-ant-ts-0123456789abcdefghij");
    assert_eq!(
        rust.local.as_ref().unwrap().api_key.as_deref(),
        Some("ts-local-key")
    );
    assert_eq!(rust.rcon.as_ref().unwrap().password, "ts-rcon-pass");
    assert_eq!(
        rust.cli_profiles.as_ref().unwrap()[0].effort.as_deref(),
        Some("low")
    );
    assert_eq!(
        rust.profile_cheats.as_ref().unwrap().get("claude-sonnet"),
        Some(&true)
    );
    #[cfg(unix)]
    assert_eq!(mode(&home.join("credentials.json")), 0o600);
}

#[test]
fn a_config_and_credentials_written_by_rust_load_identically_in_the_ts_app() {
    if bun().is_none() {
        eprintln!("bun not found: skipped");
        return;
    }
    // Start from what the TS app wrote (the richest settings), re-save them from Rust under new generations, and have
    // the TS app load the result.
    let home = TempDir::new("interop-rs");
    run_ts("ts-save.ts", &home);
    let opts = rust_options(&home);
    let mut config = load_config(&opts).unwrap().unwrap();
    let previous = config.clone();
    config.rcon.as_mut().unwrap().password = "rust-rcon-pass".into();
    config.local.as_mut().unwrap().api_key = Some("rust-local-key".into());
    config.humor = Some(3);
    let save = SaveOptions {
        config: opts.clone(),
        previous: Some(previous),
        changes: [
            (Slot::Rcon, Change::Value("rust-rcon-pass".into())),
            (Slot::Local, Change::Value("rust-local-key".into())),
        ]
        .into(),
        allow_fallback: Some(Arc::new(|_| true)),
        ..Default::default()
    };
    save_config(&mut config, &save).unwrap();
    expect_secret_free(
        &std::fs::read_to_string(home.join("config.json")).unwrap(),
        &["rust-rcon-pass", "rust-local-key"],
    );
    let ts_loaded = run_ts("ts-load.ts", &home);
    let rust_loaded = load_config(&opts).unwrap().unwrap();
    assert_eq!(serde_json::to_value(&rust_loaded).unwrap(), ts_loaded);
    assert_eq!(ts_loaded["rcon"]["password"], "rust-rcon-pass");
    assert_eq!(ts_loaded["local"]["apiKey"], "rust-local-key");
    assert_eq!(ts_loaded["humor"], 3);
    // The replaced generations are gone from the file the TS app reads.
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(home.join("credentials.json")).unwrap())
            .unwrap();
    assert_eq!(file.as_object().unwrap().len(), 4);
}

#[test]
fn the_single_instance_claim_sees_across_the_bun_and_rust_apps() {
    if bun().is_none() {
        eprintln!("bun not found: skipped");
        return;
    }
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let ts = |hold: bool| {
        let mut cmd = Command::new(bun().unwrap());
        cmd.arg(fixture("ts-claim.ts")).arg(port.to_string());
        if hold {
            cmd.arg("hold");
        }
        cmd.current_dir(root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        cmd.spawn().unwrap()
    };
    // Rust holds: Bun's claim must see it.
    let held = claim_instance(port);
    assert!(matches!(held, Claim::Held(_)));
    let mut child = ts(false);
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    child.wait().unwrap();
    assert_eq!(line.trim(), "other");
    drop(held);
    std::thread::sleep(std::time::Duration::from_millis(200));
    // Bun holds: Rust's claim must see it.
    let mut child = ts(true);
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "claimed");
    assert!(matches!(claim_instance(port), Claim::Other));
    // Release Bun's claim (closing its stdin ends the script).
    drop(child.stdin.take());
    child.wait().unwrap();
}

#[test]
#[ignore = "talks to the real Secret Service with a TEST service name; run by hand"]
fn the_os_store_shares_items_with_bun_secrets() {
    if bun().is_none() {
        return;
    }
    let service = format!("ai-engineer-test-{}", uuid::Uuid::new_v4());
    let store = os_store(&service);
    let ts = |args: &[&str]| {
        let out = Command::new(bun().unwrap())
            .arg(fixture("ts-secret.ts"))
            .args(args)
            .current_dir(root())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let names = ["rust-wrote", "bun-wrote"];
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        store.set(names[0], "from-rust-é✓").unwrap();
        assert_eq!(ts(&["get", &service, names[0]]), "\"from-rust-é✓\"");
        ts(&["set", &service, names[1], "from-bun"]);
        assert_eq!(store.get(names[1]).unwrap().as_deref(), Some("from-bun"));
        assert_eq!(store.get("missing").unwrap(), None);
        // Rust replaces Bun's item in place; Bun reads the new value.
        store.set(names[1], "replaced").unwrap();
        assert_eq!(ts(&["get", &service, names[1]]), "\"replaced\"");
        // Either side can delete what the other wrote.
        assert!(store.delete(names[1]).unwrap());
        assert_eq!(ts(&["get", &service, names[1]]), "null");
        assert_eq!(ts(&["delete", &service, names[0]]), "true");
        assert_eq!(store.get(names[0]).unwrap(), None);
    }));
    for n in names {
        let _ = store.delete(n);
    }
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}
