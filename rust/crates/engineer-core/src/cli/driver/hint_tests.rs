use super::*;

#[test]
fn the_whole_diagnostic_hint_included_is_redacted_and_bounded() {
    let token = concat!("sk", "-abcdefghijklmnopqrstuvwxyz0123456789ABCD");
    let hint = format!(
        " You are signed in to X: these models use that plan: {token}, Bearer abc.def {}",
        "z".repeat(2000)
    );
    let d = diagnostic(
        "OpenCode",
        "Free usage limit reached",
        &hint,
        &["hunter2".to_string()],
    );
    assert!(d.starts_with("OpenCode failed: Free usage limit reached"));
    assert!(!d.contains(token) && !d.contains("abc.def"), "{d}");
    assert!(d.chars().count() <= 900, "{}", d.chars().count());
    let d = diagnostic(
        "OpenCode",
        "key hunter2 refused",
        "",
        &["hunter2".to_string()],
    );
    assert!(!d.contains("hunter2"), "{d}");
}

#[test]
fn opencodes_used_up_free_quota_gets_the_way_out_and_other_failures_keep_theirs() {
    let h = failure_hint(CliKind::OpenCode, true, "Free usage limit reached");
    assert!(
        h.contains("Model & keys") && h.contains("opencode login") && h.contains("local server"),
        "{h}"
    );
    assert!(!h.contains("sk-"));
    assert_eq!(failure_hint(CliKind::OpenCode, false, "boom"), "");
    assert!(failure_hint(CliKind::Codex, true, "please log in").contains("Log in with"));
}
