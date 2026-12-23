-- The pins players put on an engineer (Alt + right click on it: the game's own list beside the map). The game drops a pin with its
-- target: when the engineer is teleported to another surface (the end of a rocket ride) and when it dies. A player's own character is
-- pinned as the player, which survives both. So who had a pin on it is kept, and the pin is put on again once it stands elsewhere or
-- has a new body. By script, as only a player's click makes one.
local util = require("scripts.core.util")

local M = {}

-- The pins on `entity` alone: {player index, label, preview distance}.
local function read(entity)
  local out = {}
  for _, player in pairs(game.players) do
    for _, pin in ipairs(player.get_pins()) do
      local targets = pin.targets
      if #targets == 1 and targets[1] == entity then
        out[#out + 1] = {player = player.index, label = pin.label, preview = pin.preview_distance}
      end
    end
  end
  return out
end

-- Every couple of seconds (events_ticks): `rec.pins` is what was on it at the last look, and on which body and surface.
function M.sweep()
  for _, id in ipairs(util.engineer_order()) do
    local rec = storage.engineers[id]
    local e, was = rec.entity, rec.pins
    if e and e.valid then
      local now = read(e)
      if was and (was.unit ~= e.unit_number or was.surface ~= e.surface.index) then
        local has = {}
        for _, pin in ipairs(now) do has[pin.player] = true end
        for _, pin in ipairs(was.list) do
          local player = game.get_player(pin.player)
          if player and not has[pin.player] then
            player.add_pin{entity = e, label = pin.label ~= "" and pin.label or nil, preview_distance = pin.preview}
            now[#now + 1] = pin
          end
        end
      end
      rec.pins = {unit = e.unit_number, surface = e.surface.index, list = now}
    end
  end
end

return M
