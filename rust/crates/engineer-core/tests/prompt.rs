//! The prompt builders print what the TS ones print (fixture frozen: made once by the deleted TS app), except where the
//! system prompt was revised on purpose (`common/revisions.rs`).
#[path = "common/revisions.rs"]
mod revisions;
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
fn the_system_prompt_is_the_ts_baseline_plus_the_listed_revisions() {
    // The fixture stays as the TS app printed it (with earlier Rust updates); newer guidance is in `common/revisions.rs`.
    let f = fixture();
    let baseline = f["system"].as_str().unwrap();
    assert_eq!(
        SYSTEM_PROMPT.as_str(),
        revisions::revise(baseline, baseline).unwrap()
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
            revisions::revise_world_notes(f["worldNotes"][i].as_str().unwrap()),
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
    assert_eq!(
        world_key(Some(&w)),
        "gleba\nb\nmine_patch",
        "an older mod's patches:false is mine_patch"
    );
    assert!(hidden_tools(Some(&w)).contains("mine_patch") && hidden_tools(None).is_empty());
    // The mod's own ids (static, then the poll's now) are what hides tools; `patches` is only the older mod's way of saying mine_patch.
    let w = WorldFacts {
        patches: Some(false),
        unavailable: Some(vec!["recover_corpse".into()]),
        ..w
    };
    let hidden = hidden_tools_now(Some(&w), &["craft".to_string()]);
    assert!(
        hidden.contains("recover_corpse")
            && hidden.contains("craft")
            && !hidden.contains("mine_patch")
    );
    assert!(hidden_tools_now(None, &["craft".to_string()]).contains("craft"));
}

#[test]
fn one_parser_reads_the_static_unavailable_ids_and_the_key_follows_them() {
    use serde_json::json;
    // Pairing and refresh share it: the mod's own ids, else an older mod's patches:false as mine_patch, else nothing.
    let given = world_facts(
        &json!({"planet": "nauvis", "static": {"patches": true, "unavailable_tools": ["recover_corpse"]}}),
        Some("b".into()),
        None,
    );
    assert_eq!(given.unavailable, Some(vec!["recover_corpse".to_string()]));
    assert!(hidden_tools(Some(&given)).contains("recover_corpse"));
    let older = world_facts(
        &json!({"surface": "gleba", "static": {"patches": false}}),
        None,
        None,
    );
    assert_eq!(older.planet.as_deref(), Some("gleba"));
    assert_eq!(older.unavailable, Some(vec!["mine_patch".to_string()]));
    let none = world_facts(&json!({"planet": "nauvis"}), None, None);
    assert_eq!(none.unavailable, None);
    // The key moves with the hidden ids (so a changed list refetches the notes) and matches the TS app's: planet, brief, ids joined by commas.
    assert_eq!(world_key(Some(&given)), "nauvis\nb\nrecover_corpse");
    let more = WorldFacts {
        unavailable: Some(vec!["recover_corpse".into(), "mine_patch".into()]),
        ..given.clone()
    };
    assert_ne!(world_key(Some(&given)), world_key(Some(&more)));
}

#[test]
fn the_prompt_tells_where_a_mining_machines_chest_goes() {
    // The owner's report (Lignumis): the chest was placed beside the drill, where it collects nothing. Rust owns this text now.
    let p = SYSTEM_PROMPT.as_str();
    assert!(
        p.contains("output tile"),
        "the chest goes on the machine's output tile"
    );
    assert!(
        p.contains("output \"chest\""),
        "place with output chest puts both together"
    );
}

/// Every tool a prompt or a tool's description says to call or use is one the game offers (`nauvis.md` once named `defend`).
#[test]
fn what_the_prompts_say_to_call_exists() {
    let catalog = include_str!("../../../../mod/scripts/core/catalog.lua");
    let tools: Vec<&str> = catalog
        .split("name = \"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .collect();
    let texts = [
        include_str!("../src/prompts/head.txt"),
        include_str!("../src/prompts/core.md"),
        include_str!("../src/prompts/nauvis.md"),
        catalog,
    ];
    // (Words that follow "call" or "use" without naming a tool.)
    let ordinary = [
        "item",
        "direction",
        "a",
        "again",
        "for",
        "it",
        "returns",
        "s",
        "says",
        "that",
        "the",
        "them",
        "this",
        "to",
        "without",
    ];
    let mut seen = 0;
    for text in texts {
        let words: Vec<String> = text
            .split(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
            .filter(|w| !w.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        for (i, pair) in words.windows(2).enumerate() {
            // ("call X", and "use X for" or "use X to".)
            let named = pair[0] == "call"
                || pair[0] == "use"
                    && words.get(i + 2).is_some_and(|w| w == "for" || w == "to")
                    && pair[1] != "it";
            if named && !ordinary.contains(&pair[1].as_str()) {
                assert!(tools.contains(&pair[1].as_str()), "no tool `{}`", pair[1]);
                seen += 1;
            }
        }
    }
    assert!(tools.len() > 30 && seen > 10, "{} {seen}", tools.len());
}

#[test]
fn the_nauvis_note_states_no_price_or_trigger() {
    // They are the base game's: with mods that change them the note would be wrong (the world brief reads the triggers from the game).
    let facts = world_facts(&serde_json::json!({"planet": "nauvis"}), None, None);
    let notes = world_notes(Some(&facts));
    for stated in [
        "9 iron plates",
        "Science unlocks",
        "1 copper plate + 1 gear",
        "40 iron plates",
        "A stone furnace is 5 stone",
    ] {
        assert!(!notes.contains(stated), "{stated}");
    }
}
