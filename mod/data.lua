-- A shortcut bar button and a key (Ctrl+Shift+E by default, rebindable in Controls) that open and close the
-- engineer's chat window, instead of typing /ai.
data:extend({
  {
    type = "custom-input",
    name = "ai-engineer-toggle",
    key_sequence = "CONTROL + SHIFT + E",
    consuming = "none",
    order = "a",
  },
  {
    type = "shortcut",
    name = "ai-engineer-toggle",
    action = "lua",
    associated_control_input = "ai-engineer-toggle",
    icon = "__ai-engineer__/thumbnail.png",
    icon_size = 144,
    small_icon = "__ai-engineer__/thumbnail.png",
    small_icon_size = 144,
    order = "z[ai-engineer]",
  },
})
