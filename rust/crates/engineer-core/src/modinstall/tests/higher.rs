//! A copy of the mod with a higher number than this app's: replaced, said, and its pin taken out.
use super::*;

#[test]
fn a_copy_with_a_higher_number_is_replaced_and_said_and_its_pin_goes() {
    let d = temp("higher");
    let higher = "ai-engineer-nayfall_999.0.0.zip";
    std::fs::write(d.join(higher), b"test build").unwrap();
    std::fs::write(
        d.join("mod-list.json"),
        r#"{"mods":[{"name":"ai-engineer-nayfall","enabled":true,"version":"999.0.0"},{"name":"other","enabled":true,"version":"1.0.0"}]}"#,
    )
    .unwrap();
    let before = status(&d);
    assert!(before.mismatch());
    let warning = before.warning().unwrap();
    assert!(
        warning.contains("999.0.0 is installed, a higher number"),
        "{warning}"
    );
    let done = install(&d).unwrap();
    assert_eq!(done.replaced_newer, vec!["999.0.0".to_string()]);
    assert!(!d.join(higher).exists());
    let said = format!(
        "999.0.0 (a higher number than this app's: a test build, or a newer release) is replaced by {}.",
        crate::VERSION
    );
    assert!(installed_words(&done, false).contains(&said));
    assert!(install_text(&done).contains(&said));
    let list: Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("mod-list.json")).unwrap()).unwrap();
    assert_eq!(
        list,
        json!({"mods":[{"name":"ai-engineer-nayfall","enabled":true},{"name":"other","enabled":true,"version":"1.0.0"}]})
    );
    assert!(!status(&d).mismatch());
    // A pin alone, left by hand.
    std::fs::write(
        d.join("mod-list.json"),
        r#"{"mods":[{"name":"ai-engineer-nayfall","enabled":true,"version":"999.0.0"}]}"#,
    )
    .unwrap();
    let pinned = status(&d).warning().unwrap();
    assert!(
        pinned.contains("pins the mod to version 999.0.0"),
        "{pinned}"
    );
    install(&d).unwrap();
    assert!(!status(&d).mismatch());
    let _ = std::fs::remove_dir_all(&d);
}
