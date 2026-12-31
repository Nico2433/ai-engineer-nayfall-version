-- Job part, job kind insert (items into a machine or chest), its plan and tick.
local shared = require("scripts.job.jobs_shared")
local M = shared.facade
local kinds = shared.kinds
local jobs_making = require("scripts.job.jobs_making")
local util = require("scripts.core.util")
local crafts = require("scripts.crew.crafts")
local containers = require("scripts.core.containers")
local put_away = require("scripts.core.put_away")
local smelter = require("scripts.core.smelter")
local core_proto = require("scripts.core.proto")
local inventory = require("scripts.core.inventory")
local goals = require("scripts.production.goals")
local arms = require("scripts.knowledge.arms")
local sources = require("scripts.knowledge.sources")
local jobs_walking = require("scripts.job.jobs_walking")
local approach = jobs_walking.approach
local jobs_find = require("scripts.job.jobs_find")
local smelts_into = jobs_find.smelts_into
local jobs_policy = require("scripts.job.jobs_policy")
local INSERT_BATCH, short_note = jobs_policy.INSERT_BATCH, jobs_policy.short_note
local jobs_gather = require("scripts.job.jobs_gather")
local gathered, start_gathering = jobs_gather.gathered, jobs_gather.start_gathering
local jobs_chests = require("scripts.job.jobs_chests")
local gunproto = require("scripts.core.gun_proto")
local obtain = require("scripts.job.obtain")
local feed = require("scripts.job.feed")
local parts = require("scripts.knowledge.parts")
local container_at = jobs_chests.container_at

local P = {}

-- The inventory `insert all` fills, by the target's type (inventory numbers repeat between types).
local STORES = {container = "chest", ["logistic-container"] = "chest", ["linked-container"] = "chest", ["infinity-container"] = "chest",
  ["temporary-container"] = "chest", ["cargo-wagon"] = "cargo_wagon", car = "car_trunk", ["spider-vehicle"] = "spider_trunk",
  ["cargo-landing-pad"] = "cargo_landing_pad_main", ["space-platform-hub"] = "hub_main"}

local AMMO_SLOTS = {["ammo-turret"] = true, ["artillery-turret"] = true, ["artillery-wagon"] = true}

-- The end of an insert that found the machine with what it needs.
local function has_it(job, held, why)
  return {inserted = 0, item = job.item, into = job.target.name, full = true, from_base = job.from_base, leaves_without = job.leaves_without, from_kit = job.from_kit,
    note = job.target.name .. " already holds " .. held .. " " .. job.item .. ": " .. why}
end
-- Whether an insert that only fills up to a number finds it there.
local function fuel_slot(target) return target.type ~= "ammo-turret" and target.get_fuel_inventory() or nil end
-- How many of the item are in: a burner's in its fuel slot (an ore of the same name is no fuel), in the quality asked.
local function in_it(job)
  return (fuel_slot(job.target) or job.target).get_item_count(job.quality and {name = job.item, quality = job.quality} or job.item)
end
local function up_to_it(job) return job.upto ~= nil and in_it(job) >= job.upto end

local function store_of(target)
  local id = STORES[target.type]
  return id and target.get_inventory(defines.inventory[id])
end

-- "3 kinds, 250 items: iron-plate x100, coal x100, wood x50", the biggest first and a few of them.
local function tally(counts)
  local names, total = {}, 0
  for name, n in pairs(counts) do names[#names + 1], total = name, total + n end
  if #names == 0 then return nil end
  table.sort(names, function(a, b)
    if counts[a] ~= counts[b] then return counts[a] > counts[b] end
    return a < b
  end)
  local top = {}
  for i = 1, math.min(#names, 4) do top[i] = names[i] .. " x" .. counts[names[i]] end
  return #names .. " kinds, " .. total .. " items: " .. table.concat(top, ", ") .. (#names > 4 and ", ..." or "")
end

-- What an order had it put into a chest is left there by its own work (get_items). Never what it put there by itself (arming, gear
-- given back, a block's round): that would shut its own chests to it.
local function mark(rec, target, name)
  if containers.is_chest(target.type) and not jobs_policy.by_itself(rec) then put_away.mark(rec, target, name) end
end

-- Everything in the main inventory goes in (worn armor, guns and ammo stay on); nothing is fetched or made.
local function store_tick(rec, job)
  local e = rec.entity
  if not approach(rec, job, job.target.position, e.reach_distance - 0.5) then return nil end
  local main, store = e.get_main_inventory(), store_of(job.target)
  local put, left = {}, {}
  local contents, names, at = main.get_contents(), {}, {}
  for _, stack in ipairs(contents) do
    if not at[stack.name] then at[stack.name], names[#names + 1] = {}, stack.name end
    table.insert(at[stack.name], stack)
  end
  contents = {}
  -- (What matters most first, as a rocket's hold is filled: a chest too small leaves the raw things out.)
  for _, name in ipairs(sources.keep_order(names)) do
    table.sort(at[name], function(a, b) return a.quality < b.quality end)
    for _, stack in ipairs(at[name]) do contents[#contents + 1] = stack end
  end
  for _, stack in ipairs(contents) do
    local n = inventory.move_items(main, store, stack.name, stack.quality)
    if n > 0 then put[stack.name] = (put[stack.name] or 0) + n end
    if n < stack.count then left[stack.name] = (left[stack.name] or 0) + stack.count - n end
  end
  if not next(put) then
    util.fail(next(left) and ("Nothing went in: the " .. job.target.name .. " is full or takes none of it") or "Nothing in your inventory to put in")
  end
  for name in pairs(put) do mark(rec, job.target, name) end -- (into a set: the order is no decision)
  return {into = job.target.name, inserted = tally(put), did_not_fit = tally(left)}
end

-- The next batch of an insert is got: from the base where that has some, else mined or made (M.insert_plan).
local function fetch(rec, job, args)
  local target, have = job.target, rec.entity.get_item_count(args.item)
  -- (Without a count, what it is crafting of it.)
  local want = args.count or have == 0 and math.ceil(crafts.queued(rec, args.item))
  want = want and math.min(want, INSERT_BATCH)
  -- The engineer's own buildings and the chests given to it, then the force's production (never the
  -- building it's putting them into), then the rest is planned (job/obtain).
  local ask = want and {item = args.item, need = want - have, drills_ready = args.drills_ready, exclude = target.unit_number}
  if want and have < want and obtain.some(rec, ask) then
    obtain.start(rec, job, ask)
    job.describe = "taking " .. args.item .. " from the base for the " .. target.name
  else
    M.insert_plan(rec, job, args)
  end
end

-- Past its first batch an order whose way ends stops with what is in and says why; before that it fails.
local function carry_on(rec, job, fn, ...)
  if (job.done or 0) == 0 then return fn(...) end
  local ok, out = pcall(fn, ...)
  if ok then return out end
  util.unexpected("insert batch", out)
  job.ran_out = type(out) == "table" and out.message or tostring(out)
  job.obtain, job.gather, job.making = nil, nil, nil
  return true
end

-- One batch is in and more is asked for: the next is got as the first was. False: there is nothing more to put.
local function next_batch(rec, job)
  local at = job.plan_args or job.target.position
  -- (No drills for a later batch: part of the order is in, and the order that starts again after them would be the whole of it.)
  job.plan_args = {x = at.x, y = at.y, item = job.item, count = job.count - job.done, drills_ready = true}
  job.walk = nil
  carry_on(rec, job, fetch, rec, job, job.plan_args)
  return job.obtain ~= nil or job.gather ~= nil or job.making ~= nil or rec.entity.get_item_count(job.item) > 0
end

-- A failure with none of the item held, in the quality asked, says so (`no`): nothing was offered, so the step that skips it doesn't count it against the
-- machine (autopilot_core.tally_stops). Whatever failed it: the fetch and the making end here too.
local function marking(rec, item, quality, fn, ...)
  local ok, out = pcall(fn, ...)
  if ok then return out end
  if type(out) == "table" and out.message and item and prototypes.item[item] and rec.entity.get_item_count({name = item, quality = quality or "normal"}) == 0 then
    out.no = "none"
  end
  error(out, 0)
end

local function start(rec, args)
  if args.all then
    local target = container_at(rec, args)
    if not store_of(target) then
      util.fail("all=true fills a chest or a vehicle's trunk, not the " .. target.name .. ": name the item")
    end
    local no = feed.may(rec, target)
    if no ~= true and no.no == "role" then util.fail("That " .. target.name .. " is part of a farm goal's seed loop: put your things elsewhere") end
    return {all = true, target = target, describe = "putting everything into " .. target.name}
  end
  if not prototypes.item[args.item] then util.fail("No item called " .. tostring(args.item) .. "." .. util.did_you_mean(args.item)) end
  local target = container_at(rec, args)
  -- (A goal's own chest by unit number: one put there since by someone else isn't written to.)
  if args.expect_unit and target.unit_number ~= args.expect_unit then
    util.fail("The " .. target.name .. " at " .. serpent.line({args.x, args.y}) .. " isn't the one the goal built, so nothing is put into it")
  end
  local no = feed.may(rec, target, args.item)
  if no ~= true and no.no == "drill" then
    local accepted = no.accepted
    util.fail("Fuel this drill with " .. accepted .. " only, not " .. args.item ..
      " (a drill holding it can't store what it mines, and wood is for power poles). Mine a few " .. accepted ..
      " by hand if you have none")
  end
  -- An assembling machine standing empty is set to another recipe first when asked (`recipe`: a hand-fed foundry changing from one
  -- bacteria to the next).
  if args.recipe and target.type == "assembling-machine" then
    local current = target.get_recipe()
    local may, goals
    if not current or current.name ~= args.recipe then may, goals = parts.may_set(rec, target, args.recipe) end
    -- (An order of theirs is told why; its own feeding goes elsewhere.)
    if goals and args.external then util.fail(goals) end
    if may and target.get_output_inventory().is_empty()
        and target.get_inventory(defines.inventory.crafter_input).is_empty() and not target.is_crafting() then
      local recipe = target.force.recipes[args.recipe]
      if not recipe then util.fail("Unknown recipe " .. tostring(args.recipe)) end
      if not recipe.enabled then util.fail(args.recipe .. " isn't researched yet") end
      local why = core_proto.recipe_refusal(target.prototype, recipe, target.surface)
      if why then util.fail(why) end
      if not feed.change_recipe(rec.entity, target, args.recipe) then util.fail("The " .. target.name .. " can't be set to " .. args.recipe) end
    end
  end
  -- (`gun_part`, a turret's load by the engineer's own doing (tag "ammo"): its own gun keeps its magazines.)
  local job = {target = target, item = args.item, count = args.count, recipe = args.recipe, swap = args.swap,
    gun_part = args.tag == "ammo" and target.type == "ammo-turret" or nil, describe = "putting " .. args.item .. " into " .. target.name}
  -- (`upto`: until it holds that many; what the upkeep put in meanwhile counts, and with all of it in nothing is fetched.)
  -- (A number: `count` of them at most, and never past that level. A burner goes on burning while it is walked to: what it lacks by
  -- then isn't got for it.)
  job.upto = args.upto == true and args.count or args.upto or nil
  job.quality = args.quality ~= "normal" and args.quality or nil
  if up_to_it(job) then return job end
  -- (A higher quality is only what is in the pack: nothing is fetched or made of it.)
  if job.quality then return job end
  if jobs_making.no_drills(rec, {item = args.item, no_drills = args.no_drills}) then args.drills_ready = true end
  -- (A burner is got only what it lacks of its level. A turret's trip sets out for the whole of it, as it did.)
  local count = args.count
  if job.upto and fuel_slot(target) then count = math.min(count, job.upto - in_it(job)) end
  -- (What it never takes isn't fetched first.)
  local never = rec.entity.get_item_count(args.item) < (count or 1) and M.never_takes(rec, target, args.item)
  if never then util.fail(target.name .. " won't accept " .. args.item .. never) end
  -- (`external` and `hold`: an order that waits for drills starts again, and a named hold has to be still named then.)
  job.plan_args = {x = args.x, y = args.y, item = args.item, count = count, drills_ready = args.drills_ready, external = args.external,
    hold = args.hold}
  fetch(rec, job, job.plan_args)
  return job
end

local function tick(rec, job)
  if not job.target.valid then util.fail("The building is gone") end
  if job.all then return store_tick(rec, job) end
  if up_to_it(job) then return has_it(job, in_it(job), fuel_slot(job.target) and "its fuel is full" or "it is loaded") end
  if job.direct and M.order_pickup(rec, job) then return nil end
  if job.obtain then
    if not carry_on(rec, job, obtain.tick, rec, job) then return nil end
    if not job.ran_out then carry_on(rec, job, M.insert_plan, rec, job, job.plan_args) end
    return nil
  end
  if job.making then
    if not carry_on(rec, job, kinds.steps.tick, rec, job.making) then return nil end
    job.making, job.walk = nil, nil
  end
  local out = M.insert_tick(rec, job)
  if out then out.not_taken = job.not_taken end
  return out
end

local kind_insert = {
  start = function(rec, args) return marking(rec, args.item, args.quality, start, rec, args) end,
  tick = function(rec, job) return marking(rec, job.item, job.quality, tick, rec, job) end,
}

-- Why `target` never takes `item`, whatever it holds now, as a sentence to append; nil when it may. A furnace's is FEED's to say,
-- a turret's stays here.
function M.never_takes(rec, target, item)
  if target.type == "furnace" then
    local no = feed.may(rec, target, item)
    if no ~= true and no.no == "takes" then return ": nothing is made of it there, nor is it a fuel it burns" end
  elseif AMMO_SLOTS[target.type] and prototypes.item[item].type ~= "ammo" then
    local fuel = target.get_fuel_inventory()
    if not (fuel and fuel.can_insert{name = item, count = 1}) then return M.refusal_why(target, item) end
  end
end

-- Why a building takes no `item`, as a sentence to append: a chest that is full, an ammo slot that takes other ammo categories only.
function M.refusal_why(target, item)
  local no = feed.may(nil, target, item)
  if no ~= true and no.no == "full" then return ": it is full (" .. no.used .. " of " .. no.slots .. " slots used)" end
  -- (Inventory numbers repeat between types: a furnace has one where a turret has its ammo.)
  local out = feed.fuel_out(target, item)
  if out then return ": " .. feed.holds_words(out.item, out.count) end
  local ammo = AMMO_SLOTS[target.type]
  local okc, category = pcall(function() return prototypes.item[item].ammo_category end) -- (an item that isn't ammo may raise)
  if not okc then category = nil end
  if ammo then
    local ok, ap = pcall(function() return gunproto.attack(target.prototype) end)
    local cats = {}
    for _, c in ipairs(ok and ap and (ap.ammo_categories or {ap.ammo_category}) or {}) do cats[#cats + 1] = c end
    if #cats == 0 then
      -- (An artillery turret's gun isn't in its attack parameters: the shells are its ammo.)
      cats[1] = target.type:find("artillery") and "artillery-shell" or "its own"
    end
    return ": its ammo slots take " .. table.concat(cats, ", ") .. " ammo" .. (category and (", not " .. category.name) or ", and this isn't ammo")
  end
  return ""
end

-- The rest of insert's start: what isn't held is mined, made, or waits for drills.
function M.insert_plan(rec, job, args)
  local target = job.target
  local have = rec.entity.get_item_count(args.item)
  -- (Said in the result: what it left alone although it had to dig or make.)
  job.not_taken = args.count and have < args.count and M.not_taken(rec, args.item, args.count - have) or nil
  do
    if args.count and start_gathering(rec, job, args.item, math.min(args.count, INSERT_BATCH), target.position) then
      job.describe = "getting " .. args.item .. " for the " .. target.name
    elseif args.count and have < math.min(args.count, INSERT_BATCH) then
      -- Plates, bricks or anything hand-crafted: made as give makes them ("put 100 plates in a chest").
      local steps, why, ores, ask = M.make_steps(rec, args.item, math.min(args.count, INSERT_BATCH), nil, args.drills_ready, target.unit_number,
        not jobs_policy.owners_order(rec))
      if ask then util.fail("Not started: " .. why) end
      if steps then
        table.remove(steps) -- the give: these go into the building instead
        job.making = kinds.steps.start(rec, {steps = steps})
        job.making.label = "Making " .. args.count .. " " .. args.item .. " for the " .. target.name
        job.describe = "making " .. args.item .. " for the " .. target.name
      elseif ores then
        M.wait_for_drills(rec, why, ores, {kind = "insert", args = {x = args.x, y = args.y, item = args.item, count = args.count,
          external = args.external, hold = args.hold}})
      elseif have > 0 then
        job.ran_out = why
      else
        util.fail("No " .. args.item .. " in inventory, and you can't make it here: " .. why .. (job.not_taken and (". Not taken: " .. job.not_taken) or ""))
      end
    elseif have == 0 then
      util.fail("No " .. args.item .. " in inventory")
    end
  end
end

-- Insert's delivery, once what's taken from the base and what's made are in hand.
function M.insert_tick(rec, job)
  local e = rec.entity
  do
    if not gathered(rec, job) then return nil end
    if not approach(rec, job, job.target.position, e.reach_distance - 0.5) then return nil end
    -- Equipment for a building or vehicle with an equipment grid goes into the grid, by the grid plan (defense.lua's hook), never into its
    -- trunk: a shield "inserted" into a spidertron ended in its inventory.
    -- (A gun item into a car or spidertron: its guns are built in, so it is refused with that said, not put in the trunk.)
    local proto = prototypes.item[job.item]
    if M.insert_equipment and ((job.target.grid and proto.place_as_equipment_result)
        or (proto.type == "gun" and containers.is_vehicle(job.target.type))) then
      return M.insert_equipment(rec, job)
    end
    if job.upto then
      local short = math.min(job.count, job.upto - in_it(job))
      -- (A trip sets out with its rounds still being made by hand: they are waited for here.)
      if util.turret_spare(e, job.item) < short and crafts.pending(rec, job.item) then return nil end
      job.count, job.upto = short, nil
    end
    local done = job.done or 0
    local have = job.gun_part and util.turret_spare(e, job.item) or e.get_item_count(job.quality and {name = job.item, quality = job.quality} or job.item)
    local count = math.min(job.count and (job.count - done) or have, have)
    local room, in_slot
    if not job.count and count > 0 then room, in_slot = feed.room(rec, job.target, job.item, job.quality) end
    local filled = false
    if room then
      if room == 0 then util.fail(job.target.name .. " already holds " .. in_slot .. " " .. job.item .. "; give count to put more") end
      filled, count = count > room, math.min(count, room)
    end
    -- An inserter takes fuel only into its fuel slot: LuaEntity.insert put it in the inserter's hand, which dropped
    -- it into the chest it serves (wood in a farm's chest).
    local into = job.target.type == "inserter" and job.target.get_fuel_inventory() or job.target
    local no = into ~= job.target and count > 0 and feed.may(rec, job.target, job.item, job.quality)
    if no and no ~= true and no.no == "slot" then
      util.fail(job.target.name .. " won't take " .. job.item .. (no.held and (": " .. feed.holds_words(no.held, no.n)) or ": it isn't fuel it burns"))
    end
    -- (One rule for every furnace and recycler, feed.ready: one finishing something else is waited for while it gets on with it.
    -- Unpowered, or still not done after a while, nothing is put in and that is no failure: the next decision looks again.)
    local why_not, wait = nil, nil
    if count > 0 then why_not, wait = feed.ready(rec, job.target, job.item, job.recipe) end
    if why_not then
      local made = job.target.products_finished
      if made ~= job.seen_made then job.seen_made, job.progress_at = made, game.tick end
      if wait and (job.target.burner or job.target.energy > 0) and game.tick - job.progress_at < smelter.patience(job.target) then return nil end
      why_not = job.target.name .. (wait and " " or " won't accept " .. job.item .. ": ") .. why_not
      if not wait then util.fail(why_not) end
      return {inserted = done, item = job.item, into = job.target.name, busy = true, from_base = job.from_base, leaves_without = job.leaves_without, from_kit = job.from_kit,
        note = "Not all put in: the " .. why_not .. ". Try again later."}
    end
    -- (`swap`, the turrets' upkeep: a turret with one slot takes another kind only once the old one is out.)
    local loaded = job.swap and count > 0 and job.target.get_inventory(defines.inventory.turret_ammo)
    for i = 1, loaded and #loaded or 0 do
      if loaded[i].valid_for_read and loaded[i].name ~= job.item then util.move_stack(loaded[i], e.get_main_inventory()) end
    end
    -- (Each item as it is: its durability, spoilage and tags go with it.)
    local inserted, put = 0, nil
    if count > 0 and job.gun_part then
      inserted = util.feed_turret(e, into, job.item, count)
    elseif count > 0 then
      put = feed.put(rec, job.target, job.item, count, job.quality)
      inserted = put.inserted or 0
    end
    if inserted > 0 and goals.farm_inserted then goals.farm_inserted(rec, job.target, job.item, inserted) end
    if inserted > 0 then mark(rec, job.target, job.item) end
    -- A furnace still smelting with no room left: wait for room, as a player feeding it would (a batch of
    -- ore for one furnace can arrive before the last batch is smelted).
    if inserted > 0 or not job.progress_at then job.progress_at = game.tick end
    if inserted < count and smelter.is(job.target) and job.target.is_crafting()
      and game.tick - job.progress_at < smelter.patience(job.target) then
      job.done = done + inserted
      return nil
    end
    -- Fuel into a burner whose fuel slot is already full of it, or rounds into a gun whose slots
    -- hold no more: nothing to add, the machine has what it needs (not a failure a build order would then repeat for good).
    local gun = AMMO_SLOTS[job.target.type]
    local rounds = gun and done + inserted == 0 and count > 0 and arms.ammo_inventory(job.target)
    if rounds and rounds.get_item_count(job.item) > 0 and not job.target.can_insert({name = job.item, quality = job.quality, count = 1}) then
      return has_it(job, rounds.get_item_count(job.item), "it is loaded")
    end
    if not gun and done == 0 and put and put.no == "full" then return has_it(job, put.holds, "its fuel is full") end
    if done + inserted == 0 then
      util.fail(count == 0 and ("No " .. job.item .. (job.gun_part and " to spare: my own gun keeps its part" or " in inventory")) or (job.target.name .. " won't accept " .. job.item .. M.refusal_why(job.target, job.item)))
    end
    job.done = done + inserted
    local full = not job.target.can_insert({name = job.item, quality = job.quality})
    -- More to go: mine the next batch and come back.
    if job.count and job.done < job.count and not full and not job.exhausted and inserted == count and inserted > 0
        and next_batch(rec, job) then
      return nil
    end
    local note = short_note(job.done, job.count, job.item,
      full and "it's full" or job.exhausted and "none left nearby to mine" or job.ran_out or "that's all you had")
    if filled then note = "That fills its fuel; you kept the rest (give count to put more)" end
    -- A burner machine given ore but no fuel just sits there.
    local fuel = job.target.get_fuel_inventory()
    if fuel and fuel.is_empty() then
      note = (note and (note .. ". ") or "") .. "It has no fuel, so it won't run: " .. M.fuel_note(rec, job.target, "too")
    else
      -- Small models set a timer to come back for the plates; take with a count already waits.
      local made = smelter.is(job.target) and smelts_into(e.force, job.item, job.target)
      if made then
        note = (note and (note .. ". ") or "") .. "It smelts it into " .. made .. ": call take(" .. made ..
          ", count) now; it waits for the machine"
      end
    end
    return {inserted = job.done, item = job.item, into = job.target.name, mined_first = job.mined,
      now_holds = job.target.get_item_count(job.item), full = full or nil, note = note, from_base = job.from_base, leaves_without = job.leaves_without, from_kit = job.from_kit}
  end
end

P.kind_insert = kind_insert

return P
