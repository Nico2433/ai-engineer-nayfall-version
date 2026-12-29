-- The sentences of job/'s reasons (words/init.lua).
return {
  -- `plant`, `secs`: mining, with only plants near home that are still growing.
  growing = function(r)
    return r.plant .. " near home still growing, ready in " .. r.secs .. " s; call remind_me(seconds=" ..
      math.min(r.secs + 5, 600) .. ") and mine it then"
  end,
}
