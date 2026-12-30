local R = {at = -1, depth = 0, sums = {}, order = {}, keys = {}, state = {}, goals = {}, built = {}, techs = {}, failed = {}, health = {}}
local DEPTH = 4
local util, goals, jobs, engineer, gui, crafts = mod('core.util'), mod('production.goals'), mod('job.jobs'), mod('crew.engineer'), mod('ui.gui'), mod('crew.crafts')
local function plain(x) return type(x) == 'table' and serpent.line(x) or tostring(x) end
local function out(kind, id, text)
  local line = plain(text):gsub('[\n\t]', ' ')
  helpers.write_file('rec.txt', game.tick .. '\t' .. kind .. '\t' .. tostring(id) .. '\t' .. line .. '\n', true)
end
R.out = out
local function hash(t) return (tostring(t):gsub('%-?%d+%.?%d*', '#')) end
local function pos(p) return math.floor(p.x) .. ',' .. math.floor(p.y) end
local respawn_dead = engineer.respawn_dead
engineer.respawn_dead = function()
  return respawn_dead(function(i) return {index = i, name = 'Owner' .. i, connected = true, valid = true, force = game.forces.player, color = {1, 1, 1}, surface = game.surfaces[1]} end)
end
local emit = util.emit
util.emit = function(id, kind, data)
  out('event', id, kind .. ' ' .. serpent.line(data or {}, {maxlevel = 4}):sub(1, 700))
  return emit(id, kind, data)
end
for _, k in ipairs({'log', 'note'}) do
  local f = gui[k]
  gui[k] = function(id, a, b, ...)
    out('said', id, k .. ': ' .. plain(a) .. (k == 'log' and (': ' .. plain(b)) or ''))
    return f(id, a, b, ...)
  end
end
local job_log = jobs.log
jobs.log = function(rec, tag, job)
  local a = job and job.auto
  out('job', rec.id, tag .. ' | ' .. tostring(job and job.kind) .. ' | ' .. tostring(job and job.describe) .. ' | ' ..
    (type(a) == 'table' and ('goal ' .. tostring(a.goal_id or a.goal) .. ' ' .. tostring(a.label)) or job and job.defense and ('defense ' .. tostring(job.defense)) or '-') ..
    (rec.entity and rec.entity.valid and (' @' .. pos(rec.entity.position)) or ''))
  if tag == 'start' and job then
    -- (What it is aimed at, for jobs that two engineers took.)
    local aims = {}
    for _, step in ipairs(job.steps or {}) do if step.x then aims[#aims + 1] = step.action .. ':' .. tostring(step.item) .. ':' .. pos(step) end end
    local at = job.position or job.target
    if type(at) == 'userdata' then at = at.valid and at.position or nil end
    if #aims == 0 and type(at) == 'table' and at.x then aims[1] = job.kind .. ':' .. tostring(job.item or job.name or job.entity) .. ':' .. pos(at) end
    out('aim', rec.id, tostring(a and a.what or job.describe) .. ' | ' .. table.concat(aims, ' '))
  end
  if tag == 'failed' then R.failed[#R.failed + 1] = {rec = rec, what = tostring(job and job.kind) .. ' | ' .. tostring(job and job.describe)} end
  return job_log(rec, tag, job)
end
local function wrap(short, t, k, f)
  local i = #R.keys + 1
  R.keys[i] = short .. '.' .. k
  local function done(p, from, depth, ...)
    p.stop()
    R.at, R.depth = from, depth
    local key = from * 10000 + i
    local s = R.sums[key]
    if s then s.p.add(p) s.n = s.n + 1 else R.sums[key] = {n = 1, p = p} R.order[#R.order + 1] = key end
    return ...
  end
  t[k] = function(...)
    if R.depth >= DEPTH then return f(...) end
    local from, depth = R.at, R.depth
    R.at, R.depth = i, depth + 1
    return done(helpers.create_profiler(), from, depth, f(...))
  end
end
local names, seen = {}, {}
for name in pairs(package.loaded) do if type(name) == 'string' and name:find('scripts[/.]') and not name:find('scripts[/.]core[/.]') then names[#names + 1] = name end end
table.sort(names)
for _, name in ipairs(names) do
  local t = package.loaded[name]
  if type(t) == 'table' and not seen[t] then
    seen[t] = true
    local short = name:gsub('^.*scripts[/.]', ''):gsub('%.lua$', '')
    local function all(tab, label)
      local fns = {}
      for k, f in pairs(tab) do if type(k) == 'string' and type(f) == 'function' then fns[#fns + 1] = k end end
      table.sort(fns)
      for _, k in ipairs(fns) do wrap(label, tab, k, tab[k]) end
    end
    all(t, short)
    if type(t.kinds) == 'table' then
      local ks = {}
      for kn in pairs(t.kinds) do ks[#ks + 1] = kn end
      table.sort(ks)
      for _, kn in ipairs(ks) do if type(t.kinds[kn]) == 'table' and not seen[t.kinds[kn]] then seen[t.kinds[kn]] = true all(t.kinds[kn], 'kind.' .. kn) end end
    end
  end
end
local status = {}
for k, v in pairs(defines.entity_status) do status[v] = k end
local function flush(tick, whole)
  local text, group = {'', 'T ' .. tick .. ' ', whole}, nil
  for _, key in ipairs(R.order) do
    local s = R.sums[key]
    if not group or #group >= 19 then
      if #text >= 19 then helpers.write_file('ticks.txt', text, true) text = {''} end
      group = {''} text[#text + 1] = group
    end
    group[#group + 1] = '\n' .. math.floor(key / 10000) .. ' ' .. key % 10000 .. ' ' .. s.n .. ' '
    group[#group + 1] = s.p
  end
  if #text >= 19 then helpers.write_file('ticks.txt', text, true) text = {''} end
  text[#text + 1] = '\n'
  helpers.write_file('ticks.txt', text, true)
  R.sums, R.order = {}, {}
end
local function sample(tick)
  -- (Every time something is told, the same words again too: nobody else reads `news` here.)
  for _, id in ipairs(util.engineer_order()) do
    local s = storage.engineers[id].auto
    if s and s.news then out('told', id, s.news) s.news = nil end
  end
  for _, f in ipairs(R.failed) do out('fail', f.rec.id, f.what .. ' | ' .. tostring(f.rec.last_end and f.rec.last_end.why)) end
  if R.failed[1] then R.failed = {} end
  if tick % 30 == 7 then
    for _, id in ipairs(util.engineer_order()) do
      local rec = storage.engineers[id]
      local e, now = rec.entity, nil
      if e and e.valid then
        -- (Hurt: with what in its hands, at what, and who is near.)
        if e.health < (R.health[id] or 0) then
          local guns, rounds, near = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo), {}
          for _, x in pairs(e.surface.find_enemy_units(e.position, 20, e.force)) do near[x.name] = (near[x.name] or 0) + 1 end
          out('hurt', id, math.floor(R.health[id]) .. ' to ' .. math.floor(e.health) .. ' | ' .. tostring(rec.job and rec.job.kind) .. ' | ' .. tostring(rec.job and rec.job.describe or rec.auto and rec.auto.status) ..
            ' | guns ' .. serpent.line(guns.get_contents()) .. ' rounds ' .. serpent.line(rounds.get_contents()) .. ' shooting ' .. tostring(e.shooting_state.state) .. ' | near ' .. serpent.line(near) .. ' @' .. pos(e.position))
        end
        R.health[id] = e.health
      end
      if not (e and e.valid) then now = 'dead'
      elseif rec.job then
        local d = jobs.describe(rec)
        now = 'job | ' .. rec.job.kind .. ' | ' .. tostring(rec.job.describe) .. ' | ' .. tostring(d and d.doing)
      elseif rec.crafting or crafts.busy(rec) then now = 'craft | ' .. tostring(rec.auto and rec.auto.status)
      else now = 'idle | ' .. tostring(rec.auto and rec.auto.status) end
      local h = hash(now)
      if R.state[id] ~= h then R.state[id] = h out('state', id, now .. (e and e.valid and (' @' .. pos(e.position)) or '')) end
    end
  end
  if tick % 300 == 11 then
    for _, id in ipairs(util.engineer_order()) do
      local rec = storage.engineers[id]
      local had, now = R.goals[id] or {}, {}
      for _, g in ipairs(goals.list(id)) do
        local text = g.status .. ' | ' .. tostring(g.item) .. ' x' .. tostring(g.rate) .. ' | ' .. tostring(g.origin) .. (g.farm and ' farm' or '') .. (g.outpost and ' outpost' or '') .. (g.superseded and ' superseded' or '') ..
          ' | ' .. tostring(g.reason) .. ' | ' .. tostring(g.waiting and mod('words.init').say(g.waiting.text))
        now[g.id] = hash(text)
        if had[g.id] ~= now[g.id] then out('goal', id, g.id .. ' | ' .. text) end
      end
      for gid in pairs(had) do if not now[gid] then out('goal', id, gid .. ' | FORGOTTEN') end end
      R.goals[id] = now
      local was, is = R.built[id] or {}, {}
      for unit, v in pairs(rec.built or {}) do
        if type(v) == 'table' or type(v) == 'userdata' then
          local ok, line = pcall(function() return v.valid and (v.name .. ' ' .. string.format('%.1f,%.1f', v.position.x, v.position.y)) or nil end)
          if ok and line then is[unit] = line if not was[unit] then out('built', id, unit .. ' ' .. line) end end
        end
      end
      for unit, line in pairs(was) do if not is[unit] then out('gone', id, unit .. ' ' .. line) end end
      R.built[id] = is
    end
    for name, t in pairs(game.forces.player.technologies) do if t.researched and not R.techs[name] then R.techs[name] = true out('tech', 0, name) end end
  end
  if tick % 1800 == 23 then
    local f, s = game.forces.player, game.surfaces[1]
    local st, made = f.get_item_production_statistics(s), {}
    for name, n in pairs(st.input_counts) do made[name] = math.floor(n) end
    local used = {}
    for name, n in pairs(st.output_counts) do used[name] = math.floor(n) end
    local machines, n = {}, 0
    for _, v in pairs(s.find_entities_filtered{force = f}) do
      n = n + 1
      if v.type ~= 'character' and v.status then local k = v.name .. ':' .. (status[v.status] or v.status) machines[k] = (machines[k] or 0) + 1 end
    end
    local packs = {}
    for _, id in ipairs(util.engineer_order()) do
      local rec = storage.engineers[id]
      packs[tostring(id)] = rec.entity and rec.entity.valid and {at = pos(rec.entity.position), health = rec.entity.health, has = util.contents(rec.entity.get_main_inventory())} or 'dead'
    end
    out('snap', 0, helpers.table_to_json({made = made, used = used, machines = machines, entities = n, heap = math.floor(collectgarbage('count')), research = f.current_research and f.current_research.name, progress = f.research_progress,
      evolution = game.forces.enemy.get_evolution_factor(s), pollution = math.floor(s.get_total_pollution()), packs = packs}))
  end
  if tick % 18000 == 41 then
    for _, id in ipairs(util.engineer_order()) do
      for _, g in ipairs(goals.list(id)) do
        local ok, d = pcall(goals.describe, g)
        out('describe', id, ok and serpent.line(d, {maxlevel = 3}):sub(1, 1500) or plain(d))
      end
    end
  end
end
local h = script.get_event_handler(defines.events.on_tick)
script.on_event(defines.events.on_tick, function(event)
  R.at, R.depth = 0, 0
  local prof = helpers.create_profiler()
  h(event)
  prof.stop()
  flush(event.tick, prof)
  R.depth = DEPTH
  sample(event.tick)
  R.at, R.depth = 9999, 0
end)
for _, k in ipairs(R.keys) do rcon.print(k) end
