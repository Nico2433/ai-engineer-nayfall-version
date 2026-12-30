//! The audit's cases of a build that would go on for ever: a plan with two parts on one spot, and the same part put down
//! again and again.
use super::case;
use crate::R;
use crate::server::Server;

pub(super) async fn cases(server: &Server) -> R<()> {
    // A belt and an underground mouth on one tile: nothing is put down for it, it is said, and the ore lines' plan is made
    // anew once.
    case(
        server,
        "doubled_plan",
        r#"local ap, place, lines = mod('autopilot'), mod('autopilot_place'), mod('autopilot_ore_lines')
        local was = rec.auto
        rec.auto = {fails = {}, skip = {}, skipped = {}}
        local st = rec.auto
        e.clear_items_inside() e.insert{name = 'transport-belt', count = 5} e.insert{name = 'underground-belt', count = 5}
        local ok, err = pcall(function()
          local places = {{'transport-belt', {position = {x = 20.5, y = 20.5}, direction = 1}},
            {'underground-belt', {position = {x = 20.5, y = 20.5}, direction = 2, belt_type = 'input'}}}
          local w = ap.survey(rec)
          local state, action, why = place.stage(rec, w, {label = 'ore lines', places = places, row = 'try', as_stands = true})
          assert(state == 'wait' and not action, 'it goes on to build a plan with two parts on one tile')
          assert(mod('words.init').say(why):find('two parts on one spot'), serpent.line(why))
          st.ore_plan = {done = false, surface = s.name, places = places, parts = {}}
          local _, said = lines.ore_lines(rec, w)
          assert(not st.ore_plan and said and said.code == 'ore_lines_planning', 'the plan is kept: ' .. serpent.line(said))
          -- (The new one comes out the same: it is not taken, it is said why, and it is tried again later.)
          put('electric-energy-interface', 30, 30) put('small-electric-pole', 27.5, 30.5) st.home = {x = 28, y = 30}
          st.lines_work = {done = true, steps = 1, plan = {places = places, parts = {}}}
          lines.ore_lines(rec, w)
          assert(not st.ore_plan and st.skipped.ore_lines and st.lines_retry_at > game.tick, 'the doubled layout is taken')
          assert(mod('words.init').say(st.lines_why):find('two parts on one spot'), serpent.line(st.lines_why))
          -- (A side belt or column that came out so is given up like one that can't be built.)
          st.ore_plan = {done = true, surface = s.name, layout = {x0 = 0, y0 = 0, n_iron = 2, n_copper = 2}, fields = {}, parts = {}}
          st.growing = {kind = 'column', ore = 'iron-ore', places = places, describe = 'adding two furnaces'}
          ap.grow_smelting(rec, w, false)
          assert(not st.growing and st.grow_blocked['column:iron-ore'], 'the doubled column is kept')
        end)
        rec.auto = was e.clear_items_inside()
        assert(ok, err)"#,
    )
    .await?;
    // Every job goes through and the part is never there: the fifth time the build is given up. A goal's is blocked for
    // it, the ore lines rest half an hour and are planned anew, a part that was destroyed doesn't count.
    case(
        server,
        "churn",
        r#"local ap, J, C = mod('autopilot'), mod('jobs'), mod('churn')
        local was = rec.auto
        rec.auto = {fails = {}, skip = {}, skipped = {}}
        rec.placed = nil
        local st = rec.auto
        local made = {}
        local function job(auto)
          local j = {kind = 'steps', describe = 'building', auto = auto}
          rec.job = j
          local belt = put('transport-belt', 20.5, 20.5)
          J.on_placed(rec, belt)
          return j, belt
        end
        local function run(auto, destroyed)
          local j, belt = job(auto)
          if destroyed then C.died(belt) end
          J.finish(rec, j, true)
          belt.destroy()
        end
        local ok, err = pcall(function()
          local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
          for _ = 1, 8 do run({goal_id = goal.id, label = 'iron-gear-wheel line'}, true) end
          assert(goal.status ~= 'BLOCKED', 'blocked for parts that were destroyed')
          for i = 1, 4 do run({goal_id = goal.id, label = 'iron-gear-wheel line'}) end
          assert(goal.status ~= 'BLOCKED', 'blocked too soon: ' .. tostring(goal.reason))
          run({goal_id = goal.id, label = 'iron-gear-wheel line'})
          assert(goal.status == 'BLOCKED', 'a goal puts the same belt down five times and goes on')
          assert(tostring(goal.reason):find('transport-belt at 20.5,20.5 was put down 5 times', 1, true), tostring(goal.reason))
          G.cancel(rec.id, goal)
          rec.placed = nil
          for _ = 1, 5 do run({fix = 'ore_lines'}) end
          assert(st.lines_rest == game.tick + 30 * 3600 and st.lines_retry_at == st.lines_rest and st.skipped.ore_lines,
            'the ore lines are not left for half an hour')
          assert((st.fails.ore_lines or 0) == 0, 'the ore lines are given up for good')
          rec.placed = nil
          for _ = 1, 5 do run({fix = 'grow'}) end
          assert(st.fails.grow == ap.MAX_FAILS, 'growth puts the same belt down five times and goes on')
        end)
        rec.auto, rec.job, rec.placed = was, nil, nil
        assert(ok, err)"#,
    )
    .await?;
    // A goal whose plan has two parts on one spot: planned anew once, then blocked with the reason.
    case(
        server,
        "doubled_goal",
        r#"local U, place, C = mod('util'), mod('autopilot_place'), mod('cells')
        local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
        local places = {{'transport-belt', {position = {x = 20.5, y = 20.5}, direction = 1}},
          {'underground-belt', {position = {x = 20.5, y = 20.5}, direction = 2, belt_type = 'input'}}}
        -- (What a goal's build does with its plan.)
        local function step()
          goal.block = goal.block or {}
          U.during(rec, 'deciding_goal', goal, place.stage, rec, mod('autopilot').survey(rec), {label = goal.item .. ' line', places = places, row = 'try', as_stands = true})
          return C.doubled_plan(rec, goal)
        end
        local ok, err = pcall(function()
          assert(step() and not goal.block and goal.status ~= 'BLOCKED', 'not planned anew: ' .. tostring(goal.status))
          assert(step() and goal.status == 'BLOCKED', 'it waits for ever on a plan it can not build')
          assert(tostring(goal.reason):find('two parts on one spot', 1, true), tostring(goal.reason))
        end)
        G.cancel(rec.id, goal)
        assert(ok, err)"#,
    )
    .await?;
    // A goal stopped this way is resumed: its one planning anew is had again, and a doubled plan is dropped.
    case(
        server,
        "conflict_resume",
        r#"local T = mod('tools')
        local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
        goal.block, goal.replanned, goal.plan_doubled = {cells = {}}, true, true
        rec.placed = {x = {n = 4, tick = game.tick}}
        G.block(rec, goal, 'LAYOUT_CONFLICT', 'two parts on one spot')
        local ok, err = pcall(function()
          T.run(rec.id, 'goal', {action = 'resume', id = goal.id})
          assert(goal.status == 'ACTIVE' and not goal.replanned and not goal.block and not rec.placed,
            serpent.line({goal.status, goal.replanned, goal.block ~= nil, rec.placed ~= nil}))
          -- (Where part of a column stands, the block is kept and moved: its machines are taken up first, never a second column.)
          local part = put('assembling-machine-1', 35.5, -25.5)
          mod('parts').bind(rec.id, goal, part)
          goal.block, goal.plan_doubled = {cells = {}, placed = true}, true
          G.block(rec, goal, 'LAYOUT_CONFLICT', 'two parts on one spot')
          T.run(rec.id, 'goal', {action = 'resume', id = goal.id})
          assert(goal.status == 'ACTIVE' and goal.block and goal.moving and not goal.block.placed,
            'a second column beside the first: ' .. serpent.line({goal.status, goal.block ~= nil, goal.moving}))
          -- (A line can't be moved so: said, and left blocked.)
          goal.block, goal.plan_doubled, goal.line, goal.moving = {cells = {}}, true, {mode = 'belt'}, nil
          G.block(rec, goal, 'LAYOUT_CONFLICT', 'two parts on one spot')
          local ok2, why = pcall(T.run, rec.id, 'goal', {action = 'resume', id = goal.id})
          assert(not ok2 and tostring(type(why) == 'table' and why.message or why):find('cancel it and ask again', 1, true)
            and goal.status == 'BLOCKED', serpent.line({ok2, why, goal.status}))
          goal.line = nil
          part.destroy()
        end)
        G.cancel(rec.id, goal)
        assert(ok, err)"#,
    )
    .await?;
    // The ore lines resting keep a plan of which something stands, and drop one of which nothing does; a doubled one that
    // stands in part goes on counting while the next is laid out.
    case(
        server,
        "rest_keeps",
        r#"local ap, lines = mod('autopilot'), mod('autopilot_ore_lines')
        local was = rec.auto
        rec.auto = {fails = {}, skip = {}, skipped = {}}
        local st = rec.auto
        local furnace = put('stone-furnace', 25, -25)
        mod('built').add(rec, furnace)
        local places = {{'stone-furnace', {position = {x = 25, y = -25}, direction = 0}},
          {'transport-belt', {position = {x = 27.5, y = -24.5}, direction = 1}}}
        local function plan(list) return {done = false, surface = s.name, places = list, parts = {['25,-25'] = 'stone-furnace'}} end
        local ok, err = pcall(function()
          local standing = plan(places)
          st.ore_plan = standing
          lines.rest(rec, 'never stayed')
          assert(st.ore_plan == standing and st.lines_rest > game.tick, 'a plan that stands in part is dropped')
          st.ore_plan = plan({places[2]})
          lines.rest(rec, 'never stayed')
          assert(not st.ore_plan and st.skipped.ore_lines, 'a plan with nothing standing is kept')
          st.lines_rest = nil
          st.ore_plan = plan({places[1], places[2], {'underground-belt', {position = {x = 27.5, y = -24.5}, direction = 2}}})
          lines.ore_lines(rec, ap.survey(rec))
          assert(not st.ore_plan and st.old_lines, 'what stands of a doubled plan is forgotten')
          local counted = false
          for _, f in ipairs(ap.survey(rec).line_furnaces) do counted = counted or f == furnace end
          assert(counted, 'its furnace is no longer the lines\'')
          -- (All of it taken down: forgotten, and its ground free.)
          furnace.destroy() st.lines_rest = game.tick + 100
          lines.ore_lines(rec, ap.survey(rec))
          assert(not st.old_lines, 'a layout nothing stands of holds its ground')
        end)
        rec.auto = was if furnace.valid then furnace.destroy() end
        assert(ok, err)"#,
    )
    .await?;
    // A part an enemy destroys is put back as often as it takes, whatever its type.
    case(
        server,
        "died_any",
        r#"local J = mod('jobs')
        local goal = G.add(rec, 'iron-gear-wheel', 30, 'PLAYER')
        rec.placed = nil
        local ok, err = pcall(function()
          for _ = 1, 8 do
            local tank = put('storage-tank', 30.5, -25.5)
            local job = {kind = 'steps', describe = 'building', auto = {goal_id = goal.id, label = 'line'}}
            rec.job = job
            J.on_placed(rec, tank)
            J.finish(rec, job, true)
            tank.die('enemy')
          end
          assert(goal.status ~= 'BLOCKED', tostring(goal.reason))
        end)
        G.cancel(rec.id, goal)
        rec.job, rec.placed = nil, nil
        assert(ok, err)"#,
    )
    .await
}
