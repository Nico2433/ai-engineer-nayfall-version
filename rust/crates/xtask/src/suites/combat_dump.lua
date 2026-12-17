local MODS = {@MODS@}
local function get(p, k) local ok, v = pcall(function() return p[k] end) if ok then return v end end
local function call(p, k, ...) local f = get(p, k) if not f then return nil end local ok, v = pcall(f, ...) if ok then return v end end
local function num(v) if type(v) ~= "number" then return v end if v ~= v or v > 1e15 or v < -1e15 then return "unlimited" end return math.floor(v * 10000 + 0.5) / 10000 end
local function mod_of(kind, name)
  local ok, h = pcall(prototypes.get_history, kind, name)
  if not ok or not h then return nil end
  local changed = {}
  for _, m in ipairs(h.changed or {}) do if MODS[m] then changed[#changed + 1] = m end end
  return h.created, #changed > 0 and changed or nil
end
local out = {mods = script.active_mods, damage_types = {}, entities = {}, effects = {}, ammo = {}, guns = {}}
for name in pairs(prototypes.damage) do out.damage_types[name] = mod_of("damage-type", name) or "?" end
local follow
-- Every damage, area and created prototype in a trigger structure.
local function walk(node, into, radius, force, depth)
  if type(node) ~= "table" or depth > 30 then return end
  if node.type == "area" and type(node.radius) == "number" then radius, force = node.radius, node.force end
  if node.type == "damage" and type(node.damage) == "table" then
    into.damage = into.damage or {}
    into.damage[#into.damage + 1] = {type = node.damage.type, amount = num(node.damage.amount), radius = radius, force = force}
  end
  if node.type == "nested-result" then into.nested = true end
  for _, key in ipairs({"entity_name", "projectile", "stream", "beam", "sticker", "explosion"}) do
    local name = node[key]
    if type(name) == "string" and prototypes.entity[name] then
      into.creates = into.creates or {}
      local n = node.repeat_count and node.repeat_count > 1 and (name .. " x" .. node.repeat_count) or name
      local seen = false
      for _, c in ipairs(into.creates) do if c == n then seen = true end end
      if not seen then into.creates[#into.creates + 1] = n end
      follow(name)
    end
  end
  for _, child in pairs(node) do if type(child) == "table" then walk(child, into, radius, force, depth + 1) end end
end
-- What a created prototype (projectile, cloud, fire, sticker, explosion, beam, stream) does.
follow = function(name)
  if out.effects[name] then return end
  local p = prototypes.entity[name]
  if p.type == "unit" or p.type == "unit-spawner" or p.type == "turret" then out.effects[name] = {type = p.type} return end
  local e = {type = p.type}
  out.effects[name] = e
  for _, key in ipairs({"attack_result", "final_attack_result", "initial_action", "action", "created_effect", "dying_trigger_effect"}) do
    walk(get(p, key), e, nil, nil, 0)
  end
  local dpt = get(p, "damage_per_tick")
  if dpt then e.damage_per_tick = {type = dpt.type, amount = num(dpt.amount)} end
  local ok, duration = pcall(function() return p.get_duration() end)
  if ok and duration then e.duration_ticks = num(duration) end
  for _, key in ipairs({"damage_interval", "action_cooldown", "target_movement_modifier", "vehicle_speed_modifier", "vehicle_friction_modifier", "sticker_movement_modifiers", "sticker_vehicle_modifiers", "movement_modifier", "piercing_damage"}) do
    local v = get(p, key)
    if v ~= nil then e[key] = num(v) end
  end
end
local function resist(p)
  local r = {}
  for kind, v in pairs(get(p, "resistances") or {}) do r[kind] = {decrease = num(v.decrease), percent = num((v.percent or 0) * 100)} end
  return next(r) and r or nil
end
local function attack(ap)
  if not ap then return nil end
  local a = {type = ap.type, range = num(ap.range), min_range = num(ap.min_range), turn_range = num(ap.turn_range), cooldown_ticks = num(ap.cooldown),
    damage_modifier = num(ap.damage_modifier), warmup = num(ap.warmup), movement_slow_down_factor = num(ap.movement_slow_down_factor),
    ammo_categories = ap.ammo_categories or (ap.ammo_category and {ap.ammo_category})}
  if ap.ammo_type then
    a.ammo_type = {energy_consumption_j = num(ap.ammo_type.energy_consumption)}
    walk(ap.ammo_type.action, a.ammo_type, nil, nil, 0)
  end
  return a
end
local KINDS = {unit = true, ["unit-spawner"] = true, turret = true, ["ammo-turret"] = true, ["electric-turret"] = true, ["fluid-turret"] = true,
  car = true, ["spider-vehicle"] = true, ["spider-unit"] = true, ["segmented-unit"] = true}
for name, p in pairs(prototypes.entity) do
  if KINDS[p.type] then
    local created, changed = mod_of(p.type, name)
    if MODS[created] or changed then
      local e = {type = p.type, mod = created, changed_by = changed, max_health = num(p.get_max_health()), resistances = resist(p),
        attack = attack(get(p, "attack_parameters"))}
      if p.type == "unit" then
        e.speed_tiles_per_s = num((get(p, "speed") or 0) * 60)
      end
      local dying = {}
      walk(get(p, "dying_trigger_effect"), dying, nil, nil, 0)
      for _, x in ipairs(get(p, "dying_explosion") or {}) do
        -- (The name is given as the prototype itself.)
        local n = type(x.name) == "string" and x.name or x.name.name
        if prototypes.entity[n] then
          follow(n)
          local f = out.effects[n]
          if f.damage or f.creates then dying.creates = dying.creates or {} dying.creates[#dying.creates + 1] = n end
        end
      end
      e.on_death = next(dying) and dying or nil
      local units = get(p, "result_units")
      if units then
        e.spawns = {}
        for _, u in ipairs(units) do
          local pts = {}
          for _, s in ipairs(u.spawn_points) do pts[#pts + 1] = {num(s.evolution_factor), num(s.weight)} end
          e.spawns[u.unit] = pts
        end
      end
      local source = get(p, "electric_energy_source_prototype")
      if source then
        e.electric = {buffer_j = num(source.buffer_capacity), drain_w = num((source.drain or 0) * 60),
          input_limit_w = num((call(source, "get_input_flow_limit") or 0) * 60), priority = source.usage_priority}
        local shot = get(p, "energy_per_shot") or (e.attack and e.attack.ammo_type and e.attack.ammo_type.energy_consumption_j)
        if type(shot) == "number" and shot > 0 then
          e.electric.energy_per_shot_j = num(shot)
          local cd = e.attack and e.attack.cooldown_ticks
          if cd and cd > 0 then e.electric.firing_power_w = num(shot * 60 / cd) end
        end
      end
      if p.type == "car" or p.type == "spider-vehicle" then
        local v = {}
        for _, key in ipairs({"weight", "braking_force", "friction_force", "consumption", "effectivity", "rotation_speed", "turret_rotation_speed", "tank_driving", "immune_to_tree_impacts"}) do v[key] = num(get(p, key)) end
        local mask = get(p, "collision_mask")
        local layers = {}
        for layer in pairs(mask and mask.layers or {}) do layers[#layers + 1] = layer end
        table.sort(layers)
        v.collision_layers = layers
        v.energy = source and "electric" or (get(p, "burner_prototype") and "burner") or (get(p, "void_energy_source_prototype") and "void") or "other"
        local burner = get(p, "burner_prototype")
        if burner then
          local cats = {}
          for c in pairs(burner.fuel_categories or {}) do cats[#cats + 1] = c end
          v.fuel_categories = cats
        end
        local grid = get(p, "grid_prototype")
        if grid then v.grid = grid.width .. "x" .. grid.height end
        local guns = {}
        for _, g in ipairs(get(p, "indexed_guns") or {}) do
          guns[#guns + 1] = g.name
          out.guns[g.name] = out.guns[g.name] or attack(g.attack_parameters)
        end
        v.guns = guns
        e.vehicle = v
      end
      out.entities[name] = e
    end
  end
end
for name, item in pairs(prototypes.get_item_filtered{{filter = "type", type = "ammo"}}) do
  local a = {mod = mod_of("ammo", name), category = item.ammo_category and item.ammo_category.name}
  for _, source in ipairs({"player", "turret", "vehicle"}) do
    local ok, t = pcall(function() return item.get_ammo_type(source) end)
    if ok and t then
      local x = {range_modifier = num(t.range_modifier), cooldown_modifier = num(t.cooldown_modifier), energy_consumption_j = num(t.energy_consumption), target_type = t.target_type}
      walk(t.action, x, nil, nil, 0)
      if source == "player" then a.default = x
      elseif helpers.table_to_json(x) ~= helpers.table_to_json(a.default or {}) then a[source] = x end
    end
  end
  out.ammo[name] = a
end
out.gun_items = {}
for name, item in pairs(prototypes.get_item_filtered{{filter = "type", type = "gun"}}) do
  local created, changed = mod_of("gun", name)
  if MODS[created] or changed then out.gun_items[name] = {mod = created, attack = attack(item.attack_parameters)} end
end
rcon.print(helpers.table_to_json(out))
