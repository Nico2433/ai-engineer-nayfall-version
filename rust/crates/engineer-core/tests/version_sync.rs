//! What the app and the mod must agree on: the version (`rust/tools/sync-version.sh` copies mod/info.json's into the
//! workspace) and the protocol number.

fn field(path: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(path);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["version"].as_str().unwrap().to_string()
}

#[test]
fn app_version_is_the_mod_version() {
    let hint = "run rust/tools/sync-version.sh";
    assert_eq!(engineer_core::VERSION, field("mod/info.json"), "{hint}");
}

#[test]
fn app_protocol_is_the_mods() {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../mod/scripts/net/bridge_app.lua");
    let lua = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let theirs = lua
        .lines()
        .find_map(|l| l.strip_prefix("local PROTOCOL = "))
        .expect("the mod's `local PROTOCOL = n`");
    assert_eq!(theirs.trim(), engineer_core::game::PROTOCOL.to_string());
}
