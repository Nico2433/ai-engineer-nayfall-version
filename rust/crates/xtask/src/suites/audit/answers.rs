//! What a tool answers is what was done: each a call through the tool, on the mod's own answer.
use super::case;
use crate::R;
use crate::server::Server;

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
