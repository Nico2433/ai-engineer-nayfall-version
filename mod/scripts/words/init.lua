-- Data decides, words only tell: a reason is a code and its facts (names, numbers, positions, never a piece of a
-- sentence; a nested reason as `because`), and its sentence is made here, in the last place.
--
-- A folder's templates stand in words/<folder>_words.lua: `code = function(facts, to, say) return sentence end` (`say`: M.say, for a nested reason), the codes one name
-- space across the files. `to` is "player" for a player's version (which may then go through the game's locale), else
-- the model's.
local templates = {}
for _, of in ipairs({require("scripts.words.auto_words"), require("scripts.words.block_wait_words"), require("scripts.words.combat_words"), require("scripts.words.core_words"),
  require("scripts.words.crew_words"), require("scripts.words.goal_words"), require("scripts.words.job_words"), require("scripts.words.knowledge_words"), require("scripts.words.line_words"),
  require("scripts.words.production_words"), require("scripts.words.wing_words")}) do
  for code, template in pairs(of) do
    assert(not templates[code], code)
    templates[code] = template
  end
end

local M = {}

-- `reason`: a table with its code (and `words` beside it while it has no template), a bare code (a search that says no
-- thousands of times makes no table), or a sentence a save of an older mod kept: shown as it is. Only here is a sentence
-- told from a code, and by having a template, not by its look.
function M.say(reason, to)
  local bare = type(reason) == "string"
  local template = templates[bare and reason or reason.code]
  if template then return template(bare and {code = reason} or reason, to, M.say) end
  return bare and reason or reason.words or "no reason given"
end

-- The same for a reason that may be nil or have no template yet: nil then, and the caller says what it said before.
function M.made(reason, to)
  local template = reason and templates[reason.code]
  return template and template(reason, to, M.say) or nil
end

-- `wrapper` (a reason) said of `why`, its `because`: data when `why` is data, else the sentence at once.
function M.wrap(why, wrapper)
  wrapper.because = why
  if type(why) == "string" then return M.say(wrapper) end
  return wrapper
end

-- What a goal's end says to its owner, as a sentence: a stopped one's reason as a player reads it (goal_words goal_told),
-- `said` (the goal's kept words) otherwise.
function M.told(goal, said)
  if goal.status == "BLOCKED" then said = M.say({code = "goal_told", blockers = goal.blockers, said = said}, "player") end
  return said:sub(1, 1):upper() .. said:sub(2) .. "."
end

-- A wait without its "waiting for ": a sentence here, data as it is.
function M.waited(why)
  if type(why) == "string" then return (why:gsub("^waiting for ", "")) end
  return why
end

return M
