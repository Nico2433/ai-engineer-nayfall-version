-- Map pings and chart tags the engineer can see. A player's map ping (the "Ping a map location" control) posts
-- a chat message carrying [gps=x,y,surface]; so does any message with a location link. Public chat
-- (on_console_chat) is kept for every engineer whose owner sent it or who lets that player talk to it
-- (util.may_talk), on the player's force; a message sent to one engineer (/ai, its chat window) only for that
-- engineer. Only links on the engineer's own surface are kept, the last KEEP per engineer:
-- storage.pings[owner] = {{by, index, force, x, y, surface, tick}, ...}, oldest first. Each is checked again
-- when read (same force, still allowed), so a force or permission change drops old pings.
-- A message reaching the engineer gets its [gps] links as plain (x,y) ("(x,y on gleba)" for another surface)
-- and its speaker's recent pings appended; the `marks` tool lists the pings and the force's chart tags.
local util = require("scripts.util")
local M = {}

local KEEP = 5
local RECENT = 2 * 60 * 60 -- a message gets its speaker's pings from this recent
local TAG_RADIUS, MAX_TAGS = 256, 10

local TAG = "%[gps=([^%]]*)%]"

-- One gps tag's inside ("x,y" or "x,y,surface"): x, y and the surface named (nil: none), or nil when malformed.
local function parse(inner)
  local sx, sy, rest = inner:match("^%s*(%-?%d+%.?%d*)%s*,%s*(%-?%d+%.?%d*)%s*(.*)$")
  if not sx then return nil end
  local surface
  if rest ~= "" then
    surface = rest:match("^,%s*([^,]-)%s*$")
    if not surface or surface == "" then return nil end
  end
  return tonumber(sx), tonumber(sy), surface
end
M.parse = parse

local function num(v)
  return string.format("%g", math.floor(v * 10 + 0.5) / 10)
end
local function at(x, y) return "(" .. num(x) .. "," .. num(y) .. ")" end

-- The well-formed [gps] links in `text`: {x, y, surface} (no surface named: `default`).
local function links(text, default)
  local out = {}
  for inner in tostring(text or ""):gmatch(TAG) do
    local x, y, s = parse(inner)
    if x and y then out[#out + 1] = {x = x, y = y, surface = s or default} end
  end
  return out
end

local function player_force(speaker)
  return speaker.force and speaker.force.name
end

-- Whether a kept ping still counts for `owner`'s engineer `e`: the same force as when sent, and its sender
-- still on it and still allowed to talk to the engineer.
local function still_ok(owner, e, p)
  if not (e and e.valid) or e.force.name ~= p.force or e.surface.name ~= p.surface then return false end
  local player = p.index > 0 and game.get_player(p.index) or nil
  if not player then return p.index == owner end -- (the test owner 0, or a player gone from the save)
  return player.force.name == p.force and util.may_talk(owner, player)
end

local function keep(owner, rec, speaker, found)
  local e = rec.entity
  if not (e and e.valid) or e.force.name ~= player_force(speaker) or not util.may_talk(owner, speaker) then return end
  for _, p in ipairs(found) do
    if p.surface == e.surface.name then
      storage.pings = storage.pings or {}
      local list = storage.pings[owner] or {}
      storage.pings[owner] = list
      list[#list + 1] = {by = speaker.name, index = speaker.index, force = e.force.name, x = p.x, y = p.y, surface = p.surface,
        tick = game.tick}
      while #list > KEEP do table.remove(list, 1) end
    end
  end
end

-- Records the [gps] links `speaker` ({index, name, force, surface}: a LuaPlayer or a test stand-in) put in
-- `text`: for `only` (the owner whose engineer the message was sent to), else for every engineer (public chat).
function M.record(speaker, text, only)
  local found = links(text, speaker.surface and speaker.surface.name)
  if #found == 0 then return end
  if only then
    local rec = storage.engineers[only]
    if rec then keep(only, rec, speaker, found) end
    return
  end
  for owner, rec in pairs(storage.engineers) do keep(owner, rec, speaker, found) end
end

-- `text` as `owner`'s engineer gets it from player `index` (whose links without a surface are on `default`):
-- well-formed [gps] links as plain (x,y), "(x,y on <surface>)" off the engineer's surface, malformed ones left
-- as they are; then that player's pings from the last RECENT ticks ("[Bob pinged (-65.5,-17.5) 20s ago]").
function M.annotate(owner, index, text, default)
  local rec = storage.engineers[owner]
  local e = rec and rec.entity
  local here = e and e.valid and e.surface.name or nil
  default = default or here
  local plain = tostring(text or ""):gsub(TAG, function(inner)
    local x, y, s = parse(inner)
    if not x then return nil end
    s = s or default
    if s and s ~= here then return "(" .. num(x) .. "," .. num(y) .. " on " .. s .. ")" end
    return at(x, y)
  end)
  local notes = {}
  for _, p in ipairs((storage.pings or {})[owner] or {}) do
    if p.index == index and game.tick - p.tick <= RECENT and still_ok(owner, e, p) then
      notes[#notes + 1] = "[" .. p.by .. " pinged " .. at(p.x, p.y) .. " " .. math.floor((game.tick - p.tick) / 60) .. "s ago]"
    end
  end
  if #notes == 0 then return plain end
  return plain .. " " .. table.concat(notes, " ")
end

-- The marks tool: recent pings and the force's chart tags on this surface near the engineer, nearest first.
function M.list(rec)
  local e = rec.entity
  local here = e.position
  local pings = {}
  local list = (storage.pings or {})[rec.owner] or {}
  for i = #list, 1, -1 do
    local p = list[i]
    if still_ok(rec.owner, e, p) then
      pings[#pings + 1] = {by = p.by, position = util.pos(p), seconds_ago = math.floor((game.tick - p.tick) / 60),
        distance = math.floor(util.distance(p, here))}
    end
  end
  local tags = {}
  local area = {{here.x - TAG_RADIUS, here.y - TAG_RADIUS}, {here.x + TAG_RADIUS, here.y + TAG_RADIUS}}
  for _, t in ipairs(e.force.find_chart_tags(e.surface, area)) do
    local icon = t.icon
    tags[#tags + 1] = {text = t.text ~= "" and t.text or nil, icon = icon and icon.name or nil, position = util.pos(t.position),
      distance = math.floor(util.distance(t.position, here))}
  end
  table.sort(tags, function(a, b)
    if a.distance ~= b.distance then return a.distance < b.distance end
    if a.position.x ~= b.position.x then return a.position.x < b.position.x end
    return a.position.y < b.position.y
  end)
  local more = #tags - MAX_TAGS
  for i = #tags, MAX_TAGS + 1, -1 do tags[i] = nil end
  return {pings = #pings > 0 and pings or nil, tags = #tags > 0 and tags or nil, more_tags = more > 0 and more or nil,
    note = (#pings == 0 and #tags == 0) and ("No pings from players you listen to and no map tags within " .. TAG_RADIUS .. " tiles") or nil}
end

-- A player forgotten: their pings go (control.lua's on_player_removed).
function M.player_removed(index)
  for owner, list in pairs(storage.pings or {}) do
    for i = #list, 1, -1 do if list[i].index == index then table.remove(list, i) end end
    if owner == index then storage.pings[owner] = nil end
  end
end

return M
