-- Job part, job kinds walk, follow and come.
local util = require("scripts.core.util")
local locate = require("scripts.core.where")
local engineer = require("scripts.crew.engineer")
local jobs_walking = require("scripts.job.jobs_walking")
local approach, check_safe, walk_radius = jobs_walking.approach, jobs_walking.check_safe, jobs_walking.walk_radius
local jobs_policy = require("scripts.job.jobs_policy")
local player_arg, receiver = jobs_policy.player_arg, jobs_policy.receiver

local P = {}

local kind_walk = {
  start = function(rec, args)
    local target = {x = args.x, y = args.y}
    check_safe(rec, target)
    return {target = target, radius = walk_radius(rec.entity.surface, target), describe = "walking to " .. serpent.line({args.x, args.y})}
  end,
  tick = function(rec, job)
    -- (`loose`, for a walk inside another job: no definite "no path" ends it, it heads straight and the stuck handling decides.)
    if approach(rec, job, job.target, job.radius or 1.5, not job.loose) then
      local result = {position = util.pos(rec.entity.position)}
      -- (Stuck on the way and the setting on: it was carried over, not walked: not "arrived" by walking.)
      local jumped = job.walk and job.walk.teleported
      if jumped then
        result.teleported = jumped
        util.by_script(result, "teleported " .. jumped.distance .. " tiles when stuck (setting ai-engineer-teleport-when-stuck), not walked all the way")
      end
      return result
    end
  end,
}

local kind_follow = {
  start = function(rec)
    return {describe = "following you", owner = rec.owner}
  end,
  tick = function(rec, job)
    local player = locate.owner_player(job)
    local character = player and player.connected and (player.character or player)
    if not (character and character.valid and character.surface == rec.entity.surface) then
      engineer.halt(rec)
      return nil
    end
    -- Re-target only when the owner has moved away from the current goal.
    local goal = job.walk and job.walk.target
    if not goal or util.distance(goal, character.position) > 4 then goal = character.position end
    approach(rec, job, goal, 3)
    return nil
  end,
}

-- Walk over to the owner (or a named player) and stop there, unlike follow, which never ends.
local kind_come = {
  start = function(rec, args)
    local player = player_arg(rec, args.player)
    if not receiver(rec, player) then
      util.fail((player or "Your owner") .. " isn't here (not in the game, or on another surface)")
    end
    return {player = player, describe = "coming to " .. (player or "you")}
  end,
  tick = function(rec, job)
    local character = receiver(rec, job.player)
    if not character then util.fail((job.player or "Your owner") .. " left") end
    -- Re-target only when they've moved away from the current goal, as follow does.
    local goal = job.walk and job.walk.target
    if not goal or util.distance(goal, character.position) > 3 then goal = character.position end
    if not approach(rec, job, goal, 3) then return nil end
    if util.distance(rec.entity.position, character.position) > 4 then return nil end
    return {position = util.pos(rec.entity.position)}
  end,
}

P.kind_walk = kind_walk
P.kind_follow = kind_follow
P.kind_come = kind_come

return P
