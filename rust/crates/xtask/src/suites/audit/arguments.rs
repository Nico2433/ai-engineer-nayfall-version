//! The audit's Lua for its first case: every tool called with nothing, with each argument wrong or alone, and each action.

pub(super) const ARGUMENTS: &str = r#"local catalog, T = mod('core.catalog'), mod('tools')
    local bad, calls = {}, 0
    local function call(name, args)
      calls = calls + 1
      local ok, err = pcall(T.run, 0, name, args)
      local said = type(err) == "table" and (err.expected or err.pending) and tostring(err.message) or nil
      if not ok and (not said or said:find("%.lua:%d+:")) then
        bad[#bad + 1] = name .. " " .. serpent.line(args) .. ": " .. (said or serpent.line(err))
      end
      pcall(T.run, 0, "stop", {crafting = true})
      pcall(T.run, 0, "queue", {action = "clear"})
      rec.starter, rec.held_order, storage.goals = nil, nil, {}
    end
    local WRONG = {string = {5, {}, true}, number = {"x", {}, true}, integer = {"x", {}, true}, boolean = {"x", 5, {}},
      object = {"x", 5}, array = {"x", 5}}
    local RIGHT = {string = "x", number = 1, integer = 1, boolean = true, object = {}, array = {}}
    local function each(name, schema, run)
      run({})
      for key, field in pairs(schema.properties) do
        for _, value in ipairs(WRONG[field.type]) do run({[key] = value}) end
        for _, value in ipairs(field.enum or {RIGHT[field.type]}) do run({[key] = value}) end
      end
      -- (The required ones right, so what comes after them is reached.)
      local full = {}
      for _, key in ipairs(schema.required or {}) do
        local field = schema.properties[key]
        full[key] = field.enum and field.enum[1] or RIGHT[field.type]
      end
      run(full)
      for key, field in pairs(schema.properties) do
        local args = {}
        for k, v in pairs(full) do args[k] = v end
        args[key] = field.enum and field.enum[#field.enum] or RIGHT[field.type]
        run(args)
      end
    end
    local schemas = {}
    for _, def in ipairs(catalog.list) do schemas[def.name] = def.input_schema end
    for _, def in ipairs(catalog.list) do
      each(def.name, def.input_schema, function(args) call(def.name, args) end)
    end
    for _, action in ipairs(catalog.STEP_ACTIONS) do
      each(action, schemas[action], function(args)
        local step = {action = action}
        for k, v in pairs(args) do step[k] = v end
        call("steps", {steps = {step}})
        call("queue", {tool = "steps", args = {steps = {step}}})
        call("queue", {tool = action, args = args})
      end)
    end
    call("steps", {steps = {5}})
    assert(#bad == 0, #bad .. " of " .. calls .. " calls:\n" .. table.concat(bad, "\n", 1, math.min(#bad, 40)))"#;
