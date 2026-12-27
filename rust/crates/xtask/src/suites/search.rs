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

/// The first call of a question and each tick's share of the reading and the grouping, timed one by one until `find`
/// has its whole answer; then the answering call alone. At most 100 ticks a command (a log line holds no more).
const COST: &str = "local _, rec = next(storage.engineers) local I, V = mod('production.index'), mod('production.index_view') \
    local function timed(f) local p = helpers.create_profiler() f() p.stop() return p end local out, n = {''}, 0 \
    local function put(tag, p) if n % 9 == 0 then out[#out + 1] = {''} end local g = out[#out] g[#g + 1] = tag g[#g + 1] = p n = n + 1 end \
    local function ask() local r = V.report(rec, WHAT) return r and r.scanning end \
    if FIRST then storage.find_index = nil put(';first=', timed(ask)) end \
    while n < 100 and ask() do put(';tick=', timed(function() I.tick() end)) end \
    local more = ask() if not more then put(';answer=', timed(ask)) end \
    log{'', '#COST MARK', out} rcon.print(more and 'more' or 'done')";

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
            "3 assembling-machine-1 making iron-gear-wheel, x 9 to 22, y -1 to 2, nearest at (10.5,0.5) (10 tiles), all no power, your force's: not mine to take",
            "2 assembling-machine-1 making iron-gear-wheel, x 9 to 16, y 29 to 32, nearest at (10.5,30.5) (32 tiles), all no power, your force's: not mine to take",
        ]),
        "two groups, nearest first"
    );
    check_eq!(
        "search/stored",
        r.result["stored"],
        json!([
            "150 iron-gear-wheel in 2 wooden-chest, x -11 to -9, y 0 to 1, nearest at (-9.5,0.5) (9 tiles), your force's: not mine to take"
        ]),
        "touching chests are one"
    );
    check!(
        "search/to-take",
        r.result["to_take"]
            .as_str()
            .is_some_and(|t| t.matches("ping it").count() == 1),
        "what would let it take them, once for all of them: {}",
        r.result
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
                .is_some_and(|l| l.starts_with("1 burner-mining-drill mining iron-ore")),
        "the patch and the drill on it: {}",
        r.result
    );

    // Something crafted with none anywhere: how it is had, not "explore further".
    for (name, how) in [
        ("iron-chest", "craft it (craft recipe=iron-chest)"),
        ("gun-turret", "its recipe isn't researched yet"),
    ] {
        let r = feed.game.tool("find", json!({"name": name})).await?;
        check!(
            "search/find-crafted",
            !r.ok && r.error.contains(how) && !r.error.contains("explore"),
            "{name}: {} {}",
            r.result,
            r.error
        );
    }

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
        for what in ["iron-gear-wheel", "iron-plate"] {
            measure_cost(server, count, what).await?;
        }
        // (A base this big answers "scanning" first: asked again until it has it, as the model would.)
        let r = server
            .until("the whole answer", 120.0, async || {
                let r = feed
                    .game
                    .tool("find", json!({"name": "iron-gear-wheel"}))
                    .await?;
                Ok((!r.ok || r.result["scanning"].is_null()).then_some(r))
            })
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
    // A chunk generated after the surface was listed is looked through too, and nothing is read twice.
    check_eq!(
        "search/late-chunk",
        server.mod_lua(LATE).await?.trim(),
        "20001",
        "every assembler, the far one too"
    );
    Ok(())
}

/// One more assembler on a chunk generated now, then the whole reading (stepped here): how many make gears.
const LATE: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s = e.surface local I = mod('production.index') \
    s.request_to_generate_chunks({3000, 3000}, 0) s.force_generate_chunk_requests() \
    s.create_entity{name = 'assembling-machine-1', position = {3010.5, 3010.5}, force = e.force}.set_recipe('iron-gear-wheel') \
    storage.find_index = nil local data = I.get(s, e.force) \
    for _ = 1, 100000 do if data then break end I.tick() data = I.get(s, e.force) end \
    rcon.print(#data.machines['iron-gear-wheel'])";

async fn measure_cost(server: &Server, count: u32, what: &str) -> R<()> {
    let (mut first, mut answer, mut ticks) = (0.0, 0.0, Vec::new());
    for batch in 0.. {
        let code = COST
            .replace("WHAT", &format!("'{what}'"))
            .replace("FIRST", if batch == 0 { "true" } else { "false" })
            .replace("MARK", &format!("{count} {what} {batch}"));
        let more = server.mod_lua(&code).await?;
        // (The log is read behind the reply.)
        let mark = format!(": #COST {count} {what} {batch};");
        let line = server
            .until("the timing line", 10.0, async || {
                let log = server.log();
                Ok(log
                    .lines()
                    .rev()
                    .find_map(|l| Some(l[l.rfind(&mark)? + mark.len() - 1..].to_string())))
            })
            .await?;
        for item in line.split(';').skip(1) {
            let Some((tag, value)) = item.split_once("=Duration: ") else {
                continue;
            };
            let ms: f64 = value
                .trim()
                .trim_end_matches("ms")
                .parse()
                .unwrap_or(f64::NAN);
            match tag {
                "first" => first = ms,
                "answer" => answer = ms,
                _ => ticks.push(ms),
            }
        }
        if more.trim() == "done" {
            break;
        }
        check!(
            "search/cost-ends",
            batch < 40,
            "{count} {what}: still not read"
        );
    }
    let slow: Vec<String> = ticks
        .iter()
        .enumerate()
        .filter(|(_, t)| **t > 4.0)
        .map(|(i, t)| format!("{i}:{t:.1}"))
        .collect();
    println!("COSTMS slow ticks {count} {what}: {}", slow.join(" "));
    ticks.sort_by(f64::total_cmp);
    let at = |q: f64| {
        ticks
            .get(((ticks.len() as f64 * q) as usize).min(ticks.len().saturating_sub(1)))
            .copied()
            .unwrap_or(0.0)
    };
    println!(
        "COSTMS {count} {what}: first call {first:.2}, answer {answer:.2}, {} ticks: median {:.2}, p99 {:.2}, max {:.2}, over 4 ms {}",
        ticks.len(),
        at(0.5),
        at(0.99),
        at(1.0),
        ticks.iter().filter(|t| **t > 4.0).count()
    );
    Ok(())
}
