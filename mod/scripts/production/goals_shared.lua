-- A part one goal of the owner's already makes: another counts on it when it has that much to spare (its rate less what
-- others count on), else plans its own, and says which. The claim is kept on the counting goal (`counts_on`, by item:
-- {goal, need a minute}); its machines are fed from the maker's output chests. Part of goals (facade).
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")

local P = {}

function P.init(M, shared)
  local ledger = shared.ledger

  local function makes_it(g, item, surface)
    return g.item == item and g.surface == surface and g.kind == "automate" and not (g.products or g.farm or g.recycle)
      and (g.status == "ACTIVE" or g.status == "COMPLETE")
  end

  -- What of goal `id`'s output of `item` the others already count on, a minute.
  local function claimed(rec, id, item)
    local n = 0
    for _, g in ipairs(ledger(rec.id).list) do
      local c = g.status ~= "CANCELLED" and g.counts_on and g.counts_on[item]
      if c and c.goal == id then n = n + c.need end
    end
    return n
  end

  -- For plan `p` of a goal for `item` (planned with `supplied`; `again` plans it with another such set): the plan counting on
  -- other goals' output where that is enough, what it was planned with, the claims, and a line for each part another goal makes.
  function M.share_parts(rec, item, p, supplied, again)
    local surface, makers, said = rec.entity.surface.name, {}, {}
    local more = {}
    for k in pairs(supplied) do more[k] = true end -- (a set's copy: no order in it)
    -- (From the goal's own machines down: a part counted on takes its own parts out of the plan.)
    for i = #p.recipes, 1, -1 do
      local entry = p.recipes[i]
      local part = entry.item
      if part and part ~= item and not entry.fluid and not more[part] and prototypes.item[part] then
        for _, g in ipairs(ledger(rec.id).list) do
          if makes_it(g, part, surface) then
            local spare = g.rate - claimed(rec, g.id, part)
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

  -- The output chests of the goals counted on (`counts`) for the items of `list` ({{item, n}}), and, when none of them holds
  -- an item yet one of its makers is running, what to wait for.
  function M.counted_chests(rec, counts, list)
    local e, out, wait = rec.entity, {}, nil
    for _, want in ipairs(list) do
      local c = counts[want[1]]
      for _, g in ipairs(c and ledger(rec.id).list or {}) do
        local b = g.id == c.goal and makes_it(g, want[1], e.surface.name) and g.block
        if b then
          local spots, held = {b.fluid and b.fluid.chest}, 0
          for _, u in ipairs(b.direct and b.direct.units or {}) do spots[#spots + 1] = u.chest end
          for _, o in ipairs(b.outputs or {}) do spots[#spots + 1] = o.chest end
          for _, at in pairs(spots) do
            local chest = e.surface.find_entities_filtered{type = "container", force = e.force, position = at, radius = 0.6}[1]
            if chest then out[#out + 1] = chest; held = held + chest.get_item_count(want[1]) end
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
