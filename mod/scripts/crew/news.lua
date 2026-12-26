-- What keep-busy keeps of an engineer (`rec.auto`) and how what it does is said: a line in the log the app and `observe` read (note), to its
-- owner in the chat window too (tell). Below everything that has something to say: the goals, the fights and keep-busy itself.
local where = require("scripts.core.where")
local gui = require("scripts.ui.gui")
local M = {}

function M.state(rec)
  rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}}
  return rec.auto
end

-- What the build order did, for the app's terminal (it gets the last lines with each poll) and as a log
-- line in the owner's chat window (unless `told`: tell shows it as a progress line instead).
local LOG_KEEP = 20
function M.note(rec, text, told)
  local s = M.state(rec)
  s.log = s.log or {}
  if #s.log > 0 and s.log[#s.log].text == text then return end
  -- (Off Nauvis a goal's job and keep-busy's waiting line alternate while one waits on the other: a line
  -- among the last few isn't said again.)
  if s.route == "general" then
    for i = math.max(1, #s.log - 3), #s.log do
      if s.log[i].text == text then return end
    end
  end
  s.log_n = (s.log_n or 0) + 1
  s.log[#s.log + 1] = {n = s.log_n, text = text}
  if #s.log > LOG_KEEP then table.remove(s.log, 1) end
  local player = not told and where.owner_player(rec) or nil
  if player then gui.note(rec.id, "build order: " .. text) end
end

-- Tell the owner in the chat window (as a grey progress line), and keep it for observe.
function M.tell(rec, text)
  local s = M.state(rec)
  s.news = text
  M.note(rec, text, true)
  local player = where.owner_player(rec)
  if player then gui.log(rec.id, rec.name or "Engineer", text, true) end
end

-- The same failure said once: again only when the reason is another (what was given up is tried again after a while).
function M.tell_once(rec, key, text)
  local s = M.state(rec)
  s.said = s.said or {}
  if s.said[key] == text then return end
  s.said[key] = text
  M.tell(rec, text)
end

return M
