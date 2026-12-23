//! A player's steam net as pipe_net reads it: what its machines make and take, what an added machine needs, and the joint.
use crate::R;
use crate::check;
use crate::planets::World;
use crate::suites::util::tpl;
use serde_json::{Value, json};

use super::tool;

// A desiccation furnace at work piped to two steam assemblers, on ground of its own.
const BUILD: &str = r##"local s = game.surfaces["lignumis"] local x, y = 300, 300
s.request_to_generate_chunks({x, y}, 2) s.force_generate_chunk_requests()
for _, e in pairs(s.find_entities_filtered{area = {{x - 20, y - 20}, {x + 30, y + 20}}}) do e.destroy() end
local tiles = {} for tx = x - 20, x + 30 do for ty = y - 20, y + 20 do tiles[#tiles + 1] = {name = "landfill", position = {tx, ty}} end end s.set_tiles(tiles)
local function put(n, px, py) return s.create_entity{name = n, position = {px, py}, force = "player"} end
local fur = put("desiccation-furnace", x, y)
local c = fur.get_fluid_box_pipe_connections(1)[1].target_position
for i = 0, 4 do put("gold-pipe", c.x + i, c.y) end
put("steam-assembling-machine", c.x + 6, c.y) put("steam-assembling-machine", c.x + 9, c.y)
local r = game.forces.player.recipes["moist-stromatolite-remnant-desiccation"] local was = r.enabled r.enabled = true
fur.get_fuel_inventory().insert{name = "coal", count = 50}
fur.get_inventory(defines.inventory.crafter_input).insert{name = "moist-stromatolite-remnant", count = 100}
rcon.print(helpers.table_to_json({x = c.x, y = c.y, was = was}))"##;

pub(super) async fn check_pipe_net(w: &World<'_>) -> R<String> {
    let case = "planets/steam-net";
    let at: Value = serde_json::from_str(&w.lua(BUILD).await?).map_err(|e| e.to_string())?;
    let read = async |count: u32| -> R<Value> {
        let r = w
            .server
            .raw(
                "planet-lignumis",
                "test_pipe_net",
                json!({"surface": "lignumis", "position": at, "radius": 20, "fluid": "steam", "machine": "steam-assembling-machine", "count": count}),
            )
            .await?;
        check!(case, r["ok"] == json!(true), "test_pipe_net ({r})");
        Ok(r["nets"][0].clone())
    };
    let n = |v: &Value| v.as_f64().unwrap_or(-1.0);
    let mut net = read(2).await?;
    // (The furnace takes a moment to light: a net with nothing in it isn't one to join.)
    for _ in 0..60 {
        if n(&net["made"]) > 0.0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        net = read(2).await?;
    }
    // 200 steam in 12 s; a 25 kW assembler on 165 steam takes 25/30 a second.
    check!(
        case,
        (n(&net["made"]) - 200.0 / 12.0).abs() < 0.01,
        "made ({net})"
    );
    check!(
        case,
        (n(&net["taken"]) - 2.0 * 25.0 / 30.0).abs() < 0.01,
        "taken ({net})"
    );
    check!(
        case,
        (n(&net["added"]) - 2.0 * 25.0 / 30.0).abs() < 0.01,
        "added ({net})"
    );
    check!(
        case,
        net["spares"] == json!(true) && net["joint"].is_object(),
        "spare and a joint ({net})"
    );
    let many = read(13).await?;
    check!(
        case,
        many["spares"] == json!(false),
        "13 more are more than it spares ({many})"
    );
    // (Its own ground and recipe put back: the rest of the suite runs on this world.)
    w.lua(&format!(
        r#"for _, e in pairs(game.surfaces["lignumis"].find_entities_filtered{{area = {{{{280, 280}}, {{330, 320}}}}, force = "player"}}) do e.destroy() end game.forces.player.recipes["moist-stromatolite-remnant-desiccation"].enabled = {} rcon.print("")"#,
        at["was"] == json!(true)
    ))
    .await?;
    Ok(
        "steam net: 16.7/s made, 1.7 taken, a joint beside its pipes, no spare for thirteen more"
            .into(),
    )
}

// A working net beside the engineer (furnace, pipes) with the column's parts in its pockets, and the two recipes' research.
const NET: &str = r##"__ai-engineer-nayfall__ local f = game.forces.player f.technologies["steam-science-pack"].research_recursive()
local rec = storage.engineers[0] local e = rec.entity local s = e.surface local x, y = math.floor(e.position.x) + 25.5, math.floor(e.position.y) + 0.5
s.request_to_generate_chunks({x, y}, 3) s.force_generate_chunk_requests()
for _, q in pairs(s.find_entities_filtered{area = {{x - 10, y - 25}, {x + 40, y + 25}}}) do if q ~= e then q.destroy() end end
local t = {} for tx = math.floor(x) - 10, math.floor(x) + 40 do for ty = math.floor(y) - 25, math.floor(y) + 25 do t[#t + 1] = {name = "landfill", position = {tx, ty}} end end s.set_tiles(t)
local function put(n, px, py) return s.create_entity{name = n, position = {px, py}, force = f} end
local fur = put("desiccation-furnace", x + 14.5, y + 0.5) local c = fur.get_fluid_box_pipe_connections(1)[1].target_position
for i = 0, 6 do put("gold-pipe", c.x + i, c.y) end
fur.get_fuel_inventory().insert{name = "coal", count = 100}
fur.get_inventory(defines.inventory.crafter_input).insert{name = "moist-stromatolite-remnant", count = 200}
for n, k in pairs({["steam-assembling-machine"] = 4, ["gold-pipe"] = 30, ["burner-inserter"] = 10, ["wooden-chest"] = 6, ["stone-furnace"] = 4, coal = 100, ["gold-ore"] = 200, ["gold-plate"] = 60, wood = 100}) do e.get_main_inventory().insert{name = n, count = k} end
rcon.print(helpers.table_to_json({x = c.x, y = c.y}))"##;

// The goal's column as it stands: its packs, the joint, the pipes around the net and what the engineer said.
const SEEN: &str = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local s = rec.entity.surface local g
for _, x in pairs(storage.goals[0].list) do if x.id == @ID@ then g = x end end
local out = {status = g.status, reason = g.reason or "", laid = false, packs = 0, pipes = s.count_entities_filtered{name = "gold-pipe", position = @AT@, radius = 40}}
local P = g.block and g.block.piped if P then out.laid = P.laid == true out.run = #P.run out.joint = P.run[#P.run] end
for _, c in pairs(s.find_entities_filtered{name = "wooden-chest", position = @AT@, radius = 60}) do out.packs = out.packs + c.get_inventory(defines.inventory.chest).get_item_count("steam-science-pack") end
local said = {} for _, l in ipairs(rec.auto and rec.auto.log or {}) do said[#said + 1] = l.text end out.said = table.concat(said, " | ")
rcon.print(helpers.table_to_json(out))"##;

/// Leaves its world changed: only check_supply follows it.
pub(super) async fn check_pipe_join(w: &World<'_>) -> R<String> {
    let case = "planets/steam-join";
    tool(w, "stop", json!({})).await?;
    let at: Value = serde_json::from_str(&w.lua(NET).await?).map_err(|e| e.to_string())?;
    let lua_at = format!("{{x = {}, y = {}}}", at["x"], at["y"]);
    let tick = async || -> R<u64> {
        w.lua("rcon.print(game.tick)")
            .await?
            .parse()
            .map_err(|_| "no tick".to_string())
    };
    // (The furnace takes a moment to light: a net with nothing in it isn't one to join.)
    let lit = tick().await? + 3600;
    loop {
        let r = w
            .server
            .raw(
                "planet-lignumis",
                "test_pipe_net",
                json!({"surface": "lignumis", "position": at, "radius": 20, "fluid": "steam", "machine": "steam-assembling-machine"}),
            )
            .await?;
        if r["nets"][0]["made"].as_f64().unwrap_or(0.0) > 0.0 {
            break;
        }
        let far = w
            .lua(&format!(
                r#"__ai-engineer-nayfall__ local e = storage.engineers[0].entity local o = game.forces.player.get_spawn_position(e.surface) rcon.print(helpers.table_to_json({{e.position, o, {lua_at}}}))"#
            ))
            .await?;
        check!(
            case,
            tick().await? < lit,
            "the net makes steam ({r}; {far})"
        );
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    // A plan's pipes come out of a brought pile like its other parts: a gap for its one piped machine and the longest run.
    let held = w
        .lua(r#"__ai-engineer-nayfall__ local rec = storage.engineers[0] local pipe = mod('piped_column').pipe_item(rec.entity.force)
local g = {kit = {inserter = "burner-inserter", chest = "wooden-chest"}, trace = {}, rate = 6, made = 0, item = "steam-science-pack", surface = "lignumis", force = "player", status = "ACTIVE"}
mod('outside').planned(rec, g, {raw = {{item = pipe, rate = 1, outside = true}}, recipes = {{machine = "steam-assembling-machine", count = 1}}})
rcon.print(g.outside.parts[pipe] or 0)"#)
        .await?;
    check!(
        case,
        held == "9",
        "the column's pipes are counted as its parts ({held})"
    );
    let goal = tool(
        w,
        "goal",
        json!({"item": "steam-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(
        case,
        goal["result"]["status"] == json!("ACTIVE"),
        "a line with spare: the goal starts ({goal})"
    );
    let id = goal["result"]["id"].to_string();
    let until = async |what: &str, minutes: u64, ok: &dyn Fn(&Value) -> bool| -> R<Value> {
        let end = tick().await? + minutes * 3600;
        loop {
            let seen = w.lua(&tpl(SEEN, &[("ID", &id), ("AT", &lua_at)])).await?;
            let v: Value =
                serde_json::from_str(&seen).map_err(|e| format!("[{case}] {e}: {seen}"))?;
            if ok(&v) {
                return Ok(v);
            }
            check!(case, tick().await? < end, "{what} ({v})");
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    };
    let n = |v: &Value| v.as_i64().unwrap_or(-1);
    let built = until("packs from the joined column", 15, &|v| n(&v["packs"]) > 0).await?;
    // Theirs are 7; ours one in the gap and the run.
    check!(
        case,
        built["laid"] == json!(true) && n(&built["pipes"]) == 8 + n(&built["run"]),
        "one gap pipe and one run ({built})"
    );
    check!(
        case,
        built["said"]
            .as_str()
            .unwrap_or("")
            .contains(": 1.67 of about 16.7 a second to spare."),
        "said, with what is taken and spare ({built})"
    );
    // A second goal reads the line with the first column's two assemblers already on it.
    let now = w
        .server
        .raw(
            "planet-lignumis",
            "test_pipe_net",
            json!({"surface": "lignumis", "position": at, "radius": 20, "fluid": "steam", "machine": "steam-assembling-machine"}),
        )
        .await?;
    check!(
        case,
        (now["nets"][0]["taken"].as_f64().unwrap_or(-1.0) - 2.0 * 25.0 / 30.0).abs() < 0.01,
        "the first column's draw is counted ({now})"
    );
    w.lua(r##"for _, x in pairs(game.surfaces["lignumis"].find_entities_filtered{name = "desiccation-furnace", force = "player"}) do x.destroy() end rcon.print("")"##).await?;
    until("the dry line is said", 5, &|v| {
        v["said"].as_str().unwrap_or("").contains("has run short")
    })
    .await?;
    w.lua(&format!(
        r##"for _, x in pairs(game.surfaces["lignumis"].find_entities_filtered{{name = "gold-pipe", position = {{{}, {}}}, radius = 0.4}}) do x.destroy() end rcon.print("")"##,
        built["joint"]["x"], built["joint"]["y"]
    ))
    .await?;
    let cut = until("a removed joint blocks the goal", 5, &|v| {
        v["status"] == json!("BLOCKED")
    })
    .await?;
    check!(
        case,
        cut["reason"].as_str().unwrap_or("").contains("taken out")
            && n(&cut["pipes"]) == n(&built["pipes"]) - 1,
        "not laid again ({cut})"
    );
    Ok("steam join: packs from a joined line, a dry line said, a removed joint left out".into())
}

// No line of theirs: the join case's machines and pipes gone, a furnace and the column's parts in the pockets.
const BARE: &str = r##"__ai-engineer-nayfall__ local f = game.forces.player f.recipes["moist-stromatolite-remnant-desiccation"].enabled = true
local rec = storage.engineers[0] local e = rec.entity local s = e.surface
for _, q in pairs(s.find_entities_filtered{force = f, name = {"gold-pipe", "steam-assembling-machine", "desiccation-furnace", "wooden-chest", "stone-furnace", "burner-inserter"}}) do q.destroy() end
local inv = e.get_main_inventory() inv.clear()
for n, k in pairs({["desiccation-furnace"] = 1, ["steam-assembling-machine"] = 4, ["gold-pipe"] = 30, ["burner-inserter"] = 10, ["wooden-chest"] = 6, ["stone-furnace"] = 4, coal = 100, ["gold-ore"] = 200, ["gold-plate"] = 60, ["moist-stromatolite-remnant"] = 100, wood = 100}) do inv.insert{name = n, count = k} end
rcon.print("")"##;

// What the supplied column stands as: its furnace, pipes, packs and by-product.
const SUPPLIED: &str = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local s = rec.entity.surface local g
for _, x in pairs(storage.goals[0].list) do if x.id == @ID@ then g = x end end
local function n(name) return s.count_entities_filtered{name = name, force = "player"} end
local out = {status = g.status, reason = g.reason or "", supply = g.block and g.block.supply and true or false, furnaces = n("desiccation-furnace"), pipes = n("gold-pipe"), packs = 0, peat = 0}
for _, c in pairs(s.find_entities_filtered{name = "wooden-chest", force = "player"}) do local i = c.get_inventory(defines.inventory.chest) out.packs = out.packs + i.get_item_count("steam-science-pack") out.peat = out.peat + i.get_item_count("peat") end
rcon.print(helpers.table_to_json(out))"##;

/// The last Lignumis case: with no line to join, the column has a steam supply of its own.
pub(super) async fn check_supply(w: &World<'_>) -> R<String> {
    let case = "planets/steam-supply";
    tool(w, "stop", json!({})).await?;
    let old = w
        .lua(r#"__ai-engineer-nayfall__ for _, x in pairs(storage.goals[0].list) do if x.item == "steam-science-pack" and x.status ~= "CANCELLED" then rcon.print(x.id) return end end rcon.print("")"#)
        .await?;
    if !old.is_empty() {
        tool(w, "goal", json!({"action": "cancel", "id": old})).await?;
    }
    w.lua(BARE).await?;
    // (The `stop` above holds automatic crafting until the owner asks again, as their next message does.)
    w.lua(r#"__ai-engineer-nayfall__ mod('crafts').resume(storage.engineers[0])"#)
        .await?;
    let goal = tool(
        w,
        "goal",
        json!({"item": "steam-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(
        case,
        goal["result"]["status"] == json!("ACTIVE"),
        "no line: the goal starts with its own steam ({goal})"
    );
    let id = goal["result"]["id"].to_string();
    let tick = async || -> R<u64> {
        w.lua("rcon.print(game.tick)")
            .await?
            .parse()
            .map_err(|_| "no tick".to_string())
    };
    let end = tick().await? + 15 * 3600;
    loop {
        let seen = w.lua(&tpl(SUPPLIED, &[("ID", &id)])).await?;
        let v: Value = serde_json::from_str(&seen).map_err(|e| format!("[{case}] {e}: {seen}"))?;
        let n = |k: &str| v[k].as_i64().unwrap_or(-1);
        if n("packs") > 0 && n("peat") > 0 {
            // One gap between its two steam assemblers, one above the furnace.
            check!(
                case,
                v["supply"] == json!(true) && n("furnaces") == 1 && n("pipes") == 2,
                "one furnace, two pipes ({v})"
            );
            break;
        }
        check!(
            case,
            tick().await? < end,
            "packs and peat from the supplied column ({v})"
        );
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    Ok("steam supply: packs from a column with its own furnace, its peat in a chest".into())
}
