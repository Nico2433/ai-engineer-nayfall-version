//! The scenes of what the ground says: a car on a column's spot, an order and keep-busy on a goal's ground, a frozen paste.
use super::{json, lua, order_over, until};
use crate::R;
use crate::server::Server;
use serde_json::json as js;

/// A powered gear goal, on a clean field, decided until its site is chosen with nothing of it put down.
const CHOSEN: &str = "kit() e.insert{name = 'iron-plate', count = 2000} put('electric-energy-interface', 0, -2) put('small-electric-pole', 0.5, 0.5) \
  local goal = G.add(rec, 'iron-gear-wheel', RATE, 'PLAYER') plan_out(rec) rec.t_most = 0 local a \
  for i = 1, 900 do a = decide(goal) if goal.block and a and a.args and a.args.steps then break end end \
  assert(goal.block and a and a.args and a.args.steps, 'no site chosen: ' .. goal.status .. ' ' .. tostring(goal.reason))";

pub(super) async fn car_in_way(server: &Server) -> R<String> {
    let chosen = CHOSEN.replace("RATE", "240");
    let v = json(
        server,
        &format!(
            "local out = {{}} for _, who in ipairs({{'none', 'car', 'small-biter'}}) do clean_scene() e.teleport({{-30, 20}}) {chosen} \
             local last local n = 0 for _, st in ipairs(a.args.steps) do if st.action == 'place' and st.item:find('assembling') then last = st n = n + 1 end end \
             assert(last, 'no machine among the steps') local can \
             if who ~= 'none' then \
             local x = s.create_entity{{name = who, position = {{last.x, last.y}}, force = who == 'car' and f or 'enemy'}} assert(x, 'no ' .. who) \
             if who ~= 'car' then x.disabled_by_script = true end \
             can = s.can_place_entity{{name = prototypes.item[last.item].place_result.name, position = {{last.x, last.y}}, force = f, build_check_type = defines.build_check_type.manual}} end \
             local block, traced = goal.block, #goal.trace local b, why = decide(goal) \
             out[who] = {{machines = n, can_place = can, moved = goal.block ~= block or goal.moving == true, goes_on = goal.block == block and b ~= nil and b.args ~= nil and b.args.steps ~= nil, \
             why = tostring(why or (b and b.describe)), trace = tostring(goal.trace[traced + 1])}} end \
             storage.goals = {{}} rcon.print(helpers.table_to_json(out))"
        ),
    )
    .await?;
    if v["none"]["goes_on"] != true {
        return Err(format!(
            "with nothing put there it doesn't go on: {}",
            v["none"]
        ));
    }
    let word = |who: &str| {
        println!(
            "  can_place_entity (manual) with a {who} there: {}",
            v[who]["can_place"]
        );
        println!("  carinway, {who}: {}", v[who]);
        if v[who]["goes_on"] == true {
            "goes on".to_string()
        } else if v[who]["moved"] == true {
            "moves away".to_string()
        } else {
            format!("stays: {}", v[who]["why"])
        }
    };
    let (car, biter) = (word("car"), word("small-biter"));
    Ok(if car == biter {
        car
    } else {
        format!("car {car}, biter {biter}")
    })
}

pub(super) async fn goal_spot(server: &Server) -> R<String> {
    let chosen = CHOSEN.replace("RATE", "30");
    let v = json(
        server,
        &format!(
            "clean_scene() {chosen} local at = G.machine_pos(goal.block, 1) e.clear_items_inside() e.insert{{name = 'wooden-chest', count = 1}} \
             J.stop(rec) storage.events = {{}} e.teleport({{at.x - 5, at.y}}) rcon.print(helpers.table_to_json({{id = goal.id, x = at.x, y = at.y}}))"
        ),
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool(
            "place",
            js!({"item": "wooden-chest", "x": v["x"], "y": v["y"]}),
        )
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let there = lua(
        server,
        &format!(
            "rcon.print(s.count_entities_filtered{{name = 'wooden-chest', position = {{{}, {}}}, radius = 1}})",
            v["x"], v["y"]
        ),
    )
    .await?;
    println!(
        "  goalspot: goal {} at {},{}; chests there: {there}; {ended}",
        v["id"], v["x"], v["y"]
    );
    let id = v["id"].as_str().unwrap_or("?");
    lua(server, "storage.goals = {} rcon.print(1)").await?;
    Ok(if there != "0" {
        "placed".to_string()
    } else if ended.contains(&format!("goal {id}")) {
        "refused, goal named".to_string()
    } else {
        format!("refused: {ended}")
    })
}

/// The same spot for a job the engineer started itself, a build order's, a fight's and a block's: only the first of these carries `auto`.
pub(super) async fn own_spot(server: &Server) -> R<String> {
    let chosen = CHOSEN.replace("RATE", "30");
    let mut out = vec![];
    for (who, args, whose) in [
        ("build order", "", ", {origin = 'PLAYER'}"),
        ("fight", ", defense = 'arty'", ""),
        ("block", "", ", {block = 999}"),
    ] {
        let said = lua(
            server,
            &format!(
                "clean_scene() {chosen} local at = G.machine_pos(goal.block, 1) e.clear_items_inside() e.insert{{name = 'wooden-chest', count = 1}} \
                 J.stop(rec) e.teleport({{at.x - 5, at.y}}) local ok, why = pcall(J.start, rec, 'steps', {{steps = {{{{action = 'place', item = 'wooden-chest', x = at.x, y = at.y, exact = true}}}}{args}}}{whose}) \
                 storage.t_at = at rcon.print(ok and '' or (type(why) == 'table' and why.message or tostring(why)))"
            ),
        )
        .await?;
        if said.is_empty() {
            until(
                server,
                who,
                3600,
                "rcon.print(not rec.job and 'over' or '')",
            )
            .await?;
        }
        let there = lua(server, "rcon.print(s.count_entities_filtered{name = 'wooden-chest', position = storage.t_at, radius = 1})").await?;
        println!("  ownspot, {who}: chests there {there} {said}");
        lua(server, "J.stop(rec) storage.goals = {} rcon.print(1)").await?;
        if there != "1" {
            out.push(format!("{who}: {said}"));
        }
    }
    Ok(if out.is_empty() {
        "placed".to_string()
    } else {
        out.join("; ")
    })
}

/// An order that names no spot, standing by the goal's ground: the furnace it smelts in goes beside it.
pub(super) async fn own_smelt(server: &Server) -> R<String> {
    let chosen = CHOSEN.replace("RATE", "30");
    lua(
        server,
        &format!(
            "clean_scene() {chosen} local at = G.machine_pos(goal.block, 1) e.clear_items_inside() \
             e.insert{{name = 'iron-ore', count = 40}} e.insert{{name = 'stone-furnace', count = 1}} e.insert{{name = 'coal', count = 20}} \
             J.stop(rec) storage.events = {{}} e.teleport({{at.x - 4, at.y}}) rcon.print(1)"
        ),
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool("craft", js!({"recipe": "iron-chest", "count": 2}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let fits = lua(server, "rcon.print(tostring(G.plan_fits(rec, G.list(rec.id)[1])) .. ' ' .. s.count_entities_filtered{name = 'stone-furnace'})").await?;
    println!("  ownsmelt: plan fits, furnaces {fits}; {ended}");
    lua(server, "J.stop(rec) storage.goals = {} rcon.print(1)").await?;
    Ok(match (ended.contains("job_done"), fits.as_str()) {
        (true, "true 1") => "smelts beside it".to_string(),
        _ => format!("{fits}: {ended}"),
    })
}

/// A drill asked for with its chest, the chest's tile where a part of the goal goes.
pub(super) async fn drill_chest(server: &Server) -> R<String> {
    let chosen = CHOSEN.replace("RATE", "30");
    let v = json(
        server,
        &format!(
            "clean_scene() {chosen} local at = G.machine_pos(goal.block, 1) e.clear_items_inside() J.stop(rec) storage.events = {{}} \
             for x = -14, 14 do for y = -14, 14 do s.create_entity{{name = 'iron-ore', position = {{math.floor(at.x) + x + 0.5, math.floor(at.y) + y + 0.5}}, amount = 500}} end end \
             local ground, found = mod('job.ground') \
             local function held(name, p, dir) return ground.at(rec, {{name = name, position = p, direction = dir}}, 'order').no == 'goal' end \
             for x = at.x - 12, at.x + 12 do for y = at.y - 12, at.y + 12 do for dir = 0, 3 do \
               local p = {{x = math.floor(x), y = math.floor(y)}} \
               if not found and not held('burner-mining-drill', p, dir) and s.can_place_entity{{name = 'burner-mining-drill', position = p, direction = dir * 4, force = f, build_check_type = defines.build_check_type.manual}} then \
                 local d = s.create_entity{{name = 'burner-mining-drill', position = p, direction = dir * 4, force = f}} local drop = d.drop_position d.destroy() \
                 local c = {{x = math.floor(drop.x) + 0.5, y = math.floor(drop.y) + 0.5}} \
                 if held('wooden-chest', c, 0) then found = {{x = p.x, y = p.y, dir = dir, cx = c.x, cy = c.y}} end \
               end end end end \
             assert(found, 'no spot') e.insert{{name = 'burner-mining-drill', count = 1}} e.insert{{name = 'wooden-chest', count = 1}} e.teleport({{found.x - 4, found.y + 4}}) \
             storage.t_at = {{found.cx, found.cy}} rcon.print(helpers.table_to_json(found))"
        ),
    )
    .await?;
    let dir = ["north", "east", "south", "west"][v["dir"].as_u64().unwrap_or(0) as usize];
    let sent = server
        .game("test-app")
        .tool("place", js!({"item": "burner-mining-drill", "x": v["x"], "y": v["y"], "direction": dir, "output": "chest"}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let there = lua(server, "rcon.print(s.count_entities_filtered{name = 'wooden-chest', position = storage.t_at, radius = 0.4} .. ' ' .. s.count_entities_filtered{name = 'burner-mining-drill'})").await?;
    println!("  drillchest: chests there and drills {there}; {ended}");
    lua(server, "J.stop(rec) storage.goals = {} rcon.print(1)").await?;
    Ok(if there == "0 0" {
        "neither goes in".to_string()
    } else {
        format!("{there}: {ended}")
    })
}

pub(super) async fn goal_chest(server: &Server) -> R<String> {
    let v = lua(
        server,
        "clean_scene() local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER') goal.status = 'PAUSED' \
         local chest = put('wooden-chest', 6.5, 0.5) rec.built[chest.unit_number] = chest mod('parts').bind(rec.id, goal, chest) \
         assert(mod('parts').of_goal(chest.unit_number), 'the chest isn\\'t the goal\\'s part') \
         e.insert{name = 'transport-belt', count = 1} local at = {x = 6.5, y = 0.5} \
         local steps = mod('autopilot_footprint').clear_way(rec, {{action = 'place', item = 'transport-belt', x = at.x, y = at.y, exact = true}}, {{'transport-belt', {position = at}}}) \
         local said = {} for _, st in ipairs(steps) do said[#said + 1] = st.action end J.start(rec, 'steps', {steps = steps}) storage.events = {} \
         storage.t_chest = chest rcon.print(table.concat(said, ', '))",
    )
    .await?;
    println!("  goalchest, the steps clear_way gave: {v}");
    order_over(server).await?;
    let out = until(
        server,
        "the steps job",
        3600,
        "rcon.print(not rec.job and (storage.t_chest.valid and 'left' or 'picked up') or '')",
    )
    .await?;
    lua(server, "storage.goals = {} rcon.print(1)").await?;
    Ok(out)
}

/// A frozen floor on Aquilo, ghosts of a heating tower and a machine beside it, their items in the pack.
pub(super) async fn cold_paste(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() local a = game.planets.aquilo.surface or game.planets.aquilo.create_surface() \
         a.request_to_generate_chunks({0, 0}, 3) a.force_generate_chunk_requests() \
         local t = {} for x = -30, 30 do for y = -30, 30 do t[#t + 1] = {name = 'ice-platform', position = {x, y}} end end a.set_tiles(t) \
         for _, v in ipairs(t) do v.name = 'concrete' end a.set_tiles(t) \
         for _, x in pairs(a.find_entities_filtered{area = {{-30, -30}, {30, 30}}}) do if x.type ~= 'character' then x.destroy() end end \
         e.teleport({-12, 0}, a) s = e.surface e.clear_items_inside() e.insert{name = 'heating-tower', count = 1} e.insert{name = 'assembling-machine-1', count = 1} \
         s.create_entity{name = 'entity-ghost', inner_name = 'heating-tower', position = {0.5, 0.5}, force = f} \
         s.create_entity{name = 'entity-ghost', inner_name = 'assembling-machine-1', position = {3.5, 0.5}, force = f} \
         storage.events = {} rcon.print(1)",
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool("build_ghosts", js!({"x": 2, "y": 0, "radius": 10}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    let up = lua(
        server,
        "rcon.print(s.count_entities_filtered{name = 'heating-tower'} .. ' ' .. s.count_entities_filtered{name = 'assembling-machine-1'})",
    )
    .await?;
    println!("  coldpaste: towers and machines standing: {up}; {ended}");
    lua(server, "e.teleport({0, 0}, game.surfaces[1]) rcon.print(1)").await?;
    let cold = ended.contains("freez") || ended.contains("heat source");
    Ok(match (up.as_str(), cold) {
        ("1 1", true) => "built, says cold".to_string(),
        ("1 1", false) => "built, says nothing".to_string(),
        ("1 0", true) => "skipped".to_string(),
        (u, _) => format!("towers and machines {u}: {ended}"),
    })
}

/// 200 machines built on a cold floor, the job at its end, at the end of its ghosts and out of time: how often `stays_warm` is asked
/// in one tick (counted, not timed).
pub(super) async fn cold_many(server: &Server) -> R<String> {
    let v = json(
        server,
        "local a = game.planets.aquilo.surface or game.planets.aquilo.create_surface() a.request_to_generate_chunks({0, 0}, 3) a.force_generate_chunk_requests() \
         local t = {} for x = -45, 45 do for y = -45, 45 do t[#t + 1] = {name = 'ice-platform', position = {x, y}} end end a.set_tiles(t) \
         for _, v in ipairs(t) do v.name = 'concrete' end a.set_tiles(t) \
         for _, x in pairs(a.find_entities_filtered{area = {{-45, -45}, {45, 45}}}) do if x.type ~= 'character' then x.destroy() end end \
         local made = {} for i = 0, 199 do local m = a.create_entity{name = 'assembling-machine-1', position = {-38.5 + (i % 20) * 4, -18.5 + math.floor(i / 20) * 4}, force = f} assert(m) made[#made + 1] = m end \
         local S = mod('knowledge.site') local asked, warm = 0, S.stays_warm S.stays_warm = function(...) asked = asked + 1 return warm(...) end \
         local ghost = a.create_entity{name = 'entity-ghost', inner_name = 'stone-furnace', position = {40, 40}, force = f} assert(ghost) \
         local cover = J.robots_cover J.robots_cover = function() return true end \
         local out = {} for _, x in ipairs({{game.tick}, {-100000000}, {game.tick, true}}) do local started, robots = x[1], x[2] \
           local job = {kind = 'ghosts', todo = robots and {{ghost = ghost, name = 'stone-furnace'}} or {}, index = 1, built = {['assembling-machine-1'] = 200}, skipped = {}, cant = {}, tries = {}, requests = {}, mined = {}, made = made, started = started, by_hand = not robots} \
           local most, ticks, result = 0, 0, nil repeat asked = 0 result = J.kinds.ghosts.tick(rec, job) ticks = ticks + 1 most = math.max(most, asked) until result or ticks > 100 \
           local said = helpers.table_to_json(result or {}) \
           out[#out + 1] = {most = most, said = said:find('and 199 more', 1, true) ~= nil and (not robots or said:find('\"left_to_robots\":1', 1, true) ~= nil)} end \
         S.stays_warm, J.robots_cover = warm, cover ghost.destroy() for _, m in ipairs(made) do m.destroy() end rcon.print(helpers.table_to_json(out))",
    )
    .await?;
    println!("  coldmany, at the end of the ghosts, out of time and handed to robots: {v}");
    let fine = |x: &serde_json::Value| {
        x["most"].as_u64().is_some_and(|m| m > 0 && m <= 20) && x["said"] == true
    };
    Ok(if fine(&v[0]) && fine(&v[1]) && fine(&v[2]) {
        "20 a tick".to_string()
    } else {
        format!("{v}")
    })
}

/// The order for the ghosts round x = 6, played to its end: how it ended.
async fn ghosts_ordered(server: &Server) -> R<String> {
    let sent = server
        .game("test-app")
        .tool("build_ghosts", js!({"x": 6, "y": 0, "radius": 4}))
        .await?;
    if !sent.ok {
        return Ok(sent.error.clone());
    }
    order_over(server).await
}

/// A ghost by a nest on a map whose mods take what is built there (`util.keep_out` stood in for, with an enemy wall as the nest).
pub(super) async fn nest_ghost(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() local U = mod('core.util') t_keep = U.keep_out U.keep_out = function() return 29, {'wall'} end \
         local w = s.create_entity{name = 'stone-wall', position = {20.5, 0.5}, force = 'enemy'} assert(w) \
         e.insert{name = 'stone-furnace', count = 1} s.create_entity{name = 'entity-ghost', inner_name = 'stone-furnace', position = {6, 0}, force = f} \
         storage.events = {} rcon.print(1)",
    )
    .await?;
    let ended = ghosts_ordered(server).await?;
    let left = lua(
        server,
        "mod('core.util').keep_out = t_keep t_keep = nil \
         rcon.print(s.count_entities_filtered{name = 'stone-furnace'} .. ' ' .. e.get_item_count('stone-furnace'))",
    )
    .await?;
    println!("  nestghost: furnaces standing and in the pack: {left}; {ended}");
    Ok(
        match (left.as_str(), ended.contains("remove what I build")) {
            ("0 1", true) => "refused".to_string(),
            ("1 0", _) => "built".to_string(),
            _ => format!("{left}: {ended}"),
        },
    )
}

/// Unarmed, a faster biter ahead whose bites on the run home are more than the body can take, a loaded turret behind, a row of ghosts:
/// the order ends once, turned back, as one that failed. (A medium one doesn't turn an order.)
pub(super) async fn turned_back(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() e.insert{name = 'wooden-chest', count = 50} e.get_inventory(defines.inventory.character_guns).clear() \
         e.get_inventory(defines.inventory.character_ammo).clear() put('gun-turret', -20, 0).insert{name = 'firearm-magazine', count = 20} \
         for i = 0, 39 do s.create_entity{name = 'entity-ghost', inner_name = 'wooden-chest', position = {4.5 + i * 2, 0.5}, force = f} end \
         local biter = s.create_entity{name = 'behemoth-biter', position = {90, 0}, force = 'enemy'} biter.disabled_by_script = true \
         storage.events = {} rcon.print(1)",
    )
    .await?;
    let sent = server
        .game("test-app")
        .tool("build_ghosts", js!({"x": 44, "y": 0, "radius": 50}))
        .await?;
    let ended = if sent.ok {
        order_over(server).await?
    } else {
        sent.error.clone()
    };
    println!("  turnedback: {ended}");
    lua(server, "for _, x in pairs(s.find_entities_filtered{force = 'enemy'}) do x.destroy() end rcon.print(1)").await?;
    Ok(
        match (
            ended.contains("Turned back") && ended.contains("ghosts left"),
            ended.matches("job_").count(),
        ) {
            (true, 1) if ended.contains("job_failed") => "failed once".to_string(),
            _ if ended.contains("job_done") => "done".to_string(),
            _ => ended,
        },
    )
}

/// A wall put on a ghost: whether the order names it.
pub(super) async fn walled_ghost(server: &Server) -> R<String> {
    lua(
        server,
        "clean_scene() e.insert{name = 'stone-furnace', count = 1} \
         put('stone-wall', 6.5, 0.5) \
         s.create_entity{name = 'entity-ghost', inner_name = 'stone-furnace', position = {6, 0}, force = f} storage.events = {} rcon.print(1)",
    )
    .await?;
    let ended = ghosts_ordered(server).await?;
    println!("  wallghost: {ended}");
    Ok(
        if ended.contains("in the way: stone-wall (x 6 to 7, y 0 to 1)") {
            "named".to_string()
        } else if ended.contains("something is in the way") {
            "not named".to_string()
        } else {
            ended
        },
    )
}
