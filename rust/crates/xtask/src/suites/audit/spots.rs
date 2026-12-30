//! Searches for a spot take a few questions a decision, whatever the patch or the base is like, and find what one look at every spot finds.
use super::case;
use crate::R;
use crate::server::Server;

/// A bare field, `asks(of, name, fn)`: what `fn` finds, called until it no longer looks, no call asking `of[name]` more than `limit` times.
const FIELD: &str = r#"
    for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e then x.destroy() end end
    e.teleport({-55, -55})
    local was = rec.auto
    rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}
    local function lay(name, x0, y0, x1, y1)
      local t = {} for x = x0, x1 do for y = y0, y1 do t[#t + 1] = {name = name, position = {x, y}} end end s.set_tiles(t)
    end
    local function ore(name, r)
      for x = -r, r do for y = -r, r do s.create_entity{name = name, position = {x + 0.5, y + 0.5}, amount = 5000} end end
    end
    local function asks(of, name, limit, fn)
      local real, n, calls, got, more = of[name], 0, 0
      of[name] = function(...) n = n + 1 return real(...) end
      local ok, err = pcall(function()
        repeat n, calls = 0, calls + 1 got, more = fn() assert(n <= limit, name .. ": " .. n .. " in one call")
        until more ~= true and not (type(more) ~= "boolean" and more and mod('words.init').say(more):find("looking for a clear spot", 1, true)) or calls > 2000
      end)
      of[name] = real
      assert(ok, err) assert(calls <= 2000, "it never ends")
      assert(not next(rec.auto.looks or {}), "a search that is over is kept")
      return got, calls
    end
"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    // Water 20 wide between the network and a coal patch: every spot has ore and none has a way for poles. One decision asked 82,000 times
    // whether a pole goes on a tile, 1 to 3 s with the game standing still (2026-12-25).
    case(
        server,
        "sea_spots",
        &[
            FIELD,
            r#"local A, U, P = mod('autopilot_electric'), mod('util'), mod('poles')
        ore("coal", 10) lay("water", -60, 22, 60, 41)
        put("electric-energy-interface", 0, 50) put("small-electric-pole", 0.5, 47.5)
        e.insert{name = "small-electric-pole", count = 50}
        local pair = {drill = {position = {x = 0.5, y = 0.5}}, ore = "coal", kind = "chest"}
        local function find() return A.epair_spot(rec, pair) end
        assert(not asks(U, "can_build", 400, find), "there's no way to it")
        local belts = {} for x = -10, 10 do belts[#belts + 1] = {position = {x = x + 0.5, y = 0.5}, direction = 1} end
        assert(not asks(U, "can_build", 400, function() return mod('autopilot').belt_drill_spot(e, belts, "coal", nil, 12, nil, rec) end), "nor to its belt")
        local W = mod('power') local own = W.own_boilers W.own_boilers = function() return 4 end
        local ok, err = pcall(asks, U, "can_build", 400, function()
          return mod('autopilot_steam').coal_mine(rec, {engine = {valid = true}, count = {}, poles = {}, belt_boilers = 0}) end)
        W.own_boilers = own
        assert(ok, err) assert(rec.auto.skipped.coal_mine, "the mine is given up only once every spot was looked at")
        -- A bridge: the first spot with a way, as one look at all of them finds it.
        lay("grass-1", 11, 22, 13, 41)
        local first
        for _, o in ipairs(mod('autopilot_layout').offsets()) do
          local p = {x = o[1] + 0.5, y = o[2] + 0.5}
          if not first and A.epair_fits(s, f, "coal", p, "chest") then
            local out = {x = p.x, y = p.y + 2}
            if P.way(e, P.usable(e, rec), "small-electric-pole", {x = 0.5, y = 47.5}, {x = p.x + 2, y = p.y},
              {{left_top = {x = p.x - 1.5, y = p.y - 1.5}, right_bottom = {x = p.x + 1.5, y = p.y + 1.5}},
               {left_top = {x = out.x - 0.5, y = out.y - 0.5}, right_bottom = {x = out.x + 0.5, y = out.y + 0.5}}}) then first = p end
          end
        end
        assert(first and first.x ~= 0.5, "the bridge serves a spot, not the first: " .. serpent.line(first))
        local got, calls = asks(U, "can_build", 400, find)
        assert(got and got.drill.x == first.x and got.drill.y == first.y, serpent.line({got, first}))
        assert(calls > 1, "it went on over decisions: " .. calls)
        lay("grass-1", -60, 22, 60, 41) rec.auto = was
        for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e then x.destroy() end end"#,
        ]
        .concat(),
    )
    .await?;
    // Ground with a wall every other tile: a drill, a storage chest, a radar by any of the poles and a row of drills find no room, a few spots
    // a decision (the radar took 3 s at once in a base of 1,600 poles).
    case(
        server,
        "full_spots",
        &[
            FIELD,
            r#"local Y, U, J, P = mod('autopilot_layout'), mod('util'), mod('jobs'), mod('poles')
        ore("iron-ore", 50)
        put("electric-energy-interface", 0, 0)
        for x = -28, 28, 5 do for y = -28, 28, 5 do if s.can_place_entity{name = "small-electric-pole", position = {x + 0.5, y + 0.5}} then put("small-electric-pole", x + 0.5, y + 0.5) end end end
        for x = -50, 49, 2 do for y = -50, 49, 2 do if s.can_place_entity{name = "stone-wall", position = {x + 0.5, y + 0.5}} then put("stone-wall", x + 0.5, y + 0.5) end end end
        local goal = {kind = "pair", ore = "iron-ore", label = "iron"}
        local w = {first = {[mod('autopilot_core').key(goal)] = {position = {x = 0, y = 0}}}}
        assert(not asks(J, "drill_resources", 100, function() local p, _, looking = Y.find_spot(rec, w, goal) return p, looking end), "no drill fits")
        local H = mod('autopilot_helpers').H
        assert(not asks(U, "can_build", 100, function() return mod('stash').spot(rec, rec.auto, H, {}) end), "no chest fits")
        local built = mod('built') local of, here = built.of, built.here
        built.of = function(r, k) if k == "radar" then return {} end return of(r, k) end built.here = function() return {e} end
        f.recipes["radar"].enabled = true
        local ok, err = pcall(asks, P, "supplies", 200, function() return mod('autopilot_defend').radar(rec, {count = {}, poles = {}, first = {}}) end)
        built.of, built.here = of, here
        assert(ok, err) assert(rec.auto.skipped.radar and not rec.auto.radar_poles, "the radar is given up once every pole was looked at")
        -- (Of a big patch only the tiles nearest home are read and sorted.)
        local S, read = mod('sources'), 0 local tiles = S.tiles
        S.tiles = function(...) local out = tiles(...) read = read + #out return out end
        local b, why
        local line = {kit = mod('goal_kit').VANILLA, line = {units = 4, drill = "burner-mining-drill", furnace = "stone-furnace",
          resource = "iron-ore", recipe = "iron-plate"}}
        ok, err = pcall(asks, U, "can_build", 400, function() b, why = mod('lines').place(rec, line, {x = 0, y = 0}, {}) return b, not (b or why) end)
        S.tiles = tiles
        assert(ok, err) assert(not b, "no row fits") assert(read <= 2500, read .. " tiles read")
        rec.auto = was
        for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e then x.destroy() end end"#,
        ]
        .concat(),
    )
    .await
}
