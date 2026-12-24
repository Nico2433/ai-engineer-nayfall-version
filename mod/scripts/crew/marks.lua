-- Map pings and chart tags the engineer can see. A player's map ping (the "Ping a map location" control) posts
-- a chat message carrying [gps=x,y,surface]; so does any message with a location link. Public chat
-- (on_console_chat) is kept for every engineer whose owner sent it or who lets that player talk to it
-- (access.may_talk), on the player's force; a message sent to one engineer (/ai, its chat window) only for that
-- engineer. Only links on the engineer's own surface are kept, the last KEEP per engineer:
-- storage.pings[engineer id] = {{by, index, force, x, y, surface, tick}, ...}, oldest first. Each is checked again
-- when read (same force, still allowed), so a force or permission change drops old pings.
-- A message reaching the engineer gets its [gps] links as plain (x,y) ("(x,y on gleba)" for another surface)
-- and its speaker's recent pings appended; the `marks` tool lists the pings and the force's chart tags, and places the engineer's own:
-- action ping (a chat line `Name: [gps=x,y,surface] text` printed to the force: the game's own ping link, and, as a script print, never an
-- on_console_chat, so it is neither kept as a player's ping nor wakes anyone; the other engineers of the force list it, from that engineer)
-- and tag/untag (a lasting chart tag; only the ones it put itself, storage.own_tags[id]). At most PER_MINUTE of either a minute.
local group = require("scripts.core.group")
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local names = require("scripts.core.names")
local enemies = require("scripts.core.enemies")
local M = {}

local KEEP = 5
local LINKS_READ = 4 -- how many links of a message are looked at for what stands there
local RECENT = 2 * 60 * 60 -- a message gets its speaker's pings from this recent
local TAG_RADIUS, MAX_TAGS = 256, 10
local PER_MINUTE, TEXT_MAX, OWN_TAGS, PLACED_KEEP = 4, 60, 10, 10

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

local function at(x, y) return geometry.short_text({x = x, y = y}) end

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

-- Whether a kept ping still counts for engineer `rec` (body `e`): the same force as when sent, and its sender
-- still on it and still allowed to talk to the engineer.
local function still_ok(rec, e, p)
  if not (e and e.valid) or e.force.name ~= p.force or e.surface.name ~= p.surface then return false end
  local player = p.index > 0 and util.find_player(p.index) or nil -- (util.find_player also finds the tests' made-up players)
  if not player then return p.index == rec.owner end -- (the test owner 0, or a player gone from the save)
  return player.force.name == p.force and util.may_use(rec, player)
end

local function keep(rec, speaker, found)
  local e = rec.entity
  if not (e and e.valid) or e.force.name ~= player_force(speaker) or not util.may_use(rec, speaker) then return end
  for _, p in ipairs(found) do
    if p.surface == e.surface.name then
      storage.pings = storage.pings or {}
      local list = storage.pings[rec.id] or {}
      storage.pings[rec.id] = list
      list[#list + 1] = {by = speaker.name, index = speaker.index, force = e.force.name, x = p.x, y = p.y, surface = p.surface,
        tick = game.tick}
      while #list > KEEP do table.remove(list, 1) end
    end
  end
end

-- Records the [gps] links `speaker` ({index, name, force, surface}: a LuaPlayer or a test stand-in) put in
-- `text`: for `only` (the id of the engineer the message was sent to), else for every engineer (public chat).
function M.record(speaker, text, only)
  local found = links(text, speaker.surface and speaker.surface.name)
  if #found == 0 then return end
  if only then
    local rec = storage.engineers[only]
    if rec then keep(rec, speaker, found) end
    return
  end
  for _, id in ipairs(util.engineer_order()) do keep(storage.engineers[id], speaker, found) end
end

-- What stands at a ping, in a few words, for the force that may know it (nothing of uncharted ground): the force's own chests (how many, by the
-- chest rule's radius: `M.chests_at`, which jobs_chests sets - it requires this file), an enemy base (nests and worms near), else its own
-- buildings, ore, or nil for nothing special. Counts are capped. Once per message and ping.
local COUNT_CAP = 50
M.CHEST_RADIUS = 4 -- the tiles around a point its chests are counted in (jobs_chests and memory read it)
-- (A chunk charted, or asked to be charted a moment ago - a headless game with nobody connected never finishes the second: the same ground.)
local function seen(force, surface, x, y)
  local c = {math.floor(x / 32), math.floor(y / 32)}
  return force.is_chunk_charted(surface, c) or force.is_chunk_requested_for_charting(surface, c)
end
local function capped(n) return n >= COUNT_CAP and (COUNT_CAP .. "+") or tostring(n) end
local function describe(e, p)
  local surface, force = e.surface, e.force
  if not seen(force, surface, p.x, p.y) then return "not charted" end
  local pos = {x = p.x, y = p.y}
  local parts = {}
  local function known(ent) return seen(force, surface, ent.position.x, ent.position.y) end
  -- A machine at the point: the line it is in (core/group.lua's rule).
  local machine = group.nearest(surface, pos, 2, {force = force, type = group.MACHINE_TYPES}, known)
  if machine then
    local line, product = group.machines(machine, known)
    if product then parts[#parts + 1] = #line .. " " .. machine.name .. " making " .. product end
  end
  local chests = M.chests_at and M.chests_at(surface, force, pos) or {}
  if #chests > 0 then parts[#parts + 1] = #chests .. " of your chests" end
  local nests, worms = 0, 0
  -- (Only what stands on ground the force has charted: a nest in a chunk it has not seen is not something it knows.)
  for _, t in ipairs(enemies.near(surface, force, pos, enemies.NEST_CLEARANCE, enemies.BASE_TYPES)) do
    if not known(t) then -- uncharted: not counted
    elseif t.type == "unit-spawner" then nests = nests + 1 else worms = worms + 1 end
    if nests + worms >= COUNT_CAP then break end
  end
  if nests + worms > 0 then parts[#parts + 1] = "enemy base, " .. capped(nests) .. " nests, " .. capped(worms) .. " worms" end
  if #parts == 0 then
    local mine = 0
    for _, b in ipairs(surface.find_entities_filtered{position = pos, radius = 12, force = force, limit = COUNT_CAP + 5}) do
      if b.type ~= "character" and b.type ~= "entity-ghost" and known(b) then mine = mine + 1 end
    end
    if mine > 0 then parts[#parts + 1] = capped(mine) .. " of your buildings"
    elseif surface.count_entities_filtered{position = pos, radius = 12, type = "resource", limit = 1} > 0 then parts[#parts + 1] = "ore" end
  end
  return #parts > 0 and table.concat(parts, "; ") or nil
end

-- `text` as engineer `id` gets it from player `index` (whose links without a surface are on `default`):
-- well-formed [gps] links as plain (x,y) and what stands there, "(x,y on <surface>)" off the engineer's surface, malformed ones left
-- as they are; then that player's pings from the last RECENT ticks ("[Bob pinged (-65.5,-17.5) 20s ago]").
function M.annotate(id, index, text, default)
  local rec = storage.engineers[id]
  local e = rec and rec.entity
  local here = e and e.valid and e.surface.name or nil
  default = default or here
  local linked = 0
  local plain = tostring(text or ""):gsub(TAG, function(inner)
    local x, y, s = parse(inner)
    if not x then return nil end
    s = s or default
    if s and s ~= here then return at(x, y):sub(1, -2) .. " on " .. s .. ")" end
    linked = linked + 1
    local what = s and linked <= LINKS_READ and describe(e, {x = x, y = y}) or nil
    return at(x, y) .. (what and (" [" .. what .. "]") or "")
  end)
  -- Places the owner names in the message itself ([gps] links, "(x, y)", "x,y") are the request's points too: the chests there are theirs
  -- to give (M.current), as the ones at a ping are.
  storage.request_points = storage.request_points or {}
  local points = {}
  local function point(x, y)
    x, y = tonumber(x), tonumber(y)
    if x and y and here and #points < 8 then points[#points + 1] = {x = x, y = y, surface = here, tick = game.tick, by = "message", index = index} end
  end
  for x, y in plain:gmatch("%(%s*(%-?%d+%.?%d*)%s*,%s*(%-?%d+%.?%d*)%s*%)") do point(x, y) end
  for x, y in plain:gmatch("%f[%d%-](%-?%d+%.?%d*)%s*,%s*(%-?%d+%.?%d*)%f[%D]") do
    local dup = false
    for _, q in ipairs(points) do if q.x == tonumber(x) and q.y == tonumber(y) then dup = true end end
    if not dup then point(x, y) end
  end
  storage.request_points[id] = points
  -- Newest first, the ones sent with this message marked: the model acted on a ping 114 s old rather than the one sent just now.
  -- (`request_since`: when the owner's previous message came; pings after it belong to this request: M.current.)
  storage.msg_tick = storage.msg_tick or {}
  storage.request_since = storage.request_since or {}
  storage.request_since[id] = storage.msg_tick[id] or 0
  storage.msg_tick[id] = game.tick
  local mine = {}
  for _, p in ipairs((storage.pings or {})[id] or {}) do
    if p.index == index and game.tick - p.tick <= RECENT and still_ok(rec, e, p) then mine[#mine + 1] = p end
  end
  table.sort(mine, function(a, b) return a.tick > b.tick end)
  local notes = {}
  for _, p in ipairs(mine) do
    local new = p.tick > storage.request_since[id]
    notes[#notes + 1] = "[" .. (new and "NEW ping with this message" or "earlier ping, an old one") .. " from " .. p.by .. " at " .. at(p.x, p.y) .. ", " ..
      math.floor((game.tick - p.tick) / 60) .. "s ago" .. (function() local d = e and e.valid and describe(e, p) return d and (": " .. d) or "" end)() .. "]"
  end
  if #notes == 0 then return plain end
  return plain .. " " .. table.concat(notes, " ")
end

-- This engineer's lasting map tags still on the map, on every surface (storage.own_tags[id]: LuaCustomChartTag; a removed one is dropped).
local function own_tags(rec)
  storage.own_tags = storage.own_tags or {}
  local live = {}
  for _, t in ipairs(storage.own_tags[rec.id] or {}) do if t.valid then live[#live + 1] = t end end
  storage.own_tags[rec.id] = live
  return live
end

-- The marks tool: recent pings and the force's chart tags on this surface near the engineer, nearest first.
function M.list(rec)
  local e = rec.entity
  local here = e.position
  local pings = {}
  local list = (storage.pings or {})[rec.id] or {}
  for i = #list, 1, -1 do
    local p = list[i]
    if still_ok(rec, e, p) then
      pings[#pings + 1] = {by = p.by, position = util.pos(p), seconds_ago = math.floor((game.tick - p.tick) / 60),
        distance = math.floor(util.distance(p, here))}
    end
  end
  local tags = {}
  local area = {{here.x - TAG_RADIUS, here.y - TAG_RADIUS}, {here.x + TAG_RADIUS, here.y + TAG_RADIUS}}
  local mine = {}
  for _, t in ipairs(own_tags(rec)) do mine[t.tag_number] = true end
  for _, t in ipairs(e.force.find_chart_tags(e.surface, area)) do
    -- A tag's words are read only from the engineer itself and from a player who may use it (the pings' rule): anyone else's, and a
    -- script's (no author), is an icon at a place.
    local user = not mine[t.tag_number] and t.last_user or nil
    local by = mine[t.tag_number] and "you" or (user and util.may_use(rec, user) and user.name) or nil
    local text = by and names.cut(names.clean(t.text, true), TEXT_MAX) or ""
    local icon = t.icon
    tags[#tags + 1] = {text = text ~= "" and text or nil, by = text ~= "" and by or nil, icon = icon and icon.name or nil,
      position = util.pos(t.position), distance = math.floor(util.distance(t.position, here))}
  end
  table.sort(tags, function(a, b)
    if a.distance ~= b.distance then return a.distance < b.distance end
    if a.position.x ~= b.position.x then return a.position.x < b.position.x end
    return a.position.y < b.position.y
  end)
  local more = #tags - MAX_TAGS
  for i = #tags, MAX_TAGS + 1, -1 do tags[i] = nil end
  -- The other engineers' own pings (M.put), from them.
  for _, q in ipairs(storage.placed_pings or {}) do
    if q.id ~= rec.id and q.force == e.force.name and q.surface == e.surface.name and game.tick - q.tick <= RECENT then
      pings[#pings + 1] = {by = q.by .. " (engineer)", position = util.pos(q), seconds_ago = math.floor((game.tick - q.tick) / 60),
        distance = math.floor(util.distance(q, here)), text = q.text}
    end
  end
  table.sort(pings, function(a, b) return a.seconds_ago < b.seconds_ago end)
  return {pings = #pings > 0 and pings or nil, tags = #tags > 0 and tags or nil, more_tags = more > 0 and more or nil,
    note = (#pings == 0 and #tags == 0) and ("No pings from players you listen to and no map tags within " .. TAG_RADIUS .. " tiles") or nil}
end

-- The marks tool's placing: args.action "ping" or "tag" at args.x, args.y with args.text (short, cleaned), or "untag" there.
function M.put(rec, args)
  local e = rec.entity
  local action = args.action
  if type(args.x) ~= "number" or type(args.y) ~= "number" then util.fail(action .. " needs x and y (or place)") end
  local x, y = math.floor(args.x * 2 + 0.5) / 2, math.floor(args.y * 2 + 0.5) / 2
  local text = names.cut(names.clean(args.text, true), TEXT_MAX)
  storage.mark_ticks = storage.mark_ticks or {}
  local recent = {}
  for _, t in ipairs(storage.mark_ticks[rec.id] or {}) do if game.tick - t < 3600 then recent[#recent + 1] = t end end
  storage.mark_ticks[rec.id] = recent
  if #recent >= PER_MINUTE then util.fail("Too many marks: at most " .. PER_MINUTE .. " pings or tags a minute; wait, or give coordinates in your reply") end
  local force, surface = e.force, e.surface
  if action == "ping" then
    local line = "[color=" .. util.chat_color(rec, e.color) .. "]" .. rec.name .. ":[/color] [gps=" .. x .. "," .. y .. "," .. surface.name .. "]" .. (text ~= "" and (" " .. text) or "")
    force.print(line, {skip = defines.print_skip.never})
    storage.placed_pings = storage.placed_pings or {}
    local list = storage.placed_pings
    list[#list + 1] = {id = rec.id, by = rec.name, force = force.name, surface = surface.name, x = x, y = y, text = text ~= "" and text or nil,
      tick = game.tick}
    while #list > PLACED_KEEP do table.remove(list, 1) end
    recent[#recent + 1] = game.tick
    return {pinged = {x = x, y = y}, text = text ~= "" and text or nil}
  end
  local mine = own_tags(rec)
  if action == "untag" then
    for _, t in ipairs(mine) do
      if t.surface == surface and math.abs(t.position.x - x) <= 1 and math.abs(t.position.y - y) <= 1 then
        local at_x, at_y = t.position.x, t.position.y
        t.destroy()
        return {removed = {x = at_x, y = at_y}}
      end
    end
    util.fail("No map tag of yours at (" .. x .. "," .. y .. "); only the tags you put yourself can be removed")
  end
  if #mine >= OWN_TAGS then util.fail("You already have " .. OWN_TAGS .. " map tags; untag one first") end
  local tag = force.add_chart_tag(surface, {position = {x = x, y = y}, text = text ~= "" and text or rec.name})
  if not tag then util.fail("That spot isn't charted, so a map tag can't go there") end
  mine[#mine + 1] = tag
  recent[#recent + 1] = game.tick
  return {tagged = {x = x, y = y}, text = tag.text}
end

-- The player index of whoever is ASKING `rec` now (util.asking): the owner's, the guest's, nil when that guest has lapsed. The one filter of
-- whose pings count, for the current request and for the remembered ones alike.
local function asker_index(rec)
  local who, state = util.asking(rec)
  return state == "owner" and rec.owner or (state == "guest" and who.index) or nil
end

-- The pings of the asker's current request for engineer `id`: those made since the message before it (annotate), newest first; only the
-- asker's own and still valid, never a third player's.
function M.current(id)
  local rec = storage.engineers[id]
  local index = rec and asker_index(rec)
  if not index then return {} end
  local e = rec.entity
  local since = (storage.request_since or {})[id] or 0
  local out = {}
  for _, p in ipairs((storage.pings or {})[id] or {}) do
    if p.tick > since and p.index == index and still_ok(rec, e, p) then
      out[#out + 1] = {x = p.x, y = p.y, surface = p.surface, tick = p.tick, by = p.by, index = p.index}
    end
  end
  for _, p in ipairs((storage.request_points or {})[id] or {}) do
    if p.index == index then out[#out + 1] = p end
  end
  table.sort(out, function(a, b) return a.tick > b.tick end)
  return out
end

-- How far a ping may lie from what it names: with no margin it must be on the thing (its selection box). A vehicle is
-- pointed at loosely (it moves), and a spot on the ground or a belt hardly at all.
M.VEHICLE_MARGIN, M.POINT_MARGIN = 8, 0.6

-- Whether a point of the current request names `thing` (an entity, or with a `margin` anything with a surface and a
-- position): the one rule for "this ping means that".
function M.names(rec, thing, margin)
  local box = not margin and thing.selection_box
  for _, p in ipairs(M.current(rec.id)) do
    if p.surface == thing.surface.name then
      if margin then
        if util.distance(p, thing.position) <= margin then return true end
      elseif p.x >= box.left_top.x and p.x <= box.right_bottom.x and p.y >= box.left_top.y and p.y <= box.right_bottom.y then
        return true
      end
    end
  end
  return false
end

-- The point the request means when `at` is only where its chests are: `at` lies by a point of the current request with chests of the force's
-- (the things are to be taken there), and one other point of it, away from that one, has neither chests nor an enemy base.
-- nil when nothing tells them apart.
local BY_POINT, APART = 8, 20
function M.other_point(rec, at)
  local e = rec.entity
  local by_chests, other, others = false, nil, 0
  for _, p in ipairs(M.current(rec.id)) do
    if p.surface == e.surface.name then
      local d = (p.x - at.x) ^ 2 + (p.y - at.y) ^ 2
      local chests = M.chests_at and #M.chests_at(e.surface, e.force, {x = p.x, y = p.y}) or 0
      if d <= BY_POINT ^ 2 and chests > 0 then by_chests = true
      elseif d > APART ^ 2 and chests == 0 and not enemies.any_near(e.surface, e.force, {x = p.x, y = p.y}, enemies.NEST_CLEARANCE, enemies.BASE_TYPES) then
        if not (other and (other.x - p.x) ^ 2 + (other.y - p.y) ^ 2 <= BY_POINT ^ 2) then others = others + 1 end
        other = {x = p.x, y = p.y}
      end
    end
  end
  return by_chests and others == 1 and other or nil
end

-- The pings of whoever is ASKING (the owner, or the guest whose message it is answering: util.asking) of the last RECALL ticks, newest first, whether
-- or not they belong to the current request: "that chest" said later still means the one they pointed at. Never a third player's, none when the one
-- who asked can no longer be told ("lapsed"), and only ones still valid (M.still_ok).
local RECALL = 5 * 60 * 60
function M.recalled(rec)
  local out = {}
  local e = rec.entity
  local index = asker_index(rec)
  if not index then return out end
  for _, p in ipairs((storage.pings or {})[rec.id] or {}) do
    if p.index == index and game.tick - p.tick <= RECALL and still_ok(rec, e, p) then
      out[#out + 1] = {x = p.x, y = p.y, surface = p.surface, tick = p.tick, by = p.by, index = p.index}
    end
  end
  table.sort(out, function(a, b) return a.tick > b.tick end)
  return out
end

-- Where "there" is on the engineer's surface, newest first: the current request's own points; with none, the asker's
-- recent ones, and then `older` is true. A tool that destroys or takes acts only on the request's own: with `older` it
-- says so and where (M.older_text) instead of working somewhere nobody pointed at.
function M.pointed(rec)
  local surface = rec.entity.surface.name
  local function here(list)
    local out = {}
    for _, p in ipairs(list) do if p.surface == surface then out[#out + 1] = p end end
    return out
  end
  local own = here(M.current(rec.id))
  if #own > 0 then return own, false end
  local recent = here(M.recalled(rec))
  return recent, #recent > 0
end

-- An earlier ping, in words: where and how long ago.
function M.older_text(p)
  return "the ping at " .. at(p.x, p.y) .. ", " .. math.floor((game.tick - p.tick) / 60) .. " s ago"
end

-- A player forgotten: their pings go, and the pings kept for their engineers (control.lua's on_player_removed).
function M.player_removed(index)
  for id, list in pairs(storage.pings or {}) do
    for i = #list, 1, -1 do if list[i].index == index then table.remove(list, i) end end
    local rec = storage.engineers[id]
    if rec and rec.owner == index then storage.pings[id] = nil end
  end
end

-- An engineer removed: its lasting map tags come off the map and its records go.
function M.release(rec)
  for _, t in ipairs((storage.own_tags or {})[rec.id] or {}) do if t.valid then t.destroy() end end
  for _, key in ipairs({"own_tags", "mark_ticks"}) do
    if storage[key] then storage[key][rec.id] = nil end
  end
end

return M
