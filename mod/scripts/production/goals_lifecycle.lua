-- Blocked/waiting state, runnable goals, retries and replanning.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).


local util = require("scripts.core.util")
local words = require("scripts.words.init")
local classes = require("scripts.words.classes")
local gone = require("scripts.core.gone")
local ledger = require("scripts.knowledge.goals_ledger")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local reach = require("scripts.knowledge.reach")
local locate = require("scripts.core.where")
local core_proto = require("scripts.core.proto")
local enemies = require("scripts.core.enemies")
local sources = require("scripts.knowledge.sources")
local geometry = require("scripts.core.geometry")
local stopped = require("scripts.crew.stopped")
local sorted = require("scripts.core.sorted")
local mined_out = require("scripts.production.mined_out")
local index = require("scripts.knowledge.index")
local parts = require("scripts.knowledge.parts")

local P = {}

function P.init(M, shared)
  local ladder = shared.ladder
  local cells_of = shared.cells_of
  local finish = shared.finish

  -- What an ACTIVE goal's decision waits for when it has no job (`why`, as the cells' decision words it): kept on the goal, with the tick it
  -- began, so its status says "waiting: <what>" and not nothing at all. Cleared when it has a job (or is no longer active), and for the
  -- one-minute measure of its output. A wait that can't end by itself (a material nothing here can make or reach any more) for
  -- WAIT_BLOCK_TICKS turns the goal BLOCKED (NO_MATERIAL) with that text.
  M.WAIT_BLOCK_TICKS = 36000

  -- What wakes a blocked goal by itself (M.replan_tick): a new plan on each pass (true), or, where finding out costs a site
  -- search ("site"), only once something changed and after a pause that doubles each time it finds nothing.
  local WAKES = {NOT_OPEN = true, NO_FUEL = true, NO_SOURCE = true, NEEDS_IMPORT = true, NOT_MADE = true, NO_MATERIAL = true, NO_INGREDIENT = true,
    NO_WELL = "site", NO_FUEL_SITE = "site", NO_WARM_SITE = "site", NO_ROOM = "site", NO_SITE = "site"}
  local SITE_WAIT, SITE_WAIT_MAX = util.RETRY_TICKS, 8 * util.RETRY_TICKS

  -- What a site search's answer may turn on: what the force put up and took down there, the ground the game has made, and
  -- its research.
  local function ground_stamp(rec)
    local force, surface = rec.entity.force, rec.entity.surface
    local chunks, regions = 0, index.regions(surface)
    for i = 3, #regions, 3 do chunks = chunks + regions[i] end
    return util.built_rev(force, surface) .. "/" .. chunks .. "/" .. ((storage.research_rev or {})[force.index] or 0)
  end

  -- `goal.wake` after a search that found nothing: the next one after twice the pause, at most SITE_WAIT_MAX.
  local function longer(rec, wake)
    return {code = wake.code, wait = math.min(wake.wait * 2, SITE_WAIT_MAX), from = game.tick, stamp = ground_stamp(rec)}
  end

  function M.note_waiting(rec, goal, action, why)
    -- (Searched for again by itself, and the site is there now: said only here.)
    if goal.wake and goal.wake.trying and goal.block and goal.status == "ACTIVE" then
      goal.wake = nil
      if M.on_unblocked then M.on_unblocked(rec, goal) end
    end
    if action or goal.status ~= "ACTIVE" or not why or classes.is(why, "checking") then
      goal.waiting = nil
      return
    end
    local text = words.waited(why) -- (a reason, or the sentence: goals_view says it)
    local kind = classes.kind(text)
    if goal.waiting and goal.waiting.kind == kind then goal.waiting.text = text
    else goal.waiting = {text = text, kind = kind, since = game.tick} end
    -- (Not while a lost part of it is out: the rest stands, and blocked it would be planned again, a second set beside it.)
    if game.tick - goal.waiting.since >= M.WAIT_BLOCK_TICKS and not goal.lost then
      if classes.is(why, "permanent") then
        goal.waiting = nil
        M.block(rec, goal, "NO_MATERIAL", {code = "waited_for_nothing", because = why})
      end
    end
  end

  -- What a goal stops for, its engineer's step for it (`id`: the engineer's) stops with: M.block, M.cancel and M.pause
  -- end it here, and nobody who calls them does. (M.drop_job: jobs.drop_goal, which finds it wherever it waits; events_wiring.)
  local function end_work(id, goal)
    local rec = storage.engineers[id]
    if rec then M.drop_job(rec, goal.id, true) end
  end

  -- What a site search with no room says: when nests hold ground it would have used, which one and what clears it.
  local SITELESS = {NO_ROOM = true, NO_SITE = true, NO_PLACEMENT = true, NO_WARM_SITE = true, NO_FUEL_SITE = true, NO_WELL = true, NO_PATCH = true}
  local function nest_in_the_way(rec, goal)
    local e = rec.entity
    if not (e and e.valid) then return nil end
    local of = goal_kinds.of(goal).resource
    local resource, from
    if of then resource, from = of(goal) end
    local home = from or goal.site or locate.home(rec)
    local best, best_d
    for _, box in ipairs(enemies.ground(e.surface, e.force, home, 320)) do
      -- (The resource on its ground; a goal with none: the ground round home.)
      if resource and sources.tiles(e.surface, resource, {area = {box.left_top, box.right_bottom}, limit = 1})[1]
          or not resource and geometry.overlaps(box, geometry.box_around(home, 48)) then
        local d = util.distance(box.at, home)
        if not best or d < best_d then best, best_d = box, d end
      end
    end
    return best, resource
  end

  -- A goal whose job or block was refused for another force's gun (`guns`: MOVEMENT's no) waits for that gun to be gone.
  function M.block_on_guns(rec, goal, guns)
    M.block(rec, goal, "ENEMY_NEAR", {code = "gun_holds_off", gun = guns.words}, guns.by)
  end

  -- A goal stopped by the executor (e.g. nowhere to build), with a reason code.
  -- `text`: a reason, or its sentence. `gun`: {x, y} of another force's gun that a walk for it was refused for.
  function M.block(rec, goal, code, text, gun)
    local brought = type(text) == "table" and text.code == "bring_parts" and {because = text.because} -- (for M.restate_bill)
    text = words.say(text) -- (a reason or the sentence itself: kept as words, for the goal's status)
    local nest, resource
    if SITELESS[code] and goal.ground_taken ~= game.tick then nest, resource = nest_in_the_way(rec, goal) end
    if nest then
      local at = math.floor(nest.at.x) .. "," .. math.floor(nest.at.y)
      text = "an enemy " .. nest.enemy .. " at " .. at .. " holds " .. (resource and ("the " .. resource .. " by it") or "ground near home") ..
        ", and nothing is built within " .. math.floor((nest.right_bottom.x - nest.left_top.x) / 2) .. " tiles of it: destroy it (the clear tool there, or turrets), and it goes on by itself (" .. text .. ")"
      code = "ENEMY_NEAR"
    end
    -- (Short of materials while the fuel that would give more of them depends on itself (autopilot.machine_fuel): that is the reason too.)
    local c = rec.fuel_cycle
    if c and game.tick - c.tick < 3600 and (code == "NO_INGREDIENT" or code == "NO_MATERIAL" or code == "NO_SOURCE" or code == "NO_RECIPE") and not text:find("(cycle)", 1, true) then
      local tail = "; " .. words.say(c.text)
      text = select(2, M.stopped_text(code, text, tail))
      if brought then brought.tail = tail end
    end
    goal.trace[#goal.trace + 1] = "blocked: " .. code .. ": " .. text
    local short = code == "NO_INGREDIENT" and rec.unlock_short
    if not (short and short.tick == game.tick) then short = {} end
    M.blocked(goal, {{code = code, text = text, bill = short.bill,
      nest = gun and {x = gun.x, y = gun.y, gun = not gun.stands or nil, stands = gun.stands} or nest and {x = nest.at.x, y = nest.at.y, r = (nest.right_bottom.x - nest.left_top.x) / 2}}})
    goal.brought = code == "NO_INGREDIENT" and brought or nil
    -- (A search made again by itself that finds the same nothing isn't news.)
    local again = goal.wake and goal.wake.trying and goal.wake.code == code and goal.wake
    goal.wake = nil
    if WAKES[code] == "site" and rec.entity and rec.entity.valid then
      goal.wake = again and longer(rec, again) or {code = code, wait = SITE_WAIT, from = game.tick, stamp = ground_stamp(rec)}
    end
    if again then
      goal.finished = game.tick
      goal_kinds.release(goal)
    else finish(rec, goal, "BLOCKED", goal.reason) end
    end_work(rec.id, goal)
  end

  ---------------------------------------------------------------------------
  -- Which goals run

  -- Goals the engineer works on now: the owner's first, then keep-busy's own while it's on. Complete goals
  -- are kept running (their machines fed), but one that has made what a pile gave (`spent`).
  function M.runnable(rec, keep_busy)
    local out = {}
    if stopped.holds(rec, "goals") then return out end
    for _, origin in ipairs({"PLAYER", "AUTONOMOUS"}) do
      -- (Goals added to feed others, and those making what a farm's finite seeds need, go first: the rest use what they make.)
      for _, first in ipairs({true, false}) do
        for _, goal in ipairs(M.here(rec)) do
          if goal.origin == origin and (goal.status == "ACTIVE" or goal.status == "COMPLETE") and not goal.spent and (goal.for_farm == true or M.is_supply(goal)) == first
            and (origin == "PLAYER" or keep_busy) then
            out[#out + 1] = goal
          end
        end
      end
    end
    -- (Those that let the others on while they are fed and measured take turns: the one whose trip is longest ago first among them, and after a
    -- trip of any of them all the others.)
    local slow, last = {}, false
    for i, goal in ipairs(out) do
      if goal.status == "ACTIVE" and goal.origin == "AUTONOMOUS" and M.built_up(goal) then
        slow[#slow + 1] = {goal = goal, i = i, at = goal.turn_at or 0}
        last = last or goal.id == rec.goal_turn
      end
    end
    local places = {}
    for k, x in ipairs(slow) do places[k] = x.i end
    if last then
      for k = #slow, 1, -1 do table.remove(out, places[k]) end
      for k = 1, #slow do places[k] = #out + k end
    end
    table.sort(slow, function(a, b) if a.at ~= b.at then return a.at < b.at end return a.i < b.i end)
    for k, x in ipairs(slow) do out[places[k]] = x.goal end
    return out
  end

  -- Whether the goal's machines all stand and run: it is done, or only measured still (`lets_on`: a good minute, or slow for long; for good,
  -- when it never keeps its rate). An ACTIVE one that isn't is being built (M.building). Every "still to come?" and "made here already?" asks these.
  function M.built_up(goal)
    return goal.status == "COMPLETE" or goal.status == "ACTIVE" and goal.lets_on == true and (goal.block or goal.outpost or {}).placed == true
  end

  function M.building(goal) return goal.status == "ACTIVE" and not M.built_up(goal) end

  -- Whether the goal runs: being built, measured or done, not paused, blocked or cancelled.
  function M.running(goal) return goal.status == "ACTIVE" or goal.status == "COMPLETE" end

  -- Whether its column stood once, so that what is built of it now is put back: one that runs, or that lost a part before it was measured or
  -- while it is blocked. Nothing is torn down for that, and it isn't growth.
  function M.stood(goal)
    return M.built_up(goal) or (goal.status == "ACTIVE" or goal.status == "BLOCKED") and goal.lost == true and goal.block ~= nil and goal.block.placed == true
  end

  -- The blocked goals here whose column lost a part: it is put back whatever the goal waits for. (A kind with steps of its own, a fluid line
  -- and a block on the bus see to theirs. One stopped for a plan that can't stand, or a part that never stays, waits for its resume.)
  function M.hurt(rec, keep_busy)
    local out = {}
    if stopped.holds(rec, "goals") then return out end
    for _, goal in ipairs(M.here(rec)) do
      if goal.status == "BLOCKED" and M.stood(goal) and not (goal.fluid or goal.hung or goal_kinds.of(goal).decide or M.blocked_by(goal, "LAYOUT_CONFLICT"))
          and (goal.origin == "PLAYER" or keep_busy) then out[#out + 1] = goal end
    end
    return out
  end

  -- Whether it gives its rate as last measured: made here already. (Built up is no more than that: one that gives nothing or far too
  -- little is the goal to look at when somebody wants more, not one to build a second beside.)
  function M.gives(goal)
    if goal.status == "COMPLETE" then return true end
    return M.built_up(goal) and (goal.tasks[#goal.tasks].measured or 0) >= shared.VERIFY_SHARE * goal.rate
  end

  -- Whether it was slow for long and still is: no more is coming from it. (Until then a bad minute may be a chest that fills.)
  function M.slow(goal) return goal.status == "ACTIVE" and M.built_up(goal) and (goal.told or {}).slow == true end

  -- Built or taken up anew: what was measured of it says nothing any more. (That it ran once still holds: its column is repaired.)
  function M.measured_anew(goal)
    goal.samples, goal.up_since = {}, nil
    M.over(goal, "slow")
    for _, t in ipairs(goal.tasks) do
      if t.kind == "VERIFY" then t.status, t.measured, t.over = "BLOCKED", nil, nil end
    end
  end

  -- Whether a goal still has work beyond keeping its machines fed.
  function M.has_work(rec, keep_busy)
    for _, goal in ipairs(M.runnable(rec, keep_busy)) do
      if M.building(goal) then return true end
    end
    return false
  end

  function M.any_player_goal(rec)
    for _, goal in ipairs(M.here(rec)) do
      if goal.origin == "PLAYER" and (goal.status == "ACTIVE" or goal.status == "COMPLETE") then return true end
    end
    return false
  end

  -- (A kind with a measure of its own, and a block on the bus, see to theirs.)
  local function runs_anew(goal)
    if not (goal.hung or goal_kinds.of(goal).measures_itself) then M.measured_anew(goal) end
  end

  -- A standing goal is taken up again or cancelled only here (`id`: its engineer's).
  -- Taken up: a paused one where it was paused, any other ACTIVE, its reason and the wait for the next look dropped.
  function M.take_up(id, goal)
    -- (Paused while it was blocked: blocked again as it was, for the caller to ask about like any blocked one.)
    if goal.paused_from == "BLOCKED" then return M.come_back(id, goal) end
    local paused = goal.status == "PAUSED" or goal.status == "PAUSED_BY_OWNER"
    -- (Paused over a part a player took out, and told to go on: it is wanted back.)
    if goal.status == "PAUSED_BY_OWNER" then parts.restore(goal) end
    goal.bill = not goal.blockers and goal.bill or nil for _, b in ipairs(goal.blockers or {}) do goal.bill = goal.bill or b.bill end -- (crafts_spoken)
    goal.status, goal.paused_from, goal.reason, goal.brought, goal.blockers, goal.evaluated = paused and goal.paused_from or "ACTIVE", nil, nil, nil, nil, nil
    goal.paused_by, goal.wake, goal.ground_taken, goal.ground = nil, nil, nil, nil
    if goal.status == "ACTIVE" then runs_anew(goal) end
    M.touch(goal, id)
  end

  -- A paused goal that comes back by itself (the block that stood in for it is gone, keep-busy is on again): as it was, a
  -- blocked one with its reason and blockers.
  function M.come_back(id, goal)
    if goal.status == "PAUSED_BY_OWNER" then parts.restore(goal) end
    goal.status, goal.paused_from, goal.paused_by = goal.paused_from or "ACTIVE", nil, nil
    if goal.status == "ACTIVE" then runs_anew(goal) end
    M.touch(goal, id)
  end

  -- The owner asked for a goal that stands already: a paused one goes on, and what a player had taken out of it is
  -- wanted again.
  function M.asked_again(id, goal)
    local paused = goal.status == "PAUSED" or goal.status == "PAUSED_BY_OWNER"
    if parts.removed(goal) > 0 then parts.restore(goal) end
    if not paused then return end
    local blocked = goal.paused_from == "BLOCKED"
    M.take_up(id, goal)
    if blocked then M.resume_blocked(storage.engineers[id], goal) end
  end

  -- Whether blocked `goal` has something to go on with: a part of it stands, or a player took one out (wanted back when it
  -- is asked for), and what stands can still make its item (its drills aren't out of ore).
  function M.holds(goal)
    return (parts.stands(goal) or parts.removed(goal) > 0) and not M.blocked_by(goal, "MINED_OUT") and mined_out.again(goal) ~= true
  end

  -- A blocked goal asked for again that has something to go on with does, as it stands, never a second one beside it.
  -- Whether it did.
  function M.go_on(rec, goal)
    if goal.status ~= "BLOCKED" or not M.holds(goal) then return false end
    local resume = goal_kinds.of(goal).resume
    if resume then
      if not resume(goal) then return false end
    -- (A plan that can't stand is never gone on with as it is: what `goal resume` does of one, cells_upkeep's.)
    elseif M.blocked_by(goal, "LAYOUT_CONFLICT") then M.resume_conflict(rec, goal) end
    M.asked_again(rec.id, goal)
    M.take_up(rec.id, goal)
    goal.awaits, goal.seen_outside = nil, nil
    return true
  end

  -- Cancelled: to be planned anew, or (`replaced`) because another takes its place. A farm lets go of its tower.
  function M.cancel(id, goal, replaced)
    goal.status = "CANCELLED"
    if replaced then goal.replaced = true end
    M.touch(goal, id)
    goal_kinds.release(goal)
    parts.forget(goal)
    end_work(id, goal)
  end

  -- Paused (or `status`, PAUSED_BY_OWNER): taken up again where it was (M.take_up). A farm lets go of its tower. `by`: who
  -- did, kept on the goal: "autopilot" (its switch, a block on the bus), else a player (a save without it too).
  function M.pause(id, goal, status, by)
    if goal.status == "PAUSED" and not status then goal.paused_by = by or "player" return end -- (paused already: by whom changes)
    goal.paused_from, goal.status, goal.paused_by = goal.status, status or "PAUSED", by or "player"
    goal_kinds.release(goal)
    end_work(id, goal)
  end

  -- Keep-busy changed: its own goals pause when it's off, and those it paused carry on when it's on again.
  function M.keep_busy_changed(rec, on)
    for _, goal in ipairs(ledger.book(rec.id).list) do
      if goal.origin == "AUTONOMOUS" then
        if not on and (goal.status == "ACTIVE" or goal.status == "COMPLETE" or goal.status == "BLOCKED") then
          M.pause(rec.id, goal, nil, "autopilot")
        elseif on and goal.status == "PAUSED" and goal.paused_by == "autopilot" and not goal.superseded then
          M.come_back(rec.id, goal)
        end
      end
    end
  end

  -- A save from before pauses noted who made them (on_configuration_changed): keep-busy's own, with its switch off or a
  -- block standing in for it, were paused by the autopilot; every other one by a player.
  function M.migrate_pauses()
    for _, id in ipairs(sorted.keys(storage.engineers)) do
      for _, goal in ipairs(ledger.book(id).list) do
        if goal.status == "PAUSED" and not goal.paused_by then
          local switched = goal.origin == "AUTONOMOUS" and (goal.superseded or not (storage.keep_busy or {})[id])
          goal.paused_by = switched and "autopilot" or "player"
        end
      end
    end
  end

  -- A column an earlier build stopped for something on a lost part's spot goes on with its other parts (on_configuration_changed).
  function M.unstop_columns()
    for _, id in ipairs(sorted.keys(storage.engineers)) do
      for _, goal in ipairs(ledger.book(id).list) do
        if goal.was_complete then
          if goal.status == "BLOCKED" then
            goal.status, goal.reason, goal.blockers, goal.wake, goal.ground_taken, goal.parts_checked = "COMPLETE", nil, nil, nil, nil, nil
            M.touch(goal, id)
          elseif goal.paused_from == "BLOCKED" then goal.paused_from = "COMPLETE" end
          goal.was_complete = nil
        end
      end
    end
  end

  -- The owner said stop: their goals pause too (the goal tool resumes them). Keep-busy's own are paused as its switch,
  -- which stop turns off, pauses them.
  function M.pause_all(rec)
    for _, goal in ipairs(ledger.book(rec.id).list) do
      -- (A blocked one too, or it would set out by itself once what it waits for is there.)
      if goal.status == "ACTIVE" or goal.status == "COMPLETE" or goal.status == "BLOCKED" then
        M.pause(rec.id, goal, nil, goal.origin == "AUTONOMOUS" and "autopilot" or "player")
      end
    end
  end

  -- A goal stopped by jobs that kept failing (a tree in the way, say) is picked up again where it was after
  -- this long, a few times: it keeps its place (and its slot on the bus) instead of being planned anew.
  local RETRIES = 3

  -- Takes a goal blocked by failing jobs up again where it was, when its time has come. False when it hasn't.
  local function revive(rec, goal)
    if not (goal.status == "BLOCKED" and M.blocked_by(goal, "EXECUTOR_ERROR")
        and (goal.retries or 0) < RETRIES and game.tick - (goal.finished or 0) >= util.RETRY_TICKS) then return false end
    goal.retries = (goal.retries or 0) + 1
    goal.trace[#goal.trace + 1] = "trying again (" .. goal.retries .. " of " .. RETRIES .. ")"
    M.take_up(rec.id, goal)
    return true
  end

  -- Planning a goal for `item` raised: keep-busy takes the ones after it for a while (next_autonomous), then tries again.
  function M.pass_over(rec, item)
    local book = ledger.book(rec.id)
    book.passed = book.passed or {}
    book.passed[item] = game.tick + util.RETRY_TICKS
  end

  -- Whether some recipe makes `pack` on `surface`: one made only elsewhere is that planet's to automate.
  local function made_on(pack, surface)
    for _, name in ipairs(core_proto.recipes_making(pack)) do
      local recipe = prototypes.recipe[name]
      if not recipe.hidden and core_proto.surface_ok(recipe, surface) then return true end
    end
    return false
  end

  -- Keep-busy's next goal on this planet: the first science pack of the ladder it has no machine making yet. Nil when there's
  -- nothing left it can plan (a blocked goal isn't tried again until keep-busy is turned on again, except
  -- one blocked by failing jobs, which carries on after a while).
  -- With `on_bus` (the main bus is up), a pack counts as made only by a goal's machines (packs made by the
  -- build order's red science don't reach the bus's labs), and the mall comes after green science.
  -- With `wait_for_bus` (no bus yet, but one is on its way), only one goal gets machines the engineer feeds
  -- by hand: the rest wait for the bus (true as the second result when that's why there's none). The third
  -- result is a blocked goal just taken up again.
  function M.next_autonomous(rec, on_bus, wait_for_bus)
    local here = M.here(rec)
    -- (Even while another is under way: a blocked bus goal may be what the rest wait on.)
    for _, goal in ipairs(here) do
      if goal.origin == "AUTONOMOUS" and revive(rec, goal) then return nil, nil, goal end
    end
    for _, goal in ipairs(here) do
      -- (A block on the bus being built, what one stands in for and what a player paused hold nothing else up, nor does one whose machines
      -- all stand and that is only measured, or has been slow for long: goals_measure.)
      if goal.origin == "AUTONOMOUS" and (M.building(goal) or goal.status == "PAUSED" and goal.paused_by == "autopilot" and goal.paused_from ~= "BLOCKED") and not (goal.hung or goal.superseded) then
        return nil
      end
    end
    if wait_for_bus then
      for _, goal in ipairs(here) do
        if goal.block and not goal.block.bus and goal.status ~= "CANCELLED"
            and not (goal.status == "PAUSED" and goal.paused_by ~= "autopilot" and goal.paused_from ~= "BLOCKED") then
          return nil, true
        end
      end
    end
    for _, pack in ipairs(ladder()) do
      local made
      if pack == "mall" then made = not on_bus -- (only once plates come by belt)
      elseif on_bus then
        made = false
        for _, goal in ipairs(here) do
          if goal.item == pack and goal.block and goal.status ~= "CANCELLED" then made = true end
        end
      else made = #cells_of(rec, pack) > 0 end
      if (pack == "mall" or made_on(pack, rec.entity.surface)) and not made and game.tick >= ((ledger.book(rec.id).passed or {})[pack] or 0) then
        local tried = false
        for _, goal in ipairs(here) do
          -- (A goal the owner cancelled here is never planned again, the way autopilot_routes' automate does.)
          if goal.item == pack and (goal.status ~= "CANCELLED" or goal.owner_cancelled) then tried = true end
        end
        if not tried then return pack end
      end
    end
  end

  -- A blocked goal whose reason research or the world can change (WAKES, above) is planned again: when the force finishes
  -- research (M.research_changed) and every util.RETRY_TICKS, a site search further apart. Paused and cancelled goals are
  -- left alone. A goal that plans now keeps its id and goes ACTIVE (`M.on_unblocked`), with what stands of it; one still
  -- blocked just takes the new reason. (NO_MATERIAL / NO_INGREDIENT: a farm goal for the plant product it ran out of can
  -- answer them, and planning adds one, see wild_short.)
  -- One such reason is enough, a trip to another planet listed beside it or not; only the trip alone, with nothing the owner could bring
  -- instead, is final. The reasons are `goal.blockers` (M.blocked).

  -- One blocked goal is planned again a call, and it takes its turn (util.turn) and a share of the tick's planning budget: after research
  -- every engineer asks at once.
  M.REPLAN_UNITS = 16

  -- Whether `bill` ({[item] = how many}) can be had by engineer `rec`, for a goal or one of its steps: the world gives each item
  -- (reach.makeable: what could be made here), or `gathers(rec, rest)` says the engineer can get the rest with what it holds and
  -- what there is to take and dig. THE question for a goal, asked when it blocks and again before it is planned again. `gathers`:
  -- autopilot's H.gathers (jobs.bill_lacks: down the hand recipes, held parts and plates counted, then ore), handed in by callers
  -- in auto/, which alone knows that. `center` defaults to home; `ctx`: reach's context, kept by a caller that asks again.
  function M.can_have(rec, bill, gathers, center, ctx)
    local e = rec.entity
    center, ctx = center or locate.home(rec), ctx or {}
    ctx.world = ctx.world or reach.context(e.force, e.surface, center)
    ctx.world.farmed = ctx.world.farmed or M.farmed_items(rec)
    local rest = {}
    for _, item in ipairs(sorted.keys(bill)) do
      if not reach.makeable(ctx.world, item) then rest[item] = bill[item] end
    end
    return not next(rest) or gathers(rec, rest)
  end

  -- Blocked for parts: `why`, and what of `bill` isn't held now.
  function M.block_bill(rec, goal, why, bill)
    local short = M.short_of(rec, bill)
    rec.unlock_short = {bill = bill, tick = game.tick}
    M.block(rec, goal, "NO_INGREDIENT", {code = "bring_parts", because = why, parts = short})
  end

  -- A blocked goal whose kind says it can go on as it stands (`again`: an empty farm with a seed to be had) is taken up. Whether it was.
  function M.take_again(rec, goal, gathers)
    if goal.status ~= "BLOCKED" or goal.surface ~= rec.entity.surface.name then return false end
    local again = goal_kinds.of(goal).again
    -- (A column that stands and was dark: its machines are on power again.)
    local lit = false
    if M.blocked_by(goal, "INSUFFICIENT_POWER") then
      local n, dark = M.column_power(rec.entity.surface, goal.block)
      lit = n > 0 and not dark
    end
    -- (Held for a gun that is gone: it goes on as it stands, nothing planned anew.)
    local held = goal.blockers and goal.blockers[1] and goal.blockers[1].nest
    local clear = held and (held.gun and not enemies.gun_at(rec.entity.surface, rec.entity.force, held)
      or held.stands and not enemies.stands_at(rec.entity.surface, rec.entity.force, held))
    -- (Blocked for parts that can be had now: the plan they were billed by goes on, so what was asked for is enough; a new one could
    -- take one more. With part of it standing, always; with nothing standing, while its ground is free.)
    -- (What is still missing for what still has to go up, asked anew: the parts themselves, what they're made of, or some of each.)
    local billed = false
    for _, b in ipairs(gathers and goal.blockers or {}) do
      billed = billed or b.code == "NO_INGREDIENT" and b.bill ~= nil and M.can_have(rec, M.parts_left(rec, goal) or b.bill, gathers)
    end
    if not (lit or clear or M.ground_free(rec, goal) or billed and (parts.stands(goal) or M.plan_fits(rec, goal)) or again and again(rec, goal, M)) then return false end
    M.take_up(rec.id, goal)
    goal.awaits, goal.seen_outside = nil, nil
    goal.trace[#goal.trace + 1] = "taken up again: what it was blocked for is there"
    if M.on_unblocked then M.on_unblocked(rec, goal) end
    return true
  end

  -- Whether the nest a goal was blocked for (`n`: where, and the reach it had) still holds as much. Asked past the kept boxes,
  -- which are dropped once it doesn't, so that the plan made next sees the same.
  local function nest_holds(rec, goal, n)
    local surface = game.surfaces[goal.surface]
    if n.gun then return surface ~= nil and enemies.gun_at(surface, rec.entity.force, n) end
    if n.stands then return surface ~= nil and enemies.stands_at(surface, rec.entity.force, n) end
    local base = surface and enemies.enemy_bases(surface, n, 1, rec.entity.force)[1]
    if base and base.reach > n.r - 0.5 then return true end
    enemies.forget_ground()
    return false
  end

  -- Whether a blocked goal's site may be searched for again: its pause is over and something changed since. (A block from
  -- a save before the pause was kept, or from the plan itself: its pause began when it was blocked.)
  local function site_due(rec, goal, code)
    goal.wake = goal.wake or {code = code, wait = SITE_WAIT, from = goal.finished or 0}
    return game.tick - goal.wake.from >= goal.wake.wait and goal.wake.stamp ~= ground_stamp(rec)
  end

  local function replannable(rec, goal, gathers)
    if goal.status ~= "BLOCKED" or goal_kinds.of(goal).not_again or goal.lost_outside then return false end
    -- (What a player took out stays out: with nothing else of it standing it isn't built anew somewhere else by itself.)
    if parts.removed(goal) > 0 and not parts.stands(goal) then return false end
    if goal.old_plan and not parts.stands(goal) then return true end
    -- One of those in the way, or a trip the owner could spare it by bringing something: only space travel alone is final.
    local site
    for _, b in ipairs(goal.blockers or {}) do
      if b.nest then return not nest_holds(rec, goal, b.nest) end
      -- (Blocked for want of what still can't be had, `b.bill`: planned again it would only be refused again. A block saved
      -- before the bill was kept names one item, `b.item`.)
      local bill = b.bill and M.parts_left(rec, goal) or b.bill or b.item and {[b.item] = 1}
      if bill and not M.can_have(rec, bill, gathers) then
        M.restate_bill(rec, goal, bill)
        return false
      end
      if WAKES[b.code] == "site" then site = b.code
      elseif WAKES[b.code] or b.bring then return true end
    end
    return site ~= nil and site_due(rec, goal, site)
  end

  local replan
  -- A blocked goal a player or the model says to go on with: never refused. With something of it standing it goes on; with
  -- nothing it is looked at now: the plan it has while that fits, else a new one. Parts it can't get are said as short today.
  function M.resume_blocked(rec, goal, gathers)
    if goal.status ~= "BLOCKED" or M.go_on(rec, goal) then return end
    local kind = goal_kinds.of(goal)
    if kind.resume then
      if kind.resume(goal) then M.take_up(rec.id, goal) end
      return
    end
    if M.blocked_by(goal, "LAYOUT_CONFLICT") then return M.resume_conflict(rec, goal) end
    if not (kind.not_again or goal.surface ~= rec.entity.surface.name or M.plan_fits(rec, goal) and not goal.old_plan) then
      -- (A plan that takes more than this tick to make is made by the next pass, M.replan_tick.)
      if M.planned(rec, goal.item, goal.rate, goal.add_recipe) then return replan(rec, ledger.book(rec.id), goal, true) end
      goal.asked_anew = true
      ledger.book(rec.id).replan_at = 0
      return
    end
    for _, b in ipairs(goal.blockers or {}) do
      local bill = b.code == "NO_INGREDIENT" and b.bill and (M.parts_left(rec, goal) or b.bill)
      if bill and gathers and goal.surface == rec.entity.surface.name and not M.can_have(rec, bill, gathers) then
        -- (A blocker keeps no text of its own: what was waited for is the reason's, without its old list.)
        local why = goal.reason:gsub("^NO_INGREDIENT: ", ""):gsub("; bring .*$", "")
        return M.block_bill(rec, goal, why, bill)
      end
    end
    -- (One whose layout a change of mods dropped has no parts chosen: it waits for the pass on its own planet to plan it.)
    if not goal.kit and goal.surface ~= rec.entity.surface.name then return end
    M.take_up(rec.id, goal)
    goal.awaits, goal.seen_outside = nil, nil
  end

  function replan(rec, book, old, asked)
    -- (What stands of it stays its own: the goal is only set aside for the length of the plan, which says whether the way
    -- is open again.)
    local keep = parts.stands(old) and M.holds(old)
    local wake = old.wake
    local stale = old.old_plan
    old.old_plan = nil
    if keep then
      old.status = "CANCELLED"
      M.touch(old, rec.id)
    else M.cancel(rec.id, old) end
    local ok, new, dup
    if old.kind == "mall" then ok, new, dup = pcall(M.add_mall, rec, old.origin)
    else ok, new, dup = pcall(M.add, rec, old.item, old.rate, old.origin, old.add_recipe, old.add_tag) end
    -- (A refusal is util.fail's expected error and stays BLOCKED; anything else is a bug: still BLOCKED, but the game log keeps it.)
    if not ok then util.unexpected("goals.replan of " .. tostring(old.item), new) end
    local function drop(goal)
      for i = #book.list, 1, -1 do
        if book.list[i] == goal then M.take_out(rec.id, i) end
      end
    end
    if ok and new and not dup and new ~= old and new.status ~= "CANCELLED" then
      drop(new)
      if new.status == "BLOCKED" then
        new.status = "CANCELLED"
        M.touch(new, rec.id)
        old.status, old.reason, old.blockers, old.ask_owner, old.awaits, old.ground_taken = "BLOCKED", new.reason, new.blockers, new.ask_owner, new.awaits
        old.outside, old.short_of = new.outside, new.short_of
        -- (An old version's plan is given up even so: what the new one waits for is what it is built of.)
        if stale then old.block, old.kit = new.block, new.kit end
        -- (A player's asking doesn't lengthen the pause before the next look of its own.)
        if wake then old.wake = asked and wake or longer(rec, wake) end
        M.touch(old, rec.id)
        return
      end
      if keep then
        M.cancel(rec.id, new)
        old.status = "BLOCKED"
        M.take_up(rec.id, old)
        old.awaits, old.seen_outside, old.farm_fed = nil, nil, new.farm_fed or old.farm_fed
        old.trace[#old.trace + 1] = "taken up again: nothing blocks it now"
      else
        new.status = "CANCELLED"
        M.touch(new, rec.id) -- (unindexed under its own id)
        new.status = "ACTIVE"
        local id, created, site = old.id, old.created, old.site
        for k in pairs(old) do old[k] = nil end
        for k, v in pairs(new) do old[k] = v end
        old.id, old.created, old.site = id, created, old.site or site
        old.trace[#old.trace + 1] = "planned again: nothing blocks it now"
        M.touch(old, rec.id)
      end
      -- (A site search is still to come: it is said once it has found one, M.note_waiting.)
      if wake then old.wake = {code = wake.code, wait = wake.wait, trying = true}
      elseif M.on_unblocked then M.on_unblocked(rec, old) end
      return
    end
    if ok and new and new ~= old and dup == false then drop(new) end
    old.status = "BLOCKED"
    if wake then old.wake = asked and wake or longer(rec, wake) end
    M.touch(old, rec.id)
  end

  -- control.lua's on_research_finished: every blocked goal is looked at again, a few a call (M.replan_tick).
  function M.research_changed()
    for _, id in ipairs(ledger.owners()) do ledger.book(id).replan_at = 0 end
  end

  -- Something a blocked goal of `rec`'s waits for is here: its goals are looked at again, with no plan made from before.
  function M.replan_now(rec, book)
    book.replan_at = 0
    M.drop_plans(rec)
  end

  -- What a goal names that the game no longer has (core/gone.lua), or nil.
  local function gone_in(goal)
    for _, t in ipairs(goal.tasks or {}) do
      if t.kind == "RESEARCH" and not prototypes.technology[t.target] then return t.target end
    end
    return gone.named(goal)
  end

  -- Nothing of the goal's layout is kept: what stands of it, if anything, stays on the map.
  local function let_go(goal)
    goal_kinds.release(goal)
    parts.forget(goal)
    for _, key in ipairs({"block", "farm", "outpost", "line", "fluid", "kit", "recycle", "recipe", "add_recipe", "alternatives", "harvests", "awaits", "short_of", "outside",
        "column_search", "fluid_search", "fluid_cache", "row_retries", "full", "parts", "parts_news", "waiting", "failed"}) do goal[key] = nil end
    goal.tasks = {}
  end

  -- After a change of mods: a goal that names something gone keeps nothing of its layout (what stands of it stays on the map) and is blocked
  -- with the reason. When its own item is still there it is planned anew by the next pass (NOT_MADE), else it is over (`goal.gone`).
  function M.forget_missing()
    for _, id in ipairs(util.engineer_order()) do
      local rec, book = storage.engineers[id], ledger.book(id)
      for _, goal in ipairs(book.list) do
        local name = not goal.gone and gone_in(goal)
        if name then
          local ended = goal.item ~= "mall" and gone.is(goal.item)
          let_go(goal)
          goal.gone = ended and goal.item or nil
          if goal.status ~= "CANCELLED" then
            M.block(rec, goal, ended and "GONE" or "NOT_MADE", {code = "gone_from_game", name = name, replanned = not ended})
          end
          M.touch(goal, id)
          book.replan_at = 0
        end
      end
    end
  end

  -- A surface deleted or cleared: nothing of its goals stands any more. They end with the reason (auto/autopilot tells the owner).
  function M.forget_surface(_, name)
    for _, id in ipairs(util.engineer_order()) do
      for _, goal in ipairs(ledger.book(id).list) do
        if goal.surface == name then
          let_go(goal)
          if goal.status ~= "CANCELLED" then
            goal.reason = words.say({code = "surface_gone", name = name})
            goal.trace[#goal.trace + 1] = "ended: " .. goal.reason
            goal.status = "CANCELLED"
          end
          M.touch(goal, id)
        end
      end
    end
  end

  -- Cancelled goals that hold nothing are forgotten after PRUNE_TICKS (most passes walk the whole ledger): not one with a block, a farm,
  -- an outpost or a chest of its own, one the owner cancelled, one keep-busy replaced or a scale goal (its index counts), nor one another
  -- goal names.
  M.PRUNE_TICKS, M.PRUNE_EVERY = 5 * 3600, 1800

  function M.prune(rec, book)
    local named = {}
    for _, goal in ipairs(book.list) do
      for _, id in pairs(goal.farm_fed or {}) do named[id] = true end
      if goal.farm and goal.farm.seed_goal then named[goal.farm.seed_goal] = true end
    end
    for i = #book.list, 1, -1 do
      local goal = book.list[i]
      local holds = goal_kinds.of(goal).holds
      if goal.status == "CANCELLED" and not (goal.owner_cancelled or goal.replaced or goal.tag or goal.add_tag or goal.block or named[goal.id]
          or (holds and holds(goal))) then
        goal.cancelled_at = goal.cancelled_at or game.tick
        if game.tick - goal.cancelled_at >= M.PRUNE_TICKS then
          M.touch(goal, rec.id)
          M.take_out(rec.id, i)
        end
      elseif goal.status ~= "CANCELLED" then
        goal.cancelled_at = nil
      end
    end
  end

  -- Called every 30 ticks for each engineer: a pass over the ledger is due (`replan_at` reached), a few goals a call.
  function M.replan_tick(rec, gathers)
    local book = ledger.peek(rec.id)
    if not book or not (rec.entity and rec.entity.valid) then return end
    -- (Its team, as its goals name it: another one after its owner changed theirs and it came back to life in that.)
    local team = rec.entity.force.name
    if book.team ~= team then
      for _, goal in ipairs(book.list) do goal.force = goal.force and team end
      book.team = team
    end
    if M.outside then M.outside.watch(rec, book) end
    -- (Not during a pass: its cursor counts places in the list.)
    if not book.replan_cursor and game.tick >= (book.prune_at or 0) then
      book.prune_at = game.tick + M.PRUNE_EVERY
      M.prune(rec, book)
    end
    if not book.replan_cursor then
      if game.tick < (book.replan_at or util.RETRY_TICKS) then return end
      book.replan_cursor, book.replan_at = 1, game.tick
    end
    while book.replan_cursor <= #book.list do
      local goal = book.list[book.replan_cursor]
      -- (The owner's and the model's: keep-busy's own are taken up by next_autonomous.)
      if goal.origin ~= "AUTONOMOUS" then revive(rec, goal) end
      M.take_again(rec, goal, gathers)
      -- (Only the goals of the surface it stands on: planning again from another planet would move the goal there.)
      local asked = goal.asked_anew and goal.status == "BLOCKED"
      if (asked or replannable(rec, goal, gathers)) and goal.surface == rec.entity.surface.name and (not goal.force or goal.force == team) then
        if not M.planned(rec, goal.item, goal.rate, goal.add_recipe) then return end
        if not util.turn(rec.id .. ":replan", nil, util.budget_left() >= M.REPLAN_UNITS) then return end
        util.take(M.REPLAN_UNITS)
        book.replan_cursor = book.replan_cursor + 1
        goal.asked_anew = nil
        replan(rec, book, goal, asked)
        -- (The list may have shrunk by one: the new goal added at its end is dropped, the old one kept in place.)
        break
      end
      book.replan_cursor = book.replan_cursor + 1
    end
    if book.replan_cursor > #book.list then
      book.replan_cursor = nil
      -- (Asked for again while this pass went on: what changed came too late for the goals before it.)
      if book.replan_at ~= 0 then book.replan_at = game.tick + util.RETRY_TICKS end
    end
  end

  -- Keep-busy's blocked goals, so turning it on again tries them again: one with something standing goes on with it, the
  -- rest are forgotten.
  function M.retry_blocked(rec)
    for _, goal in ipairs(ledger.book(rec.id).list) do
      if goal.origin == "AUTONOMOUS" and goal.status == "BLOCKED" then
        if M.holds(goal) then M.go_on(rec, goal) else M.cancel(rec.id, goal) end
      end
    end
  end
end

return P
