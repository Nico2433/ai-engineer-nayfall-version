//! Rows of the mod's sums that need no game (`rows/*.lua`), in Lua 5.2 (Factorio's): the one `rust/tools/lua52.sh` builds,
//! else `lua5.2`. Without it they are left out and said, except under CI, where it fails.
use std::process::Command;

fn lua52() -> Option<String> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".cache")));
    let built = cache.map(|c| c.join("aie-lua/5.2.4/lua").display().to_string());
    built
        .into_iter()
        .chain(["lua5.2".to_string()])
        .find(|name| {
            Command::new(name).arg("-v").output().is_ok_and(|out| {
                String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).starts_with("Lua 5.2")
            })
        })
}

/// What `rows/<file>` prints; none without a Lua 5.2 (said, or under CI a failure). A row that fails fails here.
fn rows(file: &str) -> Option<Vec<u8>> {
    let Some(lua) = lua52() else {
        assert!(
            std::env::var_os("CI").is_none_or(|v| v.is_empty()),
            "no Lua 5.2 for the rows: rust/tools/lua52.sh builds it"
        );
        println!("NOT CHECKED, no Lua 5.2 for the rows: rust/tools/lua52.sh builds it");
        return None;
    };
    let out = Command::new(lua)
        .arg(format!("rust/crates/xtask/rows/{file}"))
        .current_dir(crate::server::root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Some(out.stdout)
}

#[test]
fn match_meets_rows() {
    rows("match.lua");
}

/// A tool's text changed without its snapshot: the game suite would say it too, but only in a run of its own.
#[test]
fn catalog_snapshot_is_todays() {
    let Some(out) = rows("catalog.lua") else {
        return;
    };
    let now: serde_json::Value = serde_json::from_slice(&out).unwrap();
    let kept = crate::suites::util::expected_catalog().unwrap();
    let (now, kept) = (now.as_array().unwrap(), kept.as_array().unwrap());
    let other = now.iter().zip(kept).find(|(a, b)| a != b);
    assert!(
        now.len() == kept.len() && other.is_none(),
        "suites/mod_catalog.json is out of date (first other tool: {}): UPDATE_FIXTURES=1 CASE=accents cargo xtask test game",
        other.map_or_else(
            || "one added or gone".into(),
            |(a, _)| a["name"].to_string()
        )
    );
}
