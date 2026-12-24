//! An older version's keys moved to the store.
use super::*;

// ---------- Migration ----------

#[test]
fn every_credential_in_an_old_config_moves_to_the_store_inactive_backends_too() {
    let fx = Fx::new();
    fx.write(&legacy());
    let config = load(&fx).unwrap().unwrap();
    assert_eq!(
        config.local.as_ref().unwrap().api_key.as_deref(),
        Some(secret(Slot::Local))
    );
    assert_eq!(
        config.openai.as_ref().unwrap().api_key.as_deref(),
        Some(secret(Slot::Openai))
    );
    assert_eq!(config.api_key, secret(Slot::Anthropic));
    assert_eq!(config.rcon.as_ref().unwrap().password, secret(Slot::Rcon));
    for slot in SLOT_LIST {
        let ep = if slot == Slot::Local {
            "http://localhost:8080"
        } else {
            endpoint(slot)
        };
        assert_eq!(
            values_for(&fx.store, slot, Some(ep)),
            vec![secret(slot).to_string()]
        );
    }
    expect_secret_free(&fx.on_disk(), &[]);
    let bindings = fx.disk_json()["credentials"].clone();
    for slot in SLOT_LIST {
        let id = bindings[slot.as_str()]["id"].as_str().unwrap();
        assert_eq!(
            fx.store
                .value(&credential_name(APP, slot, endpoint(slot), Some(id)))
                .as_deref(),
            Some(secret(slot))
        );
    }
    #[cfg(unix)]
    assert_eq!(mode(&fx.config_file()), 0o600);
    assert!(fx.warning_list().is_empty());
    let again = load(&fx).unwrap().unwrap();
    assert_eq!(
        again.local.unwrap().api_key.as_deref(),
        Some(secret(Slot::Local))
    );
    assert_eq!(again.rcon.unwrap().password, secret(Slot::Rcon));
}

#[test]
fn a_local_key_with_no_url_in_the_file_is_bound_to_the_default_address() {
    let fx = Fx::new();
    let mut c = legacy();
    c["local"].as_object_mut().unwrap().remove("url");
    fx.write(&c);
    load(&fx).unwrap();
    assert_eq!(
        values_for(&fx.store, Slot::Local, Some(LOCAL_URL)),
        vec![secret(Slot::Local).to_string()]
    );
    expect_secret_free(&fx.on_disk(), &[]);
}

#[test]
fn an_unmappable_slot_keeps_the_original_file_and_a_later_save_never_strips_what_was_not_moved() {
    let fx = Fx::new();
    let mut c = legacy();
    c["rcon"].as_object_mut().unwrap().remove("port");
    fx.write(&c);
    // The TS reads an RCON block without a port as unmappable; the Rust reader refuses a block it can't type, so the
    // same state is built with a port the endpoint can't use: an empty host.
    c["rcon"] = json!({"host": "", "port": 27015, "password": secret(Slot::Rcon)});
    fx.write(&c);
    let original = fx.on_disk();
    let opts = ConfigOptions {
        slots: Some(vec![Slot::Local]),
        ..fx.opts()
    };
    let config = load_config(&opts).unwrap().unwrap();
    assert_eq!(fx.on_disk(), original);
    assert_eq!(fx.store.len(), 0);
    assert!(fx.warnings().contains("RCON password"));

    // Setup changes only the local key: the others stay in config.json exactly as they were.
    let mut next = config.clone();
    next.local.as_mut().unwrap().api_key = Some("new-local".into());
    save_config(
        &mut next,
        &save_opts(
            &fx,
            &config,
            &[(Slot::Local, Change::Value("new-local".into()))],
        ),
    )
    .unwrap();
    let saved = fx.disk_json();
    assert!(saved["local"].get("apiKey").is_none());
    assert_eq!(saved["apiKey"], secret(Slot::Anthropic));
    assert_eq!(saved["openai"]["apiKey"], secret(Slot::Openai));
    assert_eq!(saved["rcon"]["password"], secret(Slot::Rcon));
    assert_eq!(
        values_for(&fx.store, Slot::Local, None),
        vec!["new-local".to_string()]
    );
}

#[test]
fn a_mismatch_on_one_slot_undoes_the_others_and_keeps_the_file() {
    let fx = Fx::new();
    fx.write(&legacy());
    let original = fx.on_disk();
    *fx.store.mangle_value.lock().unwrap() = Some(secret(Slot::Rcon).into());
    let config = load(&fx).unwrap().unwrap();
    assert_eq!(fx.on_disk(), original);
    assert_eq!(fx.store.len(), 0);
    assert!(fx.warnings().contains("left as it was"));

    *fx.store.mangle_value.lock().unwrap() = None;
    let mut next = config.clone();
    next.openai.as_mut().unwrap().api_key = None;
    save_config(
        &mut next,
        &save_opts(&fx, &config, &[(Slot::Openai, Change::Remove)]),
    )
    .unwrap();
    let saved = fx.disk_json();
    assert!(saved["openai"].get("apiKey").is_none());
    assert_eq!(saved["credentials"]["openai"]["source"], "none");
    assert_eq!(saved["apiKey"], secret(Slot::Anthropic));
    assert_eq!(saved["local"]["apiKey"], secret(Slot::Local));
    assert_eq!(saved["rcon"]["password"], secret(Slot::Rcon));
}

// Unix-only by design: on Windows an unavailable store never falls back to credentials.json (see on_windows_an_unavailable_store_keeps_the_original_file).
#[cfg(unix)]
#[test]
fn an_unavailable_store_a_warning_the_private_0600_file_the_store_again_later() {
    let fx = Fx::new();
    fx.write(&legacy());
    *fx.store.fail.lock().unwrap() = Some("no Secret Service on the bus".into());
    assert_eq!(
        load(&fx)
            .unwrap()
            .unwrap()
            .local
            .unwrap()
            .api_key
            .as_deref(),
        Some(secret(Slot::Local))
    );
    expect_secret_free(&fx.on_disk(), &[]);
    let file: HashMap<String, String> =
        serde_json::from_str(&std::fs::read_to_string(fx.creds_file()).unwrap()).unwrap();
    let mut got: Vec<&String> = file.values().collect();
    got.sort();
    let mut want: Vec<String> = SLOT_LIST.iter().map(|s| secret(*s).to_string()).collect();
    want.sort();
    assert_eq!(got, want.iter().collect::<Vec<_>>());
    #[cfg(unix)]
    assert_eq!(mode(&fx.creds_file()), 0o600);
    assert!(fx.warnings().contains("credentials.json"));
    for slot in SLOT_LIST {
        assert!(!fx.warnings().contains(secret(slot)));
    }

    fx.warnings.lock().unwrap().clear();
    assert_eq!(
        load(&fx).unwrap().unwrap().rcon.unwrap().password,
        secret(Slot::Rcon)
    );
    assert!(fx.warnings().contains("credentials.json"));

    *fx.store.fail.lock().unwrap() = None;
    fx.warnings.lock().unwrap().clear();
    assert_eq!(
        load(&fx)
            .unwrap()
            .unwrap()
            .local
            .unwrap()
            .api_key
            .as_deref(),
        Some(secret(Slot::Local))
    );
    assert_eq!(
        values_for(&fx.store, Slot::Local, None),
        vec![secret(Slot::Local).to_string()]
    );
    assert!(values_for(&fx.store, Slot::Anthropic, None).is_empty());
    assert!(fx.warning_list().is_empty());
}

// Unix-only by design: on Windows an unavailable store never falls back to credentials.json (see on_windows_an_unavailable_store_keeps_the_original_file).
#[cfg(unix)]
#[test]
fn no_keyring_env_never_touches_the_os_store() {
    let fx = Fx::new();
    fx.write(&legacy());
    let opts = ConfigOptions {
        store: None,
        env: Some(env(&[("AI_ENGINEER_NO_KEYRING", "1")])),
        ..fx.opts()
    };
    assert_eq!(
        load_config(&opts).unwrap().unwrap().rcon.unwrap().password,
        secret(Slot::Rcon)
    );
    let file: HashMap<String, String> =
        serde_json::from_str(&std::fs::read_to_string(fx.creds_file()).unwrap()).unwrap();
    assert_eq!(file.len(), 4);
}

#[test]
fn on_windows_an_unavailable_store_keeps_the_original_file() {
    let fx = Fx::new();
    fx.write(&legacy());
    let original = fx.on_disk();
    *fx.store.fail.lock().unwrap() = Some("no store".into());
    let mut opts = fx.opts();
    opts.write.windows = Some(true);
    assert_eq!(
        load_config(&opts).unwrap().unwrap().api_key,
        secret(Slot::Anthropic)
    );
    assert_eq!(fx.on_disk(), original);
    assert!(!fx.creds_file().exists());
    assert!(fx.warnings().contains("left as it was"));
}

#[test]
fn a_failed_rewrite_undoes_the_store_writes_and_keeps_the_original_the_next_start_finishes() {
    let fx = Fx::new();
    fx.write(&legacy());
    let original = fx.on_disk();
    let mut opts = fx.opts();
    opts.write.rename = Some(|_, _| Err(std::io::Error::other("disk full")));
    assert_eq!(
        load_config(&opts).unwrap().unwrap().rcon.unwrap().password,
        secret(Slot::Rcon)
    );
    assert_eq!(fx.on_disk(), original);
    assert_eq!(fx.store.len(), 0);
    assert!(fx.warnings().contains("disk full"));
    fx.warnings.lock().unwrap().clear();
    assert_eq!(
        load(&fx).unwrap().unwrap().rcon.unwrap().password,
        secret(Slot::Rcon)
    );
    expect_secret_free(&fx.on_disk(), &[]);
    assert!(fx.warning_list().is_empty());
}
