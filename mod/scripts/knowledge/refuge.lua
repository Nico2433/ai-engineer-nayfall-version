-- Where to run from what is on the engineer. It answers and changes nothing: what was chosen, given up and headed for is the
-- asker's to keep. Turrets first, then home, then open ground away from them.
local util = require("scripts.core.util")
local geometry = require("scripts.core.geometry")
local enemies = require("scripts.core.enemies")
local gunproto = require("scripts.core.gun_proto")
local arms = require("scripts.knowledge.arms")
local faster = require("scripts.knowledge.faster")
local M = {}

local RANGED = 4
M.RANGED = RANGED
-- (A prototype's attack range by name: prototype data only, rebuilt as it is asked, never saved.)
local ranges = {}
local function range_of(en)
  local r = ranges[en.name]
  if r == nil then
    local ok, ap = pcall(function() return gunproto.attack(en.prototype) end)
    r = ok and ap ~= nil and (ap.range or 0) or false
    ranges[en.name] = r
  end
  return r
end
M.range_of = range_of
-- An enemy that shoots from afar or doesn't move: keeping the distance works against it however fast it is.
local function ranged(en)
  if enemies.is_gun(en.type) then return true end
  local r = range_of(en)
  return r and r >= RANGED or false
end
M.ranged = ranged
-- A melee enemy that walks faster than the engineer does now (armor and exoskeletons count): it can't be kept away from.
local function outruns(e, en)
  return not ranged(en) and faster(e, en.prototype)
end
M.outruns = outruns

local BESIDE = 12 -- tiles: at home, this near they are on it; a turret this near covers it
local FAR = 250
M.FAR = FAR
-- Whether they are between the body and `at`: more than half of them are ahead on that way and nearer to the body than it is.
-- (Asked of every turret in reach: arithmetic on `spots`, not reads.)
local function between(e, at, list)
  local p, n = e.position, 0
  local px, py, ax, ay = p.x, p.y, at.x, at.y
  local dx, dy = ax - px, ay - py
  local len = dx * dx + dy * dy
  for i = 1, #list do
    local q = list[i].position
    local ex, ey = q.x - px, q.y - py
    local d, on = ex * ex + ey * ey, ex * dx + ey * dy
    if d < len and on > 0 and 4 * on * on > d * len and (q.x - ax) ^ 2 + (q.y - ay) ^ 2 < len then
      n = n + 1
      if 2 * n > #list then return true end
    end
  end
  return false
end
-- Where they stand, read once a decision: all of them, and those that don't catch it.
local function spots(e, list)
  local all, slow, catches = {}, {}, {}
  for i, en in ipairs(list) do
    local name = en.name
    if catches[name] == nil then catches[name] = outruns(e, en) end
    all[i] = {position = en.position}
    if not catches[name] then slow[#slow + 1] = all[i] end
  end
  return all, slow
end
-- Whether the body has ground to stand on at `p`.
local function standable(e, p)
  local free = e.surface.find_non_colliding_position("character", p, 0.5, 0.25)
  return free ~= nil and util.distance(free, p) < 0.5
end
M.standable = standable
-- Whether there is ground to walk on along the heading `a`.
local function ground(e, a)
  for d = 2, 10, 2 do
    local p = {x = e.position.x + math.cos(a) * d, y = e.position.y + math.sin(a) * d}
    if not standable(e, p) then return false end
  end
  return true
end
local function ahead(e, a) return {x = e.position.x + math.cos(a) * 40, y = e.position.y + math.sin(a) * 40} end
-- A point to run for when there is no place to, and its heading: the one `held`, first taken from their middle and turned only
-- as far as it takes to have ground ahead and them not on it; taken again only when that stops being so.
local function open_way(e, held, list)
  if held and ground(e, held) and not between(e, ahead(e, held), list) then return ahead(e, held), held end
  local x, y = 0, 0
  for _, en in ipairs(list) do x, y = x + en.position.x, y + en.position.y end
  local from = #list > 0 and math.atan2(e.position.y - y / #list, e.position.x - x / #list) or held or 0
  local heading = from
  for k = 0, 15 do
    local turned = from + (k % 2 == 0 and 1 or -1) * math.ceil(k / 2) * math.pi / 8
    if ground(e, turned) and not between(e, ahead(e, turned), list) then heading = turned break end
  end
  return ahead(e, heading), heading
end
-- Whether the turret `t` is no place to go now, and why, by those on the way to it (`way`: all of them, or only the slow).
local function barred(e, left, t, all, way)
  if not left then return util.distance(e.position, t.position) > BESIDE and between(e, t.position, way) and "between" or nil end
  if between(e, t.position, way) then return "between" end
  local near = geometry.nearest(all, t.position)
  return near ~= nil and util.distance(t.position, near.position) < util.distance(e.position, near.position) and "on it" or nil
end
-- The nearest loaded turret that may be taken: within 60, then far off.
local function search(e, left, gone, all, slow)
  -- (Falling back, turrets with none of them on the way first: those that catch it come from the ones it leaves.)
  local tries = {{slow, 60}, {slow, FAR}}
  if left and #slow < #all then tries = {{all, 60}, {all, FAR}, tries[1], tries[2]} end
  for _, try in ipairs(tries) do
    local way, within = try[1], try[2]
    local best, nearest
    for _, t in ipairs(arms.defenders(e.surface, e.force, e.position, within)) do
      local d = util.distance(e.position, t.position)
      if (not nearest or d < nearest) and (d <= BESIDE and not left or not gone[t.unit_number])
        and not barred(e, left, t, all, way) then
        best, nearest = t, d
      end
    end
    if best then return best end
  end
end

-- Where to run from `foes`. `about`: `home` (where home is), `left` (it leaves turrets that couldn't hold), `gone` (places
-- given up: turrets by unit number, `home`), `turret` (the one chosen before), `look` (choose a turret anew), `heading` (the
-- open ground's). The answer: `kind` ("turrets", "home", "open"), `at`, `turret` (the one to keep, with "turrets"), `heading`
-- (with "open"), `no` (what was refused now and why: `turret`, a code and which in `refused`; `home`).
function M.of(e, foes, about)
  local all, slow = spots(e, foes)
  local gone, left, turret, no = about.gone or {}, about.left, about.turret, {}
  if about.look then turret = search(e, left, gone, all, slow) end
  if turret then
    local why = barred(e, left, turret, all, slow)
    if not why then return {kind = "turrets", at = turret.position, turret = turret, no = no} end
    no.turret, no.refused = why, turret
  end
  if not gone.home then
    local home, caught = about.home, false
    if util.distance(e.position, home) <= 6 then
      for _, en in ipairs(all) do caught = caught or util.distance(e.position, en.position) <= BESIDE end
    end
    local why = caught and "on it" or between(e, home, all) and "between" or nil
    if not why then return {kind = "home", at = home, no = no} end
    no.home = why
  end
  local at, heading = open_way(e, about.heading, all)
  return {kind = "open", at = at, heading = heading, no = no}
end

local GROUP, PAST = 8, 4 -- tiles: the turrets that stand together; how far beyond their middle it stops
-- Where to stand by `turret`: beyond it and those with it, seen from (x, y), what chases, so they pass the turrets to get at
-- it. {x, y: their middle; dx, dy: the way beyond; at: the spot, nil with no ground out there}; nil with no way to tell.
function M.behind(e, turret, x, y)
  local group, mx, my = arms.defenders(e.surface, e.force, turret.position, GROUP), 0, 0
  for _, t in ipairs(group) do mx, my = mx + t.position.x, my + t.position.y end
  mx, my = mx / #group, my / #group
  local dx, dy = mx - x, my - y
  local len = math.sqrt(dx * dx + dy * dy)
  if len < 0.1 then return nil end
  dx, dy = dx / len, dy / len
  local far = PAST
  for _, t in ipairs(group) do far = math.max(far, (t.position.x - mx) * dx + (t.position.y - my) * dy + 2) end
  local at = {x = mx + dx * far, y = my + dy * far}
  -- (That point, or a free one near it on that side: {farther, aside}.)
  local free
  for _, o in ipairs({{0, 0}, {0, 1}, {0, -1}, {1, 0}, {0, 2}, {0, -2}, {2, 0}}) do
    local p = {x = at.x + dx * o[1] - dy * o[2], y = at.y + dy * o[1] + dx * o[2]}
    if standable(e, p) then free = p break end
  end
  return {x = mx, y = my, dx = dx, dy = dy, at = free}
end
return M
