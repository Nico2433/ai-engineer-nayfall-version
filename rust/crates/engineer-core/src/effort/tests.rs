//! Listings as each backend prints them (recorded shapes), and the one rule of what is sent.
use super::*;
use serde_json::json;

fn ids(l: &Listing, model: &str) -> Vec<String> {
    l[model].levels.iter().map(|x| x.id.clone()).collect()
}

#[test]
fn each_backend_says_its_models_levels_in_its_own_order() {
    let codex = parse_codex(r#"{"models":[{"slug":"gpt-6-luna","default_reasoning_level":"medium","supported_reasoning_levels":[{"effort":"low","description":"Fast"},{"effort":"xhigh","description":"Deep"},{"effort":"max"}]},{"slug":"plain","supported_reasoning_levels":[]}]}"#).unwrap();
    assert_eq!(ids(&codex, "gpt-6-luna"), ["low", "xhigh", "max"]);
    assert_eq!(codex["gpt-6-luna"].default.as_deref(), Some("medium"));
    assert_eq!(codex["gpt-6-luna"].levels[0].hint.as_deref(), Some("Fast"));
    assert!(codex["plain"].levels.is_empty());
    assert!(
        parse_codex(r#"{"models":[{"slug":"old"}]}"#).is_none(),
        "an older Codex"
    );

    let claude = parse_claude_code("noise\n{\"type\":\"control_response\",\"response\":{\"response\":{\"models\":[{\"value\":\"default\",\"resolvedModel\":\"claude-opus-9\",\"supportsEffort\":true,\"supportedEffortLevels\":[\"low\",\"max\"]},{\"value\":\"haiku\",\"supportsEffort\":false}]}}}\n").unwrap();
    assert_eq!(ids(&claude, ""), ["low", "max"]);
    assert_eq!(ids(&claude, "claude-opus-9"), ["low", "max"]);
    assert!(claude["haiku"].levels.is_empty());
    assert!(
        parse_claude_code("{\"response\":{\"response\":{\"models\":[{\"value\":\"opus\"}]}}}")
            .is_none()
    );
    assert_eq!(
        parse_claude_help(
            "  --effort <level>   Effort level for the session (low, medium, high, xhigh, max)\n"
        ),
        ["low", "medium", "high", "xhigh", "max"]
    );

    let api = parse_claude_api(&json!({"data": [{"id": "m", "capabilities": {"effort": {"high": {"supported": true}, "low": {"supported": true}, "max": {"supported": true}, "medium": {"supported": false}, "supported": true}}}]})).unwrap();
    assert_eq!(ids(&api, "m"), ["low", "high", "max"]);

    let open = parse_opencode(&json!({"data": [{"providerID": "deepseek", "id": "v4", "variants": [{"id": "none"}, {"id": "high"}]}, {"providerID": "o", "id": "bare", "variants": []}]})).unwrap();
    assert_eq!(ids(&open, "deepseek/v4"), ["none", "high"]);
    assert!(open["o/bare"].levels.is_empty());
    assert!(
        parse_opencode(&json!({"data": []})).is_none(),
        "not loaded yet"
    );
}

#[test]
fn a_level_is_sent_only_if_the_model_takes_it_and_else_nothing_with_a_line() {
    let listing = parse_codex(
        r#"{"models":[{"slug":"a","supported_reasoning_levels":[{"effort":"high"}]}]}"#,
    );
    publish("codex", listing);
    assert_eq!(
        decide("codex", "a", Some("high")).level.as_deref(),
        Some("high")
    );
    let dropped = decide("codex", "a", Some("max"));
    assert_eq!(dropped.level, None);
    assert!(dropped.line.unwrap().contains("\"max\""));
    assert_eq!(
        decide("codex", "a", None),
        Sent {
            level: None,
            line: None
        }
    );
    // Not listed: what every release took goes, a newer word doesn't.
    publish("codex", None);
    assert_eq!(
        decide("codex", "a", Some("medium")).level.as_deref(),
        Some("medium")
    );
    assert_eq!(decide("codex", "a", Some("xhigh")).level, None);
    publish_accepted("claude-code", vec!["xhigh".into()]);
    assert_eq!(
        decide("claude-code", "opus", Some("xhigh"))
            .level
            .as_deref(),
        Some("xhigh")
    );
    assert_eq!(
        decide("opencode", "x/y", Some("minimal")).level.as_deref(),
        Some("minimal")
    );
}
