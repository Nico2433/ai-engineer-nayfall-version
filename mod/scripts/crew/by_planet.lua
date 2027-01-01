-- What an engineer's record holds of one planet (places, readings of the ground, what was tried there) and what is the engineer's own
-- wherever it stands. On a change of surface (crew/ship.lua) the first kind is put away under the name of the surface it left and what was
-- put away for the one it comes to is taken back; a deleted surface's goes for good.
-- EVERY field of `rec` and of `rec.defense` is on one of these lists: `check` refuses an assignment to one that isn't, so whoever adds a
-- field has to say here which kind it is. (`rec.auto`, keep-busy's state, is of its planet as a whole: a new field in it needs nothing.)
local M = {}

-- Of the planet.
local REC_STAYS = [[bus_offered clear_ended farm_tried farm_why fuel_cycle fuel_loops fuel_wait goal_turn guns_left hand_refused no_drills no_fuel_mine own_view pack_left placed pollution
  pollution_control refused seed_tried starved supply_tried]]
local DEFENSE_STAYS = [[better_at broke choice clear_refused evo_mark clear_target fortify guns_told held hoard_looked hoard_next hoard_told kit_foes kit_idle kit_moved last last_craft last_repair lent low
  next_better next_repair reload_waits seat_at no_packs_told no_packs_till next_upkeep on_planned refuge robots shelled short short_told skips slot_probe smelting_till swapped told told_rounds worst]]
-- The engineer's own (or with its surface written in it, and looked at before use).
local REC_ALONG = [[adopted aim aimed ammo_swap app_cheats armor_again asked ate_at blueprint_view built built_index built_info capsule_clouds close_by
  capsule_last capsule_next capsule_sent capsule_thrown chart chat_gen color corpse corpse_forgotten corpses craft_mark crafting crafting_quiet
  crafts cut_turrets deaths deciding_goal died_force died_on discharge_next discharged dying dying_told engage entity escape given_view healed held_order held_stock history id
  job keep_at keeping_out kit_given kit_told label last_end led left_behind legacy lines looking machine_waits marker marker_name memory model name number outside_chests marked own_research shown
  owner owner_wrote paused_told pins place_told put_away queued recall_token remind respawn_note rests ride shooting speaker speaker_next starter stay_in still storm struck_by swap task_asker
  travel turn_stamp unlock_short unmade unlocked velocity world_surface]]
local DEFENSE_ALONG = [[aim arm_done busy_at calm_until had_turn hit hit_told kit kit_next kit_on kit_run kite said_long taken without]]
-- Kept here by surface name: `auto` and what the lists above say stays.
local REC_KEPT = [[auto auto_at auto_by_surface defense defense_by_surface left_by_surface]]

local function words(text)
  local out = {}
  for word in text:gmatch("%S+") do out[#out + 1] = word end
  return out
end
local STAYS, WAR = words(REC_STAYS), words(DEFENSE_STAYS)

-- The fields of `from` named in `list` move to `to`, over what it has.
local function move(list, from, to)
  for _, k in ipairs(list) do
    if from[k] ~= nil then to[k], from[k] = from[k], nil end
  end
  return to
end

-- What it said (autopilot_core's `log`, numbered) is the engineer's own: the app asks for what came after the last number it had, so the
-- numbers never start again, and a line said as it lands, before this is called, isn't put away unread with the planet it left.
local function keep_log(rec, was)
  if not (was and was.log) then return end
  rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}}
  rec.auto.log, rec.auto.log_n = was.log, was.log_n
  if rec.auto ~= was then was.log, was.log_n = nil, nil end
end

-- It left the surface named `from` and is on `to` now.
function M.switch(rec, from, to)
  if from == to then return end
  for _, key in ipairs({"auto_by_surface", "defense_by_surface", "left_by_surface"}) do rec[key] = rec[key] or {} end
  if rec.auto then rec.auto.coal_work = nil end -- (a search's tables: not kept for a planet that was left)
  local was = rec.auto
  rec.auto_by_surface[from], rec.auto = was, rec.auto_by_surface[to]
  keep_log(rec, was)
  rec.left_by_surface[from] = move(STAYS, rec, {})
  rec.defense_by_surface[from] = move(WAR, rec.defense or {}, {})
  move(STAYS, rec.left_by_surface[to] or {}, rec)
  local war = rec.defense_by_surface[to]
  if war then rec.defense = move(WAR, war, rec.defense or {}) end
  rec.auto_by_surface[to], rec.left_by_surface[to], rec.defense_by_surface[to] = nil, nil, nil
  if not game.surfaces[from] then M.forget(rec, from) end -- (deleted under it: nobody comes back there)
end

-- The surface named `name` is gone for good.
function M.forget(rec, name)
  for _, key in ipairs({"auto_by_surface", "defense_by_surface", "left_by_surface"}) do
    if rec[key] then rec[key][name] = nil end
  end
end

-- The surface it is on, or was last, is gone, or cleared: what it has of it goes.
function M.forget_here(rec)
  local was = rec.auto
  rec.auto = nil
  keep_log(rec, was)
  move(STAYS, rec, {})
  move(WAR, rec.defense or {}, {})
end

-- `field` of every planet: where it stands first, then those it left, by name. ({} as a place: the record, or what was put away of it.)
function M.everywhere(rec, field)
  local out, names = {}, {}
  if rec[field] ~= nil then out[1] = rec end
  for name, kept in pairs(rec.left_by_surface or {}) do
    if kept[field] ~= nil then names[#names + 1] = name end
  end
  table.sort(names)
  for _, name in ipairs(names) do out[#out + 1] = rec.left_by_surface[name] end
  return out
end

-- The fields on none of the lists, of a record as it is now (the two-planets suite: what `check` can't read out of the code).
function M.unlisted(rec)
  local out = {}
  for _, of in ipairs({{"rec", rec, REC_STAYS .. " " .. REC_ALONG .. " " .. REC_KEPT}, {"rec.defense", rec.defense or {}, DEFENSE_STAYS .. " " .. DEFENSE_ALONG}}) do
    local known = {}
    for _, k in ipairs(words(of[3])) do known[k] = true end
    for k in pairs(of[2]) do
      if not known[k] then out[#out + 1] = of[1] .. "." .. tostring(k) end
    end
  end
  table.sort(out)
  return out
end

return M
