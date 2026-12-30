-- Job part, job kind take (items out of a machine or chest).
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local util = require("scripts.core.util")
local smelter = require("scripts.core.smelter")
local geometry = require("scripts.core.geometry")
local engineer = require("scripts.crew.engineer")
local left_pack = require("scripts.crew.left_pack")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_policy = require("scripts.job.jobs_policy")
local short_note = jobs_policy.short_note
local working_stock = require("scripts.job.working_stock")
local jobs_machines = require("scripts.job.jobs_machines")
local keep_waiting, making, output_blocked, short_input = jobs_machines.keep_waiting, jobs_machines.making, jobs_machines.output_blocked, jobs_machines.short_input
local jobs_supply = require("scripts.job.jobs_supply")
local take_off, take_out = jobs_supply.take_off, jobs_supply.take_out
local jobs_chests = require("scripts.job.jobs_chests")
local crafts = require("scripts.crew.crafts")
local container_at = jobs_chests.container_at

local P = {}

-- The belt tiles in reach that `belt` is one with: itself, then those joined to it either way, the nearest joined first.
local function belt_line(e, belt)
  local out, seen = {belt}, {[belt.unit_number] = true}
  local i = 1
  while out[i] do
    local near = out[i].belt_neighbours
    for _, side in ipairs({near.inputs, near.outputs}) do
      for _, b in ipairs(side) do
        if b.type == "transport-belt" and b.force == belt.force and not seen[b.unit_number] and util.distance(b.position, e.position) <= e.reach_distance - 0.5 then
          seen[b.unit_number] = true
          out[#out + 1] = b
        end
      end
    end
    i = i + 1
  end
  return out
end

-- Up to `count` of `item` off the belt taken from, as much as fits: the tile named and those joined to it within reach (a tile holds
-- 8), never another belt that runs by; with `only` that tile alone (a step's `belt_only`). `as`: jobs_supply.may_take's.
local function take_off_belt(rec, belt, item, count, only, as)
  local e = rec.entity
  local got = 0
  for _, tile in ipairs(only and {belt} or belt_line(e, belt)) do
    got = got + take_off(rec, tile, item, count - got, as)
    if got >= count then break end
  end
  return got
end

local CHESTS = {container = true, ["logistic-container"] = true, ["linked-container"] = true, ["infinity-container"] = true,
  ["temporary-container"] = true, ["proxy-container"] = true}

-- (A call from outside: a chest is only emptied of an item when asked with all=true.)
local function check_count(args, target, where)
  if not args.item or args.count or not CHESTS[target.type] then return end
  -- (With the corrected call: small models resent theirs unchanged.)
  local example = args.action and '{"action":"take","item":"%s","count":1,"x":%s,"y":%s}' or 'take{item="%s", count=1, x=%s, y=%s}'
  util.fail((where or "") .. "take from a chest needs count: how many " .. args.item .. " (observe shows what it holds), e.g. " ..
    string.format(example, args.item, tostring(args.x), tostring(args.y)))
end

-- The same when the call is sent, for one whose turn comes later (a step, a queued task): of a chest that stands there already.
function M.check_take_count(rec, args, where)
  if not args.item or args.count or type(args.x) ~= "number" or type(args.y) ~= "number" or M.line_at(rec, args) then return end
  local ok, target = pcall(container_at, rec, args, true)
  if ok then check_count(args, target, where) else util.unexpected("the chest to take from", target) end
end

local kind_take = {
  start = function(rec, args)
    local line, floor, as = M.line_at(rec, args)
    if line then return M.group_job(rec, args, line, floor, as) end
    local belt = args.item and rec.entity.surface.find_entities_filtered{position = {x = args.x, y = args.y}, type = "transport-belt"}[1]
    local target = belt or container_at(rec, args, true)
    -- (A planned source by unit number: another entity put there since isn't taken from.)
    if args.expect_unit and target.unit_number ~= args.expect_unit then
      util.fail("The " .. target.name .. " at " .. serpent.line({args.x, args.y}) .. " isn't the one planned to take from")
    end
    if args.external then check_count(args, target) end
    -- (Only an order is judged: a reload, a fetch of the mod's own is what keeps it alive under attack.)
    local warning
    if args.external then warning = select(2, jobs_walking.check_safe(rec, target.position)) end
    -- (A take with no tag is the model's or the owner's own, on purpose: the gear it brings is not given back by arm or the idle give-back for a
    -- while. The ones of arm, the kit, fortify and the like carry a tag.)
    return {target = target, item = args.item, count = args.count, only = belt and args.belt_only or nil, describe = "taking from " .. target.name,
      on_purpose = not (args.tag or args.passing) or nil, warning = warning, set_out = args.external and util.pos(rec.entity.position) or nil, upto = args.upto, external = args.external, optional = args.optional, quality = args.quality,
      as = args.external and "asked" or args.tag and "gear" or "work"}
  end,
  tick = function(rec, job)
    local e = rec.entity
    if job.group then return M.group_tick(rec, job) end
    local as = job.as or (job.external and "asked" or "work") -- (none in a job of an older save)
    if not job.target.valid then util.fail("The building is gone") end
    if not approach(rec, job, job.target.position, e.reach_distance - 0.5) then return nil end
    if job.target.type == "transport-belt" then
      local got = take_off_belt(rec, job.target, job.item, job.count or 50, job.only, as)
      -- (A feeder tile that moved on meanwhile: nothing taken, the steps go on.)
      if got == 0 and not job.only then util.fail("No " .. job.item .. " on that belt here") end
      return {taken = {{name = job.item, count = got}}, from = "belts"}
    end
    -- Asked for more than is ready: wait while the machine is still making them.
    -- (Not an optional step, kind_steps: what's there now, or nothing.)
    if job.item and job.count and not job.optional and not job.quality then -- (of another quality: what is there, no making is waited for)
      if keep_waiting(rec, job, job.target, job.item, job.count, true) then
        job.describe = "waiting for " .. job.item .. " from the " .. job.target.name
        return nil
      end
    end
    local wanted = {}
    if job.item then
      wanted[1] = {name = job.item, quality = job.quality,
        count = math.min(job.upto and working_stock.load(rec, job.item, job.count, job.upto) or job.count or math.huge, job.target.get_item_count({name = job.item, quality = job.quality or "normal"}))}
    else
      local output = job.target.get_output_inventory() or job.target.get_inventory(defines.inventory.chest)
      for _, stack in ipairs(output and output.get_contents() or {}) do wanted[#wanted + 1] = {name = stack.name, count = stack.count, quality = stack.quality} end
    end
    local taken = {}
    for _, stack in ipairs(wanted) do
      local kept, refused = take_out(rec, job.target, stack.name, stack.count, stack.quality, as)
      if refused then util.fail("I may not take from the " .. job.target.name .. " at " .. geometry.short_text(job.target.position) .. ": " .. refused) end
      if kept > 0 then
        taken[#taken + 1] = {name = stack.name, count = kept}
        if (stack.quality or "normal") == "normal" then left_pack.taken(rec, job.target, stack.name, kept) end
      end
    end
    if #taken == 0 then
      if job.item then job.no_recipe = jobs_machines.unset(rec, job.target, job.item) end
      local blocked = job.item and output_blocked(job.target, job.item)
      -- (What a furnace is short of says more than its status: `cause` speaks only when that has nothing to say.)
      local lacks = job.item and not blocked and short_input(job.target, job.item)
      local cause = job.item and not blocked and not lacks and smelter.cause(job.target)
      -- (In a list of takes a machine with none ready yet doesn't stop the rest; kind_steps says at the end which.)
      -- (With a count only in a round over several machines: a lone counted take is what the next steps count on.)
      if job.listed and job.external and job.item and (not job.count or job.round) and not CHESTS[job.target.type]
          and job.target.get_output_inventory() and job.target.get_item_count(job.item) == 0 then
        return {nothing = job.target.name .. " at " .. geometry.short_text(job.target.position) ..
          (blocked and (" (its output is blocked by " .. blocked .. ")") or "")}
      end
      -- (A container says what it does hold: the model looked chest after chest for an item none had.)
      local holds = ""
      local output = job.target.get_output_inventory() or job.target.get_inventory(defines.inventory.chest)
      if output and CHESTS[job.target.type] then
        local list = {}
        for _, st in ipairs(output.get_contents()) do list[#list + 1] = st.name .. " x" .. st.count .. (st.quality ~= "normal" and (" (" .. st.quality .. ")") or "") end
        table.sort(list)
        holds = #list == 0 and " (it is empty)" or (" (it holds: " .. table.concat(list, ", ", 1, math.min(#list, 12)) .. (#list > 12 and ", ..." or "") .. ")")
      end
      -- (Another chest of the owner's near that does hold it is named.)
      local elsewhere = ""
      if job.item then
        local other = M.allowed_chests(rec, job.item, job.target.unit_number, true)[1]
        if other then
          elsewhere = ". But the " .. other.name .. " at " .. geometry.short_text(other.position) .. " holds " .. other.get_item_count(job.item) ..
            " of it: take from there"
        end
      end
      local first = not (blocked or job.no_recipe or lacks or cause) and job.item and making(job.target, job.item)
      util.fail("Nothing to take" .. (job.item and (" (" .. job.item .. ")") or "") .. " from the " .. job.target.name .. holds .. elsewhere ..
        (blocked and (": its output is blocked by " .. blocked .. ", so no " .. job.item .. " can come out. Take that out first " ..
          "(take with that item's name), then it goes on")
        or (job.no_recipe and ": " .. job.no_recipe)
        or (lacks and ": " .. lacks .. ", nothing is being made")
        or (cause and ": it " .. cause .. ", so nothing comes of it until that is seen to")
        or (first and (" yet: it's still making the first one; take with a count (item " ..
          job.item .. ", count N) waits for N"))
        or ". take moves items out of a building; to put items in, use insert"),
        first and {code = "making"} or nil)
    end
    if job.on_purpose then
      rec.defense = rec.defense or {}
      rec.defense.taken = rec.defense.taken or {}
      for _, t in ipairs(taken) do
        rec.defense.taken[t.name] = game.tick
        crafts.took(rec, {[t.name] = t.count})
      end
    end
    local you_have = job.item and e.get_item_count(job.quality and {name = job.item, quality = job.quality} or job.item) or nil
    local blocked = job.item and output_blocked(job.target, job.item)
    local lacks = job.item and short_input(job.target, job.item)
    local cause = job.item and not lacks and smelter.cause(job.target)
    local note = job.item and short_note(taken[1].count, job.count, job.item,
      job.no_recipe or blocked and ("its output is blocked by " .. blocked .. ": take that out too and it goes on") or
      job.still_made and "that's what was in it; the rest is still being made there, take it later" or
      lacks or cause and "that's all it had: it " .. cause or
      making(job.target, job.item) and "the rest are still being made there, but too slowly to wait for; take them later" or
      "that's all it had")
    -- Combat gear: better armor goes on at once (not inside a steps job, which may be fetching it to give away), and `arm` is named.
    local gear
    for _, t in ipairs(taken) do
      local proto = prototypes.item[t.name]
      gear = gear or proto.type == "armor" or proto.type == "gun" or proto.place_as_equipment_result ~= nil
    end
    local wearing = gear and rec.job == job and engineer.wear_best and engineer.wear_best(rec) or nil
    -- How many it holds now: a model that took 5 bricks twice told its owner it only had 5.
    return {taken = taken, from = job.target.name, you_now_have = you_have, note = note, wearing = wearing,
      hint = gear and "To equip yourself, call defense arm: it fits the grid and loads the guns (it also fetches the rest from this chest)." or nil}
  end,
}

P.kind_take = kind_take

return P
