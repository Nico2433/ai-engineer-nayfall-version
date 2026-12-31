-- The owner's model lists in the window: the provider and model drop-downs, what a pick means.
local locate = require("scripts.core.where")
local state = require("scripts.ui.gui_state")
local captions = require("scripts.core.names")
local PANEL = state.PANEL
local LAYOUT = state.LAYOUT
local M = {}
local F -- (the gui facade: its hooks, models_of and picker_source, are read through it when called)
function M.init(facade) F = facade end

-- (A row of their own under the title bar, as wide as the body: two drop-downs in the title bar made the window wider than the chat.)
local PROVIDER_WIDTH = 130
local MODEL_MIN_WIDTH = 150
local CAPTION_MAX = 44

-- A caption cut to fit its drop-down or label (the full text stays in the tooltip).
local function cut(text, max)
  text = tostring(text)
  return #text > max and captions.cut(text, max - 3) .. "..." or text
end

-- A drop-down's rows and the one selected: the one in use, else a first row asking to choose, standing for `false`. A row already
-- selected raises no event when picked, so a row stands selected only when it is what's in use; the list is never empty.
-- `items` are the captions, `values` what the rows stand for.
local function choose_rows(items, values, in_use, prompt)
  if #values == 0 then return items, values, 0 end
  for i, v in ipairs(values) do if v == in_use then return items, values, i end end
  table.insert(items, 1, prompt)
  table.insert(values, 1, false)
  return items, values, 1
end

-- Fills the model drop-down with the models of the provider at `provider_index` (names in the tags, so a choice is
-- read by name, never by a row that may have changed); the active one selected when it is among them.
local function fill_model_list(list, view, provider_index)
  local provider = view.providers[provider_index]
  local items, names = {}, {}
  for i, e in ipairs(provider and provider.entries or {}) do
    items[i], names[i] = cut(e.model_label, CAPTION_MAX), e.name
  end
  local selected
  items, names, selected = choose_rows(items, names, view.active, {"ai-engineer-gui.choose-model"})
  list.items = items
  list.tags = {names = names}
  list.selected_index = selected
end

-- Fills the owner's two lists: the providers, then the models of the provider shown (the active model's, at first);
-- the model being switched to beside them, apart, by its label.
local function fill_models(player, row)
  local providers, list, pending = row.aie_provider, row.aie_model, row.model_pending
  if not (providers and list and pending) then return end
  -- (Of the engineer the window displays: its own model, else the default.)
  local view = F.models_of(player.index, row.parent.tags.shown)
  providers.visible = view ~= nil and #view.providers > 1
  list.visible = view ~= nil and #view.names > 0
  pending.visible = false
  row.visible = list.visible
  if not list.visible then return end
  local items, ids, shown = {}, {}, 1
  for i, p in ipairs(view.providers) do
    items[i], ids[i] = cut(p.label, 24), p.id
    for _, e in ipairs(p.entries) do if e.name == view.active then shown = i end end
  end
  providers.items = items
  providers.tags = {ids = ids}
  providers.selected_index = shown
  providers.tooltip = {"ai-engineer-gui.provider-tooltip"}
  fill_model_list(list, view, shown)
  local active_label
  for i, n in ipairs(view.names) do if n == view.active then active_label = view.labels[i] end end
  list.tooltip = {"ai-engineer-gui.model-tooltip", active_label or {"ai-engineer-gui.unknown"}}
  if view.pending and view.pending ~= view.active then
    local label = view.pending
    for i, n in ipairs(view.names) do if n == view.pending then label = view.labels[i] end end
    pending.caption = "-> " .. cut(label, CAPTION_MAX)
    pending.tooltip = {"ai-engineer-gui.pending-tooltip", label}
    pending.visible = true
  end
end

-- A provider picked in the owner's first list: the second shows that provider's models (nothing is chosen yet).
-- Returns whether the element was that list.
function M.provider_choice(player, element)
  if element.name ~= "aie_provider" or element.get_mod() ~= "ai-engineer-nayfall" then return false end
  local frame = player.gui.screen[PANEL]
  if not (frame and frame.valid and not frame.tags.guest) then return true end
  local view = F.models_of(player.index, frame.tags.shown)
  local list = frame.models.aie_model
  if view and list and element.selected_index > 0 then fill_model_list(list, {providers = view.providers, active = view.active}, element.selected_index) end
  return true
end

-- The owner's window shows the app's models again (published, chosen or refused). Guests' windows have no list.
function M.show_models(owner)
  local player = locate.player_of(owner)
  local frame = player and player.gui.screen[PANEL]
  if not (frame and frame.valid and frame.tags.layout == LAYOUT and not frame.tags.guest) then return end
  fill_models(player, frame.models)
end

-- The model name picked in the owner's list (by the name its row stood for when drawn), else nil: another
-- element, another mod's, a guest's window or nothing picked.
function M.model_choice(player, element)
  if element.name ~= "aie_model" or element.get_mod() ~= "ai-engineer-nayfall" then return nil end
  local frame = player.gui.screen[PANEL]
  if not (frame and frame.valid and not frame.tags.guest) then return nil end
  local names = element.tags and element.tags.names
  local name = type(names) == "table" and names[element.selected_index] or nil
  return type(name) == "string" and name or nil
end

M.PROVIDER_WIDTH = PROVIDER_WIDTH
M.MODEL_MIN_WIDTH = MODEL_MIN_WIDTH
M.fill_models = fill_models
M.choose_rows = choose_rows

return M
