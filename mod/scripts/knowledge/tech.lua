-- Which technology opens a thing, and what to research first on the way: one answer for the status, the plan and the goals.
-- Never a disabled or hidden technology, nor one behind a disabled one; a trigger technology is said with what triggers it.
local core_proto = require("scripts.core.proto")
local sorted = require("scripts.core.sorted")

local M = {}

-- 2.0 unlocks early technologies by doing things (crafting, mining, building), not in labs.
function M.trigger_text(trigger)
  local function name(x) return type(x) == "table" and (x.name or x[1]) or x end
  -- 2.x lists entities (`entities`, e.g. {"iron-ore"}); older prototypes had one `entity`.
  local listed = type(trigger.entities) == "table" and trigger.entities[1] or nil
  local what = name(trigger.item) or name(trigger.entity) or name(listed)
  local verbs = {["craft-item"] = "craft", ["mine-entity"] = "mine", ["build-entity"] = "build",
    ["craft-fluid"] = "produce", ["send-item-to-orbit"] = "launch", ["capture-spawner"] = "capture"}
  if trigger.type == "create-space-platform" then return "create a space platform" end
  -- (A capture trigger with no entity of its own takes any nest.)
  if trigger.type == "capture-spawner" and not what then what = "an enemy nest" end
  return (verbs[trigger.type] or trigger.type) .. ((trigger.count or 1) > 1 and (" " .. trigger.count) or "") .. (what and (" " .. what) or "")
end

-- How far `force` is with `tech`, 0 to 1: the labs' progress when it is what they are on, else what it has kept.
function M.progress(force, tech)
  local current = force.current_research
  return current and current.name == tech.name and force.research_progress or tech.saved_progress
end

-- Unresearched technologies up to and including `tech`, prerequisites first (by name).
function M.path(tech)
  local order, seen = {}, {}
  local function visit(t)
    if t.researched or seen[t.name] then return end
    seen[t.name] = true
    for _, name in ipairs(sorted.keys(t.prerequisites)) do visit(t.prerequisites[name]) end
    order[#order + 1] = t
  end
  visit(tech)
  return order
end

-- Whether `tech` can be the answer (still to research, not hidden, nothing on the way to it disabled), and its path.
local function open(tech)
  if tech.researched or tech.prototype.hidden then return nil end
  local path = M.path(tech)
  for _, t in ipairs(path) do if not t.enabled then return nil end end
  return path
end

-- Whether nothing on the way to technology `name`, itself too, is disabled.
local function passable(name, state, known)
  if known[name] ~= nil then return known[name] end
  local s = state(name)
  local ok = s == 1 or s == 2
  if s == 2 then
    for before in pairs(prototypes.technology[name].prerequisites) do ok = ok and passable(before, state, known) end -- (all of them: no order in it)
  end
  known[name] = ok
  return ok
end

-- The same yes or no as `open`, for a plan, which asks it of thousands of recipes: `state(name)` says 1 researched, 2 to research, 3 disabled,
-- and `known` keeps what was found for as long as those stand (a big pack's tree walked again for each recipe took seconds).
function M.can_open(name, state, known)
  return state(name) == 2 and not prototypes.technology[name].hidden and passable(name, state, known)
end

-- Of the technologies `names`, the one to research: the fewest to research on the way, then by name. And its path; nil: none
-- of them can be.
function M.best(force, names)
  local best, best_path
  for _, name in ipairs(names) do
    local tech = force.technologies[name]
    local path = tech and open(tech)
    if path and (not best or #path < #best_path or (#path == #best_path and name < best.name)) then best, best_path = tech, path end
  end
  return best, best_path
end

-- The technology to research for recipe `recipe` (a name), and its path.
function M.opening(force, recipe) return M.best(force, core_proto.unlockers(recipe)) end

-- The first to research on the way to `tech` (`tech` itself when nothing is before it).
function M.first(tech) return M.path(tech)[1] or tech end

-- The first technology on `path` the game keeps disabled (a mod opens it later), by name; nil: all open.
function M.shut(path)
  for _, t in ipairs(path) do if not t.enabled then return t.name end end
end

-- What to say of one that isn't open.
function M.shut_text(name)
  return name .. " isn't open yet: nothing can research it until the game (a mod) opens it"
end

-- What to say when `recipes` (prototypes, of `item`) have nothing to research because it isn't open; nil: that's not why.
function M.not_open_for(force, recipes, item)
  for _, recipe in ipairs(recipes) do
    for _, name in ipairs(core_proto.unlockers(recipe.name)) do
      local tech = force.technologies[name]
      local shut = tech and not tech.researched and not tech.prototype.hidden and M.shut(M.path(tech))
      if shut then
        return "A recipe for " .. item .. " is behind " .. shut ..
          ", which isn't open yet: nothing can research it until the game (a mod) opens it"
      end
    end
  end
end

-- "automation", or "steam-power (craft 50 iron-plate)".
function M.text(tech)
  local trigger = tech.prototype.research_trigger
  return tech.name .. (trigger and (" (" .. M.trigger_text(trigger) .. ")") or "")
end

-- One line for a research list: what it takes, and whether it can start now.
function M.line(tech)
  local trigger = tech.prototype.research_trigger
  local text
  if trigger then
    text = tech.name .. ": unlocks when you " .. M.trigger_text(trigger)
  else
    local parts = {}
    for _, i in ipairs(tech.research_unit_ingredients) do parts[#parts + 1] = i.name end
    local minutes = tech.research_unit_count * tech.research_unit_energy / 3600
    text = tech.name .. ": " .. (#parts > 0 and (tech.research_unit_count .. " x (" .. table.concat(parts, " + ") .. ") in labs") or
      "in labs, no science packs") .. ", about " ..
      math.max(1, math.ceil(minutes)) .. " lab-minutes"
  end
  return text .. (core_proto.prerequisites_done(tech) and " (ready now)" or "")
end

return M
