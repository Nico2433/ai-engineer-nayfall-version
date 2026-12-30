-- What a turret shoots first: a siege puts target filters on its support turrets and takes them off again. Both ways are here.
local M = {}

-- The turrets of `turrets` shoot only the prototypes named - the first name first - and ignore the rest (LuaEntity.priority_targets
-- and ignore_unprioritised_targets). `names`: enemy prototype names, in the order to be shot. `only`: they ignore the rest even
-- with none named, and then shoot nothing. Returns how many turrets were set.
function M.set(turrets, names, only)
  local n = 0
  for _, t in ipairs(turrets) do
    if t.valid and (t.type == "ammo-turret" or t.type == "electric-turret" or t.type == "fluid-turret" or t.type == "artillery-turret") then
      local ok = pcall(function()
        for i = #t.priority_targets, 1, -1 do t.set_priority_target(i, nil) end
        for i, name in ipairs(names) do t.set_priority_target(i, name) end
        t.ignore_unprioritised_targets = only or #names > 0
      end)
      if ok then n = n + 1 end
    end
  end
  return n
end

-- Back to targeting as they like: no priorities, nothing ignored.
function M.clear(turrets)
  for _, t in ipairs(turrets) do
    if t.valid then
      pcall(function()
        for i = #t.priority_targets, 1, -1 do t.set_priority_target(i, nil) end
        t.ignore_unprioritised_targets = false
      end)
    end
  end
end

-- What a siege `job` has filtered, taken off: the turrets would shoot only worms and nests for good.
function M.off(job)
  if job.siege and job.siege.filtered then M.clear(job.siege.filtered) job.siege.filtered = nil end
end

return M
