-- test cold: what site.stays_warm and util.can_build say about a building against what the engine does to it (entity.frozen).
-- @MODE@ is "make" (build every probe) or "read" (compare after the engine had its seconds).
local MODE = "@MODE@"
local rec = storage.engineers[0]
local e = rec.entity
local s = game.surfaces[@SURFACE@]
local f = e.force
local SI, U = mod('site'), mod('util')
local function proto_ok(n) return prototypes.entity[n] end

local function size(n) local p = prototypes.entity[n] return math.max(p.tile_width or 1, p.tile_height or 1) end

if MODE == "make" then
  local freezing = prototypes.utility_constants.freezing_temperature
  -- Every kind of heat source the planet's mods give: a probe each (vanilla names; a mod's own are added by the caller).
  local SOURCES = {@SOURCES@}
  local THINGS = {@THINGS@}
  local probes = {}
  -- A flat patch of the land the engineer stands on, cleared (an island of Aquilo is small), the probes on a grid of it.
  local origin = {x = math.floor(e.position.x) + 0.5, y = math.floor(e.position.y) + 0.5}
  local ground = s.get_tile(e.position).name
  local tiles = {}
  for x = origin.x - 100, origin.x + 105 do for y = origin.y - 56, origin.y + 72 do tiles[#tiles + 1] = {name = ground, position = {x, y}} end end
  s.set_tiles(tiles, true)
  for _, x in ipairs(s.find_entities_filtered{area = {{origin.x - 100, origin.y - 56}, {origin.x + 105, origin.y + 72}}}) do
    if x.type ~= "character" then x.destroy() end
  end
  local cells = {}
  for i = 0, 8 do for j = 0, 7 do cells[#cells + 1] = {x = origin.x - 80 + 20 * i, y = origin.y - 48 + 16 * j} end end
  local nextcell = 0
  local function spot(name)
    nextcell = nextcell + 1
    local c = cells[nextcell]
    if c then return s.find_non_colliding_position(name, c, 4, 1, true) end
  end
  local function make_source(src, around, half)
    -- src = {name, temp, off = "adjacent" | "corner" | "far" | "inside"}
    local d = half + size(src.name) / 2
    local at = ({adjacent = {x = around.x + d, y = around.y}, corner = {x = around.x + d, y = around.y + d}, far = {x = around.x + d + 8, y = around.y}})[src.off]
    local pos = at
    local ent = s.create_entity{name = src.name, position = pos, force = f, raise_built = false}
    if not ent then return nil, "can't place " .. src.name end
    local why
    if src.temp then
      local ok, err = pcall(function() ent.temperature = src.temp end)
      if not ok then why = "temperature not settable: " .. tostring(err):sub(1, 80) end
    end
    return ent, why
  end
  local function add(thing, label, src)
    if not prototypes.entity[thing] or (src and not prototypes.entity[src.name]) then return end
    local q = spot(thing)
    if not q then probes[#probes + 1] = {thing = thing, label = label, err = "no spot"} return end
    local ent = s.create_entity{name = thing, position = q, force = f, direction = defines.direction.north, raise_built = false}
    if not ent then probes[#probes + 1] = {thing = thing, label = label, err = "can't place"} return end
    local rec_p = {thing = thing, label = label, unit = ent.unit_number, x = ent.position.x, y = ent.position.y,
      heating = prototypes.entity[thing].heating_energy, kind = U.energy_kind(prototypes.entity[thing]),
      needs = SI.needs_heat(s, prototypes.entity[thing])}
    if src then
      local half = size(thing) / 2
      local se, why = make_source(src, ent.position, half)
      if se then
        rec_p.source = src.name .. "@" .. src.off .. (src.temp and (" " .. src.temp .. "C") or "")
        rec_p.source_unit = se.unit_number
        rec_p.source_temp = se.temperature
        rec_p.radius = prototypes.entity[src.name].heating_radius
        rec_p.note = why
      else
        rec_p.err = why
      end
    else
      rec_p.source = "-"
    end
    probes[#probes + 1] = rec_p
  end
  for _, thing in ipairs(THINGS) do
    add(thing, "far", nil)
    add(thing, "pipe500-adjacent", {name = "heat-pipe", temp = 500, off = "adjacent"})
    add(thing, "pipe500-corner", {name = "heat-pipe", temp = 500, off = "corner"})
    add(thing, "pipe-cooled-adjacent", {name = "heat-pipe", temp = math.max(freezing - 5, 15), off = "adjacent"})
    add(thing, "pipe500-far", {name = "heat-pipe", temp = 500, off = "far"})
  end
  -- The planet's mods' own things that need heat (made by a mod that isn't the base game or Space Age): a probe each, far and by a hot pipe.
  local listed = {}
  for _, t in ipairs(THINGS) do listed[t] = true end
  local own, checked = {}, 0
  for _, item in pairs(prototypes.item) do
    local ent = item.place_result
    if ent and not listed[ent.name] and (ent.heating_energy or 0) > 0 and not item.hidden and size(ent.name) <= 5 then
      checked = (checked or 0) + 1
      local ok, h = pcall(prototypes.get_history, ent.type, ent.name)
      if ok and h and h.created ~= "base" and h.created ~= "space-age" and h.created ~= "core" then listed[ent.name] = true own[#own + 1] = ent.name end
    end
  end
  table.sort(own)
  for i = 1, math.min(#own, 10) do
    add(own[i], "far", nil)
    add(own[i], "pipe500-adjacent", {name = "heat-pipe", temp = 500, off = "adjacent"})
  end
  -- The other heat sources, against one machine each.
  for _, src in ipairs(SOURCES) do
    add(@SOURCE_THING@, src.name, {name = src.name, temp = src.temp, off = "adjacent"})
  end
  storage.cold_probe = probes
  rcon.print(helpers.table_to_json({count = #probes, freezing = freezing, tick = game.tick, own = own, candidates = checked}))
else
  local out = {}
  for _, p in ipairs(storage.cold_probe or {}) do
    local row = {thing = p.thing, label = p.label, heating = p.heating, kind = p.kind, source = p.source, err = p.err, radius = p.radius, note = p.note}
    if p.unit and not p.err then
      local ent = s.find_entities_filtered{name = p.thing, position = {p.x, p.y}, radius = 0.5}[1]
      if ent then
        row.frozen = ent.frozen
        row.status = tostring(ent.status)
        row.ours = SI.stays_warm(s, p.thing, ent.position, 0) and true or false
        ent.destroy()
        row.build = U.can_build(s, f, p.thing, {x = p.x, y = p.y}, 0) and true or false
      else row.gone = true end
      local src = p.source_unit and s.find_entities_filtered{position = {p.x, p.y}, radius = 12, name = (p.source or ""):match("^[^@]+")}
      if src then for _, x in ipairs(src) do if x.unit_number == p.source_unit then row.source_temp = x.temperature end end end
    end
    out[#out + 1] = row
  end
  rcon.print(helpers.table_to_json(out))
end
