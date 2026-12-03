//! Port of app/test/mod-settings.test.ts and app/test/protocol.test.ts.
use engineer_core::game::{PROTOCOL, protocol_mismatch};
use engineer_core::modsettings::*;
use serde_json::json;
use std::collections::BTreeMap;

/// ASCII as hex, so the expected bytes below read as the file's structure.
fn a(s: &str) -> String {
    s.bytes()
        .map(|c| format!("{c:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn mod_settings_dat_header_startup_settings_by_name_empty_runtime_sections() {
    let startup: BTreeMap<String, StartupValue> = [
        ("n".to_string(), StartupValue::Number(1.5)),
        (
            "aps-planet".to_string(),
            StartupValue::Text("fulgora".into()),
        ),
        ("b".to_string(), StartupValue::Bool(true)),
    ]
    .into();
    let bytes = encode_mod_settings("2.1.25", &startup).unwrap();
    let expected = [
        "02 00 01 00 19 00 00 00 00".to_string(),
        "05 00 03 00 00 00".to_string(),
        format!("00 07 {} 05 00 03 00 00 00", a("startup")),
        format!(
            "00 0a {} 05 00 01 00 00 00 00 05 {} 03 00 00 07 {}",
            a("aps-planet"),
            a("value"),
            a("fulgora")
        ),
        format!(
            "00 01 {} 05 00 01 00 00 00 00 05 {} 01 00 01",
            a("b"),
            a("value")
        ),
        format!(
            "00 01 {} 05 00 01 00 00 00 00 05 {} 02 00 00 00 00 00 00 00 f8 3f",
            a("n"),
            a("value")
        ),
        format!("00 0e {} 05 00 00 00 00 00", a("runtime-global")),
        format!("00 10 {} 05 00 00 00 00 00", a("runtime-per-user")),
    ]
    .join(" ");
    assert_eq!(hex(&bytes), expected);
}

#[test]
fn mod_settings_dat_long_strings_get_a_32_bit_length() {
    let startup: BTreeMap<String, StartupValue> =
        [("s".to_string(), StartupValue::Text("x".repeat(300)))].into();
    let bytes = encode_mod_settings("2.1.25", &startup).unwrap();
    let at = bytes.windows(4).position(|w| w == [3, 0, 0, 255]).unwrap();
    assert_eq!(bytes[at + 4..at + 8], [0x2c, 0x01, 0, 0]);
}

#[test]
fn mod_settings_dat_a_bad_version_throws() {
    assert!(encode_mod_settings("2.1", &BTreeMap::new()).is_err());
}

#[test]
fn a_mod_with_the_same_protocol_is_accepted() {
    assert_eq!(protocol_mismatch(&json!({"protocol": PROTOCOL})), None);
}

#[test]
fn a_mod_with_an_older_or_newer_protocol_names_the_side_to_update() {
    assert!(
        protocol_mismatch(&json!({"protocol": PROTOCOL - 1}))
            .unwrap()
            .contains("Update the mod")
    );
    assert!(
        protocol_mismatch(&json!({"protocol": PROTOCOL + 1}))
            .unwrap()
            .contains("Update the app")
    );
}

#[test]
fn a_mod_without_a_protocol_from_before_protocol_versions_is_told_to_update() {
    let m = protocol_mismatch(&json!({})).unwrap();
    assert!(m.contains("protocol missing"));
    assert!(m.contains("Update the mod"));
}
