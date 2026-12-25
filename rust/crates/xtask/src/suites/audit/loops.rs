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
    // Every job goes through and the part is never there: the fifth time the build is given up, and said.
    case(
        server,
        "churn",
        r#"local ap = mod('autopilot')
        local was = rec.auto
        rec.auto = {fails = {}, skip = {}, skipped = {}}
        local st = rec.auto
        local function job(extra)
          return {describe = 'building the ore lines to the smelting area', auto = {fix = 'ore_lines'},
            steps = {{action = 'place', item = 'transport-belt', x = 20.5, y = 20.5}, {action = 'place', item = 'transport-belt', x = 40.5 + extra, y = 20.5}}}
        end
        local ok, err = pcall(function()
          for i = 1, 4 do ap.finished(rec, job(i), true) end
          assert(not st.fails.ore_lines, 'given up too soon')
          ap.finished(rec, job(5), true)
          assert(st.fails.ore_lines == ap.MAX_FAILS, 'the same belt put down five times and it goes on')
          local said = tostring(st.said and st.said.ore_lines)
          assert(said:find('put down 5 times and never stayed'), said)
        end)
        rec.auto = was
        assert(ok, err)"#,
    )
    .await
}
