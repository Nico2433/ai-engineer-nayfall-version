-- Map settings (runtime-global): only admins change them, in game, and they take effect at once.
-- Never put an API key or anything private here: these are saved in the map and sent to every player.
data:extend({
  {
    type = "bool-setting",
    name = "ai-engineer-teleport-when-stuck",
    setting_type = "runtime-global",
    default_value = true,
    order = "a",
  },
  {
    -- Who besides the owner may talk to an engineer, whatever model plays it (access.may_talk).
    type = "string-setting",
    name = "ai-engineer-access",
    setting_type = "runtime-global",
    default_value = "owner",
    allowed_values = {"owner", "whitelist", "everyone"},
    order = "b",
  },
  {
    type = "string-setting",
    name = "ai-engineer-whitelist",
    setting_type = "runtime-global",
    default_value = "",
    allow_blank = true,
    order = "c",
  },
  {
    type = "string-setting",
    name = "ai-engineer-blacklist",
    setting_type = "runtime-global",
    default_value = "",
    allow_blank = true,
    order = "d",
  },
  {
    -- Engineers one player may have (dead and offline ones count, engineers assigned to them don't). Lowering it deletes nobody.
    type = "int-setting",
    name = "ai-engineer-max-per-player",
    setting_type = "runtime-global",
    default_value = 3,
    minimum_value = 1,
    maximum_value = 8,
    order = "bb",
  },
  {
    type = "bool-setting",
    name = "ai-engineer-allow-cheats",
    setting_type = "runtime-global",
    default_value = false,
    order = "e",
  },
  {
    type = "bool-setting",
    name = "ai-engineer-respect-pollution",
    setting_type = "runtime-global",
    default_value = true,
    order = "f",
  },
  {
    -- Engineers take what they need from their force's automated production (scripts/production/base_supply.lua):
    -- other players' builds too, so an admin opts in.
    type = "bool-setting",
    name = "ai-engineer-use-force-production",
    setting_type = "runtime-global",
    default_value = false,
    order = "g",
  },
  {
    -- Engineers reveal the map around themselves like a player does (scripts/crew/chart.lua).
    type = "bool-setting",
    name = "ai-engineer-chart-around-engineers",
    setting_type = "runtime-global",
    default_value = true,
    order = "h",
  },
})
