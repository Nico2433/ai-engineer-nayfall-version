-- What a goal does without a part a player took out: paused when nothing can come of it, said, and taken up again. And what a
-- goal another stands in for does: paused, and taken up when it is gone.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M).
-- Which parts stand and who took one out is knowledge/parts.lua's, which puts a goal on its `watch`.

local util = require("scripts.core.util")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local parts = require("scripts.knowledge.parts")
local words = require("scripts.words.init")

local P = {}

function P.init(M)
  local WAIT = 2 * 3600 -- ticks a goal with a part out may give nothing before it is paused

  -- Nothing can come of the goal without `part`: no other drill, tower or machine of its kind stands, or it was the
  -- last of its output chests.
  local MAKERS = {["mining-drill"] = true, ["agricultural-tower"] = true, ["assembling-machine"] = true, furnace = true}

  local function vital(goal, part)
    if MAKERS[part.type] then
      for _, other in pairs(goal.parts) do
        if other.type == part.type and not other.removed then return false end
      end
      return true
    end
    local spots = goal.farm and {} or M.output_spots(goal) -- (a farm's chest is a part like any other)
    local mine = false
    for _, p in ipairs(spots) do
      local other = goal.parts[parts.tile_key({x = p.x or p[1], y = p.y or p[2]})]
      if other and other.removed then mine = mine or other == part
      else return false end
    end
    return mine
  end

  -- What only a missing pole explains in a machine that stands still, and what no missing part explains.
  local DARK = {no_power = true, not_plugged_in_electric_network = true, low_power = true}
  local OF_ITSELF = {no_minable_resources = true, no_recipe = true}
  local AT_IT = {working = true, waiting_for_plants_to_grow = true}
  local status_names

  -- Whether nothing coming of `goal` for a while has another reason than what was taken out, by its machines' own status: one of
  -- them works, its output chests are full, a removed machine has others beside it that do its work, or what they stand on is
  -- nothing the missing part gives.
  local function not_the_part(rec, goal)
    if not goal.evaluated then return true end
    if not status_names then
      status_names = {}
      for name, v in pairs(defines.entity_status) do status_names[v] = name end
    end
    local chests = goal.farm and {} or M.output_chests(rec.entity, goal)
    local full = #chests > 0
    for _, c in ipairs(chests) do full = full and c.get_inventory(defines.inventory.chest).is_full() end
    if full then return true end
    local idle, beside, stands = {}, {}, {}
    for _, part in pairs(goal.parts or {}) do
      -- (What stands on its spot: a player may have upgraded it since.)
      local x = MAKERS[part.type] and parts.stands_at(game.surfaces[goal.surface], rec.entity.force, part.name, {x = part.x, y = part.y})
      if x then
        stands[part] = true
        local status = status_names[x.status]
        if AT_IT[status] then return true end
        local recipe = x.type == "assembling-machine" and x.get_recipe()
        beside[part.type], beside[part.type .. ":" .. (recipe and recipe.name or "")] = true, true
        idle[#idle + 1] = status or ""
      end
    end
    if #idle == 0 then return false end
    local pole, other = false, false
    for _, part in pairs(goal.parts or {}) do
      if part.removed and not stands[part] then
        if part.type == "electric-pole" then pole = true
        -- (One whose recipe isn't known has any machine of its kind beside it.)
        elseif not MAKERS[part.type] or not beside[part.type .. (part.recipe and (":" .. part.recipe) or "")] then other = true end
      end
    end
    for _, status in ipairs(idle) do
      if DARK[status] and pole or not DARK[status] and not OF_ITSELF[status] and other then return false end
    end
    return true
  end

  local function progress(goal)
    if goal.outpost then return goal.outpost.delivered or 0 end
    if goal.farm then return goal.farm.harvested or 0 end
    return goal.made or 0
  end

  local function pause_over(owner, goal, why)
    local _, by_name = parts.removed(goal)
    M.pause(owner, goal, "PAUSED_BY_OWNER")
    goal.parts_paused = true
    goal.reason = words.say({code = "paused_by_owner", because = why})
    goal.evaluated = nil
    return by_name
  end

  -- How the goal's event ends. What somebody took down is their choice: no invitation to resume.
  local function back(goal)
    return goal.parts_theirs and ("It stays out: resume goal " .. goal.id .. " only if asked") or ("To have it back: resume goal " .. goal.id)
  end

  -- Too little comes of `goal` without what a player took out: paused, and said.
  function M.give_up_over_parts(owner, goal, why)
    local by_name = pause_over(owner, goal, why)
    M.news(owner, goal, "PART_REMOVED: " .. why .. " (" .. parts.counts_text(by_name) .. " taken out): paused. " .. back(goal))
  end

  -- The parts taken since the last look: the goal pauses over the last of them nothing can come of it without.
  local function judge_taken(owner, goal)
    local taken = goal.parts_taken
    if not taken then return end
    goal.parts_taken = nil
    for i = #taken, 1, -1 do
      local part = goal.parts and goal.parts[taken[i]]
      if part and part.removed and M.running(goal) and vital(goal, part) then
        pause_over(owner, goal, "the " .. part.name .. " at (" .. part.x .. "," .. part.y .. ") was taken out")
      end
    end
  end

  -- Another (`by`) makes what `goal` makes: paused as the autopilot's, saying `why`; its own reason is kept for after.
  function M.stand_in(id, goal, by, why)
    if goal.status ~= "PAUSED" then M.pause(id, goal, nil, "autopilot") end
    goal.superseded, goal.reason_before, goal.reason = by, goal.reason, why
    M.touch(goal, id)
  end

  -- What stood in for `goal` is gone: one a player didn't pause goes on (keep-busy's own once it is on: `busy`).
  function M.stand_down(id, goal, busy)
    -- (A save from before kept nobody: what stood in paused it.)
    if goal.paused_by ~= "player" then
      if goal.origin == "PLAYER" or busy then M.come_back(id, goal)
      else goal.paused_by = "autopilot" end
    end
    goal.reason, goal.superseded, goal.reason_before = goal.reason_before, nil, nil
    M.touch(goal, id)
  end

  -- A goal nothing can come of without what was just taken is paused; what was taken out is said once it has been quiet for a moment,
  -- and a goal that has given nothing since is paused too. Only goals with a part out are looked at.
  function M.parts_watch()
    local watch = storage.parts and storage.parts.watch
    for i = #(watch or {}), 1, -1 do
      local owner, goal = watch[i].owner, watch[i].goal
      util.guarded("the parts watch", owner, function()
        if goal.status == "CANCELLED" then goal.parts_news, goal.parts_out = nil, nil end
        -- (Every part is back: one paused over them goes on.)
        if goal.parts_paused and goal.status == "PAUSED_BY_OWNER" and parts.removed(goal) == 0 then M.take_up(owner, goal) end
        judge_taken(owner, goal)
        local news = goal.parts_news
        if news and game.tick - news.tick >= parts.QUIET then
          goal.parts_news = nil
          M.news(owner, goal, "PART_REMOVED: " .. parts.counts_text(news.counts) .. " of the " .. goal.item .. " goal taken out" ..
            (news.who and (" by " .. table.concat(news.who, ", and ")) or " by hand") .. "; not put back" ..
            (goal.status == "PAUSED_BY_OWNER" and ", and the goal is paused: nothing comes of it without" or
              goal.status == "BLOCKED" and "" or ", the rest goes on") ..
            (goal.status == "BLOCKED" and (". The goal is blocked, and resuming doesn't mend that: " .. (goal.reason or "?") ..
              ". Once it is mended, resume goal " .. goal.id .. " puts them back") or (". " .. back(goal))))
        end
        local out = goal.parts_out
        if out then out.at = out.at or progress(goal) end
        -- (Time it stands blocked or paused isn't time it gives nothing.)
        if out and not M.running(goal) then out.tick, out.at = game.tick, progress(goal) end
        local rec = out and game.tick - out.tick >= WAIT and M.running(goal) and storage.engineers[owner]
        if rec and rec.entity and rec.entity.valid then
          -- (Nothing is judged from another surface: looked at again once the engineer is there.)
          local here = rec.entity.surface.name == goal.surface
          if here then
            goal.evaluated = nil
            M.evaluate(rec, goal)
          end
          -- (Nor is one still going up: it is built first, the spot left empty, and has a whole wait after that.)
          local kind, p = goal_kinds.of(goal), goal.block or goal.outpost
          local going = kind.going_up and kind.going_up(goal) or p ~= nil and not p.placed
          if not here or going or out.going or progress(goal) > out.at or M.running(goal) and not_the_part(rec, goal) then
            out.tick, out.at, out.going = game.tick, progress(goal), going or nil
          elseif M.running(goal) then
            goal.parts_out = nil
            local by_name = pause_over(owner, goal, "it has given nothing since a part was taken out")
            M.news(owner, goal, "PART_REMOVED: the " .. goal.item .. " goal gives nothing without " ..
              parts.counts_text(by_name) .. ": paused. " .. back(goal))
          end
        end
        if not (goal.parts_news or goal.parts_out) then table.remove(watch, i) end
      end)
    end
  end
end

return P
