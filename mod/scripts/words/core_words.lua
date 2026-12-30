-- The sentences of core/'s reasons (words/init.lua).
return {
  -- `packs`: what the research takes; `labs`: each lab that takes them, `locked` (its recipe) or else not working here.
  no_lab = function(r)
    local why = {}
    for _, lab in ipairs(r.labs) do why[#why + 1] = lab.name .. (lab.locked and "'s recipe is locked" or " doesn't work here") end
    return "no lab the engineer can make takes " .. (#r.packs > 0 and table.concat(r.packs, ", ") or "its packs") ..
      (#why > 0 and (" (" .. table.concat(why, "; ") .. ")") or "")
  end,
}
