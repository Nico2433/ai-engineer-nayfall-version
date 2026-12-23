//! Characterization of a 0.2.40 save, and the migration that keeps it working.
//!
//! 1. A save is built by the 0.2.40 mod itself (`OLD_REF`'s mod/ folder, taken from git): two owners (the test owner 0 and owner 7),
//!    each with a running job, goals, pings and pending events, one with a task queue, shared chat lines, a pairing code waiting, two
//!    paired apps with published models, a model request, a walk whose path request is still outstanding when the game is saved, and a
//!    tick-paused save.
//! 2. It is loaded by the mod under test (`MOD=old` loads it with 0.2.40 again: the characterization checks itself against the code it
//!    describes), with a newer version number, so on_configuration_changed runs as it does for a real update. What is checked is what
//!    an owner sees: the same engineers, kits, goals, queue, chat, pings, pairing and event cursors, jobs that go on to their ends,
//!    protocol answers shaped as `rust/crates/xtask/fixtures/protocol-8.json` (`protocol-6.json` with `MOD=old`) says, and one-engineer
//!    regressions (death and respawn, research, tasks).
//! 3. The result is saved and loaded under yet another version: nothing changes (the migration is idempotent).
//!
//! An `OLD_REF` from before the mod's rename is made loadable as the current mod (`adopt_current_name`): info.json name and title,
//! and `__ai-engineer__` paths in its Lua, are rewritten to the current ones, so the save loads under the same mod name.
//!
//! `UPDATE_FIXTURES=1` rewrites the fixture: an explicit act, never a parity step. `KEEP_SAVES=1` keeps the two saves under `.local/`.
//! An `OLD_REF` of a later release (its saves have engineer ids, several per player) is built and checked by `migration_recent.rs`.
//! The state is read through `snap()` below, which understands both storage shapes (an engineer's key is its `id` when it has one,
//! else its owner), so the same assertions hold before and after the migration.
use super::util::{Feed, LUA_OWN_GOALS, PRELUDE, list, listy, num, und, undefined};
use crate::cleanup::remove_scratch;
use crate::game::ToolResult;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, exclusive_dir, private_dir, root};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

const SNAP: &str = concat!(
    "local function snap() ",
    "local out = {engineers = {}, goals = {}, tasks = {}, chat = {}, status = {}, pings = {}, keep_busy = {}, options = storage.options, ",
    "apps = storage.apps, app_pairing = storage.app_pairing, pairing = {}, models = {}, session = storage.session, pairing_seq = storage.pairing_seq} ",
    "for k, rec in pairs(storage.engineers) do ",
    "local key = rec.id or k local o = tostring(rec.owner) local e = rec.entity local kit = {} ",
    "if e and e.valid then for _, inv in ipairs({defines.inventory.character_main, defines.inventory.character_guns, defines.inventory.character_ammo}) do ",
    "for _, s in ipairs(e.get_inventory(inv).get_contents()) do kit[s.name] = (kit[s.name] or 0) + s.count end end end ",
    "out.engineers[o] = {name = rec.name, unit = (e and e.valid) and e.unit_number or nil, kit = kit, kit_given = rec.kit_given == true, has_entity = (e and e.valid) or false} ",
    "local gl = {} for _, g in ipairs(own_goals((storage.goals or {})[key])) do gl[#gl + 1] = {id = g.id, item = g.item, origin = g.origin} end out.goals[o] = gl ",
    "local tl = {} for _, t in ipairs(((storage.tasks or {})[key] or {}).list or {}) do tl[#tl + 1] = {id = t.id, title = t.title, tool = t.tool} end out.tasks[o] = tl ",
    "out.chat[o] = (storage.chat_log or {})[key] or {} ",
    "out.status[o] = (storage.status or {})[key] ",
    "local pl = {} for _, p in ipairs((storage.pings or {})[key] or {}) do pl[#pl + 1] = {by = p.by, x = p.x, y = p.y} end out.pings[o] = pl ",
    "out.keep_busy[o] = ((storage.keep_busy or {})[key] == true) ",
    "end ",
    "for code, p in pairs(storage.pairing) do out.pairing[code] = p.app end ",
    "out.paths = {} for req, r in pairs(storage.path_requests) do out.paths[tostring(req)] = tostring(r.owner) end ",
    "out.turn = {} for _, x in ipairs((storage.outpost_turn or {q = {}}).q) do out.turn[#out.turn + 1] = {x[1], x[2]} end ",
    "for app, m in pairs(storage.models or {}) do local c = {} for _, x in ipairs(m.catalog or {}) do c[#c + 1] = x.name end out.models[app] = {catalog = c, active = m.default or m.active, request = m.request and m.request.name or nil} end ",
    "return out end",
);

const IDENTITY: &str = concat!(
    "local o = {schema = storage.schema, next = storage.next_engineer, e = {}} for k, r in pairs(storage.engineers) do o.e[#o.e + 1] = {key = k, id = r.id, owner = r.owner, number = r.number} end ",
    "table.sort(o.e, function(x, y) return x.key < y.key end) rcon.print(helpers.table_to_json(o))",
);

pub async fn run() -> R<()> {
    let old_ref = std::env::var("OLD_REF")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "a05b0b3".into()); // the commit whose mod/ is 0.2.40
    let load_old = std::env::var("MOD").is_ok_and(|v| v == "old");
    let built = std::cell::RefCell::new(None);
    let checked = std::cell::RefCell::new(None);
    with_session("migration", async |s: &Session| {
        // (Everything that touches disk or git is under the shared lock: the old mod's cache, the saves.)
        let top = root();
        let old_mod = old_mod_dir(&top, &private_dir(&[".local", "old-mod"])?, &old_ref)?;
        // (A later release than the 0.2.40 this file knows: its saves have another shape.)
        let info = std::fs::read_to_string(old_mod.join("info.json")).map_err(|e| e.to_string())?;
        if !info.contains("\"0.2.40\"") {
            return super::migration_recent::run(s, old_mod, &old_ref).await;
        }
        let local = private_dir(&[".local"])?;
        let (save1, save2) = (
            local.join("migration-save-1.zip"),
            local.join("migration-save-2.zip"),
        );
        let keep = std::env::var_os("KEEP_SAVES").is_some();
        let _remove = RemoveOnDrop(if keep {
            vec![]
        } else {
            vec![save1.clone(), save2.clone()]
        });
        let fixture = top.join("rust/crates/xtask/fixtures").join(if load_old {
            "protocol-6.json"
        } else {
            "protocol-8.json"
        });
        let ctx = Ctx {
            load_old,
            old_mod,
            fixture,
            save1,
            save2,
        };
        // 1. Build the 0.2.40 save.
        let mut o = StartOptions::port(ports::MIGRATION);
        o.mod_dir = Some(ctx.old_mod.clone());
        s.server(o, async |server: &Server| {
            *built.borrow_mut() = Some(build(server, &ctx).await?);
            Ok(())
        })
        .await?;
        // 2. Load it and check what an owner sees.
        let mut o = StartOptions::port(ports::MIGRATION_2);
        o.save = Some(ctx.save1.clone());
        if ctx.load_old {
            o.mod_dir = Some(ctx.old_mod.clone());
            o.mod_version = Some("0.2.41".into());
        }
        let b = built.borrow().clone().expect("built");
        s.server(o, async |server: &Server| {
            *checked.borrow_mut() = Some(check(server, &ctx, &b).await?);
            Ok(())
        })
        .await?;
        // 3. Loading the result again under another version changes nothing.
        let mut o = StartOptions::port(ports::MIGRATION_3);
        o.save = Some(ctx.save2.clone());
        if ctx.load_old {
            o.mod_dir = Some(ctx.old_mod.clone());
        }
        o.mod_version = Some(if ctx.load_old { "0.2.42" } else { "0.2.43" }.into());
        let (first, ident) = checked.borrow().clone().expect("checked");
        s.server(o, async |server: &Server| {
            again(server, &ctx, &first, &ident).await
        })
        .await?;
        println!(
            "Migration test passed ({}).",
            if ctx.load_old {
                "0.2.40 loading its own save"
            } else {
                "current mod loading a 0.2.40 save"
            }
        );
        Ok(())
    })
    .await
}

struct RemoveOnDrop(Vec<PathBuf>);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        for f in &self.0 {
            let _ = std::fs::remove_file(f);
        }
    }
}

struct Ctx {
    load_old: bool,
    old_mod: PathBuf,
    fixture: PathBuf,
    save1: PathBuf,
    save2: PathBuf,
}

#[derive(Clone)]
struct Built {
    before: Value,
    outstanding: f64,
    pre_a: Vec<Value>,
    pre_b: Vec<Value>,
}

/// The old release's `mod/` folder, taken from git once and kept under `<cache>/<commit id>/mod`. The reference is resolved to a
/// commit id first (`git rev-parse --verify <ref>^{commit}`), so what names the cache is 40 hex digits and never the reference's own
/// text (no dots, no slashes). The archive is extracted into a directory made exclusively inside the cache and published by one
/// rename only after it checked out; nothing that already exists is ever removed (only the temporary directory this call made).
pub fn old_mod_dir(top: &Path, cache: &Path, reference: &str) -> R<PathBuf> {
    if reference.is_empty()
        || reference.starts_with('-')
        || !reference
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/-".contains(c))
    {
        return Err(format!("OLD_REF {reference:?} isn't a plain git reference"));
    }
    let resolved = std::process::Command::new("git")
        .args([
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{reference}^{{commit}}"),
        ])
        .current_dir(top)
        .output()
        .map_err(|e| format!("git rev-parse: {e}"))?;
    let id = String::from_utf8_lossy(&resolved.stdout).trim().to_string();
    if !resolved.status.success() || id.len() != 40 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!(
            "OLD_REF {reference:?} isn't a commit of this repository"
        ));
    }
    let published = cache.join(&id);
    if published.join("mod").join("info.json").exists() {
        return finish_old_mod(&published, reference, &id);
    }
    let temp = exclusive_dir(cache, ".extracting")?;
    let extracted = extract_mod(top, &id, &temp).and_then(|_| {
        if temp.join("mod").join("info.json").exists() {
            Ok(())
        } else {
            Err(format!("{id} has no mod/info.json"))
        }
    });
    if let Err(e) = extracted {
        let _ = remove_scratch(&temp); // (our own directory, made a moment ago)
        return Err(e);
    }
    match std::fs::rename(&temp, &published) {
        Ok(()) => {}
        // Someone published the same commit first: theirs is as good, ours goes.
        Err(_) if published.join("mod").join("info.json").exists() => {
            let _ = remove_scratch(&temp);
        }
        Err(e) => {
            let _ = remove_scratch(&temp);
            return Err(format!("publishing {}: {e}", published.display()));
        }
    }
    finish_old_mod(&published, reference, &id)
}

fn extract_mod(top: &Path, id: &str, into: &Path) -> R<()> {
    let mut git = std::process::Command::new("git")
        .args(["archive", id, "mod"])
        .current_dir(top)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("git archive: {e}"))?;
    let tar = std::process::Command::new("tar")
        .arg("-x")
        .arg("-C")
        .arg(into)
        .stdin(git.stdout.take().expect("piped"))
        .status()
        .map_err(|e| format!("tar: {e}"))?;
    let archived = git.wait().map_err(|e| e.to_string())?;
    if archived.success() && tar.success() {
        Ok(())
    } else {
        Err(format!(
            "couldn't extract mod/ of {id} (git archive {archived}, tar {tar})"
        ))
    }
}

fn finish_old_mod(published: &Path, reference: &str, id: &str) -> R<PathBuf> {
    let mod_dir = published.join("mod");
    adopt_current_name(&mod_dir)?;
    let info: Value = serde_json::from_str(
        &std::fs::read_to_string(mod_dir.join("info.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "old mod {reference} ({}): version {}",
        &id[..10],
        info["version"]
    );
    Ok(mod_dir)
}

/// An old ref from before the rename (info.json name `ai-engineer`) is made loadable as the current mod: its info.json `name` and
/// `title` become the current ones and every `__ai-engineer__` path in its Lua files becomes `__ai-engineer-nayfall__`, so the save
/// it makes loads under the same mod name and exercises the migration. Idempotent (a ref already named so is left alone).
fn adopt_current_name(mod_dir: &Path) -> R<()> {
    let current: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("mod/info.json")).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let info_path = mod_dir.join("info.json");
    let mut info: Value =
        serde_json::from_str(&std::fs::read_to_string(&info_path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    if info["name"] == current["name"] {
        return Ok(());
    }
    info["name"] = current["name"].clone();
    info["title"] = current["title"].clone();
    std::fs::write(
        &info_path,
        serde_json::to_string_pretty(&info).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let (from, to) = ("__ai-engineer__", "__ai-engineer-nayfall__");
    let mut stack = vec![mod_dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).map_err(|e| e.to_string())?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "lua") {
                let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
                if text.contains(from) {
                    std::fs::write(&p, text.replace(from, to)).map_err(|e| e.to_string())?;
                }
            }
        }
    }
    Ok(())
}

async fn modl(server: &Server, code: &str) -> R<String> {
    server.mod_lua(&format!("{PRELUDE} {code}")).await
}

fn tool_json(r: &ToolResult) -> Value {
    if r.ok {
        json!({"ok": true, "result": r.result})
    } else {
        json!({"ok": false, "error": r.error})
    }
}

/// (Lua's empty tables come out of table_to_json as {}: lists are made lists again.)
async fn snapshot(server: &Server) -> R<Value> {
    let text = server
        .mod_lua(&format!(
            "{PRELUDE} {LUA_OWN_GOALS}{SNAP} rcon.print(helpers.table_to_json(snap()))"
        ))
        .await?;
    let mut s: Value = serde_json::from_str(&text).map_err(|e| {
        format!(
            "snapshot isn't JSON ({e}): {}",
            text.chars().take(300).collect::<String>()
        )
    })?;
    s["turn"] = listy(s["turn"].clone());
    for key in ["goals", "tasks", "chat", "pings"] {
        if let Some(m) = s[key].as_object_mut() {
            for v in m.values_mut() {
                *v = listy(v.clone());
            }
        }
    }
    if let Some(m) = s["models"].as_object_mut() {
        for v in m.values_mut() {
            v["catalog"] = listy(v["catalog"].clone());
        }
    }
    Ok(s)
}

/// What the protocol fixture keeps: numbers that are ticks, ids and generations become "<n>", the session and mod version go.
fn normalize(value: &Value, key: &str) -> Value {
    const VOLATILE: [&str; 8] = [
        "tick",
        "seq",
        "id",
        "pairing",
        "world_rev",
        "session",
        "mod_version",
        "build_log",
    ];
    if key == "build_log" {
        return json!("<log>"); // (the build order's notes: a list whose content is the game's business)
    }
    match value {
        Value::Array(a) => Value::Array(a.iter().map(|v| normalize(v, key)).collect()),
        Value::Object(m) => {
            let mut sorted: Vec<(&String, &Value)> = m.iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(
                sorted
                    .into_iter()
                    .map(|(k, v)| (k.clone(), normalize(v, k)))
                    .collect::<Map<_, _>>(),
            )
        }
        _ if VOLATILE.contains(&key) => json!(if value.is_string() { "<s>" } else { "<n>" }),
        // (JavaScript can't tell 7 from 7.0; the fixture says 7.)
        Value::Number(n)
            if n.as_f64()
                .is_some_and(|f| f.fract() == 0.0 && f.abs() < 9e15) =>
        {
            json!(n.as_f64().unwrap_or(0.0) as i64)
        }
        _ => value.clone(),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// 1. Build the 0.2.40 save.
async fn build(server: &Server, ctx: &Ctx) -> R<Built> {
    let a = server.game("mig-a");
    let b = server.game("mig-b");
    server.lua("rcon.print(1)").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-200,-200},{200,200}}}) do if e.type~='character' then e.destroy() end end ",
            "local t={} for x=-200,199 do for y=-200,199 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
            "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end ",
            "local eei=s.create_entity{name='electric-energy-interface',position={-12,-12},force='player'} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ",
            "s.create_entity{name='small-electric-pole',position={-10.5,-10.5},force='player'} ",
            "local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics'}) do f.technologies[n].researched=true end ",
            "f.chart(s,{{-96,-96},{96,96}}) rcon.print('ready')",
        ))
        .await?;
    // Two owners: the test owner 0 (app A) and owner 7 (app B, no player needs to exist).
    a.test_spawn(Some((0.0, 0.0)), None, None).await?;
    check_eq!(
        "migration/build",
        server
            .raw("mig-b", "test_pair", json!({"owner": 7}))
            .await?["ok"],
        json!(true),
        "owner 7 paired"
    );
    let spawned = modl(
        server,
        concat!(
            "local E = mod('engineer') ",
            "E.spawn_at(7, game.surfaces[1], game.forces.player, {x = 40, y = 40}, {0.2, 0.6, 1}, 'Second engineer') ",
            "local r = storage.engineers[7] or {} rcon.print(tostring(r.owner))",
        ),
    )
    .await?;
    check_eq!(
        "migration/build",
        spawned.trim(),
        "7",
        "owner 7's engineer spawned"
    );
    for (who, name) in [(0, "A"), (7, "B")] {
        modl(
            server,
            &format!(
                "local rec for _, r in pairs(storage.engineers) do if r.owner == {who} then rec = r end end \
                 for _, i in pairs({{{{'iron-plate',600}},{{'copper-plate',600}},{{'wood',40}}}}) do rec.entity.insert{{name=i[1],count=i[2]}} end rcon.print('{name}')"
            ),
        )
        .await?;
    }
    // Models: A's catalog, and B's with a request B's owner made (poll returns it until acknowledged).
    a.models(json!({"catalog": [{"name": "claude", "label": "Claude"}, {"name": "local", "label": "Local"}], "default": "claude", "active": "claude"})).await?;
    b.models(json!({"catalog": [{"name": "gpt", "label": "GPT"}, {"name": "mini", "label": "Mini"}], "default": "gpt", "active": "gpt"})).await?;
    let said = server
        .command(&format!(
            "/aie {}",
            json!({"op": "test_model", "app": "mig-b", "as": 7, "name": "mini"})
        ))
        .await?;
    check_match!(
        "migration/build",
        said,
        "(?i)switching to Mini",
        "B's model request"
    );
    // A pairing waiting for its owner.
    check!(
        "migration/build",
        !crate::case::falsy(&server.game("mig-c").pair("123456").await?["waiting"]),
        "a code waits"
    );
    // Settings the app sent with a poll (cheats on for A).
    a.poll_with(0, true, false).await?;
    // Pings: A's by a (test) chat, B's by the engineer's marks.
    modl(
        server,
        "local K = mod('marks') local who = {index = 7, name = 'Seven', force = game.forces.player, surface = game.surfaces[1]} K.record(who, '[gps=9,9]', 7) rcon.print('ok')",
    )
    .await?;
    server.command(&format!("/aie {}", json!({"op": "test_chat", "app": "mig-a", "index": 0, "name": "Owner", "text": "look [gps=3,4]"}))).await?;
    // Events: A has messages queued; B a reminder. The cursors are taken part of the way through.
    a.test_message("first message").await?;
    a.test_message("second [gps=5,5] message").await?;
    modl(server, "local U = mod('util') U.emit(7, 'reminder', {note = 'b-reminder-1'}) U.emit(7, 'reminder', {note = 'b-reminder-2'}) rcon.print('ok')").await?;
    // The shared chat (headless: no window to write to, so the conversation is stored as gui.lua does) and statuses, written into
    // the mod's own `storage` (the TS suite wrote them through a plain `/sc`, i.e. into the scenario's storage, so its chat and status
    // comparisons compared nothing; here they are real).
    server
        .mod_lua(concat!(
            "storage.chat_log[0] = {{who='Owner',by=0,text='hello engineer'},{who='Test engineer',text='hello owner',color='0.6,0.85,1'},{text='walking',log=true},{who='Guest',by=3,text='can I help?'}} ",
            "storage.chat_log[7] = {{who='Seven',by=7,text='hi second'},{who='Second engineer',text='hi',color='0.6,0.85,1'}} ",
            "storage.status[0] = 'Thinking... · $0.12' storage.status[7] = 'Working' rcon.print('ok')",
        ))
        .await?;
    // Goals: the same local id g1 in both ledgers.
    let ga = a
        .tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 15}),
        )
        .await?;
    check!("migration/build", ga.ok, "A's goal: {}", ga.error);
    let gb = b
        .tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 12}),
        )
        .await?;
    check!("migration/build", gb.ok, "B's goal: {}", gb.error);
    // A's task queue: three walks (the first running, two waiting, the pause flag untouched). B: a direct walk job.
    for (x, y, title) in [
        (150, 0, "far east"),
        (150, 60, "south east"),
        (0, 0, "home"),
    ] {
        let q = a
            .tool(
                "queue",
                json!({"tool": "walk_to", "args": {"x": x, "y": y}, "title": title}),
            )
            .await?;
        check!("migration/build", q.ok, "queue {title}: {}", q.error);
    }
    server
        .until("the queue's first task to start", 30.0, async || {
            let chars = crate::case::number(&server.lua("rcon.print(#(game.surfaces[1].find_entities_filtered{type='character'}))").await?);
            let three = list(&snapshot(server).await?["tasks"]["0"]).len() == 3;
            let task = modl(server, "local r for _, e in pairs(storage.engineers) do if e.owner == 0 then r = e end end rcon.print(tostring(r.job and r.job.task))").await?;
            Ok((chars > 0.0 && three && task.trim() != "nil").then_some(()))
        })
        .await?;
    // B's job: a walk, started and ticked once by hand so its path request is outstanding when the game is paused and saved.
    let outstanding = modl(
        server,
        concat!(
            "local T = mod('tools') local J = mod('jobs') ",
            "local key for k, r in pairs(storage.engineers) do if r.owner == 7 then key = k end end ",
            "mod('util').turn('0:g1', game.tick, false) ",
            "T.run(key, 'walk_to', {x = 100, y = 40}) J.tick({tick = game.tick}) local n = 0 for _ in pairs(storage.path_requests) do n = n + 1 end ",
            "game.tick_paused = true rcon.print(n)",
        ),
    )
    .await?
    .trim()
    .to_string();
    println!("path requests outstanding at save: {outstanding}");
    // What each app had been sent before the save, to be resumed from a cursor in the middle.
    let sent = |p: &Value| -> Vec<Value> {
        p["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| json!([i["id"], i["kind"]]))
            .collect()
    };
    let pre_a = sent(&a.poll(0).await?);
    let pre_b = sent(&b.poll(0).await?);
    check!(
        "migration/build",
        pre_a.len() >= 3 && pre_b.len() >= 2,
        "events are waiting for both apps"
    );
    let before = snapshot(server).await?;
    check!(
        "migration/build",
        before["paths"].as_object().is_some_and(|p| !p.is_empty())
            && list(&before["turn"]).len() == 1,
        "a path request and a planner key are pending: {} {}",
        before["paths"],
        before["turn"]
    );
    // The seeding reached the mod's storage: the chat and status comparisons below are about something.
    check!(
        "migration/build",
        list(&before["chat"]["0"]).len() == 4
            && list(&before["chat"]["7"]).len() == 2
            && before["status"]["0"] == "Thinking... · $0.12"
            && before["status"]["7"] == "Working",
        "the chat and statuses were seeded into the mod's storage: {} {}",
        before["chat"],
        before["status"]
    );
    let artifact = root().join(".local").join("migration-before.json");
    std::fs::write(
        &artifact,
        serde_json::to_string_pretty(&before).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    server.keep_save(&ctx.save1).await?;
    Ok(Built {
        before,
        outstanding: crate::case::number(&outstanding),
        pre_a,
        pre_b,
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// 2. Load it and check what an owner sees.
fn same_static(before: &Value, after: &Value, label: &str) -> R<()> {
    let case = "migration/static";
    let keys = |v: &Value| -> Vec<String> {
        let mut k: Vec<String> = v["engineers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, _)| k.clone())
            .collect();
        k.sort();
        k
    };
    check_eq!(
        case,
        keys(after),
        keys(before),
        "{label}: the same engineers"
    );
    for o in keys(before) {
        let (was, now) = (&before["engineers"][&o], &after["engineers"][&o]);
        check_eq!(
            case,
            now["name"],
            was["name"],
            "{label}: engineer {o}'s name"
        );
        check_eq!(
            case,
            now["unit"],
            was["unit"],
            "{label}: engineer {o}'s entity is the same one"
        );
        check_eq!(
            case,
            now["kit_given"],
            was["kit_given"],
            "{label}: kit_given kept"
        );
        for (item, count) in now["kit"].as_object().into_iter().flatten() {
            let had = was["kit"].get(item).map(num).unwrap_or(0.0);
            check!(
                case,
                num(count) <= had,
                "{label}: no duplicate kit: {item} {count} > {had}"
            );
        }
        let ids = |v: &Value, f: &str| -> Vec<String> {
            list(&v[f][&o])
                .iter()
                .map(|x| {
                    format!(
                        "{}{}",
                        x["id"]
                            .as_str()
                            .map(String::from)
                            .unwrap_or_else(|| x["id"].to_string()),
                        x["item"].as_str().or(x["title"].as_str()).unwrap_or("")
                    )
                })
                .collect()
        };
        check_eq!(
            case,
            ids(after, "goals"),
            ids(before, "goals"),
            "{label}: engineer {o}'s goals"
        );
        check_eq!(
            case,
            ids(after, "tasks"),
            ids(before, "tasks"),
            "{label}: engineer {o}'s tasks"
        );
        check_eq!(
            case,
            after["chat"][&o],
            before["chat"][&o],
            "{label}: engineer {o}'s shared chat"
        );
        check_eq!(
            case,
            after["status"][&o],
            before["status"][&o],
            "{label}: engineer {o}'s status"
        );
        check_eq!(
            case,
            after["pings"][&o],
            before["pings"][&o],
            "{label}: engineer {o}'s pings"
        );
        check_eq!(
            case,
            after["keep_busy"][&o],
            before["keep_busy"][&o],
            "{label}: engineer {o}'s keep-busy"
        );
    }
    check_eq!(
        case,
        after["apps"],
        before["apps"],
        "{label}: apps -> owners"
    );
    check_eq!(
        case,
        after["app_pairing"],
        before["app_pairing"],
        "{label}: pairing generations"
    );
    check_eq!(
        case,
        after["pairing_seq"],
        before["pairing_seq"],
        "{label}: the pairing counter"
    );
    check_eq!(
        case,
        after["pairing"],
        before["pairing"],
        "{label}: the code still waiting"
    );
    check_eq!(
        case,
        after["models"],
        before["models"],
        "{label}: models and requests"
    );
    check_eq!(
        case,
        after["options"],
        before["options"],
        "{label}: options from the app's poll"
    );
    check_eq!(
        case,
        after["paths"],
        before["paths"],
        "{label}: the pathfinder's outstanding requests still point at their engineers"
    );
    check_eq!(
        case,
        after["turn"],
        before["turn"],
        "{label}: the planner's turn queue (a pending key and its tick)"
    );
    check_eq!(
        case,
        after["session"],
        before["session"],
        "{label}: the save's session"
    );
    Ok(())
}

/// What mustn't change however long the game runs: the ledgers' ids and items, the chat (the test engineer's chat gains nothing from
/// the app).
fn same_goals_and_chat(before: &Value, after: &Value) -> R<()> {
    for o in before["engineers"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k)
    {
        let g = |v: &Value| -> Vec<String> {
            list(&v["goals"][o])
                .iter()
                .map(|x| {
                    format!(
                        "{}{}",
                        x["id"].as_str().unwrap_or(""),
                        x["item"].as_str().unwrap_or("")
                    )
                })
                .collect()
        };
        check_eq!("migration/goals-chat", g(after), g(before), "goals of {o}");
        check_eq!(
            "migration/goals-chat",
            after["chat"][o],
            before["chat"][o],
            "chat of {o}"
        );
    }
    Ok(())
}

async fn check(server: &Server, ctx: &Ctx, built: &Built) -> R<(Value, Value)> {
    let before = &built.before;
    let (a, b, c) = (
        server.game("mig-a"),
        server.game("mig-b"),
        server.game("mig-c"),
    );
    let case = "migration/load";
    server.lua("rcon.print(1)").await?;
    // (Paused while loading is looked at: what it kept, before any job could end.)
    server.lua("game.tick_paused=true rcon.print('ok')").await?;
    let after = snapshot(server).await?;
    same_static(before, &after, "load")?;
    let identity = async || -> R<Value> {
        Ok(serde_json::from_str(&modl(server, IDENTITY).await?).map_err(|e| e.to_string())?)
    };
    if !ctx.load_old {
        check_eq!(
            case,
            identity().await?,
            json!({"schema": 2, "next": 8, "e": [{"key": 0, "id": 0, "owner": 0, "number": 1}, {"key": 7, "id": 7, "owner": 7, "number": 1}]}),
            "schema 2, ids kept from the owner keys, display numbers #1, the allocator above every key in use"
        );
        check_eq!(
            case,
            modl(server, "rcon.print(mod('engineer').allocate())")
                .await?
                .trim(),
            "8",
            "the next id is 8"
        );
    }
    let (ha, hb, hc, hunknown) = (
        a.hello().await?,
        b.hello().await?,
        c.hello().await?,
        server.game("nobody").hello().await?,
    );
    check!(
        case,
        ha["paired"] == json!(true) && hb["paired"] == json!(true),
        "both apps stay paired"
    );
    check_eq!(
        case,
        hc["paired"],
        json!(false),
        "the waiting code isn't a pairing"
    );
    check_eq!(
        case,
        hunknown["paired"],
        json!(false),
        "an unknown app isn't paired"
    );
    check_eq!(
        case,
        ha["pairing"],
        before["app_pairing"]["mig-a"],
        "A's pairing generation"
    );
    check_eq!(
        case,
        hb["pairing"],
        before["app_pairing"]["mig-b"],
        "B's pairing generation"
    );
    check_eq!(
        case,
        ha["protocol"],
        json!(if ctx.load_old { 6 } else { 8 }),
        "the protocol"
    );

    // The pending pairing code still pairs: an admin-less test can't /ai-pair, but the code is still held for 10 minutes.
    check_eq!(
        case,
        after["pairing"],
        json!({"123456": "mig-c"}),
        "the waiting code"
    );

    // Events and cursors: each app gets its own, from its own cursor, nothing else.
    let (poll_a, poll_b) = (a.poll(0).await?, b.poll(0).await?);
    let items = |p: &Value| p["items"].as_array().cloned().unwrap_or_default();
    let of_kind = |p: &Value, k: &str| {
        items(p)
            .into_iter()
            .filter(|i| i["kind"] == k)
            .collect::<Vec<_>>()
    };
    check_eq!(
        case,
        of_kind(&poll_a, "message")
            .iter()
            .map(|i| i["kind"].clone())
            .collect::<Vec<_>>(),
        vec![json!("message"), json!("message")],
        "A's two messages"
    );
    check_eq!(
        case,
        of_kind(&poll_b, "reminder")
            .iter()
            .map(|i| i["data"]["note"].clone())
            .collect::<Vec<_>>(),
        vec![json!("b-reminder-1"), json!("b-reminder-2")],
        "B's reminders"
    );
    check!(
        case,
        of_kind(&poll_a, "reminder").is_empty(),
        "A sees none of B's events"
    );
    check!(
        case,
        of_kind(&poll_b, "message").is_empty(),
        "B sees none of A's events"
    );
    let ids =
        |v: &[Value]| -> Vec<Value> { v.iter().map(|i| json!([i["id"], i["kind"]])).collect() };
    check_eq!(
        case,
        ids(&items(&poll_a))[..built.pre_a.len().min(items(&poll_a).len())].to_vec(),
        built.pre_a,
        "A's events are the ones it was sent before the save, same ids"
    );
    check_eq!(
        case,
        ids(&items(&poll_b))[..built.pre_b.len().min(items(&poll_b).len())].to_vec(),
        built.pre_b,
        "B's events likewise"
    );
    let cursor = of_kind(&poll_a, "message")[0]["id"].as_i64().unwrap_or(0);
    let rest = items(&a.poll(cursor).await?);
    let wanted: Vec<Value> = built
        .pre_a
        .iter()
        .filter(|p| p[0].as_i64().unwrap_or(0) > cursor)
        .cloned()
        .collect();
    check_eq!(
        case,
        ids(&rest)[..wanted.len().min(rest.len())].to_vec(),
        wanted,
        "a cursor kept in the middle of the stream resumes exactly after it"
    );
    check_match!(
        case,
        of_kind(&poll_a, "message")[1]["data"]["text"]
            .as_str()
            .unwrap_or(""),
        "^second \\(5,5\\) message \\[((NEW|earlier) ping[^\\]]* from Owner at \\(3,4\\)|Owner pinged \\(3,4\\) \\d+s ago)",
        "A's message carries its own ping, not B's"
    );
    check_eq!(
        case,
        und(&poll_a, "keep_busy"),
        undefined(),
        "no keep-busy flag"
    );
    check_eq!(case, poll_a["alive"], json!(true), "A alive");
    check_eq!(case, poll_b["alive"], json!(true), "B alive");
    check_eq!(case, poll_a["name"], json!("Test engineer"), "A's name");
    check_eq!(case, poll_b["name"], json!("Second engineer"), "B's name");
    // (Protocol 7 and 8 keep a model request in the roster, not in a poll; 8: each engineer's own.)
    let request_a = if ctx.load_old {
        und(&poll_a, "model_request")
    } else {
        und(&a.roster().await?, "default_request")
    };
    let roster_b = if ctx.load_old {
        Value::Null
    } else {
        b.roster().await?
    };
    check_eq!(case, request_a, undefined(), "A has no model request");
    // (An app-wide request of 0.2.40 is the default's request now: the engineers follow the default, so it is the same switch.)
    check_eq!(
        case,
        if ctx.load_old {
            poll_b["model_request"]["name"].clone()
        } else {
            roster_b["default_request"]["name"].clone()
        },
        json!("mini"),
        "B's request is kept"
    );
    if !ctx.load_old {
        check_eq!(
            case,
            vec![
                roster_b["default_model"].clone(),
                a.roster().await?["default_model"].clone()
            ],
            vec![json!("gpt"), json!("claude")],
            "the app's active model is its default; no engineer has a model of its own"
        );
        let rows = |r: &Value| -> Vec<Value> {
            r["engineers"]
                .as_array()
                .into_iter()
                .flatten()
                .cloned()
                .collect()
        };
        check_eq!(
            case,
            rows(&roster_b)
                .iter()
                .map(|e| json!([und(e, "model_active"), und(e, "model_request")]))
                .collect::<Vec<_>>(),
            vec![json!([undefined(), undefined()])],
            "an engineer from before models follows the default"
        );
        check_eq!(
            case,
            rows(&roster_b)
                .iter()
                .map(|e| json!([e["id"], e["number"], e["name"]]))
                .collect::<Vec<_>>(),
            vec![json!([7, 1, "Second engineer"])],
            "B's roster: its one engineer"
        );
        // The engineer that was there before ids says so (the host adopts the old conversation only from that), and a cleared chat is counted.
        check_eq!(
            case,
            rows(&roster_b)
                .iter()
                .map(|e| json!([e["legacy"], e["clear_generation"]]))
                .collect::<Vec<_>>(),
            vec![json!([true, 0])],
            "a migrated engineer is legacy"
        );
    }

    // Protocol answers, normalized, match the committed fixture.
    let say_a = a.say("hello from the app").await?;
    let log_a = a.log("a terminal line").await?;
    let status_b = b.status("Thinking...").await?;
    let unpaired = server.game("nobody").poll(0).await?;
    let bad_tool = tool_json(&a.tool("no_such_tool", json!({})).await?);
    let world = a.world(json!({})).await?;
    let slim = |p: &Value| {
        let mut p = p.clone();
        if let Some(arr) = p["items"].as_array() {
            p["items"] = Value::Array(
                arr.iter()
                    .map(|i| json!({"kind": i["kind"], "id": i["id"], "tick": i["tick"]}))
                    .collect(),
            );
        }
        p
    };
    let mut world_keys: Vec<String> = world
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k.clone())
        .collect();
    world_keys.sort();
    let mut early = json!({
        "hello": {"a": ha, "b": hb, "c": hc, "unknown": hunknown},
        "pollA": slim(&poll_a), "pollB": slim(&poll_b),
        "unpaired": unpaired, "say": say_a, "log": log_a, "status": status_b, "badTool": bad_tool, "worldKeys": world_keys,
    });
    if !ctx.load_old {
        early["roster"] = a.roster().await?;
    }

    // Jobs go on to their ends: A's three queued walks in order, B's walk, neither engineer's job lost or crossed.
    let (mut fa, mut fb) = (
        Feed::new(server.game("mig-a")),
        Feed::new(server.game("mig-b")),
    );
    server
        .lua("game.tick_paused=false game.speed=4 rcon.print('ok')")
        .await?;
    let diag = async || {
        modl(
            server,
            concat!(
                "local o = {} for k, r in pairs(storage.engineers) do local j = r.job local w = j and (j.walk or (j.current and j.current.walk)) local q = (storage.tasks[r.id or k] or {}).list or {} local t = {} for _, x in ipairs(q) do t[#t + 1] = x.id .. ':' .. x.status end ",
                "o[#o + 1] = {owner = r.owner, job = j and j.describe, task = j and j.task, pos = r.entity.valid and (math.floor(r.entity.position.x) .. ',' .. math.floor(r.entity.position.y)) or 'dead', request = w and tostring(w.request), path = w and (w.path and #w.path or 0), tasks = t, tick = game.tick} end rcon.print(helpers.table_to_json(o))",
            ),
        )
        .await
        .unwrap_or_default()
    };
    macro_rules! waiting {
        ($what:expr, $secs:expr, $pred:expr) => {{
            let r = server
                .until($what, $secs, async || {
                    fa.poll().await?;
                    fb.poll().await?;
                    Ok(($pred(&fa, &fb)).then_some(()))
                })
                .await;
            if let Err(e) = &r {
                eprintln!(
                    "state when waiting for {}: {} events: a {} | b {}",
                    $what,
                    diag().await,
                    fa.kinds(),
                    fb.kinds()
                );
                return Err(e.clone());
            }
        }};
    }
    waiting!(
        "B's walk to finish (the path request that was outstanding at save)",
        120.0,
        |_: &Feed, fb: &Feed| fb.count("job_done") > 0
    );
    waiting!("A's queue to run out", 240.0, |fa: &Feed, _: &Feed| fa
        .count("queue_done")
        > 0);
    check_eq!(
        case,
        fa.field("task_done", "title"),
        vec![json!("far east"), json!("south east"), json!("home")],
        "A's queue ran in order"
    );
    check_eq!(case, fb.count("task_done"), 0, "B has no queue");
    println!("outstanding path requests at save: {}", built.outstanding);

    // Goals: each ledger still holds g1 and each engineer works its own (each app is told of its own goal, never the other's).
    waiting!(
        "both engineers' goals to report",
        360.0,
        |fa: &Feed, fb: &Feed| [fa, fb]
            .iter()
            .all(|f| f.count("goal_done") + f.count("goal_blocked") > 0)
    );
    let goal_events: Vec<Value> = [("a", &fa), ("b", &fb)]
        .iter()
        .flat_map(|(app, f)| {
            f.events
                .iter()
                .filter(|e| e["kind"].as_str().is_some_and(|k| k.starts_with("goal_")))
                .map(move |e| json!([app, e["kind"], e["data"]["goal"], e["data"]["item"]]))
        })
        .collect();
    println!("goal events: {}", Value::Array(goal_events.clone()));
    check!(
        case,
        goal_events.iter().all(|e| e[2] == "g1"),
        "g1 in both ledgers"
    );
    let goal_a = a
        .tool("goal", json!({"action": "status", "id": "g1"}))
        .await?;
    let goal_b = b
        .tool("goal", json!({"action": "status", "id": "g1"}))
        .await?;
    check!(case, goal_a.ok && goal_b.ok, "each app reads its own g1");
    check_eq!(
        case,
        goal_a.result["target_per_second"],
        json!(0.25),
        "A's rate"
    );
    check_eq!(
        case,
        goal_b.result["target_per_second"],
        json!(0.2),
        "B's rate"
    );
    // Owner isolation survives: A's tool sees A's engineer.
    let where_is = async |o: i64| -> R<Value> {
        Ok(serde_json::from_str(
            &modl(server, &format!("local r for _, x in pairs(storage.engineers) do if x.owner == {o} then r = x end end rcon.print(helpers.table_to_json({{x = r.entity.position.x, y = r.entity.position.y}}))")).await?,
        )
        .map_err(|e| e.to_string())?)
    };
    let near = |p: &Value, q: &Value| {
        ((num(&p["x"]) - num(&q["x"])).powi(2) + (num(&p["y"]) - num(&q["y"])).powi(2)).sqrt()
    };
    let obs_a =
        a.tool("observe", json!({"radius": 8})).await?.result["engineer"]["position"].clone();
    let obs_b =
        b.tool("observe", json!({"radius": 8})).await?.result["engineer"]["position"].clone();
    let (pos_a, pos_b) = (where_is(0).await?, where_is(7).await?);
    check!(
        case,
        near(&obs_a, &pos_a) < 5.0 && near(&obs_b, &pos_b) < 5.0,
        "each app's observe is its own engineer's ({obs_a} {pos_a} {obs_b} {pos_b})"
    );

    // Protocol answers, normalized, match the committed fixture (`stop` last: it pauses the queue).
    let stop_a = tool_json(&a.tool("stop", json!({})).await?);
    early["stop"] = stop_a;
    let protocol = normalize(&early, "");
    // Only `UPDATE_FIXTURES=1` regenerates the fixture; unset or empty compares; anything else is a mistake worth stopping for.
    let update = match std::env::var("UPDATE_FIXTURES").as_deref() {
        Ok("1") => true,
        Err(_) | Ok("") => false,
        Ok(other) => {
            return Err(format!(
                "UPDATE_FIXTURES={other:?}: only 1 regenerates the fixture (unset it to compare)"
            ));
        }
    };
    if update {
        if let Some(d) = ctx.fixture.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(
            &ctx.fixture,
            serde_json::to_string_pretty(&protocol).map_err(|e| e.to_string())? + "\n",
        )
        .map_err(|e| e.to_string())?;
        println!("wrote {}", ctx.fixture.display());
    } else {
        let expected: Value = serde_json::from_str(
            &std::fs::read_to_string(&ctx.fixture)
                .map_err(|e| format!("{}: {e}", ctx.fixture.display()))?,
        )
        .map_err(|e| e.to_string())?;
        check_eq!(
            "migration/fixture",
            protocol,
            expected,
            "protocol answers match {}",
            ctx.fixture.display()
        );
    }

    // One-engineer regressions on A (death and respawn, research, task refresh), then B stays itself.
    let unit_a = after["engineers"]["0"]["unit"].clone();
    modl(server, "local rec for _, r in pairs(storage.engineers) do if r.owner == 0 then rec = r end end rec.entity.insert{name='stone-brick',count=5} rec.entity.die() rcon.print('ok')").await?;
    server
        .until("A's death event", 30.0, async || {
            fa.poll().await?;
            fb.poll().await?;
            Ok((fa.count("engineer_died") > 0).then_some(()))
        })
        .await?;
    check!(
        case,
        fb.count("engineer_died") == 0,
        "B is not told of A's death"
    );
    check_eq!(case, a.poll(0).await?["alive"], json!(false), "A is dead");
    check_eq!(case, b.poll(0).await?["alive"], json!(true), "B is alive");
    let kit_before = snapshot(server).await?["engineers"]["0"]["kit"].clone();
    a.test_spawn(Some((0.0, 0.0)), None, None).await?; // the respawn of an owner with no player
    let respawned = snapshot(server).await?;
    check!(
        case,
        respawned["engineers"]["0"]["unit"] != unit_a,
        "a new body"
    );
    check_eq!(
        case,
        respawned["engineers"]["0"]["name"],
        json!("Test engineer"),
        "same name"
    );
    check_eq!(
        case,
        list(&respawned["goals"]["0"])
            .iter()
            .map(|g| g["id"].clone())
            .collect::<Vec<_>>(),
        vec![json!("g1")],
        "its goals survive the respawn"
    );
    check!(
        case,
        kit_before.as_object().is_none_or(|k| k.is_empty())
            && respawned["engineers"]["0"]["kit"]
                .get("burner-mining-drill")
                .is_none(),
        "a respawn is not a second kit"
    );
    server
        .until("the corpse trip", 90.0, async || {
            fa.poll().await?;
            fb.poll().await?;
            Ok((fa.count("corpse_recovered") > 0).then_some(()))
        })
        .await?;
    check!(
        case,
        num(&snapshot(server).await?["engineers"]["0"]["kit"]["stone-brick"]) >= 5.0,
        "the corpse's items are back"
    );
    server.lua("game.forces.player.technologies['logistic-science-pack'].researched=true rcon.print('ok')").await?;
    server
        .until("research_finished for both apps", 30.0, async || {
            fa.poll().await?;
            fb.poll().await?;
            Ok(
                (fa.count("research_finished") > 0 && fb.count("research_finished") > 0)
                    .then_some(()),
            )
        })
        .await?;
    let refreshed = modl(server, "local B = mod('bridge') for k in pairs(storage.engineers) do B.refresh_tasks(k) end rcon.print('ok')").await?;
    check_eq!(
        case,
        refreshed.trim(),
        "ok",
        "refreshing tasks views with no window open"
    );
    a.test_keep_busy(false).await?;

    same_goals_and_chat(before, &snapshot(server).await?)?;
    server
        .lua("game.tick_paused=false game.speed=1 rcon.print('ok')")
        .await?;
    server.keep_save(&ctx.save2).await?;
    let snap = snapshot(server).await?;
    let ident = if ctx.load_old {
        Value::Null
    } else {
        identity().await?
    };
    Ok((snap, ident))
}

// ---------------------------------------------------------------------------------------------------------------------
// 3. Loading the result again under another version changes nothing.
async fn again(server: &Server, ctx: &Ctx, first: &Value, ident: &Value) -> R<()> {
    server.lua("rcon.print(1)").await?;
    // Static state only: the engineers keep working while the game runs, so compare right away and ignore inventories.
    let mut second = snapshot(server).await?;
    for o in first["engineers"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, _)| k.clone())
    {
        second["engineers"][&o]["kit"] = first["engineers"][&o]["kit"].clone();
        second["engineers"][&o]["unit"] = first["engineers"][&o]["unit"].clone();
    }
    same_static(first, &second, "second configuration change")?;
    // The roster, keys and record shapes themselves are the migration's business: the code under test says so.
    let shape = modl(server, "local o = {} for k, r in pairs(storage.engineers) do o[#o + 1] = {key = k, id = r.id, owner = r.owner} end table.sort(o, function(x, y) return x.key < y.key end) rcon.print(helpers.table_to_json(o))").await?;
    println!(
        "engineer keys after two configuration changes: {}",
        shape.trim()
    );
    if !ctx.load_old {
        let now: Value =
            serde_json::from_str(&modl(server, IDENTITY).await?).map_err(|e| e.to_string())?;
        check_eq!(
            "migration/again",
            now,
            *ident,
            "the second configuration change leaves schema, ids, numbers and the allocator alone"
        );
        check_eq!(
            "migration/again",
            modl(server, "rcon.print(mod('engineer').allocate())")
                .await?
                .trim(),
            "9",
            "the next id is 9: none is given twice"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-oldmod-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_reference_is_resolved_to_a_commit_and_the_cache_is_named_by_it() {
        let (top, c) = (root(), cache("ok"));
        let dir = old_mod_dir(&top, &c, "HEAD").unwrap();
        let id = String::from_utf8(
            std::process::Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(&top)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        assert_eq!(dir, c.join(id.trim()).join("mod"));
        assert!(dir.join("info.json").exists());
        // Again: the published folder is used, nothing is extracted or removed.
        std::fs::write(c.join(id.trim()).join("marker"), b"kept").unwrap();
        assert_eq!(old_mod_dir(&top, &c, "HEAD").unwrap(), dir);
        assert!(c.join(id.trim()).join("marker").exists());
        // No temporary directory is left.
        assert_eq!(std::fs::read_dir(&c).unwrap().count(), 1);
        std::fs::remove_dir_all(&c).unwrap();
    }

    #[test]
    fn dots_options_and_unknown_references_are_refused_and_leave_the_cache_alone() {
        let (top, c) = (root(), cache("bad"));
        std::fs::write(c.join("precious"), b"x").unwrap();
        for bad in [
            "",
            "-x",
            "--output=/tmp/x",
            "../..",
            "a b",
            "no-such-ref-at-all",
        ] {
            assert!(old_mod_dir(&top, &c, bad).is_err(), "{bad:?}");
        }
        // A blob is not a commit; a tree-ish that isn't a commit is refused.
        assert!(old_mod_dir(&top, &c, "HEAD:LICENSE").is_err());
        let names: Vec<_> = std::fs::read_dir(&c)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            vec!["precious".to_string()],
            "the cache gained or lost something: {names:?}"
        );
        std::fs::remove_dir_all(&c).unwrap();
    }
}
