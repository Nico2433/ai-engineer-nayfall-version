-- Whether a unit of prototype `proto` walks faster than the engineer `e` does now (armor and exoskeletons count): one answer for the
-- kiting, the capsules and the estimates.
return function(e, proto)
  local ok, speed = pcall(function() return proto.speed end)
  return ok and speed ~= nil and speed > e.character_running_speed + 0.005
end
