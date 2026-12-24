//! `cargo xtask check` / `check-version`: the fast, non-interactive gate. No Factorio, model, credentials or personal mods folder.
//! Builds run `-j 2`, tests serially, each cargo step under a 4G memory cap (two rustc at once pass 2G on a build from nothing) with no swap (outside Cargo, see limits.rs).
use crate::{R, limits, server::root};
use std::process::Command;
use std::time::Instant;

fn run_step(name: &str, cmd: R<Command>) -> R<()> {
    let mut cmd = cmd?;
    println!("==> {name}");
    let started = Instant::now();
    let status = cmd
        .current_dir(root().join("rust"))
        .status()
        .map_err(|e| format!("{name}: {e}"))?;
    if !status.success() {
        return Err(format!("{name} failed ({status})"));
    }
    println!("    {name}: ok in {:.0}s", started.elapsed().as_secs_f64());
    Ok(())
}

fn cargo(args: &[&str]) -> R<Command> {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    limits::limited("4G", "cargo", &args)
}

/// mod/info.json is the version authority: rust/Cargo.toml and Cargo.lock must agree.
pub fn version() -> R<()> {
    let mut c = Command::new("bash");
    c.arg("tools/sync-version.sh").arg("--check");
    run_step("check-version", Ok(c))
}

/// Lua modules Factorio itself provides (a `require` of these is not a mod script).
const CORE_MODULES: &[&str] = &["util", "mod-gui", "silo-script"];

/// Rust files that may say how modules are found: the finder itself, the snapshot that lists them, and this check.
const FINDER_FILES: &[&str] = &[
    "xtask/src/server.rs",
    "xtask/src/server/mods.rs",
    "xtask/src/modapi.rs",
    "xtask/src/check.rs",
];

fn files_under(dir: &std::path::Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            files_under(&p, ext, out);
        } else if p.extension().is_some_and(|e| e == ext) {
            out.push(p);
        }
    }
}

/// What Lua and Factorio define globally (any stage). Any other global a mod file names is a slip: a misspelling, or a local used
/// above its declaration, which is nil there and only fails when that line runs. `collectgarbage` is left out on purpose: see mod/control.lua.
const LUA_GLOBALS: &[&str] = &[
    "_G",
    "assert",
    "bit32",
    "commands",
    "data",
    "debug",
    "defines",
    "error",
    "feature_flags",
    "game",
    "getmetatable",
    "helpers",
    "ipairs",
    "load",
    "localised_print",
    "log",
    "math",
    "mods",
    "next",
    "pairs",
    "pcall",
    "print",
    "prototypes",
    "rawequal",
    "rawget",
    "rawlen",
    "rawset",
    "rcon",
    "remote",
    "rendering",
    "require",
    "script",
    "select",
    "serpent",
    "setmetatable",
    "settings",
    "storage",
    "string",
    "table",
    "table_size",
    "tonumber",
    "tostring",
    "type",
    "util",
    "xpcall",
];

/// The undeclared globals in a `luac -l` listing: (source line, name).
fn unknown_globals(listing: &str) -> Vec<(String, String)> {
    let re = crate::js_regex!(r#"\[(\d+)\]\s+[GS]ETTABUP\s.*?; _ENV "(\w+)""#);
    let mut out: Vec<(String, String)> = vec![];
    for line in listing.lines() {
        if let Some(c) = re.captures(line)
            && !LUA_GLOBALS.contains(&&c[2])
        {
            let hit = (c[1].to_string(), c[2].to_string());
            if !out.contains(&hit) {
                out.push(hit);
            }
        }
    }
    out
}

/// Where a local, parameter or loop variable has the name of a module the file requires and a field of that module is then
/// used through it, inside its scope: (line, name, field). The module itself is out of reach there, so that's a nil value or
/// worse when it runs. The same name used for something else (`proto`, `enemies`) is left alone. `modules`: (name as
/// required, text). A scope is read by indentation: it ends at the first line indented less, or at its own `end`.
fn hidden_modules(text: &str, modules: &[(String, String)]) -> Vec<(usize, String, String)> {
    let require = crate::js_regex!(r#"(?m)^local (\w+) = require\("([\w.]+)"\)"#);
    let strings = crate::js_regex!(r#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"#);
    let binds = [
        crate::js_regex!(r"\blocal\s+([\w \t,]+?)\s*(?:=|$)"),
        crate::js_regex!(r"\blocal function (\w+)"),
        crate::js_regex!(r"\bfunction[\w \t.:]*\(([^)]*)\)"),
        crate::js_regex!(r"\bfor\s+([\w \t,]+?)\s*(?:=|\bin\b)"),
    ];
    let access = crate::js_regex!(r"\b(\w+)\.(\w+)");
    let field = crate::js_regex!(r"(?:\bM|\bfunction \w+)\.(\w+)");
    let fields: std::collections::HashMap<&str, std::collections::HashSet<&str>> = require
        .captures_iter(text)
        .filter_map(|c| {
            let (name, path) = (c.get(1)?.as_str(), c.get(2)?.as_str());
            let source = &modules.iter().find(|m| m.0 == path)?.1;
            let has = field.captures_iter(source).filter_map(|f| f.get(1));
            Some((name, has.map(|f| f.as_str()).collect()))
        })
        .collect();
    let lines: Vec<String> = text
        .lines()
        .map(|l| {
            let l = strings.replace_all(l, "\"\"");
            l.split("--").next().unwrap_or("").to_string()
        })
        .collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut out = vec![];
    for (i, line) in lines.iter().enumerate() {
        if require.is_match(text.lines().nth(i).unwrap_or("")) {
            continue;
        }
        let names = binds
            .iter()
            .flat_map(|re| re.captures_iter(line))
            .flat_map(|c| c.get(1).map_or("", |m| m.as_str()).split(','))
            .map(str::trim);
        let start = line.trim_start();
        let block = ["function", "local function", "for "]
            .iter()
            .any(|w| start.starts_with(w));
        for name in names {
            let Some(has) = fields.get(name) else {
                continue;
            };
            // (`local x = x.field()` still reads the module on its own line.)
            let own_line = block || line.contains("function");
            let scope = lines.iter().skip(i).take_while(|l| {
                l.trim().is_empty()
                    || indent(l) > indent(line)
                    || *l == line
                    || (indent(l) == indent(line) && !(block && l.trim_start().starts_with("end")))
            });
            let used = scope
                .enumerate()
                .skip(usize::from(!own_line))
                .flat_map(|(k, l)| access.captures_iter(l).map(move |c| (k, l, c)))
                .find(|(_, l, c)| {
                    let at = c.get(0).map_or(0, |m| m.start());
                    &c[1] == name && has.contains(&c[2]) && !l[..at].ends_with(['.', ':'])
                });
            if let Some((_, _, c)) = used {
                out.push((i + 1, name.to_string(), c[2].to_string()));
            }
        }
    }
    out
}

/// The Lua compiler, by any of the names distributions give it.
fn luac() -> Option<&'static str> {
    ["luac", "luac5.4", "luac5.3", "luac5.2"]
        .into_iter()
        .find(|n| {
            Command::new(n)
                .arg("-v")
                .output()
                .is_ok_and(|o| o.status.success())
        })
}

/// Whether a Lua line (outside the queue's two modules, outside a `--` comment) uses the hand-crafting queue directly.
fn crafting_outside_owner(shown: &str, line: &str) -> bool {
    if [
        "mod/scripts/job/crafts.lua",
        "mod/scripts/core/handcraft.lua",
    ]
    .contains(&shown)
    {
        return false;
    }
    let code = line.split("--").next().unwrap_or("");
    // (As members: a result field named `crafting_queue` is fine.)
    [
        concat!(".begin", "_crafting"),
        concat!(".cancel", "_crafting"),
        concat!(".crafting", "_queue"),
        concat!(".get_craftable", "_count"),
    ]
    .iter()
    .any(|n| code.contains(n))
        || crate::js_regex!(r"\brec\.crafting(_quiet)?(\s*,\s*[\w.]+)*\s*=([^=]|$)").is_match(code)
}

/// Whether a Lua line works out for itself whether a pole supplies something (`knowledge/poles.lua` supplies / supplier).
fn supply_outside_owner(shown: &str, line: &str) -> bool {
    // (The last two are other lanes' files: listed in docs/plans/one-owner.md until they call the owner.)
    if [
        "mod/scripts/knowledge/poles.lua",
        "mod/scripts/combat/arms.lua",
        "mod/scripts/production/block_poles.lua",
    ]
    .contains(&shown)
    {
        return false;
    }
    let code = line.split("--").next().unwrap_or("");
    crate::js_regex!(r"get_supply_area_distance\([^)]*\)\s*\+|overlaps\(.*box_(at|around)\([^()]*,\s*(reach|supply)\)|math\.abs\(.*<=?\s*\(?[\w.]*supply")
        .is_match(code)
}

/// Whether a Lua line writes its own list of what makes electricity (`knowledge/poles.lua` SOURCES).
fn sources_outside_owner(shown: &str, line: &str) -> bool {
    // (block_build is another lane's file: listed in docs/plans/one-owner.md.)
    if [
        "mod/scripts/knowledge/poles.lua",
        "mod/scripts/production/block_build.lua",
    ]
    .contains(&shown)
    {
        return false;
    }
    let code = line.split("--").next().unwrap_or("");
    crate::js_regex!(r#""(generator|solar-panel|burner-generator|electric-energy-interface)",\s*"(solar-panel|burner-generator|electric-energy-interface)""#)
        .is_match(code)
}

/// Whether a Lua line puts together its own claims on the ground from the goals' areas (`production/claims.lua` keep_out).
fn claims_outside_owner(shown: &str, line: &str) -> bool {
    // (autopilot_claims' list is block_site's, another lane's file.)
    if [
        "mod/scripts/production/claims.lua",
        "mod/scripts/production/goals_index.lua",
        "mod/scripts/auto/autopilot_claims.lua",
    ]
    .contains(&shown)
    {
        return false;
    }
    let code = line.split("--").next().unwrap_or("");
    // (With cancelled ones, `true`, is another question: whose buildings stand there.)
    (code.contains("areas_on(") || code.contains("areas_near(")) && !code.contains(", true)")
}

/// Whether a Lua line looks for a shore for an offshore pump by itself (`fluid_line.pump_step`).
fn shore_outside_owner(shown: &str, line: &str) -> bool {
    !shown.starts_with("mod/scripts/production/fluid_line")
        && line
            .split("--")
            .next()
            .unwrap_or("")
            .contains(".fluid_source_offset")
}

/// Whether a line walks every building an engineer ever put up (`rec.built`), its other planets' too, instead of asking core/built.lua
/// for those of the surface it stands on.
fn buildings_outside_owner(shown: &str, line: &str) -> bool {
    shown != "mod/scripts/core/built.lua"
        && !line.trim_start().starts_with("--")
        && crate::js_regex!(r"\b(pairs|next)\(\(?(rec|other)\.built\b").is_match(line)
}

/// Whether a Lua line pauses a goal over a part a player took out by itself (parts.lua decides that).
fn parts_outside_owner(shown: &str, line: &str) -> bool {
    shown != "mod/scripts/production/parts.lua"
        && line
            .split("--")
            .next()
            .unwrap_or("")
            .contains(", \"PAUSED_BY_OWNER\"")
}

/// The `local function`s whose name stands nowhere else in the file: (line, name). A mention in a comment or a string counts
/// as a use, so nothing live is ever named.
fn unused_local_functions(text: &str) -> Vec<(usize, String)> {
    let mut words: std::collections::BTreeMap<&str, usize> = Default::default();
    for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        *words.entry(word).or_default() += 1;
    }
    text.lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let name = line.trim_start().strip_prefix("local function ")?;
            let name = name.split('(').next()?.trim();
            (words.get(name) == Some(&1)).then(|| (i + 1, name.to_string()))
        })
        .collect()
}

/// Rules the mod's layout and the harness rely on (no Factorio): no hand-written module lookups in the harness, unique file
/// basenames under mod/scripts (the harness finds a module by its basename), none named like a folder there, one `require` form, and
/// no merge markers in any tracked file.
pub fn mod_rules() -> R<()> {
    println!("==> mod layout rules");
    let repo = root();
    let mut bad: Vec<String> = vec![];

    // (a) the harness finds modules with `mod("name")` only.
    let loaded = concat!("package", ".loaded");
    let finds = [
        concat!("k:find(\"scripts", ""),
        concat!("k:find('scripts", ""),
        concat!("k:match(\"scripts", ""),
        concat!("k:match('scripts", ""),
    ];
    let mut rs = vec![];
    files_under(&repo.join("rust/crates"), "rs", &mut rs);
    for f in rs {
        let shown = f
            .strip_prefix(repo.join("rust/crates"))
            .unwrap_or(&f)
            .display()
            .to_string();
        if FINDER_FILES.contains(&shown.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{shown}: {e}"))?;
        for (i, line) in text.lines().enumerate() {
            // (`package.loaded.__perf` is the perf harness's own data, not a module lookup.)
            let line = &line.replace(concat!("package", ".loaded.__perf"), "");
            if line.contains(loaded) || finds.iter().any(|n| line.contains(n)) {
                bad.push(format!(
                    "{shown}:{}: a hand-written module lookup (use mod(\"name\"))",
                    i + 1
                ));
            }
            // (Lua sent to a running game can't `require`: Factorio allows it only while control.lua loads.)
            if line.contains(concat!("require(\"scripts", "."))
                || line.contains(concat!("require('scripts", "."))
            {
                bad.push(format!(
                    "{shown}:{}: require in Lua run in a running game (use mod(\"name\"))",
                    i + 1
                ));
            }
        }
    }

    // (b) basenames.
    let scripts = repo.join("mod/scripts");
    let mut lua = vec![];
    files_under(&scripts, "lua", &mut lua);
    let mut seen: std::collections::BTreeMap<String, String> = Default::default();
    let mut folders: std::collections::BTreeSet<String> = Default::default();
    for f in &lua {
        let rel = f.strip_prefix(&scripts).unwrap_or(f);
        let stem = f
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Some(prev) = seen.insert(stem.clone(), rel.display().to_string()) {
            bad.push(format!(
                "mod/scripts: two files named {stem}.lua: {prev} and {}",
                rel.display()
            ));
        }
        for d in rel.parent().into_iter().flat_map(|p| p.components()) {
            folders.insert(d.as_os_str().to_string_lossy().to_string());
        }
    }
    for stem in seen.keys().filter(|s| folders.contains(*s)) {
        bad.push(format!("mod/scripts: {stem}.lua has the name of a folder"));
    }

    // (c) requires.
    let re = crate::js_regex!(r#"\brequire\s*(\(?)\s*(["'])([^"']+)["']"#);
    let mut all = lua.clone();
    files_under(&repo.join("mod"), "lua", &mut all);
    all.sort();
    all.dedup();
    for f in all {
        let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{shown}: {e}"))?;
        for (i, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("--") {
                continue;
            }
            for c in re.captures_iter(line) {
                let name = &c[3];
                let at = format!("{shown}:{}", i + 1);
                if &c[1] != "(" {
                    bad.push(format!("{at}: require without parentheses"));
                } else if CORE_MODULES.contains(&name) {
                } else if let Some(path) = name.strip_prefix("scripts.") {
                    let ok = !path.is_empty()
                        && path.split('.').all(|s| {
                            !s.is_empty()
                                && s.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
                        });
                    if !ok {
                        bad.push(format!(
                            "{at}: require(\"{name}\") is not scripts.<dotted.path>"
                        ));
                    } else if !scripts.join(path.replace('.', "/") + ".lua").is_file() {
                        bad.push(format!(
                            "{at}: require(\"{name}\"): no such file under mod/scripts"
                        ));
                    }
                } else {
                    bad.push(format!("{at}: require(\"{name}\") is neither scripts.<path> nor a core module ({})", CORE_MODULES.join(", ")));
                }
            }
        }
    }

    // (d) no dead local functions.
    for f in &lua {
        let shown = f.strip_prefix(&repo).unwrap_or(f).display().to_string();
        let text = std::fs::read_to_string(f).map_err(|e| format!("{shown}: {e}"))?;
        for (line, name) in unused_local_functions(&text) {
            bad.push(format!(
                "{shown}:{line}: local function {name} is never used"
            ));
        }
    }

    // (e) player-facing text is a locale key: every `{"ai-engineer….key"}` the scripts use is in locale.cfg, and the window's parts
    // (ui/gui_*.lua) set no literal caption or tooltip (symbols such as "+" are fine).
    let cfg = std::fs::read_to_string(repo.join("mod/locale/en/locale.cfg"))
        .map_err(|e| format!("mod/locale/en/locale.cfg: {e}"))?;
    let mut keys: std::collections::BTreeSet<String> = Default::default();
    let mut section = String::new();
    for line in cfg.lines() {
        if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = s.to_string();
        } else if let Some((k, _)) = line.split_once('=') {
            keys.insert(format!("{section}.{}", k.trim()));
        }
    }
    let key_re = crate::js_regex!(r#"\{\s*"(ai-engineer[a-z-]*\.[a-z0-9-]+)""#);
    let literal_re = crate::js_regex!(r#"\b(caption|tooltip)\s*=\s*"[^"+\-]"#);
    let mut all_lua = lua.clone();
    files_under(&repo.join("mod"), "lua", &mut all_lua);
    all_lua.sort();
    all_lua.dedup();
    for f in all_lua {
        let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{shown}: {e}"))?;
        let in_gui = shown.starts_with("mod/scripts/ui/gui_");
        for (i, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("--") {
                continue;
            }
            for c in key_re.captures_iter(line) {
                if !keys.contains(&c[1]) {
                    bad.push(format!(
                        "{shown}:{}: locale key {} is not in locale.cfg",
                        i + 1,
                        &c[1]
                    ));
                }
            }
            if in_gui && literal_re.is_match(line) {
                bad.push(format!(
                    "{shown}:{}: literal caption/tooltip (use a locale key)",
                    i + 1
                ));
            }
        }
    }
    // (f) the hand-crafting queue has one owner: job/crafts.lua.
    let mut mod_lua = vec![];
    files_under(&repo.join("mod"), "lua", &mut mod_lua);
    for f in mod_lua {
        let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
        let text = std::fs::read_to_string(&f).map_err(|e| format!("{shown}: {e}"))?;
        for (i, line) in text.lines().enumerate() {
            if shore_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: where an offshore pump goes is fluid_line.pump_step's",
                    i + 1
                ));
            }
            if parts_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: what a player takes out of a goal is parts.lua's",
                    i + 1
                ));
            }
            if buildings_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: a walk over the buildings of every planet: core/built.lua gives this one's (here / of), or all by name (everywhere)",
                    i + 1
                ));
            }
            if claims_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: whose ground is taken is production/claims.lua's (keep_out)",
                    i + 1
                ));
            }
            if sources_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: what makes electricity is one list, knowledge/poles.lua SOURCES",
                    i + 1
                ));
            }
            if supply_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: whether a pole supplies something is knowledge/poles.lua's (supplies / supplier)",
                    i + 1
                ));
            }
            if crafting_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: the hand-crafting queue belongs to job/crafts.lua (order / busy / pending), its rules to core/handcraft.lua",
                    i + 1
                ));
            }
        }
    }
    // (g) every mod file compiles and names no global that nothing defines (needs luac; said when there is none).
    if let Some(luac) = luac() {
        let mut files = vec![];
        files_under(&repo.join("mod"), "lua", &mut files);
        for f in files {
            let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
            let out = Command::new(luac)
                .args(["-l", "-p"])
                .arg(&f)
                .output()
                .map_err(|e| format!("{luac}: {e}"))?;
            if !out.status.success() {
                bad.push(String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
            for (line, name) in unknown_globals(&String::from_utf8_lossy(&out.stdout)) {
                bad.push(format!(
                    "{shown}:{line}: `{name}` is no local there and no global of Lua or Factorio"
                ));
            }
        }
    } else {
        println!("    (no luac here: undeclared globals not checked)");
    }
    // (h) no read of a field that no module defines (lua_fields.rs), in the mod or in the Lua the suites send.
    let source =
        |dir: &str, ext: &str, name: &dyn Fn(String) -> String| -> R<Vec<(String, String)>> {
            let mut files = vec![];
            files_under(&repo.join(dir), ext, &mut files);
            files.sort();
            files
                .into_iter()
                .map(|f| {
                    let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
                    let text = std::fs::read_to_string(&f).map_err(|e| format!("{shown}: {e}"))?;
                    Ok((name(shown), text))
                })
                .collect()
        };
    let modules = source("mod", "lua", &|p| {
        p.trim_start_matches("mod/")
            .trim_end_matches(".lua")
            .replace('/', ".")
    })?;
    let mut suites = source("rust/crates/xtask/src", "rs", &|p| p)?;
    suites.retain(|(p, _)| !p.ends_with("lua_fields.rs"));
    bad.extend(crate::lua_fields::missing(&modules, &suites));
    bad.extend(crate::lua_fields::unlisted(&modules));
    // (i) no name that hides a required module the file then uses through it.
    for (module, text) in &modules {
        for (line, name, used) in hidden_modules(text, &modules) {
            bad.push(format!(
                "mod/{}.lua:{line}: `{name}` hides the required module, and `{name}.{used}` is used in its scope",
                module.replace('.', "/")
            ));
        }
    }
    // (j) no conflict markers of a half-done merge, in any tracked text file.
    let tracked = std::process::Command::new("git")
        .args(["grep", "-nIE", "^(<{7}|>{7}) "])
        .current_dir(&repo)
        .output();
    if let Ok(out) = tracked {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            bad.push(format!("merge marker left in {line}"));
        }
    }
    if !bad.is_empty() {
        return Err(format!(
            "mod layout rules: {} problem(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    mod layout rules: ok");
    Ok(())
}

pub fn all() -> R<()> {
    version()?;
    mod_rules()?;
    crate::size::check()?;
    crate::copies::check()?;
    crate::twice::check()?;
    crate::docs::check()?;
    run_step(
        "cargo fmt --all -- --check",
        cargo(&["fmt", "--all", "--", "--check"]),
    )?;
    run_step(
        "cargo check --workspace --all-targets --locked",
        cargo(&[
            "check",
            "-j",
            "2",
            "--workspace",
            "--all-targets",
            "--locked",
        ]),
    )?;
    run_step(
        "cargo test --workspace --locked -- --test-threads=1",
        cargo(&[
            "test",
            "-j",
            "2",
            "--workspace",
            "--locked",
            "--",
            "--test-threads=1",
        ]),
    )?;
    println!("check: all steps passed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        buildings_outside_owner, crafting_outside_owner, hidden_modules, unknown_globals,
        unused_local_functions,
    };

    #[test]
    fn a_local_function_nothing_names_is_told() {
        let lua = "local function a() end\nlocal function ab() return a() end\n  local function c() return c() end\n";
        assert_eq!(unused_local_functions(lua), [(2, "ab".to_string())]);
    }

    #[test]
    fn a_name_nothing_declares_is_told_with_its_line() {
        let listing = "\t12\t[43]\tGETTABUP \t12 0 5\t; _ENV \"own_chest\"\n\t13\t[44]\tGETTABUP \t12 0 5\t; _ENV \"game\"\n\t14\t[45]\tSETTABUP \t0 1 2\t; _ENV \"count\"\n";
        assert_eq!(
            unknown_globals(listing),
            [
                ("43".to_string(), "own_chest".to_string()),
                ("45".to_string(), "count".to_string())
            ]
        );
    }

    #[test]
    fn a_name_that_hides_a_module_then_used_through_it_is_told() {
        let modules = [(
            "scripts.poles".to_string(),
            "local M = {}\nfunction M.way() end\nM.usable = 1\nreturn M\n".to_string(),
        )];
        let bug = "local poles = require(\"scripts.poles\")\nlocal function step(e)\n  local u = poles.usable\n  local poles = {}\n  if u then\n    return poles.way(e, u)\n  end\nend\n";
        assert_eq!(
            hidden_modules(bug, &modules),
            [(4, "poles".to_string(), "way".to_string())]
        );
        // The same name for something else, the module before and after it, and in a string or a comment.
        let harmless = "local poles = require(\"scripts.poles\")\nfunction M.a(poles)\n  return poles.name -- poles.way\nend\nlocal function b()\n  for _, poles in pairs({}) do\n    print(\"poles.way\", poles.x, b.poles.way)\n  end\n  return poles.way()\nend\n";
        assert_eq!(hidden_modules(harmless, &modules), []);
    }

    #[test]
    fn walking_every_planets_buildings_is_built_luas() {
        let walks = [
            "for u, x in pairs(rec.built or {}) do",
            "local _, x = next(other.built)",
        ];
        assert!(
            walks
                .iter()
                .all(|l| buildings_outside_owner("mod/scripts/a.lua", l))
        );
        assert!(!buildings_outside_owner(
            "mod/scripts/core/built.lua",
            walks[0]
        ));
        assert!(!buildings_outside_owner(
            "mod/scripts/a.lua",
            "if (rec.built or {})[unit] == m then pairs(rec.built_info) end"
        ));
    }

    #[test]
    fn hand_crafting_calls_belong_to_crafts_lua() {
        let call = concat!("e.begin", "_crafting{recipe = r}");
        assert!(crafting_outside_owner(
            "mod/scripts/job/kind_craft.lua",
            call
        ));
        assert!(crafting_outside_owner(
            "mod/scripts/crew/roster.lua",
            concat!("e.cancel", "_crafting{index = 1}")
        ));
        assert!(!crafting_outside_owner("mod/scripts/job/crafts.lua", call));
        for code in [
            concat!("if e.crafting", "_queue_size > 0 then"),
            concat!("e.get_craftable", "_count(n)"),
            "rec.crafting = true",
            "rec.job, rec.crafting, rec.died_on = nil, false, x",
        ] {
            assert!(
                crafting_outside_owner("mod/scripts/combat/storm.lua", code),
                "{code}"
            );
        }
        for code in [
            "if rec.crafting == true then",
            "crafting = (rec and rec.crafting) or nil,",
            "crafting_queue = crafts.size(rec),",
        ] {
            assert!(
                !crafting_outside_owner("mod/scripts/net/bridge_ops.lua", code),
                "{code}"
            );
        }
        let comment = concat!("-- queued with begin", "_crafting");
        assert!(!crafting_outside_owner(
            "mod/scripts/job/kind_craft.lua",
            comment
        ));
    }
}
