//! The audit's cases of small leftovers the readers named.
use super::{case, wanted};
use crate::R;
use crate::server::Server;

/// Ground the game has yet to make has no tile to read: what looks there answers, and raises nothing.
const UNMADE_TILE: &str = r#"local far = {x = 100000.5, y = 100000.5}
    assert(not s.get_tile(far.x, far.y).valid, 'the ground is made')
    mod('power').shore_next_to(s, far, e.position)"#;

/// The end of an outpost says the drills that stand, not the ones once planned.
const OUTPOST_COUNT: &str = r#"local G, O = mod('goals'), mod('outpost')
    for _, x in pairs(s.find_entities_filtered{area = {{-8, -8}, {24, 8}}}) do if x ~= e then x.destroy() end end
    local places = {}
    for i = 0, 4 do s.create_entity{name = 'burner-mining-drill', position = {i * 3, 0}, force = f} end
    local drills = {} for i = 0, 5 do drills[#drills + 1] = {x = i * 3, y = 0} end
    local goal = {id = 'g1', kind = 'outpost', item = 'iron-ore', rate = 60, surface = s.name, origin = 'PLAYER', status = 'ACTIVE', made = 0,
      units = {}, samples = {{tick = game.tick - 3660, delivered = 0}, {tick = game.tick - 60, delivered = 3600}}, trace = {},
      tasks = {{kind = 'BUILD', status = 'COMPLETE', target = 'iron-ore'}, {kind = 'VERIFY', status = 'VERIFYING', target = 'iron-ore'}},
      outpost = {resource = 'iron-ore', product = 'iron-ore', places = places, units = {}, drills = drills, n = 6, expect_s = 0.5, rows = 1,
        drill = {entity = 'burner-mining-drill', item = 'burner-mining-drill'}, mode = 'burner', fuel = 'coal', fuel_chests = {},
        chest = {x = 20, y = 0}, reach = {total = 3600}, placed = {}, tiles_used = 0, field_poles = 0, line_poles = 0, kit = {chest = 'wooden-chest'}}}
    local was, said, P = G.finish, nil, mod('parts')
    local removed = P.removed_at
    G.finish = function(_, _, _, text) said = text end
    P.removed_at = function(_, at) return at.x == 15 end
    local ok, err = pcall(O.evaluate, rec, goal)
    G.finish, P.removed_at = was, removed
    assert(ok, err)
    assert(said and said:find('running: 5 burner%-mining%-drills'), tostring(said))"#;

/// A blocked goal that loses a part isn't told that resuming mends it.
const BLOCKED_TAKEN: &str = r#"local G = mod('goals')
    local goal = {id = 'g1', item = 'iron-ore', status = 'BLOCKED', reason = 'NO_SITE: no room', surface = s.name,
      parts_news = {tick = -100000, counts = {['transport-belt'] = 1}}}
    local was, kept, said = G.news, storage.parts, nil
    G.news = function(_, _, text) said = text end
    storage.parts = {watch = {{owner = 0, goal = goal}}}
    local ok, err = pcall(G.parts_watch)
    G.news, storage.parts = was, kept
    assert(ok, err)
    assert(said and said:find("resuming doesn't mend", 1, true) and not said:find('the rest goes on', 1, true), tostring(said))"#;

/// A belt somebody turned isn't a ghost taken away.
const TURNED_BELT: &str = r#"for _, x in pairs(s.find_entities_filtered{area = {{-4, -4}, {4, 4}}}) do if x ~= e then x.destroy() end end
    s.create_entity{name = 'transport-belt', position = {0.5, 0.5}, direction = defines.direction.south, force = f}
    local b = {engineer = 0, goal = 'x', phase = 'build', ghosts = {}, todo = {{name = 'transport-belt', position = {x = 0.5, y = 0.5}, dir = 1}}}
    mod('block_parts').build(b, rec)
    assert(b.why and b.why:find('was turned', 1, true), tostring(b.why))"#;

/// What a Stop holds back is said where the engineer's state and memory are read.
const STOP_HELD: &str = r#"local T, M = mod('tools'), mod('memory')
    local was, keeping, S = M.keeping, nil, mod('stopped')
    M.keeping = function() return {{}} end S.hold(rec, 'player')
    local ok, listed = pcall(T.run, 0, 'memory', {action = 'list'})
    local ok2, seen = pcall(T.run, 0, 'observe', {})
    M.keeping = was S.let_go(rec)
    assert(ok and ok2, tostring(listed) .. tostring(seen))
    assert(listed.held and listed.held:find('standing orders', 1, true), 'memory: ' .. tostring(listed.held))
    assert(seen.engineer.held and seen.engineer.held:find('standing orders', 1, true), 'observe: ' .. tostring(seen.engineer.held))"#;

/// What a changed recipe hands back and the pack can't take is laid on the ground, never on a belt beside it.
const SPILL_BELT: &str = r#"mod('jobs').stop(rec) e.teleport({-40, 40})
    local m = put('assembling-machine-1', -40, 37) m.set_recipe('iron-gear-wheel')
    m.get_inventory(defines.inventory.crafter_input).insert{name = 'iron-plate', count = 20}
    local belts = {} for x = -46, -35 do for y = 39, 44 do belts[#belts + 1] = put('transport-belt', x + 0.5, y + 0.5) end end
    e.clear_items_inside() e.insert{name = 'wood', count = 100000}
    mod('feed').change_recipe(e, m, 'copper-cable')
    local on, down = 0, 0
    for _, b in ipairs(belts) do for i = 1, 2 do on = on + b.get_transport_line(i).get_item_count('iron-plate') end b.destroy() end
    for _, x in pairs(s.find_entities_filtered{name = 'item-on-ground', position = {-40, 40}, radius = 20}) do down = down + 1 x.destroy() end
    m.destroy() e.clear_items_inside() e.teleport({0, 0})
    assert(on == 0 and down > 0, on .. ' plates on the belts, ' .. down .. ' on the ground')"#;

/// On a world with nothing to burn, a machine just built is given the fuel that was brought, as the round would give it: not
/// whatever else the pack holds that burns better.
const BROUGHT_FUEL: &str = r#"mod('jobs').stop(rec)
    local G, feed = mod('goals'), mod('feed')
    local a = game.planets.aquilo.surface or game.planets.aquilo.create_surface()
    a.request_to_generate_chunks({0, 0}, 2) a.force_generate_chunk_requests()
    local tiles = {} for x = -20, 19 do for y = -20, 19 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end a.set_tiles(tiles)
    for _, x in pairs(a.find_entities_filtered{area = {{-20, -20}, {20, 20}}}) do x.destroy() end
    e.teleport({0, 0}, a)
    local pad = a.create_entity{name = 'cargo-landing-pad', position = {10, 10}, force = f} pad.insert{name = 'wood', count = 20}
    e.clear_items_inside() e.insert{name = 'wood', count = 10} e.insert{name = 'rocket-fuel', count = 5}
    local ins = a.create_entity{name = 'burner-inserter', position = {3.5, 0.5}, force = f}
    local ok, err = pcall(function()
      local brought = G.outside.brought_fuel(rec, ins.prototype)
      local pick = feed.choose(rec, ins.prototype, ins, feed.asked(rec, G.work_fuel(e, 1), ins.position, G.outside))
      assert(brought == 'wood' and pick == 'wood', 'brought ' .. tostring(brought) .. ', given ' .. tostring(pick))
    end)
    ins.destroy() pad.destroy() e.clear_items_inside() e.teleport({0, 0}, s)
    assert(ok, err)"#;

/// A resume of a blocked goal that finds nothing changed leaves the pause before its own next look as it was.
const ASKED_WAIT: &str = r#"local G = mod('goals')
    for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}, type = 'resource'}) do x.destroy() end
    mod('jobs').stop(rec) storage.goals = {}
    local goal = G.add(rec, 'iron-plate', 60, 'PLAYER')
    for _ = 1, 2000 do if not plan_out(rec) then break end end
    goal.item = 'loader'
    G.block(rec, goal, 'NO_SOURCE', 'nothing gives it')
    assert(goal.status == 'BLOCKED', goal.status)
    goal.wake = {code = 'NO_SITE', wait = 600, from = game.tick, stamp = ''}
    G.resume_blocked(rec, goal)
    for _ = 1, 2000 do
      if not goal.asked_anew then break end
      plan_out(rec) G.replan_tick(rec)
    end
    local wait, asked, status = goal.wake and goal.wake.wait, goal.asked_anew, goal.status
    storage.goals = {}
    assert(not asked and status == 'BLOCKED' and wait == 600, 'wait ' .. tostring(wait) .. ' ' .. status .. ' ' .. tostring(asked))"#;

/// The everyday way to an item is the one said: not a barrel, not scrap, not the enrichment that takes what it makes.
const EVERYDAY_WAY: &str = r#"local ways, G = mod('ways'), mod('goals')
    local how = ways.recipe(e, 'uranium-235', mod('plan'))
    assert(how and how.name == 'uranium-processing', 'u-235: ' .. serpent.line(how))
    for _, item in ipairs({'uranium-235', 'sulfuric-acid', 'processing-unit'}) do
      if prototypes.item[item] or prototypes.fluid[item] then
        local said = G.how_to_get(rec, item)
        assert(not said:find('barrel', 1, true) and not said:find('scrap', 1, true) and not said:find('uranium-235 +', 1, true), item .. ': ' .. said)
      end
    end"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    for (name, code) in [
        ("unmade_tile", UNMADE_TILE),
        ("outpost_count", OUTPOST_COUNT),
        ("blocked_taken", BLOCKED_TAKEN),
        ("turned_belt", TURNED_BELT),
        ("stop_held", STOP_HELD),
        ("asked_wait", ASKED_WAIT),
        ("everyday_way", EVERYDAY_WAY),
        ("spill_belt", SPILL_BELT),
    ] {
        if wanted(name) {
            case(server, name, code).await?;
        }
    }
    if wanted("brought_fuel") && super::columns::space_age(server, "brought_fuel").await? {
        case(server, "brought_fuel", BROUGHT_FUEL).await?;
    }
    Ok(())
}
