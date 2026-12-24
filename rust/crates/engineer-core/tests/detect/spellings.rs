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
        !transient.iter().any(|k| k.contains(":7000")),
        "{transient:?}"
    );
}
