//! Saving: all or nothing.
use super::*;

// ---------- Saving ----------

pub(super) fn edit(previous: &Config, f: impl FnOnce(&mut Config)) -> Config {
    let mut c = previous.clone();
    f(&mut c);
    c
}

#[test]
fn saves_keep_replace_and_remove_keys_under_new_generations_config_json_stays_secret_free() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    let opts = |changes: &[(Slot, Change)]| save_opts(&fx, &previous, changes);

    save_config(&mut previous.clone(), &opts(&[])).unwrap();
    assert_eq!(
        fx.store.value(&g0(Slot::Openai)).as_deref(),
        Some(secret(Slot::Openai))
    );
    expect_secret_free(&fx.on_disk(), &[]);

    // A same-endpoint rotation: a new generation, the old one gone only after config.json switched.
    let mut rotated = edit(&previous, |c| {
        c.openai.as_mut().unwrap().api_key = Some("sk-rotated".into())
    });
    save_config(
        &mut rotated,
        &opts(&[(Slot::Openai, Change::Value("sk-rotated".into()))]),
    )
    .unwrap();
    assert_eq!(
        values_for(&fx.store, Slot::Openai, None),
        vec!["sk-rotated".to_string()]
    );
    let id = fx.disk_json()["credentials"]["openai"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(id, "g0");
    assert_eq!(
        fx.store
            .value(&credential_name(
                APP,
                Slot::Openai,
                endpoint(Slot::Openai),
                Some(&id)
            ))
            .as_deref(),
        Some("sk-rotated")
    );
    expect_secret_free(&fx.on_disk(), &["sk-rotated"]);

    let mut removed = edit(&previous, |c| c.openai.as_mut().unwrap().api_key = None);
    save_config(&mut removed, &opts(&[(Slot::Openai, Change::Remove)])).unwrap();
    assert!(fx.store.value(&g0(Slot::Openai)).is_none());
    assert_eq!(
        fx.disk_json()["credentials"]["openai"],
        json!({"endpoint": endpoint(Slot::Openai), "source": "none"})
    );

    let mut moved = edit(&previous, |c| {
        let l = c.local.as_mut().unwrap();
        l.url = Some("http://other:8080".into());
        l.api_key = Some("new-local".into());
    });
    save_config(
        &mut moved,
        &opts(&[(Slot::Local, Change::Value("new-local".into()))]),
    )
    .unwrap();
    assert!(fx.store.value(&g0(Slot::Local)).is_none());
    assert_eq!(
        values_for(&fx.store, Slot::Local, Some("http://other:8080")),
        vec!["new-local".to_string()]
    );
    expect_secret_free(&fx.on_disk(), &["new-local"]);
    #[cfg(unix)]
    assert_eq!(mode(&fx.config_file()), 0o600);
}

#[test]
fn a_failed_save_after_an_address_change_leaves_the_old_settings_and_secrets_untouched() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    let before = fx.on_disk();
    let mut moved = edit(&previous, |c| {
        let l = c.local.as_mut().unwrap();
        l.url = Some("http://other:8080".into());
        l.api_key = Some("new-local".into());
    });
    let mut o = save_opts(
        &fx,
        &previous,
        &[
            (Slot::Local, Change::Value("new-local".into())),
            (Slot::Rcon, Change::Value("new-rcon".into())),
        ],
    );
    o.config.write.rename = Some(|_, _| Err(std::io::Error::other("rename failed")));
    let error = save_config(&mut moved, &o).unwrap_err();
    assert!(matches!(error, ConfigError::Save(_)));
    assert!(error.to_string().contains("unchanged"));
    assert_eq!(fx.on_disk(), before);
    assert_eq!(
        fx.store.value(&g0(Slot::Local)).as_deref(),
        Some(secret(Slot::Local))
    );
    assert_eq!(
        fx.store.value(&g0(Slot::Rcon)).as_deref(),
        Some(secret(Slot::Rcon))
    );
    assert!(values_for(&fx.store, Slot::Local, Some("http://other:8080")).is_empty());
    assert_eq!(
        values_for(&fx.store, Slot::Rcon, None),
        vec![secret(Slot::Rcon).to_string()]
    );
    for view in [error.to_string(), format!("{error:?}")] {
        assert!(!view.contains("new-local"));
    }
}

#[test]
fn a_timed_out_write_that_landed_anyway_never_replaces_the_credential_in_use() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    let before = fx.on_disk();
    // Commits the value, then never answers (as a Secret Service call that hung after writing).
    *fx.store.hang_after_write.lock().unwrap() = Some(Duration::from_secs(3));
    let rotated = edit(&previous, |c| {
        c.openai.as_mut().unwrap().api_key = Some("sk-rotated".into())
    });
    let mut o = save_opts(
        &fx,
        &previous,
        &[(Slot::Openai, Change::Value("sk-rotated".into()))],
    );
    o.config.timeout = Some(Duration::from_millis(50));
    o.allow_fallback = Some(Arc::new(|_| false));
    let declined = save_config(&mut rotated.clone(), &o).unwrap_err();
    assert!(matches!(declined, ConfigError::Save(_)));
    assert_eq!(fx.on_disk(), before);
    // The old generation is untouched; the half-written one is under a name nothing refers to.
    assert_eq!(
        fx.store.value(&g0(Slot::Openai)).as_deref(),
        Some(secret(Slot::Openai))
    );
    *fx.store.hang_after_write.lock().unwrap() = None;
    let only_openai = ConfigOptions {
        slots: Some(vec![Slot::Openai]),
        ..fx.opts()
    };
    assert_eq!(
        load_config(&only_openai)
            .unwrap()
            .unwrap()
            .openai
            .unwrap()
            .api_key
            .as_deref(),
        Some(secret(Slot::Openai))
    );

    // With the fallback allowed: the file holds the same value under the new name, so no conflict once it's read.
    *fx.store.hang_after_write.lock().unwrap() = Some(Duration::from_secs(3));
    o.allow_fallback = Some(Arc::new(|_| true));
    // The landed write sits under a fresh generation per attempt; the generation is fixed so the second attempt meets it.
    o.generation = Some(Arc::new(|| "g-landed".to_string()));
    let mut o1 = o.clone();
    o1.allow_fallback = Some(Arc::new(|_| false));
    let _ = save_config(&mut rotated.clone(), &o1);
    let mut rotated2 = rotated.clone();
    save_config(&mut rotated2, &o).unwrap();
    *fx.store.hang_after_write.lock().unwrap() = None;
    assert_eq!(
        load_config(&only_openai)
            .unwrap()
            .unwrap()
            .openai
            .unwrap()
            .api_key
            .as_deref(),
        Some("sk-rotated")
    );
}

#[test]
fn config_json_in_place_but_not_confirmed_on_disk_committed_and_the_old_generation_is_kept() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    let mut o = save_opts(
        &fx,
        &previous,
        &[(Slot::Openai, Change::Value("sk-rotated".into()))],
    );
    o.config.write.windows = Some(false);
    o.config.write.sync_dir = Some(|_| Err(std::io::Error::other("EIO")));
    let mut rotated = edit(&previous, |c| {
        c.openai.as_mut().unwrap().api_key = Some("sk-rotated".into())
    });
    save_config(&mut rotated, &o).unwrap();
    assert_ne!(fx.disk_json()["credentials"]["openai"]["id"], "g0");
    assert_eq!(
        fx.store.value(&g0(Slot::Openai)).as_deref(),
        Some(secret(Slot::Openai))
    );
    let mut got = values_for(&fx.store, Slot::Openai, None);
    got.sort();
    let mut want = vec![secret(Slot::Openai).to_string(), "sk-rotated".to_string()];
    want.sort();
    assert_eq!(got, want);
    assert!(fx.warnings().contains("couldn't be confirmed"));
}

#[test]
fn a_declined_fallback_or_a_mismatch_fails_the_save_and_changes_nothing() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    let before = fx.on_disk();
    let rotated = edit(&previous, |c| c.api_key = "sk-ant-rotated".into());
    *fx.store.fail.lock().unwrap() = Some("locked".into());
    let mut o = save_opts(
        &fx,
        &previous,
        &[(Slot::Anthropic, Change::Value("sk-ant-rotated".into()))],
    );
    o.allow_fallback = Some(Arc::new(|_| false));
    let declined = save_config(&mut rotated.clone(), &o).unwrap_err();
    assert!(matches!(declined, ConfigError::Save(_)));
    assert!(
        declined
            .to_string()
            .contains("AI_ENGINEER_ANTHROPIC_API_KEY")
    );
    assert_eq!(fx.on_disk(), before);
    assert!(!fx.creds_file().exists());

    *fx.store.fail.lock().unwrap() = None;
    *fx.store.mangle_value.lock().unwrap() = Some("sk-ant-rotated".into());
    o.allow_fallback = Some(Arc::new(|_| true));
    let mismatch = save_config(&mut rotated.clone(), &o).unwrap_err();
    assert!(matches!(mismatch, ConfigError::Save(_)));
    assert_eq!(fx.on_disk(), before);
    assert!(!fx.creds_file().exists());
    assert_eq!(
        values_for(&fx.store, Slot::Anthropic, None),
        vec![secret(Slot::Anthropic).to_string()]
    );
}

#[test]
fn the_plaintext_fallback_by_consent_0600_file_and_a_failed_save_removes_it_again() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    *fx.store.fail.lock().unwrap() = Some("locked".into());
    let mut rotated = edit(&previous, |c| c.api_key = "sk-ant-rotated".into());
    let mut o = save_opts(
        &fx,
        &previous,
        &[(Slot::Anthropic, Change::Value("sk-ant-rotated".into()))],
    );
    o.allow_fallback = Some(Arc::new(|_| true));
    save_config(&mut rotated, &o).unwrap();
    let file: Vec<String> = serde_json::from_str::<HashMap<String, String>>(
        &std::fs::read_to_string(fx.creds_file()).unwrap(),
    )
    .unwrap()
    .into_values()
    .collect();
    assert_eq!(file, vec!["sk-ant-rotated".to_string()]);
    #[cfg(unix)]
    assert_eq!(mode(&fx.creds_file()), 0o600);
    expect_secret_free(&fx.on_disk(), &["sk-ant-rotated"]);
    assert!(!fx.warnings().contains("sk-ant-rotated"));

    let current = fx.disk_json();
    let mut previous2 = previous.clone();
    previous2.credentials = serde_json::from_value(current["credentials"].clone()).unwrap();
    let mut third = edit(&previous, |c| c.api_key = "sk-ant-third".into());
    let mut o2 = save_opts(
        &fx,
        &previous2,
        &[(Slot::Anthropic, Change::Value("sk-ant-third".into()))],
    );
    o2.allow_fallback = Some(Arc::new(|_| true));
    o2.config.write.rename = Some(|from, to| {
        if to.ends_with("config.json") {
            Err(std::io::Error::other("rename failed"))
        } else {
            std::fs::rename(from, to)
        }
    });
    let failed = save_config(&mut third, &o2).unwrap_err();
    assert!(matches!(failed, ConfigError::Save(_)));
    let file: Vec<String> = serde_json::from_str::<HashMap<String, String>>(
        &std::fs::read_to_string(fx.creds_file()).unwrap(),
    )
    .unwrap()
    .into_values()
    .collect();
    assert_eq!(file, vec!["sk-ant-rotated".to_string()]);
}

// ---------- Final review ----------

#[test]
fn a_variable_declined_for_one_address_never_stands_in_for_that_addresss_saved_key() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    let e = env(&[("AI_ENGINEER_LOCAL_API_KEY", "SENTINEL-env-for-A")]);
    let with = |e: &Env| ConfigOptions {
        env: Some(e.clone()),
        ..fx.opts()
    };
    let at_b = edit(&previous, |c| {
        let l = c.local.as_mut().unwrap();
        l.url = Some("http://b:8080".into());
        l.api_key = Some("key-for-b".into());
    });
    let opts = |prev: &Config, v: &str| SaveOptions {
        config: with(&e),
        previous: Some(prev.clone()),
        changes: [(Slot::Local, Change::Value(v.into()))].into(),
        ..Default::default()
    };
    save_config(&mut at_b.clone(), &opts(&previous, "key-for-b")).unwrap();
    assert!(
        fx.disk_json()["credentials"]["local"]
            .get("envAllowed")
            .is_none()
    );

    // The keyring is out: the variable is not sent to B, the start stops instead.
    *fx.store.fail.lock().unwrap() = Some("locked".into());
    let e2 = e.clone().with("AI_ENGINEER_RCON_PASSWORD", "p");
    cred_err(load_config(&with(&e2)));

    // Confirmed for B in setup (an env binding), then a key entered: the variable may stand in there.
    *fx.store.fail.lock().unwrap() = None;
    let mut confirmed = at_b.clone();
    confirmed
        .credentials
        .as_mut()
        .unwrap()
        .insert(Slot::Local, Binding::new("http://b:8080", Source::Env));
    let mut disk = fx.disk_json();
    disk["credentials"] = serde_json::to_value(&confirmed.credentials).unwrap();
    fx.write(&disk);
    let mut next = edit(&confirmed, |c| {
        c.local.as_mut().unwrap().api_key = Some("key-for-b-2".into())
    });
    save_config(&mut next, &opts(&confirmed, "key-for-b-2")).unwrap();
    assert_eq!(
        fx.disk_json()["credentials"]["local"]["envAllowed"],
        json!(true)
    );
    *fx.store.fail.lock().unwrap() = Some("locked".into());
    assert_eq!(
        load_config(&with(&e2))
            .unwrap()
            .unwrap()
            .local
            .unwrap()
            .api_key
            .as_deref(),
        Some("SENTINEL-env-for-A")
    );

    // The default address always allows it.
    let mut at_default = edit(&previous, |c| {
        let l = c.local.as_mut().unwrap();
        l.url = Some(LOCAL_URL.into());
        l.api_key = Some("key-default".into());
    });
    *fx.store.fail.lock().unwrap() = None;
    save_config(&mut at_default, &opts(&previous, "key-default")).unwrap();
    assert_eq!(
        fx.disk_json()["credentials"]["local"]["envAllowed"],
        json!(true)
    );
}

#[test]
fn setup_aborts_without_writing_when_the_current_config_json_cannot_be_read() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    let rotated = edit(&previous, |c| {
        c.openai.as_mut().unwrap().api_key = Some("sk-rotated".into())
    });
    let save = || {
        save_config(
            &mut rotated.clone(),
            &save_opts(
                &fx,
                &previous,
                &[(Slot::Openai, Change::Value("sk-rotated".into()))],
            ),
        )
    };

    std::fs::write(fx.config_file(), "{ broken").unwrap();
    let malformed = save().unwrap_err();
    assert!(matches!(malformed, ConfigError::Save(_)));
    assert!(malformed.to_string().contains("isn't valid JSON"));
    assert_eq!(fx.on_disk(), "{ broken");
    assert_eq!(
        values_for(&fx.store, Slot::Openai, None),
        vec![secret(Slot::Openai).to_string()]
    );

    std::fs::write(fx.config_file(), "[1]").unwrap();
    assert!(matches!(save().unwrap_err(), ConfigError::Save(_)));

    // Absent is fine: a first save.
    std::fs::remove_file(fx.config_file()).unwrap();
    save().unwrap();
}

#[test]
fn a_generation_name_that_existed_before_the_save_is_neither_rolled_back_nor_deleted() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    // The "new" generation is the one already in use (as a collision would be), with the same value.
    let same = edit(&previous, |c| {
        c.openai.as_mut().unwrap().api_key = Some(secret(Slot::Openai).into())
    });
    let o = |value: &str| {
        let mut o = save_opts(
            &fx,
            &previous,
            &[(Slot::Openai, Change::Value(value.into()))],
        );
        o.generation = Some(Arc::new(|| "g0".to_string()));
        o
    };
    let mut failing = o(secret(Slot::Openai));
    failing.config.write.rename = Some(|_, _| Err(std::io::Error::other("rename failed")));
    assert!(matches!(
        save_config(&mut same.clone(), &failing).unwrap_err(),
        ConfigError::Save(_)
    ));
    assert_eq!(
        fx.store.value(&g0(Slot::Openai)).as_deref(),
        Some(secret(Slot::Openai))
    );

    save_config(&mut same.clone(), &o(secret(Slot::Openai))).unwrap();
    assert_eq!(
        fx.store.value(&g0(Slot::Openai)).as_deref(),
        Some(secret(Slot::Openai))
    );
    assert_eq!(fx.disk_json()["credentials"]["openai"]["id"], "g0");

    // Another value under an existing name is refused, and the existing one stays.
    let different = edit(&previous, |c| {
        c.openai.as_mut().unwrap().api_key = Some("different".into())
    });
    assert!(matches!(
        save_config(&mut different.clone(), &o("different")).unwrap_err(),
        ConfigError::Save(_)
    ));
    assert_eq!(
        fx.store.value(&g0(Slot::Openai)).as_deref(),
        Some(secret(Slot::Openai))
    );
}

// ---------- Beyond the TS suite: file round trip ----------

#[test]
fn unknown_fields_and_profiles_survive_a_load_and_save() {
    let fx = Fx::filled();
    let mut c = migrated();
    c["somethingNew"] = json!({"a": [1, 2]});
    c["profiles"] = json!([{"name": "local-qwen", "backend": "local", "url": "http://localhost:8080/", "model": "qwen"}]);
    c["cliProfiles"] =
        json!([{"name": "codex", "backend": "codex", "cheats": true, "effort": "high"}]);
    fx.write(&c);
    let config = load(&fx).unwrap().unwrap();
    assert_eq!(
        config.profiles.as_ref().unwrap()[0].url,
        "http://localhost:8080"
    );
    assert_eq!(config.profiles.as_ref().unwrap()[0].context, LOCAL_CONTEXT);
    assert_eq!(
        config.cli_profiles.as_ref().unwrap()[0].effort.as_deref(),
        Some("high")
    );
    save_config(&mut config.clone(), &save_opts(&fx, &config, &[])).unwrap();
    let saved = fx.disk_json();
    assert_eq!(saved["somethingNew"], json!({"a": [1, 2]}));
    assert_eq!(saved["profiles"][0]["name"], "local-qwen");
    assert_eq!(saved["cliProfiles"][0]["backend"], "codex");
    let _: Value = saved;
    let _: Option<Arc<MemStore>> = None;
}

#[test]
fn what_a_newer_version_keeps_in_a_profile_or_with_the_game_survives_a_save() {
    let fx = Fx::filled();
    let mut c = migrated();
    c["profiles"] = json!([
        {"name": "a", "backend": "local", "url": "http://localhost:8080", "model": "m", "speed": {"tier": 2}},
        {"name": "b", "backend": "local", "url": "http://localhost:8081", "model": "m"},
    ]);
    c["cliProfiles"] = json!([{"name": "codex", "backend": "codex", "sandbox": "strict"}]);
    c["rcon"]["tls"] = json!(true);
    c["profileCheats"] = json!({"claude-sonnet": true, "claude-verse": true});
    fx.write(&c);
    let mut config = load(&fx).unwrap().unwrap();
    // One profile is removed, another changed: what isn't known goes with the first and stays with the second.
    config.profiles.as_mut().unwrap()[0].context = 65536;
    config.profiles.as_mut().unwrap().remove(1);
    config.manner.humor = Some(0);
    save_config(&mut config.clone(), &save_opts(&fx, &config, &[])).unwrap();
    let saved = fx.disk_json();
    assert_eq!(saved["profiles"].as_array().unwrap().len(), 1);
    assert_eq!(saved["profiles"][0]["speed"], json!({"tier": 2}));
    assert_eq!(saved["profiles"][0]["context"], 65536);
    assert_eq!(saved["cliProfiles"][0]["sandbox"], "strict");
    assert_eq!(saved["rcon"]["tls"], true);
    assert!(saved["rcon"].get("password").is_none());
    assert_eq!(
        saved["profileCheats"],
        json!({"claude-sonnet": true, "claude-verse": true})
    );
}
