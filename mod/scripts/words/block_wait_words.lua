-- The sentences of a block waiting for enemies (production/block_parts; words/init.lua).
return {
  -- A block whose ghosts aren't built for the enemies there or on the way (block_parts): `because`, what was seen (way_seen).
  block_enemies = function(r, to, say) return "enemies are on the way to it: " .. say(r.because, to) end,
  block_doing_waits = function(r, to, say) return "waiting: " .. say(r.because, to) end,
  block_waits_enemies = function(r, to, say)
    return "The " .. r.goal .. " block waits, " .. say(r.because, to) .. ". I go on when they're gone; clear them, or bring me gun and armor, and it goes sooner"
  end,
}
