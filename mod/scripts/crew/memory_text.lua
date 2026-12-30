-- The [Memory] index the model reads every turn (a part of memory.lua): a short line each, the standing orders in full, what is on another planet apart.
local words = require("scripts.words.init")
local geometry = require("scripts.core.geometry")
local at = geometry.short_text
local M = {}

-- Whether a vehicle has something to run on.
local function fuel_state(v)
  local fuel = v.get_fuel_inventory()
  if not fuel then return "ready" end
  local burner = v.burner
  return (fuel.is_empty() and not (burner and burner.remaining_burning_fuel > 0)) and "no fuel" or "fuel ok"
end

-- The index the model reads every turn, or nil with nothing to remember: a short line each (the details come from
-- `memory get`), the owner's orders in full. Over the cap the oldest notes go first, then lines from the end, and it
-- says how many were left out.
function M.render(m, rec, hooks)
  local ROLE_ORDER, MAX_BLOCK, followed, ship_text = hooks.role_order, hooks.max_block, hooks.followed, hooks.ship_text
  local orders, chests, vehicles, places, notes = {}, {}, {}, {}, {}
  -- (What is on another planet is told apart, after what is here: the engineer can't use it from where it stands.)
  local here = rec and rec.entity and rec.entity.valid and rec.entity.surface.name or nil
  local elsewhere = {}
  -- (The owner's orders first, then each guest's: "by Bob: ..."; a guest no longer allowed to talk to it is left out until they are again.)
  local guest_orders = {}
  for _, e in ipairs(m.entries) do
    if e.kind == "order" then
      local line = "- #" .. e.id .. " " .. (e.by and ("by " .. e.by .. ": ") or "") .. e.text .. (e.pending and
        (" (replacing " .. (e.pending.label or e.pending.name) .. (e.pending.missing and (": " .. words.say(e.pending.missing)) or "") .. ")") or "")
      if not e.by then orders[#orders + 1] = line elseif followed(rec, e) then guest_orders[#guest_orders + 1] = line end
    elseif not e.by or followed(rec, e) then
      notes[#notes + 1] = "- #" .. e.id .. " " .. (e.by and ("by " .. e.by .. ": ") or "") .. e.text
    end
  end
  local guests = #guest_orders > 0
  for _, line in ipairs(guest_orders) do orders[#orders + 1] = line end
  -- (One line a role: several chests of one role are the normal case, so they are listed together: "- kit chests: (1,2), (3,4) 'spare'".)
  for _, role in ipairs(ROLE_ORDER) do
    local list = {}
    for _, c in ipairs(m.chests) do
      if c.role == role then
        local surface = c.entity.valid and c.entity.surface.name
        if here and surface and surface ~= here then
          elsewhere[#elsewhere + 1] = "- " .. role .. " chest " .. at(c) .. (c.name and (" '" .. c.name .. "'") or "") .. " on " .. surface
        else
          list[#list + 1] = at(c) .. (c.name and (" '" .. c.name .. "'") or "")
        end
      end
    end
    if #list > 0 then chests[#chests + 1] = "- " .. role .. " chest" .. (#list > 1 and "s" or "") .. ": " .. table.concat(list, ", ") end
  end
  for _, v in ipairs(m.vehicles) do
    local surface = v.entity.valid and v.entity.surface.name
    if here and surface and surface ~= here then
      elsewhere[#elsewhere + 1] = "- " .. (v.label or "last driven") .. ": " .. v.entity_name .. " on " .. surface
    else
      vehicles[#vehicles + 1] = "- " .. (v.label or "last driven") .. ": " .. v.entity_name .. " (" .. fuel_state(v.entity) .. ")"
    end
  end
  if #m.places > 0 then
    local names = {}
    for _, p in ipairs(m.places) do
      if here and p.surface ~= here then
        elsewhere[#elsewhere + 1] = "- place " .. p.name .. " on " .. tostring(p.surface)
      else
        names[#names + 1] = p.name .. (p.no and " (not to take from)" or "") .. (p.gone and " (gone: ask your owner)" or "")
      end
    end
    if #names > 0 then places[1] = "- places: " .. table.concat(names, ", ") end
  end
  -- The ship it travels on (phase 2 of travel): where it is now.
  if m.ship and ship_text and rec then vehicles[#vehicles + 1] = "- ship: " .. ship_text(rec, m.ship) end
  local left = 0
  local function build()
    local lines = {}
    for _, section in ipairs({{guests and "Standing orders (follow them; the owner's win if two contradict):" or "Standing orders (follow them):", orders}, {"Yours (details: memory get <name>):", chests, vehicles, places},
        {"On another planet or platform (not reachable from here):", elsewhere}, {"Your notes:", notes}}) do
      local head = false
      for k = 2, #section do
        for _, line in ipairs(section[k]) do
          if not head then lines[#lines + 1], head = section[1], true end
          lines[#lines + 1] = line
        end
      end
    end
    local size = 0
    for _, line in ipairs(lines) do size = size + #line + 1 end
    return lines, size
  end
  local lines, size = build()
  while size > MAX_BLOCK and #notes > 0 do
    table.remove(notes, 1)
    left = left + 1
    lines, size = build()
  end
  while size > MAX_BLOCK do
    size = size - #table.remove(lines) - 1
    left = left + 1
  end
  if left > 0 then lines[#lines + 1] = "(" .. left .. " left out: memory action list)" end
  if #lines == 0 then return nil end
  return table.concat(lines, "\n")
end


return M
