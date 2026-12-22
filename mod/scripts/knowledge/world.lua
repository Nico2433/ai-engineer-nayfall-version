-- What the engineer's world offers, read from the loaded game (any mods) rather than assumed from vanilla,
-- per surface and around home. Worked out on request (`/ai world`, the `world` op): it walks recipes,
-- technologies and the map, so it isn't for hot paths, and goals and the autopilot never read it (they ask
-- reach.lua themselves), except keep-busy's selector off Nauvis (milestones.lua), which reads the research
-- frontier as data (`frontier_facts`) and caches what it chooses.
--
-- The profile is split in two:
-- - static: facts of the planet, from what the surface's map generation places (never from what's near
--   home, never counts): resources, nature, the fluids of its tiles, what its items spoil into. The same
--   whatever is researched, mined or where home is. `brief` (in the system prompt) is made from these only.
-- - dynamic: facts that change as the force researches and mines, around home: patches, tile fluids and
--   nature near home with counts, what's makeable now (machines, materials, fuels, which fluids a pump
--   gives), imports, research by doing. `status` is made from these.
-- Every list is sorted and capped by count (no time cut-offs), so the same game gives the same text.
--
-- A facade over world_facts (indexes, map facts, frontier), world_profile (the decision walk, frontier_facts, profile), world_text
-- (brief, status, summary) and world_cache (the storage caches and their invalidation).
require("scripts.knowledge.world_facts")
local profile = require("scripts.knowledge.world_profile")
local text = require("scripts.knowledge.world_text")
local cache = require("scripts.knowledge.world_cache")
local M = {}

M.BRIEF_MAX = 900
M.STATUS_MAX = 600
text.init(M)
cache.init(M)

M.frontier_facts = profile.frontier_facts
M.frontier_step = profile.frontier_step
M.profile = profile.profile
M.source_summary = text.source_summary
M.brief = text.brief
M.status = text.status
M.summary = text.summary
M.rev = cache.rev
M.stale = cache.stale
M.forget_surface = cache.forget_surface
M.reset = cache.reset
M.static = cache.static
M.get = cache.get

return M
