-- A part one goal of the owner's already makes: another counts on it when it has that much to spare (its rate less what
-- others count on), else plans its own, and says which. The claim is kept on the counting goal (`counts_on`, by item:
-- {goal, need a minute}); its machines are fed from the maker's output chests. Part of goals (facade).
local util = require("scripts.core.util")
local containers = require("scripts.core.containers")
local sorted = require("scripts.core.sorted")
local ledger = require("scripts.knowledge.goals_ledger")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local parts = require("scripts.knowledge.parts")
local base_supply = require("scripts.job.base_supply")
local news = require("scripts.crew.news")
local words = require("scripts.words.init")

local P = {}

function P.init(M)
  -- Something stays on a goal's part's spot (`facts`: the stage's). The one rule: a goal that never stood is blocked and goes on once its plan
  -- fits (ground_free); one that stood keeps its status, says it once and shows it until it is gone (cells_places: still_taken). Gives the reason: a code and facts.
  function M.ground_words(rec, goal, facts)
    local why = {code = "ground_taken_resume", because = {code = "part_ground", stands = facts, label = facts.label, more = facts.more}, goal = goal.id,
      stood = M.stood(goal) or nil}
    goal.ground_taken = game.tick
    if M.stood(goal) then
      local key = facts[1].thing .. " " .. facts[1].x .. "," .. facts[1].y
      if not (goal.ground and goal.ground.key == key) then news.tell(rec, words.say({code = "goal_ground", goal = goal.id, because = why})) end
      goal.ground = {key = key, why = why, facts = facts}
    end
    return why
  end

  -- What a goal outside `build` answers then: nil and why. One being built is blocked; a finished one only says it.
  function M.ground_taken(rec, goal, facts)
    local why = M.ground_words(rec, goal, facts)
    if goal.status == "ACTIVE" then M.block(rec, goal, "NO_PLACEMENT", why) end
    return nil, why
  end

  -- Whether what stood on a part's spot, which the goal was blocked for, is gone: its own plan fits again.
  function M.ground_free(rec, goal)
    return goal.ground_taken ~= nil and M.blocked_by(goal, "NO_PLACEMENT") and M.plan_fits(rec, goal)
  end


  -- A column an earlier build stopped for something on a lost part's spot goes on with its other parts (on_configuration_changed).
  function M.unstop_columns()
    for _, id in ipairs(sorted.keys(storage.engineers)) do
      for _, goal in ipairs(ledger.book(id).list) do
        if goal.was_complete then
          if goal.status == "BLOCKED" then
            goal.status, goal.reason, goal.blockers, goal.wake, goal.ground_taken, goal.parts_checked = "COMPLETE", nil, nil, nil, nil, nil
            M.touch(goal, id)
          elseif goal.paused_from == "BLOCKED" then goal.paused_from = "COMPLETE" end
          goal.was_complete = nil
        end
      end
    end
  end

  -- What goal `g` can be counted on for, a minute: its rate; of a column that lost a machine, what those that stand give (the recipe
  -- with the fewest of its own standing limits it).
  function M.counts_for(rec, g)
    local b = g.block
    if not (g.lost and b and b.machines and not g.line) then return g.rate end
    local all, there = {}, {}
    for i, name in ipairs(b.machines) do
      local r = b.recipes[i]
      all[r] = (all[r] or 0) + 1
      if parts.stands_at(rec.entity.surface, rec.entity.force, name, M.machine_pos(b, i)) then there[r] = (there[r] or 0) + 1 end
    end
    local share = 1
    for _, r in ipairs(sorted.keys(all)) do share = math.min(share, (there[r] or 0) / all[r]) end
    return g.rate * share
  end

  -- (`spent`: it made all that a brought pile gave, and makes no more.)
  local function makes_it(g, item)
    return g.item == item and g.kind == "automate" and not goal_kinds.of(g).keeps_output and not g.spent
      and (g.status == "ACTIVE" or g.status == "COMPLETE")
  end

  -- What of goal `id`'s output of `item` the others already count on, a minute.
  local function claimed(rec, id, item)
    local n = 0
    for _, g in ipairs(ledger.book(rec.id).list) do
      local c = g.status ~= "CANCELLED" and g.counts_on and g.counts_on[item]
      if c and c.goal == id then n = n + c.need end
    end
    return n
  end

  -- For plan `p` of a goal for `item` (planned with `supplied`; `again` plans it with another such set): the plan counting on
  -- other goals' output where that is enough, what it was planned with, the claims, and a line for each part another goal makes.
  function M.share_parts(rec, item, p, supplied, again)
    local makers, said = {}, {}
    local more = {}
    for k in pairs(supplied) do more[k] = true end -- (a set's copy: no order in it)
    -- (From the goal's own machines down: a part counted on takes its own parts out of the plan.)
    for i = #p.recipes, 1, -1 do
      local entry = p.recipes[i]
      local part = entry.item
      if part and part ~= item and not entry.fluid and not more[part] and prototypes.item[part] then
        for _, g in ipairs(M.here(rec)) do
          if makes_it(g, part) then
            local spare = M.counts_for(rec, g) - claimed(rec, g.id, part)
            if spare >= entry.rate * 0.999 then
              makers[part], more[part] = g.id, true
              break
            end
            said[part] = part .. ": planned its own (goal " .. g.id .. " has " .. util.rate_text(math.max(0, spare)) ..
              " to spare, " .. util.rate_text(entry.rate) .. " needed)"
          end
        end
      end
    end
    local counts
    if next(makers) then
      p = again(more)
      supplied = more
      for _, r in ipairs(p.raw) do
        local id = makers[r.item]
        if id then
          counts = counts or {}
          counts[r.item] = {goal = id, need = r.rate}
          said[r.item] = r.item .. ": counts on goal " .. id .. " (" .. util.rate_text(r.rate) .. ")"
        end
      end
    end
    local lines = {}
    for _, part in ipairs(sorted.keys(said)) do lines[#lines + 1] = said[part] end
    return p, supplied, counts, lines
  end

  -- A maker blocked this long won't be back soon.
  local GONE_TICKS = util.RETRY_TICKS -- (a blocked goal is planned again this often)

  -- Where goal `g`'s output chests are (positions, each once): THE one list - its outpost's chest, its fluid line's, its
  -- drill-and-furnace line's (one a unit), its block's and its farm's.
  function M.output_spots(g)
    local b, spots, seen = g.block, {}, {}
    local function add(p)
      local key = p and ((p.x or p[1]) .. "," .. (p.y or p[2]))
      if key and not seen[key] then seen[key], spots[#spots + 1] = true, p end
    end
    add(g.outpost and g.outpost.chest)
    add(g.farm and g.farm.site and g.farm.site.chest)
    add(b and b.fluid and b.fluid.chest)
    for _, u in ipairs(b and b.direct and b.direct.units or {}) do add(u.chest) end
    for _, o in ipairs(b and b.outputs or {}) do add(o.chest) end
    local kind = goal_kinds.of(g)
    if kind.outputs then kind.outputs(g, add) end
    return spots
  end

  -- The chest of `force` at an output spot, or nil.
  function M.chest_at(surface, force, at)
    return util.standing_type(surface, force, containers.CHEST_TYPES, at)
  end

  -- The output chests of `g` that stand, of `e`'s force and surface, in M.output_spots' order.
  function M.output_chests(e, g)
    local out = {}
    for _, at in ipairs(M.output_spots(g)) do out[#out + 1] = M.chest_at(e.surface, e.force, at) end
    return out
  end

  -- Why goal `id` can't be counted on for `item` any more, or nil.
  local function gone(rec, id, item)
    local e = rec.entity
    for _, g in ipairs(ledger.book(rec.id).list) do
      if g.id == id then
        if g.status == "CANCELLED" or g.item ~= item then break end
        if g.status == "BLOCKED" then
          if game.tick - (g.finished or game.tick) < GONE_TICKS then return nil end
          return "goal " .. id .. " is blocked (" .. tostring(g.reason) .. ")"
        end
        if g.block and g.block.placed and next(M.output_spots(g)) and not M.output_chests(e, g)[1] then
          return "goal " .. id .. " has lost its output chest"
        end
        return nil
      end
    end
    return "goal " .. id .. " was cancelled"
  end

  -- A goal counting on a maker that is gone is planned again for that part: on another goal with it to spare, else on one
  -- of its own, added to feed it (what it has built stands). What to tell the owner, or nil.
  function M.check_makers(rec, goal)
    for _, item in ipairs(sorted.keys(goal.counts_on)) do
      local c = goal.counts_on[item]
      local why = gone(rec, c.goal, item)
      if why and util.budget_left() >= M.REPLAN_UNITS then
        util.take(M.REPLAN_UNITS)
        goal.counts_on[item] = nil
        local maker
        for _, g in ipairs(ledger.book(rec.id).list) do
          if not maker and g.id ~= c.goal and g.surface == goal.surface and makes_it(g, item) and g.rate - claimed(rec, g.id, item) >= c.need * 0.999 then maker = g end
        end
        local now
        if not maker then
          local ok, new, _, note = pcall(M.add, rec, item, c.need, goal.origin, nil, "supply:for:" .. goal.id)
          if not ok then util.unexpected("goal " .. item, new) end
          if ok and (new.status == "ACTIVE" or new.status == "COMPLETE") then
            maker, now = new, "it makes its own now (goal " .. new.id .. ")" .. (note and ("; " .. note) or "")
          else now = "it can't make its own (" .. tostring(ok and new.reason or (type(new) == "table" and new.message or new)) .. "), so it is made by hand" end
        end
        if maker then goal.counts_on[item] = {goal = maker.id, need = c.need} end
        local said = item .. ": " .. why .. "; " .. (now or ("it counts on goal " .. maker.id .. " now"))
        goal.trace[#goal.trace + 1] = "planned again: " .. said
        M.touch(goal, rec.id)
        return "The " .. goal.item .. " goal (" .. goal.id .. "): " .. said .. "."
      end
    end
  end

  -- The output chests of the goals counted on (`counts`) for the items of `list` ({{item, n}}), and, when none of them holds
  -- an item yet one of its makers is running, what to wait for.
  function M.counted_chests(rec, counts, list)
    local e, out, wait = rec.entity, {}, nil
    for _, want in ipairs(list) do
      local c = counts[want[1]]
      for _, g in ipairs(c and M.here(rec) or {}) do
        local b = g.id == c.goal and makes_it(g, want[1]) and g.block
        if b then
          local held = 0
          for _, chest in ipairs(M.output_chests(e, g)) do
            if not base_supply.barred(rec, chest) then out[#out + 1] = chest; held = held + chest.get_item_count(want[1]) end
          end
          -- (It runs: what it makes comes. Not built or stopped: made by hand like any other part.)
          if held == 0 and b.placed and not g.waiting then wait = wait or ("waiting for " .. want[1] .. " from goal " .. g.id) end
        end
      end
    end
    return out, wait
  end
end

return P
