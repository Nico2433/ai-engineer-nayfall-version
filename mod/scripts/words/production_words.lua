-- The sentences of production/'s reasons (words/init.lua).
local rates = require("scripts.words.rate_text")
local pos_text = require("scripts.words.pos_text")
local bounded = require("scripts.words.bounded").bounded
local next_step = require("scripts.words.bounded").next_step
local by_hand = require("scripts.words.by_hand")

local function a_bus(r)
  return "a bus is two belts or more side by side, going the same way, at most " .. r.gap .. " free tiles apart, each " .. r.run .. " tiles or longer"
end

local function one_of(items)
  if #items < 2 then return items[1] end
  return table.concat(items, ", ", 1, #items - 1) .. " or " .. items[#items]
end

-- What to put on the bus for a block: any of `made`, or, `none` of them enough alone, more than one.
local function on_the_bus(r)
  return "put " .. (r.none and "more than one of " or "") .. one_of(r.made) .. " on the bus"
end

local function ask(rate)
  return rate and ("; ask for at most " .. rates.rate_text_down(rate)) or ""
end

-- What a column's refusal adds when spots froze (`heat`: site.heat_help's words).
local function froze(heat)
  if not heat then return "" end
  return " that stays warm (the ground freezes machines here away from heat, and I don't lay heat pipes: heat a clear spot first" .. heat .. ")"
end

local function resume_at(r, to)
  return r.site and "" or next_step(to, "; name an open spot: goal resume with x, y", "; ping an open spot and tell me to build it there")
end

local function no_graph_for(r)
  return "can't build a graph for " .. rates.rate_text(r.rate) .. " of " .. r.item .. ": "
end

return {
  -- A recipe graph (goals_fluid.fluid_graph) in words: "stage 1 forge; links: stage 1 -fluid molten-> stage 2; ends in ...".
  graph = function(r)
    local g = r.graph
    local parts = {}
    for _, s in ipairs(g.stages) do parts[#parts + 1] = "stage " .. s.index .. " " .. s.recipe end
    local links = {}
    for _, e in ipairs(g.edges) do links[#links + 1] = "stage " .. e.from .. " -" .. e.kind .. " " .. e.name .. "-> stage " .. e.to end
    local ends = {}
    for _, t in ipairs(g.terminals) do ends[#ends + 1] = t.name .. " (" .. t.kind .. ", " .. (t.kind == "fluid" and "a tank" or "a chest") .. ")" end
    return table.concat(parts, ", ") .. (#links > 0 and ("; links: " .. table.concat(links, ", ")) or "") ..
      (#ends > 0 and ("; ends in " .. table.concat(ends, ", ")) or "")
  end,

  -- Why pumps and pipes aren't built for a recipe or a plan (goals_fluid). cant_pipe: `recipe`, `because`.
  cant_pipe = function(r, to, say)
    return "can't build the pumps and pipes " .. r.recipe .. " needs yet: " .. say(r.because, to) .. "; building that isn't supported yet"
  end,
  own_output = function(r)
    return "the " .. r.recipe .. " takes its own output " .. r.output .. " and nothing else makes it (a loop of one recipe)"
  end,
  stages_over = function(r)
    return r.count .. " recipe stages (at most " .. r.max .. " are linked)"
  end,
  plan_no_lists = function(r)
    return "the plan has no typed lists for " .. r.recipe
  end,
  stage_item_link = function(r)
    return "stage " .. r.from .. " gives stage " .. r.to .. " the item " .. r.item .. " (only fluid links are piped)"
  end,
  stage_forks = function()
    return "a stage feeds or is fed by more than one other (only a single chain is built)"
  end,
  stages_two_roots = function()
    return "more than one stage nothing feeds"
  end,
  stages_circle = function()
    return "the stages feed each other in a circle"
  end,
  stages_no_chain = function()
    return "the stages aren't one chain"
  end,
  -- `graph` when the plan has one, else `no_graph`: why it has none; `because`: why it isn't a chain.
  not_a_chain = function(r, to, say)
    return "its fluids come from other recipes or it's one of several (" .. r.count .. " recipes: " ..
      (r.graph and say({code = "graph", graph = r.graph}, to) or say(r.no_graph, to)) .. "; " .. say(r.because, to) .. ")"
  end,
  only_assembler = function(r)
    return "only an assembling machine is" .. (r.recipe and (" (the " .. tostring(r.machine) .. " for " .. r.recipe .. ")") or "")
  end,
  fluid_two_takers = function(r)
    return "the " .. r.fluid .. " is taken by two stages (each net feeds one machine)"
  end,
  fluid_left_over = function(r)
    return "the " .. r.recipe .. " makes " .. r.fluid .. " and nothing in the plan takes it (a fluid left over isn't built in a graph)"
  end,
  no_tank = function(r)
    return "there is no storage tank to keep the " .. r.fluid .. " in"
  end,
  no_fluid_input = function(r)
    return "the " .. r.recipe .. " has no fluid input to place it by"
  end,
  tank_per_machine = function(r)
    return "the " .. r.recipe .. " needs " .. r.slots .. " machines and keeps its " .. r.fluid .. " in a tank: a tank per machine isn't built"
  end,
  no_proven_supply = function(r)
    return "no proven supply of " .. r.item .. " (an output chest of another goal, or what the base supplies) to feed it"
  end,
  row_second_input = function(r)
    return "the " .. r.recipe .. " needs " .. r.slots .. " machines and takes the " .. r.fluid .. " from a machine too: a second produced input of a row isn't built"
  end,
  no_fluid_source = function(r)
    return "no source for the " .. r.fluid .. " the " .. r.recipe .. " takes"
  end,
  well_first_only = function(r)
    return r.fluid .. " from a well is only the first machine's primary input"
  end,
  fluid_not_pumped = function(r)
    return r.fluid .. " from anything but a pump on its tiles or a pumpjack on a well isn't"
  end,
  head_no_source = function(r)
    return "the first machine has no source for its " .. r.fluid
  end,
  one_fluid_in = function()
    return "only one fluid going in is (a second fluid needs a net of its own to its port)"
  end,
  one_fluid_out = function()
    return "more than one fluid coming out is (each needs a tank of its own at its port)"
  end,
  makes_more_than_piped = function(r)
    return "it makes more than the " .. r.fluid .. " piped on"
  end,
  takes_more_than_piped = function(r)
    return "it takes more than the " .. r.fluid .. " piped in"
  end,
  -- (Rates are a minute's, as the plan has them; `ask`: what can be asked at most.)
  graph_row_over = function(r)
    return no_graph_for(r) .. "the " .. tostring(r.machine) .. " stage of " .. r.recipe .. " needs " .. r.slots ..
      " machines, over what one row can be" .. ask(r.ask)
  end,
  graph_too_many = function(r)
    return no_graph_for(r) .. "it needs " .. r.total .. " machines (at most " .. r.max .. " are built in a graph)" .. ask(r.ask)
  end,
  -- `pumps`, `takes`: a second.
  graph_pump_short = function(r)
    return no_graph_for(r) .. "the " .. r.pump .. " for the " .. r.fluid .. " of " .. r.recipe ..
      " pumps " .. r.pumps .. " a second and it takes " .. r.takes .. ask(r.ask)
  end,
  row_from_wells = function(r)
    return "can't build a row of " .. r.slots .. " " .. r.machine .. "s fed from " .. r.resource .. " wells for " .. rates.rate_text(r.rate) .. " of " .. r.item ..
      ": a pumpjack feeds one machine, and a row on a header of several pumpjacks isn't built yet; ask for the rate one " .. r.machine .. " makes"
  end,
  -- `pump`..`enough`: when the pump limits; `row`: when a row can't be that long; `unloads`, `each`: when the inserter limits it.
  row_over = function(r)
    local why = {}
    if r.pump then
      why[#why + 1] = "its " .. r.pump .. " pumps " .. r.pumps .. " " .. r.fluid .. " a second, enough for " .. rates.rate_text_down(r.enough)
    end
    if r.row then
      why[#why + 1] = "a row is at most " .. r.row .. " machines (" .. r.slots .. " are needed" ..
        (r.unloads and (", one inserter unloading " .. r.unloads .. " items a second of the " .. r.each .. " each craft makes") or "") .. ")"
    end
    return "can't build " .. (r.slots > 1 and "a row" or "a line") .. " for " .. rates.rate_text(r.rate) .. " of " .. r.item .. ": " ..
      table.concat(why, ", and ") .. ask(r.ask)
  end,
  chain_of_rows = function(r)
    return "can't build a chain for " .. rates.rate_text(r.rate) .. " of " .. r.item .. ": the " .. r.machine .. " stage needs " .. r.slots ..
      " machines and a stage of several machines isn't built in a chain yet"
  end,
  furnace_one_ingredient = function(r)
    return "can't feed a " .. r.machine .. " the " .. r.count .. " ingredients of " .. r.recipe
  end,
  machine_not_built = function(r)
    return "can't build " .. r.machine .. "s for " .. r.item .. " yet"
  end,

  -- Why no block is hung from a bus for an item (block_plan, block_columns, block_shape). bus_lacks: `lacks`,
  -- {{name, of = what takes it, nil: the item}}.
  recipe_no_step = function(r)
    return "the recipe " .. r.recipe .. " is no step of making " .. r.item .. " from this bus"
  end,
  bus_lacks = function(r)
    local lacks = {}
    for _, x in ipairs(r.lacks) do lacks[#lacks + 1] = x.of and (x.name .. " (for " .. x.of .. ")") or x.name end
    return r.item .. " takes " .. table.concat(lacks, " and ") .. ", which no line of the bus carries"
  end,
  not_from_solids = function(r)
    return r.item .. " (recipe " .. r.recipe .. ") isn't made by an assembling machine from solids: not in a block yet"
  end,
  recipe_unresearched = function(r)
    return "the recipe " .. r.recipe .. " isn't researched yet"
  end,
  no_recipe_makes = function(r)
    return "nothing makes " .. r.item .. " by recipe here"
  end,
  already_line = function(r)
    return r.item .. " is already a line of the bus"
  end,
  feeders_dont_fit = function(r)
    return r.item .. " needs more machines feeding it than fit beside it: with " .. r.item .. " on the bus it can be hung"
  end,
  block_items_over = function(r)
    return "it takes " .. r.count .. " items and a block carries " .. r.max
  end,
  -- `bus`: how many more it takes from the bus; `made`: the parts it makes.
  block_parts_over = function(r)
    return "it takes " .. r.count .. " parts made here" .. (r.bus > 0 and " beside " .. r.bus .. " from the bus" or "") ..
      ", more than a block lays: " .. on_the_bus(r)
  end,
  nothing_by_belt = function(r)
    return r.item .. " takes nothing a belt brings"
  end,
  column_no_reach = function(r)
    return "no inserter here reaches the " .. r.belt .. " belt from the " .. (r.left and "left" or "right") .. " column"
  end,
  no_outer_arm = function(r)
    return "no inserter puts " .. r.item .. " on the outer belt"
  end,
  no_handing_arm = function()
    return "no inserter to hand parts on"
  end,
  no_parts_arm = function()
    return "no inserter takes the parts off the belt"
  end,
  no_product_arm = function()
    return "no inserter puts the product on its belt"
  end,
  no_emptying_arm = function()
    return "no inserter empties the product belt"
  end,
  parts_from_bus = function(r)
    return "making its parts takes " .. table.concat(r.items, " and ") .. " from the bus, more than a block brings them: " .. on_the_bus(r)
  end,
  -- (Rates here are a second's.)
  block_most = function(r)
    return string.format("one block makes %.2f/s at most: more machines than it takes", r.most)
  end,
  lines_most = function(r)
    return string.format("the lines leave %.2f/s at most: %s", r.most, r.limit)
  end,
  lane_most = function(r)
    return string.format("one lane of %s brings %.2f/s: the block gives %.2f/s at most", r.item, r.lane, r.most)
  end,
  -- What holds a drawn block's rate back: `kind` as block_check's limit, `item` of a machine or a line. (Said to the
  -- player: no tile of the block, which means nothing to them.)
  held_to = function(r)
    local what = ({loader = "the loader", inserter = "the inserter", chests = "the inserters into the chests",
      lane = "a belt lane inside it"})[r.kind] or
      (r.kind == "machine" and ("the " .. r.item .. " machine") or ("what the " .. r.item .. " line has left"))
    return string.format("%s holds it to %.2f/s", what, r.rate)
  end,
  bigger_block = function(r, to, say)
    return "a bigger one: " .. say(r.because, to)
  end,
  -- A wait with what else is so: `no_farm` and `cycle` are sentences still.
  no_farm_yet = function(r, to, say)
    return say(r.because, to) .. " (no farm can be added yet: " .. r.no_farm .. ")"
  end,
  and_cycle = function(r, to, say)
    return say(r.because, to) .. "; " .. say(r.cycle, to)
  end,
  -- Built, and looked at before it counts.
  line_checking = function(r)
    return "checking the " .. r.item .. " fluid line" .. (r.before_put_back and " before putting a part back" or "")
  end,
  output_checking = function(r)
    return "checking the " .. r.item .. " output"
  end,
  outpost_checking = function(r)
    return "checking the " .. r.item .. " outpost's output"
  end,
  -- The hand-fed recycler's site (salvage.lua).
  parts_clash = function(r)
    return "the " .. r.a .. " and the " .. r.b .. " don't fit side by side in this plan"
  end,
  recycler_no_parts = function()
    return "there's no pole, recycler or power source to set up"
  end,
  recycler_planning = function()
    return "planning the recycler's site"
  end,
  recycler_no_room = function()
    return "no room near home for the recycler, its pole and its power"
  end,
  recycler_part_leaf = function(r)
    return "a part of the recycler's site needs " .. r.item .. ", which only a recycler gives here"
  end,
  recycler_tries = function(r)
    return "the recycler's site couldn't be placed after " .. r.tries .. " tries"
  end,
  recycler_crafting = function()
    return "hand-crafting for the recycler"
  end,
  hand_recycling = function(r)
    return "hand-recycling " .. r.item
  end,
  getting_item = function(r)
    return "getting " .. r.item
  end,
  -- (`stuck`: a sentence still.)
  holds_craft = function(r)
    return "waiting: the " .. r.machine .. " holds a craft and " .. r.stuck
  end,
  recycling_for = function(r)
    return "recycling " .. r.from .. " for " .. r.item
  end,
  waiting_power_machine = function(r)
    return "waiting for the " .. r.power .. " to power the " .. r.machine
  end,
  only_recycler = function(r)
    return "waiting: " .. r.item .. " itself only comes out of a recycler"
  end,
  tech_step = function(r, to, say)
    return "(" .. r.goal .. ", needs " .. r.tech .. ") " .. say(r.because, to)
  end,
  lab_crafting = function()
    return "hand-crafting for the lab"
  end,
  being_researched = function(r)
    return "waiting: " .. r.tech .. " is being researched"
  end,
  researching = function(r)
    return "researching " .. r.tech .. (r.percent and (" (" .. r.percent .. "%)") or "") .. (r.base and " in the base's labs" or "") ..
      (r.label and (" " .. r.label) or "") .. (r.awaited and (": waiting for the " .. r.awaited .. " the base brings to its labs") or "")
  end,
  base_unread = function(r) return "looking through the base for " .. r.item end,
  waiting_power_lab = function(r) return "waiting for the " .. r.power .. " to power the lab" end,
  -- The sorting cell (salvage_sort.lua). `made`: its plates go into an assembler.
  sorter_no_parts = function()
    return "there's no pole or power source for the sorting cell"
  end,
  sorter_planning = function()
    return "planning the sorting cell"
  end,
  sorter_no_room = function()
    return "no room near home for the sorting cell"
  end,
  sorter_tries = function(r)
    return "the sorting cell couldn't be placed after " .. r.tries .. " tries"
  end,
  drill_wait = function(r)
    return "the scrap drill needs " .. r.item .. ", which only a recycler gives here (or nothing does): scrap stays hand-carried until the engineer holds the drill"
  end,
  sorter_cant_get = function(r)
    return "waiting: can't get " .. r.item .. " for the sorting cell"
  end,
  sorter_overflow_full = function()
    return "the sorting cell's overflow chest is full and I can't carry more"
  end,
  sorting_by_drill = function(r)
    return "sorting: " .. r.scrap .. " scrap in the chest (a drill mines it, no hand-carrying), " .. r.gears .. " gears and " .. r.plates .. " " .. r.item ..
      (r.made and " made so far" or " so far")
  end,
  sorting_waiting = function(r)
    return "sorting: " .. r.scrap .. " scrap waiting, " .. r.gears .. " gears and " .. r.plates .. " " .. r.item .. (r.made and " made so far" or " so far")
  end,
  scrap_chest_out = function()
    return "waiting: the sorting cell's scrap chest was taken out; to have it back, resume the goal"
  end,
  no_scrap_near = function()
    return "waiting: no scrap within reach to feed the sorting cell"
  end,
  -- A technology unlocked by doing (unlock.lua). `doing`, `trigger`, `no_farm`: sentences still.
  trigger_no_hand_mine = function(r)
    return (r.entity or "it") .. " can't be mined by hand (" .. r.tech .. ")"
  end,
  unlock_growing = function(r)
    return r.plant .. " near home still growing, ready in " .. r.secs .. " s (to unlock " .. r.tech .. ")"
  end,
  unlock_none_near = function(r)
    return "no " .. table.concat(r.names, " or ") .. " within " .. r.reach .. " tiles of home (to unlock " .. r.tech .. ")"
  end,
  unlock_farm_grows = function(r)
    return "the farm " .. r.farm .. " is growing " .. r.plant .. " for the " .. r.item .. " that " .. r.tech .. " asks for"
  end,
  unlock_no_farm = function(r)
    return "no recipe the engineer can hand-craft makes " .. r.item .. " yet (" .. r.tech .. "): " .. r.plant ..
      " has no source left and no farm can be added: " .. r.no_farm
  end,
  unlock_smelted_short = function(r)
    return r.item .. " for " .. r.tech .. " is smelted from " .. r.ore .. ", which can't be had here now: bring " .. r.count .. " " .. r.ore ..
      " (plates don't count)"
  end,
  unlock_no_recipe = function(r)
    return "no recipe the engineer can hand-craft makes " .. r.item .. " yet (" .. r.tech .. ")"
  end,
  unlock_crafting = function(r)
    return "crafting " .. (r.count and r.count .. " " or "") .. r.item .. " to unlock " .. r.tech
  end,
  unlock_needs_fluid = function(r)
    return r.recipe .. " needs " .. r.fluid .. ", which isn't hand-crafted (" .. r.tech .. ")"
  end,
  unlock_cant_have = function(r)
    local wanted = {}
    for i, x in ipairs(r.wanted) do wanted[i] = x.count .. " " .. x.item end
    return r.recipe .. " needs " .. table.concat(wanted, ", ") .. ", which can't be had here now (" .. r.tech ..
      "): bring them, or what they're made of"
  end,
  unlock_unplaceable = function(r)
    return r.entity .. " can't be placed (" .. r.tech .. ")"
  end,
  unlock_shore = function(r)
    return "looking for a shore to build " .. r.entity .. " on (" .. r.tech .. ")"
  end,
  unlock_no_site = function(r)
    return "nowhere legal near home to build " .. r.entity .. " (" .. r.tech .. ")"
  end,
  unlock_stands = function(r)
    return r.entity .. " already stands at the spot for " .. r.tech .. "; looking for another"
  end,
  lab_researched = function(r)
    return r.tech .. " is researched in a lab"
  end,
  trigger_not_mine = function(r)
    return r.tech .. " unlocks when you " .. r.trigger .. ", which the engineer doesn't do by itself"
  end,
  unlock_waits = function(r)
    return r.label .. ": waiting for " .. (r.tech or "research")
  end,
  unlock_doing = function(r, to, say)
    return r.label .. ": waiting for " .. r.doing .. (r.because and ("; " .. say(r.because, to)) or "")
  end,
  -- A farm (farm_run.lua), a storage chest (stash.lua), a line's or an outpost's site (cells_plan.lua).
  farm_chest_no_carry = function(r)
    return "the " .. r.item .. " farm's chest is filling and I have no room to carry any of it away"
  end,
  farm_chest_no_room = function(r)
    return "the " .. r.item .. " farm's chest is filling with " .. r.holds .. ": no storage chest has room and there's no spot for another"
  end,
  chest_spot_search = function()
    return "looking for a clear spot for a storage chest"
  end,
  waiting_tower = function(r)
    return "waiting for the " .. r.tower
  end,
  tower_no_power = function(r)
    return "the " .. r.tower .. " has no power"
  end,
  tower_gone = function(r)
    return "the " .. r.tower .. " at " .. serpent.line(r.at) .. (r.replaced and " was replaced by another one; add the goal again to use it" or " is gone")
  end,
  -- (`how`: a sentence still. `left`: seeds the tower still has.)
  out_of_seeds = function(r)
    return "no more " .. r.seed .. ": " .. r.how .. (r.left and (" (the tower still has " .. r.left .. " to plant)") or "")
  end,
  farm_site_planning = function(r)
    return "planning the " .. r.item .. " farm's site"
  end,
  line_planning = function(r)
    return "planning the " .. r.item .. (r.belt and " belt line" or " line")
  end,
  fluid_line_planning = function(r)
    return "planning the " .. r.item .. " fluid line"
  end,
  outpost_planning = function(r)
    return "planning the " .. r.resource .. " outpost"
  end,
  outpost_fuel = function(r)
    return "gathering " .. r.fuel .. " for the " .. r.item .. " outpost's fuel chests"
  end,
  -- A line of drills and furnaces (lines.lua), and a belt line (belt_line.lua).
  line_lane_short = function(r)
    return string.format("%.2f items/s don't fit one lane of the fastest belt here (%.2f/s): a belt of its own for the ore " ..
      "and the fuel isn't built yet; ask for less", r.need, r.best)
  end,
  line_no_belt = function(r)
    return "a belt line needs a transport belt, and none can be made here yet" ..
      (r.research and ("; research " .. r.research .. ", then ask again") or "")
  end,
  line_too_long = function(r)
    return rates.rate_text(r.rate) .. " of " .. r.product .. " takes " .. r.drills .. " " .. r.drill .. "s and a belt line's one row holds " ..
      r.holds .. ": ask for at most " .. rates.rate_text_down(r.most) .. " (split fields aren't built yet)"
  end,
  line_fuel_unmined = function(r)
    return "a belt line burns " .. rates.per_s(r.burns) .. " " .. r.fuel .. "/s, and " .. r.fuel ..
      " isn't mined from a patch here, so neither the engineer by hand nor fuel drills can keep it in"
  end,
  line_fuel_over = function(r)
    return string.format("%s of %s burns %s %s/s in its drills, furnaces and inserters, more than the %s/s " ..
      "the engineer can keep in by hand: ask for at most %s", rates.rate_text(r.rate), r.product, rates.per_s(r.burns), r.fuel,
      rates.per_s(r.budget), rates.rate_text_down(r.most))
  end,
  line_no_fuel_patch = function(r, to, say)
    return say(r.because, to) .. " (and there's no " .. r.fuel .. " patch near home for fuel drills)"
  end,
  line_no_patch = function(r)
    return "a line that runs by itself needs a " .. r.resource .. " patch near home, and there's none" ..
      (r.seed and ("; " .. r.plant_item .. " comes from a plant here: a goal for " .. r.seed .. " farms it, and a farm ends at its harvest chest (not connected to furnaces)") or "")
  end,
  line_no_burner_drill = function(r)
    return "a line that runs by itself needs a burner drill for " .. r.resource .. ", and none can be made here yet"
  end,
  line_drill_unfit = function(r)
    return "no available burner drill can mine the " .. r.resource .. " patch here (a drill that fits one needs its own kind of deposit)"
  end,
  line_no_resource = function(r)
    return "there's no " .. r.resource .. " within " .. r.reach .. " tiles"
  end,
  line_no_room = function(r, to)
    return "there's no room for " .. r.units .. " " .. r.drill .. "s in a row on the " .. r.resource .. " near home" ..
      bounded(r.tried, r.total, r.resource, next_step(to, "goal resume with x, y on a free part of the patch", "ping a free part of the patch and tell me to use it"))
  end,
  -- (`feedless`: rows with room and a patch near, none a feeder could be built to; else all were `far` from any.)
  line_no_fuel_site = function(r, to, say)
    local where = r.feedless
      and (" a " .. r.resource .. " patch is within " .. r.window .. " tiles of the head of " .. r.feedless ..
        " rows with room, but no feeder for its " .. r.drills .. " fuel drills could be built there (room, other resources, or areas kept clear)")
      or (" there's no " .. r.resource .. " patch within " .. r.window .. " tiles of a belt line's head for its " ..
        r.drills .. " fuel drills (" .. r.far .. " rows too far from any)")
    return say(r.because, to) .. ", and" .. where
  end,
  line_frozen = function(r)
    return "the only room for " .. r.drills .. " " .. r.drill .. "s in a row facing a belt on the " .. r.resource .. " near home freezes (no heat there)"
  end,
  belt_line_no_room = function(r, to)
    return "there's no room for " .. r.drills .. " " .. r.drill .. "s in a row facing a belt with " .. r.furnaces .. " " .. r.furnace .. "s beside it on the " ..
      r.resource .. " near home (" .. r.tries .. " layouts tried)" ..
      bounded(r.tried, r.total, r.resource, next_step(to, "goal resume with x, y on a free part of the patch", "ping a free part of the patch and tell me to use it"))
  end,
  line_recipe_changed = function()
    return "planning the line's parts changed its recipe, so it's built as cells fed by hand"
  end,
  -- A column's place (cells_search.lua). `size`: the area's length, 7 wide.
  pipe_taken_out = function(r)
    return "the pipe joining your " .. r.fluid .. " line was taken out; it isn't laid again for this goal"
  end,
  column_needs_both = function(r)
    return "a column that needs both power poles and " .. r.fluid .. " pipes isn't built yet"
  end,
  net_unknown = function(r)
    return "what the " .. r.what .. " on it takes can't be told"
  end,
  net_spares = function(r)
    return "it spares " .. rates.per_s(r.spare) .. " of the " .. rates.per_s(r.wanted) .. " a second wanted"
  end,
  no_fluid_line = function(r, to, say)
    return "no " .. r.fluid .. " line of yours near home to join" .. (r.because and (": " .. say(r.because, to)) or "")
  end,
  column_beside_search = function(r)
    return "looking for a clear spot for the " .. r.item .. " machines beside your " .. r.fluid .. " line"
  end,
  column_no_area_beside = function(r)
    return "there's no clear area for the " .. r.item .. " machines within " .. r.runs .. " pipes of your " .. r.fluid .. " line" .. froze(r.heat)
  end,
  column_no_pipe = function(r)
    return "no pipe can be made here yet for the " .. r.fluid .. " of the " .. r.item .. " machines"
  end,
  column_output_unfaced = function(r)
    return "the " .. r.machine .. "'s " .. r.fluid .. " output can't face the column"
  end,
  column_supply_search = function(r)
    return "looking for a clear spot for the " .. r.item .. " machines and their " .. r.fluid .. " supply"
  end,
  column_no_area_supply = function(r)
    return "there's no clear area near home for the " .. r.item .. " machines and their " .. r.fluid .. " supply" .. froze(r.heat)
  end,
  column_search = function(r)
    return "looking for a clear spot for the " .. r.item .. " machines" .. (r.cold and " that stays warm" or "")
  end,
  column_no_area_seen = function(r)
    local where, cold = r.site and "the site" or "home", r.cold
    return "there's no clear 7x" .. r.size .. " area near " .. where ..
      (cold and (" that stays warm (machines freeze here away from heat; " ..
        (cold.lava and ("the nearest lava is " .. cold.lava .. " tiles from home") or "no lava within 96 tiles of home") ..
        ", and no 7x" .. cold.stretch .. " stretch of its shore or of a heat source is clear and warm in any of the 8 turns; " ..
        "clear the rock plants and buildings along that shore, or heat a clear spot near " .. where .. ":" .. cold.heat .. ")") or "")
  end,
  no_powered_pole = function()
    return "there's no powered pole to connect to"
  end,
  column_no_pole_way = function(r, to)
    return "no way for poles to a clear 7x" .. r.size .. " area near the power network (water, cliffs, buildings or ground others hold)" .. resume_at(r, to)
  end,
  column_no_area_power = function(r, to)
    return "there's no clear 7x" .. r.size .. " area near the power network" .. froze(r.heat) .. resume_at(r, to)
  end,
  column_fewer = function(r)
    return "no room for all the " .. r.item .. " machines; looking for room for fewer"
  end,
  -- A lab for a technology (cells_labs.lua).
  lab_none_of_base = function(r, to, say)
    return say(r.because, to) .. " (no lab of mine and none of the base's I may use" ..
      (r.off and ": using the force's production is off in the map settings" or "") .. ")"
  end,
  -- A column's parts going up (cells_build.lua).
  line_fuel_gathering = function(r)
    return "gathering " .. r.fuel .. " for the " .. r.item .. " line's fuel chest"
  end,
  fluid_line_unbuilt = function(r, to, say)
    return "the " .. r.item .. " fluid line: " .. say(r.because, to)
  end,
  machines_moving = function(r)
    return "moving the " .. r.item .. " machines: looking for another site"
  end,
  machines_wiring = function(r)
    return "wiring the " .. r.item .. " machines to the power network again"
  end,
  machines_no_power = function(r)
    return "the machines for " .. r.item .. " have no power"
  end,
  arms_too_slow = function()
    return "one machine of it takes or gives more a second than an inserter you can make moves: faster inserters or " ..
      "inserter stack research would make it possible"
  end,
  too_many_for_block = function()
    return "more machines than one block takes"
  end,
  no_pole_near = function(r)
    return "no powered electric pole within " .. r.tiles .. " tiles of the block's ground"
  end,
  no_poles_way = function(r)
    return "no way for poles from " .. pos_text.short(r.from) .. " to the block" ..
      (r.held and " that keeps off the ground another plan or goal holds" or ": water, cliffs or buildings in between take no pole")
  end,
  wrong_side = function(r)
    return "the bus heads " .. r.heading .. ", so a block stands " .. r.left .. " or " ..
      r.right .. " of it, not " .. r.want .. ". Ask again with one of those sides"
  end,

  -- A fluid line's layout (fluid_line). no_join_end: `to`, the net a merge would end on ({fluid, entity, at}); `net`, the same
  -- in words, kept by a search saved under an older mod.
  no_join_end = function(r)
    local net = r.net or (r.to.fluid .. " net of the " .. r.to.entity .. " at " .. serpent.line(r.to.at))
    return "no free tile beside the " .. net .. " to join"
  end,
  row_room_taken = function(r)
    return "the room for the row of " .. r.count .. " " .. r.machine .. " was taken by other goals each time it was planned"
  end,
  pair_end_taken = function(r)
    return "an end on a tile of the route or of another pair (" .. r.tile .. ")"
  end,
  pair_lanes_overlap = function(r)
    return "two lanes overlapping on line " .. r.line
  end,

  -- `name`: the resource (all of these until the next blank line).
  no_resource = function(r)
    return "no resource gives " .. r.item
  end,
  mine_needs_fluid = function(r)
    return r.name .. " needs " .. r.fluid .. " to mine, which an outpost doesn't bring yet"
  end,
  mine_no_products = function(r)
    return r.name .. " gives no products to put in an outpost's chest"
  end,
  mine_not_one_item = function(r)
    return r.name .. " gives " .. (r.many and "more than one product, not all items" or "a fluid") .. ", not the one item an ore-only chest takes"
  end,
  -- `products`: their names.
  mine_mixed = function(r)
    return r.name .. " gives more than one product (" .. table.concat(r.products, ", ") .. "): an outpost's belt, outlet, rate sizing and " ..
      "output check handle one item only, so mixed output isn't supported yet" .. by_hand() .. " (the chest collects the mix)"
  end,
  no_patch_near_home = function(r)
    return "no " .. r.name .. " patch within " .. r.tiles .. " tiles of home"
  end,

  -- `resource`; `electric`: some electric drill mines it; `unfuelled`: the burner drill nothing fuels; `because`: why the
  -- electric ones can't be powered, when that was tried.
  no_drill_power = function(r, to, say)
    return (r.because and ("the electric drills can't be powered (" .. say(r.because, to) .. ")")
        or ("no powered electric network within 200 tiles of the " .. r.resource .. " patch" .. (r.electric and "" or " (and no electric drill can mine it)")))
      .. ", and " .. (r.unfuelled and ("nothing here fuels a " .. r.unfuelled) or ("no burner drill for " .. r.resource .. " can be made here yet"))
  end,
  field_unpowered = function(r, to, say)
    return "the " .. r.resource .. " field's electric drills can't be powered: " .. say(r.because, to)
  end,
  poles_miss = function()
    return "a pole can't reach every drill and inserter"
  end,
  poles_apart = function()
    return "no room for the poles to join across the field"
  end,
  no_pole_line = function(r)
    return "no pole line from the powered network reaches the field (" .. r.tried .. " starting poles tried)"
  end,

  -- Why a fluid line's part isn't put at its spot. `name`: what stands there (other_part_there: the part's own name);
  -- `at`: where it stands.
  part_removed = function()
    return "the owner removed it"
  end,
  other_part_there = function(r)
    return "another " .. r.name .. " that isn't the line's stands there"
  end,
  spot_taken = function(r)
    return "a " .. r.name .. " that isn't this part stands at its spot at " .. serpent.line(r.at)
  end,
  pair_gone = function()
    return "its pair is gone from the plan"
  end,
  mate_removed = function()
    return "the owner removed its mate"
  end,
  lane_taken = function(r)
    return "a " .. r.name .. " of someone else stands in its lane at " .. serpent.line(r.at)
  end,
  mate_spot_taken = function(r)
    return "its mate's spot holds a " .. r.name .. " that isn't the line's"
  end,
  surface_joins_other = function(r)
    return "a " .. r.name .. " of another network stands at its surface connection at " .. serpent.line(r.at)
  end,
  beside_other_network = function(r)
    return "a " .. r.name .. " of another network stands beside it at " .. serpent.line(r.at)
  end,
  connection_joins_other = function(r)
    return "a " .. r.name .. " of another network stands at its connection at " .. serpent.line(r.at)
  end,
  -- Why a farm has no site. farm_unpowered: `best`, the best spot, `pole_tiles` from it to a powered pole (nil: none
  -- within 200). farm_no_spot: `tiles` the plant needs, `cold`, `blocked` (no side for the inserter).
  farm_unpowered = function(r)
    return "no power line reaches a site for the " .. r.tower .. " from the electric network (the best at " ..
      serpent.line(r.best) .. (r.pole_tiles and (", " .. r.pole_tiles .. " tiles from a powered pole")
        or ", no powered pole within 200 tiles") .. ")"
  end,
  farm_no_spot = function(r)
    return "no spot for the " .. r.tower .. " near home: none where it can be built with cells to plant" ..
      (r.tiles and (" (" .. r.plant .. " needs " .. table.concat(r.tiles, ", ") .. ")") or "") ..
      (r.cold and ", and the spots found would leave it frozen (it needs heat)" or "") ..
      (r.blocked and ", or no room beside it for an inserter and a chest" or "")
  end,
  farm_tower_gone = function(r)
    return "the " .. r.tower .. " at " .. serpent.line(r.at) .. (r.replaced and " was replaced by another one; add the goal again to use it" or " is gone")
  end,
  farm_no_side = function(r)
    return "no room beside the " .. r.tower .. " at " .. serpent.line(r.at) .. " for an inserter and a chest"
  end,
  -- Why a tap doesn't go in (bus_taps). `at`: the tile; tap_no_belt: what `stands` there, `name` unless it is a
  -- tunnel below.
  tap_no_belt = function(r)
    return "no plain belt to work on at " .. serpent.line(r.at) .. ": " .. (r.stands and (r.name or "a tunnel below") or "nothing")
  end,
  tap_in_way = function(r)
    return (r.name or "a tunnel below") .. " is in the way at " .. serpent.line(r.at)
  end,
  tap_short_underground = function(r)
    return r.belt .. " has no underground that reaches three tiles"
  end,
  tap_no_splitter = function(r)
    return r.belt .. " has no splitter and underground to branch with"
  end,
  tap_bent_line = function(r)
    return "the line doesn't run straight into " .. serpent.line(r.at)
  end,
  bus_no_group = function(r)
    return "the bus has no group " .. tostring(r.group)
  end,
  bus_group_short = function(r)
    return "group " .. r.group .. " has " .. r.has .. " belts, not " .. r.count
  end,
  bus_no_line = function(r)
    return "the bus has no line " .. tostring(r.y) .. " tiles across"
  end,

  -- Why no bus is read (bus_read). `gap`, `run`: what a bus is; `left`: the belts not counted, {x, y, because}.
  bus_one_belt = function(r)
    return "one belt alone isn't a bus: " .. a_bus(r)
  end,
  bus_no_lines = function(r, to, say)
    local left = {}
    for _, x in ipairs(r.left) do left[#left + 1] = "the belt by (" .. x.x .. "," .. x.y .. ") has " .. say(x.because, to) end
    return (left[1] and ("I don't count these as bus lines: " .. table.concat(left, "; ") .. ". ") or "I find no bus here: ") .. a_bus(r)
  end,
  belt_feeds_machines = function()
    return "machines' inserters along it (a machines' feed)"
  end,
  belt_mixed = function()
    return "more than one item on a lane"
  end,
  bus_ghosts = function()
    return "only ghost belts there: a bus is read from built belts. Build them, or ping where it is built"
  end,
  no_belt_near = function(r)
    return "no belt within " .. r.tiles .. " tiles"
  end,
  goal_gone = function()
    return "its goal is gone"
  end,
  -- `status`: the goal's.
  goal_stopped = function(r)
    return "its goal is " .. r.status:lower()
  end,
  feed_stocked = function(r) return "enough " .. r.item .. " in stock for research" end,
  feed_crafting = function(r) return "waiting for crafting for the " .. r.item .. " machines" end,
  feed_waiting = function(r) return "waiting for " .. table.concat(r.items, ", ") .. " for the " .. r.item .. " machines" end,
  -- (A drawn block that can't work: block_check's and block_shape's. x,y: a tile of the block; a standing one's, of the map.)
  check_no_exit = function(r) return "the underground at (" .. r.x .. "," .. r.y .. ") never comes up" end,
  check_arm_takes = function(r) return "the inserter at (" .. r.x .. "," .. r.y .. ") takes from nothing" end,
  check_arm_drops = function(r) return "the inserter at (" .. r.x .. "," .. r.y .. ") drops onto nothing" end,
  check_unpowered = function(r) return "no pole supplies the " .. r.kind .. " at (" .. r.x .. "," .. r.y .. ")" end,
  check_poles_apart = function() return "the poles aren't all wired together" end,
  check_no_input = function(r) return "nothing brings " .. r.item .. " to the " .. r.of .. " machine at (" .. r.x .. "," .. r.y .. ")" end,
  check_no_way_out = function(r) return "the " .. r.item .. " machine at (" .. r.x .. "," .. r.y .. ") has no way out" end,
  check_overlap = function(r) return "two things stand on (" .. r.at .. ")" end,
  check_no_belt = function(r) return "no belt takes the " .. r.item .. " line at (" .. r.x .. "," .. r.y .. ")" end,
  check_lane_mixed = function(r) return "a lane carries " .. table.concat(r.items, " and ") .. " at (" .. r.at .. ")" end,
  check_no_maker = function(r) return "nothing here makes " .. r.item end,
  block_no_long_arm = function() return "its items come on two belts, which takes a long-handed inserter: none can be made yet" end,
  block_too_many = function(r) return r.machines .. " machines are more than a block takes" end,
}
