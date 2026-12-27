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
    // Nothing listed (the first turn before detection ends, or offline): what was saved goes, with no line.
    publish("codex", None);
    let early = decide("codex", "a", Some("xhigh"));
    assert_eq!((early.level.as_deref(), early.line), (Some("xhigh"), None));
    // A CLI's own help is believed where the model isn't listed.
    publish_accepted("claude-code", vec!["high".into()]);
    assert_eq!(decide("claude-code", "x", Some("xhigh")).level, None);
    assert_eq!(
        decide("claude-code", "x", Some("high")).level.as_deref(),
        Some("high")
    );
    assert_eq!(
        decide("opencode", "x/y", Some("minimal")).level.as_deref(),
        Some("minimal")
    );
}

#[test]
fn a_long_think_is_a_level_above_the_middle_of_the_models_own_list() {
    let five = r#"{"models":[{"slug":"five","supported_reasoning_levels":[{"effort":"low"},{"effort":"medium"},{"effort":"high"},{"effort":"xhigh"},{"effort":"max"}]},{"slug":"three","supported_reasoning_levels":[{"effort":"low"},{"effort":"medium"},{"effort":"high"}]}]}"#;
    publish("long", parse_codex(five));
    let long = |m, l| runs_long("long", m, l);
    assert!(!long("five", "high") && long("five", "xhigh") && long("five", "max"));
    assert!(long("three", "high") && !long("three", "medium"));
    assert!(long("unlisted", "xhigh") && !long("unlisted", "medium"));
}

#[test]
fn a_backends_refusal_of_the_effort_is_told_from_other_errors() {
    assert!(refuses("Variant unavailable for opencode/x: low"));
    assert!(refuses(
        "error: option '--effort <level>' argument 'z' is invalid."
    ));
    assert!(refuses(
        "Unsupported value: 'reasoning.effort' does not support 'xhigh' with this model."
    ));
    assert!(refuses("This model does not support the effort parameter."));
    assert!(!refuses(
        "429: rate limited, try again with less effort later"
    ));
    assert!(!refuses("invalid x-api-key"));
}
