-- What the hand gives a lost part back: the best held up to its quality, and the settings of the ghost it left. No ticks. (Run by the
-- case `givenback`.)
local BS = mod('build_site')
local out = {}
clean_scene()

-- A row: what is held (quality = number), what the part had (`back`), the quality taken.
if script.active_mods.quality then
  for _, row in ipairs({{{normal = 5, rare = 1}, 'rare', 'rare'}, {{normal = 5, uncommon = 1}, 'rare', 'uncommon'}, {{normal = 5}, 'rare', 'normal'},
      {{legendary = 1}, 'rare', 'legendary'}, {{normal = 2, rare = 1}, 'normal', 'normal'}, {{normal = 1, rare = 1}, false, 'normal'}}) do
    e.clear_items_inside()
    for quality, n in pairs(row[1]) do e.insert{name = 'inserter', count = n, quality = quality} end
    local got = BS.held_stack(e, 'inserter', nil, row[2] or nil).quality.name
    if got ~= row[3] then out[#out + 1] = 'held ' .. serpent.line(row[1]) .. ' back ' .. tostring(row[2]) .. ': ' .. got end
  end
end

-- A part with settings dies, leaving a ghost; given back by the hand.
local function again(name, set, read, want)
  e.clear_items_inside()
  local old = put(name, 6.5, 0.5)
  set(old)
  f.create_ghost_on_entity_death = true
  local at = old.position
  old.die()
  f.create_ghost_on_entity_death = false
  e.insert{name = name, count = 1}
  local new = BS.create(e, {name = name, position = at, force = f}, name, {back = 'normal', rec = rec})
  local got = new and tostring(read(new)) or 'nothing built'
  local left = s.count_entities_filtered{type = 'entity-ghost', position = at}
  if got ~= want or left ~= 0 then out[#out + 1] = name .. ': ' .. got .. ', ' .. left .. ' ghosts left' end
  if new then new.destroy() end
end
again('wooden-chest', function(c) c.get_inventory(defines.inventory.chest).set_bar(5) end,
  function(c) return c.get_inventory(defines.inventory.chest).get_bar() end, '5')
again('assembling-machine-1', function(m) m.set_recipe('iron-gear-wheel') end,
  function(m) local r = m.get_recipe() return r and r.name end, 'iron-gear-wheel')

-- Held in another quality than it had (`lost`): the settings come with it all the same.
if script.active_mods.quality then
  for _, row in ipairs({{'uncommon', 'normal'}, {'rare', 'uncommon'}}) do
    e.clear_items_inside()
    local old = s.create_entity{name = 'inserter', position = {8.5, 0.5}, force = f, quality = row[1]}
    old.use_filters = true old.set_filter(1, 'iron-plate')
    local at = old.position
    f.create_ghost_on_entity_death = true old.die() f.create_ghost_on_entity_death = false
    e.insert{name = 'inserter', count = 1, quality = row[2]}
    local new = BS.create(e, {name = 'inserter', position = at, force = f}, 'inserter', {back = row[1], rec = rec})
    local filter = new and new.get_filter(1)
    local got = new and (new.quality.name .. ' ' .. tostring(filter and (filter.name.name or filter.name))) or 'nothing built'
    local left = s.count_entities_filtered{type = 'entity-ghost', position = at}
    if got ~= row[2] .. ' iron-plate' or left ~= 0 then out[#out + 1] = 'lost ' .. row[1] .. ', held ' .. row[2] .. ': ' .. got .. ', ' .. left .. ' ghosts left' end
    if new then new.destroy() end
    for _, g in pairs(s.find_entities_filtered{type = 'entity-ghost'}) do g.destroy() end
  end
end

-- Whose ghost: one of a player who may not use this engineer isn't built. (No second player here: a stand-in with what may_use reads.)
do
  local list = settings.global['ai-engineer-blacklist']
  local was = list.value
  settings.global['ai-engineer-blacklist'] = {value = 'zed'}
  local allowed = mod('core.access').ghost_allowed
  if allowed(rec, {last_user = {index = 99, name = 'zed'}}) or not allowed(rec, {}) then out[#out + 1] = 'ghost_allowed' end
  settings.global['ai-engineer-blacklist'] = {value = was}
end

rcon.print(#out == 0 and 'ok' or table.concat(out, '; '))
