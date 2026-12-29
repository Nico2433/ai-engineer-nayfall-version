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

#[test]
fn match_meets_rows() {
    let Some(lua) = lua52() else {
        assert!(
            std::env::var_os("CI").is_none_or(|v| v.is_empty()),
            "no Lua 5.2 for the rows: rust/tools/lua52.sh builds it"
        );
        println!("NOT CHECKED, no Lua 5.2 for the rows: rust/tools/lua52.sh builds it");
        return;
    };
    let out = Command::new(lua)
        .arg("rust/crates/xtask/rows/match.lua")
        .current_dir(crate::server::root())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
