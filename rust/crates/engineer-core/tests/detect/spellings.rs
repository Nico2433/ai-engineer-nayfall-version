//! One server written two ways: asked once, at the address its key was saved for.
use super::*;

/// One server under two spellings, the key saved under the second one.
fn two_spellings() -> Config {
    let mut config = settings();
    config.profiles = Some(
        [("first", "localhost"), ("second", "127.0.0.1")]
            .map(|(name, host)| {
                serde_json::from_value(json!({"name": name, "backend": "openai",
                    "url": format!("http://{host}:7000/v1"), "model": "old", "context": 32768, "think": true}))
                .unwrap()
            })
            .to_vec(),
    );
    config
}

#[tokio::test(flavor = "current_thread")]
async fn a_server_with_two_spellings_is_asked_at_the_one_with_a_key_and_its_models_are_saved_there()
{
    let config = two_spellings();
    let answer = json!({"data": [{"id": "old"}, {"id": "new"}]});
    let servers =
        ["localhost", "127.0.0.1"].map(|h| (format!("http://{h}:7000/v1/models"), answer.clone()));
    let mut m = Machine::new(&[], &servers);
    m.keys = Box::new(|p| {
        if p.name == "second" {
            Ok(Some("SENTINEL-second".to_string()))
        } else {
            Err(ConfigError::Credential {
                slot: Slot::Openai,
                message: "none was given".into(),
            })
        }
    });
    let found = detect(&config, &m).await.unwrap();
    let keyless = &found.keyless;
    assert!(!keyless.iter().any(|k| k.contains(":7000")), "{keyless:?}");
    let asked: Vec<String> = (m.calls.borrow().iter())
        .filter(|c| c.contains(":7000"))
        .cloned()
        .collect();
    assert_eq!(asked, ["GET http://127.0.0.1:7000/v1/models with key"]);
    let new = choices_found(&config, &no_env(), &found)
        .into_iter()
        .find(|c| !c.saved && c.model == "new")
        .expect("the server's new model is offered");
    let Profile::Stored { profile, .. } = new.profile else {
        panic!("not a server's model");
    };
    assert_eq!(profile.url, "http://127.0.0.1:7000/v1");
}

#[tokio::test(flavor = "current_thread")]
async fn a_key_that_gets_nothing_under_one_spelling_leaves_the_others_to_be_asked() {
    let mut m = Machine::new(
        &[],
        &[(
            "http://127.0.0.1:7000/v1/models".to_string(),
            json!({"data": [{"id": "new"}]}),
        )],
    );
    m.keys = Box::new(|p| Ok(Some(format!("SENTINEL-{}", p.name))));
    let found = detect(&two_spellings(), &m).await.unwrap();
    assert_eq!(
        found.endpoints.get("openai http://127.0.0.1:7000"),
        Some(&ids(&["new"]))
    );
    let transient = &found.transient;
    assert!(
        !transient
            .iter()
            .any(|k| matches!(k, Probe::Endpoint(k) if k.contains(":7000"))),
        "{transient:?}"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn another_server_or_key_makes_a_look_due_even_during_one_and_humor_doesnt() {
    local(async {
        let gate = Rc::new(tokio::sync::Notify::new());
        let mut machine = Machine::new(&[("claude", &[("--version", "2.0.0")])], &[]);
        machine.gate = Some(gate.clone());
        let machine = Rc::new(machine);
        let catalog = ModelCatalog::new(settings(), machine.clone(), Box::new(|| 1_000_000));
        gate.notify_one();
        catalog.refresh().await;
        let mut now = settings();
        now.manner.humor = Some(0);
        catalog.follow(&now);
        assert!(!catalog.stale());
        now.credentials.get_or_insert_default().insert(
            Slot::Local,
            Binding::new("http://10.0.0.9:1", Source::Saved),
        );
        catalog.follow(&now);
        assert!(catalog.stale(), "a key");
        catalog.maybe_refresh();
        tokio::task::yield_now().await;
        assert!(!catalog.stale(), "looking");
        now.local.as_mut().unwrap().url = Some("http://10.0.0.9:1".into());
        catalog.follow(&now);
        let looks = machine.looks.get();
        gate.notify_one();
        tokio::join!(catalog.refresh(), async {
            while machine.looks.get() == looks {
                tokio::task::yield_now().await;
            }
            gate.notify_one();
        });
        assert_eq!(machine.looks.get(), looks + 1, "one more, about the server");
        assert!(!catalog.stale());
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn what_the_player_asks_during_a_look_is_looked_at_after_it_once() {
    local(async {
        let gate = Rc::new(tokio::sync::Notify::new());
        let mut machine = Machine::new(&[("claude", &[("--version", "2.0.0")])], &[]);
        machine.gate = Some(gate.clone());
        let machine = Rc::new(machine);
        let catalog = ModelCatalog::new(settings(), machine.clone(), Box::new(|| 1_000_000));
        catalog.maybe_refresh();
        tokio::task::yield_now().await;
        assert_eq!(machine.looks.get(), 1);
        catalog.look_again();
        catalog.look_again();
        gate.notify_one();
        tokio::join!(catalog.refresh(), catalog.refresh(), async {
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            assert_eq!(machine.looks.get(), 2, "another look follows");
            gate.notify_one();
        });
        assert_eq!(machine.looks.get(), 2, "one for both");
    })
    .await;
}
