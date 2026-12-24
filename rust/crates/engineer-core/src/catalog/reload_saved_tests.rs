use super::*;
use std::sync::Arc;

fn file(context: i64, think: bool, model: &str) -> String {
    format!(
        r#"{{"provider":"local","local":{{"url":"http://127.0.0.1:9/v1","model":"{model}","context":{context},"think":{think}}},"apiKey":"","model":"sonnet","effort":"medium","humor":1,"rcon":{{"host":"127.0.0.1","port":1,"password":"x"}},"appId":"a"}}"#
    )
}

#[test]
fn what_model_and_keys_saved_meanwhile_is_taken_once_and_nothing_else_is_touched() {
    let dir = std::env::temp_dir().join(format!("aie-reload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let options = ConfigOptions {
        data_dir: Some(dir.clone()),
        store: Some(Arc::new(crate::store::MemStore::default())),
        ..Default::default()
    };
    std::fs::write(dir.join("config.json"), file(32768, true, "m")).unwrap();
    let config = load_config(&ConfigOptions {
        read_only: true,
        slots: Some(vec![]),
        ..options.clone()
    })
    .unwrap()
    .unwrap();
    let profiles = Profiles::new(config, options);
    // Nothing changed: nothing to do.
    assert_eq!(profiles.reload_saved(), None);
    // Save in Model & keys: a larger context and no thinking.
    std::fs::write(dir.join("config.json"), file(65536, false, "m")).unwrap();
    let change = profiles.reload_saved().expect("changed");
    let name = change.active.clone();
    assert_eq!(name, profiles.active());
    assert_eq!(change.changed, vec![name.clone()]);
    let held = profiles.config.borrow().local.clone().unwrap();
    assert_eq!((held.context, held.think), (Some(65536), Some(false)));
    // Taken: the same file again changes nothing.
    assert_eq!(profiles.reload_saved(), None);
    // Another model on the server is another profile name.
    std::fs::write(dir.join("config.json"), file(65536, false, "other")).unwrap();
    let other = profiles.reload_saved().expect("changed").active;
    assert_ne!(other, name);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_half_written_or_unreadable_changes_nothing_and_the_whole_one_after_it_is_taken() {
    let dir = std::env::temp_dir().join(format!("aie-reload-torn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let options = ConfigOptions {
        data_dir: Some(dir.clone()),
        store: Some(Arc::new(crate::store::MemStore::default())),
        ..Default::default()
    };
    let whole = file(32768, true, "m");
    std::fs::write(dir.join("config.json"), &whole).unwrap();
    let read = |o: &ConfigOptions| {
        load_config(&ConfigOptions {
            read_only: true,
            slots: Some(vec![]),
            ..o.clone()
        })
        .unwrap()
        .unwrap()
    };
    let profiles = Profiles::new(read(&options), options.clone());
    // What a writer that doesn't rename would leave for a moment: the first half, nothing, garbage.
    for torn in [&whole[..whole.len() / 2], "", "\0\0\0"] {
        std::fs::write(dir.join("config.json"), torn).unwrap();
        assert_eq!(profiles.reload_saved(), None, "{torn:?}");
    }
    assert_eq!(
        profiles.config.borrow().local.as_ref().unwrap().context,
        Some(32768)
    );
    std::fs::write(dir.join("config.json"), file(65536, true, "m")).unwrap();
    assert!(profiles.reload_saved().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_games_address_is_the_files_and_a_key_in_memory_stays_only_while_its_credential_is_the_files()
{
    let dir = std::env::temp_dir().join(format!("aie-reload-rcon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let options = ConfigOptions {
        data_dir: Some(dir.clone()),
        store: Some(Arc::new(crate::store::MemStore::default())),
        ..Default::default()
    };
    let text = file(32768, true, "m");
    std::fs::write(dir.join("config.json"), &text).unwrap();
    let config = load_config(&ConfigOptions {
        read_only: true,
        slots: Some(vec![]),
        ..options.clone()
    })
    .unwrap()
    .unwrap();
    let profiles = Profiles::new(config, options);
    {
        let mut c = profiles.config.borrow_mut();
        c.rcon.as_mut().unwrap().password = Secret::new("pw");
        c.api_key = Secret::new("sk-old");
    }
    // The same game and credentials: what is in memory stays.
    profiles.reload_saved();
    assert_eq!(
        profiles
            .config
            .borrow()
            .rcon
            .as_ref()
            .unwrap()
            .password
            .expose(),
        "pw"
    );
    assert_eq!(profiles.config.borrow().api_key.expose(), "sk-old");
    // Another port saved: it is taken (a later commit would write it back), and the old password isn't the new game's.
    std::fs::write(
        dir.join("config.json"),
        text.replace("\"port\":1", "\"port\":2"),
    )
    .unwrap();
    profiles.reload_saved();
    let rcon = profiles.config.borrow().rcon.clone().unwrap();
    assert_eq!(rcon.port, 2);
    assert_eq!(
        rcon.password.expose(),
        "x",
        "the file's, not the old game's"
    );
    // Another credential bound to the Claude slot: the key held for the old one isn't used.
    let bound = text.replace(
        "\"appId\":\"a\"",
        "\"appId\":\"a\",\"credentials\":{\"anthropic\":{\"endpoint\":\"https://api.anthropic.com\",\"source\":\"saved\",\"id\":\"g9\"}}",
    );
    std::fs::write(dir.join("config.json"), &bound).unwrap();
    let change = profiles.reload_saved().expect("changed");
    assert!(profiles.config.borrow().api_key.is_empty());
    // And the engineers on Claude are told: a running backend holds the old key until it is remade.
    let claude = |c: &SavedChange| {
        profiles
            .list()
            .iter()
            .any(|p| matches!(p, Profile::Claude { .. }) && c.changed.iter().any(|n| n == p.name()))
    };
    assert!(claude(&change), "{change:?}");
    std::fs::write(dir.join("config.json"), bound.replace("g9", "g10")).unwrap();
    let replaced = profiles.reload_saved().expect("changed");
    assert!(
        claude(&replaced),
        "the same slot with another key: {replaced:?}"
    );
    assert_eq!(profiles.reload_saved(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_the_app_itself_saved_is_not_taken_again_as_the_owners_change() {
    let dir = std::env::temp_dir().join(format!("aie-reload-own-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let options = ConfigOptions {
        data_dir: Some(dir.clone()),
        store: Some(Arc::new(crate::store::MemStore::default())),
        ..Default::default()
    };
    std::fs::write(dir.join("config.json"), file(32768, true, "m")).unwrap();
    let config = load_config(&ConfigOptions {
        read_only: true,
        slots: Some(vec![]),
        ..options.clone()
    })
    .unwrap()
    .unwrap();
    let profiles = Profiles::new(config, options);
    // A switch the app commits (what `commit_sync` does: activate the profile, save, keep what it saved).
    let backend = profiles
        .prepare_sync(&profiles.active())
        .expect("the active profile");
    profiles.commit_sync(&backend).expect("saved");
    assert_eq!(profiles.reload_saved(), None);
    // And once more after the owner's change was taken and the app committed that.
    std::fs::write(dir.join("config.json"), file(65536, false, "m")).unwrap();
    assert!(profiles.reload_saved().is_some());
    let backend = profiles
        .prepare_sync(&profiles.active())
        .expect("the active profile");
    profiles.commit_sync(&backend).expect("saved");
    assert_eq!(profiles.reload_saved(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

fn held(dir: &std::path::Path, text: &str) -> (Rc<Profiles>, ConfigOptions) {
    std::fs::create_dir_all(dir).unwrap();
    let options = ConfigOptions {
        data_dir: Some(dir.to_path_buf()),
        store: Some(Arc::new(crate::store::MemStore::default())),
        ..Default::default()
    };
    std::fs::write(dir.join("config.json"), text).unwrap();
    let config = load_config(&ConfigOptions {
        read_only: true,
        slots: Some(vec![]),
        ..options.clone()
    })
    .unwrap()
    .unwrap();
    (Profiles::new(config, options.clone()), options)
}

fn edited(text: &str, change: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut v: serde_json::Value = serde_json::from_str(text).unwrap();
    change(&mut v);
    v.to_string()
}

#[test]
fn a_commit_or_a_prepare_never_writes_over_a_save_made_since_the_last_look() {
    let dir = std::env::temp_dir().join(format!("aie-reload-commit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (profiles, _) = held(&dir, &file(32768, true, "m"));
    // The owner saves a larger context seconds before the app commits a switch (made from what it held).
    std::fs::write(dir.join("config.json"), file(65536, true, "m")).unwrap();
    let backend = profiles.prepare_sync(&profiles.active()).expect("prepared");
    profiles.commit_sync(&backend).expect("saved");
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).unwrap()).unwrap();
    assert_eq!(saved["local"]["context"], 65536, "{saved}");
    // The change the merge made inside prepare is still reported by the next reload.
    assert_eq!(profiles.reload_saved().map(|c| c.changed.len()), Some(1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_whole_file_is_taken_the_provider_and_blocks_memory_lacked_the_active_profile_and_the_cli_profiles()
 {
    let dir = std::env::temp_dir().join(format!("aie-reload-whole-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (profiles, _) = held(&dir, &file(32768, true, "m"));
    assert!(profiles.config.borrow().openai.is_none());
    let next = edited(&file(32768, true, "m"), |v| {
        v["provider"] = serde_json::json!("openai");
        v["openai"] = serde_json::json!({"url": "http://127.0.0.1:9/v1", "model": "gpt", "context": 65536, "think": false});
        v["cliProfiles"] = serde_json::json!([{"name": "claude-code-haiku", "backend": "claude-code", "model": "haiku"}]);
        v["activeProfile"] = serde_json::json!("somewhere");
    });
    std::fs::write(dir.join("config.json"), next).unwrap();
    let change = profiles.reload_saved().expect("changed");
    let config = profiles.config.borrow();
    assert_eq!(config.provider.as_deref(), Some("openai"));
    assert_eq!(
        config.openai.as_ref().unwrap().model.as_deref(),
        Some("gpt")
    );
    assert_eq!(config.cli_profiles.as_ref().map(Vec::len), Some(1));
    assert_eq!(config.active_profile.as_deref(), Some("somewhere"));
    drop(config);
    assert_eq!(change.active, profiles.active());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_profile_whose_settings_changed_is_named_not_only_the_active_one() {
    let dir = std::env::temp_dir().join(format!("aie-reload-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let two = |context_b: i64| {
        edited(&file(32768, true, "m"), |v| {
            v["profiles"] = serde_json::json!([
                {"name": "a", "backend": "local", "url": "http://127.0.0.1:9", "model": "a-model", "context": 32768, "think": true},
                {"name": "b", "backend": "local", "url": "http://127.0.0.1:9", "model": "b-model", "context": context_b, "think": true}
            ]);
        })
    };
    let (profiles, _) = held(&dir, &two(32768));
    std::fs::write(dir.join("config.json"), two(65536)).unwrap();
    let change = profiles.reload_saved().expect("changed");
    assert_eq!(change.changed, vec!["b".to_string()], "{change:?}");
    // Nothing the second time.
    assert_eq!(profiles.reload_saved(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_servers_key_stays_in_memory_with_its_address_and_goes_when_the_address_changes() {
    let dir = std::env::temp_dir().join(format!("aie-reload-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (profiles, _) = held(&dir, &file(32768, true, "m"));
    profiles.config.borrow_mut().local.as_mut().unwrap().api_key = Some("SECRET".into());
    std::fs::write(dir.join("config.json"), file(65536, true, "m")).unwrap();
    profiles.reload_saved().expect("changed");
    assert_eq!(
        profiles
            .config
            .borrow()
            .local
            .as_ref()
            .unwrap()
            .api_key
            .as_ref()
            .map(|k| k.expose().to_string()),
        Some("SECRET".to_string())
    );
    let moved = edited(&file(65536, true, "m"), |v| {
        v["local"]["url"] = serde_json::json!("http://127.0.0.1:10/v1");
    });
    std::fs::write(dir.join("config.json"), moved).unwrap();
    profiles.reload_saved().expect("changed");
    assert_eq!(
        profiles
            .config
            .borrow()
            .local
            .as_ref()
            .unwrap()
            .api_key
            .as_ref()
            .map(|k| k.expose().to_string()),
        None
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Finding a coding CLI runs it, and that may take its time: what else the app does goes on.
#[cfg(unix)]
#[tokio::test]
async fn a_slow_coding_cli_holds_nothing_else_up_while_its_backend_is_made() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};
    let dir = std::env::temp_dir().join(format!("aie-slow-cli-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let codex = dir.join("codex");
    std::fs::write(
        &codex,
        "#!/bin/sh\n/bin/sleep 1\necho \"codex-cli 0.172.0\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
    let config: Config = serde_json::from_value(serde_json::json!({
        "appId": "a", "activeProfile": "codex", "cliProfiles": [{"name": "codex", "backend": "codex"}],
    }))
    .unwrap();
    let options = ConfigOptions {
        data_dir: Some(dir.clone()),
        store: Some(Arc::new(crate::store::MemStore::default())),
        cli_path: Some(dir.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let switch = ProfileSwitch {
        profiles: Profiles::new(config, options),
        settings_path: String::new(),
        after: Box::new(|_, _| {}),
        seen: Default::default(),
    };
    let asked = Instant::now();
    let meanwhile = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        asked.elapsed()
    };
    let (made, meanwhile) = tokio::join!(switch.prepare("codex"), meanwhile);
    assert_eq!(made.unwrap().name, "codex");
    assert!(meanwhile < Duration::from_millis(700), "{meanwhile:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
