//! The prompt builders print what the TS ones print (fixture: rust/tools/gen-static.ts).
use engineer_core::prompt::*;
use engineer_core::tips::Tip;
use serde_json::Value;

fn fixture() -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/prompt-parity.json"
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn facts_of(v: &Value) -> Option<WorldFacts> {
    if v.is_null() {
        return None;
    }
    Some(WorldFacts {
        planet: v["planet"].as_str().map(String::from),
        brief: v["brief"].as_str().map(String::from),
        patches: v["patches"].as_bool(),
        unavailable: None,
        tips: v["tips"].as_array().map(|a| {
            a.iter()
                .map(|t| Tip {
                    id: t["id"].as_str().unwrap().into(),
                    title: t["title"].as_str().unwrap().into(),
                    text: t["text"].as_str().unwrap().into(),
                    indent: t["indent"].as_i64().unwrap(),
                })
                .collect()
        }),
    })
}

#[test]
fn the_system_prompt_is_the_ts_apps_byte_for_byte() {
    assert_eq!(
        SYSTEM_PROMPT.as_str(),
        fixture()["system"].as_str().unwrap()
    );
}

#[test]
fn personality_owner_options_and_cli_notes_match() {
    let f = fixture();
    let levels = [None, Some(0), Some(1), Some(2), Some(3)];
    for (i, h) in levels.iter().enumerate() {
        assert_eq!(
            personality(*h),
            f["personality"][i].as_str().unwrap_or(""),
            "humor {h:?}"
        );
    }
    assert_eq!(local_options(false), f["localOptions"][0].as_str().unwrap());
    assert_eq!(local_options(true), f["localOptions"][1].as_str().unwrap());
    assert_eq!(CLI_NOTES, f["cliNotes"].as_str().unwrap());
}

#[test]
fn world_notes_match_for_every_shape_of_facts() {
    let f = fixture();
    for (i, facts) in f["facts"].as_array().unwrap().iter().enumerate() {
        let facts = facts_of(facts);
        assert_eq!(
            world_notes(facts.as_ref()),
            f["worldNotes"][i].as_str().unwrap(),
            "facts #{i}"
        );
    }
}

#[test]
fn owner_messages_come_last_in_priority_order() {
    let m = |s: &str| s.to_string();
    assert_eq!(
        by_priority(&[
            m("[Your owner says] a"),
            m("[Player Bob says] b"),
            m("[Your owner says] c")
        ]),
        vec![
            m("[Player Bob says] b"),
            m("[Your owner says] a"),
            m("[Your owner says] c")
        ]
    );
    assert_eq!(world_key(None), "");
    let w = WorldFacts {
        planet: Some("gleba".into()),
        brief: Some("b".into()),
        patches: Some(false),
        tips: None,
        unavailable: None,
    };
    assert_eq!(world_key(Some(&w)), "gleba\nb\nfalse");
    assert!(hidden_tools(Some(&w)).contains("mine_patch") && hidden_tools(None).is_empty());
    // The mod's own ids (static, then the poll's now) are what hides tools; `patches` is only the older mod's way of saying mine_patch.
    let w = WorldFacts {
        patches: Some(false),
        unavailable: Some(vec!["recover_corpse".into()]),
        ..w
    };
    let hidden = hidden_tools_now(Some(&w), &["craft".to_string()]);
    assert!(hidden.contains("recover_corpse") && hidden.contains("craft") && !hidden.contains("mine_patch"));
    assert!(hidden_tools_now(None, &["craft".to_string()]).contains("craft"));
}
