//! Ports of the cheats and effort tests of app/test/cheats-effort.test.ts that don't need the coding-CLI drivers.
mod common;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::api::Signal;
use engineer_core::catalog::{Profile, create_backend, list_profiles};
use engineer_core::config::*;
use engineer_core::credentials::Env;
use engineer_core::openai::to_chat;
use serde_json::{Value, json};

fn names(tools: &Value) -> Vec<String> {
    tools
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

fn base() -> Config {
    Config {
        api_key: "k".into(),
        model: "sonnet".into(),
        effort: "medium".into(),
        humor: Some(2),
        rcon: Some(RconSettings {
            host: "h".into(),
            port: 1,
            password: "p".into(),
        }),
        app_id: "a".into(),
        profile_cheats: Some([("claude-opus".to_string(), true)].into_iter().collect()),
        ..Default::default()
    }
}

#[tokio::test(flavor = "current_thread")]
async fn claude_api_models_cheats_off_by_default_per_model_when_set_and_offered_only_while_the_map_allows_them()
 {
    let dir = TempDir::new("cheats");
    let config = base();
    let env = Env::default().with("AI_ENGINEER_ANTHROPIC_API_KEY", "k");
    let list = list_profiles(&config, &env);
    let find = |n: &str| list.iter().find(|p| p.name() == n).unwrap().clone();
    let (sonnet, opus) = (find("claude-sonnet"), find("claude-opus"));
    let sonnet_settings = create_backend(&sonnet, Some("k"), &config)
        .unwrap()
        .settings;
    let opus_settings = create_backend(&opus, Some("k"), &config).unwrap().settings;
    assert_eq!(sonnet_settings.cheats, None);
    assert_eq!(opus_settings.cheats, Some(true));
    let cat = catalog();
    let cheats: Vec<String> = names(&Value::Array(cat.cheats.clone()));
    let tools: Vec<String> = names(&Value::Array(cat.tools.clone()));
    let run = |settings: AgentConfig, map: bool| {
        let dir = dir.path().to_path_buf();
        async move {
            let api = FakeApi::new(vec![reply("end_turn", vec![text("ok")])]);
            let agent = Agent::new(
                api.clone(),
                settings,
                &dir,
                &format!("claude-{map}-{}", rand_id()),
                catalog(),
                None,
                None,
            )
            .unwrap();
            agent.set_map_cheats(map);
            agent
                .run(
                    "hi",
                    &TestHooks::new(),
                    &Signal::new(),
                    TurnRecord::default(),
                )
                .await
                .unwrap();
            api.request(0)
        }
    };
    let off = run(sonnet_settings, true).await;
    assert_eq!(names(&off["tools"]), tools);
    assert!(
        !off["system"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Cheats are on")
    );
    let on = run(opus_settings.clone(), true).await;
    assert_eq!(names(&on["tools"]), [tools.clone(), cheats].concat());
    assert!(
        on["system"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Cheats are on")
    );
    // The map's setting decides too.
    assert_eq!(names(&run(opus_settings, false).await["tools"]), tools);
}

fn rand_id() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

#[test]
fn a_local_or_openai_compatible_profiles_own_cheats_setting_still_decides_and_the_profile_setting_can_override()
 {
    let dir = TempDir::new("cheats-local");
    let local = LocalModel {
        url: Some("http://127.0.0.1:1".into()),
        model: Some("m".into()),
        context: Some(32768),
        think: Some(false),
        cheats: Some(true),
        ..Default::default()
    };
    let config = |cheats: Option<bool>| AgentConfig {
        provider: Some("local".into()),
        model: "sonnet".into(),
        effort: "medium".into(),
        local: Some(local.clone()),
        cheats,
        ..Default::default()
    };
    let a = Agent::new(
        FakeApi::new(vec![]),
        config(None),
        dir.path(),
        "s1",
        catalog(),
        None,
        None,
    )
    .unwrap();
    a.set_map_cheats(true);
    assert!(a.cheats());
    let b = Agent::new(
        FakeApi::new(vec![]),
        config(Some(false)),
        dir.path(),
        "s2",
        catalog(),
        None,
        None,
    )
    .unwrap();
    b.set_map_cheats(true);
    assert!(!b.cheats());
}

#[test]
fn openai_compatible_reasoning_effort_is_sent_only_when_set() {
    let request =
        json!({"model": "m", "max_tokens": 10, "messages": [{"role": "user", "content": "hi"}]});
    assert!(to_chat(&request, None).get("reasoning_effort").is_none());
    assert_eq!(to_chat(&request, Some("low"))["reasoning_effort"], "low");
    let config: Config = serde_json::from_value(json!({
        "provider": "openai",
        "openai": {"url": "https://api.openai.com/v1", "model": "gpt", "context": 128000, "think": false, "effort": "high"},
        "apiKey": "", "model": "sonnet", "effort": "medium", "humor": 2,
        "rcon": {"host": "h", "port": 1, "password": "p"}, "appId": "a",
    }))
    .unwrap();
    let find = |c: &Config| -> Profile {
        list_profiles(c, &Env::default()).into_iter().find(|p| matches!(p, Profile::Stored { profile, .. } if profile.backend == Backend::Openai)).unwrap()
    };
    let profile = find(&config);
    let Profile::Stored {
        profile: stored, ..
    } = &profile
    else {
        unreachable!()
    };
    assert_eq!(stored.effort.as_deref(), Some("high"));
    let ready = create_backend(&profile, Some("k"), &config).unwrap();
    assert_eq!(
        ready.settings.openai.as_ref().unwrap().effort.as_deref(),
        Some("high")
    );
    let mut none = config.clone();
    none.openai.as_mut().unwrap().effort = None;
    let Profile::Stored {
        profile: stored, ..
    } = find(&none)
    else {
        unreachable!()
    };
    assert_eq!(stored.effort, None);
}
