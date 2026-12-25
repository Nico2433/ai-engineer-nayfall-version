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
          local action, why, steps = place.place_all(rec, w, places, nil, 'ore lines')
          assert(not steps and not action, 'it goes on to build a plan with two parts on one tile')
          assert(tostring(why):find('two parts on one spot'), tostring(why))
          st.ore_plan = {done = false, surface = s.name, places = places, parts = {}}
          local _, said = lines.ore_lines(rec, w)
          assert(not st.ore_plan and said == 'ore lines: planning the layout', 'the plan is kept: ' .. tostring(said))
          -- (The new one comes out the same: it is not taken, it is said why, and it is tried again later.)
          put('electric-energy-interface', 30, 30) put('small-electric-pole', 27.5, 30.5) st.home = {x = 28, y = 30}
          st.lines_work = {done = true, steps = 1, plan = {places = places, parts = {}}}
          lines.ore_lines(rec, w)
          assert(not st.ore_plan and st.skipped.ore_lines and st.lines_retry_at > game.tick, 'the doubled layout is taken')
          assert(tostring(st.lines_why):find('two parts on one spot'), tostring(st.lines_why))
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
          U.during(rec, 'deciding_goal', goal, place.place_all, rec, mod('autopilot').survey(rec), places, nil, goal.item .. ' line')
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
    .await
}
