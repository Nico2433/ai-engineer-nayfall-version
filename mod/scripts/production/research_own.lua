-- The research the engineer queues by itself, all of it through here. Only into an empty queue, and only once every pack is
-- there; taken out again when a pack has been nowhere for PATIENCE. What a player queued is never marked its own, so never
-- moved or taken out.
local by_type = require("scripts.core.built")
local crafts = require("scripts.job.crafts")
local base_supply = require("scripts.production.base_supply")
local gui = require("scripts.ui.gui")
local sorted = require("scripts.core.sorted")

local R = {}

local PATIENCE = 7200 -- ticks

-- Whether `pack` is somewhere the engineer's labs can get it from: held, being crafted, in a chest or lab, or coming out of a
-- machine.
local function there(rec, pack)
  local e = rec.entity
  if e.get_item_count(pack) > 0 or crafts.pending(rec, pack) then return true end
  for _, chest in pairs(by_type.of(rec, "container")) do
    if chest.valid and chest.get_item_count(pack) > 0 then return true end
  end
  for _, lab in ipairs(base_supply.standing(e.surface, e.force, "lab")) do
    local inv = lab.get_inventory(defines.inventory.lab_input)
    if inv and inv.get_item_count(pack) > 0 then return true end
  end
  local status = defines.entity_status
  for _, m in pairs(by_type.of(rec, "assembling-machine")) do
    local recipe = m.valid and (m.status == status.working or m.status == status.full_output) and m.get_recipe()
    for _, p in ipairs(recipe and recipe.products or {}) do
      if p.name == pack then return true end
    end
  end
  return false
end

local function missing(rec, tech)
  for _, i in ipairs(tech.research_unit_ingredients) do
    if not there(rec, i.name) then return i.name end
  end
end

local function queue_of(force)
  local out = {}
  for i, t in ipairs(force.research_queue) do out[i] = t.name end
  return out
end

-- `tech` (a LuaTechnology) queued for the engineer, when nothing else is queued and its packs are all there. True when queued.
function R.queue(rec, tech)
  local force = rec.entity.force
  if force.current_research or missing(rec, tech) or not force.add_research(tech) then return false end
  rec.own_research = rec.own_research or {}
  rec.own_research[tech.name] = {surface = rec.entity.surface.index}
  return true
end

-- The one that jumps the queue, a player's too (autopilot_defend says when): biters attacked, or pollution is reaching a
-- nest, and there is no turret. Over another research only with its packs there, else it would hold everything up (into an
-- empty queue it holds up nothing, and what makes packs works for what is queued). What ran keeps its progress.
function R.turrets_first(rec, tech)
  local force = rec.entity.force
  if force.current_research and missing(rec, tech) then return false end
  local queue, was_queued = {tech.name}, false
  for _, other in ipairs(queue_of(force)) do
    if other == tech.name then was_queued = true else queue[#queue + 1] = other end
  end
  force.research_queue = queue
  if not (force.current_research and force.current_research.name == tech.name) then return false end
  if not was_queued then
    rec.own_research = rec.own_research or {}
    rec.own_research[tech.name] = {surface = rec.entity.surface.index, turrets = true}
  end
  return true
end

-- A player (or the AI for them) asked for `name`: theirs from here, whoever queued it first.
function R.theirs(force, name)
  for _, rec in pairs(storage.engineers) do
    if rec.own_research and rec.entity and rec.entity.valid and rec.entity.force == force then rec.own_research[name] = nil end
  end
end

-- Takes back what the engineer queued that can't be fed any more.
function R.sweep(rec)
  local own = rec.own_research
  if not (own and next(own)) then return end
  local force = rec.entity.force
  local queued = {}
  for _, name in ipairs(queue_of(force)) do queued[name] = true end
  for _, name in ipairs(sorted.keys(own)) do
    local mine, tech = own[name], force.technologies[name]
    if not (tech and queued[name]) then own[name] = nil
    -- (What feeds it is looked for where it was queued.)
    elseif mine.surface == rec.entity.surface.index then
      local pack = missing(rec, tech)
      mine.since = pack and (mine.since or game.tick) or nil
      -- (The turrets' alone in the queue holds up nothing: out and straight in again otherwise.)
      if pack and game.tick - mine.since >= PATIENCE and not (mine.turrets and #queue_of(force) == 1) then
        local rest = {}
        for _, other in ipairs(queue_of(force)) do
          if other ~= name then rest[#rest + 1] = other end
        end
        force.research_queue = rest
        own[name] = nil
        gui.note(rec.id, "I take " .. name .. " out of the research queue again: there's no " .. pack .. " for it any more.")
      end
    end
  end
end

return R
