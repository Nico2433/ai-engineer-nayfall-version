//! Names that stay put, pinned choices and the published catalog.
use super::*;

/// A detection that can change under the profiles (what a look at the machine finds, moment by moment).
pub(super) struct Changing(RefCell<Rc<Detection>>);

impl DetectionSource for Changing {
    fn snapshot(&self) -> Rc<Detection> {
        self.0.borrow().clone()
    }
}

#[test]
fn a_model_the_game_was_shown_stays_switchable_after_a_look_loses_it_and_is_checked_again_never_built_from_a_name()
 {
    let fx = Fx::filled();
    let mut config = settings();
    config.credentials = None;
    config.local = Some(LocalModel {
        url: Some(LOCAL.into()),
        model: Some("qwen3:4b".into()),
        context: Some(32768),
        think: Some(true),
        ..Default::default()
    });
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["qwen3:4b", "llama3"]));
    })))));
    let profiles = Profiles::with_detection(config, fx.opts(), source.clone());
    // What the dropdown held: the detected llama3 is in it.
    let shown: Vec<String> = profiles
        .choices()
        .iter()
        .map(|c| c.profile.name().to_string())
        .collect();
    assert!(
        shown.contains(&"local-llama3--e26aa154".to_string()),
        "{shown:?}"
    );
    // A look at the machine that finds nothing: the live list lost it…
    *source.0.borrow_mut() = Rc::new(Detection::default());
    assert!(profiles.find("local-llama3--e26aa154").is_none());
    // …but the owner's choice from what they were shown can still be prepared and made the active model.
    let backend = profiles.prepare_sync("local-llama3--e26aa154").unwrap();
    profiles.commit_sync(&backend).unwrap();
    assert_eq!(profiles.active(), "local-llama3--e26aa154");
    // A name that was never listed is nothing: it is not made into a profile from the text.
    for never in [
        "local-never-shown",
        "local-llama3--e26aa154-evil",
        "opencode-x",
        "",
    ] {
        let e = profiles.prepare_sync(never).map(|_| ()).unwrap_err();
        assert!(e.contains("There's no model called"), "{never}: {e}");
    }
}

#[test]
fn a_model_shown_earlier_is_checked_again_for_its_key_and_its_program_before_it_is_used() {
    // The key: shown with the key there, asked for after the key is gone.
    let fx = Fx::filled();
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["qwen3:4b", "llama3"]));
    })))));
    let mut config = settings();
    config.credentials = None;
    let profiles = Profiles::with_detection(config, fx.opts(), source.clone());
    let _ = profiles.choices();
    *source.0.borrow_mut() = Rc::new(Detection::default());
    // (The local server's key isn't required: a model on it needs none, so only a profile that has one is asked.)
    assert!(profiles.prepare_sync("local-llama3--e26aa154").is_ok());
    // The program: a coding CLI shown, then not found any more (the program was uninstalled or its policy changed).
    let fx = Fx::new();
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.cli.insert("claude-code".into(), ids(&["sonnet"]));
    })))));
    let opts = ConfigOptions {
        cli_path: Some("/nonexistent-dir-for-the-test".into()),
        ..fx.opts()
    };
    let profiles = Profiles::with_detection(settings(), opts, source.clone());
    let shown: Vec<String> = profiles
        .choices()
        .iter()
        .map(|c| c.profile.name().to_string())
        .collect();
    assert!(
        shown.contains(&"claude-code-sonnet".to_string()),
        "{shown:?}"
    );
    *source.0.borrow_mut() = Rc::new(Detection::default());
    let e = profiles
        .prepare_sync("claude-code-sonnet")
        .map(|_| ())
        .unwrap_err();
    assert!(!e.is_empty(), "the program is found and vetted again: {e}");
    assert_eq!(profiles.active(), "local-qwen3-4b", "nothing changed");
}

#[test]
fn a_detected_models_name_depends_on_what_it_is_never_on_the_order_things_are_found_in() {
    // Two ids that slug alike: "vendor/a:b" and "vendor/a-b".
    let (a, b) = ("vendor/a:b", "vendor/a-b");
    let name_in = |order: &[&str], of: &str| -> String {
        let d = found(|d| {
            d.cli.insert("opencode".into(), ids(order));
        });
        choices_found(&settings(), &no_env(), &d)
            .iter()
            .find(|c| matches!(&c.profile, Profile::Cli { profile, .. } if profile.model.as_deref() == Some(of)))
            .map(|c| c.profile.name().to_string())
            .unwrap()
    };
    let (na, nb) = (name_in(&[a, b], a), name_in(&[a, b], b));
    assert_ne!(na, nb);
    // The other way round, with only one of them, with another before them: the same names.
    assert_eq!(name_in(&[b, a], a), na);
    assert_eq!(name_in(&[b, a], b), nb);
    assert_eq!(
        name_in(&[a], a),
        na,
        "a sibling that shows up later doesn't rename it"
    );
    assert_eq!(name_in(&["other/x", b], b), nb);
    // A plain id is its readable slug; a hashed name can't equal one (a slug never holds `--`).
    assert_eq!(
        name_in(&["plain-model"], "plain-model"),
        "opencode-plain-model"
    );
    assert!(na.contains("--") && nb.contains("--"));
    // The same id on another provider's list isn't the same profile.
    let d = found(|d| {
        d.cli.insert("opencode".into(), ids(&["x/a:b"]));
    });
    let other = choices_found(&settings(), &no_env(), &d)
        .iter()
        .find(|c| c.provider == "opencode")
        .map(|c| c.profile.name().to_string())
        .unwrap();
    assert_ne!(other, na);
}

#[test]
fn what_the_game_was_shown_is_kept_when_the_list_grows_never_evicting_the_current_list_or_a_pinned_profile()
 {
    let fx = Fx::filled();
    let codex = fake_program_dir("codex", "codex-cli 0.172.0");
    let opts = ConfigOptions {
        cli_path: Some(codex.path().to_string_lossy().into_owned()),
        ..fx.opts()
    };
    let many =
        |n: usize, tag: &str| -> Vec<String> { (0..n).map(|i| format!("{tag}{i}")).collect() };
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.cli.insert("codex".into(), many(40, "m"));
    })))));
    let profiles = Profiles::with_detection(settings(), opts.clone(), source.clone());
    let first: Vec<String> = profiles
        .choices()
        .iter()
        .map(|c| c.profile.name().to_string())
        .collect();
    assert!(first.iter().any(|n| n == "codex-m5"));
    // A pinned profile (prepared) survives the churn below.
    assert!(profiles.prepare_sync("codex-m5").is_ok());
    // Many looks with different, overlapping lists: the memory stays bounded, the current list is complete, and the same list
    // shown again doesn't count twice.
    for round in 0..40 {
        *source.0.borrow_mut() = Rc::new(found(|d| {
            d.cli
                .insert("codex".into(), many(40, &format!("r{round}-")));
        }));
        let now: Vec<String> = profiles
            .choices()
            .iter()
            .map(|c| c.profile.name().to_string())
            .collect();
        assert!(now.iter().any(|n| n.contains(&format!("r{round}-39"))));
        for n in &now {
            assert!(profiles.find_shown(n).is_some(), "{n} just listed");
        }
    }
    assert!(
        profiles.shown_len() <= 600 + 41,
        "bounded: {}",
        profiles.shown_len()
    );
    assert!(
        profiles.find_shown("codex-m5").is_some(),
        "the pinned profile was never evicted"
    );
    // The same 40 shown again and again never grow it.
    let before = profiles.shown_len();
    for _ in 0..5 {
        let _ = profiles.choices();
    }
    assert_eq!(profiles.shown_len(), before);
}

#[test]
fn a_two_hundred_status_200_that_is_not_a_model_list_or_a_codex_catalog_is_a_failure_not_an_empty_answer()
 {
    use serde_json::json;
    assert_eq!(parse_model_list_checked(&json!({"data": []})), Some(vec![]));
    assert_eq!(
        parse_model_list_checked(&json!({"data": [{"id": "a"}]})),
        Some(ids(&["a"]))
    );
    for not_a_list in [
        json!({"error": "nope"}),
        json!("<html>"),
        json!({"data": "x"}),
        json!({"models": []}),
        json!(null),
    ] {
        assert_eq!(parse_model_list_checked(&not_a_list), None, "{not_a_list}");
    }
    assert_eq!(
        parse_codex_models_checked(r#"{"models": []}"#),
        Some(vec![])
    );
    assert_eq!(
        parse_codex_models_checked(r#"{"models": [{"slug": "gpt-5"}]}"#),
        Some(ids(&["gpt-5"]))
    );
    for not_a_catalog in [
        "",
        "not json",
        "{}",
        r#"{"data": []}"#,
        r#"{"models": 3}"#,
        "[]",
    ] {
        assert_eq!(
            parse_codex_models_checked(not_a_catalog),
            None,
            "{not_a_catalog}"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn detect_treats_a_malformed_answer_as_transient_and_a_valid_empty_one_as_the_answer() {
    let config = with_openai(settings());
    // The local server answers 200 with something that isn't a model list; Codex prints something that isn't its catalog;
    // OpenCode prints a message in place of its list.
    let mut m = Machine::new(
        &[
            (
                "codex",
                &[
                    ("--version", "codex-cli 0.172.0"),
                    ("debug models", "warning: nope"),
                ],
            ),
            (
                "opencode",
                &[
                    ("--version", "2.4.9"),
                    ("models --standalone", "Error: the database is locked"),
                ],
            ),
        ],
        &[
            (format!("{LOCAL}/v1/models"), json!({"error": "overloaded"})),
            (format!("{OPENAI}/models"), json!({"data": []})),
        ],
    );
    m.keys = Box::new(|p| Ok((p.backend == Backend::Openai).then(|| "k".to_string())));
    let r = detect(&config, &m).await.unwrap();
    let mut t = r.transient.clone();
    t.sort();
    assert_eq!(
        t,
        [
            Probe::Cli(CliKind::Codex),
            Probe::Cli(CliKind::OpenCode),
            Probe::Endpoint(format!("local {LOCAL}"))
        ],
        "{r:?}"
    );
    assert!(
        !r.transient
            .iter()
            .any(|x| matches!(x, Probe::Endpoint(k) if k.contains("openai"))),
        "a valid empty list is an answer"
    );
}

#[test]
fn a_switch_is_committed_as_the_exact_profile_that_was_prepared_even_if_the_name_moves_meanwhile() {
    let fx = Fx::filled();
    let mut config = settings();
    config.credentials = None;
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["qwen3:4b", "llama3"]));
    })))));
    let profiles = Profiles::with_detection(config, fx.opts(), source);
    let _ = profiles.choices();
    let backend = profiles.prepare_sync("local-llama3--e26aa154").unwrap();
    // Between the prepare and the commit another profile takes that name (a saved one, made by hand).
    profiles.config.borrow_mut().profiles = Some(vec![
        serde_json::from_value(json!({"name": "local-llama3--e26aa154", "backend": "local", "url": OTHER, "model": "impostor", "context": 32768, "think": false})).unwrap(),
    ]);
    profiles.commit_sync(&backend).unwrap();
    let saved = profiles.config.borrow().clone();
    assert_eq!(
        saved.local.as_ref().and_then(|l| l.model.as_deref()),
        Some("llama3"),
        "the model that was prepared is the one made active, not whatever the name means now"
    );
    assert_eq!(
        saved.local.as_ref().and_then(|l| l.url.as_deref()),
        Some(LOCAL)
    );
}

#[test]
fn two_servers_offering_the_same_plain_id_get_names_of_their_own_whatever_the_order() {
    let mut config = settings();
    config.profiles = Some(vec![
        serde_json::from_value(json!({"name": "local-ok", "backend": "local", "url": OTHER, "model": "ok", "context": 8192, "think": false})).unwrap(),
    ]);
    let name_on = |urls: &[&str], url: &str| -> String {
        let d = found(|d| {
            for u in urls {
                d.endpoints.insert(format!("local {u}"), ids(&["foo"]));
            }
        });
        choices_found(&config, &no_env(), &d)
            .iter()
            .find(|c| matches!(&c.profile, Profile::Stored { profile, .. } if profile.model == "foo" && profile.url.trim_end_matches('/') == url))
            .map(|c| c.profile.name().to_string())
            .unwrap()
    };
    let (a, b) = (
        name_on(&[LOCAL, OTHER], LOCAL),
        name_on(&[LOCAL, OTHER], OTHER),
    );
    assert_ne!(a, b);
    assert_eq!(name_on(&[OTHER, LOCAL], LOCAL), a);
    assert_eq!(
        name_on(&[OTHER], OTHER),
        b,
        "the other server showing up doesn't rename it"
    );
    assert!(a.contains("--") && b.contains("--"), "{a} {b}");
}

#[test]
fn names_stay_bounded_and_ids_listed_twice_are_one_profile() {
    use engineer_core::profiles::{detected_name, endpoint_detected_name};
    use std::collections::HashSet;
    let long = "x".repeat(300);
    for taken_all in [false, true] {
        let mut taken: HashSet<String> = HashSet::new();
        if taken_all {
            // Every width of the hash already taken: still a valid, bounded name.
            for w in [8, 16, 24] {
                let h =
                    engineer_core::profiles::detected_name(&long, "A/b", "id", &mut HashSet::new());
                taken.insert(h[..h.len() - 8].to_string());
                let _ = w;
            }
        }
        let n = detected_name(&long, "A/b", "id", &mut taken);
        assert!(n.chars().count() <= 64 && !n.is_empty(), "{n}");
        let e = endpoint_detected_name(&long, "id2", &mut taken);
        assert!(e.chars().count() <= 64, "{e}");
    }
    let d = found(|d| {
        d.cli.insert("opencode".into(), ids(&["a/b", "a/b", "a/b"]));
    });
    let list = choices_found(&settings(), &no_env(), &d);
    let n = names(&list);
    let unique: HashSet<&String> = n.iter().collect();
    assert_eq!(unique.len(), n.len(), "{n:?}");
    assert_eq!(
        n.iter().filter(|x| x.starts_with("opencode-a-b")).count(),
        1,
        "{n:?}"
    );
}

#[test]
fn an_old_unsaved_name_maps_to_the_one_current_profile_it_stood_for_else_to_none() {
    let fx = Fx::filled();
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.cli.insert(
            "opencode".into(),
            ids(&["opencode/free-one", "a/b:c", "a/b-c"]),
        );
    })))));
    let profiles = Profiles::with_detection(settings(), fx.opts(), source);
    let _ = profiles.choices();
    let current = profiles.legacy_alias("opencode-opencode-free-one").unwrap();
    assert!(
        current.starts_with("opencode-opencode-free-one--"),
        "{current}"
    );
    assert!(profiles.find_shown(&current).is_some());
    // Two current profiles had that old name: unambiguous only when exactly one does.
    assert_eq!(profiles.legacy_alias("opencode-a-b-c"), None);
    assert_eq!(
        profiles.legacy_alias(&current),
        None,
        "a current name isn't an old one"
    );
    assert_eq!(profiles.legacy_alias("never-existed"), None);
}

#[test]
fn a_failed_prepare_pins_nothing_and_a_commit_releases_the_pin() {
    let fx = Fx::filled();
    let codex = fake_program_dir("codex", "codex-cli 0.172.0");
    let opts = ConfigOptions {
        cli_path: Some(codex.path().to_string_lossy().into_owned()),
        ..fx.opts()
    };
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.cli.insert("codex".into(), ids(&["gpt-x"]));
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["llama3"]));
    })))));
    let profiles = Profiles::with_detection(settings(), opts, source);
    let _ = profiles.choices();
    assert!(profiles.prepare_sync("nope").is_err());
    assert_eq!(profiles.pinned_len(), 0);
    let b = profiles.prepare_sync("codex-gpt-x").unwrap();
    assert_eq!(profiles.pinned_len(), 1);
    // A later switch supersedes one that was never committed.
    let b2 = profiles.prepare_sync("codex").unwrap();
    assert_eq!(profiles.pinned_len(), 1);
    drop(b);
    profiles.commit_sync(&b2).unwrap();
    assert_eq!(profiles.pinned_len(), 0);
}

#[test]
fn rows_with_no_usable_id_are_a_failure_not_an_empty_list() {
    assert_eq!(
        parse_model_list_checked(&json!({"data": [{"x": 1}, {"id": 3}]})),
        None
    );
    assert_eq!(
        parse_codex_models_checked(r#"{"models": [{"nothing": 1}]}"#),
        None
    );
    assert_eq!(parse_model_list_checked(&json!({"data": []})), Some(vec![]));
}

#[test]
fn long_plain_ids_that_would_be_cut_are_named_by_identity_and_an_endpoint_name_is_never_a_legacy_alias()
 {
    // Two plain ids that share their first 64+ characters: never the same name, never exchanged by order.
    let (a, b) = (
        format!("{}a", "m".repeat(80)),
        format!("{}b", "m".repeat(80)),
    );
    let name_of = |order: &[&str], of: &str| -> String {
        let d = found(|d| {
            d.cli.insert(
                "codex".into(),
                order.iter().map(|s| s.to_string()).collect(),
            );
        });
        choices_found(&settings(), &no_env(), &d)
            .iter()
            .find(|c| matches!(&c.profile, Profile::Cli { profile, .. } if profile.model.as_deref() == Some(of)))
            .map(|c| c.profile.name().to_string())
            .unwrap()
    };
    let (na, nb) = (name_of(&[&a, &b], &a), name_of(&[&a, &b], &b));
    assert_ne!(na, nb);
    assert_eq!(name_of(&[&b, &a], &a), na);
    assert!(na.chars().count() <= 64, "{na}");
    // An old name that lived on an address ("local-llama3") never maps to a server's model: the owner reselects.
    let fx = Fx::filled();
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|d| {
        d.endpoints
            .insert(format!("local {LOCAL}"), ids(&["llama3"]));
        d.endpoints
            .insert(format!("local {OTHER}"), ids(&["llama3"]));
    })))));
    let mut config = settings();
    config.profiles = Some(vec![
        serde_json::from_value(json!({"name": "local-ok", "backend": "local", "url": OTHER, "model": "ok", "context": 8192, "think": false})).unwrap(),
    ]);
    let profiles = Profiles::with_detection(config, fx.opts(), source);
    let _ = profiles.choices();
    assert_eq!(profiles.legacy_alias("local-llama3"), None);
}

/// Every engineer's own model, its switch and the requests waiting stay in the catalog the game is shown, whatever the bounds cut.
#[test]
fn the_published_catalog_keeps_every_engineers_targets() {
    use engineer_core::runner::models_payload_with;
    let big: Vec<CatalogEntry> = (0..200)
        .map(|i| CatalogEntry {
            name: format!("m-{i:03}"),
            label: format!("Model {i}"),
            provider: Some("p".into()),
            ..Default::default()
        })
        .collect();
    let names = |p: &serde_json::Map<String, serde_json::Value>| -> Vec<String> {
        p["catalog"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap().to_string())
            .collect()
    };
    let plain = models_payload_with(&big, "m-000", None, &[]);
    assert!(
        !names(&plain).contains(&"m-199".to_string()),
        "cut by the bounds"
    );
    let kept = models_payload_with(
        &big,
        "m-000",
        Some("m-150"),
        &["m-199".into(), "m-120".into()],
    );
    for n in ["m-000", "m-150", "m-199", "m-120"] {
        assert!(names(&kept).contains(&n.to_string()), "{n} kept");
    }
    assert!(names(&kept).len() <= MODELS_TOTAL);
}

#[test]
fn the_model_list_is_made_again_only_when_the_settings_or_the_detection_changed() {
    let fx = Fx::filled();
    let source = Rc::new(Changing(RefCell::new(Rc::new(found(|_| {})))));
    let profiles = Profiles::with_detection(settings(), fx.opts(), source.clone());
    let first = profiles.choices();
    assert!(Rc::ptr_eq(&first, &profiles.choices()));
    *source.0.borrow_mut() = Rc::new(found(|d| {
        d.cli.insert("claude-code".into(), ids(&["sonnet"]));
    }));
    let second = profiles.choices();
    assert!(second.len() > first.len());
    assert!(Rc::ptr_eq(&second, &profiles.choices()));
    profiles.config.borrow_mut().local.as_mut().unwrap().model = Some("another".into());
    assert!(!Rc::ptr_eq(&second, &profiles.choices()));
}
