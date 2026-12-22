-- One check of a call's arguments against the schema the model was shown (catalog.lua), before its handler runs: a
-- missing or wrong-typed argument is named, never a Lua error. Ranges and unknown arguments stay the handlers' business.
local catalog = require("scripts.net.catalog")
local copies = require("scripts.core.copy")
local util = require("scripts.core.util")
local M = {}

local schemas = {}
for _, def in ipairs(catalog.list) do schemas[def.name] = def.input_schema end

local TAKES = {string = "a text", number = "a number", integer = "a number", boolean = "true or false",
  object = "an object", array = "a list"}
-- Required in the schema, but the handler has its own default.
local DEFAULTED = {remind_me = {seconds = true}}

local function takes(field)
  return field.enum and ("one of " .. table.concat(field.enum, ", ")) or TAKES[field.type]
end

local function came(value)
  local kind = type(value)
  if kind == "string" then return "the text \"" .. value:sub(1, 40) .. "\"" end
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

-- `args` checked against `schema`: the same table, or a copy where a value had to be read as its type.
local function check(tool, schema, args, where)
  local out = args
  local function set(key, value)
    if value == args[key] then return end
    if out == args then out = copies.shallow(args) end
    out[key] = value
  end
  for _, key in ipairs(schema.required or {}) do
    if args[key] == nil and not (DEFAULTED[tool] and DEFAULTED[tool][key]) then
      util.fail(where .. tool .. " needs `" .. key .. "`: " .. takes(schema.properties[key]))
    end
  end
  -- (catalog's order doesn't survive a table: sorted, so the same call always names the same argument.)
  local keys = {}
  for key in pairs(schema.properties) do keys[#keys + 1] = key end
  table.sort(keys)
  for _, key in ipairs(keys) do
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
      if field.properties then got = check(tool .. "." .. key, field, got, where) end
      set(key, got)
    end
  end
  return out
end

-- The arguments of tool `name` as its handler takes them. The calls inside one are checked too: each step of
-- `steps` against its action, and what `queue` adds against its tool (refused now rather than when its turn comes).
-- A step or a queued tool that isn't one is left to the handler's own message.
function M.check(name, args, where)
  local out = check(name, schemas[name], args, where or "")
  if name == "steps" and type(out.steps) == "table" then
    local steps
    for i, step in ipairs(out.steps) do
      for _, action in ipairs(catalog.STEP_ACTIONS) do
        if type(step) == "table" and step.action == action then
          local checked = check(action, schemas[action], step, "Step " .. i .. ": ")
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
    local checked = M.check(out.tool, queued, "args for " .. out.tool .. ": ")
    if checked ~= queued then
      out = copies.shallow(out)
      out.args = checked
    end
  end
  return out
end

return M
