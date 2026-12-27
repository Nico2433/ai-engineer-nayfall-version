//! Settings as an earlier release wrote them. The files in `fixtures/settings-0.2.79` came out of the tagged releases' own
//! `save_config` for a setup using everything; 0.2.76 to 0.2.79 wrote them byte for byte the same.
mod common;
use common::*;
use engineer_core::config::*;
use engineer_core::credentials::{Slot, credential_name};
use engineer_core::settings::*;
use serde_json::Value;

const CONFIG: &str = include_str!("fixtures/settings-0.2.79/config.json");
const APP: &str = include_str!("fixtures/settings-0.2.79/app-settings.json");

#[test]
fn an_earlier_releases_settings_load_and_save_with_nothing_lost() {
    let fx = Fx::new();
    let before: Value = serde_json::from_str(CONFIG).unwrap();
    std::fs::write(fx.dir.join("config.json"), CONFIG).unwrap();
    // The keys it stored, under the names it bound them to.
    let app = before["appId"].as_str().unwrap();
    let slots = [Slot::Anthropic, Slot::Openai, Slot::Local, Slot::Rcon];
    for slot in slots {
        let endpoint = before["credentials"][slot.as_str()]["endpoint"].as_str();
        let name = credential_name(app, slot, endpoint.unwrap(), None);
        fx.store.put(&format!("{name}#g0"), "stored-then");
    }
    let mut config = load_config(&fx.opts()).unwrap().expect("settings");
    assert_eq!(config.active_profile.as_deref(), Some("codex"));
    assert_eq!(config.cli_profiles.as_ref().map(Vec::len), Some(3));
    assert_eq!(
        config.rcon.as_ref().unwrap().password.expose(),
        "stored-then"
    );
    let previous = Some(config.clone());
    let again = SaveOptions {
        config: fx.opts(),
        previous,
        ..Default::default()
    };
    save_config(&mut config, &again).unwrap();
    let after = fx.disk_json();
    // Nothing is lost; all that is new says the general effort went to the models it applied to.
    let mut expected = before.clone();
    expected["cliProfiles"][2]["effort"] = "high".into();
    expected["profileEffort"] = serde_json::json!(
        {"claude-sonnet": "high", "claude-haiku": "high", "claude-opus": "high"}
    );
    expected["effortPerModel"] = true.into();
    assert_eq!(after, expected);
}

#[test]
fn an_earlier_releases_app_settings_keep_the_chosen_update_policy() {
    let fx = Fx::new();
    // (It also holds `startWithOs`, which nothing reads any more.)
    std::fs::write(app_settings_path(&fx.opts()).unwrap(), APP).unwrap();
    assert_eq!(load_app_settings(&fx.opts()).updates, UpdatePolicy::Auto);
}
