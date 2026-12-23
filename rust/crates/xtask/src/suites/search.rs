//! `find` over the base: who makes an item, where it is stored and its ghosts, a line per group; and what the reading
//! costs on a base the size of the owner's (1,500) and on 50,000 (COSTMS lines).
use super::util::{Feed, flat};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::json;

pub async fn run() -> R<()> {
    with_server("search", StartOptions::port(ports::SEARCH), body).await
}

const LAYOUT: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s, f = e.surface, e.force e.teleport({0, 0}) \
    local function put(name, x, y, extra) local t = {name = name, position = {x, y}, force = f} for k, v in pairs(extra or {}) do t[k] = v end return s.create_entity(t) end \
    for _, p in ipairs{{10.5, 0.5}, {15.5, 0.5}, {20.5, 0.5}, {10.5, 30.5}, {14.5, 30.5}} do put('assembling-machine-1', p[1], p[2]).set_recipe('iron-gear-wheel') end \
    put('wooden-chest', -10.5, 0.5).insert{name = 'iron-gear-wheel', count = 100} put('wooden-chest', -9.5, 0.5).insert{name = 'iron-gear-wheel', count = 50} \
    for _, x in ipairs{-10.5, -6.5} do put('entity-ghost', x, 20.5, {inner_name = 'assembling-machine-1'}) end \
    f.chart(s, {{-64, -64}, {64, 64}}) \
    s.create_entity{name = 'iron-ore', position = {30.5, -20.5}, amount = 500} put('burner-mining-drill', 31, -20) rcon.print(1)";

/// `count` buildings on their own surface, a fifth furnaces and two fifths each gear assemblers and chests of plates; the
/// engineer in the middle.
fn bench(count: u32) -> String {
    format!(
        "local _, rec = next(storage.engineers) local e = rec.entity local s = game.surfaces['bench'] or game.create_surface('bench') \
         s.generate_with_lab_tiles = true s.request_to_generate_chunks({{0, 0}}, 15) s.force_generate_chunk_requests() \
         for _, c in ipairs(s.find_entities_filtered{{}}) do if c.type ~= 'character' then c.destroy() end end \
         local side = math.ceil(math.sqrt({count})) for i = 0, {count} - 1 do \
           local x, y = (i % side - side / 2) * 4 + 2.5, (math.floor(i / side) - side / 2) * 4 + 2.5 local k = i % 5 \
           if k < 2 then s.create_entity{{name = 'assembling-machine-1', position = {{x, y}}, force = e.force}}.set_recipe('iron-gear-wheel') \
           elseif k < 4 then s.create_entity{{name = 'wooden-chest', position = {{x, y}}, force = e.force}}.insert{{name = 'iron-plate', count = 10}} \
           else s.create_entity{{name = 'stone-furnace', position = {{x, y}}, force = e.force}} end end \
         e.teleport({{0.5, 0.5}}, s) rcon.print(s.count_entities_filtered{{force = e.force}} - 1)"
    )
}

/// Each step timed on its own; one log line holds them all (a log line starts with the whole command).
const COST: &str = "local _, rec = next(storage.engineers) local e = rec.entity local I, V = mod('production.index'), mod('production.index_view') \
    local function timed(f) local p = helpers.create_profiler() f() p.stop() return p end storage.find_index = nil \
    local first = timed(function() I.get(e.surface, e.force) end) local ticks, groups = 0, {''} \
    while not I.get(e.surface, e.force) do if ticks % 9 == 0 then groups[#groups + 1] = {''} end local g = groups[#groups] \
      g[#g + 1] = ';' g[#g + 1] = timed(function() I.tick() end) ticks = ticks + 1 end \
    local function grouped() local steps, n = {''}, 0 \
      while V.report(rec, 'iron-gear-wheel').scanning or V.report(rec, 'iron-plate').scanning do \
        if n % 9 == 0 then steps[#steps + 1] = {''} end local g = steps[#steps] g[#g + 1] = ';' g[#g + 1] = timed(function() I.tick() end) n = n + 1 end \
      return steps end \
    log{'', '#COST first-call=', first, ' find-made=', timed(function() V.report(rec, 'iron-gear-wheel') end), \
      ' find-stored=', timed(function() V.report(rec, 'iron-plate') end), ' ticks=', groups, ' group=', grouped()} rcon.print(ticks)";

async fn body(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("search-test"));
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    check_eq!(
        "search/setup",
        server.mod_lua(LAYOUT).await?.trim(),
        "1",
        "set up"
    );

    let r = feed
        .game
        .tool("find", json!({"name": "iron-gear-wheel"}))
        .await?;
    check!("search/find", r.ok, "{}", r.error);
    check_eq!(
        "search/made",
        r.result["made"],
        json!([
            "3 assembling-machine-1 making iron-gear-wheel, x 9 to 22, y -1 to 2, nearest at (10.5,0.5) (10 tiles), all no power, your force's",
            "2 assembling-machine-1 making iron-gear-wheel, x 9 to 16, y 29 to 32, nearest at (10.5,30.5) (32 tiles), all no power, your force's",
        ]),
        "two groups, nearest first"
    );
    check_eq!(
        "search/stored",
        r.result["stored"],
        json!([
            "150 iron-gear-wheel in 2 wooden-chest, x -11 to -9, y 0 to 1, nearest at (-9.5,0.5) (9 tiles), your force's"
        ]),
        "touching chests are one"
    );

    let r = feed
        .game
        .tool("find", json!({"name": "assembling-machine-1"}))
        .await?;
    check!("search/find-building", r.ok, "{}", r.error);
    check_eq!(
        "search/ghosts",
        r.result["ghosts"],
        json!([
            "2 assembling-machine-1 ghosts, x -12 to -5, y 19 to 22, nearest at (-6.5,20.5) (21 tiles)"
        ]),
        "ghosts"
    );

    let r = feed.game.tool("find", json!({"name": "iron-ore"})).await?;
    check!("search/find-ore", r.ok, "{}", r.error);
    check!(
        "search/drill",
        r.result["found"].is_array()
            && r.result["made"][0]
                .as_str()
                .is_some_and(|l| l.starts_with("1 burner-mining-drill making iron-ore")),
        "the patch and the drill on it: {}",
        r.result
    );

    let ping = "rcon.print(mod('marks').annotate(0, 1, '[gps=15.5,0.5]'))";
    check_eq!(
        "search/ping",
        server.mod_lua(ping).await?.trim(),
        "(15.5,0.5) [3 assembling-machine-1 making iron-gear-wheel]",
        "the line pointed at"
    );

    let r = feed
        .game
        .tool("goal", json!({"action": "add", "item": "iron-gear-wheel"}))
        .await?;
    check!("search/goal", r.ok, "{}", r.error);
    check!(
        "search/goal-notice",
        r.result["base_already_makes"][0]
            .as_str()
            .is_some_and(|l| l.starts_with("3 assembling-machine-1 making iron-gear-wheel, ")),
        "the base makes it: {}",
        r.result
    );
    let id = r.result["id"].clone();
    let r = feed
        .game
        .tool("goal", json!({"action": "cancel", "id": id}))
        .await?;
    check!("search/goal-cancel", r.ok, "{}", r.error);

    for count in [1500, 50000] {
        let built = server.mod_lua(&bench(count)).await?;
        check_eq!("search/bench", built.trim(), count.to_string(), "built");
        let ticks = server.mod_lua(COST).await?;
        // (The log is read behind the reply.)
        let line = server
            .until("the timing line", 10.0, async || {
                let log = server.log();
                Ok(log
                    .lines()
                    .rev()
                    .find_map(|l| Some(l[l.rfind(": #COST first-call=")? + 2..].to_string())))
            })
            .await?;
        report(count, ticks.trim(), &line);
        let r = feed
            .game
            .tool("find", json!({"name": "iron-gear-wheel"}))
            .await?;
        let made = r.result["made"].as_array().cloned().unwrap_or_default();
        check!(
            "search/large",
            r.ok && made.len() == 6 && made[5].as_str().is_some_and(|l| l.starts_with("and ")),
            "five groups and the rest, of {count}: {} {}",
            r.result,
            r.error
        );
    }
    Ok(())
}

fn report(count: u32, ticks: &str, line: &str) {
    let ms = |text: &str| -> Vec<f64> {
        text.split("Duration: ")
            .skip(1)
            .filter_map(|t| t.split("ms").next()?.parse().ok())
            .collect()
    };
    let (calls, steps) = line.split_once(" ticks=").unwrap_or((line, ""));
    let (steps, grouping) = steps.split_once(" group=").unwrap_or((steps, ""));
    let (steps, grouping) = (ms(steps), ms(grouping));
    println!(
        "COSTMS {count}: grouping {} ticks, max {:.2} ms",
        grouping.len(),
        grouping.iter().fold(0.0_f64, |a, b| a.max(*b))
    );
    let max = steps.iter().fold(0.0_f64, |a, b| a.max(*b));
    let mean = steps.iter().sum::<f64>() / steps.len().max(1) as f64;
    println!(
        "COSTMS {count}: first call, find made, find stored = {:?} ms; {ticks} ticks ({} timed), mean {mean:.2} ms, max {max:.2} ms",
        ms(calls),
        steps.len()
    );
}
