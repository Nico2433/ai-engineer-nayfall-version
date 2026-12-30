-- The sentences of combat/'s and knowledge/threat's reasons (words/init.lua).
return {
  -- `name`: the thing inside the blast; `mine`, else `force`: whose it is.
  would_hit = function(r) return "it would reach " .. (r.mine and ("my " .. r.name) or (r.name .. (r.force and (" of force " .. r.force) or ""))) end,
  would_hit_me = function() return "it would reach me" end,
  no_safe_side = function(r) return "a " .. r.gun .. " reaches the turret and it has no safe side" end,
  harm_unread = function(r, to, say) return "the harm of " .. r.unit .. " can't be read: " .. say(r.because, to) end,
  enemies_at_turret = function(r) return r.n .. " enemies are at it (" .. r.unit .. "), more than I, or the turrets once loaded, come through" end,
  unread_body = function() return "it hurts with its body and its territory, which no attack of its prototype tells" end,
  unread_feet = function() return "its feet hurt, and how often they come down isn't in its prototype" end,
  unread_ammo = function() return "what it deals is its ammunition's" end,
  sally_elsewhere = function() return "it isn't where I am" end,
  sally_hurt = function() return "I'm hurt" end,
  sally_stopped = function() return "I was stopped, and until a new message or Autopilot turned on I only do what I'm asked" end,
  errands_off = function() return "my own errands are switched off (defense kit)" end,
  sally_aboard = function() return "I'm aboard a vehicle" end,
  -- `other`: what is bitten is another player's; `doing`: the job's own line.
  sally_busy = function(r) return (r.other and "it's another player's and " or "") .. "I'm busy" .. (r.doing and (": " .. r.doing) or "") end,
  sally_far = function(r) return "it's " .. r.tiles .. " tiles off and I go " .. r.most .. " at most" end,
  sally_following = function() return "I'm following someone who isn't near it" end,
  artillery_not_placed = function(r, to, say) return "the artillery couldn't be placed, so nothing was fortified: " .. say(r.because, to) end,
  artillery_unfortified = function(r, to, say) return "the artillery stands at " .. serpent.line({x = r.at.x, y = r.at.y}) .. ", but no turrets or walls round it: " .. say(r.because, to) end,
}
