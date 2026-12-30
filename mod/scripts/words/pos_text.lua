local M = {}

-- A position in words, the one form everywhere a player or the model reads it: the real position, `(1.5,-2)`.
-- (`p`: {x, y} or {x = , y = }, as geometry.pos takes it.)
function M.short(p) return "(" .. string.format("%g", p.x or p[1]) .. "," .. string.format("%g", p.y or p[2]) .. ")" end

return M
