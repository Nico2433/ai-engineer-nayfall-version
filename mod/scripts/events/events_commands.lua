-- Commands and the toggle key (split out of control.lua; each event is registered once, in one file: a later registration replaces the earlier).
local bridge = require("scripts.net.bridge")
local director = require("scripts.ui.director")

-- RCON only: the helper app's channel. Players (cmd.player_index set) are refused.
commands.add_command("aie", {"command-help.aie"}, function(cmd)
  if cmd.player_index then return end
  local ok, request = pcall(helpers.json_to_table, cmd.parameter or "")
  local response = bridge.handle(ok and request or nil)
  -- A LocalisedString is translated only when printed directly, not inside JSON: an op's `localised`
  -- (the tips op's texts) goes raw after the JSON line.
  local localised = response.localised
  response.localised = nil
  rcon.print(helpers.table_to_json(response))
  if localised then
    -- A bad LocalisedString (too deep, too many parameters) errors here, after the JSON line: say so in a
    -- marker line the app turns into an error (PRINT_FAILED in rust/crates/engineer-core/src/tips.rs).
    local printed, err = pcall(rcon.print, localised)
    if not printed then rcon.print("\x15print failed: " .. tostring(err):gsub("[\r\n]", " ")) end
  end
end)

commands.add_command("ai", {"command-help.ai"}, function(cmd)
  local player = cmd.player_index and game.get_player(cmd.player_index)
  if not player then return end
  local text = cmd.parameter or ""
  -- `/ai` alone is for quick messages, not the window (its button and key open that): it says how.
  if text:match("^%s*$") then
    player.print({"ai-engineer.usage"})
    return
  end
  local err = bridge.player_says(player, text)
  if err then player.print(err) end
end)

-- The shortcut bar button and its key: the chat window.
local function toggle_window(event)
  local player = game.get_player(event.player_index)
  if not player then return end
  bridge.toggle_window(player)
end
script.on_event("ai-engineer-toggle", toggle_window)
script.on_event(defines.events.on_lua_shortcut, function(event)
  if event.prototype_name == "ai-engineer-toggle" then toggle_window(event) end
end)

commands.add_command("ai-pair", {"command-help.ai-pair"}, function(cmd)
  local player = cmd.player_index and game.get_player(cmd.player_index)
  if not player then return end
  local err = bridge.pair(player, (cmd.parameter or ""):match("^%s*(%d+)%s*$"))
  if err then player.print(err) end
end)

commands.add_command("ai-unpair", {"command-help.ai-unpair"}, function(cmd)
  local player = cmd.player_index and game.get_player(cmd.player_index)
  if not player then return end
  local err = bridge.unpair(player, (cmd.parameter or ""):match("^%s*(.-)%s*$"))
  if err then player.print(err) end
end)

-- Filming: a camera following the engineer, and timelapse screenshots.
for name, handler in pairs({["ai-cam"] = director.cam_command, ["ai-timelapse"] = director.timelapse_command}) do
  commands.add_command(name, {"command-help." .. name}, function(cmd)
    local player = cmd.player_index and game.get_player(cmd.player_index)
    if not player then return end
    local err = handler(player, cmd.parameter)
    if err then player.print(err) end
  end)
end
