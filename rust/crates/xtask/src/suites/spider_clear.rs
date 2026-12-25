//! `clear` with several spidertrons, nobody aboard: they fight, come home, and their owner's targeting settings are as before
//! however the job ends - done, stopped, saved and loaded, the engineer dead. `SEAT`-like selector: `CASE=1,3`.

use super::spider_group::{STAGE, ended, jobs, walker_mod, world};
use super::util::{Feed, modl, tool};
use crate::case::{Selection, select};
use crate::harness::with_session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};
use std::sync::OnceLock;

fn options(save: Option<std::path::PathBuf>) -> StartOptions {
    let mut o = StartOptions::port(ports::TRAVEL);
    o.fixture_mods.push(walker_mod());
    o.save = save;
    o
}

/// What `CASE` takes.
pub(super) const SCENES: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

pub async fn run() -> R<()> {
    let _ = ASKED.set(select("CASE", &SCENES)?);
    with_session("spider-clear", async |s| {
        let dir = crate::server::private_dir(&[".local", "spider-clear"])?;
        let save = dir.join("mid.zip");
        s.server(options(None), async |server: &Server| {
            cases(server, &save).await
        })
        .await?;
        s.server(options(Some(save.clone())), async |server: &Server| {
            loaded(server).await
        })
        .await
    })
    .await
}

static ASKED: OnceLock<Selection> = OnceLock::new();

/// `CASE=1,3` runs only those scenes.
fn pick(case: &str) -> bool {
    ASKED.get().is_none_or(|a| a.take(case))
}

/// The owner's own targeting setting, told apart from what the job switches to (both on).
const OWNER: &str = "for _, v in ipairs(storage.g) do v.vehicle_automatic_targeting_parameters = {auto_target_without_gunner = false, auto_target_with_gunner = true} end ";

/// `n` given spidertrons west of the engineer with `rockets` each, and a nest with a worm 110 tiles east of them.
fn stage(n: usize, rockets: usize, more: &str) -> String {
    format!(
        "{STAGE} s.peaceful_mode = false for i = 1, {n} do local v = spider('spidertron', -20, i * 8 - 24, 'S' .. i) \
         if {rockets} > 0 then v.get_inventory(defines.inventory.spider_ammo).insert{{name = 'rocket', count = {rockets}}} end end {more} {OWNER} \
         local enemy = game.forces.enemy for _, p in ipairs({{{{90, -4}}, {{94, 4}}}}) do s.create_entity{{name = 'biter-spawner', position = p, force = enemy}} end \
         s.create_entity{{name = 'small-worm-turret', position = {{86, 0}}, force = enemy}} rec.entity.clear_items_inside() rec.entity.insert{{name = 'rocket', count = 7}} rcon.print(1)"
    )
}

/// More nests behind, for a fight long enough to be stopped, saved or died in (at game speed 1: `fighting`).
const FIELD: &str = "for i = 0, 23 do s.create_entity{name = 'biter-spawner', position = {96 + (i % 6) * 5, -20 + math.floor(i / 6) * 7}, force = game.forces.enemy} end";

/// {own: how many still have the owner's setting, of: how many are left, going: with a destination, nests: standing, rockets: the engineer's}
const STATE: &str = "local own, of, going = 0, 0, 0 for _, v in ipairs(storage.g) do if v.valid then of = of + 1 \
    local p = v.vehicle_automatic_targeting_parameters if not p.auto_target_without_gunner and p.auto_target_with_gunner then own = own + 1 end \
    if v.autopilot_destination then going = going + 1 end end end \
    local rec = storage.engineers[0] local e = rec.entity \
    rcon.print(helpers.table_to_json({own = own, of = of, going = going, job = rec.job and rec.job.kind or false, \
    nests = game.surfaces.nauvis.count_entities_filtered{area = {{60, -40}, {130, 110}}, force = 'enemy', type = {'unit-spawner', 'turret'}}, \
    rockets = e and e.valid and e.get_item_count('rocket'), x = e and e.valid and e.position.x}))";

async fn state(server: &Server) -> R<Value> {
    let q = modl(server, STATE).await?;
    serde_json::from_str(&q).map_err(|e| format!("{e}: {q}"))
}

/// The job's event, after `clear` with `args` on the nest.
async fn begun(feed: &Feed, what: &str, mut args: Value) -> R<Value> {
    args["x"] = json!(90);
    args["y"] = json!(0);
    args["radius"] = json!(30);
    let started = tool(&feed.game, "clear", args).await?;
    println!("{what}: {started}");
    Ok(started)
}

/// Until they are all firing and part of the field is down; the game is left at speed 1.
async fn fighting(server: &Server, n: usize) -> R<()> {
    server.lua("game.speed = 1 rcon.print(1)").await?;
    server
        .until("in the fight", 90.0, async || {
            let q = state(server).await?;
            let left = q["nests"].as_u64().unwrap_or(0);
            Ok(
                (q["own"] == json!(0) && q["of"] == json!(n) && left > 0 && left < 27)
                    .then_some(()),
            )
        })
        .await
}

fn restored(q: &Value, what: &str) -> R<()> {
    println!("{what}: {q}");
    check!(
        "spider-clear",
        q["own"] == q["of"] && q["going"] == json!(0) && q["job"] != json!("clear"),
        "{what}: every targeting setting as its owner had it, none left walking, the clear over: {q}"
    );
    Ok(())
}

async fn cleared(
    server: &Server,
    feed: &mut Feed,
    what: &str,
    before: usize,
    n: usize,
) -> R<Value> {
    let ev = ended(server, feed, what, before).await?;
    println!("{what} ended: {} {}", ev["kind"], ev["data"]);
    let q = state(server).await?;
    restored(&q, what)?;
    let r = &ev["data"]["result"];
    check!(
        "spider-clear",
        ev["kind"] == json!("job_done")
            && q["nests"] == json!(0)
            && r["nests_destroyed"] == json!(2)
            && r["worms_destroyed"] == json!(1),
        "{what}: cleared: {ev}"
    );
    check!(
        "spider-clear",
        r["spidertrons"].as_array().is_some_and(|a| a.len() == n),
        "{what}: each one told: {ev}"
    );
    // (No ammo moved from afar, and the engineer stayed.)
    check!(
        "spider-clear",
        q["rockets"] == json!(7) && q["x"].as_f64().is_some_and(|x| x.abs() < 3.0),
        "{what}: the engineer stayed, its rockets too: {q}"
    );
    Ok(r.clone())
}

async fn refused(feed: &Feed, what: &str, args: Value, say: &str) -> R<()> {
    let got = match begun(feed, what, args).await {
        Ok(v) => format!("started: {v}"),
        Err(e) => e,
    };
    println!("{what}: {got}");
    check!(
        "spider-clear",
        got.contains(say),
        "{what}: refused with '{say}': {got}"
    );
    Ok(())
}

async fn cases(server: &Server, save: &std::path::Path) -> R<()> {
    let mut feed = Feed::new(server.game("spider-clear"));
    world(server, &mut feed).await?;

    if pick("1") {
        // Two vanilla ones.
        modl(server, &stage(2, 100, "")).await?;
        let before = jobs(&feed);
        begun(&feed, "two", json!({"all": true})).await?;
        cleared(server, &mut feed, "two", before, 2).await?;
    }
    if pick("2") {
        // Five, another mod's among them; a sixth with somebody in it is named and left.
        modl(server, &stage(4, 200, "local w = spider('t107-walker', -28, 0, 'Walker') w.get_inventory(defines.inventory.spider_ammo).insert{name = 'rocket', count = 100} \
            local sat = spider('spidertron', -40, 30, 'Sat') sat.set_driver(s.create_entity{name = 'character', position = {-42, 30}, force = e.force}) \
            for _, y in ipairs({-18, -6, 6, 18}) do s.create_entity{name = 'medium-worm-turret', position = {108, y}, force = game.forces.enemy} end \
            for i = 0, 11 do s.create_entity{name = 'biter-spawner', position = {96 + (i % 2) * 5, -16 + math.floor(i / 2) * 7}, force = game.forces.enemy} end")).await?;
        modl(server, "local K = mod('jobs').kinds.clear local f = K.tick local acc = helpers.create_profiler(true) storage.calls = 0 local worst = helpers.create_profiler(true) \
            K.tick = function(...) local p = helpers.create_profiler() local a, b = f(...) p.stop() acc.add(p) storage.calls = storage.calls + 1 return a, b end \
            K.acc, K.was = acc, f rcon.print(1)").await?;
        let before = jobs(&feed);
        let started = begun(&feed, "five", json!({"all": true})).await?;
        check!(
            "spider-clear",
            started["left_out"]
                .to_string()
                .contains("a character sits in it"),
            "the one sat in is named: {started}"
        );
        let ev = ended(server, &mut feed, "five", before).await?;
        println!("five ended: {} {}", ev["kind"], ev["data"]);
        let q = state(server).await?;
        restored(&q, "five")?;
        check!(
            "spider-clear",
            ev["kind"] == json!("job_done")
                && q["nests"] == json!(0)
                && ev["data"]["result"]["spidertrons"]
                    .as_array()
                    .is_some_and(|a| a.len() == 5),
            "five: the field is cleared and each one told: {ev}"
        );
        println!("{}", server.mod_lua("local K = mod('jobs').kinds.clear K.tick = K.was rcon.print({'', 'five: ', K.acc, ' in ', storage.calls, ' ticks of the clear job'})").await?);
    }
    if pick("3") {
        // Refusals: no ammo in their slots; no remote researched.
        modl(server, &stage(2, 0, "")).await?;
        refused(&feed, "no ammo", json!({"all": true}), "can't be beaten").await?;
        modl(server, &stage(2, 1, FIELD)).await?;
        refused(
            &feed,
            "one rocket each",
            json!({"all": true}),
            "covers about",
        )
        .await?;
        restored(&state(server).await?, "after the refusals")?;
        modl(
            server,
            &format!(
                "{} e.force.technologies['spidertron'].researched = false rcon.print(1)",
                stage(2, 100, "")
            ),
        )
        .await?;
        refused(&feed, "not researched", json!({"all": true}), "remote").await?;
        modl(
            server,
            "game.forces.player.research_all_technologies() rcon.print(1)",
        )
        .await?;
    }
    if pick("4") {
        // One below 40% and one out of ammo go home; the others finish.
        modl(server, &stage(4, 200, FIELD)).await?;
        let before = jobs(&feed);
        begun(&feed, "pulled out", json!({"all": true})).await?;
        fighting(server, 4).await?;
        modl(server, "storage.g[1].health = storage.g[1].max_health * 0.3 storage.g[2].get_inventory(defines.inventory.spider_ammo).clear() rcon.print(1)").await?;
        server.lua("game.speed = 5 rcon.print(1)").await?;
        let ev = ended(server, &mut feed, "pulled out", before).await?;
        println!("pulled out ended: {} {}", ev["kind"], ev["data"]);
        restored(&state(server).await?, "pulled out")?;
        let told = ev["data"]["result"]["spidertrons"].to_string();
        check!(
            "spider-clear",
            told.contains("below 40% health") && told.contains("out of ammo"),
            "why each went home: {told}"
        );
        let back = modl(server, "local out = {} for i = 1, 2 do out[i] = math.floor(((storage.g[i].position.x + 20)^2 + (storage.g[i].position.y - (i * 8 - 24))^2)^0.5) end rcon.print(table.concat(out, ' '))").await?;
        check!(
            "spider-clear",
            back.split_whitespace()
                .all(|d| d.parse::<f64>().is_ok_and(|d| d <= 8.0)),
            "both are back where they came from: {back}"
        );
    }
    if pick("5") {
        // Stop in mid-clear.
        modl(server, &stage(3, 200, FIELD)).await?;
        begun(&feed, "stopped", json!({"all": true})).await?;
        fighting(server, 3).await?;
        // (Each one's spot is past the reach of every worm standing.)
        let inside = modl(server, "local n = 0 for _, m in ipairs(storage.engineers[0].job.fleet) do for _, w in ipairs(game.surfaces.nauvis.find_entities_filtered{force = 'enemy', type = 'turret'}) do \
            if m.spot and ((m.spot.x - w.position.x)^2 + (m.spot.y - w.position.y)^2)^0.5 <= w.prototype.attack_parameters.range then n = n + 1 end end end rcon.print(n)").await?;
        check!(
            "spider-clear",
            inside.trim() == "0",
            "no spot inside a worm's reach: {inside}"
        );
        tool(&feed.game, "stop", json!({})).await?;
        restored(&state(server).await?, "stopped")?;
        server.lua("game.speed = 5 rcon.print(1)").await?;
    }
    if pick("6") {
        // Two engineers with a group each.
        modl(server, "storage.bolt = mod('engineer').create(0, game.surfaces.nauvis, game.forces.player, {x = 0, y = 40}, {1, 1, 1}, 'Bolt').id rcon.print(1)").await?;
        let code = stage(
            2,
            100,
            "local bolt = storage.engineers[storage.bolt] bolt.job = nil bolt.memory = nil \
            for i = 1, 2 do local v = spider('spidertron', -20, 60 + i * 8, 'B' .. i, bolt) v.get_inventory(defines.inventory.spider_ammo).insert{name = 'rocket', count = 100} end \
            for _, p in ipairs({{90, 66}, {94, 74}}) do s.create_entity{name = 'biter-spawner', position = p, force = game.forces.enemy} end",
        );
        modl(server, &code).await?;
        let bolts = modl(server, "local ok, res = pcall(mod('tools').run, storage.bolt, 'clear', {all = true, x = 90, y = 70, radius = 20}) rcon.print(serpent.line({ok, res}))").await?;
        println!("Bolt's clear: {bolts}");
        check!(
            "spider-clear",
            bolts.contains("2 spidertron(s)"),
            "Bolt's started: {bolts}"
        );
        let mine = tool(
            &feed.game,
            "clear",
            json!({"all": true, "x": 90, "y": 0, "radius": 20}),
        )
        .await?;
        println!("mine beside it: {mine}");
        server
            .until("both cleared", 200.0, async || {
                Ok((modl(server, "rcon.print(storage.engineers[0].job == nil and storage.engineers[storage.bolt].job == nil)").await?.trim() == "true").then_some(()))
            })
            .await?;
        feed.poll().await?;
        let q = state(server).await?;
        restored(&q, "two engineers")?;
        check!(
            "spider-clear",
            q["nests"] == json!(0),
            "both groups' nests are gone: {q}"
        );
    }
    if pick("7") {
        // The engineer dies in mid-clear.
        modl(server, &stage(3, 200, FIELD)).await?;
        begun(&feed, "death", json!({"all": true})).await?;
        fighting(server, 3).await?;
        modl(server, "storage.engineers[0].entity.die() rcon.print(1)").await?;
        restored(&state(server).await?, "after the death")?;
        server.lua("game.speed = 5 rcon.print(1)").await?;
        feed.poll().await?;
        feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    }
    if pick("8") {
        // Worms that out-range their rockets: whatever it decides, the settings are its owner's again and what was lost is told.
        modl(server, &stage(3, 200, "for _, y in ipairs({-9, 0, 9}) do s.create_entity{name = 'behemoth-worm-turret', position = {104, y}, force = game.forces.enemy} end")).await?;
        let before = jobs(&feed);
        match begun(&feed, "behemoths", json!({"all": true})).await {
            Ok(_) => {
                let ev = ended(server, &mut feed, "behemoths", before).await?;
                println!("behemoths ended: {} {}", ev["kind"], ev["data"]);
            }
            Err(e) => println!("behemoths refused: {e}"),
        }
        restored(&state(server).await?, "behemoths")?;
    }
    if pick("9") {
        measure(server, &mut feed).await?;
    }
    // Saved in mid-clear; the second server loads it (`loaded`).
    modl(server, &stage(3, 200, FIELD)).await?;
    begun(&feed, "saved", json!({"all": true})).await?;
    fighting(server, 3).await?;
    server.keep_save(save).await?;
    Ok(())
}

/// Predicted against taken: the estimate's figure and what the worst-hit one lost, with how long the fight took.
async fn measure(server: &Server, feed: &mut Feed) -> R<()> {
    const WATCH: &str = "local K = mod('jobs').kinds.clear if not storage.watched then storage.watched = true local f = K.tick \
        K.tick = function(rec, job) if job.fleet then local w = storage.watch or {} storage.watch = w \
            for _, m in ipairs(job.fleet) do if m.vehicle.valid and m.vehicle.health < m.health then w.first_hit = w.first_hit or game.tick w.last_hit = game.tick end end \
            local hurt, left = false, 0 for _, g in ipairs(job.groups) do for _, t in ipairs(g) do if not t.valid then hurt = true else left = left + 1 if t.health < t.max_health then hurt = true end end end end \
            if hurt then w.first_shot = w.first_shot or game.tick end if left == 0 then w.down = w.down or game.tick end end \
        return f(rec, job) end end storage.watch = nil rcon.print(1)";
    // (name, spidertrons, research kept as the world's, what stands there)
    let worms = |name: &str, list: &str| {
        format!(
            "for _, p in ipairs({{{list}}}) do s.create_entity{{name = '{name}', position = p, force = game.forces.enemy}} end"
        )
    };
    let scenes: [(&str, usize, bool, String); 7] = [
        ("small group", 2, true, String::new()),
        (
            "behemoths",
            3,
            true,
            worms("behemoth-worm-turret", "{104, -9}, {104, 0}, {104, 9}"),
        ),
        ("small group early", 2, false, String::new()),
        (
            "many medium worms",
            5,
            true,
            worms(
                "medium-worm-turret",
                "{100, -20}, {100, -14}, {100, -8}, {100, -2}, {100, 4}, {100, 10}, {100, 16}, {106, -17}, {106, -5}, {106, 7}, {106, 13}, {106, 1}",
            ),
        ),
        (
            "many medium early",
            5,
            false,
            worms(
                "medium-worm-turret",
                "{100, -14}, {100, -7}, {100, 0}, {100, 7}, {100, 14}, {106, -10}, {106, 0}, {106, 10}",
            ),
        ),
        (
            "another nest's worms",
            3,
            true,
            worms("behemoth-worm-turret", "{70, -42}, {70, 42}"),
        ),
        // (Late: the nests send behemoth biters.)
        (
            "late nests",
            3,
            true,
            "game.forces.enemy.set_evolution_factor(0.95, s)".into(),
        ),
    ];
    for (name, n, researched, more) in scenes {
        // (Early: nothing researched but the remote; no damage or speed bonus.)
        let tech = if researched {
            "game.forces.player.research_all_technologies() "
        } else {
            "game.forces.player.reset() game.forces.player.technologies.spidertron.researched = true "
        };
        modl(server, &stage(n, 200, &format!("{tech}{more}"))).await?;
        modl(server, WATCH).await?;
        let before = jobs(feed);
        // (Every scene is taken on: a refused one would leave its estimate unmeasured.)
        let started = begun(feed, name, json!({"all": true}))
            .await
            .map_err(|e| format!("{name}: refused: {e}"))?;
        let ev = ended(server, feed, name, before).await?;
        let lost: Vec<i64> = ev["data"]["result"]["spidertrons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["health_lost"].as_i64())
            .collect();
        let w = modl(
            server,
            "rcon.print(helpers.table_to_json(storage.watch or {}))",
        )
        .await?;
        let worst = lost.iter().copied().max().unwrap_or(-1);
        let predicted = started["estimate"]["health_lost_if_one_takes_it_all"]
            .as_i64()
            .unwrap_or(-1);
        println!(
            "MEASURE {name}: predicted {predicted} worst taken {worst} all {lost:?} {w} {}",
            ev["kind"]
        );
        check!(
            "spider-clear",
            worst >= 0 && predicted >= worst,
            "{name}: the estimate ({predicted}) is not under what the worst-hit one took ({worst})"
        );
        modl(server, "for _, v in ipairs(storage.g) do if v.valid then v.destroy() end end storage.engineers[0].job = nil rcon.print(1)").await?;
    }
    modl(
        server,
        "game.forces.player.research_all_technologies() rcon.print(1)",
    )
    .await?;
    modl(
        server,
        "game.forces.enemy.set_evolution_factor(0, game.surfaces.nauvis) rcon.print(1)",
    )
    .await?;
    Ok(())
}

async fn loaded(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("spider-clear-2"));
    server.lua("rcon.print(1)").await?;
    server.lua("game.speed = 5 rcon.print(1)").await?;
    let q = state(server).await?;
    println!("as loaded: {q}");
    check!(
        "spider-clear",
        q["job"] == json!("clear") && q["own"] == json!(0),
        "loaded mid-clear: {q}"
    );
    server
        .until("done after the load", 200.0, async || {
            Ok((modl(server, "rcon.print(storage.engineers[0].job == nil)")
                .await?
                .trim()
                == "true")
                .then_some(()))
        })
        .await?;
    feed.poll().await?;
    let q = state(server).await?;
    restored(&q, "after the load")?;
    check!(
        "spider-clear",
        q["nests"] == json!(0),
        "it finished what it started: {q}"
    );
    Ok(())
}
