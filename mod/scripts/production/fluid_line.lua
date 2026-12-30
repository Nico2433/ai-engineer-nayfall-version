-- Fluid lines: a goal whose one recipe takes one fluid, pumped from tiles of
-- it, and makes items in one machine: an offshore pump on a real shore near home, surface pipes to the machine's
-- input port, the machine with its recipe, and an inserter taking its output into a chest (a pole and a line from
-- the network for an electric machine). Every part that freezes here is kept warm (a heat source, or a compat
-- pack: Obsidiax heats our builds within 4 tiles of lava).
--
-- The search (M.search) is bounded and deterministic: shore tiles nearest home first (ties by x, y), at most
-- MAX_PUMPS pump spots, for each the machine spots nearest the pump (ties by x, y, direction), at most MAX_ROUTES
-- pipe routes in all, each a 4-neighbour BFS over at most MAX_NODES tiles in a window round the pump. Pipes never
-- go next to an unrelated fluid entity (it would join that system), the machine's other ports, reserved areas
-- (other goals, towers' planting areas, the power plant's room) or the line's own parts. No time cut-offs.
--
-- Stepped: `M.step` does at most WORK units of the search a tick, one goal
-- and owner at a time (util.turn, shared with outposts), its cursors plain data on the goal (`goal.fluid_search`:
-- shore boxes, pump spots, machine spots, the BFS queue), so a save mid-planning goes on where it was. Derived
-- tables (memos, a pump's machine spots) live in RT, weak and rebuilt when missing: they are pure functions of the
-- prototypes and the map, and no cursor counts what they hold. `M.search` is the same search run to its end.
--
-- A row of machines: when the rate takes more than one machine, the first is planned as
-- above and each further one by a branch search (`o.branch`): the same sites search with the line's own header tiles (the
-- pump's pipes and the branches so far) as the pseudo-pumps it routes from, out of the whole layout so far. Each branch
-- is a block of its own in `block.row` (slot 2, 3...), sharing the pump record, the unit bindings and the owner's removals
-- with slot 1, so every function that works on one block (places, diagnose, bound, safe_part) works on each slot; the
-- block's lists (cells, machines, outputs, boxes, area) hold every slot. The header is the goal's own: it starts from its
-- pump and never touches another goal's pipes (claims keep them apart, as for any line).
--
-- Prototypes and the map only; it requires nothing that requires it (goals.lua and cells.lua use it).

local goal_kinds = require("scripts.knowledge.goal_kinds")
local M = {}
local shared = {} -- locals shared between the parts (read once at load, never reassigned)

-- same load order as before the split: dependencies first
require("scripts.core.util")
require("scripts.core.geometry")
require("scripts.core.layout")
require("scripts.knowledge.plan")
require("scripts.knowledge.site")
require("scripts.compat.loader")

require("scripts.production.fluid_line_geometry").init(M, shared)
require("scripts.production.fluid_line_search").init(M, shared)
require("scripts.production.fluid_line_routes").init(M, shared)
require("scripts.production.fluid_line_sites").init(M, shared)
require("scripts.production.fluid_line_graph").init(M, shared)
require("scripts.production.fluid_line_layout").init(M, shared)
require("scripts.production.fluid_line_place").init(M, shared)
require("scripts.production.fluid_line_verify").init(M, shared)
require("scripts.production.fluid_line_outlets").init(M, shared)

-- (Its other machines take what the base supplies, though its view says its pump feeds it.)
goal_kinds.add("fluid", {stays = true, tells_fed = true, resource = function(goal) return goal.fluid.fluid end,
  places = function(rec, goal)
    local b, e = goal.block, rec.entity
    return b and M.places(b, e.surface, e.force, goal, rec) or nil
  end})

return M
