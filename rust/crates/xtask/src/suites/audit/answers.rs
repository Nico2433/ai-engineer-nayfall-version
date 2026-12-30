//! What a tool answers is what was done: each a call through the tool, on the mod's own answer.
use super::super::util::modl;
use super::{case, wanted};
use crate::server::Server;
use crate::{R, check};

/// An empty patch of ground at y 30 with the engineer on it, holding nothing; `run(name, args)` gives what the tool said, or its refusal.
const PATCH: &str = "local T = mod('tools') \
    for _, o in pairs(s.find_entities_filtered{area = {{-24, 20}, {24, 50}}}) do if o ~= e then o.destroy() end end \
    pcall(T.run, 0, 'stop', {crafting = true}) rec.starter, rec.held_order, storage.goals = nil, nil, {} e.clear_items_inside() e.teleport({0, 30}) \
    local function run(n, a) local ok, r = pcall(T.run, 0, n, a) if ok then return r end return type(r) == 'table' and tostring(r.message) or tostring(r) end ";

pub(super) async fn cases(server: &Server) -> R<()> {
    // A machine that doesn't make the recipe: the game takes set_recipe without a word, so `place` and the insert job (the mod's own
    // callers give it a recipe) ask first.
    case(
        server,
        "recipe_refused",
        &format!(
            "{PATCH}e.insert{{name = 'assembling-machine-1', count = 2}} e.insert{{name = 'iron-plate', count = 5}} \
            local r = run('place', {{item = 'assembling-machine-1', x = 4.5, y = 30.5, recipe = 'steel-plate'}}) \
            assert(type(r) == 'string' and r:find('make steel-plate', 1, true) and r:find('electric-furnace', 1, true), 'place: ' .. serpent.line(r)) \
            local m = put('assembling-machine-1', -3.5, 30.5) \
            local ok, why = pcall(mod('jobs').start, rec, 'insert', {{x = -3.5, y = 30.5, item = 'iron-plate', count = 1, recipe = 'iron-plate'}}) \
            assert(not ok and tostring(why.message):find('make iron-plate', 1, true), 'insert: ' .. serpent.line(why)) \
            local proto = mod('core.proto') \
            assert(not proto.set_recipe(m, 'steel-plate') and m.get_recipe() == nil, 'read back: none') \
            assert(proto.set_recipe(m, 'iron-gear-wheel'), 'read back: set')"
        ),
    )
    .await?;

    // `clear` takes only what its filters name, as `cancel` does.
    case(
        server,
        "clear_filter",
        &format!(
            "{PATCH}for _, m in ipairs({{put('iron-chest', 4.5, 30.5), put('stone-furnace', 7, 31), put('tree-01', -5.5, 30.5)}}) do m.order_deconstruction(f) end \
            local function takes(a) a.action, a.x, a.y, a.radius = 'clear', 0, 30, 12 local r = run('deconstruct', a) \
              local n = type(r) == 'table' and r.started and #rec.job.targets or 0 run('stop', {{}}) return n end \
            assert(takes({{}}) == 3, 'everything marked') \
            assert(takes({{name = 'iron-chest'}}) == 1, 'by name') \
            assert(takes({{type = 'furnace'}}) == 1, 'by type') \
            assert(takes({{trees = false}}) == 2, 'trees left')"
        ),
    )
    .await?;

    // `blueprint` with by_hand true walks and builds although robots cover the ghosts.
    case(
        server,
        "blueprint_hand",
        &format!(
            "{PATCH}local port = put('roboport', -10, 40) port.get_inventory(defines.inventory.roboport_robot).insert{{name = 'construction-robot', count = 5}} \
            put('small-electric-pole', -7.5, 40.5) local power = put('electric-energy-interface', -5, 40) power.power_production, power.electric_buffer_size, power.energy = 1e6, 1e9, 1e9 \
            put('storage-chest', -7.5, 36.5).insert{{name = 'wooden-chest', count = 5}} \
            local inv = e.get_main_inventory() inv.insert{{name = 'blueprint'}} local bp = inv.find_item_stack('blueprint') \
            bp.set_blueprint_entities{{{{entity_number = 1, name = 'wooden-chest', position = {{0.5, 0.5}}}}}} bp.label = 'one' \
            local r = run('blueprint', {{action = 'build', name = 'one', x = 3, y = 40, by_hand = true}}) \
            assert(type(r) == 'table' and type(r.started) == 'string' and rec.job, serpent.line(r)) run('stop', {{}}) port.destroy()"
        ),
    )
    .await?;

    // Never two buildings of one fast-replace group on a spot: a better one replaces (recipe, contents, direction kept), a worse one
    // only when somebody named it for that spot, another's never.
    case(
        server,
        "one_building",
        &format!(
            "{PATCH}local B = mod('build_site') \
            local function make(n, x, o, force) e.insert{{name = n}} local p, _, why = B.create(e, {{name = n, position = {{x, 30.5}}, force = force}}, n, o) return p, why and mod('words.init').say(why) end \
            local function there(x) local out = {{}} for _, o in pairs(s.find_entities_filtered{{area = {{{{x - 0.2, 30.3}}, {{x + 0.2, 30.7}}}}, force = {{f, 'neutral', 'enemy'}}}}) do \
              if o ~= e and o.type ~= 'item-entity' then out[#out + 1] = o.name end end return table.concat(out, ' ') end \
            put('fast-inserter', -8.5, 30.5) local p, why = make('inserter', -8.5) \
            assert(not p and why:find('better', 1, true) and there(-8.5) == 'fast-inserter', 'worse, unasked: ' .. there(-8.5)) \
            p = make('inserter', -8.5, {{asked = true}}) assert(p and there(-8.5) == 'inserter', 'worse, asked: ' .. there(-8.5)) \
            local old = put('inserter', -6.5, 30.5) old.direction = defines.direction.east \
            p = make('fast-inserter', -6.5, {{keep_direction = true}}) assert(p and there(-6.5) == 'fast-inserter' and p.direction == defines.direction.east, 'better: ' .. there(-6.5)) \
            put('medium-electric-pole', -4.5, 30.5) p = make('small-electric-pole', -4.5) assert(not p and there(-4.5) == 'medium-electric-pole', 'pole: ' .. there(-4.5)) \
            local chest = put('wooden-chest', -2.5, 30.5) chest.insert{{name = 'coal', count = 7}} p = make('iron-chest', -2.5) \
            assert(p and there(-2.5) == 'iron-chest' and p.get_item_count('coal') == 7, 'contents: ' .. there(-2.5)) \
            put('fast-transport-belt', 0.5, 30.5) p = make('transport-belt', 0.5) assert(not p and there(0.5) == 'fast-transport-belt', 'belt: ' .. there(0.5)) \
            put('transport-belt', 2.5, 30.5) e.insert{{name = 'splitter'}} p = B.create(e, {{name = 'splitter', position = {{3, 30.5}}}}, 'splitter') \
            assert(p and there(2.5) == 'splitter', 'splitter over a belt: ' .. there(2.5)) \
            put('inserter', 4.5, 30.5).force = 'enemy' p = make('fast-inserter', 4.5, {{asked = true}}) assert(not p and there(4.5) == 'inserter', 'another force: ' .. there(4.5)) \
            local m = put('assembling-machine-1', 9.5, 30.5) m.set_recipe('iron-gear-wheel') p = make('assembling-machine-2', 9.5) \
            assert(p and there(9.5) == 'assembling-machine-2' and p.get_recipe().name == 'iron-gear-wheel', 'recipe: ' .. there(9.5)) \
            put('pipe-to-ground', 11.5, 30.5) p, why = make('pipe', 11.5) \
            assert(not p and why:find('another kind', 1, true) and there(11.5) == 'pipe-to-ground', 'another kind: ' .. there(11.5) .. ' ' .. tostring(why)) \
            p = make('pipe', 11.5, {{asked = true}}) assert(p and there(11.5) == 'pipe', 'another kind, asked: ' .. there(11.5)) \
            local util = mod('core.util') \
            put('iron-chest', -10.5, 30.5) assert(not util.can_build(s, f, 'wooden-chest', {{x = -10.5, y = 30.5}}, 0), 'a better one keeps the spot') \
            put('wooden-chest', -12.5, 30.5) assert(util.can_build(s, f, 'iron-chest', {{x = -12.5, y = 30.5}}, 0), 'a worse one of ours makes way') \
            local proto = prototypes.entity['inserter'] \
            local fays = {{name = 'inserter', type = 'inserter', prototype = proto, force = f, position = {{x = 13.5, y = 30.5}}, direction = 0, \
              quality = {{name = 'normal'}}, last_user = {{name = 'fay', index = 9}}}} \
            local fake = {{find_entities_filtered = function() return {{fays}} end}} \
            local function ask(o) return B.in_place(fake, {{name = 'fast-inserter', position = fays.position, force = f}}, 'normal', o) end \
            local r, no = ask({{rec = rec}}) no = no and mod('words.init').say(no) assert(not r and no:find(\"is fay's\", 1, true), 'whose: ' .. tostring(no)) \
            assert(ask({{rec = rec, asked = true}}), 'asked by name, as mine') \
            storage.grants = storage.grants or {{}} local before = storage.grants[rec.id] storage.grants[rec.id] = {{[9] = true}} \
            r = ask({{rec = rec}}) storage.grants[rec.id] = before assert(r, 'who may use me: theirs may be worked')"
        ),
    )
    .await?;
    // The spot check and the build give one answer: free exactly where the build goes in. A turret of another quality stands there.
    case(
        server,
        "same_answer",
        &format!(
            "{PATCH}local util, B = mod('util'), mod('build_site') local bad, x = {{}}, -22.5 \
            for _, t in ipairs({{{{'inserter', 'fast-inserter', true}}, {{'fast-inserter', 'inserter', false}}, {{'wooden-chest', 'iron-chest', true}}, {{'iron-chest', 'wooden-chest', false}}, \
                {{'transport-belt', 'splitter', true}}, {{'fast-transport-belt', 'splitter', true}}, {{'underground-belt', 'splitter', false}}, {{'pipe-to-ground', 'pipe', false}}, \
                {{'fast-transport-belt', 'transport-belt', false}}, {{'medium-electric-pole', 'small-electric-pole', false}}}}) do \
              x = x + 3 local two = t[2] == 'splitter' and 0.5 or 0 local at = {{x = x, y = 40.5 + two}} \
              local old = put(t[1], x, 40.5) if two > 0 then old.direction = defines.direction.east end e.insert{{name = t[2]}} \
              local dir = two > 0 and 1 or 0 \
              local said = util.can_build(s, f, t[2], at, dir) \
              local m, _, why = B.create(e, {{name = t[2], position = at, direction = dir * 4}}, t[2], {{rec = rec}}) local built = m ~= nil why = why and mod('words.init').say(why) \
              if said ~= t[3] or built ~= t[3] then bad[#bad + 1] = t[2] .. ' on ' .. t[1] .. ': free ' .. tostring(said) .. ', built ' .. tostring(built) .. ' ' .. tostring(why) end \
            end assert(#bad == 0, table.concat(bad, '; '))"
        ),
    )
    .await?;
    case(
        server,
        "other_quality",
        &format!(
            "{PATCH}if not script.active_mods['quality'] then return end local util, B = mod('util'), mod('build_site') \
            s.create_entity{{name = 'gun-turret', position = {{4, 40}}, force = f, quality = 'legendary'}} e.insert{{name = 'gun-turret'}} \
            assert(not util.can_build(s, f, 'gun-turret', {{x = 4, y = 40}}, 0), 'a legendary turret keeps its spot') \
            local m, _, why = B.create(e, {{name = 'gun-turret', position = {{4, 40}}}}, 'gun-turret', {{rec = rec}}) why = why and mod('words.init').say(why) \
            assert(not m and why:find('legendary', 1, true), 'built over it: ' .. tostring(why)) \
            assert(s.count_entities_filtered{{name = 'gun-turret', quality = 'legendary'}} == 1, 'swapped')"
        ),
    )
    .await?;
    asked_by_name(server).await?;

    // `memory` get by the role it asks for, and `queue cancel` without an id.
    case(
        server,
        "asked_for",
        &format!(
            "{PATCH}put('wooden-chest', 4.5, 30.5) run('memory', {{action = 'chest', x = 4.5, y = 30.5, role = 'kit'}}) \
            local r = run('memory', {{action = 'get', role = 'kit'}}) assert(type(r) == 'table', 'get by role: ' .. serpent.line(r)) \
            r = run('queue', {{action = 'cancel'}}) assert(type(r) == 'string' and r:find('needs id', 1, true), 'cancel: ' .. serpent.line(r))"
        ),
    )
    .await
}

/// A person's `place`, and a `place` step, put a worse building over a better one: one stands there afterwards, and the result says so.
async fn asked_by_name(server: &Server) -> R<()> {
    if !wanted("asked_by_name") {
        return Ok(());
    }
    for (tool, args) in [
        ("place", "{item = 'stone-furnace', x = 5, y = 31}"),
        (
            "steps",
            "{steps = {{action = 'place', item = 'stone-furnace', x = 5, y = 31}}}",
        ),
    ] {
        let start = format!(
            "local rec = storage.engineers[0] local e = rec.entity local s = e.surface {PATCH}\
            s.create_entity{{name = 'steel-furnace', position = {{5, 31}}, force = e.force}} e.insert{{name = 'stone-furnace'}} \
            local r = run('{tool}', {args}) rcon.print(type(r) == 'table' and 'ok' or r)"
        );
        let out = modl(server, &start).await?;
        check!("audit", out.trim() == "ok", "asked_by_name {tool}: {out}");
        let mut out = String::new();
        for _ in 0..100 {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            out = modl(server, "local rec = storage.engineers[0] local e = rec.entity if rec.job then rcon.print('busy') return end \
                local n = {} for _, o in pairs(e.surface.find_entities_filtered{area = {{4.5, 30.5}, {5.5, 31.5}}, type = 'furnace'}) do n[#n + 1] = o.name end rcon.print(table.concat(n, ' '))").await?;
            if out.trim() != "busy" {
                break;
            }
        }
        check!(
            "audit",
            out.trim() == "stone-furnace",
            "asked_by_name {tool}: {out}"
        );
    }
    println!("ok asked_by_name");
    Ok(())
}
