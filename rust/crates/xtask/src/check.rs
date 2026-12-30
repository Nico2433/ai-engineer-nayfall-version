//! `cargo xtask check` / `check-version`: the fast, non-interactive gate. No Factorio, model, credentials or personal mods folder.
//! Builds run `-j 2`, tests serially, each cargo step under a 4G memory cap (two rustc at once pass 2G on a build from nothing) with no swap (outside Cargo, see limits.rs).
use crate::{R, limits, server::root};
use std::io::Write;
use std::process::{Command, Stdio};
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

pub(crate) fn files_under(dir: &std::path::Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = crate::disk::entries(dir) else {
        return;
    };
    for (p, folder) in entries.iter() {
        if *folder {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            files_under(p, ext, out);
        } else if p.extension().is_some_and(|e| e == ext) {
            out.push(p.clone());
        }
    }
}

/// What Lua and Factorio define globally in every stage. Any other global a mod file names is a slip: a misspelling, a local used
/// above its declaration or a module never required (`util` is no global of the game's scripts), which is nil there and only
/// fails when that line runs. `collectgarbage` is left out on purpose: see mod/control.lua.
const LUA_GLOBALS: &[&str] = &[
    "_G",
    "assert",
    "bit32",
    "debug",
    "defines",
    "error",
    "getmetatable",
    "helpers",
    "ipairs",
    "load",
    "localised_print",
    "log",
    "math",
    "next",
    "pairs",
    "pcall",
    "print",
    "rawequal",
    "rawget",
    "rawlen",
    "rawset",
    "require",
    "select",
    "serpent",
    "setmetatable",
    "settings",
    "string",
    "table",
    "table_size",
    "tonumber",
    "tostring",
    "type",
    "xpcall",
];

/// What only the settings and data stages have besides.
const DATA_GLOBALS: &[&str] = &["data", "feature_flags", "mods"];

/// What only a running game has besides.
const GAME_GLOBALS: &[&str] = &[
    "commands",
    "game",
    "prototypes",
    "rcon",
    "remote",
    "rendering",
    "script",
    "storage",
];

/// Whether a mod file runs in the game (control.lua and what it requires) and not in the settings or data stage.
fn runs_in_game(shown: &str) -> bool {
    shown == "mod/control.lua"
        || (shown.starts_with("mod/scripts/") && !shown.ends_with("_data.lua"))
}

/// The undeclared globals in Lua 5.2's `luac -l` listing: (source line, name). A name past a function's 255th constant is put in a
/// register first (`LOADK r "name"`), and the `GETTABUP`/`SETTABUP` that uses it has that register where the key's constant was.
fn unknown_globals(listing: &str, in_game: bool) -> Vec<(String, String)> {
    let load = crate::js_regex!(r#"\sLOADK\s+(\d+)\s+-\d+\s*; "(\w+)""#);
    let access = crate::js_regex!(
        r#"\[(\d+)\]\s+([GS])ETTABUP\s+-?\d+\s+(-?\d+)\s+(-?\d+)\s*; _ENV(?: "(\w+)")?"#
    );
    let stage = if in_game { GAME_GLOBALS } else { DATA_GLOBALS };
    let mut registers: std::collections::HashMap<&str, &str> = Default::default();
    let mut out: Vec<(String, String)> = vec![];
    for line in listing.lines() {
        if let Some(c) = load.captures(line) {
            let (register, name) = (c.get(1).map(|m| m.as_str()), c.get(2).map(|m| m.as_str()));
            registers.extend(register.zip(name));
        }
        let Some(c) = access.captures(line) else {
            continue;
        };
        // (The key is `GETTABUP`'s third operand and `SETTABUP`'s second; below 0 it is a constant, named in the comment.)
        let key = if &c[2] == "G" { 4 } else { 3 };
        let name = if c[key].starts_with('-') {
            c.get(5).map(|m| m.as_str())
        } else {
            registers.get(&c[key]).copied()
        };
        if let Some(name) = name
            && !LUA_GLOBALS.contains(&name)
            && !stage.contains(&name)
        {
            let hit = (c[1].to_string(), name.to_string());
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

/// `luac -l -p` of a file, from the text already read.
fn compile(luac: &str, file: &std::path::Path) -> R<std::process::Output> {
    let failed = |e: std::io::Error| format!("{luac}: {e}");
    let source = crate::disk::bytes(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut child = Command::new(luac)
        .args(["-l", "-l", "-p", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    // (It reads the whole text before it says anything. One that stopped early says why itself.)
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&source);
    }
    child.wait_with_output().map_err(failed)
}

/// A file as Lua names it in an error: the end of a long path (LUA_IDSIZE).
fn chunk_name(file: &std::path::Path) -> String {
    let path = file.display().to_string();
    match path.len() {
        0..=59 => path,
        n => format!("...{}", String::from_utf8_lossy(&path.as_bytes()[n - 56..])),
    }
}

/// Factorio's Lua is 5.2: another version's compiler passes what the game can't load (`a // 2`) and refuses what it can, so only
/// 5.2's is used. Looked for as `luac5.2`, as `rust/tools/lua52.sh` builds it, and as `luac`. `Err`: what to do to have one.
fn luac() -> Result<String, String> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".cache")));
    let built = cache.map(|c| c.join("aie-lua/5.2.4/luac").display().to_string());
    let mut refused = vec![];
    for name in ["luac5.2".to_string()]
        .into_iter()
        .chain(built)
        .chain(["luac".to_string()])
    {
        let Ok(out) = Command::new(&name).arg("-v").output() else {
            continue;
        };
        let said = [out.stdout, out.stderr].concat();
        let said = String::from_utf8_lossy(&said);
        if said.starts_with("Lua 5.2") {
            return Ok(name);
        }
        refused.push(format!(
            "{name} is {}",
            said.split("  ").next().unwrap_or("").trim()
        ));
    }
    let found = if refused.is_empty() {
        "no luac here".to_string()
    } else {
        refused.join(", ")
    };
    Err(format!(
        "{found}: the game's Lua is 5.2. Run rust/tools/lua52.sh (builds it in ~/.cache), or install lua5.2"
    ))
}

/// Whether a Lua line (of `lua_lines`, outside the queue's two modules) uses the hand-crafting queue directly. (The rules below
/// read the same lines.)
fn crafting_outside_owner(shown: &str, line: &str) -> bool {
    if [
        "mod/scripts/crew/crafts.lua",
        "mod/scripts/core/handcraft.lua",
    ]
    .contains(&shown)
    {
        return false;
    }
    let code = line;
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

/// Whether a Lua line (of `lua_lines`) queues research: asks the force to, or writes its queue.
fn queues_research(line: &str) -> bool {
    line.contains("add_research(") || crate::js_regex!(r"research_queue=([^=]|$)").is_match(line)
}

/// Whether a Lua line puts together its own claims on the ground from the goals' areas (`production/claims.lua` keep_out).
fn claims_outside_owner(shown: &str, line: &str) -> bool {
    // (autopilot_claims' list is block_site's, another lane's file.)
    if [
        "mod/scripts/production/claims.lua",
        "mod/scripts/production/goals_index.lua",
        "mod/scripts/knowledge/goals_ledger.lua",
        "mod/scripts/auto/autopilot_claims.lua",
    ]
    .contains(&shown)
    {
        return false;
    }
    // (With cancelled ones, `true`, is another question: whose buildings stand there.)
    (line.contains("areas_on(") || line.contains("areas_near(")) && !line.contains(",true)")
}

/// Whether a Lua line looks for a shore for an offshore pump by itself (`fluid_line.pump_step`).
fn shore_outside_owner(shown: &str, line: &str) -> bool {
    !shown.starts_with("mod/scripts/production/fluid_line") && line.contains(".fluid_source_offset")
}

/// Whether a line walks every building an engineer ever put up (`rec.built`), its other planets' too, instead of asking core/built.lua
/// for those of the surface it stands on.
fn buildings_outside_owner(shown: &str, line: &str) -> bool {
    shown != "mod/scripts/core/built.lua"
        && !line.trim_start().starts_with("--")
        && crate::js_regex!(
            r"\b(pairs|next)\(\(?((rec|other|r|record|worker|engineer)|storage\.engineers\[[^\]]*\])\.built\b"
        )
        .is_match(line)
}

/// Whether a Lua line pauses a goal over a part a player took out by itself (parts.lua decides that): hands the status on or
/// gives it. What stays open: the status kept in a variable or a table first.
fn parts_outside_owner(shown: &str, line: &str) -> bool {
    shown != "mod/scripts/production/goals_parts.lua"
        && (line.contains(",\"PAUSED_BY_OWNER\"") || line.contains("status=\"PAUSED_BY_OWNER\""))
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
        concat!("k:find(\"", "scripts"),
        concat!("k:match(\"", "scripts"),
    ];
    let require = concat!("require(\"", "scripts.");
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
        let text = crate::disk::text(&f).map_err(|e| format!("{shown}: {e}"))?;
        for (number, line) in crate::text_views::shipped_lines(&shown, &text) {
            // (`package.loaded.__perf` is the perf harness's own data, not a module lookup.)
            let line = crate::text_views::lua_in_rust(line)
                .replace(concat!("package", ".loaded.__perf"), "");
            if line.contains(loaded) || finds.iter().any(|n| line.contains(n)) {
                bad.push(format!(
                    "{shown}:{number}: a hand-written module lookup (use mod(\"name\"))"
                ));
            }
            // (Lua sent to a running game can't `require`: Factorio allows it only while control.lua loads.)
            if line.contains(require) {
                bad.push(format!(
                    "{shown}:{number}: require in Lua run in a running game (use mod(\"name\"))"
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
    let mut all = lua.clone();
    files_under(&repo.join("mod"), "lua", &mut all);
    all.sort();
    all.dedup();
    let known = |name: &str| {
        if CORE_MODULES.contains(&name) {
            return None;
        }
        let Some(path) = name.strip_prefix("scripts.") else {
            return Some(format!(
                "require(\"{name}\") is neither scripts.<path> nor a core module ({})",
                CORE_MODULES.join(", ")
            ));
        };
        let dotted = !path.is_empty()
            && path.split('.').all(|s| {
                !s.is_empty() && s.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            });
        if !dotted {
            Some(format!("require(\"{name}\") is not scripts.<dotted.path>"))
        } else {
            (!scripts.join(path.replace('.', "/") + ".lua").is_file())
                .then(|| format!("require(\"{name}\"): no such file under mod/scripts"))
        }
    };
    for f in all {
        let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
        let text = crate::disk::text(&f).map_err(|e| format!("{shown}: {e}"))?;
        for (line, what) in crate::text_views::requires(&text, known) {
            bad.push(format!("{shown}:{line}: {what}"));
        }
    }

    // (d) no dead local functions.
    for f in &lua {
        let shown = f.strip_prefix(&repo).unwrap_or(f).display().to_string();
        let text = crate::disk::text(f).map_err(|e| format!("{shown}: {e}"))?;
        for (line, name) in unused_local_functions(&text) {
            bad.push(format!(
                "{shown}:{line}: local function {name} is never used"
            ));
        }
    }

    // (e) player-facing text is a locale key: every `{"ai-engineer….key"}` the scripts use is in locale.cfg, and the window's parts
    // (ui/gui_*.lua) set no literal caption or tooltip (symbols such as "+" are fine).
    let cfg = crate::disk::text(&repo.join("mod/locale/en/locale.cfg"))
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
    let mut all_lua = lua.clone();
    files_under(&repo.join("mod"), "lua", &mut all_lua);
    all_lua.sort();
    all_lua.dedup();
    for f in all_lua {
        let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
        let text = crate::disk::text(&f).map_err(|e| format!("{shown}: {e}"))?;
        for (line, key) in crate::text_views::locale_keys(&text) {
            if !keys.contains(&key) {
                bad.push(format!(
                    "{shown}:{line}: locale key {key} is not in locale.cfg"
                ));
            }
        }
        let gui = shown.starts_with("mod/scripts/ui/gui_");
        for (line, what) in crate::text_views::literal_texts(&text, gui) {
            bad.push(format!("{shown}:{line}: {what}"));
        }
    }
    // (f) the hand-crafting queue has one owner: crew/crafts.lua.
    let mut mod_lua = vec![];
    files_under(&repo.join("mod"), "lua", &mut mod_lua);
    let mod_lua_files = mod_lua.clone();
    let mut by_line = vec![];
    let tools = hints::tools()?;
    for f in mod_lua {
        let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
        let text = crate::disk::text(&f).map_err(|e| format!("{shown}: {e}"))?;
        // (A name for the thing written out, so that the owner rules below aren't passed by naming it first: alias.rs.)
        let lines = crate::text_views::lua_lines(&crate::alias::expand(&text));
        let radii = supply_names(&lines);
        for (i, line) in lines.iter().enumerate() {
            for why in hints::wrong(line, &tools) {
                bad.push(format!("{shown}:{}: {why}", i + 1));
            }
            if shore_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: where an offshore pump goes is fluid_line.pump_step's",
                    i + 1
                ));
            }
            if parts_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: what a player takes out of a goal is goals_parts.lua's",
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
            if supply_outside_owner(&shown, line, &radii) {
                bad.push(format!(
                    "{shown}:{}: whether a pole supplies something is knowledge/poles.lua's (supplies / supplier)",
                    i + 1
                ));
            }
            if pole_reach_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: how far a pole's wire or supply reaches is core/proto.lua's (wire_of / supply_of)",
                    i + 1
                ));
            }
            if crafting_outside_owner(&shown, line) {
                bad.push(format!(
                    "{shown}:{}: the hand-crafting queue belongs to crew/crafts.lua (order / busy / pending), its rules to core/handcraft.lua",
                    i + 1
                ));
            }
        }
        by_line.push((shown, lines));
    }
    bad.extend(kinds::problems(&by_line));
    let list = crate::disk::text(&repo.join(breaks::LIST))
        .map_err(|e| format!("{}: {e}", breaks::LIST))?;
    bad.extend(breaks::problems(&by_line, &list));
    bad.extend(crate::kept::reasonless(breaks::LIST, &list));
    bad.extend(searches::problems(&by_line, &searches::list()?));
    // (The research queue has two writers: what the engineer queues by itself, and what a player or the AI asks for.)
    for f in &mod_lua_files {
        let shown = f.strip_prefix(&repo).unwrap_or(f).display().to_string();
        if shown.ends_with("production/research_own.lua")
            || shown.ends_with("tool/tools_research.lua")
        {
            continue;
        }
        let text = crate::disk::text(f).map_err(|e| format!("{shown}: {e}"))?;
        for (i, line) in crate::text_views::lua_lines(&text).iter().enumerate() {
            if queues_research(line) {
                bad.push(format!(
                    "{shown}:{}: only production/research_own.lua queues research by itself",
                    i + 1
                ));
            }
        }
    }
    // (g) every mod file compiles under the game's Lua and names no global that nothing defines. Without that compiler this is
    // left out and said, except under CI, where it fails.
    let compiler = luac();
    if let Err(why) = &compiler
        && std::env::var_os("CI").is_some_and(|v| !v.is_empty())
    {
        bad.push(format!("the mod can't be compiled: {why}"));
    }
    if let Ok(luac) = &compiler {
        let mut files = vec![];
        files_under(&repo.join("mod"), "lua", &mut files);
        let mut idle = vec![];
        for f in files {
            let shown = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
            let out = compile(luac, &f)?;
            if !out.status.success() {
                let said = String::from_utf8_lossy(&out.stderr);
                bad.push(
                    said.trim()
                        .replacen("stdin:", &format!("{}:", chunk_name(&f)), 1),
                );
            }
            let listing = String::from_utf8_lossy(&out.stdout);
            if out.status.success() {
                let text = crate::disk::text(&f).map_err(|e| format!("{shown}: {e}"))?;
                let found = unused::never_read(&listing, &text);
                idle.extend(found.into_iter().map(|x| (shown.clone(), x.0, x.1, x.2)));
            }
            for (line, name) in unknown_globals(&listing, runs_in_game(&shown)) {
                bad.push(format!(
                    "{shown}:{line}: `{name}` is no local there and no global of Lua or of this stage of the game (a missing require?)"
                ));
            }
        }
        // (And no local that nothing reads, but those listed: check/unused.rs.)
        let list = crate::disk::text(&repo.join(unused::LIST))
            .map_err(|e| format!("{}: {e}", unused::LIST))?;
        bad.extend(unused::problems(&idle, &list));
    } else if let Err(why) = &compiler {
        println!("    NOT CHECKED, the mod wasn't compiled: {why}");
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
                    let text = crate::disk::text(&f).map_err(|e| format!("{shown}: {e}"))?;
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
    suites.extend(source("rust/crates/xtask/src", "lua", &|p| p)?);
    let recorded = crate::disk::text(&repo.join("rust/crates/xtask/fixtures/mod-api.json"))
        .map_err(|e| format!("mod-api.json: {e}"))?;
    let recorded = serde_json::from_str(&recorded).map_err(|e| format!("mod-api.json: {e}"))?;
    bad.extend(crate::lua_fields::missing(&modules, &suites, &recorded));
    bad.extend(
        crate::lua_fields::api_gone(&modules, &recorded)
            .into_iter()
            .map(|gone| format!("{gone} (meant to go? cargo xtask mod-api --write)")),
    );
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
    for line in crate::disk::merge_markers(&repo)? {
        bad.push(format!("merge marker left in {line}"));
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
    crate::kept::check()?;
    job_fields::check()?;
    crate::hands::check()?;
    crate::names::check()?;
    crate::standing::RULE.check()?;
    crate::goal_status::RULE.check()?;
    engines::check()?;
    changes::check()?;
    reasons::check()?;
    one_engine::check()?;
    one_matter::check()?;
    beside::check()?;
    app_engines::check()?;
    crate::defined::check()?;
    crate::copies::check()?;
    crate::twice::check()?;
    alike::check()?;
    crate::layers::check()?;
    crate::knot::check()?;
    crate::docs::check()?;
    run_step(
        "cargo fmt --all -- --check",
        cargo(&["fmt", "--all", "--", "--check"]),
    )?;
    // (Clippy type-checks every target as `cargo check` would, and lints on top.)
    run_step(
        "cargo clippy --workspace --all-targets --locked -- -D warnings",
        cargo(&[
            "clippy",
            "-j",
            "2",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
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
    match luac() {
        Ok(_) => println!("check: all steps passed"),
        Err(why) => println!("check: all steps passed EXCEPT the mod wasn't compiled: {why}"),
    }
    Ok(())
}

use poles::{pole_reach_outside_owner, sources_outside_owner, supply_names, supply_outside_owner};

mod alike;
pub mod app_engines;
pub mod beside;
mod breaks;
pub mod changes;
pub mod engines;
pub mod game_writes;
mod hints;
pub mod job_fields;
mod kinds;
pub mod one_engine;
pub mod one_matter;
mod poles;
pub mod reasons;
pub mod searches;
#[cfg(test)]
mod tests;
mod unused;
