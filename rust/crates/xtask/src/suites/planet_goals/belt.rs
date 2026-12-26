//! Belt lines (belt_line.lua).
use super::{is_match, lua_json, modlua, or, s};
use crate::case::number;
use crate::planets::World;
use crate::suites::util::{num, tpl, wait_ticks};
use crate::timing;
use crate::{R, check, check_eq, check_match};
use engineer_core::wire;
use regex::Regex;
use serde_json::{Value, json};
use std::time::Duration;

/// Counts, in the job running at each reading, the steps inserting the line's ore into one of its furnaces (nobody may carry ore to
/// a belt-fed furnace).
pub const BELT_PROBE: &str = concat!(
    r#"local rec = storage.engineers[0] local goal for _, x in pairs((storage.goals and storage.goals[0] or {list = {}}).list) do if x.line then goal = x end end "#,
    r#"local o = {job = rec.job and rec.job.describe or "-", hand = 0, placed = false} "#,
    r#"if goal and goal.block and goal.block.belt then local L = goal.block.belt local ing = prototypes.recipe[goal.line.recipe].ingredients[1].name "#,
    r#"for _, st in ipairs(rec.job and rec.job.steps or {}) do if st.action == "insert" and st.item == ing then for _, p in ipairs(L.furnaces) do "#,
    r#"if math.abs(st.x - p.x) < 1.5 and math.abs(st.y - p.y) < 1.5 then o.hand = o.hand + 1 end end end end o.placed = goal.block.placed or false end "#,
    r#"rcon.print(helpers.table_to_json(o))"#,
);

#[derive(Default)]
pub struct BeltOpts {
    pub tol: Option<f64>,
    pub patch: Option<[i64; 4]>,
    pub fitted: bool,
    pub skipped: bool,
    pub partial: bool,
    pub low: Option<(i64, i64)>,
    pub built: bool,
    /// Then a drill is taken out as a player would, and asked for again (taken.rs).
    pub taken: bool,
}

/// The line's state: its output chests' sum, each lane's contents along its belt, drills dropping onto it, the fuel chest.
fn belt_state(id: &str, item: &str) -> String {
    modlua("")
        + &tpl(
            concat!(
                r#"local rec = storage.engineers[0] local s = rec.entity.surface local goal for _, x in pairs(storage.goals[0].list) do if x.id == "@id@" then goal = x end end "#,
                r#"local L = goal.block.belt local out = 0 for _, p in ipairs(L.chests) do local c = s.find_entities_filtered{type = "container", position = p, radius = 0.5}[1] if c then out = out + c.get_item_count("@item@") end end "#,
                r#"local lanes = {{n = 0}, {n = 0}} for _, p in ipairs(L.belts) do local bt = s.find_entities_filtered{type = "transport-belt", position = p, radius = 0.3}[1] "#,
                r#"if bt then for i = 1, 2 do for _, it in pairs(bt.get_transport_line(i).get_contents()) do lanes[i][it.name] = (lanes[i][it.name] or 0) + it.count lanes[i].n = lanes[i].n + it.count end end end end "#,
                r#"local onto = 0 for _, p in ipairs(L.drills) do local d = s.find_entities_filtered{type = "mining-drill", position = p, radius = 0.5}[1] "#,
                r#"if d and s.find_entities_filtered{type = "transport-belt", position = d.drop_position, radius = 0.3}[1] then onto = onto + 1 end end "#,
                r#"local fd, fdn, feed = 0, 0, 0 for _, x in ipairs(L.feeder and L.feeder.drills or {}) do fdn = fdn + 1 local d = s.find_entities_filtered{type = "mining-drill", position = x.position, radius = 0.5}[1] "#,
                r#"if d and d.mining_target and s.find_entities_filtered{type = "transport-belt", position = d.drop_position, radius = 0.3}[1] then fd = fd + 1 end end "#,
                r#"for _, x in ipairs(L.feeder and L.feeder.belts or {}) do local bt = s.find_entities_filtered{type = "transport-belt", position = x.position, radius = 0.3}[1] "#,
                r#"if bt then feed = feed + bt.get_transport_line(1).get_item_count(goal.line.fuel or "") + bt.get_transport_line(2).get_item_count(goal.line.fuel or "") end end "#,
                r#"local fc = L.fuel_chest and s.find_entities_filtered{type = "container", position = L.fuel_chest, radius = 0.5}[1] "#,
                r#"rcon.print(helpers.table_to_json({tick = game.tick, out = out, lanes = lanes, onto = onto, drills = #L.drills, furnaces = #L.furnaces, belts = #L.belts, "#,
                r#"fuel = goal.line.fuel or "", ore = prototypes.recipe[goal.line.recipe].ingredients[1].name, fuel_chest = fc and fc.get_item_count(goal.line.fuel) or -1, "#,
                r#"ore_lane = L.ore_lane, fuel_lane = L.fuel_lane, problem = goal.belt_problem or "", status = goal.status, "#,
                r#"fuel_drills = fdn, fuel_drills_onto = fd, feeder_fuel = feed, chests = s.count_entities_filtered{type = "container", force = "player"}}))"#,
            ),
            &[("id", &id), ("item", &item)],
        )
}

/// The mod's own build log as it stands (its last lines). The run's `log` ends where the goal completes.
async fn log_now(world: &World<'_>) -> R<Vec<String>> {
    let p = world.game.poll_full(0, false, false, 0).await?;
    let lines = p["build_log"].as_array().into_iter().flatten();
    Ok(lines.map(|l| s(&l["text"])).collect())
}

/// Lines of the build log that mine fuel by hand after the goal first measured its rate (the line running). The mod words
/// it "mining coal", "gathering coal for fuel" or plain "gathering coal". `run`: the log to the goal's completion, `now`:
/// the mod's afterwards (all of it later, when the "automated" line has dropped off it). None: the run never said a goal
/// was automated (nor does the mod's log), or there's no log now.
fn hand_mined(run: &[String], now: &[String]) -> Option<usize> {
    let automated = |log: &[String]| log.iter().position(|t| t.contains("is automated: "));
    // (The watcher reads the log before the goal's status: completed in between, the line is only in the log read now.)
    automated(run).or(automated(now))?;
    if now.is_empty() {
        return None;
    }
    let mined = |t: &&String| {
        is_match(
            r"\bmining (coal|peat)\b|\bgathering [\w-]+ for fuel|\bgathering (coal|peat)($| \()",
            t,
        )
    };
    // (Followed by the round that refuels what is loose, a drill of its own beside the line among it, it wasn't for the line.)
    let after = &now[automated(now).unwrap_or(0)..];
    let loose = |i: usize| {
        after
            .get(i + 1)
            .is_some_and(|t| t.contains("refueling machines"))
    };
    Some(
        (0..after.len())
            .filter(|&i| mined(&&after[i]) && !loose(i))
            .count(),
    )
}

/// `st.lanes[st.<which> - 1]`.
fn lane<'a>(st: &'a Value, which: &str) -> &'a Value {
    &st["lanes"][(st[which].as_u64().unwrap_or(0) as usize).wrapping_sub(1)]
}

/// A belt line's delivery: fed by its own drills on a belt, every drill dropping onto it, ore only on one lane and fuel only on the
/// other, nobody carrying ore to its furnaces; then, after warm-up, its own output chests counted over a full game minute against
/// the goal's rate; then the fuel chest drained, refilled and output going on. (`hand`: the insert steps the watcher saw; the
/// watcher doesn't run during these checks, so one count serves both assertions.)
pub async fn belt_line(
    opts: &BeltOpts,
    world: &World<'_>,
    created: &Value,
    last: &Value,
    log: &[String],
    hand: f64,
) -> R<String> {
    const CASE: &str = "planet-goals/belt";
    let server = world.server;
    let (item, id) = (s(&created["item"]), s(&created["id"]));
    // (The goal's rate a minute, the unit this test measures in.)
    let rate = (num(&created["target_per_second"]) * 60.0).round();
    let fed = or(&created["fed"], "");
    check_match!(
        CASE,
        fed,
        r"^by its own drills on a belt \(",
        "planned as a belt line: {}",
        s(&created["fed"])
    );
    check_match!(
        CASE,
        fed,
        r", [\d.]+ [\w-]+/s in all",
        "fed says the fuel a second: {}",
        s(&created["fed"])
    );
    let state_lua = belt_state(&id, &item);
    let read = async || lua_json(world, &state_lua).await;
    // The site search's worst case, run on a copy of the goal: every layout and (with fuel drills) every feeder checked in full,
    // none taken, call by call (belt_line.step, one call a tick in play), each call timed by the profiler.
    // (`STICK` ms: about what a long call of it takes on a quiet host.)
    const STICK: f64 = 5.0;
    let mut replies = String::new();
    let mut steps = String::new();
    // (The same calls three times, each call's least: a busy machine or a collector pause isn't the search's cost.)
    for _ in 0..3 {
        steps = world
        .lua(
            &(modlua(r#"M.B = mod('belt_line')"#)
                + &timing::yard(STICK)
                + &tpl(
                    concat!(
                        r#"local rec = storage.engineers[0] local goal for _, x in pairs(storage.goals[0].list) do if x.id == "@id@" then goal = x end end "#,
                        r#"local copy = {line = goal.line, kit = goal.kit, item = goal.item} local home = rec.auto.home or rec.entity.position local done, n, calls = false, nil, 0 "#,
                        r#"while not done and calls < 500 do calls = calls + 1 local p = helpers.create_profiler() local _, code, k = M.B.step(rec, copy, home, {}, true) p.stop() "#,
                        r#"rcon.print({"", "call ", calls, ": ", p}) if code then done, n = true, k end end rcon.print("tried " .. tostring(n) .. " of " .. M.B.TRIES)"#,
                    ),
                    &[("id", &id)],
                )),
        )
        .await?;
        replies.push_str(&steps);
        replies.push('\n');
    }
    let samples = timing::repeats(&timing::sections(&replies, "call "));
    check!(
        CASE,
        !samples.is_empty(),
        "the site search's calls were timed ({steps})"
    );
    let times = timing::paced("planet-goals site search", STICK, &samples);
    let most = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let tried = Regex::new("tried .*")
        .map_err(|e| e.to_string())?
        .find(&steps)
        .map_or("undefined", |m| m.as_str());
    println!(
        "  site search worst case: {} calls, {tried} layouts; the longest call {most:.1} ms, all {:.1} ms ({})",
        times.len(),
        times.iter().sum::<f64>(),
        times
            .iter()
            .map(|t| format!("{t:.1}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    crate::timing::limit(
        CASE,
        most <= 15.0,
        format!("no call of the site search takes more than 15 ms (the longest: {most:.1} ms)"),
    )?;
    if opts.fitted {
        fitted(opts, world, &id, last).await?;
    }
    let s0 = read().await?;
    println!(
        "  belt line: {} drills, {} furnaces, {} belt tiles; fuel {}, chest {}",
        s(&s0["drills"]),
        s(&s0["furnaces"]),
        s(&s0["belts"]),
        s(&s0["fuel"]),
        s(&s0["fuel_chest"])
    );
    check_eq!(
        CASE,
        num(&s0["onto"]),
        num(&s0["drills"]),
        "every drill drops onto the belt"
    );
    crate::suites::util::without_kits(world.server, CASE).await?;
    let (quick, half) = (Duration::from_millis(250), Duration::from_millis(500));
    let lanes = server
        .until_every(
            "ore on one lane and fuel on the other",
            120.0,
            half,
            async || {
                let st = read().await?;
                let both = num(&lane(&st, "ore_lane")[s(&st["ore"])]) > 0.0
                    && num(&lane(&st, "fuel_lane")[s(&st["fuel"])]) > 0.0;
                Ok(both.then_some(st))
            },
        )
        .await?;
    let (ore, fuel) = (lane(&lanes, "ore_lane"), lane(&lanes, "fuel_lane"));
    let (ore_name, fuel_name) = (s(&lanes["ore"]), s(&lanes["fuel"]));
    println!(
        "  lanes: ore lane {}, fuel lane {}",
        wire::stringify(ore),
        wire::stringify(fuel)
    );
    check_eq!(
        CASE,
        num(&ore[&ore_name]),
        num(&ore["n"]),
        "only {ore_name} on the ore lane: {}",
        wire::stringify(ore)
    );
    check_eq!(
        CASE,
        num(&fuel[&fuel_name]),
        num(&fuel["n"]),
        "only {fuel_name} on the fuel lane: {}",
        wire::stringify(fuel)
    );
    check_eq!(
        CASE,
        hand,
        0.0,
        "nobody carries {ore_name} to the line's furnaces ({hand} insert steps seen)"
    );
    let feeding = format!("feeding the {item} machines");
    check!(
        CASE,
        !log.iter()
            .chain(&log_now(world).await?)
            .any(|t| t.contains(&feeding)),
        "no feeding of the line's machines"
    );
    // Drills running low while the engineer, holding coal, is on a long hand-mining trip of the build order: the trip is cut and
    // they're refuelled (they ran dry one after another for the trip's two minutes before).
    if num(&s0["fuel_drills"]) == 0.0 {
        let drills = tpl(
            r#"local rec = storage.engineers[0] local s = rec.entity.surface local goal for _, x in pairs(storage.goals[0].list) do if x.id == "@id@" then goal = x end end local least = 1000 for _, p in ipairs(goal.block.belt.drills) do local d = s.find_entities_filtered{type = "mining-drill", position = p, radius = 0.5}[1] local i = d.get_fuel_inventory() @do@ least = math.min(least, i.get_item_count()) end "#,
            &[("id", &id)],
        );
        let start = modlua(r#"M.J = mod('jobs')"#)
            + &drills.replace(
                "@do@",
                r#"i.clear() i.insert{name = goal.line.fuel, count = 2}"#,
            )
            + r#"rec.entity.insert{name = goal.line.fuel, count = 100} M.J.start(rec, "mine", {name = goal.line.fuel, count = 500}, {origin = "PLAYER"}) rcon.print(game.tick)"#;
        let from = number(&world.lua(&start).await?);
        let low =
            modlua("") + &drills.replace("@do@", "") + r#"rcon.print(game.tick .. "," .. least)"#;
        server
            .until_every("the low drills refuelled", 120.0, quick, async || {
                let got = world.lua(&low).await?;
                let (tick, least) = got.split_once(',').unwrap_or(("0", "0"));
                // (Well under the 2 coal's own burn and the 500-coal trip.)
                check!(
                    CASE,
                    number(tick) - from < 1500.0,
                    "the drills are refuelled during a long mining trip (the least fuelled has {least})"
                );
                Ok((number(least) >= 8.0).then_some(()))
            })
            .await?;
    }
    // Warm-up, then a full game minute of the line's own output chests.
    let warm = num(&s0["tick"]) + 1800.0;
    server
        .until_every("warm-up", 120.0, quick, async || {
            Ok((num(&read().await?["tick"]) >= warm).then_some(()))
        })
        .await?;
    let a = read().await?;
    let b = server
        .until_every("a game minute", 120.0, quick, async || {
            let st = read().await?;
            Ok((num(&st["tick"]) >= num(&a["tick"]) + 3600.0).then_some(st))
        })
        .await?;
    let out = num(&b["out"]) - num(&a["out"]);
    let ticks = num(&b["tick"]) - num(&a["tick"]);
    let measured = out * 3600.0 / ticks;
    let tol = opts.tol.unwrap_or(num(&a["furnaces"]) + 1.0);
    println!(
        "  measured: {out} {item} into the line's chests in {:.1} s = {measured:.1}/min (goal {rate}/min, tolerance {tol})",
        ticks / 60.0
    );
    check!(
        CASE,
        measured >= rate - tol,
        "{measured:.1}/min measured, wanted {rate}/min (within {tol})"
    );
    if num(&s0["fuel_drills"]) > 0.0 {
        // Fuel drills: no fuel chest at all, every fuel drill dropping onto the feeder, fuel on it, and the fuel lane fed by them
        // (checked above: only fuel on it). Mining by hand stops once they run (`hand_mined`).
        check_match!(
            CASE,
            fed,
            r"fuel from its own [\w-]+ drills",
            "fed says its own fuel drills: {}",
            s(&created["fed"])
        );
        check_eq!(CASE, num(&b["fuel_chest"]), -1.0, "no fuel chest");
        check_eq!(
            CASE,
            num(&b["fuel_drills_onto"]),
            num(&b["fuel_drills"]),
            "every fuel drill drops onto the feeder ({} of {})",
            s(&b["fuel_drills_onto"]),
            s(&b["fuel_drills"])
        );
        if let Some([x0, y0, x1, y1]) = opts.patch {
            // (The scripted patch: big enough, and the fuel drills stand on it.)
            let on = lua_json(
                world,
                &(modlua("")
                    + &tpl(
                        concat!(
                            r#"local s = game.surfaces.nauvis local goal for _, x in pairs(storage.goals[0].list) do if x.id == "@id@" then goal = x end end "#,
                            r#"local n, at = 0, {} for _, d in ipairs(goal.block.belt.feeder.drills) do local p = d.position at[#at + 1] = p.x .. "," .. p.y "#,
                            r#"if p.x - 1 >= @x0@ and p.x + 1 <= @x2@ and p.y - 1 >= @y0@ and p.y + 1 <= @y2@ then n = n + 1 end end "#,
                            r#"rcon.print(helpers.table_to_json({tiles = s.count_entities_filtered{name = "coal", area = {{@x0@, @y0@}, {@x2@, @y2@}}}, on = n, at = table.concat(at, " ")}))"#,
                        ),
                        &[
                            ("id", &id),
                            ("x0", &x0),
                            ("y0", &y0),
                            ("x2", &(x1 + 1)),
                            ("y2", &(y1 + 1)),
                        ],
                    )),
            )
            .await?;
            println!(
                "  scripted coal patch: {} tiles; fuel drills at {}, {} on it",
                s(&on["tiles"]),
                s(&on["at"]),
                s(&on["on"])
            );
            check!(
                CASE,
                num(&on["tiles"]) >= 150.0,
                "the scripted coal patch has at least 150 tiles ({})",
                s(&on["tiles"])
            );
            check_eq!(
                CASE,
                num(&on["on"]),
                num(&b["fuel_drills"]),
                "every fuel drill stands on the scripted patch ({})",
                s(&on["at"])
            );
        }
        // (What the coal is for is only told by the round after it: with the mining still going on, that is waited for.)
        let mut now = log_now(world).await?;
        for _ in 0..12 {
            if !now.last().is_some_and(|t| t.contains("mining ")) {
                break;
            }
            wait_ticks(world.server, 300).await?;
            now = log_now(world).await?;
        }
        for t in now
            .iter()
            .skip_while(|t| !t.contains("is automated: "))
            .skip(1)
        {
            println!("  after: {t}");
        }
        let mined = hand_mined(log, &now);
        println!(
            "  fuel drills: {}, {} {} on the feeder; hand-mining of {} after the line was built: {mined:?}",
            s(&b["fuel_drills"]),
            s(&b["feeder_fuel"]),
            s(&b["fuel"]),
            s(&b["fuel"])
        );
        check_eq!(
            CASE,
            mined,
            Some(0),
            "no {} mined by hand once the line runs",
            s(&b["fuel"])
        );
        return Ok(format!(
            "belt line with {} fuel drills: {measured:.1}/min measured (goal {rate}), lanes {ore_name}/{fuel_name} apart, no fuel chest",
            s(&b["fuel_drills"])
        ));
    }
    // The fuel chest drained: refilled by the engineer, output goes on.
    world
        .lua(
            &(modlua("")
                + &tpl(
                    concat!(
                        r#"local rec = storage.engineers[0] for _, x in pairs(storage.goals[0].list) do if x.id == "@id@" then "#,
                        r#"local L = x.block.belt rec.entity.surface.find_entities_filtered{type = "container", position = L.fuel_chest, radius = 0.5}[1].clear_items_inside() end end rcon.print(1)"#,
                    ),
                    &[("id", &id)],
                )),
        )
        .await?;
    let drained = read().await?;
    let refilled = server
        .until_every("the fuel chest refilled", 600.0, half, async || {
            let st = read().await?;
            Ok((num(&st["fuel_chest"]) >= 10.0).then_some(st))
        })
        .await?;
    let resumed = server
        .until_every(
            "output going on after the refill",
            300.0,
            half,
            async || {
                let st = read().await?;
                Ok((num(&st["out"]) >= num(&refilled["out"]) + num(&st["furnaces"])).then_some(st))
            },
        )
        .await?;
    println!(
        "  fuel chest drained at {} out, refilled to {} {} after {:.0} s, output {}",
        s(&drained["out"]),
        s(&refilled["fuel_chest"]),
        s(&refilled["fuel"]),
        (num(&refilled["tick"]) - num(&drained["tick"])) / 60.0,
        s(&resumed["out"])
    );
    check_eq!(
        CASE,
        hand,
        0.0,
        "nobody carries {ore_name} to the line's furnaces ({hand} insert steps seen)"
    );
    Ok(format!(
        "belt line: {measured:.1}/min measured (goal {rate}), lanes {ore_name}/{fuel_name} apart, fuel chest refilled"
    ))
}

/// The fitting fixtures: no compact row of the line's drills fully on the ore anywhere on it (every iron tile within 230 of home,
/// a corner, in the four frames), and the line built is the patch-fitted one, its drills on the ore and no other resource.
async fn fitted(opts: &BeltOpts, world: &World<'_>, id: &str, last: &Value) -> R<()> {
    const CASE: &str = "planet-goals/belt-fitted";
    let low = opts.low.map_or_else(String::new, |(x, y)| {
        format!(
            "if math.floor(r.position.x) == {x} and math.floor(r.position.y) == {y} then low = low + 1 a = a - r.amount end "
        )
    });
    let fit = lua_json(
        world,
        &(modlua(r#"M.F = mod('frame')"#)
            + &tpl(
                concat!(
                    r#"local s = game.surfaces.nauvis local goal for _, x in pairs(storage.goals[0].list) do if x.id == "@id@" then goal = x end end "#,
                    r#"local ore = {} for _, r in pairs(s.find_entities_filtered{name = "iron-ore", position = {0, 0}, radius = 230}) do ore[math.floor(r.position.x) .. "," .. math.floor(r.position.y)] = true end "#,
                    r#"local function on(x, y) return ore[math.floor(x) .. "," .. math.floor(y)] end local compact = 0 "#,
                    r#"for k in pairs(ore) do local cx, cy = k:match("(-?%d+),(-?%d+)") local o = {x = tonumber(cx), y = tonumber(cy)} for dir = 0, 3 do local m = M.F.make(dir) local all = true "#,
                    r#"for i = 0, goal.line.drills - 1 do local d = M.F.at(m, o, 2 * i + 1, 1) if not (on(d.x - 1, d.y - 1) and on(d.x, d.y - 1) and on(d.x - 1, d.y) and on(d.x, d.y)) then all = false break end end "#,
                    r#"if all then compact = compact + 1 end end end local L = goal.block.belt local touch, other = 0, 0 "#,
                    r#"for _, d in ipairs(L.drills) do local area = {{d.x - 1, d.y - 1}, {d.x + 1, d.y + 1}} if s.count_entities_filtered{area = area, name = "iron-ore"} > 0 then touch = touch + 1 end "#,
                    r#"other = other + s.count_entities_filtered{area = area, type = "resource"} - s.count_entities_filtered{area = area, name = "iron-ore"} end "#,
                    r#"local tiles, least, gap, low = 0, nil, 0, 0 for i, d in ipairs(L.drills) do local a = 0 "#,
                    r#"for _, r in pairs(s.find_entities_filtered{area = {{d.x - 1, d.y - 1}, {d.x + 1, d.y + 1}}, name = "iron-ore"}) do tiles = tiles + 1 a = a + r.amount "#,
                    r#"@low@end "#,
                    r#"least = math.min(least or a, a) local p = L.drills[i - 1] if p then gap = math.max(gap, math.abs(d.x - p.x) + math.abs(d.y - p.y)) end end "#,
                    r#"rcon.print(helpers.table_to_json({compact = compact, fitted = L.fitted or false, drills = #L.drills, touch = touch, other = other, belts = #L.belts, tiles = tiles, least = least, gap = gap, low = low}))"#,
                ),
                &[("id", &id), ("low", &low)],
            )),
    )
    .await?;
    let not_counting = if opts.low.is_some() {
        " not counting the low tile"
    } else {
        ""
    };
    println!(
        "  fitted patch: {} compact rows on the ore; fitted line {}, {} drills ({} on the ore, {} ore tiles under them, {} other resource tiles, the least ore under one {}{not_counting}, widest drill spacing {}, on the low tile {}), {} belt tiles",
        s(&fit["compact"]),
        s(&fit["fitted"]),
        s(&fit["drills"]),
        s(&fit["touch"]),
        s(&fit["tiles"]),
        s(&fit["other"]),
        s(&fit["least"]),
        s(&fit["gap"]),
        s(&fit["low"]),
        s(&fit["belts"])
    );
    // (Where buildings stand on the ore, compact rows are on the ore but have no room: `built`.)
    if !opts.built {
        check_eq!(
            CASE,
            num(&fit["compact"]),
            0.0,
            "no compact row of the line's drills fully on the patch"
        );
    }
    check!(
        CASE,
        fit["fitted"] == json!(true),
        "the line built is the patch-fitted one"
    );
    check_eq!(
        CASE,
        num(&fit["touch"]),
        num(&fit["drills"]),
        "every drill on the ore"
    );
    check_eq!(
        CASE,
        num(&fit["other"]),
        0.0,
        "no drill on another resource"
    );
    // (A burner drill mines 0.25 ore a second: 2 game hours is 1,800. With `low`, the low tile isn't counted: no drill relies on
    // it.)
    let without = if opts.low.is_some() {
        " without the low tile"
    } else {
        ""
    };
    check!(
        CASE,
        num(&fit["least"]) >= 1800.0,
        "the ore under every drill lasts 2 game hours{without} (the least: {})",
        s(&fit["least"])
    );
    if opts.partial {
        check!(
            CASE,
            num(&fit["tiles"]) < 4.0 * num(&fit["drills"]),
            "partly covered drills ({} ore tiles under {} drills)",
            s(&fit["tiles"]),
            s(&fit["drills"])
        );
    }
    if opts.skipped {
        check!(
            CASE,
            num(&fit["gap"]) > 2.0,
            "a drill slot skipped (widest spacing {})",
            s(&fit["gap"])
        );
    }
    check_match!(
        CASE,
        or(&last["fed"], ""),
        "fitted to the patch's shape, so its output drops as its edge drills run dry",
        "fed says it's fitted: {}",
        s(&last["fed"])
    );
    Ok(())
}
