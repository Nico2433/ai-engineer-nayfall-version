-- The sentences of a fluid line's reasons (words/init.lua): its diagnosis, its layout search, and what a goal says of them.
local rates = require("scripts.words.rate_text")
local pos_text = require("scripts.words.pos_text")

local function at(p) return pos_text.short(p) end

local function net_pipes(r) return "the " .. r.fluid .. " pipes from the " .. r.from end

local function port_of(r) return " input (box " .. r.box .. ", at " .. at(r.port) .. ")" end

local function hundredths(n) return math.floor(n * 100) / 100 end

-- What the layout search turned down most (`turned`: {n, what}).
local function turned(list)
  local out = {}
  for _, t in ipairs(list or {}) do out[#out + 1] = t.n .. " " .. t.what end
  return #out > 0 and (" [turned down: " .. table.concat(out, ", ") .. "]") or ""
end

return {
  -- A placed fluid line's diagnosis (fluid_line_outlets).
  line_not_laid = function() return "not laid out yet" end,
  line_owner_removed = function(r) return "the owner removed the " .. r.name .. " at " .. at(r.at) .. "; the line is down until it's back or the goal is cancelled" end,
  line_foreign_part = function(r)
    return "the " .. r.name .. " at " .. at(r.at) .. " isn't the one the engineer built there; the line is down until it's cleared or the goal is cancelled"
  end,
  line_tap = function(r)
    return "the pipe at " .. at(r.at) .. " of the " .. r.fluid .. " net is connected to a " .. r.other .. " at " .. at(r.other_at) ..
      " that isn't the line's: the net isn't alone"
  end,
  line_lane_blocked = function(r)
    return "the " .. r.name .. " at " .. at(r.at) .. " is missing and a " .. r.other .. " of someone else stands at " .. at(r.other_at) ..
      " on its line: it would pair with the wrong end, so it isn't put back until that's gone"
  end,
  line_part_missing = function(r)
    return "the " .. (r.side or "") .. r.name .. " at " .. at(r.at) .. " is missing" .. (r.gone and (" (" .. r.gone .. " of the " .. r.pipes .. " pipes)") or "")
  end,
  line_wrong_fluid = function(r) return "the " .. r.pump .. " at " .. at(r.at) .. " pumps " .. tostring(r.gives or "nothing") .. ", not " .. r.fluid end,
  line_unpaired = function(r) return "the " .. r.name .. " at " .. at(r.a) .. " and the one at " .. at(r.b) .. " aren't paired with each other" end,
  line_mispaired = function(r)
    return "the " .. r.name .. " at " .. at(r.a) .. " and the one at " .. at(r.b) .. " aren't paired with each other" ..
      (r.other and (" (one pairs with the " .. r.other .. " at " .. at(r.other_at) .. ")") or " (out of reach, or out of line)")
  end,
  line_net_shared = function(r) return net_pipes(r) .. " to the " .. r.machine .. " also reach another port: the net isn't alone" end,
  line_net_port = function(r) return net_pipes(r) .. " reach the " .. r.machine .. " at a port that isn't its " .. r.fluid .. port_of(r) end,
  line_net_box_cut = function(r) return net_pipes(r) .. " don't reach the " .. r.machine .. "'s" .. port_of(r) end,
  line_net_cut = function(r) return net_pipes(r) .. " don't reach the " .. r.machine .. "'s input at " .. at(r.port) end,
  line_off_well = function(r) return "the " .. r.pump .. " at " .. at(r.at) .. " isn't on a " .. r.resource .. " well any more" end,
  line_pump_unpowered = function(r) return "the " .. r.pump .. " at " .. at(r.at) .. " has no power" end,
  line_no_recipe = function(r) return "the " .. r.machine .. " isn't set to " .. r.recipe end,
  line_link_shared = function(r)
    return "the pipe from the " .. r.from .. "'s " .. r.fluid .. " output to the " .. r.machine .. " also reaches another port of the " .. r.from .. ": the link isn't alone"
  end,
  line_wrong_port = function(r) return "the pipes from the " .. r.from .. " reach the " .. r.machine .. " at a port that isn't its " .. r.fluid .. port_of(r) end,
  line_cut = function(r)
    return "the pipes from the " .. r.from .. " don't reach the " .. r.machine .. "'s " .. r.fluid .. port_of(r) ..
      (r.no_connection and ": the machine has no connection there" or "")
  end,
  line_short = function(r) return "the pipes from the " .. r.from .. " don't reach the " .. r.machine .. "'s input at " .. at(r.port) end,
  line_outlet_cut = function(r)
    return "the " .. r.outlet .. " at " .. at(r.at) .. " isn't connected to the " .. r.machine .. "'s " .. r.fluid .. " output" ..
      (r.no_connection and ": the machine has no connection there" or "")
  end,
  line_outlet_shared = function(r)
    return "the " .. r.outlet .. " at " .. at(r.at) .. " is connected to " ..
      (r.other and ("a " .. r.other .. " at " .. at(r.other_at) .. ", besides the ") or "something besides the ") ..
      r.machine .. ": what it gains isn't only this machine's, so the output isn't counted there"
  end,
  line_unpowered = function(r) return "the " .. r.machine .. " has no power" end,
  line_low_power = function(r) return "the " .. r.machine .. " has " .. (r.low and "low" or "no") .. " power" end,
  line_machine_frozen = function(r) return "the " .. r.machine .. " is frozen: it needs heat" .. r.heat end,
  line_machine_unfuelled = function(r) return "the " .. r.machine .. " has no fuel" end,
  line_output_full = function(r)
    return "the " .. r.machine .. "'s output is full" ..
      (r.tank and (": the " .. r.tank .. " at " .. at(r.tank_at) .. " is full of " .. r.fluid .. "; nothing empties it (a tank is never flushed), so the line stops until the owner uses or removes some")
        or r.chest and (": the " .. r.chest .. " at " .. at(r.chest_at) .. " is full")
        or r.inserter and (": the " .. r.inserter .. " has no fuel") or "")
  end,
  line_input_blocked = function(r)
    return "the input chest for " .. r.item .. " at " .. at(r.at) .. " can't take any: it is full of something else; the engineer brings nothing until it's cleared"
  end,
  line_input_unfuelled = function(r) return "the input " .. r.inserter .. " at " .. at(r.at) .. " has no fuel" end,
  line_item_starved = function(r)
    local short = {}
    for _, x in ipairs(r.short) do short[#short + 1] = x.item .. " (" .. x.n .. " in the chest at " .. at(x.at) .. ")" end
    return "the " .. r.machine .. " is short of " .. table.concat(short, ", ") .. " (for " .. r.secs ..
      " s): the supplier's chest has none to carry, or the engineer hasn't brought it yet"
  end,
  line_low_yield = function(r)
    return "the " .. r.resource .. " well under the " .. r.pump .. " now gives " .. hundredths(r.gives) .. " " .. r.fluid ..
      " a second, and the line needs " .. hundredths(r.need) .. ": the " .. r.machine .. " runs at what the well gives"
  end,
  line_fluid_starved = function(r) return "the " .. r.machine .. " is short of " .. r.fluid .. " (for " .. r.secs .. " s) though the pipes reach it" end,
  -- One machine's verdict in a line of many.
  line_slot = function(r, to, say)
    return (r.net and ("net " .. r.k .. " of " .. r.n .. " (" .. r.fluid .. " into the ") or ("machine " .. r.k .. " of " .. r.n .. ", the ")) .. r.machine .. " at " ..
      serpent.line(r.at) .. (r.net and ")" or "") .. ": " .. say(r.because, to)
  end,
  line_held_back = function(r, to, say) return say(r.held, to) .. " (" .. say(r.because, to) .. ")" end,
  byproduct_stuck = function(r)
    return "nothing takes all the " .. table.concat(r.names, " and ") .. " made beside it" ..
      (r.piles[1] and (", and there is no room for more " .. table.concat(r.piles, " and ")) or "")
  end,
  line_problem = function(r, to, say) return r.diag .. ": " .. say(r.because, to) end,
  line_retry_later = function(r, to, say) return say(r.because, to) .. "; trying again later" end,
  ground_taken_resume = function(r, to, say)
    return say(r.because, to) .. (r.stood and ": it goes back up once that is cleared" or ": clear it, then resume goal " .. r.goal)
  end,
  -- What stands on a goal's parts' spots (production/goals_shared: ground_words): `stands` {thing, x, y, item}, the first of them, `more` beyond.
  part_ground = function(r)
    local said = {}
    for i, x in ipairs(r.stands) do
      said[i] = "a " .. x.thing .. " at (" .. math.floor(x.x) .. ", " .. math.floor(x.y) .. ") stands where the " .. r.label .. "'s " .. x.item .. " goes"
    end
    return table.concat(said, "; ") .. (r.more > 0 and ("; and " .. r.more .. " more") or "")
  end,
  plan_on_ghosts = function(r)
    return "ghosts of a blueprint lie where it would build, at (" .. math.floor(r.at.x) .. "," .. math.floor(r.at.y) .. "): build them or remove them"
  end,
  player_ghosts = function(r, to, say) return say(r.because, to) .. "; ghosts of a blueprint take ground there: build them or remove them" end,
  goal_ground = function(r, to, say) return "Goal " .. r.goal .. ": " .. say(r.because, to) .. "." end,
  machines_ground = function(r) return r.name .. " at " .. at(r.at) .. " is where the " .. r.item .. " machines go" end,
  machines_stay = function(r, to, say) return say(r.because, to) .. "; the finished machines stay: clear it, or goal resume with x, y to move them" end,

  -- Why a fluid line's layout search found none (fluid_line_search, fluid_line_sites).
  line_no_output = function(r) return "the " .. r.machine .. " has no output for " .. r.fluid end,
  line_no_input = function(r) return "the " .. r.machine .. " has no input for " .. r.fluid end,
  line_no_shore = function(r)
    return "no shore of " .. (r.fluid or "any fluid") .. " near home where a " .. r.pump .. " can be placed" .. (r.cold and " and stays warm" or "") .. turned(r.turned)
  end,
  line_wells_low = function(r)
    return "the best free " .. r.resource .. " well within " .. r.reach .. " tiles of home gives " .. hundredths(r.best) .. " " .. r.fluid .. " a second with a " ..
      r.pump .. " and the line needs " .. hundredths(r.need) .. "; ask for at most " .. math.floor(r.best / r.need * 1000) / 10 .. "% of that" .. turned(r.turned)
  end,
  line_wells_no_room = function(r)
    return "no room for a " .. r.pump .. " on any free " .. r.resource .. " well within " .. r.reach .. " tiles of home (" .. r.free .. " free)" .. turned(r.turned)
  end,
  line_wells_taken = function(r)
    return "every " .. r.resource .. " well within " .. r.reach .. " tiles of home is taken: a drill or another goal's ground is on it (" .. r.taken .. " wells)" ..
      turned(r.turned)
  end,
  line_no_well = function(r) return "no " .. r.resource .. " well within " .. r.reach .. " tiles of home for a " .. r.pump .. " to mine" .. turned(r.turned) end,
  line_no_route = function(r)
    return "no pipe route from " .. (r.branch and "the line's header" or r.pump and ("a " .. r.pump .. " on the " .. r.fluid .. " shore") or "the " .. r.fluid .. " output of the machine before it") .. " to " ..
      (r.join and ("the " .. r.fluid .. " net beside the " .. r.machine) or ("a " .. r.machine .. "'s input")) ..
      (r.shore and (" (the nearest shore is " .. r.shore .. " tiles away)") or " near it") .. " (" .. r.tried .. " tried" ..
      (r.ground and (", surface pipes first, then " .. r.ground .. " jumps of up to " .. r.jump .. " tiles") or "") ..
      "; pipes keep clear of other fluid systems, the machine's other ports and reserved areas" .. (r.cold and ", and stay warm" or "") .. ")" .. turned(r.turned)
  end,
  line_no_power_line = function(r)
    return "no power line from the electric network reaches a " .. r.machine .. " by a " .. r.fluid .. " shore near home without crossing its own parts" ..
      (r.cold and " (or staying warm)" or "") .. turned(r.turned)
  end,
  line_no_machine_room = function(r)
    return "no room for a " .. r.machine .. " with its output inserter and chest within " .. r.within .. " tiles of " ..
      (r.branch and "the line's header" or r.link and "the machine before it" or ("a " .. r.fluid .. " shore near home")) ..
      (r.frozen and " (the spots found would leave it frozen: it needs heat)" or "") .. turned(r.turned)
  end,
  line_layout = function(r, to, say)
    local where = r.net and ("net " .. r.net .. " of " .. r.nets .. " (the " .. r.fluid .. " of stage " .. r.stage .. "): ")
      or r.link and ("stage " .. r.link .. " of " .. r.links .. " of the chain: ")
      or r.slot and ("machine " .. r.slot .. " of " .. r.slots .. " in the row: ") or ""
    return where .. say(r.because, to) .. (r.variants and r.variants > 0 and (" (" .. (r.variants + 1) .. " layouts tried)") or "") ..
      (r.fewer and ("; ask for at most " .. rates.rate_text_down(r.fewer) .. " (a layout of fewer machines)") or "")
  end,
}
