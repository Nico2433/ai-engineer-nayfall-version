-- Test-only ops (test_*): refused unless the world is a test world; the fake players and engineers the suites drive.
local words = require("scripts.words.init")
local util = require("scripts.core.util")
local engineer = require("scripts.crew.engineer")
require("scripts.ui.gui")
local goals = require("scripts.production.goals")
local pipe_net = require("scripts.production.pipe_net")
local marks = require("scripts.crew.marks")
local roster = require("scripts.crew.roster")
local link = require("scripts.net.bridge_app")
local ai_turn = link.ai_turn
local owner_of = link.owner_of
local engineer_of = link.engineer_of
local new_pairing = link.new_pairing
local bind = link.bind
local named_surface = link.named_surface
local ops = link.ops
local chat = require("scripts.net.bridge_chat")
local models = require("scripts.net.bridge_models")
local M = {}

-- A message as plain text for the tests: a locale key's name and its arguments, nested keys the same way.
local function plain_error(err)
  if type(err) ~= "table" then return tostring(err) end
  local parts = {}
  for i, v in ipairs(err) do
    if i == 1 then parts[1] = tostring(v):gsub("^ai%-engineer[%w%-]*%.", "") else parts[#parts + 1] = plain_error(v) end
  end
  if parts[1] == "" and #err > 1 then table.remove(parts, 1) end
  return table.concat(parts, "|")
end

-- Test-only operations work only in a test world: one whose first test operation came before any player
-- joined. Players who join it afterwards (a developer watching a test) don't turn them off; a real game,
-- which players joined first, never becomes one.
local function test_world(op)
  if storage.test_world then return end
  if #game.players > 0 then util.fail(op .. " only works on a server no player had joined before the tests started") end
  storage.test_world = true
end

-- Automated tests run on a headless server that no player has ever joined. There, an app may
-- own a player-less engineer (owner 0). RCON access already allows any console command, so
-- this grants nothing new; on a server with players it is refused.
ops.test_spawn = function(req)
  test_world("test_spawn")
  -- `surface`: another surface than the first (a modded start's planet, e.g. Lignumis).
  -- A named surface that doesn't exist fails: falling back to the first would test the wrong planet.
  local surface = named_surface(req.surface) or game.surfaces[1]
  local near = req.position or game.forces.player.get_spawn_position(surface)
  -- (`engineer_id`: the engineer's id, default 0, which is what the tests' own Lua addresses it by; ids are otherwise monotonic.)
  -- The engineer first: a refused id changes nothing, the pairing included.
  local first = engineer.first_of(0)
  -- (Tests ask for it where they say, also while it stands: a new body there.)
  if first then first.entity = nil end
  local e = engineer.spawn_at(0, surface, game.forces.player, near, {1, 1, 1}, "Test engineer", not first and (tonumber(req.engineer_id) or 0) or nil).entity
  storage.apps[req.app] = 0
  if storage.models then storage.models[req.app] = nil end
  new_pairing(req.app)
  return {surface = e.surface.name, planet = e.surface.planet and e.surface.planet.name or nil, position = e.position}
end

-- Test-only: an engineer of `owner` (a player index, no player needs to exist) with the id `id`, so tests can give an engineer an id
-- that is another owner's index (nothing may confuse the two). An owner may have several (`number` counts them); fails when the id is taken.
ops.test_engineer = function(req)
  test_world("test_engineer")
  local owner, id = tonumber(req.owner), tonumber(req.id)
  if not owner or not id then util.fail("Bad owner or id") end
  local surface = named_surface(req.surface) or game.surfaces[1]
  local near = req.position or game.forces.player.get_spawn_position(surface)
  local rec = engineer.create(owner, surface, game.forces.player, near, {0.4, 0.6, 1}, tostring(req.name or "Test engineer"), id)
  return {id = rec.id, owner = rec.owner, number = rec.number, position = util.pos(rec.entity.position)}
end

-- Test-only stand-in for the owner typing /ai (see test_spawn).
ops.test_message = function(req)
  test_world("test_message")
  local id, owner = engineer_of(req.app)
  if owner ~= 0 or not id then util.fail("Not a test pairing") end
  ai_turn(id)
  chat.push_message(id, tostring(req.text or ""))
  return {}
end

-- Test-only stand-in for a player's plain chat (a map ping): `index`, `name` and `force` (default the test
-- owner 0 on the player force), on the test engineer's surface; `to`: a message sent to that owner's engineer
-- only (/ai, its window) instead of public chat.
ops.test_chat = function(req)
  test_world("test_chat")
  if owner_of(req.app) ~= 0 then util.fail("Not a test pairing") end
  local rec = engineer.first_of(0)
  local force = game.forces[req.force or "player"]
  if not force then util.fail("No force " .. tostring(req.force)) end
  -- `to`: an owner whose engineer the message is for; one without an engineer is an error, never public chat.
  local only
  if req.to ~= nil then
    only = util.first_engineer(tonumber(req.to) or -1)
    if not only then util.fail("No engineer of owner " .. tostring(req.to)) end
  end
  marks.record({index = tonumber(req.index) or 0, name = tostring(req.name or "Owner"), force = force,
    surface = rec and rec.entity.surface or game.surfaces[1]}, tostring(req.text or ""), only)
  return {}
end

-- Test-only: the force's nets of `fluid` near `position` as pipe_net reads them, for `count` machines `machine` added.
ops.test_pipe_net = function(req)
  test_world("test_pipe_net")
  local surface = named_surface(req.surface) or game.surfaces[1]
  local out = {}
  for _, net in ipairs(pipe_net.nets(surface, game.forces.player, req.fluid, req.position, req.radius or 64)) do
    local added = (pipe_net.demand(prototypes.entity[req.machine], net.fluid, net.temperature) or 0) * (req.count or 1)
    local joint
    for _, pipe in ipairs(net.pipes) do joint = joint or pipe_net.joint(pipe, pipe.name) end
    out[#out + 1] = {made = net.made, taken = net.taken, unknown = net.unknown, added = added, spares = pipe_net.spares(net, added), joint = joint}
  end
  return {nets = out}
end

-- Test-only: the goal planner on a made-up recipe graph (goals.fixture_graph), so its choices can be
-- checked without depending on the game's data.
ops.test_plan = function(req)
  test_world("test_plan")
  local supplied = {}
  for _, item in ipairs(req.supplied or {}) do supplied[item] = true end
  local p = goals.resolve(goals.fixture_graph(req.fixture or {}), req.item, req.rate or 60, {recipe = req.recipe, supplied = supplied})
  -- (What the executor would refuse: fluid recipes are planned but not built yet.)
  p.refused = goals.refusals(p)
  p.graph_shape = goals.graph_summary(p)
  -- (The recipe stages and their typed links, as goals.fluid_graph reads the plan.)
  local graph, why = goals.fluid_graph(p)
  p.graph, p.graph_text, p.graph_why = graph, graph and goals.graph_text(graph) or nil, why and words.say(why)
  return {plan = p}
end

-- Test-only: pairs the app with player index `owner` (no player needs to exist) as /ai-pair does, dropping
-- that player's older pairing and its model data.
ops.test_pair = function(req)
  test_world("test_pair")
  local owner = tonumber(req.owner)
  if not owner or owner < 1 then util.fail("Bad owner") end
  bind(req.app, owner)
  return {}
end

-- Test-only stand-in for player `as` typing `/ai model [name]` (M.choose_model): its answer.
ops.test_model = function(req)
  test_world("test_model")
  -- (`exact`: the owner's window picked it, by the name its row stood for: M.pick_model.)
  if req.exact then return {answer = models.pick_model(tonumber(req.as) or -1, req.name, tonumber(req.id))} end
  -- (Typed: through the player's selection like the command, the player made up when there is no real one.)
  local index = tonumber(req.as) or -1
  local data = (storage.test_players or {})[index]
  if not data then return {answer = models.choose_model(index, req.name, tonumber(req.id))} end
  local lines = {}
  local p = {index = index, name = data.name, valid = true, connected = true, admin = false, force = game.forces.player, surface = game.surfaces[1],
    position = {x = 0, y = 0}, gui = {screen = {}}, print = function(m) lines[#lines + 1] = type(m) == "table" and tostring(m[1]) or tostring(m) end}
  models.model_said(p, tostring(req.name or ""), false)
  return {answer = lines[1]}
end

-- Test-only stand-in for the engine's on_built_entity (it can't be raised from a script): player `as` has just built the entity
-- `name` at `position`; the handler control.lua registers does exactly this (goals.part_rebuilt).
ops.test_built = function(req)
  test_world("test_built")
  local surface = named_surface(req.surface) or game.surfaces[1]
  local at = req.position
  local ent = util.standing(surface, nil, req.name, at)
  if not ent then util.fail("No " .. tostring(req.name) .. " there") end
  goals.part_rebuilt(ent, tonumber(req.as) or -1)
  return {}
end

-- Test-only: a player removed from the game (control.lua's on_player_removed, for the app data).
ops.test_player_removed = function(req)
  test_world("test_player_removed")
  link.player_removed(tonumber(req.index) or -1)
  return {}
end

-- Test-only: a made-up player (name and index; no real player exists on the headless server) for the roster tests.
ops.test_player = function(req)
  test_world("test_player")
  local index = tonumber(req.index)
  if not index or index < 0 then util.fail("Bad index") end
  storage.test_players = storage.test_players or {}
  storage.test_players[index] = {index = index, name = tostring(req.name or ("Player" .. index))}
  -- (`x`, `y`: it stands there, on the first surface, connected, for the tests of walking to a player: it has a position and an insert.)
  if req.x ~= nil then
    local entry = storage.test_players[index]
    entry.connected, entry.valid, entry.surface, entry.force = true, true, game.surfaces[1], game.forces.player
    entry.position = {x = tonumber(req.x), y = tonumber(req.y)}
  end
  return {}
end

-- The made-up player `index` as an object the handlers can use: what it is told is collected in `lines`.
local function fake_player(index)
  local data = (storage.test_players or {})[tonumber(index) or -1]
  if not data then util.fail("No test player " .. tostring(index)) end
  local lines = {}
  return {index = data.index, name = data.name, valid = true, connected = true, admin = false, color = {1, 1, 1},
    force = game.forces.player, surface = game.surfaces[1], position = {x = 0, y = 0}, gui = {screen = {}}, print = function(m) lines[#lines + 1] = plain_error(m) end}, lines
end

-- Test-only: the code `/ai-pair [code]` of made-up player `as` would take (or why not): `admin`, `others` more players connected.
ops.test_pair_code = function(req)
  test_world("test_pair_code")
  local p = fake_player(req.as)
  p.admin = req.admin == true
  local present = {p}
  for i = 1, tonumber(req.others) or 0 do present[#present + 1] = {index = -i} end
  local code, err = link.pair_code(p, req.code, present)
  return {code = code, error = err and plain_error(err) or nil}
end

-- Test-only: made-up player `as` typing `/ai-pair <code>` as M.pair does it, without the window and the first engineer (a made-up
-- player has neither): the code is checked and consumed, the app is bound. Its error, if any.
ops.test_take_code = function(req)
  test_world("test_take_code")
  local p = fake_player(req.as)
  local code, err = link.pair_code(p, req.code, {p})
  if not code then return {error = plain_error(err)} end
  local pending = storage.pairing[code]
  storage.pairing[code] = nil
  bind(pending.app, p.index)
  return {}
end

-- Test-only: made-up player `as` typing `/ai-unpair [name]`: what they were told, and its answer.
ops.test_unpair = function(req)
  test_world("test_unpair")
  local p, lines = fake_player(req.as)
  p.admin = req.admin == true
  local err = link.unpair(p, req.name)
  return {lines = lines, error = err and plain_error(err) or nil}
end

-- Test-only: player `as` typing `/ai <text>` (or a message in the window): what they were told, and the error if any.
ops.test_say = function(req)
  test_world("test_say")
  local p, lines = fake_player(req.as)
  -- (`window`: typed in a window that displays engineer `window`, as its send button does.)
  local err = chat.player_says(p, tostring(req.text or ""), tonumber(req.window))
  return {lines = lines, error = err ~= nil and plain_error(err) or nil}
end

-- Test-only: the window's create / remove / assign / unassign / select handlers for player `as` (`arg`: a name or id).
ops.test_gui = function(req)
  test_world("test_gui")
  local p, lines = fake_player(req.as)
  local answer = roster.gui_action(p, tostring(req.action), req.arg, tonumber(req.id))
  return {answer = plain_error(answer), lines = lines}
end

-- Test-only: what player `as` sees of the roster: the picker rows, the ids they stand for, the selected id and what they may use.
ops.test_view = function(req)
  test_world("test_view")
  local p = fake_player(req.as)
  local sel, own = roster.selected(p)
  local may = {}
  for _, id in ipairs(util.engineer_order()) do may[tostring(id)] = util.may_use(storage.engineers[id], p) end
  return {picker = roster.picker(p), selected = sel, own = own, usable = roster.accessible(p), may = may}
end

-- Test-only stand-in for the owner's keep-busy checkbox (see test_spawn).
ops.test_keep_busy = function(req)
  test_world("test_keep_busy")
  if owner_of(req.app) ~= 0 then util.fail("Not a test pairing") end
  chat.set_busy(util.first_engineer(0), req.on == true)
  return {}
end

return M
