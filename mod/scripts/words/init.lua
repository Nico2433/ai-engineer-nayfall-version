-- Data decides, words only tell: a reason is a code and its facts (names, numbers, positions, never a piece of a
-- sentence; a nested reason as `because`), and its sentence is made here, in the last place.
--
-- A folder's templates stand in words/<folder>_words.lua: `code = function(facts, to, say) return sentence end` (`say`: M.say, for a nested reason), the codes one name
-- space across the files. `to` is "player" for a player's version (which may then go through the game's locale), else
-- the model's.
local templates = {}
for _, of in ipairs({require("scripts.words.combat_words"), require("scripts.words.core_words"), require("scripts.words.crew_words"), require("scripts.words.job_words"), require("scripts.words.production_words")}) do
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

return M
