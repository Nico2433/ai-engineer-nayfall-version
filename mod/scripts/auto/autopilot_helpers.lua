-- What cells.lua, stash.lua, salvage.lua and the unlock steps use to work on goals: H, the table of keep-busy's own helpers (autopilot_sources and autopilot_hand add more to it).

local ap_core = require("scripts.auto.autopilot_core")
local ap_actions = require("scripts.auto.autopilot_actions")
local ap_layout = require("scripts.auto.autopilot_layout")
local ap_acquire = require("scripts.auto.autopilot_acquire")
local ap_place = require("scripts.auto.autopilot_place")
local ap_steam = require("scripts.auto.autopilot_steam")
local ap_science = require("scripts.auto.autopilot_science")
local state = ap_core.state
local tell = ap_core.tell
local insert = ap_actions.insert
local take = ap_actions.take
local route = ap_actions.route
local offsets = ap_layout.offsets
local craft = ap_acquire.craft
local get_items = ap_acquire.get_items
local plan_crafts = ap_acquire.plan_crafts
local place_all = ap_place.place_all
local steam = ap_steam.steam
local powered_lab, lab_on_power = ap_science.powered_lab, ap_science.lab_on_power
local feed_science = ap_science.feed_science
local P = {}
local M = P -- (replaced by the facade in init: its hooks are read at call time)

-- What cells.lua uses to work on goals.
local H = {hand_made_static = function(item) return M.hand_made_static(item) end, state = state, tell = tell, offsets = offsets, look = ap_layout.look, SPOT = ap_layout.SPOT, get_items = get_items, to_hand = ap_acquire.to_hand, still_coming = ap_acquire.still_coming, plan_crafts = plan_crafts, route = route, insert = insert, take = take,
  place_all = place_all, craft = craft, steam = steam, powered_lab = powered_lab, lab_on_power = lab_on_power, feed_science = feed_science}
P.H = H -- (tests)

function P.init(facade) M = facade end
P.H = H
return P
