//! Several spidertrons at once, by entity type: who is meant, who is left out and why, each to its own spot.

use super::util::{Feed, modl, tool};
use crate::harness::with_session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_session("spider-group", async |s| {
        let mut o = StartOptions::port(ports::TRAVEL);
        o.fixture_mods.push(walker_mod());
        s.server(o, async |server: &Server| cases(server).await)
            .await
    })
    .await
}

/// Another mod's spidertron: a `spider-vehicle` of another name.
pub(super) fn walker_mod() -> (String, Vec<(String, String)>) {
    let info = json!({"name": "t107", "version": "0.0.1", "title": "t107", "author": "test", "factorio_version": "2.1"});
    let data = "local p = table.deepcopy(data.raw['spider-vehicle'].spidertron) p.name = 't107-walker' p.minable = nil data:extend{p}";
    (
        "t107".into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), data.into()),
        ],
    )
}

/// Flat ground with nothing of an earlier case on it; `spider(name, x, y, label)` makes one, given to engineer 0 when labelled.
pub(super) const STAGE: &str = "local s = game.surfaces.nauvis local rec = storage.engineers[0] local e = rec.entity \
    rec.job = nil rec.memory = nil if e.vehicle then e.vehicle.set_driver(nil) end \
    for _, x in pairs(s.find_entities_filtered{area = {{-100, -100}, {150, 100}}}) do if x ~= e and not (storage.bolt and x == storage.engineers[storage.bolt].entity) then x.destroy() end end \
    e.teleport({0, 0}) storage.g = {} \
    local function spider(name, x, y, label, to) local v = s.create_entity{name = name, position = {x, y}, force = e.force} storage.g[#storage.g+1] = v \
        if label then mod('memory').set_vehicle(to or rec, v, label) end return v end ";

/// The closest two of the group stand, how many still have somewhere to go, and how far their middle is from (60, 0).
const WHERE: &str = "local near, going, cx, cy, n = 1e9, 0, 0, 0, 0 for i, a in ipairs(storage.g) do if a.valid then n = n + 1 cx, cy = cx + a.position.x, cy + a.position.y \
    if a.autopilot_destination then going = going + 1 end \
    for j = i + 1, #storage.g do local b = storage.g[j] if b.valid then near = math.min(near, ((a.position.x-b.position.x)^2 + (a.position.y-b.position.y)^2)^0.5) end end end end \
    rcon.print(helpers.table_to_json({near = near, going = going, x = cx / n, y = cy / n}))";

pub(super) fn jobs(feed: &Feed) -> usize {
    feed.count("job_done") + feed.count("job_failed")
}

pub(super) async fn ended(server: &Server, feed: &mut Feed, what: &str, before: usize) -> R<Value> {
    feed.until(server, what, 300.0, |f| jobs(f) > before)
        .await?;
    Ok(feed
        .events
        .iter()
        .rev()
        .find(|e| matches!(e["kind"].as_str(), Some("job_done" | "job_failed")))
        .cloned()
        .unwrap_or_default())
}

pub(super) async fn world(server: &Server, feed: &mut Feed) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua("local s = game.surfaces.nauvis s.peaceful_mode = true game.forces.player.research_all_technologies() s.request_to_generate_chunks({0,0}, 6) s.force_generate_chunk_requests() \
        local t = {} for x = -100, 150 do for y = -100, 100 do t[#t+1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) game.speed = 5 rcon.print(1)").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    Ok(())
}

/// A `drive` of a group to (60, 0), waited for: its job event.
async fn sent(server: &Server, feed: &mut Feed, what: &str, mut args: Value) -> R<Value> {
    args["x"] = json!(60);
    args["y"] = json!(0);
    let before = jobs(feed);
    let started = tool(&feed.game, "drive", args).await?;
    println!("{what}: {started}");
    let ev = ended(server, feed, what, before).await?;
    println!("{what} ended: {} {}", ev["kind"], ev["data"]);
    Ok(ev)
}

async fn there(server: &Server, what: &str, apart: f64) -> R<()> {
    let q = modl(server, WHERE).await?;
    let q: Value = serde_json::from_str(&q).map_err(|e| format!("{e}: {q}"))?;
    println!("{what}: {q}");
    let n = |k: &str| q[k].as_f64().unwrap_or(-1.0);
    check!(
        "spider-group",
        n("near") >= apart
            && q["going"] == json!(0)
            && (n("x") - 60.0).abs() < 4.0
            && n("y").abs() < 4.0,
        "{what}: at their own spots round the target, apart: {q}"
    );
    Ok(())
}

fn names(list: &Value) -> Vec<String> {
    let mut out: Vec<String> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["vehicle"].as_str().map(String::from))
        .collect();
    out.sort();
    out
}

async fn cases(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("spider-group"));
    world(server, &mut feed).await?;

    // Two, by the names their owner gave them.
    modl(server, &format!("{STAGE} spider('spidertron', -20, 0, 'Ana') spider('spidertron', -20, 10, 'Beto') rcon.print(1)")).await?;
    let ev = sent(
        server,
        &mut feed,
        "two named",
        json!({"vehicles": ["Ana", "beto", "Nobody"]}),
    )
    .await?;
    check!(
        "spider-group",
        ev["kind"] == json!("job_done")
            && names(&ev["data"]["result"]["arrived"]) == ["Ana", "Beto"],
        "both arrived: {ev}"
    );
    check!(
        "spider-group",
        names(&ev["data"]["result"]["left_out"]) == ["Nobody"],
        "the unknown name is told: {ev}"
    );
    there(server, "two", 4.0).await?;

    // Five, all of them given; another mod's among them. One sat in, one another engineer's, one nobody gave.
    modl(server, "storage.bolt = mod('engineer').create(0, game.surfaces.nauvis, game.forces.player, {x = 0, y = 40}, {1, 1, 1}, 'Bolt').id rcon.print(1)").await?;
    modl(server, &format!("{STAGE} for i = 1, 4 do spider('spidertron', -20, i * 8 - 40, 'S' .. i) end spider('t107-walker', -30, 0, 'Walker') \
        local sat = spider('spidertron', -30, 20, 'Sat') local c = s.create_entity{{name = 'character', position = {{-32, 20}}, force = e.force}} sat.set_driver(c) \
        spider('spidertron', -30, -20, 'Theirs', storage.engineers[storage.bolt]) spider('spidertron', -30, -30) \
        for i = 8, 6, -1 do storage.g[i] = nil end rcon.print(1)")).await?;
    let ev = sent(server, &mut feed, "all", json!({"all": true})).await?;
    check!(
        "spider-group",
        names(&ev["data"]["result"]["arrived"]) == ["S1", "S2", "S3", "S4", "Walker"],
        "the five given ones: {ev}"
    );
    let left = ev["data"]["result"]["left_out"].to_string();
    check!(
        "spider-group",
        left.contains("a character sits in it")
            && left.contains("Bolt's")
            && left.contains("nobody gave it to me"),
        "each one left out says why: {left}"
    );
    there(server, "five", 4.0).await?;

    // The ones the one who asks has selected with a remote.
    modl(server, &format!("{STAGE} local a = spider('spidertron', -20, 0) local b = spider('spidertron', -20, 10) spider('spidertron', -20, 30) storage.g[3] = nil \
        storage.test_players = {{[7] = {{index = 7, name = 'Ona', valid = true, connected = true, admin = true, force = game.forces.player, spidertron_remote_selection = {{a, b}}}}}} \
        storage.grants = {{[0] = {{[7] = true}}}} rec.speaker = {{index = 7, tick = game.tick}} rcon.print(1)")).await?;
    let ev = sent(server, &mut feed, "selected", json!({"selected": true})).await?;
    check!(
        "spider-group",
        ev["data"]["result"]["arrived"]
            .as_array()
            .is_some_and(|a| a.len() == 2),
        "the two selected: {ev}"
    );
    there(server, "selected", 4.0).await?;
    modl(server, "storage.engineers[0].speaker = nil rcon.print(1)").await?;

    // No remote before its technology: nothing is sent.
    modl(server, &format!("{STAGE} spider('spidertron', -20, 0, 'S1') spider('spidertron', -20, 10, 'S2') e.force.technologies['spidertron'].researched = false rcon.print(1)")).await?;
    let got = tool(&feed.game, "drive", json!({"all": true, "x": 60, "y": 0}))
        .await
        .err()
        .unwrap_or_default();
    println!("not researched: {got}");
    check!(
        "spider-group",
        got.contains("remote free once spidertron is researched"),
        "refused without the research: {got}"
    );
    modl(
        server,
        "game.forces.player.technologies['spidertron'].researched = true rcon.print(1)",
    )
    .await?;

    // Stop halts all of them.
    modl(
        server,
        &format!(
            "{STAGE} for i = 1, 3 do spider('spidertron', -60, i * 10, 'S' .. i) end rcon.print(1)"
        ),
    )
    .await?;
    tool(&feed.game, "drive", json!({"all": true, "x": 100, "y": 0})).await?;
    server
        .until("on the way", 30.0, async || {
            Ok((modl(
                server,
                "rcon.print(storage.g[1].position.x > -50 and storage.g[3].speed > 0)",
            )
            .await?
            .trim()
                == "true")
                .then_some(()))
        })
        .await?;
    tool(&feed.game, "stop", json!({})).await?;
    let going = modl(server, "local n = 0 for _, v in ipairs(storage.g) do if v.autopilot_destination then n = n + 1 end end rcon.print(n)").await?;
    check!(
        "spider-group",
        going.trim() == "0",
        "stop clears every destination: {going}"
    );

    // Two engineers, a group each, at once.
    let bolts = modl(server, &format!("{STAGE} local bolt = storage.engineers[storage.bolt] bolt.job = nil bolt.memory = nil spider('spidertron', -20, 0, 'M1') spider('spidertron', -20, 10, 'M2') \
        spider('spidertron', -20, -20, 'B1', bolt) spider('spidertron', -20, -30, 'B2', bolt) \
        local ok, res = pcall(mod('tools').run, storage.bolt, 'drive', {{all = true, x = 60, y = -50}}) storage.mine = {{storage.g[1], storage.g[2]}} storage.bolts = {{storage.g[3], storage.g[4]}} rcon.print(serpent.line({{ok, res}}))")).await?;
    println!("Bolt's drive: {bolts}");
    let ev = sent(
        server,
        &mut feed,
        "mine, beside Bolt's",
        json!({"all": true}),
    )
    .await?;
    check!(
        "spider-group",
        names(&ev["data"]["result"]["arrived"]) == ["M1", "M2"],
        "only mine: {ev}"
    );
    server
        .until("Bolt's group", 120.0, async || {
            Ok((modl(
                server,
                "rcon.print(storage.engineers[storage.bolt].job == nil)",
            )
            .await?
            .trim()
                == "true")
                .then_some(()))
        })
        .await?;
    let q = modl(server, "local out = {} for _, v in ipairs(storage.bolts) do out[#out+1] = math.floor(((v.position.x - 60)^2 + (v.position.y + 50)^2)^0.5) end rcon.print(table.concat(out, ' '))").await?;
    println!("Bolt's stand {q} tiles from their target");
    check!(
        "spider-group",
        q.split_whitespace()
            .all(|d| d.parse::<f64>().is_ok_and(|d| d <= 6.0)),
        "Bolt's went to Bolt's target: {q}"
    );
    Ok(())
}
