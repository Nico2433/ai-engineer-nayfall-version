//! The layouts' answers where two files had their own (a block's machines, a player's ghosts...).
use super::wanted;
use crate::R;
use crate::case::skip;
use crate::server::Server;

/// A block's machines are of one size, the only kind `block_shape` draws: a lightning rod's fastest maker is the 4x4
/// electromagnetic plant and its cable's the 3x3 assembler, so the plan takes assemblers, also when one of them can't be had.
/// Needs Space Age.
const BLOCK_SIZES: &str = r#"local P, Sh = mod('block_plan'), mod('block_shape') local pole = prototypes.entity['small-electric-pole']
    s.set_property('magnetic-field', 99) -- (what lightning rods are made under)
    local found, why = P.spec{item = 'lightning-rod', bus = {['steel-plate'] = true, ['stone-brick'] = true, ['copper-plate'] = true}, force = f, surface = s,
      center = {x = 0, y = 0}, belt = 'transport-belt', pole = {name = pole.name, w = 1, h = 1, supply = pole.get_supply_area_distance('normal'), wire = pole.get_max_wire_distance('normal')}}
    assert(found, serpent.line(why))
    local search = Sh.start(found) while not Sh.step(search) do end
    assert(search.block, 'refused: ' .. serpent.line(search.why))
    local held = P.had({steps = found.plan.steps, machines = found.machines}, f, s, function(item) return item == 'assembling-machine-3' and 1 or 0 end)
    local w for _, m in pairs(held.machines) do assert(not w or w == m.w, 'sizes after had: ' .. serpent.line(held.machines)) w = m.w end
    s.set_property('magnetic-field', 90)"#;

/// A player's blueprint ghosts round an ore patch are ground taken: an outpost there puts no part on one, and with no
/// room left says it is them. The engineer's own ghosts are no such ground.
const GHOSTS: &str = r#"local claims = mod('claims')
    for _, x in pairs(s.find_entities_filtered{area = {{-58, -58}, {58, 58}}}) do if x ~= e then x.destroy() end end
    mod('jobs').stop(rec) e.clear_items_inside() e.teleport({-40, 0}) storage.goals, storage.parts, rec.auto = {}, nil, {fails = {}, skip = {}, skipped = {}, home = {x = -30, y = 0}}
    for x = 0, 9 do for y = -5, 4 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end
    local function ghosts(x0, y0, x1, y1, tags)
      for x = x0, x1 do for y = y0, y1 do
        if x < 0 or x > 9 or y < -5 or y > 4 then s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = f, tags = tags} end
      end end
    end
    local function plan()
      storage.goals, storage.ghost_ground = {}, nil -- (ghosts are looked at once a second)
      mod('tools').run(0, 'mine_patch', {resource = 'iron-ore', per_second = 0.5})
      local goal = storage.goals[rec.id].list[1] rec.deciding_goal = goal
      local done, code, why
      for i = 1, 3000 do
        storage.tick_budget, storage.outpost_turn = nil, nil
        done, code, why = mod('outpost').step(rec, goal, function() return claims.site_keep_out(rec) end, mod('cells'))
        if done or code then break end
      end
      rec.deciding_goal = nil
      return goal, done, code, why
    end
    ghosts(-12, -18, 22, 4)
    local goal, done, code, why = plan()
    assert(done, 'no plan beside the ghosts: ' .. tostring(code) .. ' ' .. serpent.line(why))
    for _, pl in ipairs(goal.outpost.places) do
      local n = s.count_entities_filtered{type = 'entity-ghost', area = claims.place_box(pl)}
      assert(n == 0, 'a ' .. pl[1] .. ' goes on a ghost at ' .. serpent.line(pl[2].position))
    end
    for _, x in pairs(s.find_entities_filtered{type = 'entity-ghost'}) do x.destroy() end
    -- (and a row of them across the patch every other tile: no drill's 2x2 between)
    local function rows(tags)
      for x = 0, 9, 2 do for y = -5, 4 do s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = {x + 0.5, y + 0.5}, force = f, tags = tags} end end
    end
    ghosts(-55, -55, 55, 55) rows()
    goal, done, code, why = plan()
    assert(not done and code, 'planned with no room')
    G.block(rec, goal, code, why)
    assert(goal.reason:find('ghosts', 1, true), 'the ghosts unsaid: ' .. goal.reason)
    for _, x in pairs(s.find_entities_filtered{type = 'entity-ghost'}) do x.destroy() end
    storage.ghost_ground = nil
    ghosts(-55, -55, 55, 55, {aie = true}) rows({aie = true})
    assert(#claims.keep_out(rec) == 0 or not claims.keep_out(rec).ghosts, 'the engineer\'s own ghosts are taken ground')
    local function clear() for _, x in pairs(s.find_entities_filtered{type = 'entity-ghost'}) do x.destroy() end storage.ghost_ground = nil end
    clear() f.create_ghost_on_entity_death = true
    local function left_of(x, goal)
      local m = put('assembling-machine-1', x, -30.5)
      if goal then mod('parts').bind(rec.id, goal, m) end
      storage.ghost_ground = nil m.die()
      assert(s.count_entities_filtered{type = 'entity-ghost', position = {x, -30.5}} == 1, 'the game left no ghost')
    end
    local goal = {id = 'g5', item = 'iron-gear-wheel', status = 'ACTIVE', surface = s.name, tasks = {}, trace = {}, made = 0, block = {outputs = {}}}
    storage.goals, storage.parts = {[rec.id] = {next = 6, list = {goal}}}, nil
    left_of(-30.5, goal)
    assert(not claims.keep_out(rec).ghosts, "the ghost of a goal's own destroyed machine is taken ground")
    left_of(-20.5)
    assert(claims.keep_out(rec).ghosts, 'the ghost of a destroyed building that is no part of ours is free ground')
    clear() storage.goals, storage.parts = {}, nil
    s.create_entity{name = 'entity-ghost', inner_name = 'stone-wall', position = {-20.5, -20.5}, force = f}
    assert(claims.keep_out(rec).ghosts, 'an unmarked ghost is free ground')
    claims.mark_saved() storage.ghost_ground = nil
    assert(not claims.keep_out(rec).ghosts, "a ghost laid before the mark, by no player, is taken ground")
    clear() storage.goals, rec.auto = {}, nil"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    if wanted("block_sizes") {
        if std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1") {
            super::case_now(server, "block_sizes", BLOCK_SIZES).await?;
        } else {
            skip("block_sizes", "needs TEST_SPACE_AGE=1");
        }
    }
    super::case(server, "ghost_ground", GHOSTS).await?;
    Ok(())
}
