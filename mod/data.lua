-- A shortcut bar button and a key (Ctrl+Shift+E by default, rebindable in Controls) that open and close the
-- engineer's chat window, instead of typing /ai.
data:extend({
  {
    type = "custom-input",
    name = "ai-engineer-toggle",
    key_sequence = "CONTROL + SHIFT + E",
    -- (The game's prototype explorer is on these keys: without this, one press opens both. Other mods' shortcuts still fire.)
    consuming = "game-only",
    order = "a",
  },
  {
    type = "shortcut",
    name = "ai-engineer-toggle",
    action = "lua",
    associated_control_input = "ai-engineer-toggle",
    -- Drawn like the game's own (data/base/graphics/icons/shortcut-toolbar/mip): a dark silhouette on
    -- transparency for the default grey button, each file the icon and its half-size mip side by side.
    icon = "__ai-engineer-nayfall__/graphics/shortcut-x56.png",
    icon_size = 56,
    small_icon = "__ai-engineer-nayfall__/graphics/shortcut-x24.png",
    small_icon_size = 24,
    order = "z[ai-engineer]",
  },
  -- The chat window's own buttons, drawn like the game's utility sprites (32 px at half scale, a mip beside):
  -- white for the title bar's dark buttons, dark for the footer's light tool buttons.
  {
    type = "sprite",
    name = "aie-size",
    filename = "__ai-engineer-nayfall__/graphics/size.png",
    size = 32,
    scale = 0.5,
    mipmap_count = 2,
    flags = {"gui-icon"},
  },
  {
    -- (The game's list_view is dark: nearly invisible on the title bar's dark buttons.)
    type = "sprite",
    name = "aie-tasks",
    filename = "__ai-engineer-nayfall__/graphics/tasks.png",
    size = 32,
    scale = 0.5,
    mipmap_count = 2,
    flags = {"gui-icon"},
  },
  {
    type = "sprite",
    name = "aie-log-lines",
    filename = "__ai-engineer-nayfall__/graphics/log-lines.png",
    size = 32,
    scale = 0.5,
    mipmap_count = 2,
    flags = {"gui-icon"},
  },
})
