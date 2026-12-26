-- Cheat tools: cheat_items, run_lua (both refused unless the map setting and the app allow cheats).
local names = require("scripts.core.names")
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
require("scripts.crew.engineer")
local common = require("scripts.tool.tools_common")
local tools = common.tools
local M = {}
-- Whether the map setting allows cheats at all (asked by the guard below, and told to the app).
function M.allowed() return settings.global["ai-engineer-allow-cheats"].value == true end

-- Cheats: only when the map setting allows them and the app offers them (its setup, sent with every poll).
local memory = require("scripts.crew.memory")
local function require_cheats(rec)
  -- A guest's standing order or note reaches the model in every later turn: while one stands the cheats stay shut (in code, not by the
  -- model's good sense). Those of people no longer allowed to talk to it don't count.
  local orders = memory.guest_orders(rec)
  if #orders > 0 then
    local o = orders[1]
    util.fail("Cheats are shut while a guest's " .. (o.kind == "order" and "standing order" or "note") .. " stands (#" .. o.id .. " by " .. o.by .. "): your owner can have it forgotten (memory forget id " .. o.id .. ")")
  end
  if not M.allowed() then util.fail("Cheats are off in this map's settings") end
  if not ((storage.options or {})[rec.owner] or {}).cheats then util.fail("Cheats are off") end
  -- (Whoever is asking now: a guest's turn stays theirs even once the owner has written meanwhile. A turn nobody asked for is the owner's.)
  local _, state = util.asking(rec)
  if state ~= "owner" then util.fail("Cheats only work on your owner's requests, and this one isn't theirs") end
end

tools.cheat_items = function(rec, args)
  require_cheats(rec)
  local item = prototypes.item[args.item]
  if not item then util.fail("Unknown item " .. args.item) end
  local added = rec.entity.insert({name = item.name, count = args.count or 1})
  if added == 0 then util.fail("Inventory full") end
  return {added = added, item = item.name}
end

-- Runs in its own environment over the game's globals: `engineer` and `owner` are set, print is
-- captured, and globals it assigns stay out of the mod's.
tools.run_lua = function(rec, args)
  require_cheats(rec)
  local printed = {}
  local env = setmetatable({
    engineer = rec.entity,
    owner = locate.owner_player(rec),
    print = function(...)
      local parts = {}
      for i = 1, select("#", ...) do parts[#parts + 1] = tostring((select(i, ...))) end
      if #printed < 20 then printed[#printed + 1] = names.cut(table.concat(parts, " "), 500) end
    end,
  }, {__index = _ENV})
  local chunk, err = load(args.code, "run_lua", "t", env)
  if not chunk then util.fail("Lua syntax error: " .. tostring(err)) end
  local ok, result = pcall(chunk)
  if not ok then util.fail("Lua error: " .. (type(result) == "table" and tostring(result.message) or tostring(result))) end
  local text = serpent.line(result, {comment = false, nocode = true, maxlevel = 4})
  if #text > 2000 then text = names.cut(text, 2000) .. "..." end
  return {returned = text, printed = #printed > 0 and printed or nil}
end

return M
