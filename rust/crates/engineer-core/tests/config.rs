//! Port of app/test/config.test.ts (migration, reading, URLs, no leaks, setup keys, saving). The two TS tests that
//! spawn bun children (uncaught CredentialError, eval:planets) and the source-grep one have no Rust equivalent:
//! the Rust error type carries no values by construction (`credential_error_carries_no_values` covers its views).
mod common;
use common::*;
use engineer_core::config::*;
use engineer_core::credentials::{Env, Slot, credential_name};
use engineer_core::setup::{KeyChoice, ask_secret, confirm_env, keep_option};
use engineer_core::store::MemStore;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

fn load(fx: &Fx) -> Result<Option<Config>, ConfigError> {
    load_config(&fx.opts())
}

fn env(pairs: &[(&str, &str)]) -> Env {
    pairs.iter().fold(Env::default(), |e, (k, v)| e.with(k, v))
}

fn all_slots(fx: &Fx) -> ConfigOptions {
    ConfigOptions {
        slots: Some(SLOT_LIST.to_vec()),
        ..fx.opts()
    }
}

fn save_opts<'a>(fx: &Fx, previous: &Config, changes: &[(Slot, Change)]) -> SaveOptions<'a> {
    SaveOptions {
        config: fx.opts(),
        previous: Some(previous.clone()),
        changes: changes.iter().cloned().collect(),
        ..Default::default()
    }
}

fn loaded(fx: &Fx) -> Config {
    fx.write(&migrated());
    load_config(&all_slots(fx)).unwrap().unwrap()
}

fn cred_err(r: Result<Option<Config>, ConfigError>) -> (Slot, String) {
    match r {
        Err(ConfigError::Credential { slot, message }) => (slot, message),
        other => panic!("expected a CredentialError, got {other:?}"),
    }
}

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

// ---------- Saving ----------

fn edit(previous: &Config, f: impl FnOnce(&mut Config)) -> Config {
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
