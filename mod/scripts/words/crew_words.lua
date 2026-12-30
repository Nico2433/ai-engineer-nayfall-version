-- The sentences of crew/'s reasons (words/init.lua).
local pos_text = require("scripts.words.pos_text")
return {
  no_ground = function(r) return "There is no ground to stand on within " .. r.radius .. " tiles of " .. pos_text.short(r.near) end,
  not_created = function(r) return "Could not create the engineer near " .. pos_text.short(r.near) end,
  no_room_by_hub = function(r) return "there is no room beside the hub of " .. r.platform end,
  no_hatch = function(r) return "the hub of " .. r.platform .. " has no free cargo hatch right now" end,
}
