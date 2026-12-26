//! The audit's cases of questions that have one owner: which arm or loader takes from or feeds a building (`core/feeders.lua`), a
//! goal's output chests, the starter chests, whose standing building it works, which poles are fed.
use super::{HEAD, case, wanted};
use crate::case::skip;
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};
use crate::{R, check};

/// Ground cleared and grassed for a case: `area` {{x0,y0},{x1,y1}}.
const CLEAR: &str = r#"local function clear(a) for _, x in pairs(s.find_entities_filtered{area = a}) do if x ~= e then x.destroy() end end
    local t = {} for x = a[1][1], a[2][1] do for y = a[1][2], a[2][2] do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) end "#;

/// Every shape with arms all round it, at both reaches, some a tile too far or past a corner; `storage.t_arms` keeps them for the
/// look once the game has set their targets.
const ARMS_SET: &str = r#"clear({{-48, -48}, {48, 48}})
    storage.t_arms = {arms = {}, shapes = {}}
    local shapes = {{'assembling-machine-1', -30, -30}, {'wooden-chest', 0.5, -29.5}, {'cargo-landing-pad', 28, -28},
      {'agricultural-tower', -29.5, 0.5}, {'biolab', 0.5, 0.5}, {'lab', 28.5, 0.5}}
    put('electric-energy-interface', -44, 40)
    for x = -36, 36, 18 do for y = -36, 36, 18 do s.create_entity{name = 'substation', position = {x, y}, force = f} end end
    for _, shape in ipairs(shapes) do
      if prototypes.entity[shape[1]] then
        local m = s.create_entity{name = shape[1], position = {shape[2], shape[3]}, force = f}
        assert(m, shape[1])
        local b = m.bounding_box
        local x0, y0 = math.floor(b.left_top.x), math.floor(b.left_top.y)
        local x1, y1 = math.ceil(b.right_bottom.x) - 1, math.ceil(b.right_bottom.y) - 1
        storage.t_arms.shapes[#storage.t_arms.shapes + 1] = m
        -- (Outward from each side: 1 and 2 tiles off, and one past the reach; along it, from a tile before the corner to a tile after.)
        for _, side in ipairs({{0, -1, defines.direction.south}, {0, 1, defines.direction.north}, {-1, 0, defines.direction.east}, {1, 0, defines.direction.west}}) do
          local n = 0
          for off = 1, 3 do
            local from, to = (side[1] == 0 and x0 or y0) - 1, (side[1] == 0 and x1 or y1) + 1
            for along = from, to do
              n = n + 1
              local x = side[1] == 0 and along or (side[1] < 0 and x0 - off or x1 + off)
              local y = side[2] == 0 and along or (side[2] < 0 and y0 - off or y1 + off)
              local name = (off == 1 and n % 5 ~= 0) and 'inserter' or 'long-handed-inserter'
              -- (An inserter faces what it picks up from: toward the building takes from it, away puts into it.)
              local dir = side[3]
              if (n + off) % 3 == 0 then dir = (dir + 8) % 16 end
              if s.can_place_entity{name = name, position = {x + 0.5, y + 0.5}, direction = dir, force = f} then
                local arm = s.create_entity{name = name, position = {x + 0.5, y + 0.5}, direction = dir, force = f}
                storage.t_arms.arms[#storage.t_arms.arms + 1] = arm
              end
            end
          end
        end
      end
    end
    local chest = put('wooden-chest', 0.5, 30.5)
    local out = s.create_entity{name = 'loader-1x1', position = {1.5, 30.5}, direction = defines.direction.east, type = 'output', force = f}
    local into = s.create_entity{name = 'loader-1x1', position = {-0.5, 30.5}, direction = defines.direction.east, type = 'input', force = f}
    storage.t_arms.chest, storage.t_arms.out, storage.t_arms.into = chest, out, into
    rcon.print('ok')"#;

const ARMS_LOOK: &str = r#"local F = mod('feeders')
    local bad, told = {}, {}
    for _, m in ipairs(storage.t_arms.shapes) do
      local takers, givers = {}, {}
      for _, a in ipairs((F.taking(m))) do takers[a.unit_number] = true end
      for _, a in ipairs((F.giving(m))) do givers[a.unit_number] = true end
      local took, gave = 0, 0
      for _, a in ipairs(storage.t_arms.arms) do
        local is_taker, is_giver = a.pickup_target == m, a.drop_target == m
        if is_taker then took = took + 1 end
        if is_giver then gave = gave + 1 end
        if (takers[a.unit_number] or false) ~= is_taker or (givers[a.unit_number] or false) ~= is_giver then
          bad[#bad + 1] = m.name .. ': ' .. a.name .. ' at ' .. serpent.line(a.position) .. ' the game takes=' .. tostring(is_taker) .. ' gives=' .. tostring(is_giver)
        end
      end
      told[#told + 1] = m.name .. ' ' .. took .. '/' .. gave
      if took == 0 or (gave == 0) ~= (m.type == 'cargo-landing-pad') then bad[#bad + 1] = m.name .. ': no arm of the game\'s own (' .. took .. '/' .. gave .. ')' end
    end
    -- A loader takes out of a chest (output) or fills it (input), by the chest it holds.
    local chest, out, into = storage.t_arms.chest, storage.t_arms.out, storage.t_arms.into
    local _, loaders = F.taking(chest)
    if not (out.loader_container == chest and #loaders == 1 and loaders[1] == out) then bad[#bad + 1] = 'taking by loader: ' .. #loaders end
    local _, filling = F.giving(chest)
    if not (into.loader_container == chest and #filling == 1 and filling[1] == into) then bad[#bad + 1] = 'giving by loader: ' .. #filling end
    for _, x in pairs(s.find_entities_filtered{area = {{-48, -48}, {48, 48}}}) do if x ~= e then x.destroy() end end
    storage.t_arms = nil
    assert(#bad == 0, #bad .. ' wrong (' .. table.concat(told, ', ') .. '): ' .. table.concat(bad, '; ', 1, math.min(#bad, 6)))"#;

/// An outpost chest a loader empties is one that is taken from as it fills, like with an arm; one with a loader beside it that
/// empties another chest is not. The loaders are built a moment before the look, as any standing one: their `loader_container` is
/// set by the game's next tick.
const LOADER_SET: &str = r#"clear({{20, 20}, {30, 34}})
    put('wooden-chest', 24.5, 24.5)
    s.create_entity{name = 'loader-1x1', position = {25.5, 24.5}, direction = defines.direction.east, type = 'output', force = f}
    put('wooden-chest', 24.5, 30.5)
    put('wooden-chest', 23.5, 31.5)
    s.create_entity{name = 'loader-1x1', position = {24.5, 31.5}, direction = defines.direction.east, type = 'output', force = f}
    rcon.print('ok')"#;

const LOADER_DRAIN: &str = r#"local function drained(y)
      local chest = s.find_entity('wooden-chest', {24.5, y})
      local O = {places = {{'wooden-chest', {position = chest.position}}}, chest_idx = 1, units = {chest.unit_number}, chest = chest.position, kit = {chest = 'wooden-chest'},
        drills = {}, drill = {entity = 'burner-mining-drill'}, product = 'iron-ore', expect_s = 1, fuel_chests = {}, mode = 'burner', delivered = 0}
      local goal = {id = 'g95', kind = 'automate', item = 'iron-ore', rate = 1, status = 'ACTIVE', surface = s.name, force = f.name, origin = 'PLAYER',
        outpost = O, trace = {}, tasks = {{id = 'g95/build', kind = 'BUILD'}, {id = 'g95/verify', kind = 'VERIFY'}}}
      storage.goals = {[0] = {next = 96, list = {goal}}}
      mod('outpost').evaluate(rec, goal)
      storage.goals = {}
      return O.drained and true or false
    end
    local own, beside = drained(24.5), drained(30.5)
    for _, x in pairs(s.find_entities_filtered{area = {{20, 20}, {30, 34}}}) do if x ~= e then x.destroy() end end
    assert(own, 'not seen as emptied')
    assert(not beside, 'a loader that empties another chest counts')"#;

/// What a pad is asked to keep is left to a loader that takes it off, as to an arm.
const PAD_SET: &str = r#"clear({{18, 18}, {34, 34}})
    local pad = put('cargo-landing-pad', 24, 24)
    pad.get_logistic_sections().add_section().set_slot(1, {value = {type = 'item', name = 'iron-plate', quality = 'normal'}, min = 10})
    local out = s.create_entity{name = 'loader-1x1', position = {28.5, 24.5}, direction = defines.direction.east, type = 'output', force = f}
    assert(out, 'loader')
    rcon.print('ok')"#;

const PAD_LOADER: &str = r#"local pad = s.find_entities_filtered{name = 'cargo-landing-pad'}[1]
    local kept = mod('base_supply').pad_keep(pad, 'iron-plate')
    for _, x in pairs(s.find_entities_filtered{area = {{18, 18}, {34, 34}}}) do if x ~= e then x.destroy() end end
    assert(kept == 10, 'keeps ' .. kept)"#;

/// The seed a goal built as cells makes waits in its cells' output chest.
const SEED_CELLS: &str = r#"local chest = put('wooden-chest', 24.5, 34.5) chest.insert{name = 'wood', count = 7}
    local goal = {id = 'g97', kind = 'automate', item = 'wood', status = 'ACTIVE', surface = s.name, force = f.name,
      block = {outputs = {{cell = 1, chest = chest.position}}}, tasks = {}}
    storage.goals = {[0] = {next = 98, list = {goal}}}
    local n, chests = G.seed_stock(rec, 'wood')
    storage.goals = {} chest.destroy()
    assert(n == 7 and #chests == 1, 'found ' .. n .. ' in ' .. #chests .. ' chests')"#;

/// A starter chest of the logistic kind counts like a plain one: the kit leaves out what it holds.
const STARTER_LOGISTIC: &str = r#"local K = mod('engineer_kit')
    local function has(list, name) for _, n in ipairs(list) do if n == name then return true end end return false end
    local at = {x = 0, y = 0}
    for _, x in pairs(s.find_entities_filtered{force = 'neutral', position = at, radius = 70, type = {'container', 'logistic-container'}}) do x.destroy() end
    put('burner-mining-drill', 30, 40).destroy()
    s.create_entity{name = 'iron-ore', position = {32.5, 40.5}, amount = 100}
    local before = K.kit(s, f, at)
    assert(has(before, 'burner-mining-drill'), 'no drill to begin with: ' .. serpent.line(before))
    local chest = s.create_entity{name = 'storage-chest', position = {30.5, 42.5}, force = 'neutral'}
    chest.insert{name = 'burner-mining-drill', count = 1}
    local after = K.kit(s, f, at)
    chest.destroy()
    for _, x in pairs(s.find_entities_filtered{name = 'iron-ore', position = {32.5, 40.5}}) do x.destroy() end
    assert(not has(after, 'burner-mining-drill'), serpent.line(after))"#;

/// A building somebody else placed who can't use the engineer isn't its own to work, though no record names it.
const THEIRS: &str = r#"local util, S = mod('util'), mod('salvage')
    clear({{-6, 20}, {6, 30}})
    local was, home = rec.built, rec.auto and rec.auto.home
    local m = put('stone-furnace', 0, 25)
    rec.built = {}
    local at = mod('where').home(rec)
    assert(mod('geometry').distance(at, m.position) < 64, 'too far from home for the case')
    assert(S.standing(rec, 'stone-furnace'), 'one nobody is named for is used')
    local ran, ok = util.may_work, nil
    util.may_work = function(_, x) return x ~= m end
    ok = S.standing(rec, 'stone-furnace')
    util.may_work = ran
    m.destroy() rec.built = was
    assert(not ok, 'worked a building it may not')"#;

/// A dark lab gets its pole from the side that is fed: not beside another lab's pole with nothing on its network.
const DEAD_POLE: &str = r#"clear({{-20, -48}, {20, -28}})
    local was = rec.built
    local function lab(x) local l = put('lab', x, -37.5) return l end
    local dark, other = lab(0.5), lab(-10.5)
    put('small-electric-pole', -7.5, -37.5)
    put('small-electric-pole', 8.5, -37.5)
    put('electric-energy-interface', 10.5, -37.5)
    assert(dark.electric_network_id == nil and other.electric_network_id ~= nil, 'the set-up')
    rec.built = {[dark.unit_number] = dark}
    e.insert{name = 'small-electric-pole', count = 5}
    local job = mod('cells').in_lab(rec, {labs = {dark}, burner_labs = {}, count = {}}, f.technologies['logistic-science-pack'],
      mod('autopilot_helpers').H, '(test)', true)
    rec.built = was
    for _, x in pairs(s.find_entities_filtered{area = {{-20, -48}, {20, -28}}}) do if x ~= e then x.destroy() end end
    e.remove_item{name = 'small-electric-pole', count = 5}
    local x
    for _, step in ipairs(job and job.args.steps or {}) do if step.action == 'place' then x = step.x end end
    assert(x and x > 0.5, 'the pole goes at x=' .. tostring(x) .. ' ' .. serpent.line(job))"#;

/// An agricultural tower an arm with a long hand already takes from: that arm and its chest are the farm's.
const TOWER_ARM: &str = r#"clear({{-40, -40}, {-10, -10}})
    put('electric-energy-interface', -22, -14) put('small-electric-pole', -21.5, -17.5)
    local tower = put('agricultural-tower', -20.5, -20.5)
    local arm = put('long-handed-inserter', -17.5, -20.5) arm.direction = defines.direction.west
    local chest = put('wooden-chest', -15.5, -20.5)
    local F = {at = tower.position, unit = tower.unit_number, tower = 'agricultural-tower', entity = 'agricultural-tower', plant = 'tree-plant', seed = 'tree-seed',
      force = f.name, pole = 'small-electric-pole', electric = true, chest = 'wooden-chest', inserter = 'inserter'}
    local goal = {id = 'g99', item = 'wood', status = 'ACTIVE', surface = s.name, force = f.name, origin = 'PLAYER', farm = F, tasks = {}}
    storage.goals = {[0] = {next = 100, list = {goal}}}
    local site, why = mod('farm').existing_site(rec, goal)
    storage.goals = {}
    local at = site and site.inserter
    for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {-10, -10}}}) do if x ~= e then x.destroy() end end
    assert(site and site.reused and at.x == -17.5, 'not the arm that stands: ' .. serpent.line(site or why))"#;

async fn with_clear(server: &Server, name: &str, code: &str) -> R<()> {
    case(server, name, &format!("{CLEAR}{code}")).await
}

/// Whether the server runs Space Age; says `name` is skipped when not.
async fn space_age(server: &Server, name: &str) -> R<bool> {
    let out = modl(
        server,
        "rcon.print(tostring(script.active_mods['space-age'] ~= nil))",
    )
    .await?;
    if out.trim() == "true" {
        return Ok(true);
    }
    skip(name, "needs TEST_SPACE_AGE=1");
    Ok(false)
}

/// A chest that feeds a burner keeps its fuel for it.
const BURNER_CHEST: &str = r#"clear({{-8, -8}, {8, 8}})
    put('stone-furnace', 0, 0) local chest = put('wooden-chest', 0.5, 2.5)
    s.create_entity{name = 'burner-inserter', position = {0.5, 1.5}, direction = defines.direction.south, force = f}
    chest.insert{name = 'coal', count = 20}
    local n = mod('chest_spare').counter(rec)(chest, 'coal', true)
    assert(n == 0, 'spare of the furnace\'s coal: ' .. n)"#;

/// What a recipe of two products makes is both: uranium processing is where uranium-238 comes from too.
const BYPRODUCT: &str = r#"clear({{-8, -8}, {8, 8}})
    put('electric-energy-interface', -5, 0) put('substation', -5, 4)
    local m = put('centrifuge', 0.5, 0.5) m.set_recipe('uranium-processing')
    local index = mod('index') storage.find_index = nil
    local data for _ = 1, 5000 do data = index.get(s, f) if data then break end index.tick() end
    assert(data, 'no reading')
    assert(data.machines['uranium-235'] and data.machines['uranium-238'], 'listed under: ' .. serpent.line((function() local t = {} for k in pairs(data.machines) do t[#t + 1] = k end return t end)()))
    assert(not index.makers(data, 'uranium-238') and #index.makers(data, 'uranium-238', true) == 1, 'counted as its maker')
    local view = mod('index_view')
    assert(not view.made(rec, 'uranium-238'), 'a goal would hear: ' .. serpent.line(view.made(rec, 'uranium-238')))
    local found = view.report(rec, 'uranium-238')
    assert(found and found.made and found.made[1]:find('among other things', 1, true), 'find says: ' .. serpent.line(found))
    local later = f.recipes['nuclear-fuel-reprocessing'] local was = later.enabled later.enabled = false
    local how = mod('ways').recipe(e, 'uranium-238', mod('plan'))
    local said = mod('goals').how_to_get(rec, 'uranium-238')
    later.enabled = was
    assert(how and how.name == 'uranium-processing', 'how u-238 is made: ' .. serpent.line(how))
    assert(said:find('uranium-ore', 1, true), 'advice: ' .. said)"#;

/// A recipe of several products and no main one is for the item it is named after, wherever that stands among them.
const RECIPE_FOR: &str = r#"local H = mod('handcraft')
    local function r(name, ...) local out = {} for _, n in ipairs({...}) do out[#out + 1] = {type = 'item', name = n, amount = 1} end
      return {name = name, products = out, ingredients = {{type = 'item', name = 'stone', amount = 2}}} end
    local chest = r('iron-chest', 'stone', 'iron-chest')
    assert(H.product(chest) == 'iron-chest', H.product(chest))
    assert(H.gives(chest, 'iron-chest') and not H.gives(chest, 'stone'), 'gives')"#;

/// A mall feeds its machine for a finished product only up to what is kept of it: six short of that, three crafts of belts.
const MALL_BOUND: &str = r#"clear({{-8, -8}, {8, 8}})
    local was, built, goals = rec.auto, rec.built, storage.goals
    mod('jobs').stop(rec) e.clear_items_inside() e.teleport({-6, 0})
    rec.auto, rec.built, storage.goals = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}, {}
    local m = put('assembling-machine-1', 0.5, 0.5) rec.built[m.unit_number] = m m.set_recipe('transport-belt')
    local kit = {inserter = 'inserter', pole = 'small-electric-pole', chest = 'wooden-chest', long = 'long-handed-inserter'}
    local goal = {id = 'g1', kind = 'mall', item = 'mall', products = {'transport-belt'}, surface = s.name, origin = 'PLAYER', status = 'ACTIVE',
      made = 0, units = {}, samples = {}, tasks = {}, kit = kit, block = {bus = true, placed = true, kit = kit, cells = {{x = 0.5, y = 0.5}},
      machines = {'assembling-machine-1'}, recipes = {'transport-belt'}, outputs = {}}}
    local keep = mod('mall_stock').keep(rec, 'transport-belt') assert(keep > 6, 'kept: ' .. keep)
    e.insert{name = 'transport-belt', count = keep - 6} e.insert{name = 'iron-plate', count = 50} e.insert{name = 'iron-gear-wheel', count = 50}
    local ok, a, why = pcall(mod('cells').feed, rec, mod('autopilot_survey').survey(rec), goal, mod('autopilot_helpers').H)
    rec.auto, rec.built, storage.goals = was, built, goals e.clear_items_inside()
    assert(ok, a)
    local gears = 0
    for _, st in ipairs(a and a.args.steps or {}) do if st.action == 'insert' and st.item == 'iron-gear-wheel' then gears = gears + st.count end end
    assert(gears == 3, 'gears put in: ' .. gears .. ' ' .. serpent.line(a or why))"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    if wanted("arm_shapes") {
        let out = modl(server, &[HEAD, CLEAR, ARMS_SET].concat()).await?;
        check!("audit", out.trim() == "ok", "arm_shapes setup: {out}");
        wait_ticks(server, 120).await?;
        let out = modl(server, &format!("local ok, err = pcall(function() {HEAD}{ARMS_LOOK} end) rcon.print(ok and 'ok' or tostring(err))")).await?;
        check!("audit", out.trim() == "ok", "arm_shapes: {out}");
        println!("ok arm_shapes");
    }
    if wanted("loader_drain") {
        let out = modl(server, &[HEAD, CLEAR, LOADER_SET].concat()).await?;
        check!("audit", out.trim() == "ok", "loader_drain setup: {out}");
        wait_ticks(server, 5).await?;
        let out = modl(server, &format!("local ok, err = pcall(function() {HEAD}{LOADER_DRAIN} end) rcon.print(ok and 'ok' or tostring(err))")).await?;
        check!("audit", out.trim() == "ok", "loader_drain: {out}");
        println!("ok loader_drain");
    }
    if wanted("pad_loader") && space_age(server, "pad_loader").await? {
        let out = modl(server, &[HEAD, CLEAR, PAD_SET].concat()).await?;
        check!("audit", out.trim() == "ok", "pad_loader setup: {out}");
        wait_ticks(server, 5).await?;
        let out = modl(server, &format!("local ok, err = pcall(function() {HEAD}{PAD_LOADER} end) rcon.print(ok and 'ok' or tostring(err))")).await?;
        check!("audit", out.trim() == "ok", "pad_loader: {out}");
        println!("ok pad_loader");
    }
    with_clear(server, "seed_cells", SEED_CELLS).await?;
    with_clear(server, "burner_chest", BURNER_CHEST).await?;
    with_clear(server, "byproduct", BYPRODUCT).await?;
    case(server, "recipe_for", RECIPE_FOR).await?;
    with_clear(server, "mall_bound", MALL_BOUND).await?;
    with_clear(server, "starter_logistic", STARTER_LOGISTIC).await?;
    with_clear(server, "their_building", THEIRS).await?;
    with_clear(server, "dead_pole", DEAD_POLE).await?;
    if wanted("tower_arm") && space_age(server, "tower_arm").await? {
        let code = format!(
            "local ok, err = pcall(function() {HEAD}{CLEAR}{TOWER_ARM} end) rcon.print(ok and 'ok' or tostring(err))"
        );
        let out = modl(server, &code).await?;
        check!("audit", out.trim() == "ok", "tower_arm: {out}");
        println!("ok tower_arm");
    }
    Ok(())
}
