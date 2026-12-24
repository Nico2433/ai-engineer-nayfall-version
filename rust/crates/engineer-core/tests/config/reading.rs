//! Loading: which keys are read, addresses and setup's questions.
use super::*;

// ---------- Reading ----------

#[test]
fn read_only_loading_writes_nothing_creates_no_folder_and_reads_only_what_it_asks_for() {
    let fx = Fx::filled();
    fx.write(&migrated());
    let opts = ConfigOptions {
        read_only: true,
        slots: Some(vec![Slot::Local]),
        ..fx.opts()
    };
    let config = load_config(&opts).unwrap().unwrap();
    assert_eq!(
        config.local.unwrap().api_key.as_deref(),
        Some(secret(Slot::Local))
    );
    assert_eq!(config.rcon.unwrap().password, "");
    assert_eq!(*fx.store.touched.lock().unwrap(), vec![g0(Slot::Local)]);
    let missing = fx.dir.join("not-there");
    let opts = ConfigOptions {
        data_dir: Some(missing.clone()),
        ..opts
    };
    assert!(load_config(&opts).unwrap().is_none());
    assert!(!missing.exists());
}

#[test]
fn only_the_active_backend_and_rcon_are_read_at_start_others_when_needed() {
    let fx = Fx::filled();
    fx.write(&migrated());
    let config = load(&fx).unwrap().unwrap();
    let mut touched = fx.store.touched.lock().unwrap().clone();
    touched.sort();
    let mut want = vec![g0(Slot::Local), g0(Slot::Rcon)];
    want.sort();
    assert_eq!(touched, want);
    assert_eq!(config.api_key, "");
    assert_eq!(
        resolve_credential(&config, Slot::Anthropic, &fx.opts())
            .value
            .as_deref(),
        Some(secret(Slot::Anthropic))
    );
}

#[test]
fn variables_only_for_the_endpoint_they_are_authorized_for_a_removed_key_stays_removed() {
    let fx = Fx::filled();
    let c = migrated();
    let e = env(&[
        ("AI_ENGINEER_LOCAL_API_KEY", "env-local"),
        ("AI_ENGINEER_RCON_PASSWORD", "env-rcon"),
    ]);
    let with_env = || ConfigOptions {
        env: Some(e.clone()),
        ..fx.opts()
    };
    fx.write(&c);
    assert_eq!(
        load_config(&with_env())
            .unwrap()
            .unwrap()
            .local
            .unwrap()
            .api_key
            .as_deref(),
        Some(secret(Slot::Local))
    );
    fx.store.items.lock().unwrap().remove(&g0(Slot::Local));
    // The saved key is gone: the variable stands in only where it was allowed for this (non-default) address.
    cred_err(load_config(&with_env()));
    let mut allowed = c.clone();
    allowed["credentials"]["local"]["envAllowed"] = json!(true);
    fx.write(&allowed);
    assert_eq!(
        load_config(&with_env())
            .unwrap()
            .unwrap()
            .local
            .unwrap()
            .api_key
            .as_deref(),
        Some("env-local")
    );
    fx.write(&c);

    // The address changed by hand: neither the old key nor the variable goes to the new one.
    let mut moved = c.clone();
    moved["local"]["url"] = json!("http://elsewhere:8080");
    fx.write(&moved);
    let (_, message) = cred_err(load_config(&with_env()));
    assert!(message.contains("http://elsewhere:8080"));
    let mut rcon_moved = c.clone();
    rcon_moved["rcon"] = json!({"host": "10.0.0.2", "port": 27015});
    fx.write(&rcon_moved);
    cred_err(load_config(&with_env()));

    // Removed in setup: the variable is ignored.
    let mut removed = c.clone();
    removed["credentials"]["local"] =
        json!({"endpoint": "http://localhost:8080", "source": "none"});
    fx.write(&removed);
    assert_eq!(
        load_config(&with_env())
            .unwrap()
            .unwrap()
            .local
            .unwrap()
            .api_key,
        None
    );
    // Bound to the variable in setup.
    let mut bound = c.clone();
    bound["credentials"]["local"] = json!({"endpoint": "http://localhost:8080", "source": "env"});
    fx.write(&bound);
    assert_eq!(
        load_config(&with_env())
            .unwrap()
            .unwrap()
            .local
            .unwrap()
            .api_key
            .as_deref(),
        Some("env-local")
    );
    cred_err(load(&fx));
    // Never bound: only for the default address.
    let mut unbound = c.clone();
    unbound["credentials"] = json!({"rcon": c["credentials"]["rcon"]});
    fx.write(&unbound);
    fx.warnings.lock().unwrap().clear();
    assert_eq!(
        load_config(&with_env())
            .unwrap()
            .unwrap()
            .local
            .unwrap()
            .api_key,
        None
    );
    assert!(
        fx.warnings()
            .contains("AI_ENGINEER_LOCAL_API_KEY is set but isn't used")
    );
    unbound["local"]["url"] = json!(LOCAL_URL);
    fx.write(&unbound);
    assert_eq!(
        load_config(&with_env())
            .unwrap()
            .unwrap()
            .local
            .unwrap()
            .api_key
            .as_deref(),
        Some("env-local")
    );
}

#[test]
fn a_locked_or_silent_store_never_turns_a_saved_credential_into_none() {
    let fx = Fx::filled();
    fx.write(&migrated());
    *fx.store.fail.lock().unwrap() = Some("the collection is locked".into());
    let opts = ConfigOptions {
        env: Some(env(&[("AI_ENGINEER_RCON_PASSWORD", "env-pass")])),
        ..fx.opts()
    };
    let (slot, _) = cred_err(load_config(&opts));
    assert_eq!(slot, Slot::Local);

    *fx.store.fail.lock().unwrap() = None;
    *fx.store.hang.lock().unwrap() = Some(Duration::from_secs(3));
    let started = std::time::Instant::now();
    let (_, message) = cred_err(load_config(&ConfigOptions {
        timeout: Some(Duration::from_millis(50)),
        ..fx.opts()
    }));
    assert!(message.contains("didn't answer"));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_store_that_disagrees_with_credentials_json_is_a_conflict_a_malformed_file_is_an_error() {
    let fx = Fx::filled();
    fx.write(&migrated());
    std::fs::write(
        fx.creds_file(),
        json!({ g0(Slot::Local): "newer-file-key" }).to_string(),
    )
    .unwrap();
    let (_, message) = cred_err(load(&fx));
    assert!(message.contains("hold different ones"));
    fx.store.items.lock().unwrap().remove(&g0(Slot::Local));
    std::fs::write(fx.creds_file(), "{oops").unwrap();
    let (_, message) = cred_err(load(&fx));
    assert!(message.contains("isn't valid JSON"));
}

#[test]
fn claude_without_any_key_still_asks_for_setup() {
    let fx = Fx::new();
    let mut c = legacy();
    c["provider"] = json!("anthropic");
    c["apiKey"] = json!("");
    fx.write(&c);
    assert!(load(&fx).unwrap().is_none());
}

#[test]
fn after_a_lenient_setup_an_unreadable_active_key_or_rcon_password_stops_the_start() {
    let fx = Fx::filled();
    fx.write(&migrated());
    let mut config = load_config(&ConfigOptions {
        lenient: true,
        ..fx.opts()
    })
    .unwrap()
    .unwrap();
    ensure_usable(&mut config, &fx.opts()).unwrap();
    assert_eq!(
        config.local.as_ref().unwrap().api_key.as_deref(),
        Some(secret(Slot::Local))
    );

    *fx.store.fail.lock().unwrap() = Some("locked".into());
    let mut lenient = load_config(&ConfigOptions {
        lenient: true,
        ..fx.opts()
    })
    .unwrap()
    .unwrap();
    assert_eq!(lenient.local.as_ref().unwrap().api_key, None);
    assert!(matches!(
        ensure_usable(&mut lenient, &fx.opts()),
        Err(ConfigError::Credential { .. })
    ));

    let mut claude = lenient.clone();
    claude.provider = Some("anthropic".into());
    claude.api_key = Default::default();
    claude.credentials = Some(Default::default());
    claude.rcon.as_mut().unwrap().password = "p".into();
    match ensure_usable(&mut claude, &fx.opts()) {
        Err(ConfigError::Credential { slot, .. }) => assert_eq!(slot, Slot::Anthropic),
        other => panic!("{other:?}"),
    }
}

// ---------- URLs ----------

#[test]
fn addresses_are_redacted_in_messages_and_rejected_in_setup_when_they_carry_credentials() {
    assert_eq!(
        redact_url("https://user:pw@host:8080/v1?key=abc#x"),
        "https://host:8080/v1"
    );
    assert_eq!(redact_url("127.0.0.1:27015"), "127.0.0.1:27015");
    assert_eq!(url_problem("http://localhost:8080"), None);
    assert!(
        url_problem("https://user:pw@host/v1")
            .unwrap()
            .contains("user name or password")
    );
    assert!(
        url_problem("https://host/v1?api_key=x")
            .unwrap()
            .contains('?')
    );
    assert!(url_problem("host:8080").is_some());

    let fx = Fx::filled();
    let mut c = migrated();
    c["local"]["url"] = json!("http://me:SENTINEL-pw@elsewhere:8080/?token=SENTINEL-q");
    fx.write(&c);
    let (_, message) = cred_err(load(&fx));
    assert!(message.contains("http://elsewhere:8080"));
    assert!(!message.contains("SENTINEL"));
}

// ---------- No leaks ----------

#[test]
fn credential_error_carries_no_values() {
    let fx = Fx::new();
    let mut c = legacy();
    c["credentials"] =
        json!({"local": {"endpoint": "http://localhost:8080", "source": "saved", "id": "g0"}});
    c["local"].as_object_mut().unwrap().remove("apiKey");
    fx.write(&c);
    let opts = ConfigOptions {
        env: Some(env(&[("AI_ENGINEER_ANTHROPIC_API_KEY", "SENTINEL-env")])),
        ..fx.opts()
    };
    let error = load_config(&opts).unwrap_err();
    assert!(matches!(error, ConfigError::Credential { .. }));
    let views = [error.to_string(), format!("{error:?}")];
    for view in views {
        for slot in SLOT_LIST {
            assert!(!view.contains(secret(slot)));
        }
        assert!(!view.contains("SENTINEL-env"));
    }
}

// ---------- Setup helpers ----------

#[test]
fn setup_key_question_never_shows_the_key_enter_keeps_dash_removes_text_replaces() {
    let mut asked: Vec<String> = vec![];
    let answer = |reply: &'static str| {
        move |q: &str| -> String {
            let _ = q;
            reply.to_string()
        }
    };
    assert_eq!(
        ask_secret("API key", Some("the saved one"), true, &mut answer("")),
        KeyChoice::Keep
    );
    assert_eq!(
        ask_secret("API key", Some("the saved one"), true, &mut answer("-")),
        KeyChoice::Remove
    );
    assert_eq!(
        ask_secret(
            "API key",
            Some("the saved one"),
            true,
            &mut answer(" new-key ")
        ),
        KeyChoice::Value("new-key".into())
    );
    assert_eq!(
        ask_secret("API key", None, true, &mut answer("")),
        KeyChoice::Remove
    );
    assert_eq!(
        ask_secret("Password", Some("the saved one"), false, &mut answer("-")),
        KeyChoice::Value("-".into())
    );
    ask_secret("API key", Some("the saved one"), true, &mut |q: &str| {
        asked.push(q.to_string());
        String::new()
    });
    assert_eq!(
        asked[0],
        "API key [Enter keeps the saved one, - removes it]: "
    );
}

#[test]
fn what_enter_keeps_enter_never_carries_a_key_or_a_variable_to_a_new_address() {
    let fx = Fx::filled();
    let previous = loaded(&fx);
    let e = env(&[("AI_ENGINEER_LOCAL_API_KEY", "SENTINEL-env")]);
    let kept = keep_option(
        Some(&previous),
        Slot::Local,
        "http://localhost:8080",
        &Env::default(),
    )
    .unwrap();
    assert_eq!(
        (kept.change, kept.value.as_deref(), kept.label.as_str()),
        (None, Some(secret(Slot::Local)), "the saved one")
    );
    assert!(
        keep_option(
            Some(&previous),
            Slot::Local,
            "http://new:1",
            &Env::default()
        )
        .is_none()
    );
    assert!(keep_option(Some(&previous), Slot::Local, "http://new:1", &e).is_none());
    let bind = |source: Source| {
        let mut c = previous.clone();
        c.credentials
            .as_mut()
            .unwrap()
            .insert(Slot::Local, Binding::new("http://localhost:8080", source));
        c
    };
    assert!(
        keep_option(
            Some(&bind(Source::None)),
            Slot::Local,
            "http://localhost:8080",
            &e
        )
        .is_none()
    );
    let mut env_bound = bind(Source::Env);
    env_bound.local.as_mut().unwrap().api_key = None;
    assert_eq!(
        keep_option(Some(&env_bound), Slot::Local, "http://localhost:8080", &e)
            .unwrap()
            .change,
        Some(Change::Env)
    );

    // A variable for an address it isn't authorized for is used only once the owner says yes.
    let mut asked: Vec<String> = vec![];
    let declined = confirm_env(Some(&previous), Slot::Local, "http://new:1", &e, &mut |q| {
        asked.push(q.to_string());
        false
    });
    assert_eq!(declined, None);
    assert_eq!(
        confirm_env(
            Some(&previous),
            Slot::Local,
            "http://new:1",
            &e,
            &mut |_| true
        )
        .as_deref(),
        Some("SENTINEL-env")
    );
    assert!(asked[0].contains("http://new:1"));
    assert!(!asked[0].contains("SENTINEL"));
    assert_eq!(
        confirm_env(
            Some(&env_bound),
            Slot::Local,
            "http://localhost:8080",
            &e,
            &mut |_| true
        ),
        None
    );

    // Keeping an env-only key stores nothing.
    let mut config = env_bound.clone();
    let opts = SaveOptions {
        config: ConfigOptions {
            env: Some(e.clone()),
            ..fx.opts()
        },
        previous: Some(env_bound.clone()),
        changes: [(Slot::Local, Change::Env)].into(),
        ..Default::default()
    };
    save_config(&mut config, &opts).unwrap();
    assert!(
        !fx.store
            .items
            .lock()
            .unwrap()
            .values()
            .any(|v| v == "SENTINEL-env")
    );
    assert_eq!(
        fx.disk_json()["credentials"]["local"],
        json!({"endpoint": "http://localhost:8080", "source": "env"})
    );
    expect_secret_free(&fx.on_disk(), &["SENTINEL-env"]);
}

#[test]
fn a_mistake_in_config_json_is_said_with_its_place_and_is_never_no_settings() {
    let fx = Fx::filled();
    let path = fx.config_file().display().to_string();
    let why = |text: &str| {
        std::fs::write(fx.config_file(), text).unwrap();
        let why = load(&fx).unwrap_err().to_string();
        assert!(why.contains(&path), "{why}");
        why
    };
    assert!(why("{\n  \"provider\": \"local\",\n}").contains("line 3"));
    why("");
    why("[1]");
    let mut c = migrated();
    c["provider"] = json!("gemini");
    let newer = why(&c.to_string());
    assert!(newer.contains("gemini"), "{newer}");
    #[cfg(unix)]
    {
        // (A folder in its place: there, and it can't be read.)
        std::fs::remove_file(fx.config_file()).unwrap();
        std::fs::create_dir(fx.config_file()).unwrap();
        assert!(load(&fx).unwrap_err().to_string().contains(&path));
        std::fs::remove_dir(fx.config_file()).unwrap();
        assert!(load(&fx).unwrap().is_none(), "a missing one is");
    }
}

#[test]
fn a_provider_this_version_does_not_know_is_never_saved_over() {
    let fx = Fx::filled();
    let mut c = migrated();
    c["provider"] = json!("gemini");
    let text = c.to_string();
    std::fs::write(fx.config_file(), &text).unwrap();
    let mut mine = Config {
        provider: Some("anthropic".into()),
        ..Default::default()
    };
    let save = SaveOptions {
        config: fx.opts(),
        ..Default::default()
    };
    let why = save_config(&mut mine, &save).unwrap_err().to_string();
    let written = "a newer version of the app may have written it";
    for said in ["gemini", &fx.config_file().display().to_string(), written] {
        assert!(why.contains(said), "{said}: {why}");
    }
    assert_eq!(std::fs::read_to_string(fx.config_file()).unwrap(), text);
}
