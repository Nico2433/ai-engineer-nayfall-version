//! A bus wider than the engineer reaches from one spot (iron and copper on one edge, a line touching copper's that dives
//! under its tap), heading east and north, tapped from its far side in groups: every line carrying after it, and as it was
//! once taken out, however the laying was broken off. Belts are compared tile by tile on every row the bus has a line on.
use super::super::block_build::{remember, wait};
use super::super::util::modj;
use super::side::{ask, fresh};
use super::{APP, Case, RED, T, later, mark, world};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

const WIDE: &[(i64, &str)] = &[
    (0, "iron-plate"),
    (1, "copper-plate"),
    (2, "stone"),
    (5, "stone"),
    (6, "stone"),
    (9, "stone"),
    (10, "stone"),
    (13, "stone"),
    (14, "stone"),
    (17, "stone"),
    (18, "stone"),
    (21, "stone"),
    (22, "stone"),
];

const fn wide(dir: u8) -> Case {
    Case {
        name: "a wide bus",
        goal: RED,
        dir,
        side: 1,
        lines: WIDE,
    }
}

/// Every tile of the bus's lines: what belt stands there and which way.
const BELTS: &str = r#"local s, frame = game.surfaces[1], mod('frame') local m = frame.make(storage.dir) local out = {}
    for _, l in ipairs(storage.lines) do for i = -40, 59 do
      local e = s.find_entities_filtered{position = frame.at(m, {x = 0, y = 0}, i + 0.5, l[1] + 0.5), type = {'transport-belt', 'underground-belt', 'splitter'}}[1]
      out[#out + 1] = l[1] .. ',' .. i .. ' ' .. (e and (e.name .. ' ' .. e.direction) or '-') end end
    rcon.print(helpers.table_to_json({tiles = out}))"#;

/// A sink past each line's end, or what each took since (the sinks then gone).
const SINKS: &str = r#"local s, f, frame = game.surfaces[1], game.forces.player, mod('frame') local m = frame.make(storage.dir)
    local function at(i, y) return frame.at(m, {x = 0, y = 0}, i, y) end
    storage.sinks = {}
    for k, l in ipairs(storage.lines) do
      local c = s.create_entity{name = 'steel-chest', position = at(61.5, l[1] + 0.5), force = f}
      local d = s.create_entity{name = 'loader-1x1', position = at(60.5, l[1] + 0.5), force = f, direction = storage.dir * 4, type = 'input'}
      storage.sinks[k] = {c, d}
    end rcon.print('{}')"#;

const LAYING: &str = "local b = storage.blocks.list[storage.block] local l = b and b.laying \
    rcon.print(helpers.table_to_json({k = l and l.k, n = l and #l.groups, phase = b and b.phase, why = b and b.why, rounds = b and b.rounds, undo = b and b.undo and #b.undo or 0}))";

async fn belts(server: &Server) -> R<Value> {
    Ok(modj(server, BELTS).await?["tiles"].clone())
}

/// Items a second each line carries past the block's end, by the game's ticks.
async fn flow(server: &Server) -> R<Vec<f64>> {
    modj(server, SINKS).await?;
    later(server, 900).await?;
    modj(server, "for _, p in ipairs(storage.sinks) do p[1].clear_items_inside() end storage.since = game.tick rcon.print('{}')").await?;
    later(server, 1800).await?;
    let got = modj(server, "local out = {} for k, p in ipairs(storage.sinks) do out[k] = p[1].get_item_count(storage.lines[k][2]) * 60 / (game.tick - storage.since) p[1].destroy() p[2].destroy() end rcon.print(helpers.table_to_json(out))").await?;
    Ok(got
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v.as_f64().unwrap_or(0.0))
        .collect())
}

fn carries(now: &[f64], before: &[f64]) -> bool {
    now.len() == before.len()
        && now
            .iter()
            .zip(before)
            .all(|(n, b)| *b > 0.0 && *n >= *b * 0.9)
}

struct Start {
    belts: Value,
    flow: Vec<f64>,
    id: Value,
}

/// A fresh world and a block asked for on the far side of its bus, run to where the building begins.
async fn begin(server: &Server, dir: u8, far: &str) -> R<Start> {
    let case = wide(dir);
    fresh(server, &case).await?;
    modj(
        server,
        &format!("storage.dir = {dir} game.speed = 30 rcon.print('{{}}')"),
    )
    .await?;
    let (belts, flow) = (belts(server).await?, flow(server).await?);
    let (x, y) = mark(&case);
    // (Slower from here: at full speed it is built between two looks.)
    modj(server, "game.speed = 8 rcon.print('{}')").await?;
    let added = ask(server, json!({"item": RED, "x": x, "y": y, "side": far}))
        .await?
        .map_err(|e| format!("[{T}] {far}: {e}"))?;
    let id = added["id"].clone();
    remember(server, &id).await?;
    wait(server, "the block being built", |s| {
        s["phase"] == json!("build")
    })
    .await?;
    Ok(Start { belts, flow, id })
}

/// Runs slowly until some groups of the taps are in and the rest aren't.
async fn between(server: &Server) -> R<()> {
    between_at(server, 3).await
}

/// The same, once the group before the `k`th is in.
async fn between_at(server: &Server, from: i64) -> R<()> {
    modj(server, "game.speed = 1 rcon.print('{}')").await?;
    let at = server
        .until_every(
            "some of the taps in",
            600.0,
            Duration::from_millis(100),
            async || {
                let v = modj(server, LAYING).await?;
                let some = v["k"].as_i64().is_some_and(|k| k >= from);
                let over = v["phase"] == json!("measure") || v["phase"] == json!("blocked");
                let got = if some {
                    Some(v)
                } else {
                    check!(T, !over, "never between groups: {v}");
                    None
                };
                if got.is_some() {
                    modj(server, "game.tick_paused = true rcon.print('{}')").await?;
                }
                Ok(got)
            },
        )
        .await?;
    println!("  between groups: {at}");
    Ok(())
}

async fn run_on(server: &Server) -> R<()> {
    modj(
        server,
        "game.tick_paused = false game.speed = 30 rcon.print('{}')",
    )
    .await?;
    Ok(())
}

async fn reaches(server: &Server, phases: &[&str]) -> R<Value> {
    server
        .until("the block to get there", 600.0, async || {
            let v = modj(server, LAYING).await?;
            Ok(phases.iter().any(|p| v["phase"] == json!(p)).then_some(v))
        })
        .await
}

/// Waited for to its end: measuring is a stage, the end is the block done (or blocked, which fails here with its why).
/// Then as `in_and_out`.
async fn measured(server: &Server, start: &Start, what: &str) -> R<()> {
    let at = reaches(server, &["done", "blocked"]).await?;
    println!("  {what}, the end: {at}");
    check!(T, at["phase"] == json!("done"), "{what}: {at}");
    in_and_out(server, start, what).await
}

/// The taps all in: every line carries, and taken out again the bus's tiles are what they were.
async fn in_and_out(server: &Server, start: &Start, what: &str) -> R<()> {
    let at = reaches(server, &["measure", "done", "blocked"]).await?;
    check!(T, at["phase"] != json!("blocked"), "{what}: {at}");
    let through = flow(server).await?;
    check!(
        T,
        carries(&through, &start.flow),
        "{what}, the lines past the taps: {through:?}, were {:?}",
        start.flow
    );
    ask(server, json!({"action": "cancel", "id": start.id}))
        .await?
        .map_err(|e| format!("[{T}] cancel: {e}"))?;
    as_it_was(server, start, what).await
}

async fn as_it_was(server: &Server, start: &Start, what: &str) -> R<()> {
    let at = reaches(server, &["cancelled", "blocked"]).await?;
    later(server, 120).await?;
    let now = belts(server).await?;
    let wrong: Vec<String> = now
        .as_array()
        .into_iter()
        .flatten()
        .zip(start.belts.as_array().into_iter().flatten())
        .filter(|(a, b)| a != b)
        .map(|(a, b)| format!("{a} was {b}"))
        .collect();
    check!(
        T,
        wrong.is_empty(),
        "{what}: the bus's belts: {wrong:?} ({at})"
    );
    let through = flow(server).await?;
    check!(
        T,
        carries(&through, &start.flow),
        "{what}, the lines: {through:?}, were {:?}",
        start.flow
    );
    Ok(())
}

async fn ready(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&wide(1))).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 30.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    Ok(())
}

/// Laid from the far side and taken out after, on both headings; a cancel, a Stop and a pause between two groups; a tile
/// somebody takes meanwhile; the engineer dying.
pub(super) async fn far_side(server: &Server) -> R<()> {
    ready(server).await?;
    for (dir, far) in [(1u8, "south"), (0, "east")] {
        let start = begin(server, dir, far).await?;
        let at = reaches(server, &["taps", "measure", "blocked"]).await?;
        check!(T, at["phase"] != json!("blocked"), "{far}: {at}");
        in_and_out(server, &start, far).await?;
        println!("  {far}: laid, carrying, and taken out clean");
    }

    let start = begin(server, 1, "south").await?;
    between(server).await?;
    ask(server, json!({"action": "cancel", "id": start.id}))
        .await?
        .map_err(|e| format!("[{T}] cancel: {e}"))?;
    run_on(server).await?;
    as_it_was(server, &start, "cancelled between groups").await?;

    let start = begin(server, 1, "south").await?;
    between(server).await?;
    // (More stops than the rounds a closed way gets: a Stop isn't one.)
    for n in 0..6 {
        if n > 0 {
            between(server).await?;
        }
        modj(
            server,
            "mod('tools').run(storage.who, 'stop', {}) game.tick_paused = false rcon.print('{}')",
        )
        .await?;
        server
            .until_every(
                "what is in to be taken up",
                120.0,
                Duration::from_millis(100),
                async || {
                    let v = modj(server, LAYING).await?;
                    check!(
                        T,
                        v["phase"] != json!("blocked") && v["rounds"].is_null(),
                        "stop {n}: {v}"
                    );
                    Ok(v["k"].is_null().then_some(()))
                },
            )
            .await?;
    }
    run_on(server).await?;
    in_and_out(server, &start, "stopped between groups").await?;
    let said = modj(server, "local n = 0 for _, l in ipairs(storage.chat_log[storage.who] or {}) do if type(l.text) == 'string' and l.text:find('stopped on the way between the taps', 1, true) then n = n + 1 end end rcon.print(helpers.table_to_json({n = n}))").await?;
    check!(
        T,
        said["n"].as_i64().is_some_and(|n| n > 0),
        "a stop takes what is in out first: {said}"
    );

    // The way to the second spot closed: a few rounds, then it says so, with the lines whole.
    let start = begin(server, 1, "south").await?;
    between_at(server, 2).await?;
    modj(server, CAGE).await?;
    run_on(server).await?;
    let at = server
        .until("the block to give up", 150.0, async || {
            let v = modj(server, LAYING).await?;
            Ok((v["phase"] == json!("blocked")).then_some(v))
        })
        .await?;
    println!("  way closed: {}", at["why"]);
    check!(
        T,
        at["rounds"] == json!(5)
            && at["why"]
                .as_str()
                .is_some_and(|w| w.contains("I couldn't get to") && w.contains("5 times over")),
        "a closed way: {at}"
    );
    as_it_was(server, &start, "way closed").await?;
    modj(
        server,
        "settings.global['ai-engineer-teleport-when-stuck'] = {value = true} storage.engineers[storage.who].entity.character_running_speed_modifier = 0 rcon.print('{}')",
    )
    .await?;
    ask(server, json!({"action": "resume", "id": start.id}))
        .await?
        .map_err(|e| format!("[{T}] resume: {e}"))?;
    in_and_out(server, &start, "the way open again").await?;

    // Cancelled where the taps can't be reached: what is left in is named, with and without some that couldn't go back
    // earlier.
    for (stays, named) in [
        ("nil", &["500.5"][..]),
        ("{at(600.5)}", &["500.5", "600.5"]),
    ] {
        modj(server, &format!("local b = storage.blocks.list[storage.block] local function at(x) return {{op = 'place', name = 'transport-belt', position = {{x = x, y = 500.5}}, dir = 0, step = x}} end \
            b.undo, b.stays, b.tries, b.phase, b.why = {{at(500.5)}}, {stays}, 5, 'cancel', nil rcon.print('{{}}')")).await?;
        let at = reaches(server, &["cancelled"]).await?;
        check!(
            T,
            at["why"]
                .as_str()
                .is_some_and(|w| named.iter().all(|n| w.contains(n))),
            "left in {stays}: {at}"
        );
    }

    let start = begin(server, 1, "south").await?;
    between(server).await?;
    ask(server, json!({"action": "pause", "id": start.id}))
        .await?
        .map_err(|e| format!("[{T}] pause: {e}"))?;
    run_on(server).await?;
    later(server, 600).await?;
    ask(server, json!({"action": "resume", "id": start.id}))
        .await?
        .map_err(|e| format!("[{T}] resume: {e}"))?;
    in_and_out(server, &start, "paused between groups").await?;

    let start = begin(server, 1, "south").await?;
    between(server).await?;
    let wall = modj(server, "local l = storage.blocks.list[storage.block].laying for g = #l.groups, l.k, -1 do for _, s in ipairs(l.groups[g]) do \
        if s.op == 'place' and not storage.wall then storage.wall = game.surfaces[1].create_entity{name = 'stone-wall', position = s.position, force = game.forces.player} end end end \
        rcon.print(helpers.table_to_json({wall = storage.wall ~= nil}))").await?;
    check!(
        T,
        wall["wall"] == json!(true),
        "a tile of a later group taken: {wall}"
    );
    run_on(server).await?;
    let at = reaches(server, &["blocked", "measure"]).await?;
    println!("  {}", at["why"]);
    check!(
        T,
        at["why"]
            .as_str()
            .is_some_and(|w| w.contains("something changed at")),
        "a tile taken between groups: {at}"
    );
    modj(
        server,
        "storage.wall.destroy() storage.wall = nil rcon.print('{}')",
    )
    .await?;
    as_it_was(server, &start, "a tile taken between groups").await?;

    // Dead with some of it in: whatever it has the parts for afterwards, no line is left cut.
    let start = begin(server, 1, "south").await?;
    between(server).await?;
    modj(
        server,
        "storage.engineers[storage.who].entity.die() rcon.print('{}')",
    )
    .await?;
    run_on(server).await?;
    later(server, 7200).await?;
    let at = modj(server, DEAD).await?;
    println!("  after dying: {at}");
    // Back with an empty pack and no corpse to take it from: nothing is touched that can't be put back, and where the rest
    // stands is said.
    modj(server, NO_CORPSE).await?;
    modj(server, RESPAWN).await?;
    later(server, 7200).await?;
    let at = modj(server, DEAD).await?;
    println!("  back again: {at}");
    check!(
        T,
        at["why"].as_str().is_some_and(
            |w| w.contains("couldn't be taken back") && w.contains("bring some and resume")
        ),
        "back with nothing: {at}"
    );
    let through = flow(server).await?;
    check!(
        T,
        carries(&through, &start.flow),
        "back with nothing, the lines: {through:?}, were {:?}",
        start.flow
    );
    modj(server, KIT).await?;
    ask(server, json!({"action": "resume", "id": start.id}))
        .await?
        .map_err(|e| format!("[{T}] resume: {e}"))?;
    measured(server, &start, "after dying, with parts again").await?;

    // With its corpse left to it and no Stop on: it takes its things back and finishes, with nothing asked.
    let start = begin(server, 1, "south").await?;
    between(server).await?;
    modj(
        server,
        "storage.engineers[storage.who].entity.die() rcon.print('{}')",
    )
    .await?;
    run_on(server).await?;
    later(server, 600).await?;
    modj(server, RESPAWN).await?;
    measured(server, &start, "back to its corpse").await?;
    // The same with the model's stop called while dead and nothing asked after it: the corpse and what is in it stay, the
    // block says what it lacks, the stop's answer names the walk it holds, and the next thing asked fetches it and goes on.
    let start = begin(server, 1, "south").await?;
    between(server).await?;
    modj(
        server,
        "storage.engineers[storage.who].entity.die() mod('tools').run(storage.who, 'stop', {}) rcon.print('{}')",
    )
    .await?;
    run_on(server).await?;
    later(server, 600).await?;
    modj(server, RESPAWN).await?;
    later(server, 7200).await?;
    let at = modj(server, DEAD).await?;
    let held = modj(server, "local r = mod('tools').run(storage.who, 'stop', {}) rcon.print(helpers.table_to_json({held = r.held or '', corpses = game.surfaces[1].count_entities_filtered{type = 'character-corpse'}}))").await?;
    println!("  stopped, back again: {at} {held}");
    check!(
        T,
        at["why"].as_str().is_some_and(
            |w| w.contains("couldn't be taken back") && w.contains("bring some and resume")
        ) && held["held"]
            .as_str()
            .is_some_and(|h| h.contains("the walk back to your corpse"))
            && held["corpses"] == 1,
        "stopped and back with nothing: {at} {held}"
    );
    ask(server, json!({"action": "resume", "id": start.id}))
        .await?
        .map_err(|e| format!("[{T}] resume: {e}"))?;
    measured(server, &start, "after a stop, the next thing asked").await?;
    // (Last: what it starts to build takes materials the cases above need.)
    older_budget(server).await?;
    Ok(())
}

const DEAD: &str = "local rec = storage.engineers[storage.who] local b = storage.blocks.list[storage.block] local e = rec.entity \
    local said = {} for _, l in ipairs(storage.chat_log[storage.who] or {}) do said[#said + 1] = tostring(l.text):sub(1, 260) end \
    rcon.print(helpers.table_to_json({alive = (e and e.valid) or false, phase = b.phase, why = b.why, undo = b.undo and #b.undo or 0, said = {said[#said - 2], said[#said - 1], said[#said]}}))";

const RESPAWN: &str = "local rec = storage.engineers[storage.who] assert(mod('engineer_body').respawn({force = game.forces.player, surface = game.surfaces[1], color = {r = 1, g = 1, b = 1}}, rec)) rcon.print('{}')";

const NO_CORPSE: &str = "for _, c in ipairs(game.surfaces[1].find_entities_filtered{type = 'character-corpse'}) do c.destroy() end rcon.print('{}')";

/// Everything the taps of the wide bus take, for an engineer back with nothing.
const KIT: &str = "local e = storage.engineers[storage.who].entity for _, n in pairs({'transport-belt', 'underground-belt', 'splitter'}) do e.insert{name = n, count = 100} end rcon.print('{}')";

/// The engineer's legs stopped and no teleport when stuck: every walk fails, as over a way that is closed, with no tile
/// of the taps touched.
const CAGE: &str = "settings.global['ai-engineer-teleport-when-stuck'] = {value = false} storage.engineers[storage.who].entity.character_running_speed_modifier = -1 rcon.print('{}')";

/// A search of the lines saved in its middle by an earlier build: started again, not an error.
async fn older_budget(server: &Server) -> R<()> {
    let case = wide(1);
    fresh(server, &case).await?;
    modj(server, "game.speed = 1 rcon.print('{}')").await?;
    let (x, y) = mark(&case);
    let added = ask(
        server,
        json!({"item": RED, "x": x, "y": y, "side": "south"}),
    )
    .await?
    .map_err(|e| format!("[{T}] {e}"))?;
    remember(server, &added["id"]).await?;
    wait(server, "the lines being watched", |s| {
        s["phase"] == json!("budget")
    })
    .await?;
    modj(server, "local q = storage.blocks.list[storage.block].budget q.feed, q.unknown, q.pass, q.at = nil, nil, 1, 1 q.machines = {storage.engineers[storage.who].entity} game.speed = 30 rcon.print('{}')").await?;
    let at = reaches(server, &["build", "taps", "measure", "blocked"]).await?;
    check!(
        T,
        at["phase"] != json!("blocked"),
        "an older build's search: {at}"
    );
    Ok(())
}

/// Saved between two groups and loaded again: the laying goes on from where it was.
pub(super) async fn over_a_load(s: &Session) -> R<()> {
    let save = OwnSave::new("bus-wide-load")?;
    let mut kept = None;
    s.server(
        StartOptions::port(ports::BLOCK_BUS),
        async |server: &Server| {
            ready(server).await?;
            let start = begin(server, 1, "south").await?;
            between(server).await?;
            server.keep_save(&save).await?;
            kept = Some(start);
            Ok(())
        },
    )
    .await?;
    let start = kept.ok_or("nothing kept")?;
    let mut o = StartOptions::port(ports::BLOCK_BUS);
    o.save = Some(save.to_path_buf());
    s.server(o, async |server: &Server| {
        server.lua("rcon.print(1)").await?;
        run_on(server).await?;
        in_and_out(server, &start, "loaded between groups").await
    })
    .await
}
