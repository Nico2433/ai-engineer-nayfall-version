//! The app reports the mod's version: `rust/tools/sync-version.sh` copies mod/info.json's into the workspace.

fn field(path: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(path);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["version"].as_str().unwrap().to_string()
}

#[test]
fn app_version_is_the_mod_and_package_version() {
    let hint = "run rust/tools/sync-version.sh";
    assert_eq!(engineer_core::VERSION, field("mod/info.json"), "{hint}");
    assert_eq!(
        field("package.json"),
        field("mod/info.json"),
        "package.json vs mod/info.json"
    );
}
