-- Labs and research: lab chains, science rate, growing and filling labs.
-- Part of cells (facade): this file's functions are installed on the facade table by init(M, shared).

local rates = require("scripts.core.rates")
local pole_facts = require("scripts.knowledge.poles")
local arm_ends = require("scripts.core.feeders")
local research_own = require("scripts.production.research_own")
local util = require("scripts.core.util")
local handcraft = require("scripts.core.handcraft")
local smelter = require("scripts.core.smelter")
local sorted = require("scripts.core.sorted")
local core_labs = require("scripts.core.labs")
local core_proto = require("scripts.core.proto")
local techs = require("scripts.knowledge.tech")
local goals = require("scripts.production.goals")
local bus = require("scripts.production.bus")
local reach = require("scripts.knowledge.reach")
local unlock = require("scripts.production.unlock")
local by_type = require("scripts.core.built")
local copies = require("scripts.core.copy")
local geometry = require("scripts.core.geometry")
local base_supply = require("scripts.job.base_supply")
local jobs_supply = require("scripts.job.jobs_supply")
local poles_rules = require("scripts.knowledge.poles")

local P = {}

function P.init(M, shared)
  local LAB_LOW = shared.LAB_LOW
  local PACK_BATCH = shared.PACK_BATCH
  local PASSABLE = shared.PASSABLE
  local inserter_toward = shared.inserter_toward

  -- The goal's next research: the first unresearched technology on its list whose prerequisites are done (and not in `skip`).
  local function next_research(goal, force, skip)
    for _, t in ipairs(goal.tasks) do
      if t.kind == "RESEARCH" and t.status ~= "COMPLETE" then
        local tech = force.technologies[t.target]
        if tech and not tech.researched and not (skip and skip[tech.name]) then
          if core_proto.prerequisites_done(tech) then return tech end
        end
      end
    end
  end

  -- Whether lab prototype `proto` takes every pack technology `tech` needs.
  local lab_takes = util.lab_takes

  -- A lab of the engineer's that takes `tech`'s packs (any, without `tech`): a powered one first, then a
  -- burner one (Lignumis's wood lab).
  local function lab_for(w, tech)
    for _, list in ipairs({w.labs, w.burner_labs or {}}) do
      for _, lab in ipairs(list) do
        -- (An electric lab with no power network isn't one that researches.)
        if lab_takes(lab.prototype, tech) and (util.energy_kind(lab.prototype) ~= "electric" or lab.is_connected_to_electric_network()) then
          return lab
        end
      end
    end
  end

  -- A lab to build for `tech`: the vanilla lab on steam power when its recipe is enabled and it takes the
  -- packs (as before), else the first other lab by name that does (M.pick_lab). Nil, why and true when there's none.
  -- The first lab prototype (by name, not the vanilla one) that takes `tech`'s packs, whose recipe is enabled, that works here and whose
  -- energy the engineer can supply, read from its prototype: an electric one (it goes by a powered pole), a burner one that something
  -- obtainable fuels (near home), a heat one (it needs a spot a heat source reaches: hand_spot looks for one), a void one (nothing).
  -- Nil and why (the list of what ruled each out) when there's none.
  function M.pick_lab(rec, tech, h)
    local e = rec.entity
    local force, surface = e.force, e.surface
    local names, why = {}, {}
    for name in pairs(prototypes.get_entity_filtered({{filter = "type", type = "lab"}})) do names[#names + 1] = name end
    table.sort(names)
    for _, name in ipairs(names) do
      local proto = prototypes.entity[name]
      if lab_takes(proto, tech) then
        local item = proto.items_to_place_this and proto.items_to_place_this[1]
        local r = item and handcraft.enabled_for(force, item.name)
        local kind = util.energy_kind(proto)
        if not (r ~= nil and r.enabled) then why[#why + 1] = name .. "'s recipe is locked"
        elseif not reach.surface_ok(proto, surface) then why[#why + 1] = name .. " doesn't work here"
        elseif kind ~= "electric" and kind ~= "burner" and kind ~= "heat" and kind ~= "void" then
          why[#why + 1] = name .. " needs a " .. tostring(kind) .. " supply"
        -- (Around the same center M.burner_lab asks about, so what's chosen here gets built there.)
        elseif kind == "burner" and not reach.fuel_for(proto, surface, force, h.search_center(rec)) then why[#why + 1] = name .. " has no fuel here"
        else return name end
      end
    end
    local packs = {}
    for _, i in ipairs(tech.research_unit_ingredients) do packs[#packs + 1] = i.name end
    return nil, "no lab the engineer can build takes " .. table.concat(packs, ", ") ..
      (#why > 0 and (" (" .. table.concat(why, "; ") .. ")") or "")
  end

  local function new_lab(rec, w, tech, h, at, pole)
    local e = rec.entity
    local vanilla = prototypes.entity["lab"]
    local item = vanilla and vanilla.items_to_place_this and vanilla.items_to_place_this[1]
    local recipe = item and handcraft.enabled_for(e.force, item.name)
    if vanilla and lab_takes(vanilla, tech) and recipe ~= nil and recipe.enabled then
      -- (`at`: the spot a chain asks for, one gap from its last lab, with the pole that powers the link between them.)
      if at then h.state(rec).lab_spot = {poles = pole and {pole} or {}, lab = at} end
      return h.powered_lab(rec, w)
    end
    local name, why = M.pick_lab(rec, tech, h)
    if not name then return nil, why, true end
    if util.energy_kind(prototypes.entity[name]) == "electric" then
      if at then h.state(rec).lab_spot = {poles = pole and {pole} or {}, lab = at, name = name} end
      return h.lab_on_power(rec, w, name)
    end
    if at then h.state(rec).burner_lab = {x = at.x, y = at.y, name = name} end
    return h.burner_lab(rec, w, name)
  end

  local powered = core_labs.powered

  -- The inserters dropping into `lab`.
  local function feeders(lab) return (arm_ends.giving(lab)) end

  -- Whether `pack` is really coming to `lab` from the base: an inserter into it from what holds some, from an assembler crafting
  -- it now, or (the lab still has some) from a source of it that is only between lots. Else the engineer brings it like any other.
  local function brought(lab, pack)
    local has = lab.get_inventory(defines.inventory.lab_input).get_item_count(pack) > 0
    for _, ins in ipairs(feeders(lab)) do
      local from = ins.pickup_target
      if from and from.type == "assembling-machine" then
        local recipe = from.get_recipe()
        for _, p in ipairs(recipe and recipe.products or {}) do
          if p.name == pack and (has or from.get_output_inventory().get_item_count(pack) > 0
              or from.status == defines.entity_status.working or from.status == defines.entity_status.low_power) then return true end
        end
      elseif from and from.type == "container" then
        if has or from.get_item_count(pack) > 0 then return true end
      elseif from and from.type == "transport-belt" then
        if has then return true end
        for i = 1, from.get_max_transport_line_index() do
          if from.get_transport_line(i).get_item_count(pack) > 0 then return true end
        end
      end
    end
    return false
  end

  -- The labs of the force that are not the engineer's and that it may research `tech` in, by the rules of using the base's
  -- production (the map setting; not another engineer's, not inside what a goal has reserved): powered or fuelled ones, those
  -- no other lab passes packs to first (where a chain starts), then the nearest to home.
  local function base_labs(rec, tech, h)
    if not base_supply.on() then return {} end
    local e = rec.entity
    local reserved = base_supply.reservations(e.surface, true)
    local home, out, key = h.search_center(rec), {}, {}
    for _, lab in ipairs(core_labs.standing(e.surface, e.force)) do
      if (rec.built or {})[lab.unit_number] ~= lab and lab_takes(lab.prototype, tech) and powered(lab)
          and not jobs_supply.siblings(rec, lab) and not base_supply.reserved(lab, reserved) then
        local passed = 0
        for _, ins in ipairs(feeders(lab)) do
          -- (A lab without power passes nothing on: the next one heads the chain.)
          local from = ins.pickup_target
          if from and from.type == "lab" and powered(from) then passed = 1 end
        end
        out[#out + 1] = lab
        key[lab.unit_number] = {passed, geometry.distance(lab.position, home)}
      end
    end
    table.sort(out, function(a, b)
      local x, y = key[a.unit_number], key[b.unit_number]
      if x[1] ~= y[1] then return x[1] < y[1] end
      if x[2] ~= y[2] then return x[2] < y[2] end
      return a.unit_number < b.unit_number
    end)
    return out
  end

  -- `w` with the base's chain of labs in place of the engineer's own (it has none that takes `tech`), and its first lab; nil
  -- when the base has none it may use.
  local function in_the_base(rec, w, tech, h)
    local labs = base_labs(rec, tech, h)
    if #labs == 0 then return nil end
    local view = copies.shallow(w)
    local function put(list)
      view.labs, view.burner_labs = {}, {}
      for _, lab in ipairs(list) do
        local into = util.energy_kind(lab.prototype) == "electric" and view.labs or view.burner_labs
        into[#into + 1] = lab
      end
    end
    put(labs)
    -- (Only the chain the first one heads: other labs of the base elsewhere are left to the base.)
    put(M.lab_chain(view, tech, labs[1]).order)
    return view, labs[1]
  end

  -- Why none of the base's labs does, for what is said when the engineer can't build its own either.
  local function no_base_lab()
    return "no lab of mine and none of the base's I may use" ..
      (base_supply.on() and "" or ": using the force's production is off in the map settings")
  end

  -- The lab the engineer fills by hand, and the packs that come to it by belt: the bus's first lab once it's
  -- up with a science belt, else the first lab that takes `tech`'s packs (red science comes to it from the
  -- build order's assembler).
  local function hand_lab(rec, w, h, tech)
    local s = h.state(rec)
    local g = bus.geometry(s.ore_plan)
    if g and s.science_lanes then
      local lab = util.standing(rec.entity.surface, nil, "lab", bus.lab_positions(g)[1])
      if lab and lab.is_connected_to_electric_network() and lab_takes(lab.prototype, tech) then return lab, s.science_lanes end
    end
    return lab_for(w, tech), nil
  end

  -- Whether a pack reaches `lab` without the engineer: by the science belt, or from a science assembler that supplies it now.
  local function by_itself(w, belted, pack, lab)
    if belted then return belted[pack] ~= nil end
    return pack == "automation-science-pack" and (w.red_labs or {})[lab.unit_number] == true
  end

  -- Whether a lab at the science belt with `count` of ingredient `i` stands dry: not one unit's worth in it, and none on the belt.
  -- Packs that are held go in by hand then: their goal makes no more while enough are held (M.stocked), and the belt has no others.
  local function run_dry(rec, h, belted, i, count)
    if not belted or count >= i.amount then return false end
    local s = h.state(rec)
    local g = bus.geometry(s.ore_plan)
    if not (g and s.science_head) then return true end
    for _, belt in ipairs(rec.entity.surface.find_entities_filtered{area = bus.science_row(g, s.science_head), type = "transport-belt"}) do
      if belt.get_item_count(i.name) > 0 then return false end
    end
    return true
  end

  local function research(rec, w, goal, h)
    local e = rec.entity
    local force = e.force
    local tech = next_research(goal, force)
    if not tech then return nil end
    -- Research by doing (mine, craft, build): the executor keep-busy uses too (unlock.lua).
    local skip, first_why, first_code = {}, nil, nil
    while tech and tech.prototype.research_trigger do
      local action, why, code = unlock.advance(rec, w, tech, h)
      if not code then return action, why end
      -- (It can't be done now: another that's ready may be what gives its recipe, Obsidiax's welcome after
      -- electronics. With none left the goal is blocked with the first one's code: UNSUPPORTED, NOT_FOUND,
      -- NO_RECIPE, NO_INGREDIENT, NO_SITE.)
      first_why, first_code, skip[tech.name] = first_why or why, first_code or code, true
      tech = next_research(goal, force, skip)
    end
    if not tech then
      goals.block(rec, goal, first_code, first_why)
      return nil, first_why
    end
    local action, why, stuck = M.in_lab(rec, w, tech, h, "for " .. goal.item)
    if stuck then goals.block(rec, goal, why:find("^no lab") and "NO_LAB" or "NO_PLACEMENT", why) end
    return action, why
  end

  -- The labs of the engineer's that take `tech`'s packs (powered ones, then burner ones).
  function M.lab_group(w, tech)
    local out = {}
    for _, list in ipairs({w.labs or {}, w.burner_labs or {}}) do
      for _, lab in ipairs(list) do
        if lab.valid and lab_takes(lab.prototype, tech) then out[#out + 1] = lab end
      end
    end
    return out
  end

  -- A lab prototype's research speed (a method in 2.x).
  function M.proto_speed(proto)
    if not proto then return nil end
    local ok, v = pcall(function() return proto.get_researching_speed() end)
    return ok and v or nil
  end

  -- Research speed of the lab that would do `tech` here: the engineer's own, else the vanilla lab or the first
  -- lab prototype (by name) that takes it, else 1; times the force's lab speed bonus.
  function M.lab_speed(rec, w, tech)
    local proto = (M.lab_group(w, tech)[1] or {}).prototype
    if not proto then
      local vanilla = prototypes.entity["lab"]
      if vanilla and lab_takes(vanilla, tech) then proto = vanilla
      else
        local names = sorted.keys(prototypes.get_entity_filtered({{filter = "type", type = "lab"}}))
        for _, name in ipairs(names) do
          if lab_takes(prototypes.entity[name], tech) then proto = prototypes.entity[name]; break end
        end
      end
    end
    return (M.proto_speed(proto) or 1)
      * (1 + (rec.entity.force.laboratory_speed_modifier or 0))
  end

  -- The summed research speed of the labs at work on `tech` (each lab's own speed, with the force's bonus): one hypothetical lab's when none stands yet.
  function M.group_speed(rec, w, tech)
    local labs = M.lab_group(w, tech)
    if #labs == 0 then return M.lab_speed(rec, w, tech) end
    local bonus, speed = 1 + (rec.entity.force.laboratory_speed_modifier or 0), 0
    for _, lab in ipairs(labs) do speed = speed + (M.proto_speed(lab.prototype) or 1) * bonus end
    return speed
  end

  -- The packs per minute of `pack` the labs use researching `tech`: their summed speed over the unit time, times the pack's amount per unit.
  -- At least 1. This sizes keep-busy's own science goals (an owner's goal keeps its own rate).
  function M.science_rate(rec, w, tech, pack)
    local unit = (tech.research_unit_energy or 0) / 60
    local amount
    for _, i in ipairs(tech.research_unit_ingredients or {}) do
      if i.name == pack then amount = i.amount end
    end
    if not amount or unit <= 0 then return nil end
    local lab = M.lab_group(w, tech)[1]
    return math.max(1, rates.whole(60 * M.group_speed(rec, w, tech) / unit * amount * core_labs.drain(lab and lab.prototype)))
  end

  -- Labs one gap (one tile) apart in a row or a column pass packs on by an inserter in the gap (inserters take packs out of a lab into the
  -- next). Neighbours in a fixed order: east, south, west, north, `step` tiles from a lab's center.
  local NEIGHBOURS = {{1, 0}, {0, 1}, {-1, 0}, {0, -1}}
  local function step(lab, v) return (v[1] ~= 0 and lab.prototype.tile_width or lab.prototype.tile_height) + 1 end

  -- The labs of the group as chains from `head` (breadth first): `order` (head first) and each `edge` {from, to, mid, v, perp, inserter, blocked}:
  -- the inserter in the gap when there is one (`blocked`: something else stands there), and `tails`: the labs an inserter from another lab of the
  -- chain feeds (they get their packs by it). The labs are indexed by tile once, so finding a neighbour is four lookups, not a pass over the labs.
  function M.lab_chain(w, tech, head)
    -- (One entry per force, replaced whenever it is made again, kept a second: decisions come every few ticks and the chain only changes when
    -- something is built or destroyed. A hit costs no scan of the group.)
    storage.lab_chains = storage.lab_chains or {}
    local cached = storage.lab_chains[head.force.index]
    if cached and cached.head == head.unit_number and cached.tech == tech.name and game.tick - cached.tick < 60 then
      -- (Only while every lab of it still stands: a destroyed one rebuilds the chain.)
      local fresh = head.valid
      for _, lab in ipairs(cached.chain.order) do if not lab.valid then fresh = false; break end end
      for _, edge in ipairs(fresh and cached.chain.edges or {}) do
        if edge.inserter and not edge.inserter.valid then fresh = false; break end
      end
      if fresh then return cached.chain end
    end
    local group = M.lab_group(w, tech)
    local by_tile = {}
    for _, lab in ipairs(group) do
      if lab.surface == head.surface then by_tile[math.floor(lab.position.x * 2 + 0.5) .. "," .. math.floor(lab.position.y * 2 + 0.5)] = lab end
    end
    local order, seen, edges, tails = {head}, {[head.unit_number] = true}, {}, {}
    local i = 1
    while order[i] and #order < 16 do
      local from = order[i]
      for _, v in ipairs(NEIGHBOURS) do
        local x, y = from.position.x + step(from, v) * v[1], from.position.y + step(from, v) * v[2]
        local to = by_tile[math.floor(x * 2 + 0.5) .. "," .. math.floor(y * 2 + 0.5)]
        if to and not seen[to.unit_number] then
          seen[to.unit_number] = true
          order[#order + 1] = to
          local mid = {x = (from.position.x + to.position.x) / 2, y = (from.position.y + to.position.y) / 2}
          local ins, blocked
          for _, found in ipairs(from.surface.find_entities_filtered{position = mid, radius = 0.45}) do
            if found.type == "inserter" then ins = found
            elseif found.type ~= "electric-pole" and found.type ~= "character" and not PASSABLE[found.type] then blocked = true end
          end
          edges[#edges + 1] = {from = from, to = to, mid = mid, v = v, perp = {v[2] ~= 0 and 1 or 0, v[1] ~= 0 and 1 or 0}, inserter = ins, blocked = blocked}
          -- (An inserter out of fuel passes nothing: the lab past it is filled by hand.)
          if ins and ins.pickup_target == from and ins.drop_target == to
              and (util.energy_kind(ins.prototype) ~= "burner" or powered(ins)) then tails[to.unit_number] = true end
        end
      end
      i = i + 1
    end
    local chain = {order = order, edges = edges, tails = tails}
    storage.lab_chains[head.force.index] = {tick = game.tick, head = head.unit_number, tech = tech.name, chain = chain}
    return chain
  end

  -- The missing inserter between two labs that stand one gap apart (head to tail, so packs go on from the head the packs are put into), a pole
  -- beside it on a powered lab's side when no pole reaches it, a burner inserter primed with fuel: a steps job. Nil when every link that can be
  -- built is up. A link that can't be built (the gap is blocked, the inserter or its pole can't be placed, no inserter is makeable) is left out:
  -- its tail lab is not a tail, so it is filled by hand like any lab without a link.
  function M.link_labs(rec, w, tech, h, head, chain)
    chain = chain or M.lab_chain(w, tech, head)
    local e = rec.entity
    for _, edge in ipairs(chain.edges) do
      if not edge.inserter and not edge.blocked then
        local powered = edge.from.is_connected_to_electric_network() and edge.to.is_connected_to_electric_network()
        local K = goals.cell_kit(e.force, powered, reach.context(e.force, e.surface, e.position), nil, goals.outside.holdings(rec))
        local mid = edge.mid
        local dir = inserter_toward(edge.v[1], edge.v[2])
        local pole_at
        if powered and K and K.pole then
          -- (One on a lab's own network: the labs are powered, so that one is live.)
          local function live(pole)
            local id = pole.electric_network_id
            return id == edge.from.electric_network_id or id == edge.to.electric_network_id
          end
          local body = geometry.footprint(prototypes.entity[K.inserter], mid, 0, 0)
          if not poles_rules.supplier(e.surface, e.force, body, live) then pole_at = {x = mid.x + edge.perp[1], y = mid.y + edge.perp[2]} end
        end
        if K and K.inserter and util.can_build(e.surface, e.force, K.inserter, mid, dir)
            and (not pole_at or util.can_build(e.surface, e.force, K.pole, pole_at, defines.direction.north)) then
          local places = {{K.inserter, {position = mid, direction = dir}}}
          if pole_at then table.insert(places, 1, {K.pole, {position = pole_at}}) end
          local fuel = not powered and goals.work_fuel(e, util.PRIME_FUEL) or nil
          local action, waiting, steps = h.place_all(rec, w, places, fuel and {{fuel, util.PRIME_FUEL}} or nil, "lab link")
          if not steps then return action, waiting end
          if #steps > 0 then
            if fuel then steps[#steps + 1] = {action = "insert", item = fuel, count = util.PRIME_FUEL, x = mid.x, y = mid.y} end
            return {kind = "steps", describe = "linking two labs with an inserter, head to tail", args = {steps = steps}}
          end
        else
          edge.blocked = true
        end
      end
    end
  end

  -- Where one more lab continues the chain: one gap past its last lab (a free spot in the direction the chain runs, else any side), and the
  -- pole beside the link between them for powered labs. Nil when no side is free. A spot is taken only when the lab fits there and the link's
  -- gap is clear for its inserter (and pole).
  function M.chain_spot(rec, w, tech, head)
    local chain = M.lab_chain(w, tech, head)
    local tail = chain.order[#chain.order]
    local last = chain.edges[#chain.edges]
    local dirs = {}
    if last then dirs[1] = last.v end
    for _, v in ipairs(NEIGHBOURS) do dirs[#dirs + 1] = v end
    local surface, force = tail.surface, tail.force
    local powered = tail.is_connected_to_electric_network()
    for _, v in ipairs(dirs) do
      local d = step(tail, v)
      local at = {x = tail.position.x + d * v[1], y = tail.position.y + d * v[2]}
      local mid = {x = tail.position.x + d / 2 * v[1], y = tail.position.y + d / 2 * v[2]}
      local perp = {v[2] ~= 0 and 1 or 0, v[1] ~= 0 and 1 or 0}
      local K = goals.cell_kit(force, powered, reach.context(force, surface, at), nil, goals.outside.holdings(rec))
      local pole_at = powered and K and K.pole and {x = mid.x + perp[1], y = mid.y + perp[2]} or nil
      if K and K.inserter and util.can_build(surface, force, tail.name, at, defines.direction.north)
          and util.can_build(surface, force, K.inserter, mid, inserter_toward(v[1], v[2]))
          and (not pole_at or util.can_build(surface, force, K.pole, pole_at, defines.direction.north)) then
        return at, pole_at
      end
    end
  end

  -- The labs of the engineer's that take `tech`'s packs and stand (powered or not, fueled or not): what the cap on a group counts, apart from the
  -- ones that work (M.lab_group).
  function M.placed_labs(rec, tech)
    local n = 0
    for _, entity in pairs(by_type.of(rec, "lab")) do
      if entity.valid and lab_takes(entity.prototype, tech) then n = n + 1 end
    end
    return n
  end

  local LAB_MAX, GROW_STOCK, GROW_WAIT = 4, 20, 3600

  -- One more lab (keep-busy's research): when the packs pile up in the chests (the goal makes more than the labs take, 20 of each per
  -- lab there is), the group has fewer than four labs and the last one is not newer than a minute. The next lab's spot is chosen anew.
  function M.grow_lab(rec, w, tech, h)
    local n = #M.lab_group(w, tech)
    local s = h.state(rec)
    -- (The cap counts every lab placed that takes the packs, working or not: a lab still waiting for power or fuel is not room for another.)
    -- (The wait counts from the last lab placed, not from each trip for its materials: a minute between two trips let the goals' machines eat what
    -- the first one brought, and the lab was never built.)
    local placed = M.placed_labs(rec, tech)
    if s.labs_placed ~= placed then s.labs_placed, s.lab_grown = placed, game.tick end
    if n == 0 or placed >= LAB_MAX or game.tick - (s.lab_grown or -GROW_WAIT) < GROW_WAIT then return nil end
    for _, i in ipairs(tech.research_unit_ingredients) do
      local stock = rec.entity.get_item_count(i.name)
      for _, chest in ipairs(M.holding(rec, i.name)) do stock = stock + chest.get_item_count(i.name) end
      if stock < GROW_STOCK * n then return nil end
    end
    -- (Labs standing one gap apart without an inserter are linked before another lab is built.)
    local head = hand_lab(rec, w, h, tech)
    local linked = head and M.link_labs(rec, w, tech, h, head)
    if linked then return linked end
    local at, pole
    if head then at, pole = M.chain_spot(rec, w, tech, head) end
    s.lab_spot, s.burner_lab = nil, nil
    return (new_lab(rec, w, tech, h, at, pole))
  end

  -- A lab without power that matters: one that would pass packs to `head`, or (no head) one of its own that takes `tech`.
  local function dark_lab(w, tech, head)
    local function dark(lab)
      return lab and lab.type == "lab" and lab_takes(lab.prototype, tech) and util.energy_kind(lab.prototype) == "electric"
        and not lab.is_connected_to_electric_network()
    end
    for _, ins in ipairs(head and feeders(head) or {}) do
      if dark(ins.pickup_target) then return ins.pickup_target end
    end
    for _, lab in ipairs(not head and w.labs or {}) do
      if dark(lab) then return lab end
    end
  end

  -- Where one small pole gives `lab` power: its supply reaching the lab, within wire reach of a pole on a network that
  -- has a power source. Nil when no one pole will do.
  local function pole_spot(e, lab, name)
    local supply, wire = pole_facts.supply_of(name), pole_facts.wire_of(name)
    local poles = pole_facts.powered(e.surface, e.force, {position = lab.position, radius = wire + supply + 2})
    local best, best_d
    -- (A pole powers what its supply square overlaps: the lab's own box, some mods' are bigger.)
    local box = lab.bounding_box
    local rx, ry = supply + (box.right_bottom.x - box.left_top.x) / 2, supply + (box.right_bottom.y - box.left_top.y) / 2
    for dx = -math.ceil(rx), math.ceil(rx) do
      for dy = -math.ceil(ry), math.ceil(ry) do
        local p = {x = math.floor(lab.position.x) + dx + 0.5, y = math.floor(lab.position.y) + dy + 0.5}
        local d = geometry.distance(p, lab.position)
        if (not best_d or d < best_d) and poles_rules.supplies(p, supply, box)
            and util.can_build(e.surface, e.force, name, p, defines.direction.north) then
          for _, pole in ipairs(poles) do
            if geometry.distance(pole.position, p) <= math.min(wire, pole_facts.wire_of(pole.name, pole.quality)) then best, best_d = p, d break end
          end
        end
      end
    end
    return best
  end

  -- Whether packs of `tech` wait (PACK_BATCH of one carried or in the engineer's chests) while a lab that takes them is short of it.
  function M.labs_starved(rec, w, tech, h)
    local labs = M.lab_group(w, tech)
    if #labs == 0 then labs = base_labs(rec, tech, h) end
    for _, i in ipairs(#labs > 0 and tech.research_unit_ingredients or {}) do
      for _, lab in ipairs(labs) do
        if lab.get_inventory(defines.inventory.lab_input).get_item_count(i.name) < LAB_LOW then
          local n = rec.entity.get_item_count(i.name)
          for _, chest in ipairs(M.holding(rec, i.name)) do n = n + chest.get_item_count(i.name) end
          if n >= PACK_BATCH then return true end
          break
        end
      end
    end
    return false
  end

  -- Researches `tech` in a lab that takes every pack it needs (one of the engineer's, else a new one), filled
  -- with packs from goals' chests or by hand. Never reorders the force's research: `tech` is added only when
  -- nothing is being researched. Returns a job, or nil and what it waits for (and true when no lab can be had).
  -- `carry`: only what carries what there already is (and the one pole): no lab, inserter or pack is made for it.
  function M.in_lab(rec, w, tech, h, label, carry)
    local e = rec.entity
    local force = e.force
    -- (Its own lab first, else the base's: `based`, where nothing is built beside them.)
    local own, based = w, false
    local function choose()
      local lab, belted = hand_lab(rec, own, h, tech)
      if lab then w, based = own, false return lab, belted end
      local view, head = in_the_base(rec, own, tech, h)
      if view then w, based = view, true return head end
    end
    local lab, belted = choose()
    -- A lab without power at the chain's head (or its own only lab): connected, when one pole will do.
    local dark = dark_lab(own, tech, lab)
    local K = dark and goals.cell_kit(force, true, reach.context(force, e.surface, e.position), nil, goals.outside.holdings(rec))
    local spot = K and K.pole and pole_spot(e, dark, K.pole)
    if spot then
      local action, waiting, steps = h.place_all(rec, own, {{K.pole, {position = spot}}}, nil, "lab power", not rec.deciding_goal and h.state(rec).works or nil)
      if not steps then return action, waiting end
      if #steps > 0 then return {kind = "steps", describe = "giving a lab power with a pole", args = {steps = steps}} end
    end
    if not lab then
      if carry then return nil end
      -- (A lab that takes these packs: the powered lab, or a burner one like Lignumis's wood lab.)
      local action, why, stuck = new_lab(rec, w, tech, h)
      if stuck then why = why .. " (" .. no_base_lab() .. ")" end
      return action, why, stuck
    end
    research_own.queue(rec, tech)
    -- Another technology under way (the owner's, or an earlier goal's) is never reordered, so this one waits its turn: and the lab is
    -- filled for the one under way, which nothing else feeds (the goals that wait on a tech are the only ones working a lab here).
    local current = force.current_research
    if current and current.name ~= tech.name then
      local waiting = "waiting: " .. current.name .. " is being researched"
      tech = current
      lab, belted = choose()
      if not lab then return nil, waiting end
      label = "(" .. current.name .. " first)"
    end
    -- Labs one gap apart are chained by an inserter in the gap (head to tail): packs are put into the head only (the rest of the group, by hand
    -- below, are the labs no inserter feeds).
    local chain = {tails = {}}
    if not belted then
      chain = M.lab_chain(w, tech, lab)
      local linked = not (based or carry) and M.link_labs(rec, w, tech, h, lab, chain)
      if linked then return linked end
    end
    -- Keep-busy's own research grows its lab group when the packs pile up.
    if label == "(keep-busy)" and not based then
      local grown = M.grow_lab(rec, w, tech, h)
      if grown then return grown end
    end
    local progress = "researching " .. tech.name .. (based and " in the base's labs" or "") .. (label and (" " .. label) or "")
    -- Red science comes from the build order's science assembler, when there is one; other packs from the
    -- chests other goals fill, else by hand. Every lab of the group is filled.
    local labs = {lab}
    for _, other in ipairs(M.lab_group(w, tech)) do
      if other ~= lab then labs[#labs + 1] = other end
    end
    local takes, todo, list, listed, have = {}, {}, {}, {}, {}
    local awaited -- (a pack a lab has none of, that the base is to bring)
    local function stock(name)
      if have[name] == nil then
        local n = e.get_item_count(name)
        if n < PACK_BATCH then
          for _, chest in ipairs(M.holding(rec, name)) do
            local m = math.min(chest.get_item_count(name), 50)
            takes[#takes + 1] = h.take(chest, name, m)
            n = n + m
          end
        end
        have[name] = n
      end
      return have[name]
    end
    for _, each in ipairs(labs) do
      for _, i in ipairs(chain.tails[each.unit_number] and {} or tech.research_unit_ingredients) do
        local in_lab = each.get_inventory(defines.inventory.lab_input).get_item_count(i.name)
        local theirs = based and in_lab < LAB_LOW and brought(each, i.name)
        if theirs and in_lab == 0 then awaited = awaited or i.name end
        local comes = by_itself(w, belted, i.name, each)
        if in_lab < LAB_LOW and not theirs and (not comes or run_dry(rec, h, belted, i, in_lab)) then
          local n = stock(i.name)
          if n > 0 then
            local give = math.min(n, 50)
            have[i.name] = n - give
            todo[#todo + 1] = h.insert(each, i.name, give)
          elseif not comes and not listed[i.name] then
            listed[i.name] = true
            list[#list + 1] = {i.name, PACK_BATCH}
          end
        end
      end
    end
    if #todo > 0 then
      local job = h.route(rec, takes, "filling the lab with science")
      for _, step in ipairs(h.route(rec, todo, "").args.steps) do job.args.steps[#job.args.steps + 1] = step end
      return job
    end
    if carry then return nil end
    if w.count.science then
      local action, waiting = h.feed_science(rec, w)
      if action then return action, waiting end
    end
    if #list > 0 then
      local action, waiting, busy = h.get_items(rec, w, list, "science packs for " .. tech.name)
      if busy then return action, waiting end
    end
    return nil, awaited and (progress .. ": waiting for the " .. awaited .. " the base brings to its labs") or progress
  end

  ---------------------------------------------------------------------------
  -- Keep researching: the tech tree in order, with the science the base makes by itself.

  -- Science packs in tier order (core/labs' ladder): research goes tier by tier, cheapest first within one.
  local tiers
  local function tier_of(pack)
    if not tiers then
      tiers = {}
      for tier, name in ipairs(core_labs.ladder()) do tiers[name] = tier end
    end
    return tiers[pack] or 99
  end

  -- Items the engineer's assemblers make (a pack's recipe need not carry its name).
  local function made_by_machines(rec)
    local out = {}
    for _, entity in pairs(by_type.of(rec, "assembling-machine")) do
      if entity.valid and not smelter.is(entity) then
        local r = entity.get_recipe()
        for _, p in ipairs(r and r.products or {}) do out[p.name] = true end
      end
    end
    return out
  end

  -- The next technology to research: ready (prerequisites done, researched in labs, not an endless one) and
  -- paid for only with packs the base's machines make. Lowest tier first, then cheapest, then by name.
  local function next_tech(force, made)
    local best, best_key
    for name, tech in pairs(force.technologies) do
      local p = tech.prototype
      if tech.enabled and not tech.researched and not p.research_trigger and not (p.max_level and p.max_level > 1000) then
        local ok = core_proto.prerequisites_done(tech)
        local tier = 0
        for _, i in ipairs(ok and tech.research_unit_ingredients or {}) do
          if not made[i.name] then ok = false; break end
          tier = math.max(tier, tier_of(i.name))
        end
        if ok then
          local cost = tech.research_unit_count * tech.research_unit_energy
          if not best_key or tier < best_key[1] or (tier == best_key[1] and (cost < best_key[2] or (cost == best_key[2] and name < best_key[3]))) then
            best, best_key = tech, {tier, cost, name}
          end
        end
      end
    end
    return best
  end

  -- With nothing being researched, the next technology the base's science pays for is queued. Returns it, or nil (none, or no lab).
  function M.pick_research(rec, w, h)
    local tech = hand_lab(rec, w, h) and next_tech(rec.entity.force, made_by_machines(rec))
    if tech and research_own.queue(rec, tech) then h.tell(rec, "Researching " .. tech.name .. ".") end
    return tech or nil
  end

  -- Keeps the lab researching the next technology the base's science can pay for, and keeps it stocked
  -- (red science comes by inserter from the build order's science assembler, other packs from the chests
  -- the goals fill). Returns a job, or nil and what it's doing; nil, nil when there's nothing to research.
  function M.keep_researching(rec, w, h)
    local e = rec.entity
    local force = e.force
    local lab, belted = hand_lab(rec, w, h, force.current_research)
    if not lab then return nil end
    local tech = force.current_research or M.pick_research(rec, w, h)
    if not tech then return nil end
    -- (Every lab of the group, but those an inserter feeds from the next.)
    local takes, inserts, have = {}, {}, {}
    local labs, tails = {lab}, not belted and M.lab_chain(w, tech, lab).tails or {}
    for _, other in ipairs(M.lab_group(w, tech)) do
      if other ~= lab and not tails[other.unit_number] then labs[#labs + 1] = other end
    end
    for _, each in ipairs(labs) do
      local inv = each.get_inventory(defines.inventory.lab_input)
      for _, i in ipairs(tech.research_unit_ingredients) do
        local count = inv.get_item_count(i.name)
        if count < LAB_LOW and (not by_itself(w, belted, i.name, each) or run_dry(rec, h, belted, i, count)) then
          local n = have[i.name]
          if not n then
            n = e.get_item_count(i.name)
            if n < PACK_BATCH then
              for _, chest in ipairs(M.holding(rec, i.name)) do
                local m = math.min(chest.get_item_count(i.name), 50)
                takes[#takes + 1] = h.take(chest, i.name, m)
                n = n + m
              end
            end
          end
          if n > 0 then inserts[#inserts + 1] = h.insert(each, i.name, math.min(n, 50)) end
          have[i.name] = n - math.min(n, 50)
        end
      end
    end
    if #inserts > 0 then
      local job = h.route(rec, takes, "filling the lab with science for " .. tech.name)
      for _, step in ipairs(h.route(rec, inserts, "").args.steps) do job.args.steps[#job.args.steps + 1] = step end
      return job
    end
    if w.count.science then
      local action, waiting = h.feed_science(rec, w)
      if action then return action, waiting end
    end
    return nil, "researching " .. tech.name .. " (" .. math.floor(techs.progress(force, tech) * 100) .. "%)"
  end

  shared.next_research = next_research
  shared.research = research
end

return P
