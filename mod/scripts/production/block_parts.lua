-- What a block's build gets and places (block_build.lua calls it): the ghosts it has the engineer build, tried again while
-- some are left, and the parts its taps into the bus take.
local supply = require("scripts.job.supply")
local util = require("scripts.core.util")
local sorted = require("scripts.core.sorted")
local geometry = require("scripts.core.geometry")
local calm = require("scripts.knowledge.calm")
local words = require("scripts.words.init")
local jobs = require("scripts.job.jobs")
local put_down = require("scripts.job.put_down")
local gui = require("scripts.ui.gui")
local parts = require("scripts.knowledge.parts")
local ledger = require("scripts.knowledge.goals_ledger")
local roster = require("scripts.crew.roster")
local stopped = require("scripts.crew.stopped")
local bus_read = require("scripts.production.bus_read")

local P = {}
local blocked, doing, goal_of -- (block_build's, given by init)
function P.init(hooks) blocked, doing, goal_of = hooks.blocked, hooks.doing, hooks.goal_of end

P.TRIES = 5 -- jobs started again for what one left unbuilt
local TRIES = P.TRIES
local GETTING = 30 * 60 * 60 -- how long parts being got hold off giving up
local RETRY = 600 -- ticks between them
local ROBOTS = 2 -- tries the robots have their share in
local PARTS_RETRY, PARTS_WAIT = 120, 36000 -- ticks between two looks for the taps' parts, and without one more of them
local CHEST_SLOTS = 10

-- The item that places `name`.
function P.item_of(name)
  local place = prototypes.entity[name].items_to_place_this
  return place and place[1] and place[1].name or name
end

local item_of = P.item_of

-- Whether the block waits: jobs_break doesn't give it the engineer.
function P.ordered(rec) return not jobs.may_break(rec, "block") end

function P.start_job(b, rec, kind, args)
  local ok, err = pcall(jobs.start, rec, kind, args, {block = b.id})
  if not ok then util.unexpected("job " .. kind, err) end
  if ok then return end
  if type(err) ~= "table" or not err.expected then error(err, 0) end
  b.job_error = err.message
end

local ordered, start_job = P.ordered, P.start_job

-- What a built one of `b.todo` still needs.
local function dress(built, t)
  if t.priority then built.splitter_output_priority = t.priority end
  if built.type == "container" then built.get_inventory(defines.inventory.chest).set_bar(CHEST_SLOTS + 1) end
  if t.recipe then built.set_recipe(t.recipe) end
end

-- What the taps left standing is the goal's too (`b.tap_parts`): it stands in somebody's bus line.
function P.bind_taps(b, rec, steps)
  local surface, goal = rec.entity.surface, goal_of(b)
  local at = {}
  for _, s in ipairs(steps) do
    if s.old and s.old.position then at[parts.key(s.old.position)] = nil end
    at[parts.key(s.position)] = s.op ~= "remove" and s or nil
  end
  local list = {}
  for _, s in ipairs(steps) do
    local built = at[parts.key(s.position)] == s and surface.find_entity(s.name, s.position)
    if built then
      list[#list + 1] = {name = s.name, position = s.position, dir = s.dir, type = s.type, priority = s.priority}
      if goal then parts.bind(b.engineer, goal, built) end
    end
  end
  b.tap_parts = list
end

-- The items of the bus line `t` stands in (a splitter is on two rows), or nil.
local function line_of(b, t)
  local _, y = bus_read.tile_of(b.bus, t.position)
  for _, l in ipairs(b.bus.lines) do
    if l.y == y or (prototypes.entity[t.name].type == "splitter" and l.y == y - 1) then
      local left, right = l.lanes.left, l.lanes.right
      if left and right and left ~= right then return left .. " and " .. right end
      return left or right or "empty"
    end
  end
end

-- A player took a part of the taps out: said once, with the line it is about. It stays as they left it.
function P.taps_news(b, rec, goal)
  for _, t in ipairs(b.tap_parts) do
    if not parts.removed_at(goal, t.position) then t.told = nil
    elseif not t.told then
      t.told = true
      local line, splitter = line_of(b, t), prototypes.entity[t.name].type == "splitter"
      local what = not line and "block: its connection to the bus is broken"
        or ("block: the " .. line .. " line no longer " .. (splitter and "reaches it" or "runs on past its taps"))
      gui.note(rec.id, b.goal .. " " .. what .. ": the " .. t.name .. " at " .. geometry.short_text(t.position) ..
        " was taken out. I leave it as you left it (resume goal " .. goal.id .. " to have it back)")
    end
  end
end

-- Before a cancelled goal's parts are forgotten: what a player took of the taps, so that taking them out puts nothing there.
function P.keep_holes(b, goal)
  b.left = {}
  for _, t in ipairs(b.tap_parts or {}) do
    if parts.removed_at(goal, t.position) then b.left[parts.key(t.position)] = true end
  end
end

-- Whether the step `s` would put something where a player took the tap out.
function P.in_hole(b, s)
  local left = b.left
  return left ~= nil and (left[parts.key(s.position)] or (s.old and s.old.position and left[parts.key(s.old.position)])) == true
end

-- The quality to put a lost `name` back at: `wanted` where one can be had (held, or where the take that brings it looks:
-- supply's row `build`), else the best below it that can, else normal. Never above what stood.
local function quality_for(rec, name, wanted)
  if not wanted or wanted == "normal" then return "normal" end
  local item, ladder = item_of(name), {}
  local q = prototypes.quality.normal
  while q do
    ladder[#ladder + 1] = q.name
    if q.name == wanted then break end
    q = q.next
  end
  local have = supply.have(rec, "build")
  for i = #ladder, 2, -1 do
    if rec.entity.get_item_count({name = item, quality = ladder[i]}) > 0 or have(item, 1, ladder[i]) > 0 then return ladder[i] end
  end
  return "normal"
end
P.quality_for = quality_for

-- A ghost carries the block that made it (the game's own, left where a part of it died, too). One found without it is a
-- player's: used, never taken away.
function P.ours(b, ghost) return (ghost.tags or {}).aie_block == b.id end

-- What grows or lies under a ghost of the block's is marked with it, and kept to be left alone if the ghosts are taken away.
function P.cut(b, ghost)
  b.cut = b.cut or {}
  for _, thing in ipairs(put_down.mark(ghost)) do b.cut[#b.cut + 1] = thing end
end

local function uncut(b)
  put_down.unmark(b.cut, b.force)
  b.cut = nil
end

-- The ghosts at `position`, of `name` and `force` alone where they are said.
local function ghosts_at(surface, position, name, force)
  return surface.find_entities_filtered{type = "entity-ghost", ghost_name = name, position = position, force = force}
end

-- The ghosts of `b` still unbuilt taken away: those in `list` but a player's found on a part's spot, and any of its own on
-- a spot of the block (a part that died since the last look).
function P.scrap(b, list)
  uncut(b)
  for _, g in ipairs(list or {}) do
    if g.valid and not (b.theirs and b.theirs[g.unit_number]) then g.destroy{raise_destroy = true} end
  end
  local surface = b.bus and game.surfaces[b.bus.surface]
  if not surface then return end
  for _, parts_of in ipairs({b.todo or {}, b.tap_parts or {}}) do
    for _, t in ipairs(parts_of) do
      for _, g in ipairs(ghosts_at(surface, t.position)) do
        if P.ours(b, g) then g.destroy{raise_destroy = true} end
      end
    end
  end
end

-- A ghost to put `t` (of b.todo or b.tap_parts) back with, the one there or a new one: what stood there, a player's upgrade
-- of it too. Nil: it can't stand there now.
local function ghost_of(b, rec, goal, t)
  local e = rec.entity
  local surface = e.surface
  local name, quality = parts.tier_at(goal, t.position)
  name = name or t.name
  quality = quality_for(rec, name, quality)
  local ghost = ghosts_at(surface, t.position, name, e.force)[1]
  if ghost and not P.ours(b, ghost) then
    b.theirs = b.theirs or {}
    b.theirs[ghost.unit_number] = true
  elseif ghost and ghost.quality.name ~= quality then
    ghost.destroy{raise_destroy = true}
    ghost = nil
  end
  if not ghost and util.can_build(surface, e.force, name, t.position, t.dir) then
    ghost = surface.create_entity{name = "entity-ghost", inner_name = name, quality = quality, force = e.force,
      position = t.position, direction = t.dir * 4, type = t.type, tags = {aie_block = b.id}, raise_built = true}
    if ghost then P.cut(b, ghost) end
  end
  if ghost and t.recipe then ghost.set_recipe(t.recipe) end
  return ghost
end

-- jobs' place (jobs.on_placed): a part a block's job puts down is its goal's at once, so that one taken back while the job
-- goes on is known. (Dressed here too: once bound it isn't missing, which is where it was.)
function P.placed(rec, entity)
  local id = rec.job and rec.job.block
  local b = id and storage.blocks and storage.blocks.list[id]
  local goal = b and b.goal_id and ledger.get(rec.id, b.goal_id)
  if not goal then return end
  local at = parts.key(entity.position)
  for _, list in ipairs({b.todo or {}, b.tap_parts or {}}) do
    for _, t in ipairs(list) do
      if parts.key(t.position) == at and prototypes.entity[t.name].type == entity.type then
        dress(entity, t)
        parts.bind(b.engineer, goal, entity)
        return
      end
    end
  end
end

-- Each of b.todo is the goal's part as it stands, so that one lost while the rest goes up is known.
local function bind_built(b, rec, goal)
  for k, g in ipairs(b.ghosts) do
    local i = b.ghost_t and b.ghost_t[k]
    if i and not g.valid then
      local t = b.todo[i]
      local built = parts.on_spot(rec.entity.surface, rec.entity.force, t.name, t.position, t.dir)
      if built then
        dress(built, t)
        parts.bind(b.engineer, goal, built)
        b.ghost_t[k] = nil
      end
    end
  end
end

-- The parts the ghosts `left` are of, said, and what for them can't be got as things are, if anything (jobs.bill_lacks;
-- then `b.lacks` keeps the bill, and the block goes on when nothing of it lacks: P.arrived).
function P.lacking(b, rec, left)
  local count, parts, bill = {}, {}, {}
  for _, g in ipairs(left) do count[g.ghost_name] = (count[g.ghost_name] or 0) + 1 end
  for _, name in ipairs(sorted.keys(count)) do
    local item = item_of(name)
    parts[#parts + 1] = count[name] .. " " .. name
    local short = count[name] - rec.entity.get_item_count(item)
    if short > 0 then bill[item] = short end
  end
  local lack = next(bill) and jobs.bill_lacks(rec, bill) or nil
  b.lacks, b.lacks_stock = lack and bill or nil, nil
  -- (Should the bill say nothing and the getting still can't: what the getting says, and then that item held or takeable.)
  for _, item in ipairs(not lack and sorted.keys(bill) or {}) do
    local ok, action, why = pcall(jobs.get_items, rec, {{item, bill[item]}}, "block")
    if ok and action then return table.concat(parts, ", "), nil, true end -- it is being got
    local said = ok and why
    while said and said.because and not said.needs do said = said.because end
    local need = said and said.needs
    if need then
      b.lacks, b.lacks_stock = {[need] = 1}, true
      lack = need
      break
    end
  end
  return table.concat(parts, ", "), lack
end

function P.arrived(b, rec)
  if not b.lacks_stock then return not jobs.bill_lacks(rec, b.lacks) end
  local need = next(b.lacks)
  return rec.entity.get_item_count(need) > 0 or jobs.to_hand(rec)(need, false, 1) > 0
end

-- Somebody else standing on one of the ghosts `left`, as a reason, or nil: nothing is built there till they step off. An engineer
-- at nothing is sent off it and isn't told of (one told to stop stays where it is): second, true.
local function stood_on(b, rec, left)
  local bodies, out, sent = {}, nil, nil
  for _, id in ipairs(util.engineer_order()) do
    local other = storage.engineers[id]
    if other ~= rec and other.entity and other.entity.valid then bodies[#bodies + 1] = {body = other.entity, rec = other, who = roster.label(other)} end
  end
  for _, player in ipairs(rec.entity.force.connected_players) do
    if player.character then bodies[#bodies + 1] = {body = player.character, who = player.name} end
  end
  for _, x in ipairs(bodies) do
    for _, g in ipairs(x.body.surface == rec.entity.surface and left or {}) do
      local box = geometry.footprint(g.ghost_prototype, g.position, util.direction_index(g.direction) or 0, 0)
      if geometry.overlaps(box, x.body.bounding_box) then
        local spot = x.rec and not (x.rec.job or stopped.holds(x.rec, "orders") or ordered(x.rec)) and put_down.off(x.body, box)
        if spot then start_job(b, x.rec, "walk", {x = spot.x, y = spot.y, near = 0.5}) sent = true break end
        out = out or {code = "block_stood_on", who = x.who, name = g.ghost_name, at = util.pos(g.position)}
      end
    end
  end
  return out, sent
end

-- The `build` phase: the ghosts built by hand, then each machine given its recipe.
function P.build(b, rec)
  local goal = goal_of(b)
  if goal then bind_built(b, rec, goal) end
  if ordered(rec) then return end -- ours, or an order that came in between: the ghosts wait
  local left = {}
  for _, g in ipairs(b.ghosts) do
    if g.valid then left[#left + 1] = g end
  end
  if left[1] then
    -- (Tries are of a job that built nothing.)
    if b.left_at and #left < b.left_at then b.tries = 0 end
    if b.tried and game.tick - b.tried < RETRY then return end
    local stood, sent
    if b.tries > 0 then stood, sent = stood_on(b, rec, left) end
    if sent then b.tries = 0 end
    if b.tries >= TRIES then
      -- (Nothing was built for the enemies there or on the way, or for somebody standing on it: tried on as long as they are, and said once.)
      local way = calm.may(rec.entity, left[1].position, "work", {stay = 1, back = true})
      local why = not way.go and {code = "block_enemies", because = calm.sight(way.v)} or stood
      if why then
        if not b.told_way then
          gui.note(rec.id, words.say(way.go and {code = "block_waits_body", goal = b.goal, because = why}
            or {code = "block_waits_enemies", goal = b.goal, because = why}))
        end
        b.told_way, b.tries = true, 0
        doing(b, words.say{code = "block_doing_waits", because = why})
      end
    end
    if b.tries >= TRIES then
      local what, lack, getting = P.lacking(b, rec, left)
      -- (Still being got, smelted by hand say: not a failed try. Not for ever.)
      if getting then
        b.getting = b.getting or game.tick
        if game.tick - b.getting < GETTING then
          b.tries = 0
          return
        end
      end
      if lack then
        return blocked(b, {code = "block_waits_for", lack = lack, what = what}, "NO_MATERIAL")
      end
      return blocked(b, {code = "ghosts_unbuilt", n = #left, tries = TRIES, what = what, job = b.job_error})
    end
    b.tries, b.tried, b.left_at = b.tries + 1, game.tick, #left
    local at = left[1].position
    -- (What the robots were left and didn't build either, it builds itself.)
    return start_job(b, rec, "ghosts", {x = at.x, y = at.y, radius = 64, only = left, goal = b.goal_id, by_hand = b.tries > ROBOTS or nil, blueprint = {name = b.goal, ghosts = #left}})
  end
  uncut(b)
  -- Every ghost is gone: built, taken away, or built and lost since.
  local e = rec.entity
  b.ghosts, b.ghost_t = {}, {}
  for i, t in ipairs(b.todo) do
    local built = parts.on_spot(e.surface, e.force, t.name, t.position, t.dir)
    if built then
      dress(built, t)
      if goal then parts.bind(b.engineer, goal, built) end
    elseif not (goal and parts.removed_at(goal, t.position)) then -- (a player's taking stays)
      -- (Destroyed: put back and built like the rest.)
      local ghost = goal and parts.tier_at(goal, t.position) and ghost_of(b, rec, goal, t)
      if not ghost then
        local turned = util.standing(e.surface, e.force, t.name, t.position)
        return blocked(b, {code = "block_part_gone", name = t.name, at = t.position, turned = turned ~= nil and turned ~= false})
      end
      b.ghosts[#b.ghosts + 1] = ghost
      b.ghost_t[#b.ghosts] = i
    end
  end
  if b.ghosts[1] then
    b.tries, b.tried, b.left_at = 0, nil, nil
    return
  end
  b.ghosts, b.ghost_t, b.tries, b.tried, b.job_error, b.told_way = nil, nil, 0, nil, nil, nil
  b.phase = "taps"
end

-- The entries of `list` that are down and to be put back; one that stands again is bound.
local function missing(b, goal, e, list, down, skip)
  local lost = {}
  for _, t in ipairs(list) do
    local key = parts.key(t.position)
    if down[key] and not (skip and skip[key]) then
      local built = parts.on_spot(e.surface, e.force, t.name, t.position, t.dir)
      if built then
        dress(built, t)
        parts.bind(b.engineer, goal, built)
      else lost[#lost + 1] = t end
    end
  end
  return lost
end

P.due = parts.due

-- A done block's parts that were destroyed, or that a resume wants back (parts.lua sets `goal.lost`): built again by
-- hand, as the block was.
function P.mend(b, rec, goal)
  if ordered(rec) or (rec.job and rec.job.auto and rec.job.auto.block == b.id) then return end
  local down = {}
  local lost_now = parts.lost(goal)
  local robots = jobs.robots_leave(rec, goal, lost_now)
  for _, x in ipairs(lost_now) do down[x[1]] = not robots[x[1]] or nil end
  local e = rec.entity
  local taps = {}
  for _, t in ipairs(b.tap_parts or {}) do taps[parts.key(t.position)] = true end
  -- (The taps first: until they stand, somebody's line is cut.)
  local lost = missing(b, goal, e, b.tap_parts or {}, down)
  if not lost[1] then lost = missing(b, goal, e, b.todo, down, taps) end
  if not lost[1] then b.mend = nil return end
  local m = b.mend or {tries = 0, at = -RETRY}
  b.mend = m
  if m.left and #lost < m.left then m.tries, m.told = 0, nil end
  -- (A loss since the last look never waits behind one that can't be had.)
  local seen, fresh = {}, false
  for _, t in ipairs(lost) do
    local key = parts.key(t.position)
    seen[key], fresh = true, fresh or not (m.seen and m.seen[key])
  end
  m.seen = seen
  if fresh then m.tries, m.told, m.at = 0, nil, -RETRY end
  -- (Given up on for now: said once, and tried again much later.)
  if game.tick - m.at < ((m.told and m.tries == 0) and PARTS_WAIT or RETRY) then return end
  m.at = game.tick
  if m.tries >= TRIES then
    if not m.told then
      gui.note(rec.id, b.goal .. " block: " .. #lost .. " of its destroyed parts aren't built again" ..
        (b.job_error and (" (" .. words.say(b.job_error) .. ")") or "") .. ". Bring them to a chest you give me")
    end
    m.tries, m.told = 0, true
    return
  end
  m.tries, m.left = m.tries + 1, #lost
  local ghosts = {}
  for _, t in ipairs(lost) do
    ghosts[#ghosts + 1] = ghost_of(b, rec, goal, t)
  end
  m.ghosts = ghosts
  if ghosts[1] then
    local at = ghosts[1].position
    start_job(b, rec, "ghosts", {x = at.x, y = at.y, radius = 64, only = ghosts, goal = b.goal_id, blueprint = {name = b.goal, ghosts = #ghosts}})
  end
end

-- Whether the taps' parts were short and aren't to be looked for again yet: nothing of the taps is planned until then.
function P.awaiting(b)
  return b.waiting ~= nil and b.tried ~= nil and game.tick - b.tried < PARTS_RETRY
end

-- What the taps are made of, got as a ghost's part is: held, crafted, from the given chests or the base. True while some is missing.
function P.taps_parts(b, rec, plan)
  local need, missing, short = {}, {}, 0
  for _, name in ipairs(sorted.keys(plan.items)) do
    local item, n = item_of(name), plan.items[name]
    need[#need + 1] = {item, n}
    local lack = n - rec.entity.get_item_count(item)
    if lack > 0 then missing[#missing + 1], short = lack .. " more " .. item, short + lack end
  end
  if short == 0 then
    b.waiting, b.short, b.short_since, b.tried = nil, nil, nil, nil
    return false
  end
  local lack = table.concat(missing, ", ")
  b.waiting = {code = "taps_need", lack = lack}
  if not b.short or short < b.short then b.short, b.short_since = short, game.tick end
  if b.tried and game.tick - b.tried < PARTS_RETRY then return true end
  b.tried = game.tick
  if game.tick - b.short_since > PARTS_WAIT then
    blocked(b, {code = "taps_cant_get", lack = lack, job = b.job_error}, "NO_MATERIAL")
    return true
  end
  doing(b, "getting the parts to connect it to the bus: " .. lack)
  local ok, action, why = pcall(jobs.get_items, rec, need, "connecting the block")
  if not ok then
    util.unexpected("block " .. b.goal .. ": the taps' parts", action)
    action, why = nil, type(action) == "table" and action.message or tostring(action)
  end
  b.job_error = why
  if action then start_job(b, rec, action.kind, action.args) end
  return true
end

return P
