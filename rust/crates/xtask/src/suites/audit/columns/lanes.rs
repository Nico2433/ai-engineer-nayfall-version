//! The science belt keeps each pack on its own lane, whatever of it is destroyed and put back.
use super::super::{case, wanted};
use super::RUN;
use crate::R;
use crate::server::Server;
use crate::suites::util::wait_ticks;

/// The bus's red science on the south lane, and what is asked of its belt. The other lane is green's.
const BELT: &str = r#"local bus, red = mod('bus'), 'automation-science-pack'
  local function plan() return {done = true, surface = s.name, parts = {}, frame = {m = mod('frame').make(1), x0 = -30, y0 = 0, X = 0, top = 6, bottom = 6, width = 18, columns = true, turned = true}} end
  local g = bus.geometry(rec.auto and rec.auto.ore_plan or plan())
  local join = bus.feeder_x(g, 0) + 7
  local function belt(tx, ty) return s.find_entities_filtered{type = 'transport-belt', position = bus.tile(g, tx, ty), radius = 0.3}[1] end
  local function wrong() local n = 0 for tx = g.X + 2, join do local b = belt(tx, 1) n = n + (b and b.get_transport_line(2).get_item_count(red) or 0) end return n end
  -- (Builds what the goal asks for; after each part the riser's packs must have no curve to run round.)
  local function build(goal)
    for i = 1, 900 do
      storage.tick_budget, storage.outpost_turn = nil, nil
      local a, why = mod('util').during(rec, 'deciding_goal', goal, cells.decide, rec, mod('autopilot').survey(rec), goal, h)
      local n = 0
      for _, st in ipairs(a and a.args and a.args.steps or {}) do
        if st.action == 'place' then
          n = n + apply({args = {steps = {st}}}, goal)
          local b = belt(join, 1)
          assert(not b or b.belt_shape == 'straight', 'the riser joins in a curve after ' .. st.item .. ' at ' .. st.x .. ',' .. st.y)
        end
      end
      if goal.status ~= 'ACTIVE' or goal.block and goal.block.placed and n == 0 then return a, why end
    end
  end
"#;

/// Built, then the row's end and the riser's end lost at once (what biters did in a game of seed 1177), then the row's end with the
/// join, then the tile behind the join alone, with the riser full. No ghosts, as before robots are researched: a ghost of the belt behind the join keeps it straight.
const LOSE: &str = r#"fresh(58) e.teleport({-45, 20}) kit() e.insert{name = 'iron-plate', count = 2000}
  for _, n in ipairs({'splitter', 'underground-belt', 'lab'}) do e.insert{name = n, count = 40} end e.insert{name = 'transport-belt', count = 800} e.insert{name = 'small-electric-pole', count = 100}
  rec.auto = {fails = {}, skip = {}, skipped = {}, ore_plan = plan()}
  put('electric-energy-interface', -40, 14) put('medium-electric-pole', -37.5, 14.5)
  local goal = G.add(rec, red, 30, 'PLAYER')
  build(goal)
  assert(goal.block and goal.block.science and goal.block.science.lane == 'south', 'not on the science belt: ' .. goal.status .. ' ' .. tostring(goal.reason))
  assert(goal.block.placed, 'not built: ' .. goal.status .. ' ' .. tostring(goal.reason))
  storage.t_goal = goal
  rec.auto.science_lanes['logistic-science-pack'] = 'north'
  f.create_ghost_on_entity_death = false
  for _, lost in ipairs({{{join + 1, 1}, {join - 1, 1}, {join, 2}, {join, 3}}, {{join + 1, 1}, {join, 1}}}) do
    for _, at in ipairs(lost) do belt(at[1], at[2]).die() end
    goal.parts_checked = nil
    build(goal)
    for _, at in ipairs(lost) do assert(belt(at[1], at[2]), 'not put back: ' .. at[1] .. ',' .. at[2]) end
  end
  belt(join + 1, 1).die()
  for _, ty in ipairs({2, 3, 10, 11, 12, 13, 14, 15, 16}) do
    local b = belt(join, ty)
    for at = 0, b and 0.8 or -1, 0.25 do b.get_transport_line(2).insert_at(at, {name = red, count = 1}) end
  end
  -- (The engineer does nothing about it by itself meanwhile.)
  storage.t_goals, storage.goals = storage.goals, {}"#;

/// They ran round the curve; the belt is put back, and the goal's next job takes them off again.
const TAKE: &str = r#"local goal = storage.t_goal
  storage.goals, storage.t_goals, f.create_ghost_on_entity_death = storage.t_goals, nil, true
  assert(wrong() > 0, 'no pack ran round the curve: the scene shows nothing')
  goal.parts_checked, goal.strays_at = nil, nil
  local a, why = build(goal)
  assert(belt(join + 1, 1), 'the belt behind the join is not put back')
  assert(a and a.kind == 'steps', wrong() .. ' packs stay on the other lane: ' .. serpent.line({a, why}))
  mod('jobs').start(rec, a.kind, a.args, {label = 'lanes'})"#;

const FREE: &str = r#"local labs = 0
  for _, l in ipairs(s.find_entities_filtered{type = 'lab'}) do labs = labs + l.get_item_count(red) end
  local n, held, job = wrong(), e.get_item_count(red), rec.job and rec.job.describe
  storage.t_goal = nil fresh(58)
  assert(n == 0, n .. ' packs still on the other lane; job ' .. tostring(job))
  assert(held == 0 and labs > 0, 'not in a lab: held ' .. held .. ', in labs ' .. labs .. '; job ' .. tostring(job))"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    const NAME: &str = "pack_lanes";
    if !wanted(NAME) {
        return Ok(());
    }
    case(server, NAME, &[RUN, BELT, LOSE].concat()).await?;
    wait_ticks(server, 900).await?;
    case(server, NAME, &[RUN, BELT, TAKE].concat()).await?;
    wait_ticks(server, 1200).await?;
    case(server, NAME, &[RUN, BELT, FREE].concat()).await
}
