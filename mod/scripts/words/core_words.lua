-- The sentences of core/'s reasons (words/init.lua).
return {
  -- `packs`: what the research takes; `labs`: each lab that takes them, `locked` (its recipe) or else not working here.
  no_lab = function(r)
    local why = {}
    for _, lab in ipairs(r.labs) do why[#why + 1] = lab.name .. (lab.locked and "'s recipe is locked" or " doesn't work here") end
    return "no lab the engineer can make takes " .. (#r.packs > 0 and table.concat(r.packs, ", ") or "its packs") ..
      (#why > 0 and (" (" .. table.concat(why, "; ") .. ")") or "")
  end,
  -- Why the building that stands there stays (util.why_kept): said after what it is.
  kept_quality = function(r) return "is of " .. r.quality .. " quality" end,
  kept_better = function(r) return "is better than a " .. r.name end,
  kept_other_kind = function(r) return "is another kind of thing than a " .. r.name end,
}
