//! The load gate of a restructure: a save made by one git ref's mod (`RELOAD_REF`, default `main`) is loaded by the working tree's mod
//! and run for 5,000 ticks. Nothing in the mod may raise an error, and what the owner would notice must be as the save had it.
//!
//! The save (made by the ref's `mod/`, taken from git as migration.rs does): an engineer in the middle of a queued walk, a goal in
//! progress (its cells and columns still being searched for and placed), keep-busy on, a remembered chest and place, a ping, and a task
//! queue. It is loaded with the same version number, from the tree's `mod/` folder (no `on_configuration_changed`: new code over data nothing
//! has moved).
//!
//! Compared (`snap` below, as serpent of each part, so a difference names its part): the engineers' identity (`id owner number name`),
//! each one's `memory` (chests, vehicles, places, entries), `pings`, `keep_busy`, the goals' identity (`id item origin`) and the task
//! queue's (`id title tool status`). Right after the load every part must be equal. After the 5,000 ticks the parts the game legitimately
//! advances are allowed to differ: tasks and goals may have finished (all of the save's are still there, at least one task has moved on,
//! and no task is new; a goal keep-busy planned by itself since the load is no fault, two standing goals of one key are), pings may have been answered or aged (only compared right after the load); the engineers, their memory and keep-busy
//! must still be the same. Everything else in `storage` (events, apps, caches, turn state, `rec.job`, `rec.auto`) moves with the game
//! and is not compared.
use super::util::{FLAT, LUA_OBJ, LUA_OWN_GOALS, PRELUDE, errors_in};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, private_dir, root};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check};
use serde_json::json;
use std::cell::RefCell;
use std::collections::BTreeMap;

const TICKS: i64 = 5000;
const SPEED: f64 = 30.0;

/// One line per compared part: `name<TAB>serpent`. LuaObjects become `obj(x)` (util.rs); the walk is bounded and cycle-safe.
const SNAP: &str = concat!(
    "local seen = {} local function san(x, d) local t = type(x) ",
    "if t == 'userdata' then return obj(x) ",
    "elseif t ~= 'table' then return x elseif d > 8 or seen[x] then return '<deep>' end ",
    "seen[x] = true local o = {} for k, v in pairs(x) do o[type(k) == 'userdata' and 'userdata' or k] = san(v, d + 1) end seen[x] = nil return o end ",
    "local function pick(list, fields) local o = {} for _, g in ipairs(list or {}) do local r = {} for _, f in ipairs(fields) do r[f] = g[f] end o[#o + 1] = r end return o end ",
    "local function line(name, v) return name .. '\\t' .. serpent.line(san(v, 0), {sortkeys = true, comment = false, nocode = true}) end ",
    "local out, eng, mem, goals, tasks = {}, {}, {}, {}, {} ",
    "for k, r in pairs(storage.engineers) do local key = tostring(k) eng[key] = {id = r.id, owner = r.owner, number = r.number, name = r.name} ",
    // (The [Memory] text is rendered from the rest and again after an update, so its wording may differ.)
    "mem[key] = {} for mk, mv in pairs(r.memory or {}) do if mk ~= 'text' then mem[key][mk] = mv end end ",
    "local gk = r.id or k goals[key] = pick(own_goals((storage.goals or {})[gk]), {'id', 'item', 'origin'}) ",
    "tasks[key] = pick(((storage.tasks or {})[gk] or {}).list, {'id', 'title', 'tool', 'status'}) end ",
    "out[#out + 1] = line('engineers', eng) out[#out + 1] = line('memory', mem) out[#out + 1] = line('pings', storage.pings or {}) ",
    "out[#out + 1] = line('keep_busy', storage.keep_busy or {}) out[#out + 1] = line('goals', goals) out[#out + 1] = line('tasks', tasks) ",
    "rcon.print(game.tick .. '\\n' .. table.concat(out, '\\n'))",
);

type Parts = BTreeMap<String, String>;

async fn snap(server: &Server) -> R<(i64, Parts)> {
    let text = server
        .mod_lua(&format!("{PRELUDE} {LUA_OBJ}{LUA_OWN_GOALS}{SNAP}"))
        .await?;
    let mut lines = text.lines();
    let tick = lines
        .next()
        .and_then(|l| l.trim().parse::<i64>().ok())
        .ok_or_else(|| {
            format!(
                "no tick in the snapshot: {}",
                text.chars().take(300).collect::<String>()
            )
        })?;
    let mut parts = Parts::new();
    for l in lines {
        let (k, v) = l
            .split_once('\t')
            .ok_or_else(|| format!("snapshot line: {l}"))?;
        parts.insert(k.to_string(), v.to_string());
    }
    check!(
        "reload/snap",
        parts.len() == 6,
        "six parts, got {}",
        parts.len()
    );
    Ok((tick, parts))
}

async fn build(server: &Server, save: &std::path::Path) -> R<Parts> {
    let app = server.game("reload-app");
    server.lua("rcon.print(1)").await?;
    server.lua(FLAT).await?;
    app.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server
        .mod_lua(concat!(
            "local rec = storage.engineers[0] local s = game.surfaces[1] ",
            "for _, c in ipairs({{'wooden-chest', 10}, {'steel-chest', 14}}) do s.create_entity{name = c[1], position = {c[2] + 0.5, 0.5}, force = rec.entity.force} end ",
            "for _, i in ipairs({{'iron-plate', 600}, {'copper-plate', 600}, {'wood', 40}}) do rec.entity.insert{name = i[1], count = i[2]} end rcon.print('ok')",
        ))
        .await?;
    let ok = |what: &str, r: crate::game::ToolResult| -> R<()> {
        check!("reload/build", r.ok, "{what}: {}", r.error);
        Ok(())
    };
    ok(
        "chest",
        app.tool(
            "memory",
            json!({"action": "chest", "x": 10, "y": 0, "role": "storage"}),
        )
        .await?,
    )?;
    ok(
        "chest",
        app.tool(
            "memory",
            json!({"action": "chest", "x": 14, "y": 0, "role": "build"}),
        )
        .await?,
    )?;
    ok(
        "place",
        app.tool(
            "memory",
            json!({"action": "place", "name": "main base", "x": 30, "y": 5}),
        )
        .await?,
    )?;
    server
        .command(&format!("/aie {}", json!({"op": "test_chat", "app": "reload-app", "index": 0, "name": "Owner", "text": "look [gps=3,4]"})))
        .await?;
    ok(
        "goal",
        app.tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 15}),
        )
        .await?,
    )?;
    for (x, y, title) in [(60, 0, "east"), (60, 40, "south east"), (0, 0, "home")] {
        ok(
            title,
            app.tool(
                "queue",
                json!({"tool": "walk_to", "args": {"x": x, "y": y}, "title": title}),
            )
            .await?,
        )?;
    }
    app.test_keep_busy(true).await?;
    server.lua(&format!("game.speed={SPEED}")).await?;
    server
        .until("a task running and a goal in progress", 120.0, async || {
            let r = server
                .mod_lua("local r = storage.engineers[0] local g = ((storage.goals or {})[0] or {}).list or {} rcon.print(tostring(r.job ~= nil) .. ' ' .. #g)")
                .await?;
            Ok((r.trim().starts_with("true 1")).then_some(()))
        })
        .await?;
    // Let the goal's search get going, then stop the clock so what is compared is what is saved.
    // (Saved with the first walk done and the last not: the queue has moved and still has somewhere to go. The clock is stopped by the
    // same command that sees it, and it runs slowly meanwhile, so that it isn't seen late.)
    server.lua("game.speed=5 rcon.print(1)").await?;
    let walks = server
        .until("the first walk done", 180.0, async || {
            let r = server
                .mod_lua(
                    "local done = {} for _, t in ipairs(storage.tasks[0].list) do done[t.title] = t.status == 'done' end \
                     if done.east then game.tick_paused = true end rcon.print(tostring(done.east) .. ' ' .. tostring(done.home))",
                )
                .await?;
            Ok(r.trim().starts_with("true").then_some(r))
        })
        .await?;
    check!(
        "reload/build",
        walks.trim() == "true false",
        "no walk was left when the first was seen done: the save would have nothing to move on"
    );
    let (tick, parts) = snap(server).await?;
    println!("reload: saved at tick {tick}");
    for (k, v) in &parts {
        println!("  {k}: {}", v.chars().take(160).collect::<String>());
    }
    check!(
        "reload/build",
        parts["tasks"].contains("walk_to"),
        "the queue is in the save: {}",
        parts["tasks"]
    );
    server.keep_save(save).await?;
    Ok(parts)
}

fn differences(label: &str, before: &Parts, after: &Parts, only: &[&str]) -> Vec<String> {
    only.iter()
        .filter(|k| before.get(**k) != after.get(**k))
        .map(|k| {
            format!(
                "{label}: {k} differs\n    saved:  {}\n    loaded: {}",
                before[*k], after[*k]
            )
        })
        .collect()
}

/// The first id of `from`'s `part` that `in_`'s doesn't have.
fn missing(from: &Parts, in_: &Parts, part: &str) -> Option<String> {
    let ids = |s: &str| -> Vec<String> {
        s.split("id = ")
            .skip(1)
            .map(|r| r.split([',', '}']).next().unwrap_or("").to_string())
            .collect()
    };
    let there = ids(&in_[part]);
    ids(&from[part]).into_iter().find(|i| !there.contains(i))
}

/// No task appears from nowhere, and none of the save's goals or tasks has vanished: a finished one stays, with its status.
fn kept(before: &Parts, now: &Parts) -> Vec<String> {
    [
        ("tasks", missing(now, before, "tasks"), "wasn't in the save"),
        (
            "tasks",
            missing(before, now, "tasks"),
            "of the save is gone",
        ),
        (
            "goals",
            missing(before, now, "goals"),
            "of the save is gone",
        ),
    ]
    .into_iter()
    .filter_map(|(part, id, what)| {
        id.map(|i| {
            format!(
                "{part}: id {i} {what}\n    saved: {}\n    now:   {}",
                before[part], now[part]
            )
        })
    })
    .collect()
}

/// The goals that weren't in the save, but for what keep-busy planned by itself after the load (at tick `t0`), and any that stands twice
/// (one planned again beside the one that stood).
async fn goals_from_nowhere(server: &Server, saved: &Parts, t0: i64) -> R<Vec<String>> {
    let saved = serde_json::to_string(&saved["goals"]).map_err(|e| e.to_string())?;
    let told = server
        .mod_lua(&format!(
            "{PRELUDE} {LUA_OWN_GOALS}local saved, out = {saved}, {{}} for id, book in pairs(storage.goals or {{}}) do local keys = {{}} for _, g in ipairs(own_goals(book)) do \
             local what = 'goals: ' .. g.id .. ' of ' .. id .. ' (' .. tostring(g.key) .. ', ' .. g.origin .. ', from tick ' .. tostring(g.created) .. ') ' \
             if not saved:find('id = \"' .. g.id .. '\"', 1, true) and not (g.origin == 'AUTONOMOUS' and (g.created or 0) > {t0}) then out[#out + 1] = what .. 'was not in the save' end \
             if g.status ~= 'CANCELLED' and keys[g.key] then out[#out + 1] = what .. 'stands beside ' .. keys[g.key] .. ', the same' end \
             if g.status ~= 'CANCELLED' then keys[g.key] = g.id end end end rcon.print(table.concat(out, '\\n'))"
        ))
        .await?;
    Ok(told
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect())
}

pub async fn run() -> R<()> {
    let reference = crate::case::selector("RELOAD_REF").unwrap_or_else(|| "main".into());
    let built: RefCell<Option<Parts>> = RefCell::new(None);
    with_session("reload", async |s: &Session| {
        let top = root();
        let old_mod =
            super::migration::old_mod_dir(&top, &private_dir(&[".local", "old-mod"])?, &reference)?;
        let save = OwnSave::new("reload-save")?;
        let mut o = StartOptions::port(ports::RELOAD);
        o.mod_dir = Some(old_mod);
        s.server(o, async |server: &Server| {
            *built.borrow_mut() = Some(build(server, &save).await?);
            Ok(())
        })
        .await?;
        let saved = built.borrow().clone().expect("built");
        let mut o = StartOptions::port(ports::RELOAD_2);
        o.save = Some(save.to_path_buf());
        // (The tree's folder: the app's zip has the migration that would call on_configuration_changed.)
        o.mod_dir = Some(top.join("mod"));
        let result = s
            .server(o, async |server: &Server| {
                check_load(server, &reference, &saved).await
            })
            .await;
        result?;
        println!(
            "RELOAD TEST PASSED (save by {reference}, loaded by the working tree, {TICKS} ticks)"
        );
        Ok(())
    })
    .await
}

async fn check_load(server: &Server, reference: &str, saved: &Parts) -> R<()> {
    server.lua("game.tick_paused = true rcon.print(1)").await?;
    let (t0, loaded) = snap(server).await?;
    println!("reload: loaded {reference}'s save at tick {t0}");
    let all = [
        "engineers",
        "memory",
        "pings",
        "keep_busy",
        "goals",
        "tasks",
    ];
    let mut bad = differences("right after the load", saved, &loaded, &all);
    // The engineer must be in the save and the mod must be the working tree's (its modules answer).
    let live = server
        .mod_lua(&format!(
            "{PRELUDE} rcon.print(type(mod('jobs').tick) .. ' ' .. type(mod('tools').run))"
        ))
        .await?;
    check!(
        "reload/load",
        live.trim() == "function function",
        "the mod's modules answer: {live}"
    );
    server
        .lua(&format!(
            "game.speed={SPEED} game.tick_paused = false rcon.print(1)"
        ))
        .await?;
    server
        .until(&format!("{TICKS} ticks"), 240.0, async || {
            let t = crate::case::number(&server.lua("rcon.print(game.tick)").await?) as i64;
            Ok((t >= t0 + TICKS).then_some(()))
        })
        .await?;
    server.lua("game.tick_paused = true rcon.print(1)").await?;
    let (t1, after) = snap(server).await?;
    println!("reload: ran to tick {t1}");
    bad.extend(differences(
        "after the run",
        saved,
        &after,
        &["engineers", "memory", "keep_busy"],
    ));
    bad.extend(kept(saved, &after));
    if after["tasks"] == saved["tasks"] {
        bad.push(format!(
            "no task moved on in {TICKS} ticks: {}",
            after["tasks"]
        ));
    }
    bad.extend(goals_from_nowhere(server, saved, t0).await?);
    let errors = errors_in(&server.log());
    if !errors.is_empty() {
        bad.push(format!(
            "the game's log has {} error line(s):\n    {}",
            errors.len(),
            errors
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n    ")
        ));
    }
    check!(
        "reload",
        bad.is_empty(),
        "{} problem(s):\n  {}",
        bad.len(),
        bad.join("\n  ")
    );
    Ok(())
}
