//! Who gets the engineer when it is free, whichever clock looks first: each row runs the later one's look before the earlier one's, as
//! when a job ends between their slots (job/jobs_break.lua has the order). Rows of `cuts` (`CASE=cuts`), with its helpers.

pub(super) const ROWS: &str = r#"
local function order_queued(rec)
  storage.tasks[rec.id] = {next_id = 2, list = {{id = 1, tool = "walk_to", args = {x = 40, y = 40}, title = "a walk", status = "queued", surface = s.name, by = "owner"}}}
end
-- Turrets loaded well with the weaker rounds, better ones in the pack: upkeep's look has a round to make.
local function ammo_due(rec, e)
  local t = put(rec, "gun-turret", 12, 6)
  t.insert{name = "firearm-magazine", count = 20}
  e.get_main_inventory().insert{name = "piercing-rounds-magazine", count = 100}
  rec.defense = {kit_on = false}
  return t
end
local function corpse_due(rec, e)
  local c = s.create_entity{name = "character-corpse", position = {20, 20}, inventory_size = 10}
  c.get_inventory(defines.inventory.character_corpse).insert{name = "iron-plate", count = 50}
  rec.corpses = {{entity = c, position = {x = 20, y = 20}, items = 50, value = 50}}
  return c
end
local function wall_due(rec, e)
  local wall = put(rec, "stone-wall", 20, 6)
  wall.health = 50
  e.insert{name = "repair-pack", count = 5}
  rec.defense = {kit_on = false}
  mod("guard_places").damaged(wall)
end
-- A building of ours lost a moment ago, keep-busy on: its turrets are to be put up.
local function loss_due(rec, e)
  storage.keep_busy = storage.keep_busy or {}
  storage.keep_busy[rec.id] = true
  mod("guard_places").lost({valid = true, type = "furnace", force = f, surface = s, position = {x = 30, y = 6}})
end
local function kit_due(rec, e)
  put(rec, "wooden-chest", 9, 6).insert{name = "pipe", count = 20}
  rec.defense = {kit_on = true, swapped = {items = {pipe = 20}, from = {{item = "pipe", count = 20, x = 9.5, y = 6.5}}, tick = game.tick - 2000}}
end
local function tank_owed(rec, e)
  rec.memory = {chests = {}, vehicles = {}, places = {}, next = 2, entries = {{id = 1, kind = "order", text = "replace my car", replace = true,
    pending = {name = "car", type = "car", label = "car", since = game.tick}}}}
  e.insert{name = "car", count = 1}
end
local function fed_order(rec, e)
  rec.memory = {chests = {}, vehicles = {}, places = {}, next = 2, entries = {{id = 1, kind = "order", text = "keep the furnace fed",
    keep = {what = "fuel", x = 14, y = 10, r = 8, surface = s.name}}}}
  put(nil, "stone-furnace", 14, 10)
  e.insert{name = "coal", count = 20}
end
local function upkeep_look() mod("combat.defense").tick() end
local function first_is_queued(rec)
  T.tick()
  local t = storage.tasks[rec.id].list[1]
  return t.status == "running" and rec.job ~= nil and rec.job.task == 1, t.status .. ", at " .. at(rec)
end
-- (Each claimant does take it with nothing above: a row below that says it waited means something.)
row("nothing above it: the vehicle is replaced", function(rec, e)
  tank_owed(rec, e) mod("auto.replace").tick()
  return rec.job ~= nil and rec.job.kind == "place", at(rec) .. ", " .. serpent.line(rec.memory.entries[1].pending)
end)
row("nothing above it: the furnace is fed", function(rec, e)
  fed_order(rec, e) mod("auto.autopilot_keep").tick(mod("auto.replace").unsafe)
  return rec.job ~= nil, at(rec) .. ", " .. tostring(rec.memory.entries[1].keep.missing)
end)
row("a queued order starts before a round of better ammo", function(rec, e)
  ammo_due(rec, e) order_queued(rec) upkeep_look()
  return first_is_queued(rec)
end)
row("a queued order starts before a repair", function(rec, e)
  wall_due(rec, e) order_queued(rec) upkeep_look()
  return first_is_queued(rec)
end)
row("a queued order starts before the kit puts its gear back", function(rec, e)
  kit_due(rec, e) order_queued(rec) D.kit.tick(rec, e)
  return first_is_queued(rec)
end)
row("a queued order starts before a vehicle is replaced", function(rec, e)
  tank_owed(rec, e) order_queued(rec) mod("auto.replace").tick()
  return first_is_queued(rec)
end)
row("a queued order starts before the keep-fed order", function(rec, e)
  fed_order(rec, e) order_queued(rec)
  local R = mod("auto.replace")
  mod("auto.autopilot_keep").tick(R.unsafe)
  return first_is_queued(rec)
end)
row("a paused queue holds no round back", function(rec, e)
  ammo_due(rec, e) order_queued(rec) storage.tasks[rec.id].paused = true upkeep_look()
  return rec.job ~= nil and rec.job.defense == "upkeep"
end)
row("a task kept for another planet holds no round back", function(rec, e)
  ammo_due(rec, e) order_queued(rec) storage.tasks[rec.id].list[1].surface = "elsewhere" upkeep_look()
  return rec.job ~= nil and rec.job.defense == "upkeep"
end)
row("its corpse comes before a round", function(rec, e)
  ammo_due(rec, e) corpse_due(rec, e) upkeep_look()
  mod("crew.corpse").tick()
  return rec.job ~= nil and rec.job.kind == "recover"
end)
row("a corpse left on another planet holds nothing back", function(rec, e)
  local far = game.surfaces["free-far"] or game.create_surface("free-far")
  far.request_to_generate_chunks({0, 0}, 1) far.force_generate_chunk_requests()
  local c = far.create_entity{name = "character-corpse", position = {0, 0}, inventory_size = 10}
  c.get_inventory(defines.inventory.character_corpse).insert{name = "iron-plate", count = 50}
  rec.corpses = {{entity = c, position = {x = 0, y = 0}, items = 50}}
  ammo_due(rec, e) order_queued(rec)
  local ok, right, what = pcall(first_is_queued, rec)
  c.destroy()
  return ok and right, what
end)
row("a corpse it was stopped from holds no round back", function(rec, e)
  ammo_due(rec, e) corpse_due(rec, e) mod('stopped').hold(rec, 'passed') upkeep_look()
  return rec.job ~= nil and rec.job.defense == "upkeep"
end)
row("a vehicle owed comes before a round", function(rec, e)
  ammo_due(rec, e) tank_owed(rec, e) upkeep_look()
  local R = mod("auto.replace")
  R.tick()
  return rec.job ~= nil and rec.job.kind == "place", at(rec)
end)
row("a keep-fed order due comes before a round", function(rec, e)
  ammo_due(rec, e) fed_order(rec, e) upkeep_look()
  mod("auto.autopilot_keep").tick(mod("auto.replace").unsafe)
  return rec.job ~= nil and rec.job.defense == nil, at(rec)
end)
row("a keep-fed order looked at and with nothing to do holds no round back", function(rec, e)
  ammo_due(rec, e) fed_order(rec, e) rec.keep_at = game.tick + 100 upkeep_look()
  return rec.job ~= nil and rec.job.defense == "upkeep"
end)
row("a vehicle that can't be replaced now holds no round back", function(rec, e)
  ammo_due(rec, e) tank_owed(rec, e) rec.memory.entries[1].pending.retry = game.tick + 100 upkeep_look()
  return rec.job ~= nil and rec.job.defense == "upkeep"
end)
row("with enemies near a vehicle owed holds no turret round back for long", function(rec, e)
  tank_owed(rec, e) biter(30, 6)
  mod("auto.replace").tick()
  local o = rec.memory.entries[1].pending
  return rec.job == nil and (o.retry or 0) > game.tick and o.retry <= game.tick + 90, "retry in " .. tostring(o.retry and o.retry - game.tick)
end)
row("a queued order waiting on a corpse trip", function(rec, e)
  order_queued(rec) corpse_due(rec, e)
  mod("crew.corpse").tick()
  T.tick()
  return rec.job ~= nil and rec.job.kind == "recover" and storage.tasks[rec.id].list[1].status == "queued"
end)
-- The order itself, asked by name: what each is told while something above it is due (f: the engineer is its, -: not now).
local WHO = {"queue", "block", "replace", "keep_fed", "guard", "keep_busy", "pack", "refill", "better_ammo", "repairs", "kit", "kit_pass"}
for _, x in ipairs({
  {"nothing", function() end, "ffffffffffff"},
  {"its corpse", corpse_due, "------------"},
  {"a queued order", function(rec) order_queued(rec) end, "f-----------"},
  {"a vehicle owed", tank_owed, "fff---------"},
  {"a keep-fed order due", fed_order, "ffff-f------"},
  {"turrets after a loss", loss_due, "ffffff-f----"},
}) do
  row("who waits for " .. x[1], function(rec, e)
    x[2](rec, e)
    local got = ""
    for _, why in ipairs(WHO) do got = got .. (J.may_break(rec, why) and "f" or "-") end
    return got == x[3], got .. " for " .. x[3]
  end)
end
row("a lightning rod goes up beside a job, not in a flight or the shelter", function(rec)
  local got = {}
  for _, job in ipairs({false, {kind = "walk"}, {kind = "clear"}, {kind = "evade", defense = "evade"}, {kind = "shelter", defense = "shelter"}}) do
    rec.job = job or nil
    got[#got + 1] = J.may_break(rec, "rod") or "-"
  end
  rec.job = nil
  local said = table.concat(got, " ")
  return said == "free keep keep - -", said
end)
-- (The turrets' upkeep asks once combat/defense_upkeep does: KNOWN till then.)
row("a queued order starts before a round of reloads", function(rec, e)
  low_turret(rec, e) order_queued(rec) upkeep_look()
  return first_is_queued(rec)
end)
"#;
