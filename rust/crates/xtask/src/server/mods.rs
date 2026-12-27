//! The mods a test server is given.
use super::*;

/// Mods that ship with the game: never looked for as zips.
pub(super) const BUILT_IN: [&str; 6] = [
    "base",
    "core",
    "space-age",
    "quality",
    "elevated-rails",
    "recycler",
];

/// The name a dependency string requires, or None for optional ("?", "(?)"), incompatible ("!") and prefixed ones.
pub fn required_name(dep: &str) -> Option<String> {
    let d = dep.trim();
    if d.is_empty() || d.starts_with(['!', '?', '(', '+']) {
        return None;
    }
    let d = d.strip_prefix('~').unwrap_or(d).trim_start();
    let name = d.split(['<', '>', '=']).next()?.trim();
    (!name.is_empty()
        && name.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
    .then(|| name.to_string())
}

/// The zips in `dir` for `names` and every mod they require, by name (newest by sorted name). Throws when a required one is missing.
pub fn mod_zips(names: &[String], dir: &Path) -> R<Vec<(String, PathBuf)>> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|f| f.ends_with(".zip"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut found: Vec<(String, PathBuf)> = vec![];
    let mut wanted: std::collections::VecDeque<String> = names.iter().cloned().collect();
    while let Some(name) = wanted.pop_front() {
        if BUILT_IN.contains(&name.as_str()) || found.iter().any(|(n, _)| *n == name) {
            continue;
        }
        let file = files
            .iter()
            .rfind(|f| f.rfind('_').is_some_and(|i| f[..i] == name))
            .ok_or_else(|| {
                format!(
                    "Mod {name} isn't in {}: download it in game first",
                    dir.display()
                )
            })?;
        let path = dir.join(file);
        let mut f = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let info = zipread::info_json(&mut f).map_err(|e| format!("{}: {e}", path.display()))?;
        found.push((name, path));
        for dep in info["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if let Some(n) = required_name(dep) {
                wanted.push_back(n);
            }
        }
    }
    Ok(found)
}

pub(crate) fn copy_dir(from: &Path, to: &Path) -> R<()> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in std::fs::read_dir(from)
        .map_err(|e| format!("{}: {e}", from.display()))?
        .flatten()
    {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if e.file_type().map_err(|e| e.to_string())?.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        }
    }
    Ok(())
}

/// Every test server's copy of this tree's mod also walks `storage` every few ticks (net_storage.lua): a handler in the
/// mod's own files, so every peer that loads the copy registers it alike; what ships never has it. `STORAGE_NET=0` leaves it
/// out, to watch a test with the installed mod.
pub(super) fn net(folder: &Path) -> R<()> {
    if std::env::var_os("STORAGE_NET").is_some_and(|v| v == "0") {
        return Ok(());
    }
    let control = folder.join("control.lua");
    let mut text =
        std::fs::read_to_string(&control).map_err(|e| format!("{}: {e}", control.display()))?;
    text.push_str(include_str!("net_storage.lua"));
    std::fs::write(&control, text).map_err(|e| format!("{}: {e}", control.display()))
}

/// The embedded zip (what a player installs), unpacked into `mods` with the walk added.
pub(super) fn put_netted(mods: &Path) -> R<()> {
    let mut zip = std::io::Cursor::new(engineer_core::modinstall::MOD_ZIP);
    for e in zipread::entries(&mut zip)?
        .iter()
        .filter(|e| !e.name.ends_with('/'))
    {
        let to = mods.join(&e.name);
        let bytes = zipread::read(&mut zip, e, zipread::MAX_MEMBER)?;
        std::fs::create_dir_all(to.parent().expect("inside the mod's folder"))
            .and_then(|()| std::fs::write(&to, bytes))
            .map_err(|e| format!("{}: {e}", to.display()))?;
    }
    let name = engineer_core::modinstall::zip_name();
    net(&mods.join(name.trim_end_matches(".zip")))
}

/// Furnaces turned into assembling machines, as Krastorio 2 does: the same machine, but it takes nothing until its recipe is set. With
/// `RECIPE_FURNACES=1` every suite's server has it, so the whole base game's play can be run on them.
pub(super) fn recipe_furnaces_mod() -> (String, Vec<(String, String)>) {
    let name = "aie-test-recipe-furnaces";
    (
        name.into(),
        vec![
            (
                "info.json".into(),
                serde_json::json!({"name": name, "version": "1.0.0", "title": name, "author": "test",
                    "factorio_version": "2.1", "dependencies": ["base"]})
                .to_string(),
            ),
            (
                "data-updates.lua".into(),
                r#"for name, f in pairs(table.deepcopy(data.raw.furnace)) do
  local smelts = false
  for _, c in pairs(f.crafting_categories or {}) do if c == "smelting" then smelts = true end end
  if smelts then
    f.type, f.source_inventory_size, f.result_inventory_size = "assembling-machine", nil, nil
    data.raw.furnace[name] = nil
    data:extend({f})
  end
end
"#
                .into(),
            ),
        ],
    )
}

/// `mod(n)`, the one finder of the mod's modules: the `package.loaded` key (`<mod>/scripts/<path>.lua` today; a dotted
/// `scripts.<path>` too) whose path under `scripts` ends with `/n` (`n` may be a path suffix, `combat.defense` or
/// `combat/defense`), exactly one, else a Lua error naming `n`. Never picks by `pairs` order.
pub const MOD_PRELUDE: &str = "local function mod(n) n = n:gsub('%.', '/') local hit, c for k, v in pairs(package.loaded) do if type(k) == 'string' then local p = k:gsub('%.lua$', ''):gsub('%.', '/') if p:find('scripts/', 1, true) and p:sub(-#n - 1) == '/' .. n then c = (c or 0) + 1 hit = v end end end if c ~= 1 then error('mod(' .. n .. '): ' .. (c or 0) .. ' modules match') end return hit end local function all_modules() return package.loaded end";

pub(super) const MOD_MARK: &str = "/sc __ai-engineer-nayfall__ ";

/// A `/sc __ai-engineer-nayfall__ ...` command with `mod` defined in front of its code (unless the code defines its own).
pub(super) fn with_mod_prelude(text: &str) -> String {
    match text.strip_prefix(MOD_MARK) {
        Some(code) if !code.contains("local function mod(") => {
            format!("{MOD_MARK}{MOD_PRELUDE} {code}")
        }
        _ => text.to_string(),
    }
}

/// Keeps the CPU busy a few ms. A server idle between commands runs on a clocked-down core, where the same work takes several
/// times longer than in a game that keeps it awake: every command that times something spins first, in the same command.
const WARM: &str = "do local x = 0 for i = 1, 5000000 do x = x + i % 7 end end ";

/// `text` with the CPU warmed in front of its code, when it is Lua that times something.
pub(super) fn warmed(text: String) -> String {
    if !text.contains("helpers.create_profiler") {
        return text;
    }
    let mark = [MOD_MARK, "/sc "].into_iter().find(|m| text.starts_with(m));
    match mark {
        Some(mark) => format!("{mark}{WARM}{}", &text[mark.len()..]),
        None => text,
    }
}
