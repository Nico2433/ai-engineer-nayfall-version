-- Where the engineer's blueprints come from, read only (nothing here writes or deletes a record, takes an item out of a chest or
-- changes a blueprint): the items it holds (what it was given or picked up included), the items in the chests it may use
-- (`jobs.allowed_chests`), the game's shared library (`game.blueprints`, the "game blueprints" tab) and the libraries of its owner
-- and of the players allowed to use it (`util.may_use`; the owner's decision: no other player's). Books are walked into, item or
-- record, to the blueprints inside. The tool `blueprint` (tools_blueprint.lua) lists and picks from this; blueprint_place.lua
-- places what was picked.
--
-- An entry: {ref = LuaItemStack | LuaRecord, kind = "blueprint" | "blueprint-book" | "deconstruction-planner" | "upgrade-planner",
-- name = its label or "(unnamed)", from = where it is, path = the books it is in, preview = a record the game hasn't loaded,
-- n = its number in the whole listing (what `pick` means)}.
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local jobs = require("scripts.job.jobs")

local M = {}

local BOOK_DEPTH, WALK_MAX = 5, 400 -- books inside books, and entries read from one listing

-- Kinds the engineer can't build from (planners); a polite refusal says so.
M.PLANNERS = {["deconstruction-planner"] = true, ["upgrade-planner"] = true}

-- What `ref` is: its kind, or nil for a stack that is none of these.
local function kind_of(ref)
  if ref.object_name == "LuaRecord" then return ref.type end
  if ref.is_blueprint then return "blueprint" end
  if ref.is_blueprint_book then return "blueprint-book" end
  if ref.is_deconstruction_item then return "deconstruction-planner" end
  if ref.is_upgrade_item then return "upgrade-planner" end
end

local function entry_of(ref, from, path)
  local kind = kind_of(ref)
  if not kind then return nil end
  local label = ref.label
  return {ref = ref, kind = kind, name = (label and label ~= "") and label or "(unnamed)", from = from, path = path,
    preview = ref.object_name == "LuaRecord" and ref.is_preview or nil}
end

-- The things inside a book: its stacks (an item) or records, in order; nil and "preview" for a record the game hasn't loaded.
local function inside(ref)
  local out = {}
  if ref.object_name == "LuaRecord" then
    if ref.is_preview then return nil, "preview" end
    local contents = ref.contents or {}
    for _, i in ipairs(sorted.keys(contents)) do out[#out + 1] = contents[i] end
  else
    local inv = ref.get_inventory(defines.inventory.item_main)
    for i = 1, inv and #inv or 0 do if inv[i].valid_for_read then out[#out + 1] = inv[i] end end
  end
  return out
end

-- Every entry of one top-level thing, books walked into (depth first), appended to `list`.
local function walk(ref, from, path, list, depth)
  if #list >= WALK_MAX then return end
  local entry = entry_of(ref, from, path)
  if not entry then return end
  list[#list + 1] = entry
  if entry.kind == "blueprint-book" and not entry.preview and depth < BOOK_DEPTH then
    local children = inside(ref)
    local below = {}
    for _, p in ipairs(path) do below[#below + 1] = p end
    below[#below + 1] = entry.name
    for _, child in ipairs(children or {}) do walk(child, from, below, list, depth + 1) end
  end
end

-- The blueprint-ish stacks of an inventory, in slot order.
local function stacks(inv, from, list)
  for i = 1, inv and #inv or 0 do
    local s = inv[i]
    if s.valid_for_read then walk(s, from, {}, list, 1) end
  end
end

-- The libraries the engineer may read: the game's shared one, then those of its owner and of each player allowed to use it, by player
-- index. `players` (default every player of the save, connected or not). Returns the list {from, records} and how many other
-- players' libraries were left out.
function M.libraries(rec, players)
  local out = {{from = "the game's shared library", records = game.blueprints}}
  local left_out = 0
  local all = players
  if not all then
    all = {}
    for _, p in pairs(game.players) do all[#all + 1] = p end
    table.sort(all, function(a, b) return a.index < b.index end)
  end
  for _, p in ipairs(all) do
    if p.index == rec.owner or util.may_use(rec, p) then
      out[#out + 1] = {from = (p.index == rec.owner and "your owner's" or (p.name .. "'s")) .. " library", records = p.blueprints}
    else
      left_out = left_out + 1
    end
  end
  return out, left_out
end

-- The chests it may use (jobs.allowed_chests: those in its memory, a pinged place), nearest first, with the blueprint-ish stacks of
-- each: read where they lie, never taken.
local function chest_inventories(rec)
  local out = {}
  for _, c in ipairs(jobs.allowed_chests(rec)) do
    local inv = c.get_inventory(defines.inventory.chest)
    if inv then out[#out + 1] = {chest = c, inv = inv} end
  end
  return out
end

-- Everything the engineer can build from or has been asked about, numbered `n` in the order held, chests, shelves. Returns the list,
-- how many libraries were left out, and whether the list was cut at WALK_MAX.
function M.entries(rec, players)
  local list = {}
  stacks(rec.entity.get_main_inventory(), "held", list)
  for _, c in ipairs(chest_inventories(rec)) do
    stacks(c.inv, "in the chest at " .. geometry.short_text(c.chest.position), list)
  end
  local libraries, left_out = M.libraries(rec, players)
  for _, lib in ipairs(libraries) do
    local records = lib.records or {}
    for _, i in ipairs(sorted.keys(records)) do walk(records[i], lib.from, {}, list, 1) end
  end
  for i, entry in ipairs(list) do entry.n = i end
  return list, left_out, #list >= WALK_MAX
end

-- The words a name is matched on: lowercase, spaces and underscores read alike.
local function plain(s) return (tostring(s):lower():gsub("[%s_%-]+", " "):gsub("^%s+", ""):gsub("%s+$", "")) end

-- The entries inside `book` (every depth), which follow it in the list.
local function within(entries, book)
  local out, depth = {}, #book.path + 1
  for i = book.n + 1, #entries do
    if #entries[i].path < depth then break end
    out[#out + 1] = entries[i]
  end
  return out
end

-- The entries `name` means among `entries`: the ones named exactly, else the ones whose name or a book's name holds the words. `pick` is
-- an entry's number n. A book means the blueprints inside it (a preview book stays itself: it can't be read). Planners are kept, to
-- be refused politely.
local function match(entries, name, pick)
  local found = {}
  if pick then
    for _, e in ipairs(entries) do if e.n == pick then found[1] = e end end
  else
    local want = plain(name or "")
    if want == "" then return {} end
    local exact, partial = {}, {}
    for _, e in ipairs(entries) do
      local label, whole = plain(e.name), plain(table.concat(e.path, " ") .. " " .. e.name)
      if label == want then exact[#exact + 1] = e
      elseif whole:find(want, 1, true) then partial[#partial + 1] = e end
    end
    found = #exact > 0 and exact or partial
  end
  local out, seen = {}, {}
  for _, e in ipairs(found) do
    local list = (e.kind == "blueprint-book" and not e.preview) and within(entries, e) or {e}
    for _, c in ipairs(list) do
      if c.kind ~= "blueprint-book" or c.preview then
        if not seen[c.n] then seen[c.n] = true out[#out + 1] = c end
      end
    end
  end
  return out
end

local function line(e)
  return e.n .. ") '" .. e.name .. "' (" .. e.from .. (#e.path > 0 and (", in " .. table.concat(e.path, " / ")) or "") .. ")"
end

-- The blueprint to build for the tool's `name` / `pick`, or no argument: the one held, else the only one there is. Fails saying why not:
-- none found, a planner, a preview, an empty one, or several (the candidates, numbered: call again with `pick`).
function M.choose(rec, entries, args)
  local found
  if args.name ~= nil or args.pick ~= nil then
    found = match(entries, args.name, args.pick)
    if #found == 0 then
      util.fail("No blueprint " .. (args.pick and ("number " .. args.pick) or ("named '" .. tostring(args.name) .. "'")) ..
        " among those you hold, in the chests you may use and in the libraries you may read. Call blueprint (action list) to see what there is")
    end
  else
    local held, all = {}, {}
    for _, e in ipairs(entries) do
      if e.kind == "blueprint" or M.PLANNERS[e.kind] then
        all[#all + 1] = e
        if e.from == "held" then held[#held + 1] = e end
      end
    end
    found = #held > 0 and held or all
    if #found == 0 then util.fail("You hold no blueprint, none is in the chests you may use, and none in the libraries you may read") end
  end
  local ok, planner, preview, empty = {}, nil, nil, nil
  for _, e in ipairs(found) do
    if M.PLANNERS[e.kind] then planner = planner or e
    elseif e.preview then preview = preview or e
    elseif e.kind == "blueprint" and not e.ref.is_blueprint_setup() then empty = empty or e
    elseif e.kind == "blueprint" then ok[#ok + 1] = e end
  end
  if #ok == 1 then return ok[1] end
  if #ok > 1 then
    local parts = {}
    for i = 1, math.min(#ok, 8) do parts[i] = line(ok[i]) end
    util.fail((args.name and ("'" .. args.name .. "' matches ") or "There are ") .. #ok .. " blueprints: " .. table.concat(parts, "; ") ..
      (#ok > 8 and ("; and " .. (#ok - 8) .. " more") or "") .. ". Call again with pick set to the number of the one you mean (or a fuller name)")
  end
  if planner then
    util.fail("'" .. planner.name .. "' is " .. (planner.kind == "upgrade-planner" and "an upgrade" or "a deconstruction") ..
      " planner: I only build from blueprints, I don't apply planners. Ask your owner to mark that area themselves")
  end
  if preview then
    util.fail("'" .. preview.name .. "' is only a preview in the library (the game hasn't loaded its contents), so there is nothing to build from. " ..
      "Ask your owner to put the blueprint in a chest you may use or hand it to you")
  end
  if empty then util.fail("'" .. empty.name .. "' is an empty blueprint: nothing to build") end
  util.fail("No blueprint to build there: the book holds none")
end

-- What an entry holds, for the list and for the bill: entities, tiles, the cost, the size in tiles (its footprint under the entities'
-- collision boxes). nil fields for a preview or an empty blueprint.
function M.info(entry)
  local ref = entry.ref
  local info = {}
  if entry.preview then info.preview = true return info end
  if entry.kind ~= "blueprint" then return info end
  if not ref.is_blueprint_setup() then info.empty = true return info end
  local entities, tiles = ref.get_blueprint_entities() or {}, ref.get_blueprint_tiles() or {}
  info.entities, info.tiles = #entities, #tiles
  local box
  local function grow(l, t, r, b)
    box = box and {math.min(box[1], l), math.min(box[2], t), math.max(box[3], r), math.max(box[4], b)} or {l, t, r, b}
  end
  for _, en in ipairs(entities) do
    local proto = prototypes.entity[en.name]
    if proto then
      local f = geometry.footprint(proto, en.position, ((en.direction or 0) / 4) % 4)
      grow(f.left_top.x, f.left_top.y, f.right_bottom.x, f.right_bottom.y)
    end
  end
  for _, t in ipairs(tiles) do grow(t.position.x - 0.5, t.position.y - 0.5, t.position.x + 0.5, t.position.y + 0.5) end
  if box then info.width, info.height = math.ceil(box[3] - box[1] - 0.1), math.ceil(box[4] - box[2] - 0.1) end
  info.cost = ref.cost_to_build
  return info
end

-- The bill as "transport-belt 7, stone-furnace 1" (the first `limit` by count, then "and N more").
function M.cost_text(cost, limit)
  local list = {}
  for _, c in ipairs(cost or {}) do list[#list + 1] = {name = c.name .. ((c.quality or "normal") ~= "normal" and (" (" .. c.quality .. ")") or ""), count = c.count} end
  table.sort(list, function(a, b)
    if a.count ~= b.count then return a.count > b.count end
    return a.name < b.name
  end)
  local parts = {}
  for i = 1, math.min(#list, limit or 4) do parts[i] = list[i].name .. " " .. list[i].count end
  if #list > #parts then parts[#parts + 1] = "and " .. (#list - #parts) .. " more" end
  return table.concat(parts, ", ")
end

-- One row of the list the tool answers: n (what `pick` takes), name, kind, from (and the books it is in), size, contents.
function M.row(entry)
  local row = {n = entry.n, name = entry.name, kind = entry.kind, from = entry.from,
    ["in"] = #entry.path > 0 and table.concat(entry.path, " / ") or nil}
  if M.PLANNERS[entry.kind] then
    row.note = "a planner: I can't build from it"
    return row
  end
  if entry.preview then
    row.note = "only a preview (the game hasn't loaded it); open the library or ask the owner to place it in a chest"
    return row
  end
  if entry.kind == "blueprint-book" then
    local children = inside(entry.ref)
    row.entries = #children
    return row
  end
  local info = M.info(entry)
  if info.empty then row.note = "empty" return row end
  row.entities, row.tiles = info.entities, info.tiles > 0 and info.tiles or nil
  row.size = info.width and (info.width .. "x" .. info.height) or nil
  row.contents = M.cost_text(info.cost)
  return row
end

M.inside = inside

return M
