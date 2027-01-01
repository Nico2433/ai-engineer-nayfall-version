//! What a block keeps in the save: nothing of a removed engineer's, nothing taken from another bus, and the steps of a tap
//! that couldn't be taken back.
use super::super::block_build::{ITEMS, goal, remember, wait};
use super::super::util::modj;
use super::short;
use super::{APP, CASES, T, later, mark, world};
use crate::case::Selection;
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};

pub(super) const NAMES: [&str; 37] = [
    "power over water",
    "power over too much water",
    "a rare machine lost",
    "cancelled while building, engineer away",
    "cancelled while mending, engineer away",
    "cancelled while mending, a player's ghost there",
    "losses while it goes up",
    "an order midway",
    "a save half-way",
    "two side by side",
    "taken over half built",
    "power off claimed ground",
    "power round claimed ground",
    "power from a short pole",
    "upgraded machines",
    "another bus and a removed engineer",
    "a tap that fails",
    "a tap that raises",
    "quiet jobs",
    "somebody standing on it",
    "trees where robots build",
    "a goal that stood",
    "own research",
    "one graph, one answer",
    "parts awaited",
    "stands in for a blocked one",
    "a finished block's parts",
    "taps destroyed",
    "a tap taken out",
    "a part not to be had",
    "no steel",
    "steel in a chest",
    "steel runs out",
    "an unfed chest",
    "the getting says",
    "steel smelted by hand",
    "a few plates",
];

/// Each of them in a world of its own, those `only` picks.
pub(super) async fn cases(s: &Session, only: &Selection) -> R<()> {
    for name in NAMES {
        if only.take(name) {
            println!("{name}");
            // (Two servers, one after the other.)
            if name == "a save half-way" {
                super::going_up::reload(s).await?;
                continue;
            }
            s.server(
                StartOptions {
                    mods: (name == "a rare machine lost")
                        .then(|| "quality".to_string())
                        .into_iter()
                        .collect(),
                    fixture_mods: [
                        "no steel",
                        "an unfed chest",
                        "steel runs out",
                        "the getting says",
                    ]
                    .contains(&name)
                    .then(short::two_in)
                    .into_iter()
                    .collect(),
                    ..StartOptions::port(ports::BLOCK_BUS)
                },
                async |server: &Server| match name {
                    "power over water" => super::power::river(server).await,
                    "power over too much water" => super::power::sea(server).await,
                    "a rare machine lost" => super::power::rare(server).await,
                    "cancelled while building, engineer away" => {
                        super::going_up::cancel_building(server).await
                    }
                    "cancelled while mending, engineer away" => {
                        super::going_up::cancel_mending(server).await
                    }
                    "cancelled while mending, a player's ghost there" => {
                        super::going_up::cancel_theirs(server).await
                    }
                    "losses while it goes up" => super::going_up::losses(server).await,
                    "an order midway" => super::going_up::ordered(server).await,
                    "two side by side" => super::going_up::beside(server).await,
                    "taken over half built" => super::going_up::taken_over(server).await,
                    "power off claimed ground" => super::power::claimed(server).await,
                    "power round claimed ground" => super::power::round(server).await,
                    "power from a short pole" => super::power::short_pole(server).await,
                    "upgraded machines" => super::power::upgraded(server).await,
                    "a tap that fails" => tap(server, false).await,
                    "a tap that raises" => tap(server, true).await,
                    "quiet jobs" => quiet(server).await,
                    "somebody standing on it" => stood_on(server).await,
                    "trees where robots build" => trees(server).await,
                    "a goal that stood" => stood(server).await,
                    "own research" => research(server).await,
                    "one graph, one answer" => pinned(server).await,
                    "parts awaited" => awaited(server).await,
                    "stands in for a blocked one" => blocked_one(server).await,
                    "a finished block's parts" => finished_parts(server).await,
                    "taps destroyed" => taps_died(server).await,
                    "a tap taken out" => tap_taken(server).await,
                    "a part not to be had" => not_to_be_had(server).await,
                    "no steel" => short::none(server).await,
                    "steel in a chest" => short::stocked(server).await,
                    "steel runs out" => short::runs_out(server).await,
                    "an unfed chest" => short::unfed(server).await,
                    "the getting says" => short::getting_says(server).await,
                    "steel smelted by hand" => short::smelted(server).await,
                    "a few plates" => short::few_plates(server).await,
                    _ => forgotten(server).await,
                },
            )
            .await?;
        }
    }
    Ok(())
}

/// The first case's bus and its engineer, the plates on their way.
pub(super) async fn stage(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    modj(server, &world(&CASES[0])).await?;
    server
        .game(APP)
        .test_spawn(Some((-4.0, 24.0)), None, None)
        .await?;
    modj(
        server,
        "storage.who = mod('util').engineer_order()[1] rcon.print('{}')",
    )
    .await?;
    modj(server, ITEMS).await?;
    modj(server, "game.speed = 30 rcon.print('{}')").await?;
    later(server, 3600).await
}

/// What a block planned now is told the unfinished blocks of its bus will take: started, read as it starts watching the
/// lines, and dropped.
async fn promised(server: &Server) -> R<Value> {
    let (x, y) = mark(&CASES[0]);
    modj(server, &format!("storage.probe = mod('block_build').start(storage.engineers[storage.who], {{item = '{}', x = {x}, y = {y}}}) rcon.print('{{}}')", CASES[0].goal)).await?;
    let got = server
        .until("the probe's budget", 200.0, async || {
            let v = modj(server, "local b = mod('block_build').get(storage.probe) local out = b.budget and b.budget.promised \
                rcon.print(helpers.table_to_json({iron = out and (out['iron-plate'] or 0), why = b.why}))").await?;
            Ok((!v["iron"].is_null() || !v["why"].is_null()).then_some(v))
        })
        .await?;
    modj(
        server,
        "storage.blocks.list[storage.probe] = nil rcon.print('{}')",
    )
    .await?;
    Ok(got["iron"].clone())
}

async fn forgotten(server: &Server) -> R<()> {
    stage(server).await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "the first block building", |s| {
        s["phase"] == json!("build")
    })
    .await?;
    let same = promised(server).await?;
    modj(server, "local b = mod('block_build').get(storage.block) storage.surface = b.bus.surface b.bus.surface = 99 rcon.print('{}')").await?;
    let other = promised(server).await?;
    check!(
        T,
        same.as_f64().unwrap_or(0.0) > 0.0 && other.as_f64() == Some(0.0),
        "only this bus's blocks take from it: {same} on the same surface, {other} from another"
    );
    let there = modj(server, "storage.blocks.list[998] = {id = 998, engineer = storage.who, phase = 'done', takes = {}, bus = {surface = 98}} \
        mod('kept').forget_surface(98, 'a-gone-surface') \
        rcon.print(helpers.table_to_json({gone = storage.blocks.list[998] == nil, kept = storage.blocks.list[storage.block] ~= nil}))").await?;
    check!(
        T,
        there == json!({"gone": true, "kept": true}),
        "a removed surface takes its own blocks only: {there}"
    );
    let gone = modj(server, "mod('block_build').get(storage.block).bus.surface = storage.surface \
        local id = storage.who assert(mod('roster').remove_engineer(id), 'not removed') local n = 0 \
        for _, b in pairs(storage.blocks.list) do if b.engineer == id then n = n + 1 end end \
        rcon.print(helpers.table_to_json({blocks = n, ghosts = game.surfaces[1].count_entities_filtered{type = 'entity-ghost'}}))").await?;
    check!(
        T,
        gone == json!({"blocks": 0, "ghosts": 0}),
        "a removed engineer's block and its ghosts are gone: {gone}"
    );
    Ok(())
}

/// A block's own jobs end without a word to the model (its goal speaks for it), and a failed one tells the block why.
async fn quiet(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, "local u = mod('util') local emit = u.emit storage.woke = {} u.emit = function(id, kind, data) \
        if kind == 'job_done' or kind == 'job_failed' then storage.woke[#storage.woke + 1] = kind .. ' ' .. tostring(data.job) end \
        return emit(id, kind, data) end rcon.print('{}')").await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "the taps in", |s| s["phase"] == json!("measure")).await?;
    let woke = modj(
        server,
        "rcon.print(helpers.table_to_json({n = #storage.woke, first = storage.woke[1]}))",
    )
    .await?;
    check!(
        T,
        woke["n"] == json!(0),
        "no job of the block's wakes the model: {woke}"
    );
    // A walk into a pond, run as a block's job.
    modj(server, "local t = {} for x = 50, 70 do for y = 50, 70 do if math.abs(x - 60) > 1 or math.abs(y - 60) > 1 then t[#t + 1] = {name = 'water', position = {x, y}} end end end \
        game.surfaces[1].set_tiles(t) local rec = storage.engineers[storage.who] \
        storage.blocks.list[999] = {id = 999, engineer = storage.who, phase = 'done', takes = {}} \
        mod('jobs').start(rec, 'walk', {x = 60.5, y = 60.5}, {block = 999}) rcon.print('{}')").await?;
    let got = server
        .until("the walk to end", 200.0, async || {
            let v = modj(server, "local rec = storage.engineers[storage.who] rcon.print(helpers.table_to_json({busy = rec.job ~= nil and rec.job.block == 999, why = storage.blocks.list[999].job_error, n = #storage.woke}))").await?;
            Ok((v["busy"] == json!(false)).then_some(v))
        })
        .await?;
    check!(
        T,
        got["why"].is_string() && got["n"] == json!(0),
        "the block learns why its job failed, and only the block: {got}"
    );
    // Cut off (stopped): no order was lost, and the try isn't counted.
    let asked = modj(server, "local rec = storage.engineers[storage.who] local jobs = mod('jobs') storage.blocks.list[999].tries = 2 \
        jobs.start(rec, 'walk', {x = -30.5, y = 30.5}, {block = 999}) local asked = jobs.asked(rec) ~= nil jobs.cancel(rec) \
        rcon.print(helpers.table_to_json({asked = asked}))").await?;
    later(server, 5).await?;
    let got = modj(
        server,
        "rcon.print(helpers.table_to_json({tries = storage.blocks.list[999].tries}))",
    )
    .await?;
    check!(
        T,
        asked == json!({"asked": false}) && got == json!({"tries": 1}),
        "a block's job is no order of the player's, and a cut one is no try: {asked} {got}"
    );
    Ok(())
}

/// Another engineer on the spot of one of its ghosts: told to stop, the block waits for them by name and never asks for the part it
/// holds; at nothing, they step off and it goes on. (Seen by chance in `block-build`.)
async fn stood_on(server: &Server) -> R<()> {
    stage(server).await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "its ghosts", |s| s["phase"] == json!("build")).await?;
    server
        .game(APP)
        .test_engineer(0, 7, Some("Second"), Some((20.0, 60.0)))
        .await?;
    modj(server, "local b = mod('block_build').get(storage.block) storage.notes = {} local g = mod('ui.gui') local note = g.note \
        g.note = function(id, t, ...) storage.notes[#storage.notes + 1] = t return note(id, t, ...) end \
        for _, x in ipairs(b.ghosts) do if x.valid and x.ghost_name == 'inserter' then storage.spot = x.position end end \
        storage.engineers[7].entity.teleport(storage.spot) mod('stopped').hold(storage.engineers[7], 'player') rcon.print('{}')").await?;
    let said = server
        .until("the block to say who stands there", 400.0, async || {
            let v = modj(server, "local b = mod('block_build').get(storage.block) local all = table.concat(storage.notes, ' | ') \
                rcon.print(helpers.table_to_json({phase = b.phase, why = b.why, said = all}))").await?;
            Ok((v["phase"] != json!("build") || v["said"].as_str().is_some_and(|t| t.contains("block waits"))).then_some(v))
        })
        .await?;
    println!("  {said}");
    check!(
        T,
        said["phase"] == json!("build")
            && said["said"]
                .as_str()
                .is_some_and(|t| t.contains("Second stands where its inserter goes")
                    && t.matches("block waits").count() == 1),
        "the block waits for who stands there: {said}"
    );
    later(server, 3000).await?;
    let still = modj(server, "rcon.print(helpers.table_to_json({phase = mod('block_build').get(storage.block).phase, n = #storage.notes}))").await?;
    check!(
        T,
        still["phase"] == json!("build"),
        "and goes on waiting: {still}"
    );
    modj(
        server,
        "mod('stopped').let_go(storage.engineers[7]) rcon.print('{}')",
    )
    .await?;
    wait(server, "the block built", |s| {
        s["phase"] == json!("measure")
    })
    .await?;
    Ok(())
}

/// Trees on the block's ground, in reach of a network whose robots build it: a robot can't build over a tree nobody marked, it
/// hovers there with the part (the owner's bus, 1-1). Cancelled half-way, the trees still standing are nobody's to cut.
async fn trees(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, "local s, f = game.surfaces[1], game.forces.player \
        for x = -40, 60, 4 do for y = 5, 62, 3 do s.create_entity{name = 'tree-01', position = {x + 0.3, y + 0.4}} end end \
        local function make(name, x, y) return s.create_entity{name = name, position = {x, y}, force = f} end \
        make('electric-energy-interface', 30, 72) make('medium-electric-pole', 27.5, 70.5) \
        local port = make('roboport', 24, 72) port.insert{name = 'construction-robot', count = 30} \
        local c = make('passive-provider-chest', 20.5, 70.5) for n, k in pairs({['transport-belt'] = 800, inserter = 200, ['long-handed-inserter'] = 100, \
          ['assembling-machine-1'] = 60, ['small-electric-pole'] = 100, ['wooden-chest'] = 10}) do c.insert{name = n, count = k} end rcon.print('{}')").await?;
    later(server, 600).await?;
    const MARKED: &str = "local n, all = 0, 0 for _, t in ipairs(game.surfaces[1].find_entities_filtered{type = 'tree', area = {{-45, 3}, {65, 64}}}) do all = all + 1 if t.to_be_deconstructed() then n = n + 1 end end rcon.print(helpers.table_to_json({marked = n, trees = all}))";
    let (x, y) = mark(&CASES[0]);
    let ask = json!({"item": CASES[0].goal, "x": x, "y": y});
    let first = goal(server, ask.clone()).await?;
    remember(server, &first["id"]).await?;
    wait(server, "its ghosts", |s| s["phase"] == json!("build")).await?;
    let marked = modj(server, MARKED).await?;
    goal(server, json!({"action": "cancel", "id": first["id"]})).await?;
    later(server, 60).await?;
    let after = modj(server, MARKED).await?;
    println!("  laid: {marked}, cancelled: {after}");
    check!(
        T,
        marked["marked"].as_i64() > Some(5) && after["marked"] == json!(0),
        "the trees under its ghosts are marked as a player's would be, and left alone once it is cancelled: {marked} {after}"
    );
    let added = goal(server, ask).await?;
    remember(server, &added["id"]).await?;
    wait(server, "the block built", |s| {
        s["phase"] == json!("measure")
    })
    .await?;
    Ok(())
}

/// No block makes it: asked for from the bus, the goal that already makes it stays, and the new one says so.
async fn stood(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, "mod('block_plan').step = function() return false, 'no shape for the test' end rcon.print('{}')").await?;
    let item = CASES[0].goal;
    let usual = async |args: Value| -> R<Value> {
        let id = goal(server, args).await?["id"].clone();
        server
            .until("the usual way", 200.0, async || {
                let v = modj(server, &format!("local g = mod('goals').get(storage.who, {id}) rcon.print(helpers.table_to_json(g and {{id = g.id, hung = g.hung ~= nil, status = g.status, reason = g.reason}} or {{gone = true}}))")).await?;
                Ok((v["hung"] != json!(true)).then_some(v))
            })
            .await
    };
    let first = usual(json!({"item": item})).await?;
    let (x, y) = mark(&CASES[0]);
    let second = usual(json!({"item": item, "x": x, "y": y})).await?;
    let id = &first["id"];
    let still = modj(server, &format!("local g = mod('goals').get(storage.who, {id}) rcon.print(helpers.table_to_json({{status = g and g.status}}))")).await?;
    let name = id.as_str().unwrap_or("?");
    check!(
        T,
        still["status"] == json!("ACTIVE")
            && second["status"] == json!("CANCELLED")
            && second["reason"]
                .to_string()
                .contains(&format!("goal {name} ")),
        "the goal that stood stays and is named: {first}, {still}, then {second}"
    );
    Ok(())
}

/// What the engineer queues by itself is a research whose packs are all there; the player's is never moved; its own is
/// taken out again once a pack is nowhere any more.
async fn research(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, "local s, f = game.surfaces[1], game.forces.player local rec = storage.engineers[storage.who] \
        s.create_entity{name = 'electric-energy-interface', position = {8, -34}, force = f} s.create_entity{name = 'small-electric-pole', position = {5.5, -34.5}, force = f} \
        storage.lab = s.create_entity{name = 'lab', position = {3.5, -34.5}, force = f} mod('built').add(rec, storage.lab) \
        local function done(t) for _, p in pairs(t.prerequisites) do done(p) p.researched = true end end done(f.technologies['solar-energy']) \
        rec.entity.insert{name = 'automation-science-pack', count = 30} rcon.print('{}')").await?;
    let pursue = "local f = game.forces.player local rec = storage.engineers[storage.who] \
        mod('cells').in_lab(rec, mod('autopilot_survey').survey(rec), f.technologies['solar-energy'], mod('autopilot_helpers').H, '(keep-busy)') \
        local q = {} for i, t in ipairs(f.research_queue) do q[i] = t.name end rcon.print(helpers.table_to_json({queue = table.concat(q, ',')}))";
    let without = modj(server, pursue).await?;
    check!(
        T,
        without == json!({"queue": ""}),
        "no green anywhere: its green research isn't queued, so a player's goes first: {without}"
    );
    modj(server, "storage.engineers[storage.who].entity.insert{name = 'logistic-science-pack', count = 5} rcon.print('{}')").await?;
    let with = modj(server, pursue).await?;
    check!(
        T,
        with == json!({"queue": "solar-energy"}),
        "every pack there: queued: {with}"
    );
    // Green gone, a player's research behind it: its own comes out, theirs stays.
    modj(server, "local rec = storage.engineers[storage.who] rec.entity.remove_item{name = 'logistic-science-pack', count = 100} \
        storage.lab.get_inventory(defines.inventory.lab_input).clear() game.forces.player.add_research('gun-turret') mod('research_own').sweep(rec) rcon.print('{}')").await?;
    later(server, 7300).await?;
    let gone = modj(server, "mod('research_own').sweep(storage.engineers[storage.who]) local q = {} for i, t in ipairs(game.forces.player.research_queue) do q[i] = t.name end \
        rcon.print(helpers.table_to_json({queue = table.concat(q, ',')}))").await?;
    check!(
        T,
        gone == json!({"queue": "gun-turret"}),
        "its own is taken back, the player's stays: {gone}"
    );
    // The turrets' jump: into an empty queue without their packs, never over another without them.
    let jumps = modj(server, "local f = game.forces.player local rec = storage.engineers[storage.who] local R, t = mod('research_own'), f.technologies['solar-energy'] \
        local function q() local out = {} for i, x in ipairs(f.research_queue) do out[i] = x.name end return table.concat(out, ',') end \
        R.turrets_first(rec, t) local over = q() f.research_queue = {} R.turrets_first(rec, t) rcon.print(helpers.table_to_json({over = over, alone = q()}))").await?;
    check!(
        T,
        jumps == json!({"over": "gun-turret", "alone": "solar-energy"}),
        "turrets: {jumps}"
    );
    Ok(())
}

/// A search's graph built again from its pins (a player who joins in the middle) answers about the pipe nets as the first
/// one did, whatever they carry by then.
async fn pinned(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let got = modj(server, "local pipes, plan, goals = mod('pipe_net'), mod('plan'), mod('goals') local nets, demand, fluid = pipes.nets, pipes.demand, plan.power_fluid \
        local made = 10 pipes.nets = function() return {{made = made, taken = 0, temperature = 100}} end pipes.demand = function() return 1 end plan.power_fluid = function() return 'steam' end \
        local s, f, pins = game.surfaces[1], game.forces.player, goals.new_pins() local function ask() return goals.game_graph(f, s, {x = 0, y = 0}, nil, pins).joinable('assembling-machine-1') end \
        local first = ask() made = 0 local again = ask() pipes.nets, pipes.demand, plan.power_fluid = nets, demand, fluid rcon.print(helpers.table_to_json({first = first, again = again}))").await?;
    check!(
        T,
        got == json!({"first": true, "again": true}),
        "the same pins, the same answer: {got}"
    );
    Ok(())
}

/// While the taps' parts are short, they are planned when the parts are looked for (every two seconds), not every tick.
async fn awaited(server: &Server) -> R<()> {
    stage(server).await?;
    modj(server, "mod('jobs').get_items = function() return nil end local T = mod('bus_taps') local plan = T.plan storage.plans = 0 T.plan = function(...) storage.plans = storage.plans + 1 return plan(...) end rcon.print('{}')").await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "building", |s| s["phase"] == json!("build")).await?;
    modj(server, "local e = storage.engineers[storage.who].entity e.remove_item{name = 'splitter', count = 100} e.remove_item{name = 'underground-belt', count = 100} rcon.print('{}')").await?;
    wait(server, "the taps short of parts", |s| {
        s["phase"] == json!("taps") && !s["waiting"].is_null()
    })
    .await?;
    modj(
        server,
        "storage.plans, storage.from = 0, game.tick rcon.print('{}')",
    )
    .await?;
    later(server, 1200).await?;
    let got = modj(server, "local b = mod('block_build').get(storage.block) rcon.print(helpers.table_to_json({plans = storage.plans, ticks = game.tick - storage.from, phase = b.phase, waiting = b.waiting}))").await?;
    // (The wait runs over at this speed: the bound is by the ticks that passed, one look every 120.)
    let plans = got["plans"].as_i64().unwrap_or(-1);
    let looks = got["ticks"].as_i64().unwrap_or(0) / 120 + 1;
    check!(
        T,
        got["phase"] == json!("taps") && (1..=looks).contains(&plans),
        "planned as often as the parts are looked for: {got}"
    );
    Ok(())
}

/// A block that gets going again while keep-busy's own goal for its item is blocked (the dry bus starved that too)
/// stands in for it all the same, and gives it back blocked: left out, it was fed beside the block for good.
async fn blocked_one(server: &Server) -> R<()> {
    stage(server).await?;
    let got = modj(server, "local rec = storage.engineers[storage.who] local goals, B = mod('goals'), mod('block_goal') \
        local g = goals.add(rec, 'automation-science-pack', 60, 'AUTONOMOUS') goals.blocked(g, {{code = 'NO_MATERIAL', text = 'no plates'}}) \
        local hung = {id = 'gx', item = g.item, surface = g.surface} local n = B.measured(rec, hung) local under = g.status \
        storage.keep_busy = {[storage.who] = true} B.released(rec, hung.id) \
        rcon.print(helpers.table_to_json({n = n, under = under, back = g.status}))").await?;
    check!(
        T,
        got == json!({"n": 1, "under": "PAUSED", "back": "BLOCKED"}),
        "a blocked goal stood in for: {got}"
    );
    Ok(())
}

/// A done block's machines are its goal's parts: one destroyed is built again with its recipe; one a player took out stays
/// out, the goal goes on, and a resume wants it back.
async fn finished_parts(server: &Server) -> R<()> {
    stage(server).await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    // Four machines (the first two of one recipe): the first is destroyed, the second taken out as events_build.lua does it, the third taken
    // away by a script that raises the event, the fourth by one that says nothing.
    modj(server, "local b = mod('block_build').get(storage.block) storage.two = {} for _, t in ipairs(b.todo) do \
          if t.recipe and (#storage.two ~= 1 or t.recipe == storage.two[1].recipe) and #storage.two < 4 then storage.two[#storage.two + 1] = t end end \
        local function at(t) return game.surfaces[1].find_entity(t.name, t.position) end at(storage.two[1]).die() \
        local m = at(storage.two[2]) mod('parts').taken(m.unit_number) m.destroy() \
        at(storage.two[3]).destroy{raise_destroy = true} at(storage.two[4]).destroy() \
        mod('goals').get(storage.who, mod('block_build').get(storage.block).goal_id).check_at = nil rcon.print('{}')").await?;
    let state = "local function at(t) local m = game.surfaces[1].find_entity(t.name, t.position) return m and m.get_recipe() and m.get_recipe().name == t.recipe or false end \
        local g = mod('goals').get(storage.who, mod('block_build').get(storage.block).goal_id) \
        local bound = false for _, p in pairs(g.parts) do if p.x == storage.two[2].position.x and p.y == storage.two[2].position.y then bound = p.unit ~= nil end end \
        rcon.print(helpers.table_to_json({bound = bound, died = at(storage.two[1]), taken = at(storage.two[2]), raised = at(storage.two[3]), silent = at(storage.two[4]), status = g.status, id = g.id}))";
    server
        .until(
            "the destroyed and the removed machines to be built again",
            120.0,
            async || {
                let got = modj(server, state).await?;
                Ok(["died", "raised", "silent"]
                    .iter()
                    .all(|k| got[*k] == json!(true))
                    .then_some(()))
            },
        )
        .await?;
    later(server, 3600).await?;
    let got = modj(server, state).await?;
    check!(
        T,
        got["taken"] == json!(false) && got["status"] == json!("COMPLETE"),
        "what a player took out stays out, the goal goes on: {got}"
    );
    goal(server, json!({"action": "resume", "id": got["id"]})).await?;
    server
        .until(
            "the taken machine to be built on resume",
            120.0,
            // (Standing isn't yet the goal's: what the block's rebuild puts up is bound when its job has ended, and until
            // then it is listed as down.)
            async || {
                let got = modj(server, state).await?;
                Ok((got["taken"] == json!(true) && got["bound"] == json!(true)).then_some(()))
            },
        )
        .await?;
    // Another mod upgrades two of its inserters, one saying so and one not: they are still the block's, nothing is put over them.
    modj(server, "local b = mod('block_build').get(storage.block) local s, n = game.surfaces[1], 0 storage.up = {} \
          for _, t in ipairs(b.todo) do local m = n < 2 and t.name == 'inserter' and s.find_entity(t.name, t.position) \
            if m then n = n + 1 storage.up[n] = m.position \
              s.create_entity{name = 'fast-inserter', position = m.position, direction = m.direction, force = m.force, fast_replace = true, spill = false, raise_built = n == 1} end end \
          assert(n == 2, 'two inserters') rcon.print('{}')").await?;
    // (Asked in one go, before anything has had a tick to mend it: what the goal has there, and what it says is down.)
    let got = modj(server, "local b = mod('block_build').get(storage.block) local s, g, P = game.surfaces[1], mod('goals').get(storage.who, b.goal_id), mod('parts') \
        local said = P.tier_at(g, storage.up[1]) g.check_at = nil local down = #P.lost(g) \
        rcon.print(helpers.table_to_json({said = said, silent = P.tier_at(g, storage.up[2]), down = down}))").await?;
    check!(
        T,
        got == json!({"said": "fast-inserter", "silent": "fast-inserter", "down": 0}),
        "an upgrade by another mod is bound, said or silent: {got}"
    );
    later(server, 3600).await?;
    let got = modj(server, "local s, g = game.surfaces[1], mod('goals').get(storage.who, mod('block_build').get(storage.block).goal_id) local fast, ghosts = 0, 0 \
        for _, p in ipairs(storage.up) do fast = fast + s.count_entities_filtered{name = 'fast-inserter', position = p} ghosts = ghosts + s.count_entities_filtered{name = 'entity-ghost', position = p} end \
        rcon.print(helpers.table_to_json({fast = fast, ghosts = ghosts, down = #mod('parts').lost(g), status = g.status}))").await?;
    check!(
        T,
        got == json!({"fast": 2, "ghosts": 0, "down": 0, "status": "COMPLETE"}),
        "upgraded by another mod, they are still its parts: {got}"
    );
    Ok(())
}

/// A block built and done, with `storage.tap` naming what its taps left on the bus: the splitter and an underground.
async fn tapped(server: &Server) -> R<()> {
    stage(server).await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    modj(server, "local b = mod('block_build').get(storage.block) storage.tap = {} \
        for _, s in ipairs(b.undo) do local x = s.op == 'replace' and s.old or s if s.op ~= 'place' then \
          local e = game.surfaces[1].find_entity(x.name, x.position or s.position) \
          if e and e.type == 'splitter' then storage.tap.splitter = storage.tap.splitter or {name = e.name, position = e.position, priority = e.splitter_output_priority} \
          elseif e and e.type == 'underground-belt' then storage.tap.under = storage.tap.under or {name = e.name, position = e.position} end end end \
        assert(storage.tap.splitter and storage.tap.under, 'the taps have a splitter and a dive') rcon.print('{}')").await?;
    Ok(())
}

/// What stands where the taps' splitter and underground were.
const TAP: &str = "local function at(t) return game.surfaces[1].find_entity(t.name, t.position) end local s, u = at(storage.tap.splitter), at(storage.tap.under) \
    local g = mod('goals').get(storage.who, mod('block_build').get(storage.block).goal_id) \
    rcon.print(helpers.table_to_json({splitter = s ~= nil, priority = s and s.splitter_output_priority == storage.tap.splitter.priority or false, \
    under = u ~= nil and u.underground_belt_neighbour ~= nil, status = g and g.status, id = g and g.id}))";

/// Taps that biters destroy are built again, before anything of the block: the player's line stands cut meanwhile.
async fn taps_died(server: &Server) -> R<()> {
    tapped(server).await?;
    modj(server, "local jobs = mod('jobs') local start = jobs.start storage.built = {} jobs.start = function(rec, kind, args, ...) if kind == 'ghosts' then local n = {} \
          for _, g in ipairs(args.only) do n[g.ghost_type] = true end storage.built[#storage.built + 1] = n end return start(rec, kind, args, ...) end \
        local b = mod('block_build').get(storage.block) local function die(t) game.surfaces[1].find_entity(t.name, t.position).die() end die(storage.tap.splitter) die(storage.tap.under) \
        for _, t in ipairs(b.todo) do if t.recipe then storage.machine = t die(t) break end end rcon.print('{}')").await?;
    server
        .until("the taps and the machine to be built again", 120.0, async || {
            let got = modj(server, TAP).await?;
            let machine = modj(server, "local t = storage.machine rcon.print(helpers.table_to_json({there = game.surfaces[1].find_entity(t.name, t.position) ~= nil}))").await?;
            Ok((got["under"] == json!(true) && got["splitter"] == json!(true) && got["priority"] == json!(true) && machine["there"] == json!(true)).then_some(()))
        })
        .await?;
    let first = modj(
        server,
        "rcon.print(helpers.table_to_json(storage.built[1]))",
    )
    .await?;
    check!(
        T,
        first == json!({"splitter": true, "underground-belt": true}),
        "the taps first: {first}"
    );
    Ok(())
}

/// Taps a player takes out stay out, the block says which line it lost, and cancelling it puts nothing in the player's hole.
async fn tap_taken(server: &Server) -> R<()> {
    tapped(server).await?;
    modj(server, "storage.notes = {} local gui = mod('gui') local note = gui.note gui.note = function(id, text, ...) storage.notes[#storage.notes + 1] = text return note(id, text, ...) end \
        local e = game.surfaces[1].find_entity(storage.tap.splitter.name, storage.tap.splitter.position) mod('parts').taken(e.unit_number) e.destroy() rcon.print('{}')").await?;
    later(server, 3600).await?;
    let got = modj(server, TAP).await?;
    check!(
        T,
        got["splitter"] == json!(false) && got["status"] == json!("COMPLETE"),
        "stays out, the goal goes on: {got}"
    );
    let told = modj(server, "local n = {} for _, t in ipairs(storage.notes) do if t:find('line no longer') then n[#n + 1] = t end end rcon.print(helpers.table_to_json({n = #n, text = n[1]}))").await?;
    check!(T, told["n"] == json!(1), "which line, said once: {told}");
    goal(server, json!({"action": "cancel", "id": got["id"]})).await?;
    wait(server, "cancelled", |s| s["phase"] == json!("cancelled")).await?;
    let hole = modj(server, "local p = storage.tap.splitter.position local n = game.surfaces[1].count_entities_filtered{area = {{p.x - 0.4, p.y - 0.9}, {p.x + 0.4, p.y + 0.9}}, type = {'transport-belt', 'splitter', 'underground-belt'}} \
        rcon.print(helpers.table_to_json({n = n}))").await?;
    check!(
        T,
        hole["n"] == json!(0),
        "nothing put where they took it: {hole}"
    );
    Ok(())
}

/// A destroyed part that can't be had anywhere: after a few tries it is said, once, however long it goes on.
async fn not_to_be_had(server: &Server) -> R<()> {
    stage(server).await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "done", |s| s["phase"] == json!("done")).await?;
    modj(server, "storage.notes = {} local gui = mod('gui') local note = gui.note gui.note = function(id, text, ...) storage.notes[#storage.notes + 1] = text return note(id, text, ...) end \
        local b = mod('block_build').get(storage.block) for _, t in ipairs(b.todo) do if t.recipe then storage.machine = t break end end local t = storage.machine \
        game.forces.player.recipes[t.name].enabled = false storage.engineers[storage.who].entity.remove_item{name = t.name, count = 1000} \
        game.surfaces[1].find_entity(t.name, t.position).die() rcon.print('{}')").await?;
    let said = "local n = {} for _, t in ipairs(storage.notes) do if t:find(\"aren't built again\") then n[#n + 1] = t end end local t = storage.machine \
        rcon.print(helpers.table_to_json({n = #n, text = n[1], there = game.surfaces[1].find_entity(t.name, t.position) ~= nil}))";
    server
        .until("it to be said", 120.0, async || {
            Ok((modj(server, said).await?["n"] == json!(1)).then_some(()))
        })
        .await?;
    later(server, 45000).await?;
    let got = modj(server, said).await?;
    check!(
        T,
        got["n"] == json!(1) && got["there"] == json!(false),
        "said once: {got}"
    );
    println!("  {}", got["text"]);
    Ok(())
}

/// The third step of the taps isn't placed (and nothing after it, so it can't be taken back either), or raises.
async fn tap(server: &Server, raises: bool) -> R<()> {
    stage(server).await?;
    modj(server, "local e = storage.engineers[storage.who].entity e.remove_item{name = 'splitter', count = 100} rcon.print('{}')").await?;
    let (x, y) = mark(&CASES[0]);
    let added = goal(server, json!({"item": CASES[0].goal, "x": x, "y": y})).await?;
    remember(server, &added["id"]).await?;
    wait(server, "the taps' parts asked for", |s| {
        s["waiting"]
            .as_str()
            .is_some_and(|w| w.starts_with("the taps need"))
    })
    .await?;
    let fails = if raises {
        "if n == 2 then error('a step that raises') end"
    } else {
        "if n >= 3 then return nil end"
    };
    if raises {
        server.expect_fault("a step that raises");
    }
    modj(server, &format!("local S = mod('build_site') S.real = S.place local n = 0 \
        S.place = function(...) n = n + 1 {fails} return S.real(...) end \
        storage.engineers[storage.who].entity.insert{{name = 'splitter', count = 2}} rcon.print('{{}}')")).await?;
    server
        .until("the block blocked", 200.0, async || {
            let v = modj(server, "rcon.print(helpers.table_to_json({phase = mod('block_build').get(storage.block).phase}))").await?;
            Ok((v["phase"] == json!("blocked")).then_some(()))
        })
        .await?;
    let said = goal(server, json!({"action": "status", "id": added["id"]})).await?;
    println!("  {}", said["reason"]);
    check!(
        T,
        raises || said.to_string().contains("couldn't be taken back"),
        "what stays on the lines is said: {said}"
    );
    modj(server, "local S = mod('build_site') S.place = S.real local e = storage.engineers[storage.who].entity \
        e.insert{name = 'splitter', count = 2} e.insert{name = 'underground-belt', count = 40} e.insert{name = 'transport-belt', count = 40} rcon.print('{}')").await?;
    goal(server, json!({"action": "resume", "id": added["id"]})).await?;
    let ended = server
        .until("the goal to end", 400.0, async || {
            let v = goal(server, json!({"action": "status", "id": added["id"]})).await?;
            Ok((v["status"] != json!("ACTIVE")).then_some(v))
        })
        .await?;
    check!(
        T,
        ended["status"] == json!("COMPLETE"),
        "resumed, the taps go in: {ended}"
    );
    let splitters = modj(server, "rcon.print(helpers.table_to_json({n = game.surfaces[1].count_entities_filtered{type = 'splitter'}}))").await?;
    check!(
        T,
        splitters["n"] == json!(2),
        "one splitter a line: {splitters}"
    );
    Ok(())
}
