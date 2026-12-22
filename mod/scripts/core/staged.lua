-- Lookup tables built from prototypes only, a slice a call: what the once-per-load memos share, so a caller
-- can spread a build over ticks. A build in progress is module state of the memo: a pure memo, whose result
-- is the same however it was sliced (and whether a peer sliced it at all).
local M = {}

-- The names of prototypes[kind], shared by every memo: `raw` in the prototypes' own order, `sorted` by name.
-- Sorting tens of thousands of names at once takes tens of ms, so with a budget each call does one part:
-- listing them, sorting one chunk, or merging the chunks pairwise once.
local CHUNK = 4000
local lists = {}
local function merge(a, from, mid, to, out)
  local i, j = from, mid + 1
  for k = from, to do
    if j > to or (i <= mid and a[i] <= a[j]) then out[k], i = a[i], i + 1
    else out[k], j = a[j], j + 1 end
  end
end
local function step_names(kind)
  local l = lists[kind]
  if not l then
    l = {raw = {}, work = {}, at = 1, width = CHUNK}
    for name in pairs(prototypes[kind]) do l.raw[#l.raw + 1] = name end
    lists[kind] = l
    return l
  end
  local n = #l.raw
  if l.at <= n then
    local chunk = {}
    local last = math.min(n, l.at + CHUNK - 1)
    for i = l.at, last do chunk[#chunk + 1] = l.raw[i] end
    table.sort(chunk)
    for i, name in ipairs(chunk) do l.work[l.at + i - 1] = name end
    l.at = last + 1
  elseif l.width < n then
    local out = {}
    for from = 1, n, 2 * l.width do
      merge(l.work, from, math.min(from + l.width - 1, n), math.min(from + 2 * l.width - 1, n), out)
    end
    l.work, l.width = out, 2 * l.width
  else
    l.sorted = l.work
  end
  return l
end

-- The sorted names of prototypes[kind] (read only). With `budget`, one part a call and nil until complete.
function M.names(kind, budget)
  local l = lists[kind]
  while not (l and l.sorted) do
    l = step_names(kind)
    if budget then break end
  end
  return l.sorted
end

-- The same names in the prototypes' own order, listed only (no sort).
function M.raw_names(kind)
  return (lists[kind] or step_names(kind)).raw
end

-- `stages`: in order, each {list = function(out, budget) (the names; nil while not ready), each =
-- function(out, name), cost = what one name costs against the budget (1 when nil)}. Each stage reads only
-- prototypes and what earlier stages put in `out`. `new()` makes `out`, `finish(out)` ends it (its sorts).
-- Returns step(budget): does about `budget` of the work (all when nil) and returns `out` once complete.
function M.new(stages, new, finish)
  local out, done, at, names = nil, nil, 1, nil
  local stage = 1
  local function step(budget)
    if done then return done end
    out = out or new()
    local left = budget
    while stage <= #stages do
      local s = stages[stage]
      if not names then
        names, at = s.list(out, budget), 1
        -- (Listing is a call's work of its own.)
        if budget then return nil end
      end
      local cost = s.cost or 1
      local last = left and math.min(#names, at + math.max(1, math.floor(left / cost)) - 1) or #names
      if left then left = left - (last - at + 1) * cost end
      while at <= last do
        s.each(out, names[at])
        at = at + 1
      end
      if at <= #names then return nil end
      stage, names = stage + 1, nil
      if budget then return nil end
    end
    if finish then finish(out) end
    done = out
    return done
  end
  return step
end

return M
