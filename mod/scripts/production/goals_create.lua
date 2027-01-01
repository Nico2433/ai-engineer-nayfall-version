-- Goal creation: M.add and M.add_mall.
-- Part of goals (facade): this file's functions are installed on the facade table by init(M, shared).

local rates = require("scripts.core.rates")
local rank = require("scripts.production.goals_rank")
local handcraft = require("scripts.core.handcraft")
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local sources = require("scripts.knowledge.sources")
local lines = require("scripts.production.lines")
local reach = require("scripts.knowledge.reach")
local imports = require("scripts.knowledge.imports")
local salvage = require("scripts.production.salvage")

local mined_out = require("scripts.production.mined_out")
local ledger = require("scripts.knowledge.goals_ledger")
local goal_kinds = require("scripts.knowledge.goal_kinds")
local copies = require("scripts.core.copy")
local P = {}

-- (Keep-busy's mall: many products, one goal.)
goal_kinds.add("products", {
  unsupplied = true, keeps_output = true, measures_itself = true,
  task = function(t)
    if t.target == "mall" then return "check every mall item comes out" .. (t.measured and (", " .. t.measured .. " so far") or "") end
  end,
})

function P.init(M, shared)
  local DEFAULT_RATE = shared.DEFAULT_RATE
  local FARM_HORIZON = shared.FARM_HORIZON
  local IMPORT_MINUTES = shared.IMPORT_MINUTES
  local MALL_RATE = shared.MALL_RATE
  local add_farm = shared.add_farm
  local add_recycle = shared.add_recycle
  local append_unique = shared.append_unique
  local electric = shared.electric
  local kit_items = shared.kit_items
  local recycler_blocker = shared.recycler_blocker
  local tank_item = shared.tank_item
  local tasks_for = shared.tasks_for
  local unlock_research = shared.unlock_research
  local space_tech = rank.space_tech

  -- What the base supplies by smelting a plant's product by hand (Obsidiax's plates from rock bacteria) whose wild plants near home wouldn't
  -- cover PLANT_HORIZON of the plan's rate, as resolve checks the raws it plans itself: {{item = the product, rate = a minute}}.
  local function wild_short(g, p)
    local out = {}
    if not g.rctx then return out end
    for _, r in ipairs(p.raw) do
      if r.supplied and not r.fluid then
        local best, best_y = sources.best_smelt(r.item, function(rc)
          return g.enabled(rc.name) and g.surface_ok(rc.name) and g.source(rc.ingredients[1].name) ~= nil
        end)
        local src = best and g.source(best.ingredients[1].name)
        if src and src.plant then
          local ing = best.ingredients[1].name
          local per_plant = math.max(sources.yield(src.entity, ing), 0.01)
          local rate = r.rate / best_y
          local needed = math.max(1, math.ceil(rate / 60 * FARM_HORIZON / per_plant))
          local have = sources.count_near(g.rctx.surface, "plants:" .. src.entity, {src.entity}, g.rctx.center, needed)
          out[#out + 1] = {item = ing, rate = rate, entity = src.entity, short = have < needed}
        end
      end
    end
    -- A raw item that is hand-fed from living things, not mined: its resource can't be mined by hand (Lignumis's deep gold patch), the
    -- engineer takes it off wild plants or trees (the stromatolites give gold-ore and bacteria that spoil into it) and a farm of the plant
    -- that gives it (or what spoils into it) is the other way. The wild ones near home count against the rate over FARM_HORIZON.
    for _, r in ipairs(p.raw) do
      local src = r.source
      if not r.supplied and not r.fluid and src and src.kind == "mine" and prototypes.item[r.item] and M.farm_item(r.item) then
        local by_hand = false
        for _, s in ipairs(sources.of(r.item)) do
          if s.name == src.entity and s.hand then by_hand = true end
        end
        -- (The living wild sources of it: the entity the engineer mines for it or for what spoils into it, one kind, by name.)
        local living, per_plant = nil, 0
        if not by_hand then
          local pres = {r.item}
          for _, pre in ipairs(sources.spoils_into(r.item)) do pres[#pres + 1] = pre end
          for _, s in ipairs(sources.of(r.item)) do
            local ty = s.hand and not s.resource and prototypes.entity[s.name].type
            if ty == "tree" or ty == "plant" then living = living or s.name end
          end
          for _, pre in ipairs(sources.spoils_into(r.item)) do
            for _, s in ipairs(sources.of(pre)) do
              local ty = s.hand and not s.resource and prototypes.entity[s.name].type
              if (ty == "tree" or ty == "plant") and not living then living = s.name end
            end
          end
          for _, x in ipairs(pres) do per_plant = per_plant + (living and sources.yield(living, x) or 0) end
        end
        if living and per_plant > 0 then
          local needed = math.max(1, math.ceil(r.rate / 60 * FARM_HORIZON / per_plant))
          local have = sources.count_near(g.rctx.surface, "plants:" .. living, {living}, g.rctx.center, needed)
          out[#out + 1] = {item = r.item, rate = r.rate, entity = living, short = have < needed}
        end
      end
    end
    return out
  end

  -- Whether the goal is made with `recipe`, for its item or a part.
  local function uses(goal, recipe)
    if goal.recipe == recipe or goal.add_recipe == recipe then return true end
    for _, t in ipairs(goal.tasks) do
      if t.kind == "BUILD" and t.target == recipe then return true end
    end
    return false
  end

  -- Whether a goal of engineer `id`'s was planned this tick: the costly part of a decision, so keep-busy leaves the rest for its next one.
  function M.planned_now(id) return (ledger.peek(id) or {}).planned_at == game.tick end

  -- Whether `goal` is what an asking for `rate` gets. A blocked one that was asked for (`asked`) goes on with what stands of
  -- it (M.go_on); else it is cancelled, to be planned anew: the world may have changed. So is one whose drills are all dry.
  -- One whose drills with ore are too few, asked for, stays (mined_out.again: `beside[1]` says what it still gives to the
  -- answer of the one planned beside it).
  local function stands(rec, goal, asked, rate, beside)
    if goal.succeeded then return false end
    if goal.status == "BLOCKED" then
      if asked and M.go_on(rec, goal) then return true end
      M.cancel(rec.id, goal)
      return false
    end
    local again = mined_out.again(goal, asked, rate)
    if again == true then M.cancel(rec.id, goal)
    elseif again then goal.succeeded, beside[1] = true, again end
    return not again
  end

  -- The goal of `book` with `key` that stands. Only a player's or the model's asking just now (`asked`) puts it back,
  -- resumes it, plans it anew or makes it theirs; for any other need it is left exactly as it is (but keep-busy may plan
  -- its own anew, one with nothing built).
  local function standing(rec, book, key, origin, asked, rate, beside)
    for _, goal in ipairs(book.list) do
      if goal.key == key and goal.status ~= "CANCELLED" and not goal.succeeded then
        if not asked and not (origin == "AUTONOMOUS" and goal.origin == "AUTONOMOUS" and not M.holds(goal)) then return goal end
        if stands(rec, goal, asked, rate, beside) then
          if asked then M.asked_again(rec.id, goal); goal.origin = "PLAYER" end
          return goal
        end
      end
    end
  end

  -- Why a goal is made beside `other`, which makes `item` too: said once, by whoever added it.
  local function left_alone(other, item)
    local how = other.status == "BLOCKED" and "blocked" or other.paused_by == "autopilot" and "paused" or "paused by you"
    return other.id .. " makes " .. item .. " but is " .. how .. ", so this gets its own" ..
      (how == "blocked" and "" or ("; resume " .. other.id .. " to use that instead"))
  end

  -- Blocked recycle goals for `item` here with nothing built, let go: the one about to be added takes their place.
  local function let_go_recycle(rec, book, item)
    for _, goal in ipairs(book.list) do
      if goal.recycle and goal.status == "BLOCKED" and goal.surface == rec.entity.surface.name and goal.item == item and not M.holds(goal) then
        M.cancel(rec.id, goal)
      end
    end
  end

  -- Plan `p` of a goal for `item` counting on what other goals make, as M.share_parts gives it. `again` plans it with another set supplied.
  function M.with_given(rec, item, p, supplied, again)
    -- A recipe taking a fluid and items (concrete): the items another goal's output chest gives count as supplied (a proven
    -- supply: its chest is fed by that goal's machines), so the plan has no recipe for them here. Planned again with them.
    local wanted = {}
    for _, entry in ipairs(p.recipes) do
      if entry.fluid and (entry.items_in or 0) > 0 then
        for _, it in ipairs(entry.items_list or {}) do wanted[#wanted + 1] = it.name end
      end
    end
    if #wanted > 0 then
      local by_goal = M.suppliers(rec.entity.surface.name, rec.id)
      local more = {}
      for k in pairs(supplied) do more[k] = true end
      local any = false
      for _, name in ipairs(wanted) do
        if by_goal[name] and name ~= item then more[name], any = true, true end
      end
      if any then p = again(more); supplied = more end
    end
    return M.share_parts(rec, item, p, supplied, again)
  end

  -- A part of `kit` that is made here by nobody and that nothing held or standing gives (`here`) is asked for (NEEDS_IMPORT).
  local function import_parts(g, force, kit, here, blockers)
    for _, part in ipairs(kit_items(kit)) do
      if handcraft.enabled_for(force, part) and not here(part) then
        local planets = g.elsewhere(part)
        blockers[#blockers + 1] = {code = "NEEDS_IMPORT", what = part, item = part, planets = planets, text = imports.ask_text(part, g.planet, "some", planets)}
      end
    end
  end

  -- (`asked`: a player or the model asked for it just now; not one of the engineer's own needs.) Returns the goal, whether
  -- it was there already and, for one made beside a paused or blocked goal for the same item, what to say of that.
  function M.add(rec, item, rate, origin, recipe, tag, asked)
    local e = rec.entity
    rate = rate or DEFAULT_RATE
    -- (`tag`: a stable identity of keep-busy's own extra goals for the same item and rate, so they never collapse into another goal with that rate.)
    local key = "automate:" .. item .. ":" .. rate .. ":" .. e.surface.name .. (recipe and (":" .. recipe) or "") .. (tag and ("#" .. tag) or "")
    local book = ledger.book(rec.id)
    book.planned_at = game.tick
    -- (Sources count around home, where the build order's mine jobs search from.)
    local home = locate.home(rec)
    -- A seed an enabled recipe makes here (or a recipe asked for): a goal for the seed itself, never the farm
    -- of what it grows, which is left alone. (The graph is made here only for a seed.)
    local seed_of = prototypes.item[item] and prototypes.item[item].plant_result
    local at_hand = M.fuel_at_hand(e, home)
    local g = seed_of and M.game_graph(e.force, e.surface, home, at_hand)
    local seed_made = false
    for _, name in ipairs(seed_of and g.producers(item) or {}) do
      if g.enabled(name) and g.surface_ok(name) then seed_made = true end
    end
    -- (An empty farm of it stands: asked again it answers the same, or is taken up if it can be seeded now. A farm of it
    -- blocked for something else, asked for, goes on with what stands.)
    for _, goal in ipairs(book.list) do
      if goal.farm and goal.item == item and goal.surface == e.surface.name and goal.status == "BLOCKED" then
        if M.blocked_by(goal, "NO_SEED") then
          if asked then goal.origin = "PLAYER" end
          return goal, M.take_again(rec, goal)
        elseif asked and M.go_on(rec, goal) then
          goal.origin = "PLAYER"
          return goal, true
        end
      end
    end
    -- (A farm of it, or of what its seed grows, already there.)
    for _, goal in ipairs(book.list) do
      if goal.farm and goal.surface == e.surface.name and goal.status ~= "CANCELLED" and goal.status ~= "BLOCKED"
          and (goal.item == item or (seed_of and not (recipe or seed_made) and goal.farm.plant == seed_of.name)) then
        if asked then M.asked_again(rec.id, goal); goal.origin = "PLAYER" end
        return goal, true
      end
    end
    -- (Keep-busy's own with something of it standing, still being built or blocked, is its goal for the item at whatever
    -- rate: never a second set. One with nothing built yet is sized anew as before.)
    if origin == "AUTONOMOUS" and not (asked or tag) then
      for _, goal in ipairs(book.list) do
        if goal.kind == "automate" and goal.item == item and goal.surface == e.surface.name and goal.origin == "AUTONOMOUS"
            and not (goal.succeeded or goal.key:find("#", 1, true))
            and (goal.status == "BLOCKED" or M.building(goal)) and M.holds(goal) then
          M.go_on(rec, goal, true)
          return goal, true
        end
      end
    end
    local beside = {}
    local had = standing(rec, book, key, origin, asked, rate, beside)
    if had then return had, true end
    -- Asked for again at another rate (or naming the recipe it already uses) while it's still being worked on, or built and short of its rate: that goal,
    -- never a second one. A blocked one goes on with what stands, or is planned again; keep-busy's own adds are left alone.
    -- For a need nobody asked for just now, one being worked on is counted on, and a paused or blocked one is left as it
    -- is: this one is made beside it.
    -- (Naming a recipe it doesn't use changes it: planned anew, as long as none of its machines stands.)
    local replaced, aside = {}, nil
    for _, goal in ipairs(origin == "PLAYER" and book.list or {}) do
      if (goal.kind == "automate" or goal.kind == "recycle") and goal.item == item and goal.surface == e.surface.name
          and goal.status ~= "CANCELLED" and not M.gives(goal) then
        if not asked then
          if goal.status == "ACTIVE" then return goal, true end
          aside = aside or goal
        elseif recipe and not uses(goal, recipe) then
          for _, t in ipairs(goal.tasks) do
            if t.kind == "BUILD" and ((t.built or 0) > 0 or t.status == "COMPLETE") then
              util.fail("Goal " .. goal.id .. " already has machines built with other recipes: cancel it, then add again with this recipe")
            end
          end
          replaced[#replaced + 1] = goal
        elseif stands(rec, goal, asked, rate, beside) then
          M.asked_again(rec.id, goal)
          goal.origin = "PLAYER"
          return goal, true
        end
      end
    end
    g = g or M.game_graph(e.force, e.surface, home, at_hand)
    if M.outside then M.outside.on_graph(rec, g) end
    if recipe and not (prototypes.recipe[recipe] and not prototypes.recipe[recipe].hidden) then
      local names = g.producers(item)
      util.fail("No recipe " .. recipe .. "; the recipes for it are: " ..
        table.concat(rank.offer(names, nil, g.enabled) or rank.offer(names, nil, function() return true end) or {}, ", "))
    end
    -- What the base supplies, except the goal's own item: a goal for plates (or bricks) plans them, and
    -- smelting from a mined resource becomes a line that runs by itself. Only what's makeable here.
    local supplied = M.take_choices(rec, g, item, recipe, rate) or M.supplied_here(g, item)
    -- The machines first, then the cells' parts to match them (burner machines get this world's burner parts).
    local farmed = M.farmed_items(rec)
    local p = M.resolve(g, item, rate, {recipe = recipe, supplied = supplied, farmed = farmed})
    if recipe then
      local used, names = false, {}
      for _, entry in ipairs(p.recipes) do
        used = used or entry.recipe == recipe
        names[#names + 1] = entry.recipe
      end
      for _, name in ipairs(g.producers(item)) do used = used or name == recipe end
      if not used then
        util.fail("Recipe " .. recipe .. " makes nothing " .. item .. " is made from" ..
          (names[1] and ("; its plan uses " .. table.concat(names, ", ")) or ""))
      end
    end
    for _, goal in ipairs(replaced) do
      M.cancel(rec.id, goal, true)
    end
    -- Wild plants that won't cover the goal's raw input (the horizon check): a farm goal for it, planned first so its tower goes up first, then
    -- the plan again with that farm counted. Only where a tower can be used now (farm_plan); else the blocker stays.
    local made_farm, fed_by = false, {}
    -- (Wild plants are a finite stock that building and research take from too, which the rate leaves out: what they cover is
    -- judged on the demand without productivity: planned once more so, when it takes anything of them.)
    local watch, bonus = wild_short(g, p), g.bonus
    if bonus and watch[1] then
      g.bonus = nil
      watch = wild_short(g, M.resolve(g, item, rate, {recipe = recipe, supplied = supplied, farmed = farmed}))
      g.bonus = bonus
    end
    for _, short in ipairs(watch) do
      if short.short and not farmed[short.item] then
        local fg = M.ensure_farm(rec, short.item, short.rate, origin)
        if fg then farmed[short.item], fed_by[short.item] = true, fg.id end
      end
      if short.short and farmed[short.item] and not fed_by[short.item] then fed_by[short.item] = M.farms_of(rec, short.item)[1].id end
    end
    -- (Wild plants that won't last, a farm not possible yet: tried now, kept in the goal's watch and tried again when few are left.)
    for _, note in ipairs(p.plant_notes or {}) do
      if not farmed[note.item] then
        local fg = M.ensure_farm(rec, note.item, note.rate, origin)
        if fg then farmed[note.item], made_farm, fed_by[note.item] = true, true, fg.id end
        note.short = true
        watch[#watch + 1] = note
      end
    end
    for _, b in ipairs(p.blockers) do
      if b.plant_short and not farmed[b.what] then
        local fg = M.ensure_farm(rec, b.what, b.plant_short, origin)
        if fg then farmed[b.what], made_farm, fed_by[b.what] = true, true, fg.id end
      end
    end
    if made_farm then p = M.resolve(g, item, rate, {recipe = recipe, supplied = supplied, farmed = farmed}) end
    local counts, shared_lines
    p, supplied, counts, shared_lines = M.with_given(rec, item, p, supplied, function(more)
      return M.resolve(g, item, rate, {recipe = recipe, supplied = more, farmed = farmed})
    end)
    local electric_machines = false
    -- (A recipe with no machine is blocked already: it says nothing about which parts the goal needs.)
    for _, entry in ipairs(p.recipes) do if entry.machine and electric(entry.machine) then electric_machines = true end end
    -- (Held, or standing where it may take from.)
    local function has(name) return M.outside.have(rec, name) > 0 end
    local kit = M.cell_kit(e.force, electric_machines, g.rctx, nil, has)
    local parts = kit_items(kit)
    for _, entry in ipairs(p.recipes) do
      if entry.machine then
        local machine_item = g.machine(entry.category, entry.recipe).item
        if machine_item then parts[#parts + 1] = machine_item end
      end
      -- (A fluid it makes is kept in a tank: planned, and researched, with the rest.)
      for _, o in ipairs(entry.outs or {}) do
        if o.kind == "fluid" and #p.recipes == 1 then
          local tank = tank_item()
          if tank then parts[#parts + 1] = tank end
        end
      end
    end
    -- One smelting recipe from a mined resource, with burner machines: a line that runs by itself (lines.lua),
    -- its drills feeding the furnaces, instead of a cell the engineer fills by hand. Chosen before the parts are
    -- resolved, so a belt line's belt is planned (and researched) with them.
    local line, no_line
    if not kit.pole and #p.recipes == 1 then
      local entry = p.recipes[1]
      local furnace = entry.machine and prototypes.entity[entry.machine]
      local fuel = furnace and M.burner_fuel(furnace, e.surface, e.force, home)
      line, no_line = lines.plan(e.force, e.surface, home, entry, rate, fuel, kit.inserter)
      if line and line.belt_item then parts[#parts + 1] = line.belt_item end
      if line and line.fuel_drill and line.fuel_drill ~= line.drill then parts[#parts + 1] = line.fuel_drill end
    end
    p = M.resolve(g, item, rate, {recipe = recipe, supplied = supplied, parts = parts, farmed = farmed})
    -- Piped machines with no line of the force to join get a supply of their own in the same column.
    M.add_supply(g, p)
    -- Something only plants give (or a seed: what it grows): a farm, when a tower can plant it here now. Else the
    -- plan as it is, its NOT_MADE saying what farming it lacks.
    -- (A seed only when no enabled recipe makes it here (seed_made, above): else it's a goal for the seed itself.)
    if not recipe and ((seed_of and not seed_made) or not p.recipe) then
      local farm, no_farm = M.farm_plan(rec, g, item)
      if farm then
        -- A blocked farm of the same product here is planned again: this one replaces it.
        for _, goal in ipairs(book.list) do
          if goal.farm and goal.status == "BLOCKED" and goal.surface == e.surface.name and goal.item == farm.product and not M.holds(goal) then
            M.cancel(rec.id, goal)
          end
        end
        return add_farm(rec, book, "farm:" .. farm.product .. ":" .. e.surface.name, rate, origin, farm)
      end
      if no_farm then
        for i, b in ipairs(p.blockers) do
          if b.code == "NOT_MADE" and b.what == item then
            p.blockers[i] = {code = b.code, what = b.what, text = b.text .. ". To farm it with an agricultural tower: " .. no_farm}
          end
        end
        p.trace[#p.trace + 1] = "can't farm it yet: " .. no_farm
      end
    end
    -- Red science where its copper plates only come out of a recycler (Fulgora): the sorting cell with an assembler making the packs.
    if not recipe and item == "automation-science-pack" then
      local rctx = g.makes
      local route = salvage.sort_here(rctx, e.surface)
      local machine = "assembling-machine-1"
      local function on(name) return handcraft.enabled_for(e.force, name) ~= nil end
      -- (Not unlocked yet: the goal first runs keep-busy's recycle steps for the research that unlocks them, salvage.prerequisite.)
      local sorter = M.cell_kit(e.force, true, rctx, nil, has).sorter
      local ready = sorter and on(item) and on(machine) and on(sorter) and on("recycler")
      -- (Only where the cell can work: scrap to mine and lightning to power it.)
      if sorter and route then
        let_go_recycle(rec, book, item)
        return M.add_sorting(rec, book, "recycle:" .. item .. ":" .. e.surface.name, rate, origin, route, M.cell_kit(e.force, false, g.rctx, nil, has, true), item, {machine = machine, recipe = item}, not ready and salvage.MAX_ACC or nil)
      end
    end
    -- What only a recycler gives (and one can be run here now): a recycle goal; else the plan as it is (its blocker names the step).
    if not recipe and prototypes.item[item] then
      local route = reach.recycle_for(g.makes, item)
      if route and route.item == item and not route.blocker then
        let_go_recycle(rec, book, item)
        local sorter = salvage.sort_route(route) and M.cell_kit(e.force, true, g.rctx, nil, has).sorter
        local sort = sorter and handcraft.enabled_for(e.force, sorter)
        if sort then return M.add_sorting(rec, book, "recycle:" .. item .. ":" .. e.surface.name, rate, origin, route, M.cell_kit(e.force, false, g.rctx, nil, has, true), item) end
        return add_recycle(rec, book, "recycle:" .. item .. ":" .. e.surface.name, rate, origin, route, M.cell_kit(e.force, false, g.rctx, nil, has, true))
      end
    end
    -- (The line was planned on the first resolve's recipe: kept only while the parts didn't change it.)
    if line and not (#p.recipes == 1 and p.recipes[1].recipe == line.recipe) then
      line, no_line = nil, {code = "line_recipe_changed"}
    end
    if line then p.recipes[1].count = line.units end
    local goal = {id = "g" .. book.next, key = key, kind = "automate", item = item, rate = rate, recipe = p.recipe, origin = origin,
      root_origin = origin, status = "ACTIVE", created = game.tick, surface = e.surface.name, force = e.force.name, trace = p.trace,
      -- (A copy: the plan's own list is the graph's cached one, and a table two goals share here is not shared on a joining peer.)
      alternatives = p.alternatives and copies.shallow(p.alternatives), made = 0, units = {}, samples = {}, kit = kit, line = line, no_line = no_line,
      add_recipe = recipe, add_tag = tag, farm_fed = next(fed_by) and fed_by or nil,
      watch = #watch > 0 and watch or nil}
    -- The plants its raw inputs come from (or the goal's item itself, NOT_MADE): harvested, never planted.
    -- (Supplied raws too: on Obsidiax the stone the base supplies comes off rock plants.)
    local harvests, seen = {}, {}
    local raws = p.recipe and {} or {item}
    for _, r in ipairs(p.raw) do
      if not r.fluid then raws[#raws + 1] = r.item end
    end
    for _, name in ipairs(raws) do
      local s = g.source(name)
      if s and s.plant and not seen[s.entity] then seen[s.entity] = true; harvests[#harvests + 1] = s.entity end
    end
    table.sort(harvests)
    goal.harvests = #harvests > 0 and harvests or nil
    -- (Its by-product has nowhere to go: held to what it can give.)
    if p.short then goal.rate, goal.capped, goal.held_back = p.short.rate, p.short.text, p.short.stopped end
    book.next = book.next + 1
    local tasks, more = tasks_for(goal, p)
    goal.tasks = tasks
    for _, t in ipairs(line and tasks or {}) do
      if t.kind == "BUILD" then t.drills = line.drills or line.units end
    end
    local blockers = p.blockers
    for _, b in ipairs(more) do blockers[#blockers + 1] = b end
    -- Research that unlocks another planet means building a rocket and travelling there first (Lignumis puts
    -- iron behind reaching Nauvis): far beyond a goal, so say so now instead of sitting idle. Said apart when
    -- only the cell's parts need it (the inserter and pole every column uses are vanilla's).
    local tech, place = space_tech(p.research)
    local ask_owner = p.ask_owner
    if tech then
      local alone = M.resolve(g, item, rate, {recipe = recipe, supplied = supplied, farmed = farmed})
      local why = space_tech(alone.research) and ("its research path (" .. #p.research .. " technologies) goes through " .. tech)
        or ("the parts every production cell uses (" .. table.concat(kit_items(kit), ", ") .. ") need research through " .. tech ..
          ", though " .. item .. " itself doesn't (cells built from this world's own parts aren't done yet)")
      -- When only an ingredient's recipe needs that research (not a machine), the owner could bring it instead:
      -- the most downstream one (the highest in the chain, like NEEDS_IMPORT), IMPORT_MINUTES at its rate.
      local bring
      if space_tech(alone.research) then
        for i = #alone.recipes, 1, -1 do
          local entry = alone.recipes[i]
          local it = prototypes.item[entry.item]
          if not bring and entry.item ~= item and not (it and it.place_result) and not g.enabled(entry.recipe) then
            local u = unlock_research(g, entry.recipe)
            if u and space_tech(u.research) == tech then
              local planets = g.elsewhere(entry.item)
              bring = {item = entry.item, count = rates.count(entry.rate * IMPORT_MINUTES), planets = #planets > 0 and planets or nil}
            end
          end
        end
      end
      local stock = bring and M.outside and M.outside.far_note(rec, bring.item, bring.count / IMPORT_MINUTES) or ""
      blockers[#blockers + 1] = {code = "NEEDS_SPACE_TRAVEL", what = tech, bring = bring, far = stock, text = why .. ", which means travelling to " ..
        tostring(place) .. " first; that's beyond what the engineer can do by itself" ..
        (bring and (", or: " .. imports.ask_text(bring.item, g.planet, bring.count, bring.planets or {}) .. stock) or "")}
      ask_owner = ask_owner or bring
    end
    goal.ask_owner = ask_owner
    goal.counts_on = counts
    for _, line_ in ipairs(shared_lines) do goal.trace[#goal.trace + 1] = line_ end
    local short = M.outside and M.outside.planned(rec, goal, p)
    if short then blockers[#blockers + 1] = short end
    -- (The best part there is may still take something this surface doesn't give. A locked one is said by its research.)
    -- (What this goal counts on from elsewhere or already asks to be brought, and what is held, make parts too: Lignumis's inserters
    -- are made of the plates on the pad. A part asked for beside them would be waited for though nobody brings it.)
    local asked = {}
    for _, b in ipairs(blockers) do
      if b.code == "NEEDS_IMPORT" and b.item then asked[b.item] = true end
    end
    local here = M.had_here(e.force, g.rctx, function(item) return asked[item] or (goal.outside and goal.outside.need[item]) ~= nil or has(item) end)
    import_parts(g, e.force, kit, here, blockers)
    if M.outside then M.outside.unread(rec, goal, blockers) end
    for _, b in ipairs(blockers) do
      if b.code == "NEEDS_IMPORT" and prototypes.item[b.item] then
        goal.awaits = goal.awaits or {}
        goal.awaits[#goal.awaits + 1] = b.item
      end
    end
    if #blockers > 0 then
      -- Said first (observe cuts a long reason): what here only a recycler gives.
      local step = recycler_blocker(rec, p, item, g.makes)
      if step then table.insert(blockers, 1, step) end
      M.blocked(goal, blockers)
      goal.trace[#goal.trace + 1] = "blocked: " .. goal.reason
    end
    goal.beside = beside[1]
    local note = aside and left_alone(aside, item)
    if note then goal.trace[#goal.trace + 1] = note end
    book.list[#book.list + 1] = goal
    M.touch(goal, rec.id)
    return goal, false, note
  end

  -- The mall's plan on graph `g`: what its items' plans take together, and the recipes of the items it can make.
  function M.mall_plan(rec, g, supplied, parts)
    local e = rec.entity
    local merged = {recipes = {}, raw = {}, research = {}, trace = {}}
    local by_recipe, research_seen, raw_at, products = {}, {}, {}, {}
    for _, item in ipairs(M.MALL) do
      if prototypes.item[item] and handcraft.enabled_for(e.force, item) then
        local p = M.resolve(g, item, MALL_RATE, {supplied = supplied, parts = parts})
        if #p.blockers == 0 and p.recipe then
          products[#products + 1] = p.recipe
          for _, entry in ipairs(p.recipes) do
            local had = by_recipe[entry.recipe]
            if had then had.count = math.max(had.count or 1, entry.count or 1)
            else by_recipe[entry.recipe] = entry; merged.recipes[#merged.recipes + 1] = entry end
          end
          append_unique(merged.research, research_seen, p.research)
          for _, x in ipairs(p.raw) do
            if raw_at[x.item] then raw_at[x.item].rate = raw_at[x.item].rate + x.rate
            else raw_at[x.item] = {item = x.item, rate = x.rate, source = x.source, supplied = x.supplied}; merged.raw[#merged.raw + 1] = raw_at[x.item] end
          end
          merged.trace[#merged.trace + 1] = item .. ": recipe " .. p.recipe
        end
      end
    end
    return merged, products
  end

  -- The mall as one goal (item "mall"): every MALL item whose recipe is unlocked, planned together in one
  -- column (shared parts made once), each finished item filling its own chest. Done once each has been made.
  function M.add_mall(rec, origin, asked)
    local e = rec.entity
    local key = "mall:" .. e.surface.name
    local book = ledger.book(rec.id)
    local had = standing(rec, book, key, origin, asked, 0, {})
    if had then return had, true end
    local g = M.game_graph(e.force, e.surface, locate.home(rec))
    if M.outside then M.outside.on_graph(rec, g) end
    local supplied = M.take_choices(rec, g, "mall") or M.supplied_here(g)
    local merged, products = M.mall_plan(rec, g, supplied)
    if #products == 0 then util.fail("Nothing for a mall can be made yet") end
    -- (Its parts chosen and planned with it, as M.add's: what they take is researched or asked for with the rest.)
    local machines, parts = {}, {}
    for _, entry in ipairs(merged.recipes) do
      machines[#machines + 1] = entry.machine
      local item = entry.machine and g.machine(entry.category, entry.recipe).item
      if item then parts[#parts + 1] = item end
    end
    local kit = M.kit_for(rec, g.rctx, machines)
    for _, item in ipairs(kit_items(kit)) do parts[#parts + 1] = item end
    merged, products = M.mall_plan(rec, g, supplied, parts)
    if #products == 0 then util.fail("Nothing for a mall can be made yet: its parts (" .. table.concat(kit_items(kit), ", ") .. ") can't be had") end
    local goal = {id = "g" .. book.next, key = key, kind = "mall", item = "mall", rate = MALL_RATE, products = products, origin = origin,
      root_origin = origin, status = "ACTIVE", created = game.tick, surface = e.surface.name, force = e.force.name, trace = merged.trace,
      made = 0, units = {}, samples = {}, kit = kit}
    book.next = book.next + 1
    local tasks, blockers = tasks_for(goal, merged)
    goal.tasks = tasks
    import_parts(g, e.force, kit, M.had_here(e.force, g.rctx, function(item) return M.outside.have(rec, item) > 0 end), blockers)
    if #blockers > 0 then M.blocked(goal, blockers) end
    book.list[#book.list + 1] = goal
    M.touch(goal, rec.id)
    return goal, false
  end
end

return P
