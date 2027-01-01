-- What a finished defence job reports: what stands and what was skipped.
local util = require("scripts.core.util")
local words = require("scripts.words.init")
local jobs = require("scripts.job.jobs")
local M = require("scripts.combat.defense_shared")
local arms = require("scripts.knowledge.arms")
local defense_ammo = require("scripts.combat.defense_ammo")
local RING_SLACK = defense_ammo.RING_SLACK
local ammo_count = defense_ammo.ammo_count

function M.short(text)
  text = tostring(text)
  return #text > 160 and (text:sub(1, 157) .. "...") or text
end
-- The result of a finished tolerant job: what stands and what was skipped (set as jobs.defense_result).
jobs.defense_result = function(rec, job)
  if job.defense == "arm" then
    local out = job.arm_report or {}
    local skipped = {}
    for i, s in ipairs(job.skipped or {}) do
      if i <= 6 then skipped[#skipped + 1] = (s.item or s.action) .. ": " .. tostring(s.why):sub(1, 160) end
    end
    out.skipped = #skipped > 0 and skipped or nil
    return out
  end
  local placed, loaded, magazines = {}, 0, 0
  -- (Gear put away or swapped goes into chests: those inserts are no turret's loading, and the result says what was asked.)
  local storing = false
  for _, step in ipairs(job.steps) do storing = storing or step.tag == "stow" or step.tag == "swap" end
  for _, d in ipairs(job.done_steps or {}) do
    local step = job.steps[d.step]
    if step and step.action == "place" then placed[step.item] = (placed[step.item] or 0) + 1 end
    if step and step.action == "insert" then loaded = loaded + 1; magazines = magazines + (d.result.inserted or 0) end
  end
  local skipped = {}
  for i, s in ipairs(job.skipped or {}) do
    if i <= 6 then skipped[#skipped + 1] = {what = s.tag or s.action, at = s.x and {x = s.x, y = s.y} or nil, why = M.short(s.why)} end
  end
  local out = {placed = placed, turrets_loaded = not storing and loaded or nil, ammo_put_in = not storing and magazines or nil,
    put_away = storing and magazines or nil,
    skipped = #skipped > 0 and skipped or nil, skipped_total = #(job.skipped or {}) > 0 and #job.skipped or nil}
  -- Read back: the turrets of this force near the fortified spot and their ammo.
  local f = rec.defense and rec.defense.fortify
  if f and job.defense == "fortify" then
    local list = {}
    for _, t in ipairs(rec.entity.surface.find_entities_filtered{type = arms.DEFENDER_TYPES, force = rec.entity.force,
      position = {x = f.x, y = f.y}, radius = f.reach or (f.radius + RING_SLACK + 1)}) do
      -- (`ready`: it can fire - ammo, charge or fluid in it.)
      list[#list + 1] = {at = util.pos(t.position), ammo = t.type == "ammo-turret" and ammo_count(t) or nil, ready = arms.can_fire(t)}
    end
    table.sort(list, function(a, b) if a.at.x ~= b.at.x then return a.at.x < b.at.x end return a.at.y < b.at.y end)
    out.turrets_standing = list
    -- (Empty, and the rounds were not gone for: said with where they are and why.)
    local empty = 0
    for _, t in ipairs(list) do
      if t.ammo == 0 then empty = empty + 1 end
    end
    for _, s in ipairs(empty > 0 and job.skipped or {}) do
      if s.tag == "fortify-take" and s.walk and s.walk.code == "danger" then
        out.note = words.say({code = "fortify_empty", n = empty, at = {x = s.x, y = s.y}, why = M.short(s.why)})
        break
      end
    end
    for _, g in ipairs(M.artillery_of(rec.entity)) do
      if util.distance(g.position, f) <= f.radius and not out.artillery then
        out.artillery = {name = g.name, at = util.pos(g.position), shells = ammo_count(g)}
      end
    end
  end
  return out
end
