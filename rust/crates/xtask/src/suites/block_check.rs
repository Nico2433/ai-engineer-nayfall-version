//! production/block_rates.lua and block_check.lua on the owner's modpack (Krastorio 2): red science planned from its recipes,
//! and the owner's own red block checked, as drawn and with its limiting inserter changed. Needs the owner's mods folder and
//! blueprint; skipped without the blueprint.
use super::block_world::{FIRST_MACHINE, shaped, shaped_at, spec_lua};
use super::util::{list, modj};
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
        crate::case::skip("block-check: the owner's blueprint", "it isn't here");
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
            // (The owner builds with the first assembling machine.)
            modj(server, FIRST_MACHINE).await?;
            let can = "function(n) return n == 'inserter' or n == 'long-handed-inserter' or n == 'fast-inserter' end";
            let bus = ["iron-plate", "copper-plate"];
            let (planned, measured) = shaped(server, "automation-science-pack", &bus, can).await?;
            check!(T, about(&json!(planned), 1.25), "red planned at 1.25/s: {planned}");
            // (The card machine runs full, so the last pack machine stocks up only slowly: 0.96, the owner's 1.21 of 1.25.)
            check!(T, measured >= planned * 0.96, "red built gives {measured:.2}/s of {planned:.2} planned");
            // Krastorio 2 alone has no circuit without wood: green from two lines of plates is refused, naming it.
            let green = modj(server, &format!("{} rcon.print(helpers.table_to_json({{why = unfit and mod('words.init').say(unfit)}}))", spec_lua("logistic-science-pack", &bus, can))).await?;
            println!("green on Krastorio 2 alone: {green}");
            check!(T, green["why"].as_str().is_some_and(|x| x.contains("takes wood")), "green needs wood here: {green}");

            // One final machine: its own inserter fills the chest, no belt for the product.
            let (planned, measured, block) = shaped_at(server, "automation-science-pack", &bus, can, Some(0.1)).await?;
            let of = |kind: &str| list(&block["entities"]).into_iter().filter(|e| e["kind"] == json!(kind)).collect::<Vec<_>>();
            let chests = of("chest");
            check!(T, chests.len() == 1 && chests[0]["x"] == json!(0), "one chest, beside the machine: {chests:?}");
            check!(T, of("belt").iter().all(|e| e["x"] != json!(0)), "no belt for the product");
            check!(T, measured >= planned * 0.9, "one machine built gives {measured:.3}/s of {planned:.3} planned");

            // The owner's sniper magazine: three items straight off the bus.
            let three = ["coal", "iron-plate", "copper-plate"];
            let (planned, measured) = shaped(server, "kr-anti-materiel-rifle-magazine", &three, can).await?;
            check!(T, measured >= planned * 0.95, "sniper magazines built give {measured:.3}/s of {planned:.3} planned");

            println!("Block check test passed.");
            Ok(())
        })
        .await
    })
    .await
}
