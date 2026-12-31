//! What the getting engine (`get_items`) has to know before refuelling can ask it like everybody else (docs/plans/one-owner.md). Each is
//! asked in one tick, in keep-fed's world with the autopilot off, and nothing it says is carried out.
use super::T;
use crate::server::Server;
use crate::suites::util::{modl, space_age};
use crate::{R, check};

/// No coal in the pack or the given chest; a burner drill of its own on coal at (x, y) with its chest holding `items`.
const PRELUDE: &str = "local s, rec = game.surfaces[1], storage.engineers[0] local e = rec.entity local f = e.force \
    mod('jobs').cancel(rec) e.teleport({0, 0}) e.remove_item{name = 'coal', count = 100000} storage.stock.remove_item{name = 'coal', count = 100000} \
    local made = {} local function own(m) mod('core.built').add(rec, m) rec.built = rec.built or {} rec.built[m.unit_number] = m made[#made + 1] = m return m end \
    local function drill_with_chest(x, y, items) \
      for i = -1, 0 do for j = -1, 0 do made[#made + 1] = s.create_entity{name = 'coal', position = {x + i + 0.5, y + j + 0.5}, amount = 100} end end \
      local d = own(s.create_entity{name = 'burner-mining-drill', position = {x, y}, direction = defines.direction.south, force = f}) \
      local c = own(s.create_entity{name = 'wooden-chest', position = d.drop_position, force = f}) \
      for name, n in pairs(items) do c.insert{name = name, count = n} end return d, c end \
    local function ask(item, n) rec.own_view = nil local a, why = mod('autopilot').get_items(rec, mod('autopilot_survey').survey(rec), {{item, n}}, 'case') \
      local out = {} for _, st in ipairs(a and a.args.steps or {}) do out[#out + 1] = st.action .. ' ' .. tostring(st.item) .. ' at ' .. st.x .. ',' .. st.y end \
      return #out > 0 and table.concat(out, '; ') or (a and (a.kind .. ' ' .. tostring(a.describe)) or tostring(why and mod('words.init').say(why))) end \
    local function forget() storage.fuel_items, storage.sources_seen, storage.fuel_for, storage.had_here = nil, nil, nil, {} end \
    local function bare() local kept = {} for _, r in ipairs(s.find_entities_filtered{type = {'resource', 'tree', 'simple-entity', 'fish'}}) do \
        local burns = r.type == 'tree' or r.type == 'fish' for _, p in ipairs(r.prototype.mineable_properties.products or {}) do local item = p.type == 'item' and prototypes.item[p.name] burns = burns or (item and item.fuel_value > 0) end \
        if burns then kept[#kept + 1] = {r.name, r.position, r.type == 'resource' and r.amount or nil} r.destroy() end end \
      for _, x in pairs(e.get_main_inventory().get_contents()) do if prototypes.item[x.name].fuel_value > 0 then e.remove_item{name = x.name, quality = x.quality, count = x.count} end end \
      forget() return function() for _, k in ipairs(kept) do s.create_entity{name = k[1], position = k[2], amount = k[3]} end forget() end end ";

const CLEANUP: &str = " for _, m in ipairs(made) do if m.valid then if m.unit_number and rec.built[m.unit_number] then mod('core.built').remove(rec, m.unit_number) rec.built[m.unit_number] = nil end m.destroy() end end \
    rec.own_view = nil storage.stock.insert{name = 'coal', count = 400} rcon.print(said)";

/// The engineer's own drill chest is a source.
const OWN_CHEST: &str = "local _, c = drill_with_chest(6, -4, {coal = 30}) local said = ask('coal', 20) .. ' | chest ' .. c.position.x .. ',' .. c.position.y ";

/// A take brings what was asked and nothing else: what else the drill dropped stays in its chest. (No drill of the base game drops
/// two things: what its resource yields besides is said here.)
const BYPRODUCT: &str = "local _, c = drill_with_chest(6, 4, {coal = 30, wood = 10}) \
    local sources = mod('sources') local was = sources.yield \
    sources.yield = function(name, item) if name == 'coal' and item == 'wood' then return 1, true end return was(name, item) end \
    local wood = e.get_item_count('wood') \
    mod('base_supply').take_out(rec, c, 'coal', 5, nil, 'work') sources.yield = was \
    local said = (e.get_item_count('wood') - wood) .. ' wood came, ' .. c.get_item_count('wood') .. ' left' \
    e.remove_item{name = 'wood', count = 10} e.remove_item{name = 'coal', count = 5} ";

/// A walk to the chests only for as many as asked for at least.
const LEAST: &str = "local _, c = drill_with_chest(6, -4, {coal = 6}) local a = mod('autopilot').get_items(rec, mod('autopilot_survey').survey(rec), {{'coal', 20}}, 'case', {least = 10}) \
    local said = a and a.kind or 'nothing' ";

/// A belt line's fuel feeder serves its fuel whatever it is, not only coal.
const FEEDER: &str = "local d = s.create_entity{name = 'burner-mining-drill', position = {8, 10}, force = f} made[#made + 1] = d \
    made[#made + 1] = s.create_entity{name = 'iron-ore', position = {8.5, 10.5}, amount = 100} \
    local b = s.create_entity{name = 'transport-belt', position = {12.5, 10.5}, force = f} made[#made + 1] = b \
    for i, p in ipairs({0.1, 0.4, 0.7}) do b.get_transport_line(1).insert_at(p, {name = 'solid-fuel', count = 1}) b.get_transport_line(2).insert_at(p, {name = 'solid-fuel', count = 1}) end \
    local list = mod('goals').list(rec.id) local n = #list \
    list[n + 1] = {id = 99, item = 'iron-plate', status = 'COMPLETE', origin = 'PLAYER', surface = 'nauvis', tasks = {}, trace = {}, line = {fuel = 'solid-fuel'}, \
      block = {belt = {drills = {}, outs = {}, feeder = {drills = {{position = d.position}}, belts = {{position = b.position}}}}}} \
    local ok, said = pcall(ask, 'solid-fuel', 4) list[n + 1] = nil said = tostring(said) ";

/// Stock lying in a given chest counts: for the cells' packs, and for whether a research has its packs.
const GIVEN_STOCK: &str = "local held, research = mod('cells').holding(rec, 'automation-science-pack'), mod('research_own') local n = 0 \
    for _, c in ipairs(held) do if c == storage.stock then n = 1 end end \
    local queue = {} for i, t in ipairs(f.research_queue) do queue[i] = t.name end f.research_queue = {} \
    e.remove_item{name = 'automation-science-pack', count = 100000} \
    local ok = research.queue(rec, f.technologies['logistic-science-pack']) f.research_queue = queue if rec.own_research then rec.own_research['logistic-science-pack'] = nil end \
    local said = n .. ' ' .. tostring(ok) ";

/// Keep-busy's storage is the chest itself, its own or given: not whatever iron chest stands on the noted spot later, nor one at the
/// same spot of another planet.
const STASH: &str = "local stash = mod('stash') local mine = own(s.create_entity{name = 'iron-chest', position = {-8.5, -8.5}, force = f}) \
    local noted = {stash = {{x = -8.5, y = -8.5, surface = s.index}}} local own_n = #stash.chests(rec, noted) \
    local away = #stash.chests(rec, {stash = {{x = -8.5, y = -8.5, surface = s.index + 1}}}) \
    mod('core.built').remove(rec, mine.unit_number) rec.built[mine.unit_number] = nil mine.destroy() \
    local theirs = s.create_entity{name = 'iron-chest', position = {-8.5, -8.5}, force = f} made[#made + 1] = theirs \
    local said = own_n .. ' ' .. away .. ' ' .. #stash.chests(rec, noted) ";

/// A ghost of a better quality gets its part from a chest of the engineer's own (the first steps of the job, in one tick).
const GHOST: &str = "if not (prototypes.quality.uncommon and prototypes.quality.uncommon.valid) then rcon.print('no quality') return end \
    local c = own(s.create_entity{name = 'iron-chest', position = {6.5, 8.5}, force = f}) c.insert{name = 'inserter', count = 3, quality = 'uncommon'} \
    local g = s.create_entity{name = 'entity-ghost', inner_name = 'inserter', quality = 'uncommon', position = {0.5, 4.5}, force = f} made[#made + 1] = g \
    local ok, err = pcall(function() return mod('tools').run(0, 'build_ghosts', {x = 1, y = 4, radius = 8}) end) \
    local job = rec.job \
    for _ = 1, 5 do if job and rec.job == job and not job.making then mod('jobs').tick() end end \
    local m = job and job.making local said = m and (m.kind .. ' ' .. tostring(m.target and m.target.unit_number == c.unit_number)) or serpent.line({ok, err, job and job.cant}, {comment = false, maxlevel = 3}) \
    mod('jobs').cancel(rec) ";

/// A machine an arm empties into another is not a source: it is already delivering. One nothing takes from is.
const ARM_FED: &str = "f.recipes['automation-science-pack'].enabled = true e.remove_item{name = 'iron-gear-wheel', count = 100000} \
    local function am(x, recipe) local m = own(s.create_entity{name = 'assembling-machine-1', position = {x, -14.5}, force = f}) m.set_recipe(recipe) return m end \
    local gears, packs = am(10.5, 'iron-gear-wheel'), am(14.5, 'automation-science-pack') gears.get_output_inventory().insert{name = 'iron-gear-wheel', count = 20} \
    local arm = s.create_entity{name = 'inserter', position = {12.5, -14.5}, direction = defines.direction.west, force = f} made[#made + 1] = arm \
    local function look() return ask('iron-gear-wheel', 5):find('take iron-gear-wheel', 1, true) and 'takes' or 'leaves' end \
    local fed = look() arm.destroy() local said = fed .. ' ' .. look() ";

/// What a player had it put away in a chest of its own stays there, until the chest has been emptied of it.
const PUT: &str = "e.remove_item{name = 'iron-gear-wheel', count = 100000} e.insert{name = 'iron-gear-wheel', count = 60} local c = own(s.create_entity{name = 'iron-chest', position = {6.5, 4.5}, force = f}) \
    mod('tools').run(0, 'insert', {item = 'iron-gear-wheel', count = 60, x = 6.5, y = 4.5}) for _ = 1, 30 do if rec.job then mod('jobs').tick() end end \
    local said = c.get_item_count('iron-gear-wheel') .. ' ' .. (ask('iron-gear-wheel', 20):find('take iron-gear-wheel', 1, true) and 'takes' or 'leaves') \
    c.remove_item{name = 'iron-gear-wheel', count = 60} ask('iron-gear-wheel', 20) c.insert{name = 'iron-gear-wheel', count = 60} \
    said = said .. ' ' .. (ask('iron-gear-wheel', 20):find('take iron-gear-wheel', 1, true) and 'takes' or 'leaves') mod('crafts').stop(rec) mod('crafts').resume(rec) mod('jobs').cancel(rec) ";

/// A chest of its own without a drill is a source near by as it is far off.
const NEAR_CHEST: &str = "local c = own(s.create_entity{name = 'iron-chest', position = {12.5, 0.5}, force = f}) c.insert{name = 'coal', count = 200} \
    local said = ask('coal', 20) == 'take coal at 12.5,0.5' and 'takes' or ask('coal', 20) ";

/// The last few coal in a chest of its own are taken where there is none to dig. (Here and below, "none" is nothing that burns or
/// grows or spoils into fuel: with trees standing the fuel is asked again and answers wood, with fish about spoilage.)
const LAST_COAL: &str = "local back = bare() \
    own(s.create_entity{name = 'iron-chest', position = {12.5, 0.5}, force = f}).insert{name = 'coal', count = 5} \
    own(s.create_entity{name = 'stone-furnace', position = {4, 8}, force = f}) storage.sources_seen = nil \
    local a = mod('autopilot_upkeep').maintenance(rec, mod('autopilot_survey').survey(rec), false) storage.sources_seen = nil \
    local st = a and a.args.steps and a.args.steps[1] local said = st and (st.action .. ' ' .. st.item) or (a and a.kind or 'nothing') \
    back() ";

/// Iron ore under the engineer's reach (plates are swept out of its furnaces where ore is), and a furnace of its own with `n` plates.
const FURNACE: &str = "for i = -4, 4 do for j = -4, 4 do made[#made + 1] = s.create_entity{name = 'iron-ore', position = {-20 + i + 0.5, -20 + j + 0.5}, amount = 1000} end end storage.sources_seen = nil \
    local function furnace(x, y, n) local m = own(s.create_entity{name = 'stone-furnace', position = {x, y}, force = f}) m.get_output_inventory().insert{name = 'iron-plate', count = n} return m end \
    e.remove_item{name = 'iron-plate', count = 100000} e.remove_item{name = 'iron-gear-wheel', count = 100000} storage.stock.remove_item{name = 'iron-plate', count = 100000} ";

/// What a walk would bring is weighed against crafting from what lies near, not only what is held.
const FAR_PLATES: &str = "local m = own(s.create_entity{name = 'assembling-machine-1', position = {-90.5, 8.5}, force = f}) m.set_recipe('iron-gear-wheel') m.get_output_inventory().insert{name = 'iron-gear-wheel', count = 1} \
    furnace(10, 8, 100) local got = ask('iron-gear-wheel', 10) storage.sources_seen = nil \
    local said = got:find('take iron-gear-wheel', 1, true) and got or got:find('take nil at', 1, true) and 'sweeps' or got ";

/// A furnace whose plates go onto a belt keeps them.
const BELT_FURNACE: &str = "furnace(-12, -8, 30) made[#made + 1] = s.create_entity{name = 'inserter', position = {-10.5, -8.5}, direction = defines.direction.west, force = f} \
    made[#made + 1] = s.create_entity{name = 'transport-belt', position = {-9.5, -8.5}, direction = defines.direction.east, force = f} \
    local got = ask('iron-plate', 20) storage.sources_seen = nil local said = got:find('take nil at', 1, true) and 'takes' or 'leaves' ";

/// Its own plates before the base's, with the base's production used.
const OWN_FIRST: &str = "local set = settings.global['ai-engineer-use-force-production'].value settings.global['ai-engineer-use-force-production'] = {value = true} \
    furnace(10, 8, 60) local got = ask('iron-plate', 50) settings.global['ai-engineer-use-force-production'] = {value = set} storage.sources_seen = nil \
    local said = got:find('take nil at', 1, true) and 'sweeps' or got ";

/// What the sweep doesn't empty is not left to it: a recycler is a furnace too.
const RECYCLER: &str = "e.remove_item{name = 'iron-gear-wheel', count = 100000} local r = own(s.create_entity{name = 'recycler', position = {9, 1}, force = f}) \
    local n = r.get_output_inventory().insert{name = 'iron-gear-wheel', count = 40} \
    local said = n .. ' ' .. (ask('iron-gear-wheel', 10):find('take iron-gear-wheel', 1, true) and 'takes' or 'leaves') ";

/// A better ghost's part comes from the nearest source that keeps nothing of it: not the machine that feeds another, nor the oldest.
const GHOST_SOURCE: &str = "if not (prototypes.quality.uncommon and prototypes.quality.uncommon.valid) then rcon.print('no quality') return end \
    local function chest(x, y) local c = own(s.create_entity{name = 'iron-chest', position = {x, y}, force = f}) c.insert{name = 'inserter', count = 3, quality = 'uncommon'} return c end \
    f.recipes['inserter'].enabled = true f.recipes['logistic-science-pack'].enabled = true chest(-60.5, 0.5) \
    local function am(x, recipe) local m = own(s.create_entity{name = 'assembling-machine-1', position = {x, 8.5}, force = f}) m.set_recipe(recipe) return m end \
    am(4.5, 'inserter').get_output_inventory().insert{name = 'inserter', count = 3, quality = 'uncommon'} am(8.5, 'logistic-science-pack') \
    made[#made + 1] = s.create_entity{name = 'inserter', position = {6.5, 8.5}, direction = defines.direction.west, force = f} \
    local c = chest(10.5, 0.5) made[#made + 1] = s.create_entity{name = 'entity-ghost', inner_name = 'inserter', quality = 'uncommon', position = {0.5, 4.5}, force = f} \
    pcall(function() mod('tools').run(0, 'build_ghosts', {x = 1, y = 4, radius = 3}) end) local job = rec.job \
    for _ = 1, 5 do if job and rec.job == job and not job.making then mod('jobs').tick() end end \
    local m = job and job.making local t = m and m.target local said = t and (t.unit_number == c.unit_number and 'near' or t.name .. ' ' .. t.position.x) or 'none' \
    mod('jobs').cancel(rec) ";

/// An order's insert into a chest its own drill fills closes nothing: what is in it is the drill's.
const FILLED: &str = "local _, c = drill_with_chest(6, -4, {coal = 30}) e.insert{name = 'coal', count = 5} \
    mod('tools').run(0, 'insert', {item = 'coal', count = 5, x = c.position.x, y = c.position.y}) for _ = 1, 30 do if rec.job then mod('jobs').tick() end end \
    local said = ask('coal', 20):find('take coal at ' .. c.position.x, 1, true) and 'takes' or 'leaves' mod('jobs').cancel(rec) e.remove_item{name = 'coal', count = 100000} ";

/// Chests of a save from before the record was kept: what lies where nothing fills counts as put away, but what burns.
const OLD_CHEST: &str = "e.remove_item{name = 'iron-gear-wheel', count = 100000} local c = own(s.create_entity{name = 'iron-chest', position = {6.5, 4.5}, force = f}) c.insert{name = 'iron-gear-wheel', count = 60} \
    local d = own(s.create_entity{name = 'iron-chest', position = {-6.5, 2.5}, force = f}) d.insert{name = 'coal', count = 30} mod('stash').mark_old(rec) \
    local said = (ask('iron-gear-wheel', 20):find('take iron-gear-wheel', 1, true) and 'takes' or 'leaves') .. ' ' .. (ask('coal', 20):find('take coal at ' .. d.position.x, 1, true) and 'takes' or 'leaves') \
    rec.put_away = nil mod('crafts').stop(rec) mod('crafts').resume(rec) ";

/// Far off too what was put away by order stays, and it says so instead of that none is left.
const FAR_PUT: &str = "local back = bare() \
    local c = own(s.create_entity{name = 'iron-chest', position = {110.5, 0.5}, force = f}) c.insert{name = 'coal', count = 100} rec.put_away = {[c.unit_number] = {chest = c, items = {coal = true}}} \
    own(s.create_entity{name = 'stone-furnace', position = {4, 8}, force = f}) local st = mod('autopilot').H.state(rec) local told = st.no_fuel_said st.no_fuel_said = nil st.news = nil storage.sources_seen = nil \
    local a = mod('autopilot_upkeep').maintenance(rec, mod('autopilot_survey').survey(rec), false) storage.sources_seen = nil \
    local said = (a and a.kind or 'nothing') .. ' ' .. ((st.news or ''):find('100 coal put in the chest', 1, true) and (st.news or ''):find('`take` takes it', 1, true) and 'said' or tostring(st.news)) \
    st.no_fuel_said = told rec.put_away = nil back() ";

/// What was put away on another surface isn't named: there is none left here.
const AWAY_PUT: &str = "local back = bare() \
    local o = game.create_surface('kit_case') local c = o.create_entity{name = 'iron-chest', position = {0.5, 0.5}, force = f} c.insert{name = 'coal', count = 100} rec.put_away = {[c.unit_number] = {chest = c, items = {coal = true}}} \
    own(s.create_entity{name = 'stone-furnace', position = {4, 8}, force = f}) local st = mod('autopilot').H.state(rec) local told = st.no_fuel_said st.no_fuel_said = nil st.news = nil storage.sources_seen = nil \
    mod('autopilot_upkeep').maintenance(rec, mod('autopilot_survey').survey(rec), false) storage.sources_seen = nil \
    local said = (st.news or ''):find('No coal is left', 1, true) and 'none here' or tostring(st.news) \
    st.no_fuel_said = told rec.put_away = nil game.delete_surface(o) back() ";

/// A better ghost's part comes out of the chest given to build from, though an arm empties it onto a belt: it is the part itself.
const GHOST_KIT: &str = "if not (prototypes.quality.uncommon and prototypes.quality.uncommon.valid) then rcon.print('no quality') return end \
    local c = s.create_entity{name = 'iron-chest', position = {10.5, 0.5}, force = f} made[#made + 1] = c c.insert{name = 'inserter', count = 5, quality = 'uncommon'} mod('memory').designate(rec, c, 'build') \
    made[#made + 1] = s.create_entity{name = 'inserter', position = {11.5, 0.5}, direction = defines.direction.west, force = f} made[#made + 1] = s.create_entity{name = 'transport-belt', position = {12.5, 0.5}, direction = defines.direction.east, force = f} \
    made[#made + 1] = s.create_entity{name = 'entity-ghost', inner_name = 'inserter', quality = 'uncommon', position = {0.5, 4.5}, force = f} \
    pcall(function() mod('tools').run(0, 'build_ghosts', {x = 1, y = 4, radius = 3}) end) local job = rec.job \
    for _ = 1, 5 do if job and rec.job == job and not job.making then mod('jobs').tick() end end \
    local m = job and job.making local said = m and m.target and m.target.unit_number == c.unit_number and 'kit' or 'none' \
    mod('jobs').cancel(rec) ";

/// What feeds a belt keeps what it feeds: of a drill's chest an arm empties onto one half stays and a stack at least (80 coal: 30 are
/// taken), and a machine whose output goes onto one keeps it all.
const BELT: &str = "local function arm(x, y, dir) local a = s.create_entity{name = 'inserter', position = {x, y}, direction = dir, force = f} made[#made + 1] = a end \
    local function belt(x, y) made[#made + 1] = s.create_entity{name = 'transport-belt', position = {x, y}, direction = defines.direction.east, force = f} end \
    local _, c = drill_with_chest(10, -12, {coal = 80}) arm(c.position.x + 1, c.position.y, defines.direction.west) belt(c.position.x + 2, c.position.y) \
    e.remove_item{name = 'iron-gear-wheel', count = 100000} \
    local m = own(s.create_entity{name = 'assembling-machine-1', position = {-12.5, -12.5}, force = f}) m.set_recipe('iron-gear-wheel') m.get_output_inventory().insert{name = 'iron-gear-wheel', count = 30} arm(-10.5, -12.5, defines.direction.west) belt(-9.5, -12.5) \
    local said = (ask('coal', 50):find('take coal at ' .. c.position.x, 1, true) and 'takes' or 'leaves') .. ' ' .. (ask('iron-gear-wheel', 20):find('take iron-gear-wheel at ' .. m.position.x, 1, true) and 'takes' or 'leaves') ";

/// A craft on the spot beats a walk that brings less than it costs; a short walk still takes.
const FAR_ONE: &str = "e.remove_item{name = 'iron-gear-wheel', count = 100000} e.insert{name = 'iron-plate', count = 60} \
    local function gear(x, y) local m = own(s.create_entity{name = 'assembling-machine-1', position = {x, y}, force = f}) m.set_recipe('iron-gear-wheel') m.get_output_inventory().insert{name = 'iron-gear-wheel', count = 1} return m end \
    local function look() return ask('iron-gear-wheel', 18):find('take iron-gear-wheel', 1, true) and 'takes' or 'leaves' end \
    local m = gear(-60.5, 8.5) local far = look() m.destroy() gear(-3.5, 0.5) local said = far .. ' ' .. look() \
    e.remove_item{name = 'iron-plate', count = 60} mod('crafts').stop(rec) mod('crafts').resume(rec) ";

/// Every burner dead but the loop just alive, nothing held, coal beside it: it digs, not waits.
const DEAD: &str = "local function ore(name, x, y) for i = -4, 4 do for j = -4, 4 do made[#made + 1] = s.create_entity{name = name, position = {x + i + 0.5, y + j + 0.5}, amount = 1000} end end end \
    local function burner(name, x, y, dir) return own(s.create_entity{name = name, position = {x, y}, direction = dir, force = f}) end \
    ore('coal', 20, 0) burner('burner-mining-drill', 20, 1, defines.direction.east).insert{name = 'coal', count = 5} burner('burner-mining-drill', 22, 1, defines.direction.west).insert{name = 'coal', count = 5} \
    ore('iron-ore', -20, 20) for i = 0, 3 do burner('burner-mining-drill', -26 + i * 4, 20, defines.direction.south) burner('stone-furnace', -26 + i * 4, 22) end \
    local ap = mod('autopilot') local st = ap.H.state(rec) local was = st.base_done st.base_done = true \
    storage.sources_seen = nil local a = mod('autopilot_upkeep').maintenance(rec, mod('autopilot_survey').survey(rec), false) st.base_done = was local said = a and a.kind or 'nothing' ";

/// Where no coal is left at all, it says so, once.
const NONE_LEFT: &str = "local back = bare() \
    storage.stock.remove_item{name = 'coal', count = 100000} own(s.create_entity{name = 'stone-furnace', position = {-12, -12}, force = f}) \
    local ap = mod('autopilot') local st = ap.H.state(rec) local told = st.no_fuel_said st.no_fuel_said = nil \
    storage.sources_seen = nil local n = 0 for _ = 1, 2 do st.news = nil mod('autopilot_upkeep').maintenance(rec, mod('autopilot_survey').survey(rec), false) if st.news and st.news:find('No coal is left', 1, true) then n = n + 1 end end \
    storage.sources_seen = nil st.no_fuel_said = told back() local said = tostring(n) ";

/// The coal patches gone and trees standing (the fuel answers wood): coal in the pack, though an order fetched it a moment ago, or
/// in a chest of its own, is what goes into the drill and the furnace; no wood is gathered.
const COAL_HAD: &str = "local kept = {} for _, r in ipairs(s.find_entities_filtered{name = 'coal'}) do kept[#kept + 1] = {r.position, r.amount} r.destroy() end \
    for _, x in pairs(e.get_main_inventory().get_contents()) do if prototypes.item[x.name].fuel_value > 0 then e.remove_item{name = x.name, quality = x.quality, count = x.count} end end \
    for i = -1, 0 do for j = -1, 0 do made[#made + 1] = s.create_entity{name = 'iron-ore', position = {-8 + i + 0.5, -12 + j + 0.5}, amount = 100} end end \
    own(s.create_entity{name = 'burner-mining-drill', position = {-8, -12}, force = f}) own(s.create_entity{name = 'stone-furnace', position = {-12, -12}, force = f}) \
    local function round() forget() rec.own_view = nil local a = mod('autopilot_upkeep').maintenance(rec, mod('autopilot_survey').survey(rec), false) \
      local out = {} for _, st in ipairs(a and a.args.steps or {}) do out[#out + 1] = st.action .. ' ' .. tostring(st.item) end return #out > 0 and table.concat(out, ',') or tostring(a and a.describe) end \
    e.insert{name = 'coal', count = 50} mod('crafts').took(rec, {coal = 50}) local held = round() e.remove_item{name = 'coal', count = 50} rec.crafts = nil \
    local c = own(s.create_entity{name = 'iron-chest', position = {12.5, 0.5}, force = f}) c.insert{name = 'coal', count = 50} local chest = round() \
    for _, k in ipairs(kept) do s.create_entity{name = 'coal', position = k[1], amount = k[2]} end forget() local said = held .. ' | ' .. chest ";

/// Coal in its chest that no round takes (put there by order) is no coal to be had: it goes for wood, the chest keeps it.
const COAL_PUT_BY: &str = "local back = bare() for _, r in ipairs(s.find_entities_filtered{name = 'coal'}) do r.destroy() end \
    local t = s.create_entity{name = 'tree-01', position = {8.5, 12.5}} forget() \
    local c = own(s.create_entity{name = 'iron-chest', position = {12.5, 0.5}, force = f}) c.insert{name = 'coal', count = 40} rec.put_away = {[c.unit_number] = {chest = c, items = {coal = true}}} \
    own(s.create_entity{name = 'stone-furnace', position = {-12, -12}, force = f}) rec.own_view = nil \
    local a = mod('autopilot_upkeep').maintenance(rec, mod('autopilot_survey').survey(rec), false) \
    local said = tostring(a and a.describe) .. ' | ' .. c.get_item_count('coal') rec.put_away = nil if t.valid then t.destroy() end back() ";

/// Plates in several furnaces of its own are swept in one trip, however few are wanted: the one way of emptying furnaces.
const SWEEP: &str = "e.remove_item{name = 'iron-plate', count = 100000} storage.stock.remove_item{name = 'iron-plate', count = 100000} \
    for i = -4, 4 do for j = -4, 4 do made[#made + 1] = s.create_entity{name = 'iron-ore', position = {-20 + i + 0.5, -20 + j + 0.5}, amount = 1000} end end storage.sources_seen = nil \
    for i = 0, 4 do own(s.create_entity{name = 'stone-furnace', position = {-12 + i * 3, -8}, force = f}).get_output_inventory().insert{name = 'iron-plate', count = 10} end \
    local _, n = ask('iron-plate', 12):gsub('take nil at', '') storage.sources_seen = nil local said = tostring(n) ";

pub(super) async fn cases(server: &Server) -> R<()> {
    let ask = async |case: &str| modl(server, &format!("{PRELUDE}{case}{CLEANUP}")).await;
    let own = ask(OWN_CHEST).await?;
    let by = ask(BYPRODUCT).await?;
    let feeder = ask(FEEDER).await?;
    let few = ask(LEAST).await?;
    let given = ask(GIVEN_STOCK).await?;
    check!(
        T,
        given.trim() == "1 true",
        "packs in a given chest count: {given}"
    );
    println!(
        "  own drill chest: {own}\n  by-product: {by}\n  feeder: {feeder}\n  fewer than worth it: {few}"
    );
    let (said, chest) = own
        .trim()
        .split_once(" | chest ")
        .unwrap_or((own.trim(), "?"));
    check!(
        T,
        said == format!("take coal at {chest}"),
        "the engineer's own drill chest is a source: {own}"
    );
    check!(
        T,
        by.trim() == "0 wood came, 10 left",
        "a take brings only what was asked: {by}"
    );
    check!(
        T,
        feeder.contains("take solid-fuel at 12.5,10.5"),
        "the line's feeder serves its fuel: {feeder}"
    );
    check!(
        T,
        few.trim() != "steps",
        "no walk to a chest for fewer than asked: {few}"
    );
    let had = ask(COAL_HAD).await?;
    let (held, chest) = had.trim().split_once(" | ").unwrap_or((had.trim(), "?"));
    check!(
        T,
        held == "insert coal,insert coal" && chest.contains("take coal") && !chest.contains("wood"),
        "coal held or in its chests goes before wood is gathered: {had}"
    );
    let put_by = ask(COAL_PUT_BY).await?;
    check!(
        T,
        put_by.contains("wood") && put_by.trim().ends_with("| 40"),
        "coal put into a chest by order leaves the fuel what grows: {put_by}"
    );
    let arm = ask(ARM_FED).await?;
    check!(
        T,
        arm.trim() == "leaves takes",
        "a machine an arm empties keeps its output: {arm}"
    );
    for (case, want, what) in [
        (NONE_LEFT, "1", "no fuel left is said once"),
        (PUT, "60 leaves takes", "what was put in a chest stays"),
        (
            NEAR_CHEST,
            "takes",
            "a chest of its own near by is a source",
        ),
        (LAST_COAL, "take coal", "the last coal is taken"),
        (FILLED, "takes", "a filled chest is never closed"),
        (
            AWAY_PUT,
            "none here",
            "a chest on another surface isn't named",
        ),
        (
            FAR_PUT,
            "nothing said",
            "put away far off stays, and is said",
        ),
        (
            OLD_CHEST,
            "leaves takes",
            "an old save's stored things stay",
        ),
        (BELT, "takes leaves", "what feeds a belt keeps its stack"),
        (FAR_ONE, "leaves takes", "a long walk for one piece"),
        (DEAD, "mine", "everything dead: it digs"),
        (SWEEP, "5", "furnaces are swept in one trip"),
    ] {
        let got = ask(case).await?;
        check!(T, got.trim() == want, "{what}: {got}");
    }
    for (case, want, what) in [
        (
            FAR_PLATES,
            "sweeps",
            "plates near by count before a far walk",
        ),
        (
            BELT_FURNACE,
            "leaves",
            "a furnace onto a belt keeps its plates",
        ),
        (OWN_FIRST, "sweeps", "its own plates before the base's"),
    ] {
        let got = ask(&format!("{FURNACE}{case}")).await?;
        check!(T, got.trim() == want, "{what}: {got}");
    }
    let stash = ask(STASH).await?;
    check!(
        T,
        stash.trim() == "1 0 0",
        "a storage spot is the engineer's own chest, on its planet: {stash}"
    );
    if space_age() {
        let recycler = ask(RECYCLER).await?;
        check!(
            T,
            recycler.trim() == "40 takes",
            "its own recycler is a source: {recycler}"
        );
        let kit = ask(GHOST_KIT).await?;
        check!(
            T,
            kit.trim() == "kit",
            "a build chest onto a belt serves a ghost: {kit}"
        );
        let source = ask(GHOST_SOURCE).await?;
        check!(
            T,
            source.trim() == "near",
            "a better ghost's part from the nearest that keeps none: {source}"
        );
        let ghost = ask(GHOST).await?;
        check!(
            T,
            ghost.trim() == "take true",
            "a better ghost's part comes from its own chest: {ghost}"
        );
    }
    Ok(())
}
