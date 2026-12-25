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
      return #out > 0 and table.concat(out, '; ') or (a and (a.kind .. ' ' .. tostring(a.describe)) or tostring(why)) end ";

const CLEANUP: &str = " for _, m in ipairs(made) do if m.valid then if m.unit_number and rec.built[m.unit_number] then mod('core.built').remove(rec, m.unit_number) rec.built[m.unit_number] = nil end m.destroy() end end \
    rec.own_view = nil storage.stock.insert{name = 'coal', count = 400} rcon.print(said)";

/// The engineer's own drill chest is a source.
const OWN_CHEST: &str = "local _, c = drill_with_chest(6, -4, {coal = 30}) local said = ask('coal', 20) .. ' | chest ' .. c.position.x .. ',' .. c.position.y ";

/// What else the drill dropped comes along, whoever takes: asked of the one hand. (No drill of the base game drops two things:
/// what its resource yields besides is said here.)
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
        by.trim() == "10 wood came, 0 left",
        "what else the drill dropped comes along: {by}"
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
    let arm = ask(ARM_FED).await?;
    check!(
        T,
        arm.trim() == "leaves takes",
        "a machine an arm empties keeps its output: {arm}"
    );
    let stash = ask(STASH).await?;
    check!(
        T,
        stash.trim() == "1 0 0",
        "a storage spot is the engineer's own chest, on its planet: {stash}"
    );
    if space_age() {
        let ghost = ask(GHOST).await?;
        check!(
            T,
            ghost.trim() == "take true",
            "a better ghost's part comes from its own chest: {ghost}"
        );
    }
    Ok(())
}
