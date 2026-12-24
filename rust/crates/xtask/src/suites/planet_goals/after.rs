//! The checks a run makes once its expectation is met, with the game still at SPEED. Each returns what it saw.
use super::belt::{BeltOpts, belt_line};
use super::cases::{blocked_state, kb_probe};
use super::{State, cut, is_match, lua_json, modlua, s, sleep_ms, truthy};
use crate::case::number;
use crate::planets::World;
use crate::suites::util::{list, num, tpl};
use crate::{R, check, check_eq, check_match};
use engineer_core::wire;
use regex::Regex;
use serde_json::{Value, json};
use std::time::Duration;

pub enum After {
    LignumisLine,
    Belt(BeltOpts),
    FarmTimed,
    FluidUpkeep,
    ManyConsumers,
    PeatDrillAndScienceRate,
    BlockedDedupe,
    OwnerGoal,
    CancelStays,
    IdleDecision,
}

pub async fn check(
    after: &After,
    world: &World<'_>,
    created: &Value,
    last: &Value,
    log: &[String],
    state: &State,
) -> R<String> {
    match after {
        After::LignumisLine => lignumis_line(world, created, last, log).await,
        After::Belt(opts) => belt_line(opts, world, created, last, log, state.belt_hand).await,
        After::FarmTimed => farm_timed(world).await,
        After::FluidUpkeep => fluid_upkeep(world).await,
        After::ManyConsumers => many_consumers(world, created).await,
        After::PeatDrillAndScienceRate => peat_drill_and_science_rate(world).await,
        After::BlockedDedupe => blocked_dedupe(world, log).await,
        After::OwnerGoal => owner_goal(world).await,
        After::CancelStays => cancel_stays(world, log).await,
        After::IdleDecision => idle_decision(world, log).await,
    }
}

// Lignumis's stone-brick goal is a self-running line with this world's parts: burner drills (made with gold plates) dropping stone
// into stone furnaces, a burner inserter and wooden chests, no pole, nobody carrying stone; its chests hold only bricks (burner
// inserters are primed with fuel when placed: with Lignumis's burner leech an empty one takes peat out of its furnace and drops
// some into the chest), and peat put into one by hand is taken out again by the goal's maintenance.
async fn lignumis_line(
    world: &World<'_>,
    created: &Value,
    last: &Value,
    log: &[String],
) -> R<String> {
    let surface = json!(world.surface).to_string();
    let result = lignumis_checks(world, &surface, created, last, log).await;
    if result.is_err() {
        if let Ok(seen) = world.game.tool("observe", json!({"radius": 16})).await {
            if seen.ok {
                eprintln!(
                    "  observe: {}",
                    cut(&wire::stringify(&seen.result["engineer"]), 2000)
                );
            }
        }
        let machines = world
            .lua(&tpl(
                r#"local st={} for k,v in pairs(defines.entity_status) do st[v]=k end local o={} for _,m in pairs(game.surfaces[@S@].find_entities_filtered{type={"mining-drill","furnace","inserter","container"},force="player"}) do local c={} for _,i in pairs({1,2,3,4}) do local inv=m.get_inventory(i) if inv then for _,it in pairs(inv.get_contents()) do c[#c+1]=it.name.."="..it.count end end end o[#o+1]=m.name.."@"..m.position.x..","..m.position.y.." "..tostring(m.status and st[m.status]).." ["..table.concat(c," ").."]" end rcon.print(table.concat(o," | "))"#,
                &[("S", &surface)],
            ))
            .await
            .unwrap_or_default();
        eprintln!("  drills, furnaces, inserters, chests: {machines}");
    }
    result
}

/// The chests' listing when they hold nothing but stone-brick.
async fn only_bricks(world: &World<'_>, chests: &str) -> R<Option<String>> {
    let listed = world.lua(chests).await?;
    let items = Regex::new(r"([\w-]+)=\d+").map_err(|e| e.to_string())?;
    let all = !listed.is_empty() && items.captures_iter(&listed).all(|m| &m[1] == "stone-brick");
    Ok(all.then_some(listed))
}

async fn lignumis_checks(
    world: &World<'_>,
    surface: &str,
    created: &Value,
    last: &Value,
    log: &[String],
) -> R<String> {
    const CASE: &str = "planet-goals/lignumis-line";
    let server = world.server;
    let on = |code: &str| tpl(code, &[("S", &surface)]);
    check_eq!(
        CASE,
        [world.surface.as_str(), world.planet.as_str()],
        ["lignumis", "lignumis"],
        "the engineer is on Lignumis"
    );
    check_eq!(
        CASE,
        created["fed"],
        json!("by its own drills"),
        "planned as a self-running line"
    );
    check_eq!(
        CASE,
        last["fed"],
        json!("by its own drills"),
        "still a self-running line at the end"
    );
    let built = world
        .lua(&on(
            r#"local o={} for _,t in pairs({"burner-mining-drill","stone-furnace","burner-inserter","wooden-chest","small-electric-pole","inserter"}) do o[#o+1]=t.."="..game.surfaces[@S@].count_entities_filtered{name=t} end rcon.print(table.concat(o," "))"#,
        ))
        .await?;
    println!("  line parts: {built}");
    check_match!(CASE, built, "burner-inserter=[1-9]", "a burner inserter");
    check_match!(CASE, built, "small-electric-pole=0", "no poles");
    check_match!(CASE, built, " inserter=0", "no electric inserters");
    let drills = number(
        &world
            .lua(&on(
                r#"local n=0 for _,d in pairs(game.surfaces[@S@].find_entities_filtered{name="burner-mining-drill"}) do local t=d.drop_target if t and t.name:find("furnace") then n=n+1 end end rcon.print(n)"#,
            ))
            .await?,
    );
    println!("  drills into furnaces: {drills}");
    check!(
        CASE,
        drills >= 1.0,
        "burner drills (made with gold plates) drop stone into the furnaces"
    );
    check!(
        CASE,
        !log.iter()
            .any(|t| t.contains("feeding the stone-brick machines")),
        "nobody carries stone to the furnaces"
    );
    let chests = on(
        r#"local o={} for _,c in pairs(game.surfaces[@S@].find_entities_filtered{type="container",force="player"}) do local t={} for _,it in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do t[#t+1]=it.name.."="..it.count end o[#o+1]=c.name.."@"..c.position.x..","..c.position.y.."["..table.concat(t," ").."]" end rcon.print(table.concat(o," | "))"#,
    );
    let unprimed = number(
        &world
            .lua(&on(
                r#"local n=0 for _,i in pairs(game.surfaces[@S@].find_entities_filtered{name="burner-inserter"}) do if i.get_fuel_inventory().is_empty() then n=n+1 end end rcon.print(n)"#,
            ))
            .await?,
    );
    println!(
        "  chests: {} | burner inserters without fuel: {unprimed}",
        world.lua(&chests).await?
    );
    let second = Duration::from_millis(1000);
    let clean = server
        .until_every(
            "only stone-brick in the goal's chests",
            120.0,
            second,
            async || only_bricks(world, &chests).await,
        )
        .await?;
    println!("  chests after maintenance: {clean}");
    // Peat dropped into a goal chest (as a leeching inserter did) is taken out and kept as fuel.
    let peat =
        r#"__ai-engineer-nayfall__ rcon.print(storage.engineers[0].entity.get_item_count("peat"))"#;
    let before = world.lua(peat).await?;
    world
        .lua(&on(
            r#"local c=game.surfaces[@S@].find_entities_filtered{name="wooden-chest",force="player"}[1] c.insert{name="peat",count=3} rcon.print(1)"#,
        ))
        .await?;
    let cleaned = server
        .until_every(
            "the peat taken out of the goal's chest",
            120.0,
            second,
            async || only_bricks(world, &chests).await,
        )
        .await?;
    println!(
        "  chests after stray peat: {cleaned} | peat held: {before} -> {}",
        world.lua(peat).await?
    );
    Ok(format!(
        "self-running line: {drills} drills into furnaces, {built}; chests only stone-brick, stray peat taken out"
    ))
}

async fn farm_timed(world: &World<'_>) -> R<String> {
    let timed = world
        .lua(
            &(modlua(r#"M.F = mod('farm') M.A = mod('autopilot') M.C = mod('cells')"#)
                + concat!(
                    r#"local rec = storage.engineers[0] local goal for _, x in pairs(storage.goals[0].list) do if x.farm then goal = x end end "#,
                    r#"local p = helpers.create_profiler() local s, why = M.F.find_site(rec, goal, M.A.H, M.C) p.stop() "#,
                    r#"rcon.print({"", "site search: ", p, " (", s and ("found " .. s.cells .. " cells") or tostring(why), ")"})"#,
                )),
        )
        .await?;
    println!("  {timed}");
    Ok(timed)
}

// Upkeep of the Obsidiax fluid line (commit 4), once it has made seeds: a pipe destroyed by script is named in the goal's status
// and put back by the engineer, and output resumes; the foundry burns past its first batch of cubes, more taken from the starter
// chest; with its chest full the status says so and nothing gets rebuilt.
async fn fluid_upkeep(world: &World<'_>) -> R<String> {
    const CASE: &str = "planet-goals/fluid-upkeep";
    let server = world.server;
    let goal = modlua(r#"M.FL = mod('fluid_line')"#)
        + r#"local rec = storage.engineers[0] local s = rec.entity.surface local goal for _, x in pairs(storage.goals[0].list) do if x.fluid then goal = x end end local F = goal.block.fluid "#;
    let on = |code: &str| format!("{goal}{code}");
    let read = on(concat!(
        r#"local m = M.FL.machine(rec, goal) local pipes = 0 "#,
        r#"for _, p in ipairs(F.pipes) do if s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1] then pipes = pipes + 1 end end "#,
        r#"local cubes = 0 for _, c in pairs(s.find_entities_filtered{name = "failed-engineer"}) do cubes = cubes + c.get_item_count("obsidiax-obsidian-cube") end "#,
        r#"rcon.print(helpers.table_to_json({made = m and m.products_finished or 0, pipes = pipes, total = #F.pipes, cubes = cubes, "#,
        r#"problem = goal.fluid_problem or "", told = F.told or "", job = rec.job and rec.job.describe or "-"}))"#,
    ));
    let state = async || lua_json(world, &read).await;
    let whole = |st: &Value| st["pipes"] == st["total"];
    let (quick, half, second) = (
        Duration::from_millis(250),
        Duration::from_millis(500),
        Duration::from_millis(1000),
    );
    let s0 = state().await?;
    // (At the suite's speed a pipe can be back between two looks: the break is watched at the game's own.)
    let gone = world
        .lua(&on(r#"storage.test_speed = game.speed game.speed = 1 local p = F.pipes[math.ceil(#F.pipes / 2)] s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1].destroy() rcon.print(serpent.line(p))"#))
        .await?;
    println!(
        "  upkeep: made {}, chest cubes {}; destroyed the pipe at {gone}",
        s(&s0["made"]),
        s(&s0["cubes"])
    );
    let missing = Regex::new("the pipe at .* is missing").map_err(|e| e.to_string())?;
    let named = server
        .until_every("the break named", 120.0, quick, async || {
            let st = state().await?;
            let text = format!("{} {}", s(&st["problem"]), s(&st["told"]));
            Ok(missing.is_match(&text).then_some(st))
        })
        .await?;
    world
        .lua(&on("game.speed = storage.test_speed rcon.print(1)"))
        .await?;
    let said = format!("{} {}", s(&named["problem"]), s(&named["told"]));
    println!("  upkeep: named \"{said}\"");
    let back = server
        .until_every("the pipe put back", 300.0, half, async || {
            let st = state().await?;
            Ok(whole(&st).then_some(st))
        })
        .await?;
    println!(
        "  upkeep: pipe back (job {}), made {}",
        s(&back["job"]),
        s(&back["made"])
    );
    let resumed = server
        .until_every("output resumed", 300.0, second, async || {
            let st = state().await?;
            Ok((num(&st["made"]) >= num(&back["made"]) + 3.0).then_some(st))
        })
        .await?;
    println!(
        "  upkeep: output resumed, made {}, problem \"{}\"",
        s(&resumed["made"]),
        s(&resumed["problem"])
    );
    let burned = server
        .until_every(
            "the foundry past its first cubes",
            400.0,
            second,
            async || {
                let st = state().await?;
                // (Taken 3 at a time as its fuel slot empties: the chest down to 1 means 9 taken, so it burned at least 6.)
                let past = num(&st["cubes"]) <= 1.0 && num(&st["made"]) > num(&resumed["made"]);
                Ok(past.then_some(st))
            },
        )
        .await?;
    let taken = 10.0 - num(&burned["cubes"]);
    println!(
        "  upkeep: {taken} cubes taken from the starter chest so far, made {}",
        s(&burned["made"])
    );
    // The chest full: said, and no rebuilding meanwhile.
    world
        .lua(&on(r#"local c = s.find_entities_filtered{name = "wooden-chest", position = F.chest, radius = 0.6}[1] c.get_inventory(defines.inventory.chest).set_bar(1) rcon.print(1)"#))
        .await?;
    let output_full = |st: &Value| s(&st["problem"]).starts_with("OUTPUT_FULL");
    let full = server
        .until_every("the full chest said", 200.0, half, async || {
            let st = state().await?;
            Ok(output_full(&st).then_some(st))
        })
        .await?;
    let mut rebuilds = 0;
    for _ in 0..20 {
        let st = state().await?;
        if is_match("building the .* fluid line|putting", &s(&st["job"])) {
            rebuilds += 1;
        }
        sleep_ms(500).await;
    }
    check_eq!(
        CASE,
        rebuilds,
        0,
        "no rebuilding while the chest is full and nothing is missing ({})",
        s(&full["problem"])
    );
    // A part destroyed while the chest is full is still put back (only a missing part starts a rebuild; a full chest never does,
    // nor stops one).
    world
        .lua(&on(r#"local p = F.pipes[1] s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1].destroy() rcon.print(1)"#))
        .await?;
    let mended = server
        .until_every(
            "a pipe destroyed with the chest full put back",
            300.0,
            half,
            async || {
                let st = state().await?;
                Ok((whole(&st) && output_full(&st)).then_some(st))
            },
        )
        .await?;
    println!(
        "  upkeep: with the chest full, the destroyed pipe put back (\"{}\")",
        s(&mended["problem"])
    );
    world
        .lua(&on(r#"local c = s.find_entities_filtered{name = "wooden-chest", position = F.chest, radius = 0.6}[1] c.get_inventory(defines.inventory.chest).set_bar() rcon.print(1)"#))
        .await?;
    // A pipe the owner mined (control.lua's mined handler: parts.taken, called here as a player's mining would) isn't put
    // back: said once, the line down until it's back.
    let removed = world
        .lua(&on(concat!(
            r#"local p = F.pipes[#F.pipes] local x = s.find_entities_filtered{name = "pipe", position = p, radius = 0.6}[1] "#,
            r#"mod('parts').taken(x.unit_number) x.destroy() rcon.print(serpent.line(p))"#,
        )))
        .await?;
    let owner = Regex::new("^OWNER_REMOVED: the owner removed the pipe at .*; the line is down until it's back or the goal is cancelled")
        .map_err(|e| e.to_string())?;
    let down = server
        .until_every("the owner's removal said", 120.0, half, async || {
            let st = state().await?;
            Ok(owner.is_match(&s(&st["problem"])).then_some(st))
        })
        .await?;
    let (mut put_back, mut jobs) = (0, 0);
    for _ in 0..20 {
        let st = state().await?;
        if whole(&st) {
            put_back += 1;
        }
        if s(&st["job"]).contains("fluid line") {
            jobs += 1;
        }
        sleep_ms(500).await;
    }
    check!(
        CASE,
        put_back == 0 && jobs == 0,
        "a pipe the owner removed isn't put back (back {put_back}, line jobs {jobs})"
    );
    world
        .lua(&on(r#"local p = helpers.json_to_table(helpers.table_to_json(F.pipes[#F.pipes])) s.create_entity{name = "pipe", position = p, force = "player"} rcon.print(1)"#))
        .await?;
    let again = server
        .until_every(
            "the line whole again once the owner's pipe is back",
            120.0,
            half,
            async || {
                let st = state().await?;
                let clear = !is_match("OWNER_REMOVED|MISSING_PART", &s(&st["problem"]));
                Ok((whole(&st) && clear).then_some(st))
            },
        )
        .await?;
    println!(
        "  upkeep: the owner's removal at {removed} said (\"{}\"), not put back; whole again (\"{}\")",
        s(&down["problem"]),
        s(&again["problem"])
    );
    Ok(format!(
        "the break named, the pipe put back, output resumed ({}), {taken} cubes taken from the chest, \"{}\" with no rebuild, a pipe destroyed then put back, the owner's removal left alone",
        s(&resumed["made"]),
        s(&full["problem"])
    ))
}

/// A run that ends blocked: more decisions tell nothing new and wake nothing more.
async fn blocked_dedupe(world: &World<'_>, log: &[String]) -> R<String> {
    const CASE: &str = "planet-goals/blocked-dedupe";
    let code = modlua("") + &kb_probe("");
    let before = lua_json(world, &code).await?;
    let told = log
        .iter()
        .filter(|x| x.starts_with("I need something from another planet"))
        .count();
    let distinct: std::collections::HashSet<&String> = log
        .iter()
        .filter(|x| x.starts_with("I need something"))
        .collect();
    check_eq!(
        CASE,
        distinct.len(),
        told,
        "a request told once ({told} lines)"
    );
    if !blocked_state(&before["state"]) {
        return Ok(format!(
            "not blocked at the end ({}); dedupe not exercised here",
            s(&before["state"])
        ));
    }
    sleep_ms(4000).await; // (about 80 game seconds at SPEED 20: dozens of decisions)
    let after = lua_json(world, &code).await?;
    check_eq!(
        CASE,
        after["events"],
        before["events"],
        "no more wake events while blocked ({} -> {})",
        wire::stringify(&before["events"]),
        wire::stringify(&after["events"])
    );
    check_eq!(
        CASE,
        after["told"],
        before["told"],
        "nothing more told while blocked ({} -> {})",
        s(&before["told"]),
        s(&after["told"])
    );
    check_eq!(
        CASE,
        after["state"],
        before["state"],
        "still blocked the same way"
    );
    Ok(format!(
        "blocked ({}: {}); over more decisions no new events ({}), {told} request line(s)",
        s(&after["state"]),
        s(&after["reason"]),
        wire::stringify(&after["events"])
    ))
}

/// The owner's goal comes first: keep-busy yields to it (and gets back to its own after).
async fn owner_goal(world: &World<'_>) -> R<String> {
    const CASE: &str = "planet-goals/owner-goal";
    let added = world
        .game
        .tool("goal", json!({"item": "stone-brick", "per_minute": 10}))
        .await?;
    let id = added.result["id"].clone();
    check!(CASE, truthy(&id), "the owner's goal was added ({added:?})");
    let id = s(&id);
    let mut seen = String::new();
    for _ in 0..60 {
        seen = world
            .lua(
                &(modlua("")
                    + &format!(
                        "local a = storage.engineers[0].job local x = a and a.auto rcon.print(x and x.goal_id == \"{id}\" and x.origin == \"PLAYER\" and a.describe or \"\")"
                    )),
            )
            .await?;
        if !seen.is_empty() {
            break;
        }
        sleep_ms(500).await;
    }
    world
        .game
        .tool(
            "goal",
            json!({"action": "cancel", "id": added.result["id"]}),
        )
        .await?;
    check!(
        CASE,
        !seen.is_empty(),
        "a job for the owner's goal {id} took over from keep-busy"
    );
    Ok(format!(
        "the owner's stone-brick goal {id} took over (\"{seen}\"), then cancelled"
    ))
}

/// A keep-busy goal the model cancels (the goal tool) isn't planned again for that item: carry_out gives it up as CANCELLED.
async fn cancel_stays(world: &World<'_>, log: &[String]) -> R<String> {
    const CASE: &str = "planet-goals/cancel-stays";
    let added = world
        .lua(
            &(modlua("M.G = mod('goals')")
                + concat!(
                    r#"local ok, g = pcall(M.G.add, storage.engineers[0], "iron-plate", 5, "AUTONOMOUS") "#,
                    r#"rcon.print(ok and type(g) == "table" and g.id or "")"#,
                )),
        )
        .await?;
    check!(
        CASE,
        !added.is_empty(),
        "a keep-busy goal for iron-plate was added"
    );
    world
        .game
        .tool("goal", json!({"action": "cancel", "id": added}))
        .await?;
    let code = world
        .lua(
            &(modlua("M.A = mod('autopilot')")
                + concat!(
                    r#"local _, _, _, code = M.A.carry_out(storage.engineers[0], nil, {kind = "automate", key = "automate:iron-plate", pack = "iron-plate", text = "t"}) "#,
                    r#"rcon.print(code or "none")"#,
                )),
        )
        .await?;
    check_eq!(
        CASE,
        code.as_str(),
        "CANCELLED",
        "the cancelled goal isn't added again"
    );
    Ok(format!(
        "cancelled goal {added} stays cancelled; {}",
        blocked_dedupe(world, log).await?
    ))
}

async fn idle_decision(world: &World<'_>, log: &[String]) -> R<String> {
    let prof = world
        .lua(
            &(modlua(r#"M.MS = mod('milestones') M.A = mod('autopilot') M.G = mod('goals')"#)
                + concat!(
                    r#"local rec = storage.engineers[0] local c = M.A.search_center(rec) M.MS.current(rec, c, M.G.list(0)) "#,
                    r#"local p = helpers.create_profiler() local _, read = M.MS.current(rec, c, M.G.list(0)) p.stop() rcon.print({"", read and "read " or "cached ", p})"#,
                )),
        )
        .await?;
    let ms = Regex::new(r"([\d.]+)ms")
        .map_err(|e| e.to_string())?
        .captures(&prof)
        .map_or(f64::NAN, |m| number(&m[1]));
    check!(
        "planet-goals/idle-decision",
        prof.starts_with("cached") && ms < 1.0,
        "an unchanged idle decision reuses the cached choice, cheaply ({prof})"
    );
    Ok(format!(
        "idle decision: {prof}; {}",
        blocked_dedupe(world, log).await?
    ))
}

/// `Object.entries` of a JSON object.
fn entries(v: &Value) -> impl Iterator<Item = (&String, &Value)> {
    v.as_object().into_iter().flatten()
}

fn have(r: &Value, key: &str, field: &str) -> f64 {
    r[field][key].as_f64().unwrap_or(0.0)
}

fn exact(r: &Value) -> Vec<String> {
    entries(&r["want"])
        .filter(|(k, v)| have(r, k, "have") != have(r, k, "base").max(num(v)))
        .map(|(k, v)| {
            format!(
                "{k} have {}, base {}, wanted {}",
                have(r, k, "have"),
                have(r, k, "base"),
                s(v)
            )
        })
        .collect()
}

fn sums(r: &Value) -> String {
    entries(&r["want"])
        .map(|(k, v)| format!("{k} {}/{}", have(r, k, "have"), s(v)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn enough(r: &Value) -> bool {
    entries(&r["want"]).next().is_some()
        && entries(&r["want"]).all(|(k, v)| have(r, k, "have") >= num(v))
}

fn over(r: &Value) -> Vec<String> {
    entries(&r["want"])
        .filter(|(k, v)| have(r, k, "have") > num(v).max(have(r, k, "top")) * 2.0 + 1.0)
        .map(|(k, v)| format!("{k} {}/{}", s(&r["have"][k.as_str()]), s(v)))
        .collect()
}

/// How long a check waits for the engineer: game minutes, not real seconds (with the PC busy the game runs slower than asked, and a wait in
/// seconds gave it less time to do the same work), with a real limit for a game that stands still.
struct Patience<'a> {
    world: &'a World<'a>,
    from: f64,
    minutes: f64,
    started: std::time::Instant,
}

impl<'a> Patience<'a> {
    async fn new(world: &'a World<'a>, minutes: f64) -> R<Patience<'a>> {
        Ok(Patience {
            world,
            from: number(&world.lua("rcon.print(game.tick)").await?),
            minutes,
            started: std::time::Instant::now(),
        })
    }
    async fn game_minutes(&self) -> R<f64> {
        Ok((number(&self.world.lua("rcon.print(game.tick)").await?) - self.from) / 3600.0)
    }
    /// A short pause; false once the time is up.
    async fn more(&self) -> R<bool> {
        sleep_ms(1500).await;
        Ok(self.game_minutes().await? < self.minutes && self.started.elapsed().as_secs() < 900)
    }
    async fn spent(&self) -> R<String> {
        Ok(format!(
            "waited {:.1} game minutes, {} s",
            self.game_minutes().await?,
            self.started.elapsed().as_secs()
        ))
    }
}

// Keep-busy on Lignumis (0.2.39): once burner demand starts, exactly one burner drill into an owned chest stands on the peat patch
// (also after more decisions); the autonomous science goals add up to what the labs use (summed lab speeds over the unit time, per
// minute); with packs piling up a second lab is built one gap from the first, linked by a fueled burner inserter, and the goals
// then add up to the two labs' use.
async fn peat_drill_and_science_rate(world: &World<'_>) -> R<String> {
    const CASE: &str = "planet-goals/peat-and-science";
    let surface = json!(world.surface).to_string();
    let on = |code: &str| tpl(code, &[("S", &surface)]);
    let count = on(concat!(
        r#"local n=0 for _,d in pairs(game.surfaces[@S@].find_entities_filtered{name="burner-mining-drill"}) do local t=d.drop_target local m=d.mining_target "#,
        r#"if t and t.type=="container" and m then for _,p in pairs(m.prototype.mineable_properties.products or {}) do if p.name=="peat" then n=n+1 end end end end rcon.print(n)"#,
    ));
    let peat_count = async || -> R<f64> { Ok(number(&world.lua(&count).await?)) };
    // (The run stops as soon as the packs are made: the drill may still be on its way, so it gets a little game time.)
    let wait = Patience::new(world, 30.0).await?;
    while peat_count().await? == 0.0 && wait.more().await? {}
    let n = peat_count().await?;
    if let Err(e) = crate::case::ensure(CASE, n == 1.0, "") {
        let drills = world
            .lua(&on(concat!(
                r#"local o={} for _,d in pairs(game.surfaces[@S@].find_entities_filtered{type="mining-drill"}) do local t=d.drop_target local m=d.mining_target "#,
                r#"o[#o+1]=d.name.."@"..d.position.x..","..d.position.y.." on "..(m and m.name or "-").." into "..(t and t.name or "ground").." "..tostring(d.status) end rcon.print(table.concat(o," | "))"#,
            )))
            .await?;
        let note = world
            .lua(&(modlua("") + r#"local r=storage.engineers[0] rcon.print(tostring(r and r.auto and r.auto.fuel_drill_note) .. " tries=" .. tostring(r and r.auto and r.auto.fuel_drill_tries))"#))
            .await?;
        return Err(format!(
            "{e}exactly one burner drill on the peat patch drops into an owned chest once burner demand started (drills: {drills}; fuel drill: {note})"
        ));
    }
    sleep_ms(20000).await;
    check_eq!(
        CASE,
        peat_count().await?,
        1.0,
        "still exactly one after more decisions"
    );
    // The labs' use of the packs of the technology under research (burner-automation when none): per pack, what the autonomous
    // goals make vs the formula. (The mod's own storage: the plain /sc the harness sends sees the scenario's, so the goals ledger
    // is read through the mod's namespace.)
    let ledger = modlua("")
        + &on(concat!(
            r#"local f=game.forces.player local s=game.surfaces[@S@] local tech=f.current_research or f.technologies["burner-automation"] "#,
            r#"local speed=0 local labs=0 for _,l in pairs(s.find_entities_filtered{type="lab",force=f}) do speed=speed+l.prototype.get_researching_speed()*(1+(f.laboratory_speed_modifier or 0)) labs=labs+1 end "#,
            r#"local unit=tech.research_unit_energy/60 local want={} for _,i in pairs(tech.research_unit_ingredients) do want[i.name]=math.max(1,math.ceil(60*speed/unit*i.amount-1e-9)) end "#,
            r#"local top={} for _,t in pairs({tech,f.technologies["burner-automation"]}) do local u=t.research_unit_energy/60 for _,i in pairs(t.research_unit_ingredients) do "#,
            r#"top[i.name]=math.max(top[i.name] or 0,math.max(1,math.ceil(60*speed/u*i.amount-1e-9))) end end "#,
            r#"local have={} local base={} local players=0 for _,g in pairs((storage.goals and storage.goals[0] or {list={}}).list) do if g.origin=="PLAYER" and g.status~="CANCELLED" then players=players+1 end "#,
            r#"if g.origin=="AUTONOMOUS" and g.status~="CANCELLED" and g.status~="BLOCKED" and want[g.item] then have[g.item]=(have[g.item] or 0)+g.rate "#,
            r#"if not (g.tag and g.tag:find("^scale")) then base[g.item]=(base[g.item] or 0)+g.rate end end end "#,
            r#"rcon.print(helpers.table_to_json({want=want,top=top,have=have,base=base,labs=labs,players=players,tech=tech.name}))"#,
        ));
    let read = async || lua_json(world, &ledger).await;
    let mut one = read().await?;
    let wait = Patience::new(world, 30.0).await?;
    while !enough(&one) && wait.more().await? {
        one = read().await?;
    }
    check!(
        CASE,
        num(&one["labs"]) >= 1.0 && enough(&one),
        "the autonomous goals make what {} lab(s) use ({})",
        s(&one["labs"]),
        sums(&one)
    );
    check_eq!(
        CASE,
        over(&one),
        Vec::<String>::new(),
        "no big overproduction: the goals make at most about twice the most the labs used (the goal keeps the size of the research that started it; it is never sized down)"
    );
    check_eq!(
        CASE,
        num(&one["players"]),
        0.0,
        "no goal of the owner's was touched or created"
    );
    // From one lab whatever the run reached: the others and the inserters feeding labs are taken away, so the growth below starts
    // from one lab.
    world
        .lua(&(modlua("") + &on(concat!(
            r#"local s=game.surfaces[@S@] for _,i in pairs(s.find_entities_filtered{type="inserter",force="player"}) do local p,d=i.pickup_target,i.drop_target "#,
            r#"if (p and p.type=="lab") or (d and d.type=="lab") then i.destroy() end end "#,
            r#"local labs=s.find_entities_filtered{type="lab",force="player"} for k=2,#labs do labs[k].destroy() end "#,
            // (And the scale goals the earlier labs asked for: the ledger is the one-lab ledger, only the goals sized for the
            // first lab left.)
            r#"local list=storage.goals[0].list for k=#list,1,-1 do if list[k].tag and list[k].tag:find("^scale") then table.remove(list,k) end end rcon.print(#labs)"#,
        ))))
        .await?;
    one = read().await?;
    check_eq!(CASE, num(&one["labs"]), 1.0, "set up from one lab");
    // Packs pile up in a chest: a second lab goes one gap from the first, with an inserter between that has fuel.
    world
        .lua(&on(concat!(
            r#"local s=game.surfaces[@S@] for _,c in pairs(s.find_entities_filtered{type="container",force="player"}) do "#,
            r#"if c.get_item_count("wood-science-pack")>0 then c.insert{name="wood-science-pack",count=200} break end end rcon.print("piled")"#,
        )))
        .await?;
    let mut two = one.clone();
    let wait = Patience::new(world, 60.0).await?;
    while num(&two["labs"]) < 2.0 && wait.more().await? {
        two = read().await?;
    }
    check!(
        CASE,
        num(&two["labs"]) >= 2.0,
        "a second lab was built once packs piled up ({})",
        wait.spent().await?
    );
    let linked = on(concat!(
        r#"local s=game.surfaces[@S@] local labs=s.find_entities_filtered{type="lab",force="player"} for _,a in pairs(labs) do for _,b in pairs(labs) do "#,
        r#"if a~=b and ((math.abs(a.position.x-b.position.x)==4 and a.position.y==b.position.y) or (math.abs(a.position.y-b.position.y)==4 and a.position.x==b.position.x)) then "#,
        r#"local mid={x=(a.position.x+b.position.x)/2,y=(a.position.y+b.position.y)/2} for _,i in pairs(s.find_entities_filtered{type="inserter",position=mid,radius=0.4}) do "#,
        r#"if i.pickup_target==a and i.drop_target==b then local fi=i.get_fuel_inventory() rcon.print("linked fuel="..(fi and fi.get_item_count() or "electric")) return end end end end end rcon.print("")"#,
    ));
    let wait = Patience::new(world, 40.0).await?;
    let mut link = world.lua(&linked).await?;
    while link.is_empty() && wait.more().await? {
        link = world.lua(&linked).await?;
    }
    check_match!(
        CASE,
        link,
        "^linked",
        "the second lab is linked head to tail by an inserter in the gap"
    );
    check!(
        CASE,
        !link.ends_with("fuel=0"),
        "the burner inserter has fuel ({link})"
    );
    let mut both = read().await?;
    let wait = Patience::new(world, 40.0).await?;
    while !enough(&both) && wait.more().await? {
        both = read().await?;
    }
    check!(
        CASE,
        num(&both["labs"]) >= 2.0 && enough(&both),
        "the goals then add up to the {} labs' use ({})",
        s(&both["labs"]),
        sums(&both)
    );
    // The exact increase: the goals make the larger of what they made before and what the two labs use (one scale goal of the
    // difference).
    check_eq!(
        CASE,
        exact(&both),
        Vec::<String>::new(),
        "exactly what the {} labs use, no more ({})",
        s(&both["labs"]),
        sums(&both)
    );
    check_eq!(
        CASE,
        over(&both),
        Vec::<String>::new(),
        "still no big overproduction with two labs"
    );
    check_eq!(
        CASE,
        num(&both["players"]),
        0.0,
        "still no goal of the owner's touched"
    );
    Ok(format!(
        "peat drill: 1; one lab {}; two labs {}; {link}",
        sums(&one),
        sums(&both)
    ))
}

// A column with one producer and several consumers delivers: every assembler of the goal made something and the goal is verified
// (the burner kit's plain inserters: the parts belt's consumers' outputs go out on the column's west side).
async fn many_consumers(world: &World<'_>, created: &Value) -> R<String> {
    const CASE: &str = "planet-goals/many-consumers";
    let surface = json!(world.surface).to_string();
    let got = lua_json(
        world,
        &tpl(
            concat!(
                r#"local s=game.surfaces[@S@] local o={asm=0,idle={},west=0,sized={}} "#,
                r#"for _,m in pairs(s.find_entities_filtered{type="assembling-machine",force="player"}) do o.asm=o.asm+1 local r=m.get_recipe() "#,
                r#"o.sized[#o.sized+1]=(r and r.name or "-")..":"..m.products_finished "#,
                r#"if m.products_finished==0 then local near={} for _,i in pairs(s.find_entities_filtered{type={"inserter"},position=m.position,radius=3.2,force="player"}) do "#,
                r#"local p,d=i.pickup_target,i.drop_target near[#near+1]=i.name.."@"..i.position.x..","..i.position.y.." "..(p and p.name or "ground").."->"..(d and d.name or "ground").." "..tostring(i.status) end "#,
                r#"local belts=s.count_entities_filtered{type="transport-belt",position=m.position,radius=4} local inv=m.get_inventory(defines.inventory.assembling_machine_input) "#,
                r#"local have={} for _,c in pairs(inv.get_contents()) do have[#have+1]=c.name.."="..c.count end local fuel=m.get_fuel_inventory() "#,
                r#"o.idle[#o.idle+1]={at=m.position.x..","..m.position.y,recipe=r and r.name or "-",status=tostring(m.status),input=table.concat(have," "),fuel=fuel and fuel.get_item_count() or "-",belts=belts,inserters=near} end "#,
                r#"for _,i in pairs(s.find_entities_filtered{type="inserter",position=m.position,radius=2.6,force="player"}) do local t=i.drop_target "#,
                r#"if t and t.type=="container" and i.position.x<m.position.x-1.5 then o.west=o.west+1 end end end "#,
                r#"rcon.print(helpers.table_to_json(o))"#,
            ),
            &[("S", &surface)],
        ),
    )
    .await?;
    check!(
        CASE,
        num(&got["asm"]) >= 2.0,
        "two or more assemblers ({})",
        wire::stringify(&got)
    );
    let idle = match &got["idle"] {
        Value::Array(a) => a.len(),
        Value::Object(m) => m.len(),
        _ => usize::MAX,
    };
    let plan = [&created["plan"], &created["trace"]]
        .into_iter()
        .find(|v| !v.is_null())
        .map_or_else(|| "\"\"".to_string(), wire::stringify);
    check_eq!(
        CASE,
        idle,
        0,
        "every consumer delivered, none idle ({}; plan {plan})",
        wire::stringify(&got)
    );
    let sized: Vec<String> = list(&got["sized"]).iter().map(s).collect();
    Ok(format!(
        "assemblers {} ({}), none idle, {} west outputs",
        s(&got["asm"]),
        sized.join(" "),
        s(&got["west"])
    ))
}
