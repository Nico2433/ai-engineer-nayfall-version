-- The tasks panel beside the chat: the queue and goals as cards with their buttons.
local state = require("scripts.ui.gui_state")
local SIDE_WIDTH = state.SIDE_WIDTH
local side_open = state.side_open
local window = require("scripts.ui.gui_window")
local panel = window.panel
local apply_size = window.apply_size
local M = {}

-- Opens or closes the tasks panel to the right of the chat; returns "tasks" when it's now open.
-- The window widens to the right, moving left if that would put it off the screen.
function M.toggle_view(player)
  storage.chat_view = storage.chat_view or {}
  local open = not side_open(player)
  storage.chat_view[player.index] = open and "tasks" or nil
  local frame = panel(player)
  if frame then
    frame.body.side.visible = open
    apply_size(player, frame)
  end
  return open and "tasks" or "chat"
end

function M.showing_tasks(player)
  return panel(player) ~= nil and side_open(player)
end

local STATUS_COLORS = {ACTIVE = "0.5,0.9,0.5", PAUSED = "0.6,0.6,0.6", PAUSED_BY_OWNER = "0.9,0.8,0.4", BLOCKED = "1,0.45,0.4", COMPLETE = "0.55,0.75,1",
  running = "0.5,0.9,0.5", queued = "0.75,0.75,0.75", done = "0.55,0.75,1", failed = "1,0.45,0.4", cancelled = "0.6,0.6,0.6"}

-- A section title with a line under it.
local function section(pane, caption, extra)
  local head = pane.add{type = "flow", direction = "horizontal"}
  head.style.vertical_align = "center"
  head.style.top_margin = 6
  head.add{type = "label", caption = caption, style = "caption_label"}
  if extra then extra(head) end
  local line = pane.add{type = "line", direction = "horizontal"}
  line.style.top_margin = 2
  line.style.bottom_margin = 2
  return head
end

local function spacer(parent)
  local s = parent.add{type = "empty-widget"}
  s.style.horizontally_stretchable = true
  return s
end

local function button(parent, sprite, tooltip, tags)
  local b = parent.add{type = "sprite-button", sprite = sprite, tooltip = tooltip, style = "tool_button", tags = tags}
  b.style.size = 24
  b.style.padding = 2
  return b
end

-- An item's icon and name ("[item=stone-brick] Stone brick"), or the name as written for anything else.
local function item_caption(name)
  if prototypes.item[name] then return {"", "[item=" .. name .. "] ", prototypes.item[name].localised_name} end
  if prototypes.fluid[name] then return {"", "[fluid=" .. name .. "] ", prototypes.fluid[name].localised_name} end
  return name
end

-- A card: a title line, a grey detail line under it, and buttons on the right.
local function card(pane, title, detail, tooltip)
  local row = pane.add{type = "flow", direction = "horizontal"}
  row.style.vertical_align = "center"
  row.style.horizontal_spacing = 4
  row.style.bottom_margin = 4
  local text = row.add{type = "flow", direction = "vertical"}
  text.style.vertical_spacing = 0
  text.style.horizontally_stretchable = true
  local t = text.add{type = "label", caption = title, tooltip = tooltip}
  t.style.single_line = false
  t.style.maximal_width = SIDE_WIDTH - 110
  if detail and detail ~= "" then
    local d = text.add{type = "label", caption = detail, tooltip = tooltip}
    d.style.single_line = false
    d.style.font = "default-small"
    d.style.font_color = {0.65, 0.65, 0.65}
    d.style.maximal_width = SIDE_WIDTH - 110
  end
  return row
end

local function status_tag(status)
  return "[color=" .. (STATUS_COLORS[status] or "0.8,0.8,0.8") .. "]" .. status:lower() .. "[/color]"
end

-- A goal's next step without the planner's "[available] " prefix.
local function step_text(text)
  return text and (text:gsub("^%[[%a_ ]+%]%s*", "")) or nil
end

-- " · on Nauvis, waits there for its return": what is of a planet the engineer isn't on (its surface's name, or nil).
local function held_on(on)
  local place = on and prototypes.space_location[on]
  return on and {"", " · ", {"ai-engineer-gui.held-on", place and place.localised_name or on}} or ""
end

-- Fills the tasks panel: `v` from bridge.tasks_view (now, paused, tasks, goals). A guest's (`readonly`) has
-- no buttons: the queue and goals are the owner's to change.
-- (Nothing changed since: the panel isn't built again. What it shows is kept on the pane, in the game's own state: a
-- peer that just joined must skip the same rebuilds as the others, or their GUIs differ.)
function M.show_tasks(player, v, readonly)
  local frame = panel(player)
  if not frame then return end
  local button = readonly and function() end or button
  local pane = frame.body.side.tasks
  local key = (readonly and "r" or "w") .. serpent.line(v, {comment = false, nocode = true})
  if pane.tags.view == key and #pane.children > 0 then return end
  pane.tags = {view = key}
  pane.clear()

  section(pane, {"ai-engineer-gui.now"})
  card(pane, v.now and ("[img=utility/status_working] " .. v.now) or {"", "[img=utility/status_blue] ", {"ai-engineer-gui.idle"}})

  section(pane, {"", {"ai-engineer-gui.queue"}, v.paused and {"", "  [color=0.6,0.6,0.6](", {"ai-engineer-gui.queue-paused"}, ")[/color]"} or ""}, function(head)
    spacer(head)
    if v.paused then button(head, "utility/play", {"ai-engineer-gui.resume-queue"}, {aie_queue = "resume"})
    else button(head, "utility/pause", {"ai-engineer-gui.pause-queue"}, {aie_queue = "pause"}) end
    button(head, "utility/trash", {"ai-engineer-gui.cancel-queue"}, {aie_queue = "clear"})
  end)
  local open, done = 0, {}
  for _, t in ipairs(v.tasks or {}) do
    if t.status == "queued" or t.status == "running" then
      open = open + 1
      local row = card(pane, (t.status == "running" and "[img=utility/status_working] " or "") .. t.title,
        {"", status_tag(t.status), held_on(t.on), t.by == "owner" and "" or {"", " · ", {"ai-engineer-gui.queued-by-ai"}}, " · ", t.tool}, t.tool)
      if t.status == "queued" then
        button(row, "utility/speed_up", {"ai-engineer-gui.do-next"}, {aie_task = t.id, act = "now"})
        button(row, "utility/collapse", {"ai-engineer-gui.move-up"}, {aie_task = t.id, act = "up"})
        button(row, "utility/down_arrow", {"ai-engineer-gui.move-down"}, {aie_task = t.id, act = "down"})
      end
      button(row, "utility/close", {"ai-engineer-gui.cancel"}, {aie_task = t.id, act = "cancel"})
    else
      done[#done + 1] = t
    end
  end
  if open == 0 then card(pane, {"", "[color=0.6,0.6,0.6]", {"ai-engineer-gui.nothing-queued"}, "[/color]"}, {"ai-engineer-gui.nothing-queued-hint"}) end
  for i = #done, math.max(1, #done - 4), -1 do
    local t = done[i]
    card(pane, "[color=0.65,0.65,0.65]" .. t.title .. "[/color]", status_tag(t.status) .. (t.reason and (" · " .. t.reason) or ""))
  end

  if v.goals and #v.goals > 0 then
    section(pane, {"ai-engineer-gui.goals"})
    for _, g in ipairs(v.goals) do
      local detail = {"", status_tag(g.status), " · ", tostring(g.per_second or g.target_per_second), "/s",
        held_on(g.on),
        g.measured_per_second and {"", " · ", {"ai-engineer-gui.goal-measured", tostring(g.measured_per_second)}} or "",
        g.fed and g.fed:find("^by hand") and {"", " · ", {"ai-engineer-gui.goal-fed-by-hand"}} or "",
        g.next and {"", " · ", {"ai-engineer-gui.goal-next", step_text(g.next)}} or "",
        g.status == "BLOCKED" and g.reason and (" · " .. g.reason) or ""}
      local row = card(pane, item_caption(g.item), detail, g.problem or g.verified or g.reason)
      if g.status == "PAUSED" or g.status == "PAUSED_BY_OWNER" then button(row, "utility/play", {"ai-engineer-gui.resume-goal"}, {aie_goal = g.id, act = "resume"})
      elseif g.status == "ACTIVE" or g.status == "COMPLETE" then button(row, "utility/pause", {"ai-engineer-gui.pause-goal"}, {aie_goal = g.id, act = "pause"}) end
      button(row, "utility/close", {"ai-engineer-gui.cancel-goal"}, {aie_goal = g.id, act = "cancel"})
    end
  end
end


return M
