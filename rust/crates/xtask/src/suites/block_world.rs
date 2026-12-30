//! Shared by the block suites: a block planned by production/block_plan.lua and block_shape.lua, drawn as text, built in a
//! world with its bus lines fed, and measured.
use super::util::{list, modj, modl};
use crate::server::Server;
use crate::{R, check};
use serde_json::{Value, json};

const T: &str = "block";

/// Leaves the planner only the first assembling machine, as the owner builds.
pub const FIRST_MACHINE: &str = "local f = game.forces.player for name, p in pairs(prototypes.get_entity_filtered{{filter = 'type', type = 'assembling-machine'}}) do local i = p.items_to_place_this and p.items_to_place_this[1] \
    if i and name ~= 'assembling-machine-1' and f.recipes[i.name] then f.recipes[i.name].enabled = false end end rcon.print('{}')";

/// Lua that makes `spec` for `goal` from a bus of `bus`, on plain belts and small poles, with the inserters `can` (a Lua
/// function of the item name) allows.
pub fn spec_lua(goal: &str, bus: &[&str], can: &str) -> String {
    let bus: Vec<String> = bus.iter().map(|t| format!("['{t}'] = true")).collect();
    format!(
        "local P, Sh = mod('block_plan'), mod('block_shape') local pole = prototypes.entity['small-electric-pole'] \
         local spec, unfit = P.spec{{item = '{goal}', bus = {{{bus}}}, force = game.forces.player, surface = game.surfaces[1], center = {{x = 0, y = 0}}, belt = 'transport-belt', can = {can}, \
           pole = {{name = pole.name, w = 1, h = 1, supply = pole.get_supply_area_distance('normal'), wire = pole.get_max_wire_distance('normal')}}}} ",
        bus = bus.join(", ")
    )
}

/// The block's tiles as text: machines by their item's letter, inserters i (long-handed L, fast f), belts by direction.
pub fn drawing(block: &Value) -> String {
    let n = |v: &Value| v.as_i64().unwrap_or(0);
    let (w, h) = (n(&block["w"]), n(&block["h"]));
    let mut grid = vec![vec!['.'; w.max(1) as usize + 1]; h as usize + 4];
    let mut legend: Vec<(char, String, i64)> = vec![];
    for e in list(&block["entities"]) {
        let (x, y, dir) = (n(&e["x"]), n(&e["y"]), n(&e["dir"]) as usize);
        let mark = match e["kind"].as_str().unwrap_or("") {
            "machine" => {
                let item = e["item"].as_str().unwrap_or("?").to_string();
                match legend.iter_mut().find(|(_, i, _)| *i == item) {
                    Some(found) => {
                        found.2 += 1;
                        found.0
                    }
                    None => {
                        let c = (b'A' + legend.len() as u8) as char;
                        legend.push((c, item, 1));
                        c
                    }
                }
            }
            "inserter" => match e["fact"]["name"].as_str() {
                Some("long-handed-inserter") => 'L',
                Some("fast-inserter") => 'f',
                _ => 'i',
            },
            "belt" => ['^', '>', 'v', '<'][dir % 4],
            "pole" => 'p',
            "chest" => '#',
            _ => '?',
        };
        for i in x..x + e["w"].as_i64().unwrap_or(1) {
            for j in y..y + e["h"].as_i64().unwrap_or(1) {
                if let Some(cell) = grid.get_mut(j as usize).and_then(|r| r.get_mut(i as usize)) {
                    *cell = mark;
                }
            }
        }
    }
    let mut out = String::from("     01234567890123\n");
    for (y, row) in grid.iter().enumerate().skip(1) {
        if row.iter().any(|&c| c != '.') {
            out.push_str(&format!(
                "{y:3}  {}\n",
                row.iter().collect::<String>().trim_end_matches('.')
            ));
        }
    }
    for (c, item, count) in legend {
        out.push_str(&format!("     {c} = {item} x{count}\n"));
    }
    out
}

/// Builds `storage.block` with its top left at (100, 0) of nauvis on the force's power, its branches fed, and measures what
/// reaches the chest, in items a second.
pub async fn built(server: &Server) -> R<f64> {
    modj(
        server,
        "local s = game.surfaces[1] local f = game.forces.player local b = storage.block local ox, oy = 100, 0 storage.chests = {} \
         s.request_to_generate_chunks({ox, oy + 40}, 5) s.force_generate_chunk_requests() \
         for _, e in pairs(s.find_entities_filtered{area = {{ox - 10, oy - 10}, {ox + 30, oy + 90}}}) do if e.type ~= 'character' then e.destroy() end end \
         local t = {} for x = ox - 10, ox + 30 do for y = oy - 10, oy + 90 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) \
         if not s.has_global_electric_network then s.create_global_electric_network() end \
         local function make(t) t.force = f return assert(s.create_entity(t), 'not placed: ' .. t.name .. ' at ' .. serpent.line(t.position)) end \
         make{name = 'electric-energy-interface', position = {ox - 8, oy - 8}} \
         local name = {belt = 'transport-belt', chest = 'steel-chest'} \
         for _, e in ipairs(b.entities) do local p = {ox + e.x + (e.w or 1) / 2, oy + e.y + (e.h or 1) / 2} \
           local m = make{name = name[e.kind] or e.name or e.fact.name, position = p, direction = (e.kind == 'belt' or e.kind == 'inserter') and e.dir * 4 or 0} \
           if e.kind == 'machine' then m.set_recipe(e.step.recipe) end if e.kind == 'chest' then storage.chests = storage.chests or {} table.insert(storage.chests, m) end end \
         storage.block_machines = s.find_entities_filtered{type = 'assembling-machine', area = {{ox, oy}, {ox + 20, oy + 90}}} \
         for _, src in ipairs(b.sources) do local c = make{name = 'infinity-chest', position = {ox + src.x + 0.5, oy - 0.5}} c.set_infinity_container_filter(1, {name = src.item, count = 100, mode = 'at-least', index = 1}) \
           make{name = 'loader-1x1', position = {ox + src.x + 0.5, oy + 0.5}, direction = defines.direction.south, type = 'output'} end \
         game.speed = 30 rcon.print('{}')",
    )
    .await?;
    let read = async || -> R<(i64, f64)> {
        let v = modj(server, "local n = 0 for _, c in ipairs(storage.chests) do for _, x in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do n = n + x.count end end rcon.print(helpers.table_to_json({tick = game.tick, n = n}))").await?;
        Ok((
            v["tick"].as_i64().unwrap_or(0),
            v["n"].as_f64().unwrap_or(0.0),
        ))
    };
    let until = async |tick: i64| -> R<()> {
        server
            .until("the game to run on", 300.0, async || {
                Ok((read().await?.0 >= tick).then_some(()))
            })
            .await
    };
    // (Settled four minutes, then watched four: a pack machine makes five every forty seconds.)
    until(read().await?.0 + 14400).await?;
    modj(server, "storage.finished = {} for i, m in ipairs(storage.block_machines) do storage.finished[i] = m.products_finished end rcon.print('{}')").await?;
    let first = read().await?;
    until(first.0 + 14400).await?;
    let last = read().await?;
    let busy = modj(server, &format!("local out = {{}} for i, m in ipairs(storage.block_machines) do local r = m.get_recipe() local full = m.crafting_speed / r.energy * {} / 60 \
        out[r.name] = out[r.name] or {{}} table.insert(out[r.name], math.floor(100 * (m.products_finished - storage.finished[i]) / full + 0.5)) end rcon.print(helpers.table_to_json(out))", last.0 - first.0)).await?;
    println!("machines' share of full speed over the window, %: {busy}");
    modj(server, "game.speed = 1 rcon.print('{}')").await?;
    Ok((last.1 - first.1) * 60.0 / (last.0 - first.0) as f64)
}

/// Plans, draws, checks and builds the block for `goal`; returns (planned, measured) items a second.
pub async fn shaped(server: &Server, goal: &str, bus: &[&str], can: &str) -> R<(f64, f64)> {
    shaped_at(server, goal, bus, can, None)
        .await
        .map(|x| (x.0, x.1))
}

/// Lua that asks the spec of `spec_lua` for `rate` items a second.
pub fn asked(rate: Option<f64>) -> String {
    rate.map_or_else(String::new, |r| {
        format!("if spec then spec.rate = {r} end ")
    })
}

/// `shaped` at an asked rate; also returns the block.
pub async fn shaped_at(
    server: &Server,
    goal: &str,
    bus: &[&str],
    can: &str,
    rate: Option<f64>,
) -> R<(f64, f64, Value)> {
    let block = modj(
        server,
        &format!(
            "{} {}local block, why, draft if spec then local prof = helpers.create_profiler() block, why, draft = Sh.plan(spec) prof.stop() storage.prof = prof else why = unfit end \
             storage.block = block rcon.print(helpers.table_to_json(block or {{why = why and mod('words.init').say(why), draft = draft}}))",
            spec_lua(goal, bus, can),
            asked(rate)
        ),
    )
    .await?;
    if !block["draft"].is_null() {
        println!("refused:\n{}", drawing(&block["draft"]));
    }
    check!(
        T,
        block["why"].is_null(),
        "{goal} can't be planned: {}",
        block["why"]
    );
    let cost = modl(
        server,
        "rcon.print({'', storage.prof or ''}) storage.prof = nil",
    )
    .await?;
    let planned = block["rate"].as_f64().unwrap_or(0.0);
    let count = |kind: &str| {
        list(&block["entities"])
            .iter()
            .filter(|e| e["kind"] == json!(kind))
            .count()
    };
    println!(
        "\n{goal}: {planned:.3}/s, {} by {} tiles, {} machines, {} inserters, {} belts, {} poles; limit {} ({:.3}/s there); planned in {}{}",
        block["w"],
        block["h"],
        count("machine"),
        count("inserter"),
        count("belt"),
        count("pole"),
        block["limit"]["what"],
        block["limit"]["capacity"].as_f64().unwrap_or(0.0),
        cost.trim(),
        block["instead_of"]
            .as_object()
            .map(|x| format!(
                "; the default rate would need {} final machines: {}",
                x["count"], x["why"]
            ))
            .unwrap_or_default()
    );
    print!("{}", drawing(&block));
    let measured = built(server).await?;
    println!("built and fed: {measured:.3}/s");
    Ok((planned, measured, block))
}
