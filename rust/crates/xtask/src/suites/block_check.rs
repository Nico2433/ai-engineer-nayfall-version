//! production/block_rates.lua and block_check.lua on the owner's modpack (Krastorio 2): red science planned from its recipes,
//! and the owner's own red block checked, as drawn and with its limiting inserter changed. Needs the owner's mods folder and
//! blueprint; skipped without the blueprint.
use super::util::modj;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const T: &str = "block-check";
const BLUEPRINT: &str = ".local/runs/references/owner-designs/2026-12-22-main-bus/red-science.bp";

/// Red science as Krastorio 2 has it, plates from the bus: the default rate and its machines.
const PLANNED: &str = "local F, R = mod('block_facts'), mod('block_rates') local f = game.forces.player local steps = {} \
    local function add(item) if steps[item] or item == 'iron-plate' or item == 'copper-plate' then return end \
      local s = F.step(item, item, 'assembling-machine-1', f) steps[item] = s for _, i in ipairs(s.ins) do add(i.name) end end \
    add('automation-science-pack') local plan = {product = 'automation-science-pack', steps = steps} \
    local rate = assert(R.rate(plan, {})) local made, takes, total = R.counts(plan, rate) \
    rcon.print(helpers.table_to_json({rate = rate, made = made, takes = takes, total = total}))";

/// Green science the same way (printed: the shape's input).
const GREEN: &str = "local F, R = mod('block_facts'), mod('block_rates') local f = game.forces.player local steps = {} local recipes = {} \
    local function add(item) if steps[item] or item == 'iron-plate' or item == 'copper-plate' then return end \
      local r = f.recipes[item] if not r then return end local m = 'assembling-machine-1' \
      local s = F.step(item, item, m, f) steps[item] = s recipes[item] = {s.ins, s.yield, s.per_s} for _, i in ipairs(s.ins) do add(i.name) end end \
    add('logistic-science-pack') local plan = {product = 'logistic-science-pack', steps = steps} \
    local rate = assert(R.rate(plan, {})) local made, takes, total = R.counts(plan, rate) \
    rcon.print(helpers.table_to_json({rate = rate, made = made, takes = takes, total = total, recipes = recipes}))";

/// The standing block in `storage.area` as block_check reads it, the two bus lines feeding it.
const CHECK: &str = "local s = game.surfaces[1] local F, C = mod('block_facts'), mod('block_check') \
    local found = s.find_entities_filtered{force = game.forces.player, area = storage.area} local o \
    for _, e in ipairs(found) do if e.type ~= 'character' then local x = math.floor(e.position.x - e.prototype.tile_width / 2 + 0.5) local y = math.floor(e.position.y - e.prototype.tile_height / 2 + 0.5) \
      o = o and {x = math.min(o.x, x), y = math.min(o.y, y)} or {x = x, y = y} end end \
    local block = {goal = 'automation-science-pack', entities = {}, sources = {{x = 0, y = 2, item = 'iron-plate'}, {x = 2, y = 3, item = 'copper-plate'}}} \
    for _, e in ipairs(found) do block.entities[#block.entities + 1] = F.entity(e, o) end \
    local got = C.check(block) \
    if got.limit then for _, e in ipairs(block.entities) do if e.x == got.limit.x and e.y == got.limit.y then got.limit.is = e.kind == 'inserter' and e.fact.name or e.kind \
      if e.kind == 'inserter' then local to = s.find_entities_filtered{position = {o.x + e.x + 0.5 - (e.dir == 1 and 1 or e.dir == 3 and -1 or 0), o.y + e.y + 0.5}, type = 'transport-belt'} got.limit.drops_on_belt = to[1] ~= nil \
        local from = s.find_entities_filtered{position = {o.x + e.x + 0.5 + (e.dir == 1 and 1 or e.dir == 3 and -1 or 0), o.y + e.y + 0.5}, type = 'assembling-machine'}[1] \
        got.limit.takes_from = from and from.get_recipe().name end end end end \
    got.entities = #block.entities rcon.print(helpers.table_to_json(got))";

/// The inserter that takes the card machine's cards: made `name`, or given a twin on the free tile below, powered by a pole of its own.
const CHANGE: &str = "local s = game.surfaces[1] local card = s.find_entities_filtered{type = 'assembling-machine', area = storage.area} \
    local m for _, e in ipairs(card) do if e.get_recipe() and e.get_recipe().name == 'kr-blank-tech-card' then m = e end end \
    local i = assert(s.find_entities_filtered{type = 'inserter', position = {m.position.x + 2, m.position.y - 1}, radius = 0.6}[1], 'no inserter beside the card machine') ";

/// Plans a block for `goal` with block_shape, `taken` coming from the bus, on assembling-machine-1 with plain belts, small
/// poles and every inserter at no stack research. Returns it (also in `storage.block`), or {why}.
pub fn shape_lua(goal: &str, taken: &[&str]) -> String {
    let taken: Vec<String> = taken.iter().map(|t| format!("['{t}'] = true")).collect();
    format!(
        "local F, Sh = mod('block_facts'), mod('block_shape') local f = game.forces.player local steps = {{}} local taken = {{{taken}}} \
         local function add(item) if steps[item] or taken[item] then return end local s = F.step(item, item, 'assembling-machine-1', f) steps[item] = s for _, i in ipairs(s.ins) do add(i.name) end end \
         add('{goal}') local pole = prototypes.entity['small-electric-pole'] \
         local spec = {{goal = '{goal}', plan = {{product = '{goal}', steps = steps}}, left = {{}}, inserters = F.inserters(f, function(n) return n ~= 'stack-inserter' and n ~= 'bulk-inserter' end), \
           lane = F.lane_rate(prototypes.entity['transport-belt'].belt_speed), machines = {{['assembling-machine-1'] = F.machine('assembling-machine-1')}}, \
           pole = {{name = pole.name, w = 1, h = 1, supply = pole.get_supply_area_distance('normal'), wire = pole.get_max_wire_distance('normal')}}}} \
         local prof = helpers.create_profiler() local block, why, draft = Sh.plan(spec) prof.stop() storage.block, storage.prof = block, prof \
         rcon.print(helpers.table_to_json(block or {{why = why, draft = draft}}))",
        taken = taken.join(", ")
    )
}

/// The block's tiles as text: machines by their item's letter, inserters i (long-handed L, fast f), belts by direction.
pub fn drawing(block: &Value) -> String {
    let n = |v: &Value| v.as_i64().unwrap_or(0);
    let (w, h) = (n(&block["w"]), n(&block["h"]));
    let mut grid = vec![vec!['.'; w.max(1) as usize + 1]; h as usize + 4];
    let mut legend: Vec<(char, String)> = vec![];
    for e in super::util::list(&block["entities"]) {
        let (x, y, dir) = (n(&e["x"]), n(&e["y"]), n(&e["dir"]) as usize);
        let mark = match e["kind"].as_str().unwrap_or("") {
            "machine" => {
                let item = e["item"].as_str().unwrap_or("?").to_string();
                match legend.iter().find(|(_, i)| *i == item) {
                    Some((c, _)) => *c,
                    None => {
                        let c = (b'A' + legend.len() as u8) as char;
                        legend.push((c, item));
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
    let mut out = String::from("     0123456789012345\n");
    for (y, row) in grid.iter().enumerate().skip(1) {
        if row.iter().any(|&c| c != '.') {
            out.push_str(&format!(
                "{y:3}  {}\n",
                row.iter().collect::<String>().trim_end_matches('.')
            ));
        }
    }
    for (c, item) in legend {
        out.push_str(&format!("     {c} = {item}\n"));
    }
    out
}

/// Builds `storage.block` with its top left at (100, 0) of nauvis on the force's power, its branches fed, and measures what
/// reaches the chest, in items a second.
pub async fn built(server: &Server) -> R<f64> {
    modj(
        server,
        "local s = game.surfaces[1] local f = game.forces.player local b = storage.block local ox, oy = 100, 0 \
         s.request_to_generate_chunks({ox, oy + 30}, 4) s.force_generate_chunk_requests() \
         for _, e in pairs(s.find_entities_filtered{area = {{ox - 10, oy - 10}, {ox + 30, oy + 80}}}) do if e.type ~= 'character' then e.destroy() end end \
         local t = {} for x = ox - 10, ox + 30 do for y = oy - 10, oy + 80 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) \
         if not s.has_global_electric_network then s.create_global_electric_network() end \
         local function make(t) t.force = f return assert(s.create_entity(t), 'not placed: ' .. t.name .. ' at ' .. serpent.line(t.position)) end \
         make{name = 'electric-energy-interface', position = {ox - 8, oy - 8}} \
         local name = {belt = 'transport-belt', chest = 'steel-chest'} \
         for _, e in ipairs(b.entities) do local p = {ox + e.x + (e.w or 1) / 2, oy + e.y + (e.h or 1) / 2} \
           local m = make{name = name[e.kind] or e.name or e.fact.name, position = p, direction = (e.kind == 'belt' or e.kind == 'inserter') and e.dir * 4 or 0} \
           if e.kind == 'machine' then m.set_recipe(e.step.recipe) end if e.kind == 'chest' then storage.chest = m end end \
         for _, src in ipairs(b.sources) do local c = make{name = 'infinity-chest', position = {ox + src.x + 0.5, oy - 0.5}} c.set_infinity_container_filter(1, {name = src.item, count = 100, mode = 'at-least', index = 1}) \
           make{name = 'loader-1x1', position = {ox + src.x + 0.5, oy + 0.5}, direction = defines.direction.south, type = 'output'} end \
         game.speed = 30 rcon.print('{}')",
    )
    .await?;
    let read = async || -> R<(i64, f64)> {
        let v = modj(server, "local n = 0 for _, x in ipairs(storage.chest.get_inventory(defines.inventory.chest).get_contents()) do n = n + x.count end rcon.print(helpers.table_to_json({tick = game.tick, n = n}))").await?;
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
    until(read().await?.0 + 14400).await?;
    // (What each machine finished over the window says which one holds the block back.)
    modj(server, "storage.finished = {} for i, m in ipairs(game.surfaces[1].find_entities_filtered{type = 'assembling-machine', area = {{100, 0}, {130, 80}}}) do storage.finished[i] = {m, m.products_finished} end rcon.print('{}')").await?;
    let first = read().await?;
    until(first.0 + 14400).await?;
    let last = read().await?;
    let busy = modj(server, &format!("local out = {{}} for _, f in ipairs(storage.finished) do local m, n = f[1], f[2] local r = m.get_recipe() local k = r.name local full = m.crafting_speed / r.energy * {} / 60 \
        out[k] = out[k] or {{}} table.insert(out[k], math.floor(100 * (m.products_finished - n) / full + 0.5)) end rcon.print(helpers.table_to_json(out))", last.0 - first.0)).await?;
    println!("machines' share of full speed over the window, %: {busy}");
    modj(server, "game.speed = 1 rcon.print('{}')").await?;
    Ok((last.1 - first.1) * 60.0 / (last.0 - first.0) as f64)
}

/// Plans, draws, checks and builds the block for `goal`; returns (planned, measured) items a second.
pub async fn shaped(server: &Server, goal: &str, taken: &[&str]) -> R<(f64, f64)> {
    let block = modj(server, &shape_lua(goal, taken)).await?;
    if !block["draft"].is_null() {
        println!("refused:\n{}", drawing(&block["draft"]));
    }
    check!(
        T,
        block["why"].is_null(),
        "{goal} can't be planned: {}",
        block["why"]
    );
    let cost = super::util::modl(
        server,
        "rcon.print({'', storage.prof or ''}) storage.prof = nil",
    )
    .await?;
    let planned = block["rate"].as_f64().unwrap_or(0.0);
    let machines = super::util::list(&block["entities"])
        .iter()
        .filter(|e| e["kind"] == json!("machine"))
        .count();
    let used = super::util::list(&block["entities"])
        .iter()
        .filter(|e| e["kind"] == json!("inserter"))
        .count();
    println!(
        "\n{goal}: {planned:.2}/s, {} by {} tiles, {machines} machines, {used} inserters, limit {} ({}); planned in {}{}",
        block["w"],
        block["h"],
        block["limit"]["what"],
        block["limit"]["capacity"],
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
    println!("built and fed: {measured:.2}/s");
    Ok((planned, measured))
}

async fn check_block(server: &Server) -> R<Value> {
    modj(server, CHECK).await
}

fn about(v: &Value, to: f64) -> bool {
    (v.as_f64().unwrap_or(-1.0) - to).abs() < 0.01
}

pub async fn run() -> R<()> {
    let text = std::fs::read_to_string(root().join(BLUEPRINT))
        .or_else(|_| std::fs::read_to_string(root().join("../..").join(BLUEPRINT)));
    let Ok(text) = text else {
        println!("(the owner's blueprint isn't here: skipped)");
        return Ok(());
    };
    with_session(T, async |s: &Session| {
        let mut o = StartOptions::port(ports::BLOCK_CHECK);
        o.mods = ["Krastorio2", "Krastorio2Assets", "Krastorio2MenuSimulations", "flib"]
            .map(String::from)
            .to_vec();
        s.server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            modj(server, "local s = game.surfaces[1] s.peaceful_mode = true game.forces.player.research_all_technologies() \
                 local f = game.forces.player f.inserter_stack_size_bonus = 0 f.bulk_inserter_capacity_bonus = 0 f.belt_stack_size_bonus = 0 \
                 s.request_to_generate_chunks({0, 0}, 4) s.force_generate_chunk_requests() \
                 local t = {} for x = -60, 60 do for y = -60, 60 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) \
                 for _, e in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if e.type ~= 'character' then e.destroy() end end rcon.print('{}')").await?;

            let plan = modj(server, PLANNED).await?;
            println!("red science planned: {plan}");
            check!(T, about(&plan["rate"], 1.25), "the default rate fills the card machine: {plan}");
            check_eq!(T, plan["total"], json!(15), "10 science and 5 part machines: {plan}");
            check_eq!(T, plan["made"]["automation-science-pack"]["machines"], json!(10), "{plan}");

            println!("green science planned: {}", modj(server, GREEN).await?);

            let built = modj(
                server,
                &format!(
                    "local s = game.surfaces[1] local inv = game.create_inventory(1) inv[1].set_stack{{name = 'blueprint'}} inv[1].import_stack('{}') \
                     local n = 0 for _, g in ipairs(inv[1].build_blueprint{{surface = s, force = game.forces.player, position = {{0, 0}}, build_mode = defines.build_mode.forced, skip_fog_of_war = true}}) do \
                       local p = g.position storage.area = storage.area or {{{{p.x, p.y}}, {{p.x, p.y}}}} local a = storage.area \
                       a[1][1], a[1][2], a[2][1], a[2][2] = math.min(a[1][1], p.x), math.min(a[1][2], p.y), math.max(a[2][1], p.x), math.max(a[2][2], p.y) g.revive() n = n + 1 end \
                     inv.destroy() \
                     for _, e in ipairs(s.find_entities_filtered{{type = 'underground-belt', area = storage.area}}) do if e.belt_to_ground_type == 'input' and not e.underground_belt_neighbour then e.destroy() end end \
                     rcon.print(helpers.table_to_json({{n = n, area = storage.area}}))",
                    text.trim()
                ),
            )
            .await?;
            println!("the owner's red block built: {built}");

            let drawn = check_block(server).await?;
            println!("as drawn: {drawn}");
            check!(T, about(&drawn["rate"], 50.0 / 60.0), "0.83/s as drawn: {drawn}");
            check!(T, drawn["limit"]["takes_from"] == json!("kr-blank-tech-card") && drawn["limit"]["is"] == json!("inserter"), "limited by the card machine's inserter: {drawn}");

            modj(server, &format!("{CHANGE} local at, dir = i.position, i.direction i.destroy() assert(s.create_entity{{name = 'fast-inserter', position = at, direction = dir, force = 'player'}}) rcon.print('{{}}')")).await?;
            let fast = check_block(server).await?;
            println!("with a fast inserter there: {fast}");
            check!(T, about(&fast["rate"], 1.25), "1.25/s with a fast one: {fast}");

            modj(server, &format!("{CHANGE} local at, dir = i.position, i.direction i.destroy() assert(s.create_entity{{name = 'inserter', position = at, direction = dir, force = 'player'}}) assert(s.create_entity{{name = 'inserter', position = {{at.x, at.y + 1}}, direction = dir, force = 'player'}}) assert(s.create_entity{{name = 'small-electric-pole', position = {{at.x, at.y + 2}}, force = 'player'}}) rcon.print('{{}}')")).await?;
            let two = check_block(server).await?;
            println!("with a second basic one beside it: {two}");
            check!(T, about(&two["rate"], 1.25), "1.25/s with two (the owner measured 1.21): {two}");

            // Research alone: the one inserter is no longer the limit.
            modj(server, &format!("{CHANGE} local twin = s.find_entities_filtered{{type = 'inserter', position = {{i.position.x, i.position.y + 1}}, radius = 0.4}}[1] twin.destroy() game.forces.player.inserter_stack_size_bonus = 2 rcon.print('{{}}')")).await?;
            let later = check_block(server).await?;
            println!("as drawn, after the stack research: {later}");
            check!(T, about(&later["rate"], 1.25), "the research alone lifts it: {later}");

            // What can't work says so: an input line taken away.
            modj(server, "local s = game.surfaces[1] \
                for _, e in ipairs(s.find_entities_filtered{name = 'long-handed-inserter', area = storage.area}) do e.destroy() break end rcon.print('{}')").await?;
            let broken = check_block(server).await?;
            println!("with a bus inserter gone: {broken}");
            check!(T, broken["errors"][0].as_str().is_some_and(|x| x.contains("nothing brings")), "a missing input is named: {broken}");

            // The same block planned by block_shape, built and measured.
            modj(server, "game.forces.player.inserter_stack_size_bonus = 0 for _, e in pairs(game.surfaces[1].find_entities_filtered{area = storage.area}) do if e.type ~= 'character' then e.destroy() end end rcon.print('{}')").await?;
            let (planned, measured) = shaped(server, "automation-science-pack", &["iron-plate", "copper-plate"]).await?;
            check!(T, about(&json!(planned), 1.25), "red planned at 1.25/s: {planned}");
            // (The card machine runs full, so the last pack machine stocks up only slowly: 0.96, the owner's 1.21 of 1.25.)
            check!(T, measured >= planned * 0.96, "red built gives {measured:.2}/s of {planned:.2} planned");
            // Green in this pack takes wood too, which the two-line bus doesn't carry, and three made parts.
            let green = modj(server, &shape_lua("logistic-science-pack", &["iron-plate", "copper-plate", "wood"])).await?;
            println!("green here: {}", green["why"]);

            println!("Block check test passed.");
            Ok(())
        })
        .await
    })
    .await
}
