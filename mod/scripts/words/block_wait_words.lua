-- The sentences of a block waiting for enemies, or for somebody standing on its ground (production/block_parts; words/init.lua).
return {
  -- A block whose ghosts aren't built for the enemies there or on the way (block_parts): `because`, what was seen (way_seen).
  block_enemies = function(r, to, say) return "enemies are on the way to it: " .. say(r.because, to) end,
  block_stood_on = function(r) return r.who .. " stands where its " .. r.name .. " goes, at (" .. r.at.x .. "," .. r.at.y .. ")" end,
  block_waits_body = function(r, to, say)
    return "The " .. r.goal .. " block waits: " .. say(r.because, to) .. ". It goes on as soon as they step off"
  end,
  block_doing_waits = function(r, to, say) return "waiting: " .. say(r.because, to) end,
  block_waits_enemies = function(r, to, say)
    return "The " .. r.goal .. " block waits, " .. say(r.because, to) .. ". I go on when they're gone; clear them, or bring me gun and armor, and it goes sooner"
  end,
}
