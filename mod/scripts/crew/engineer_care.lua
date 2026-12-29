-- Looking after itself: light armor, fish, healing (jobs.tick calls care every 15 ticks).
local worn_hand = require("scripts.crew.worn")
local locate = require("scripts.core.where")
local threat = require("scripts.knowledge.threat")
local crafts = require("scripts.crew.crafts")
local gui = require("scripts.ui.gui")
local kit = require("scripts.crew.engineer_kit")
local sorted = require("scripts.core.sorted")
local M = {}
local F -- (the engineer facade: its hooks shoot_guard, wear_best, select_gun, use_capsules are read through it when called)
function M.init(facade) F = facade end

-- The fish of this game that give something that heals, and what they give (prototypes; made once per load).
local fish_names, fish_gives
local function healing_fish()
  if not fish_names then
    local heals, gives = {}, {}
    for _, h in ipairs(threat.heal_items()) do heals[h.name] = true end
    fish_names = {}
    for _, name in ipairs(sorted.keys(prototypes.get_entity_filtered{{filter = "type", type = "fish"}})) do
      local yields
      for _, p in ipairs(prototypes.entity[name].mineable_properties.products or {}) do
        if p.type == "item" and heals[p.name] then gives[p.name], yields = true, true end
      end
      if yields then fish_names[#fish_names + 1] = name end
    end
    fish_gives = sorted.keys(gives)
  end
  return fish_names, fish_gives
end

-- Looking after itself like a player early on, keep-busy on or off (jobs.tick calls this every 15 ticks):
-- light armor crafted as soon as it has the plates while idle, and worn; a couple of fish caught whenever
-- it passes within reach of them; and a fish eaten when its health is low. `engaged`: jobs_break gives armour no turn now.
local FISH_KEEP = 2
local FISH_COOLDOWN = 30 -- ticks between fish, as for a player
local ARMOR_AGAIN = 300
function M.care(rec, engaged)
  kit.give_kit(rec) -- (only while it's still waiting for its land to be generated)
  local e = rec.entity
  if F.wear_best and not engaged then F.wear_best(rec) end -- (defense.lua: better armor handed over)
  local armor = e.get_inventory(defines.inventory.character_armor)
  if armor and armor.is_empty() and not rec.swap then
    -- The best armor held or hand-craftable now, by the combat code's own value (no enemies at hand: resistances and grid).
    local defense = F.armor_help -- (set by defense_arm.lua: defense requires the engineer, and nothing is required at runtime)
    local pick, best, held = nil, -1, false
    if defense then
      -- Wear the best armor held; only when none is held, craft the best craftable.
      for _, a in ipairs(defense.items_of_type("armor")) do
        local v = defense.armor_value(a, {})
        if v > best and e.get_item_count(a) > 0 then pick, best, held = a, v, true end
      end
      -- (Craftable: not of what it was sent for or set aside: crafts.spoken_for.)
      -- (With none held and none craftable, what can be crafted is asked again only after ARMOR_AGAIN ticks: valuing and
      -- asking every armor four times a second for the whole early game is waste.)
      if not held and game.tick >= (rec.armor_again or 0) then
        for _, a in ipairs(defense.items_of_type("armor")) do
          local v = defense.armor_value(a, {})
          if v > best and crafts.available(rec, a, "care") > 0 and not crafts.spoken_for(rec, a, 1, "kit") then pick, best = a, v end
        end
        if not pick then rec.armor_again = game.tick + ARMOR_AGAIN end
      end
    end
    if pick and held then
      local stack = e.get_main_inventory().find_item_stack(pick)
      if stack and worn_hand.exchange(e.get_main_inventory(), armor[1], stack) then
        local player = locate.owner_player(rec)
        if player and player.connected then gui.note(rec.id, "Put on " .. pick .. ".") end
      end
    elseif pick and not engaged and not crafts.pending(rec, pick) and not defense.plates_for_rounds(rec) then
      -- (Not while the upkeep is about to load a gun: it needs the same plates for magazines, ammo first.)
      -- Queued quietly: its end doesn't wake the AI.
      crafts.order(rec, {recipe = pick, count = 1, by = "care", quiet = true}) -- (survival: allowed while automatic crafting is stopped)
    end
  end
  -- Healing: whatever the game says heals (threat.heal: a use-on-self capsule's negative damage), worn when health is low (half; sooner
  -- in a fight). Used through the held stack, LuaItemStack.use_capsule(character, own position): the game's own action, its own
  -- heal (probed on 2.1 for a player-less character: the item is used up and the health added, raw fish +80). Only the pause between
  -- two is the mod's (FISH_COOLDOWN).
  local threshold = (rec.job and rec.job.kind == "evade") and 0.6 or 0.5
  if e.health < e.max_health * threshold and game.tick >= (rec.ate_at or 0) + FISH_COOLDOWN then
    for _, h in ipairs(threat.heal_items()) do
      local stack = e.get_item_count(h.name) > 0 and e.get_main_inventory().find_item_stack(h.name)
      if stack then
        local before = e.health
        if pcall(stack.use_capsule, e, e.position) then
          rec.ate_at = game.tick
          rec.healed = {item = h.name, amount = math.max(0, e.health - before), tick = game.tick}
          break
        end
      end
    end
  end
  local names, gives = healing_fish()
  if not names[1] then return end
  local fish = 0
  for _, name in ipairs(gives) do fish = fish + e.get_item_count(name) end
  if fish < FISH_KEEP then
    local near = e.surface.find_entities_filtered{name = names, position = e.position, radius = e.reach_distance, limit = 1}[1]
    if near then e.mine_entity(near) end
  end
end

return M
