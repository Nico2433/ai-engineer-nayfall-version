-- One check of a call's arguments against the schema the model was shown (catalog.lua), before its handler runs: a
-- missing or wrong-typed argument is named (never a Lua error), numbers and lengths are held to the schema's and what the
-- schema doesn't list is dropped, so a call can't set what the mod's own calls between modules carry.
local catalog = require("scripts.net.catalog")
local copies = require("scripts.core.copy")
local names = require("scripts.core.names")
local sorted = require("scripts.core.sorted")
local util = require("scripts.core.util")
local M = {}

local schemas = {}
for _, def in ipairs(catalog.list) do schemas[def.name] = def.input_schema end

local TAKES = {string = "a text", number = "a number", integer = "a number", boolean = "true or false",
  object = "an object", array = "a list"}
-- Required in the schema, but the handler has its own default.
local DEFAULTED = {remind_me = {seconds = true}}
-- A number outside its bounds is brought to the nearest one and said so. These are refused instead: another value would do
-- another thing (which entry, which way) or take what wasn't asked for. So are places (a bound below 0) and, but for the
-- ones in NEAREST, nothing or less where something is asked for.
local REFUSED = {take = {count = true}, deconstruct = {radius = true}, blueprint = {pick = true, direction = true},
  place = {direction = true}, queue = {id = true}, memory = {id = true}}
local NEAREST = {observe = {radius = true}, find = {limit = true}, remind_me = {seconds = true}, build_ghosts = {radius = true},
  memory = {radius = true}, clear = {radius = true}, fortify = {radius = true, turrets = true, layers = true},
  defense = {count = true}, cheat_items = {count = true}}
-- A text too long is cut, but not these: cut code or a cut name is something else.
local CUT = {title = true, note = true, text = true, name = true}

local function takes(field)
  return field.enum and ("one of " .. table.concat(field.enum, ", ")) or TAKES[field.type]
end

local function came(value)
  local kind = type(value)
  if kind == "string" then return "the text \"" .. names.cut(value, 40) .. "\"" end
  if kind == "table" then return "a list or object" end
  return kind == "nil" and "nothing" or tostring(value)
end

-- `value` as the field's type, or nil: a number in a string is a number, "true" and "false" are booleans, and a
-- direction may be named (geometry.direction_arg).
local function read(value, field, key)
  local wanted, kind = field.type, type(value)
  if wanted == "number" or wanted == "integer" then
    if kind == "string" then
      if key == "direction" and defines.direction[value] then return value end
      value = tonumber(value)
    end
    if type(value) == "number" and value == value and value > -math.huge and value < math.huge then return value end
  elseif wanted == "boolean" then
    if kind == "boolean" then return value end
    if value == "true" then return true end
    if value == "false" then return false end
  elseif wanted == "string" then
    if kind == "string" then return value end
  elseif kind == "table" then
    return value
  end
end

local function range(field)
  if field.minimum and field.maximum then return field.minimum .. " to " .. field.maximum end
  return field.minimum and ("at least " .. field.minimum) or ("at most " .. field.maximum)
end

-- What the schema lets a field be, in words.
local function allowed(field)
  if field.type == "array" then return (field.minItems or 0) .. " to " .. field.maxItems .. " entries" end
  if field.maxLength then return "at most " .. field.maxLength .. " letters" end
  return range(field) .. (field.type == "integer" and ", a whole number" or "")
end

-- `value` (already of the field's type) held to the schema's bounds: what to use, and a word on the change. Refused
-- through `fail` when it can't be.
local function bounded(tool, key, field, value, fail, notes)
  local got = value
  if type(value) == "number" then
    local whole = field.type == "integer"
    if whole then got = math.floor(value) end
    local low, high = field.minimum and got < field.minimum, field.maximum and got > field.maximum
    local strict = (REFUSED[tool] and REFUSED[tool][key]) or (field.minimum and field.minimum < 0)
      or (low and value <= 0 and field.minimum > 0 and not (NEAREST[tool] and NEAREST[tool][key]))
    if (low or high) then
      if strict then fail() end
      got = low and field.minimum or field.maximum
    elseif got ~= value and strict then
      fail()
    end
    if got ~= value then
      local why = (field.minimum or field.maximum) and range(field) or nil
      if whole then why = why and (why .. ", a whole number") or "a whole number" end
      notes[#notes + 1] = key .. " " .. value .. " is taken as " .. got .. " (" .. why .. ")"
    end
  elseif type(value) == "string" then
    if field.maxLength and #value > field.maxLength then
      if not CUT[key] then fail() end
      got = names.cut(value, field.maxLength)
      notes[#notes + 1] = key .. " cut to " .. field.maxLength
    end
  elseif field.type == "array" then
    if (field.minItems and #value < field.minItems) or (field.maxItems and #value > field.maxItems) then fail() end
  end
  return got
end

-- `args` checked against `schema`: the same table, or a copy where a value had to be read, bounded or dropped. `keep`: a
-- key that may stand beside the schema's (a step's `action`).
local function check(tool, schema, args, where, notes, keep)
  local out = args
  local function copy()
    if out == args then out = copies.shallow(args) end
  end
  local function set(key, value)
    if value == args[key] then return end
    copy()
    out[key] = value
  end
  local required = {}
  for _, key in ipairs(schema.required or {}) do
    required[key] = true
    if args[key] == nil and not (DEFAULTED[tool] and DEFAULTED[tool][key]) then
      util.fail(where .. tool .. " needs `" .. key .. "`: " .. takes(schema.properties[key]))
    end
  end
  if schema.additionalProperties == false then
    -- (pairs: what is dropped doesn't depend on the order.)
    for key in pairs(args) do
      if not schema.properties[key] and key ~= keep then copy() out[key] = nil end
    end
  end
  -- (catalog's order doesn't survive a table: sorted, so the same call always names the same argument.)
  for _, key in ipairs(sorted.keys(schema.properties)) do
    local value, field = args[key], schema.properties[key]
    if value ~= nil then
      local got = read(value, field, key)
      local listed = got ~= nil and not field.enum
      for _, option in ipairs(got ~= nil and field.enum or {}) do
        if got == option then listed = true end
      end
      if not listed then
        util.fail(where .. tool .. ": `" .. key .. "` takes " .. takes(field) .. ", got " .. came(value))
      end
      if field.properties then got = check(tool .. "." .. key, field, got, where, notes) end
      -- (An empty text where one is needed: the handlers fail on it; an optional one is as if not said.)
      if got == "" and field.minLength then
        if not required[key] then got = nil end
      else
        got = bounded(tool, key, field, got, function()
          util.fail(where .. tool .. ": `" .. key .. "` is " .. allowed(field) .. ", got " .. came(value))
        end, notes)
      end
      set(key, got)
    end
  end
  return out
end

-- The arguments of tool `name` as its handler takes them; what was changed to fit is added to `notes`. The calls inside one
-- are checked too: each step of `steps` against its action, and what `queue` adds against its tool (refused now rather than
-- when its turn comes). A step or a queued tool that isn't one is left to the handler's own message.
function M.check(name, args, where, notes)
  notes = notes or {}
  local out = check(name, schemas[name], args, where or "", notes)
  if name == "steps" and type(out.steps) == "table" then
    local steps
    for i, step in ipairs(out.steps) do
      for _, action in ipairs(catalog.STEP_ACTIONS) do
        if type(step) == "table" and step.action == action then
          local checked = check(action, schemas[action], step, "Step " .. i .. ": ", notes, "action")
          if checked ~= step then
            steps = steps or {table.unpack(out.steps)}
            steps[i] = checked
          end
        end
      end
    end
    if steps then
      out = copies.shallow(out)
      out.steps = steps
    end
  elseif name == "queue" and catalog.QUEUEABLE[out.tool] and (out.action == nil or out.action == "add") then
    local queued = out.args or {}
    local checked = M.check(out.tool, queued, "args for " .. out.tool .. ": ", notes)
    if checked ~= queued then
      out = copies.shallow(out)
      out.args = checked
    end
  end
  return out
end

return M
