-- The sentences of why a goal is blocked or not built as asked: bus blocks, outposts, farms (words/init.lua).
local by_hand = require("scripts.words.by_hand")
local pos_text = require("scripts.words.pos_text")
local bounded = require("scripts.words.bounded").bounded
local next_step = require("scripts.words.bounded").next_step

local function at(p) return pos_text.short(p) end

-- The taps' steps that stay in, the first three.
local function left(l)
  local out = {}
  for n, s in ipairs(l.list) do out[n] = s.name .. (s.line and (" on the " .. s.line .. " line") or " of a branch") .. " at " .. at(s.at) end
  return table.concat(out, ", ") .. (l.more and (" and " .. l.more .. " more") or "")
end

-- What a block needs beside the bus (`room`: none where the reason is the taps).
local function needs(room)
  return "the block needs " .. room.w .. " by " .. room.h .. " tiles beside the bus, with a free tile on both sides and past its end, and its taps on the lines"
end
-- Said ahead of why, to the model; after it, in the same sentence, to the player: who is told a goal is stopped reads one sentence.
local function room_for(room, to) return room and to ~= "player" and (needs(room) .. ". ") or "" end
local function room_after(room, to) return room and to == "player" and (" (" .. needs(room) .. ")") or "" end

local function asked_side(r) return r.first .. " of the bus" .. (r.named and " (the side you asked for): " or " (the side you marked): ") end

local function stopped(job, to, say) return job and (" (" .. say(job, to) .. ")") or "" end

-- A reason as a player reads it: no goal numbers, no codes, no advice meant for the model.
local function plain(why)
  why = why:gsub("e%.g%. ", "e.g.\1")
  why = why:gsub("^g%d+ is blocked: ", ""):gsub("^[A-Z_]+: ", ""):gsub(" %(a lower rate won't help%)", "")
  why = why:gsub("; by hand instead.*$", ""):gsub(", then ask again", ""):gsub("g%d+, which", "a goal that"):gsub("you cancelled g%d+", "you cancelled the goal")
  -- (The first sentence says what is missing; the rest tells the model which tools to call.)
  return (why:gsub("%. .*$", ""):gsub("%.$", ""):gsub("\1", " "))
end

-- Said whole to the player: what follows their first sentence is for them too (what to bring, where to mark, to resume).
local WHOLE = {block_no_room = true, block_other_side = true, block_waits_for = true, block_waits_enemies = true, bring_parts = true,
  bus_ghosts = true, bus_no_line_alone = true, bus_no_lines = true, bus_not_carried = true, no_way_either = true, ghosts_unbuilt = true, gone_from_game = true,
  gone_resume = true, player_ghosts = true, taps_cant_get = true, taps_not_taken_back = true, which_main_bus = true, wrong_side = true}

return {
  for_player = function(r, to, say)
    local why = say(r.because, to)
    if to ~= "player" or type(r.because) == "table" and WHOLE[r.because.code] then return why end
    return plain(why)
  end,
  -- A stopped goal as its owner reads it (chat, Tasks tab): each blocker's reason said for them. `said`: the goal's kept words, cut
  -- where it has no reasons kept (an older save, a goal stopped by something else).
  goal_told = function(r, _, say)
    local out = {}
    for _, b in ipairs(r.blockers or {}) do
      if b.why then out[#out + 1] = say({code = "for_player", because = b.why}, "player") end
    end
    return out[1] and table.concat(out, "; ") or say({code = "for_player", because = r.said or ""}, "player")
  end,
  gone_resume = function(r) return r.name .. " isn't in this game any more: the mod it came from was removed or changed. Resume to plan it anew" end,
  gone_from_game = function(r)
    return r.name .. " isn't in this game any more: the mod it came from was removed or changed" .. (r.replanned and ". The goal is planned again without it" or "")
  end,
  import_unread = function(r) return "I'm still looking through the base for " .. r.item .. ": I plan this again once I've read it" end,
  which_main_bus = function(r)
    local each = {}
    for _, b in ipairs(r.buses) do each[#each + 1] = "one by (" .. b.x .. "," .. b.y .. ") carrying " .. table.concat(b.items, ", ") end
    return "there are " .. #each .. " main buses near home: " .. table.concat(each, "; ") ..
      ". Ping the one to use, or give its x, y, and ask again"
  end,
  bus_not_carried = function(r, to, say)
    return say(r.because, to) .. " Nothing was built: get it onto the bus and resume this goal (or ask again), or point at another bus."
  end,
  no_way_either = function(r, to, say)
    return say(r.because, to):gsub("%.$", "") .. ". The usual way is blocked too" .. (r.codes[1] and (" (" .. table.concat(r.codes, ", ") .. ")") or "") ..
      ". Nothing was built: change that and resume this goal (or ask again)."
  end,
  block_built_over = function(r) return "something was built on the block's ground at " .. at(r.at) end,
  block_not_placed = function(r) return "the game placed no " .. r.name .. " at " .. at(r.at) end,
  block_waits_for = function(r)
    return "the block waits for " .. r.lack .. ", for " .. r.what .. ". What stands stays. I go on when it is there: bring it (to a chest you give me)"
  end,
  ghosts_unbuilt = function(r, to, say)
    return r.n .. " of the block's ghosts aren't built after " .. r.tries .. " tries: " .. r.what .. " still to place" .. stopped(r.job, to, say) ..
      ". What stands stays. Bring them (to a chest you give me) and resume this goal: it goes on from there"
  end,
  block_part_gone = function(r)
    return "the " .. r.name .. " at " .. at(r.at) .. (r.turned and " was turned: turn it back, or remove it, then resume this goal" or " isn't there: its ghost was taken away")
  end,
  taps_need = function(r) return "the taps need " .. r.lack end,
  taps_cant_get = function(r, to, say)
    return "the block stands, its taps into the bus need " .. r.lack .. " and I can't get them" .. stopped(r.job, to, say) ..
      ". Bring them (to a chest you give me) and resume this goal: it goes on from there"
  end,
  no_pole_spot = function(r) return "no free tile for a pole that supplies the " .. r.kind .. " at (" .. r.x .. "," .. r.y .. ")" end,
  poles_unwired = function() return "the poles can't be wired together" end,
  bus_line_short = function(r) return "the bus's " .. r.item .. " line doesn't run that far" end,
  bus_no_line_alone = function(r) return "no line of the bus carries only " .. r.item .. ". " .. r.bus end,
  block_no_room = function(r, to, say)
    return room_for(r.room, to) .. (r.asked and asked_side(r) or r.first .. " of the bus: ") .. say(r.why_first, to) .. "; " .. r.second ..
      " of the bus: " .. say(r.why_second, to) .. room_after(r.room, to)
  end,
  block_other_side = function(r, to, say)
    local asked = asked_side(r) .. say(r.why_first, to)
    if to == "player" then
      return asked .. (r.far and "; it can be done " or "; there is room ") .. r.second .. " of the bus: mark there, or on the bus itself" .. room_after(r.room, to)
    end
    return room_for(r.room, to) .. asked .. (r.far and ". It can be done " or ". There is room ") .. r.second .. " of the bus" ..
      (r.ask_side and (": ask again with side " .. r.ask_side) or ": mark there, or on the bus itself, and ask again")
  end,
  taps_lay_unreached = function(r, to, say)
    return "I couldn't get to " .. at(r.at) .. " to lay the rest of them, " .. r.rounds .. " times over" .. (r.last and (": " .. say(r.last, to)) or "")
  end,
  taps_unreached = function(r, to, say) return "the taps at " .. at(r.at) .. " can't be reached" .. (r.job and (": " .. say(r.job, to)) or "") end,
  taps_lack_item = function(r) return "I have no " .. r.item .. " left for it" end,
  taps_step_failed = function(r) return "the " .. r.name .. " at " .. at(r.at) .. " couldn't be " .. r.op .. "d" end,
  dive_not_joined = function(r) return "a dive at " .. at(r.at) .. " didn't join" end,
  taps_ground_changed = function(r) return "something changed at " .. at(r.at) .. " (the " .. r.name .. " doesn't go in)" end,
  taps_dont_go_in = function(r, to, say) return "the block stands, the taps don't go in: " .. say(r.because, to) end,
  taps_not_taken_back = function(r)
    return r.n .. " of the taps' steps couldn't be taken back: " .. left(r.left) ..
      (r.lacks and (". I have no " .. r.lacks .. " for it (nothing is cut meanwhile): bring some and resume") or "")
  end,
  taps_out_unreachable = function(r, to, say)
    return (r.broke and (say(r.broke, to) .. "; ") or "") .. "the taps can't be reached to take them out: " .. left(r.left)
  end,
  taps_stuck = function(r, to, say)
    return (r.broke and say(r.broke, to) or "the block stands, the taps don't go in") .. "; " .. say(r.stuck, to)
  end,
  taps_no_stand = function() return "the taps can't be reached from where they would have to be laid" end,
  taps_not_taken_out = function(r) return "the taps couldn't be reached to take them out: " .. left(r.left) end,
  bus_starves = function(r)
    local lines = {}
    for k, l in ipairs(r.lines) do lines[k] = string.format("%s (the %s line at [gps=%g,%g,%s])", l.item, l.item, l.x, l.y, l.surface) end
    return "the bus no longer brings it enough " .. table.concat(lines, " and ")
  end,
  block_stands_still = function() return "its machines stand still (power?)" end,
  not_hung = function(r, to, say)
    return "not hung from the bus: " .. say(r.because, to) .. (r.made_by and ("; goal " .. r.made_by .. " makes it already") or "")
  end,
  no_bus_near = function(r) return "no bus within " .. r.tiles .. " tiles of (" .. r.x .. "," .. r.y .. ")" end,
  no_main_bus = function(r) return "no main bus within " .. r.tiles .. " tiles of home" end,
  side_means_nothing = function(r, to, say) return say(r.because, to) .. "; side " .. r.side .. " only means something for a block on a bus" end,

  waited_for_nothing = function(r, to, say) return "it has waited ten minutes and nothing here gives it: " .. say(r.because, to) end,
  stands_holds = function(r) return r.why .. ": it goes on by itself once what stands at " .. r.at .. " is gone" end,
  gun_holds_off = function(r) return r.gun .. ": it goes on by itself once that gun is gone" end,
  bring_parts = function(r, to, say)
    local why = say(to == "player" and {code = "for_player", because = r.because} or r.because, to)
    return why .. "; bring ore, plates, or the parts themselves (" .. table.concat(r.parts, ", ") .. ")"
  end,
  surface_gone = function(r) return "SURFACE_GONE: " .. r.name .. " was removed, with everything on it" end,
  paused_by_owner = function(r, to, say) return "PAUSED_BY_OWNER: " .. say(r.because, to) .. "; nothing of it is built or fed until the goal is resumed" end,
  lightning_too_little = function(r) return r.item .. " off a sorting cell needs lightning power and with " .. r.with .. " it gives next to nothing" end,
  no_tower_here = function() return "no agricultural tower can be used here" end,
  goal_no_farm = function(r) return "the goal for it (" .. r.goal .. ") isn't a farm" end,
  resume_to_retry = function(r, to, say) return say(r.because, to) .. "; to try again: resume goal " .. r.goal end,
  farm_growing = function(r) return "the farm " .. r.goal .. " is growing " .. r.item .. " (its tower plants and harvests; the engineer carries the harvest)" end,
  arm_unfiltered = function(r) return "the " .. r.inserter .. " can't be filtered" end,
  loop_needs_burners = function(r) return "it needs a 3x3 tower and a one-tile burner inserter that both burn " .. r.fuel end,
  no_seed_assembler = function(r) return "no burner assembler for " .. r.seed .. " can be had here" end,
  no_loop_room = function() return "no room around the tower for the assembler, its arms and fuel chests with a cell left to plant" end,
  recipe_changed = function(r)
    return r.n .. " of its machines " .. (r.n == 1 and "is" or "are") .. " set to another recipe than the goal's: left alone"
  end,
  mined_out_reason = function(r) return "MINED_OUT: " .. r.text end,

  no_patch_at = function(r) return "no " .. r.name .. " within " .. r.tiles .. " tiles of (" .. r.x .. "," .. r.y .. ")" end,
  no_patch_round = function(r) return "no " .. r.name .. " patch within " .. r.tiles .. " tiles of " .. serpent.line(r.at) .. " on " .. r.surface end,
  no_outlet_arm = function() return "no electric inserter can be made here for the outlet, and no burner drills work out either" end,
  no_fuel_arm = function(r) return "no burner inserter can be made here to feed the " .. r.drill .. "s their " .. r.fuel end,
  one_drill_too_much = function(r)
    return "one " .. r.drill .. " mines " .. string.format("%.2f", r.per) .. " " .. r.product .. "/s, more than the two " .. r.arm ..
      "s into one chest take off the belt (" .. string.format("%.2f", r.cap) .. "/s): no outpost of this drill can be built here yet"
  end,
  drills_too_much = function(r)
    return r.n .. " " .. r.drill .. "s mine " .. string.format("%.2f", r.total) .. " " .. r.product .. "/s, more than one outpost's chest takes (" ..
      (r.arm and ("the two " .. r.arm .. "s into it move " .. string.format("%.2f", r.cap) .. "/s") or (r.maxn .. " drills")) ..
      "): ask for at most " .. string.format("%.2f", r.most_rate) .. "/s (" .. r.most .. " drills)"
  end,
  no_belt_for_mine = function(r, to, say) return "no belt available (a lower rate won't help): " .. say(r.because, to) .. by_hand(r.drill) end,
  drop_off_belt = function(r) return "a " .. r.drill .. " doesn't drop onto a belt beside it (its drop point is off the belt row)" end,
  no_patch_near = function(r) return "no " .. r.resource .. " patch near " .. serpent.line(r.at) end,
  patch_gone = function(r) return "the " .. r.resource .. " at " .. serpent.line(r.at) .. " is gone" end,
  field_row_short = function(r)
    return "only " .. r.best .. " of the " .. r.n .. " " .. r.drill .. "s fit in a row or two shifted rows on the " .. r.resource ..
      " patch at " .. serpent.line(r.at) .. " (" .. r.size .. " tiles, drills keep off other resources and patches)"
  end,
  field_no_room = function(r)
    return "no room for " .. (r.whole and "drills" or (r.n .. " " .. r.drill .. "s")) .. " with their belt and outlet on the " .. r.resource .. " patch at " .. serpent.line(r.at) ..
      " (" .. r.tries .. " layouts tried" .. (r.cold > 0 and ("; " .. r.cold .. " freeze here") or "") ..
      (r.leaks > 0 and ("; " .. r.leaks .. " would be fed or drained by buildings beside them, e.g. " .. r.leak) or "") .. ")"
  end,
  field_bounded = function(r, to, say)
    return say(r.because, to) .. bounded(r.tried, r.total, r.resource, next_step(to, "mine_patch again with x, y on a free part of it", "ping a free part of the patch and tell me to use it"))
  end,
  tech_beyond_me = function(r, to, say) return "I can't do " .. r.tech .. " by myself here: " .. say(r.because, to) end,
  tech_needs_recycling = function(r) return "I can't do " .. r.tech .. " by myself here (" .. r.want .. " needs a recycler step I can't run)" end,
  recycler_route_gone = function(r) return r.want .. " no longer comes out of a recycler I can run here" .. (r.blocker and (": " .. r.blocker) or "") end,
  planning_failed = function() return "planning it failed" end,
}
