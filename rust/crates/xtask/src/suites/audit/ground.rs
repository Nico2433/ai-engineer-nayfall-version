//! The audit's cases of whose ground the build order's own growth and coal belt take, and of what a player upgraded.
use super::case;
use crate::server::Server;
use crate::suites::util::wait_ticks;
use crate::{R, check};

/// A smelting area as the ore lines leave it, at (200.5, 0.5) on its own flat ground: `area()` builds it, `st` is its state
/// (`rec.auto`, put back by `done()`), `claim(box)` another owner's goal holding that ground, `full()` five minutes of the
/// iron column flat out.
const AREA: &str = r#"local ap, claims, G, geometry = mod('autopilot'), mod('claims'), mod('goals'), mod('geometry')
    local key_of = mod('autopilot_survey').key_of
    local was, built = rec.auto, rec.built
    s.request_to_generate_chunks({220, 30}, 4) s.force_generate_chunk_requests()
    local tiles = {} for x = 180, 270 do for y = -30, 100 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(tiles)
    local function clear() for _, x in pairs(s.find_entities_filtered{area = {{180, -30}, {270, 100}}}) do if x ~= e then x.destroy() end end end
    if not storage.ground then clear() end
    local places, _, box, _, frame, _, _, last = ap.smelter_layout(200, 0, 2, 2, false, nil)
    local st = {fails = {}, skip = {}, skipped = {}, home = {x = 200, y = 0}}
    rec.auto, rec.built = st, {}
    st.ore_plan = {done = true, surface = s.name, box = box, frame = frame, fields = {}, parts = {},
      layout = {x0 = 200, y0 = 0, n_iron = 2, n_copper = 2, flip = false, room = last + 24}}
    local function name_of(item) return prototypes.item[item].place_result.name end
    local function area()
      for _, pl in ipairs(places) do
        local m = s.create_entity{name = name_of(pl[1]), position = pl[2].position, direction = (pl[2].direction or 0) * 4, force = f,
          type = pl[2].belt_type}
        assert(m, pl[1])
        rec.built[m.unit_number] = m
        if pl[1] == 'stone-furnace' then st.ore_plan.parts[key_of(m.position)] = m.name end
      end
    end
    local function full() st.grow_samples = {samples = 30, ['iron-ore'] = {n = 4, working = 4, starved = 0, full = 0},
      ['copper-ore'] = {n = 0, working = 0, starved = 0, full = 0}} st.growing, st.grow_blocked, st.field_retry_at = nil, {}, {} end
    local function claim(b)
      storage.goals[7] = {next = 2, list = {{id = 'g1', item = 'pipe', origin = 'PLAYER', status = 'ACTIVE', surface = s.name, tasks = {}, trace = {},
        made = 0, block = {area = b, outputs = {}, cells = {}, inputs = {}}}}}
      G.touch(storage.goals[7].list[1])
    end
    local function done()
      if storage.goals[7] then local g = storage.goals[7].list[1] g.status = 'CANCELLED' G.touch(g) storage.goals[7] = nil end
      clear() rec.auto, rec.built = was, built
    end
    local function grow() ap.grow_smelting(rec, ap.survey(rec), false) return st.growing end
    "#;

/// `AREA`, then `body` with whatever happens put back.
fn in_area(body: &str) -> String {
    [
        AREA,
        "local ok, err = pcall(function() ",
        body,
        " end) done() assert(ok, err)",
    ]
    .concat()
}

/// The area upgraded by construction robots from an upgrade planner's orders: the game's own events, over many ticks.
const UPGRADE: &str = r#"area()
        local up = {['stone-furnace'] = 'steel-furnace', ['transport-belt'] = 'fast-transport-belt', inserter = 'fast-inserter'}
        put('substation', 250, 24) put('electric-energy-interface', 254, 24)
        local port = put('roboport', 246, 24)
        port.get_inventory(defines.inventory.roboport_robot).insert{name = 'construction-robot', count = 50}
        local chest = put('storage-chest', 242.5, 24.5)
        for _, to in pairs(up) do chest.insert{name = to, count = 400} end
        local n = 0
        for _, x in ipairs(s.find_entities_filtered{area = box, name = {'stone-furnace', 'transport-belt', 'inserter'}}) do
          assert(x.order_upgrade{target = up[x.name], force = f}, x.name) n = n + 1
        end
        assert(n > 20, n)
        -- A chest of the engineer's marked for an upgrade, the mark cancelled, and the chest taken away.
        local c = put('iron-chest', 238.5, 10.5) rec.built[c.unit_number] = c
        assert(c.order_upgrade{target = 'steel-chest', force = f}) c.cancel_upgrade(f) c.destroy()
        -- (A player's own steel chest there, and what on_built_entity runs.)
        local theirs = put('steel-chest', 238.5, 10.5)
        mod('built').replaced(theirs)
        assert(not rec.built[theirs.unit_number], "a player's chest counts as the engineer's after a cancelled upgrade")
        -- A blueprint put down by hand with its middle on each marked furnace (what on_pre_build runs): it replaces nothing.
        for _, x in ipairs(s.find_entities_filtered{area = box, name = 'stone-furnace'}) do mod('built').replacing(x) end
        storage.ground = {st = st, built = rec.built, was = was, was_built = built}
        rec.auto = was game.speed = 30"#;

const UPGRADED: &str = r#"st = storage.ground.st
        rec.auto, rec.built = st, storage.ground.built
        local box = st.ore_plan.box
        local ours = 0
        for _, x in ipairs(s.find_entities_filtered{area = box, name = {'steel-furnace', 'fast-transport-belt', 'fast-inserter'}}) do
          assert(rec.built[x.unit_number] == x, 'a ' .. x.name .. " the robots upgraded isn't the engineer's")
          ours = ours + 1
        end
        assert(ours > 20, ours)
        assert(#ap.survey(rec).line_furnaces == 4, "upgraded furnaces aren't the lines' own: " .. #ap.survey(rec).line_furnaces)
        -- (One of the upgraded arms turned round by a player: it stays as they set it, and the column grows all the same.)
        local arm = s.find_entities_filtered{area = box, name = 'fast-inserter', limit = 1}[1]
        arm.direction = (arm.direction + 8) % 16
        full()
        local job = assert(grow(), 'the column does not grow')
        for _, pl in ipairs(job.places) do
          assert(s.count_entities_filtered{position = pl[2].position, radius = 0.1, force = f} == 0, pl[1] .. ' planned where something stands')
        end
        st.growing, st.grow_samples, st.grow_sample_at = nil, nil, nil
        ap.smelting_sample(rec)
        local c = st.grow_samples['iron-ore']
        assert(c.n == 2, 'upgraded furnaces counted: ' .. c.n)
        -- (By hand: what on_pre_build and on_built_entity run; no player can be on this server.)
        local one = s.find_entities_filtered{area = box, name = 'steel-furnace', limit = 1}[1]
        local at = one.position
        mod('built').replacing(one)
        local new = assert(s.create_entity{name = 'stone-furnace', position = at, force = f, fast_replace = true, spill = false})
        mod('built').replaced(new)
        assert(rec.built[new.unit_number] == new, "a furnace swapped by hand isn't the engineer's")"#;

async fn robot_upgrade(server: &Server) -> R<()> {
    const NAME: &str = "smelting_tiers";
    if !super::wanted(NAME) {
        return Ok(());
    }
    case(server, NAME, &[AREA, UPGRADE].concat()).await?;
    let left = "rcon.print(game.surfaces[1].count_entities_filtered{area = {{180, -30}, {270, 100}}, to_be_upgraded = true} \
        + game.surfaces[1].count_entities_filtered{area = {{180, -30}, {270, 100}}, type = 'entity-ghost'})";
    let mut n = String::new();
    for _ in 0..120 {
        wait_ticks(server, 600).await?;
        n = server.lua(left).await?.trim().to_string();
        if n == "0" {
            break;
        }
    }
    server.lua("game.speed = 1 rcon.print('ok')").await?;
    check!("audit", n == "0", "{NAME}: {n} upgrades left to the robots");
    let restore = [
        AREA,
        "was, built = storage.ground.was, storage.ground.was_built local ok, err = pcall(function() ",
        UPGRADED,
        " end) done() storage.ground = nil assert(ok, err)",
    ];
    case(server, NAME, &restore.concat()).await
}

pub(super) async fn cases(server: &Server) -> R<()> {
    robot_upgrade(server).await?;
    unmade_ground(server).await?;
    // What the build order grows keeps off ground a goal holds, and is claimed itself while it is under way.
    case(
        server,
        "growth_claims",
        &in_area(
            r#"area()
        full()
        local free = assert(grow(), 'the column does not grow')
        local low = -1e9 for _, pl in ipairs(free.places) do low = math.max(low, pl[2].position.y) end
        local far = {places = {{'transport-belt', {position = {x = 260.5, y = 90.5}, direction = 1}}}}
        st.growing = far
        assert(not claims.free(claims.keep_out(rec), claims.place_box(far.places[1])), 'what is being grown is free for any other search')
        full()
        claim(geometry.box(box.left_top.x, low - 1, box.right_bottom.x, low + 2))
        local job = grow()
        local on = 0 for _, pl in ipairs(job and job.places or {}) do
          if not claims.free({storage.goals[7].list[1].block.area}, claims.place_box(pl)) then on = on + 1 end
        end
        assert(on == 0, 'the column grows over a goal: ' .. on .. ' parts')
        storage.goals[7].list[1].status = 'CANCELLED' G.touch(storage.goals[7].list[1]) storage.goals[7] = nil
        -- A field's line made longer: iron ore under it and upstream of it.
        clear()
        for x = 190, 240 do for y = 55, 66 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end
        st.ore_plan.fields = {['iron-ore'] = {bx = 215, by = 60, fwd = 1, kmin = 1, kmax = 2, along = {1, 0}, across = {0, 1}}}
        local function field() st.growing, st.grow_samples, st.field_retry_at, st.branch_at = nil, nil, {}, {} return grow() end
        local job = assert(field(), 'the field does not grow')
        assert(job.kind == 'field', job.kind)
        local x0, y0, x1, y1 = 1e9, 1e9, -1e9, -1e9 for _, pl in ipairs(job.places) do local p = pl[2].position
          x0, y0, x1, y1 = math.min(x0, p.x), math.min(y0, p.y), math.max(x1, p.x), math.max(y1, p.y) end
        claim(geometry.box(x0 - 1, y0 - 1, x1 + 1, y1 + 1))
        job = field()
        local on = 0 for _, pl in ipairs(job and job.places or {}) do
          if not claims.free({storage.goals[7].list[1].block.area}, claims.place_box(pl)) then on = on + 1 end
        end
        assert(on == 0, 'the field grows over a goal: ' .. on .. ' parts')"#,
        ),
    )
    .await?;
    // A growth's pole line keeps off claimed ground.
    case(
        server,
        "growth_poles",
        &in_area(
            r#"for x = 190, 240 do for y = 55, 66 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} end end
        put('electric-energy-interface', 261, 60) put('small-electric-pole', 258.5, 60.5) st.home = {x = 230, y = 60}
        local belts = {} for x = 200, 230 do belts[#belts + 1] = {position = {x = x + 0.5, y = 60.5}, direction = 1} put('transport-belt', x + 0.5, 60.5).direction = 4 end
        local wall = geometry.box(236, 40, 250, 80)
        e.insert{name = 'small-electric-pole', count = 50}
        local function on_wall()
          local spot = ap.belt_drill_spot(e, belts, 'iron-ore', nil, nil, nil, rec) local on = 0
          for _, p in ipairs(spot and spot.line or {}) do
            if not claims.free({wall}, claims.place_box({spot.line_item or 'small-electric-pole', {position = p}})) then on = on + 1 end
          end
          return on
        end
        assert(on_wall() > 0, 'the line does not cross that ground anyway')
        claim(wall)
        local on = on_wall()
        assert(on == 0, on .. " poles of the growth's line on a goal's ground")
        e.clear_items_inside()"#,
        ),
    )
    .await?;
    // A goal that takes ground while the coal belt is searched for (over many decisions) keeps it.
    case(
        server,
        "coal_claims",
        r#"local ap, claims, G, geometry = mod('autopilot'), mod('claims'), mod('goals'), mod('geometry')
        local was = rec.auto
        s.request_to_generate_chunks({-220, 0}, 4) s.force_generate_chunk_requests()
        local tiles = {} for x = -280, -170 do for y = -50, 50 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(tiles)
        local function clear() for _, x in pairs(s.find_entities_filtered{area = {{-280, -50}, {-170, 50}}}) do if x ~= e then x.destroy() end end end
        clear()
        local ok, err = pcall(function()
          local engine = put('steam-engine', -250.5, 0.5)
          local boiler for _, at in ipairs({{-250.5, 3}, {-250.5, -3}, {-250, 3.5}, {-253, 0.5}, {-248, 0.5}}) do
            for d = 0, 12, 4 do
              if not boiler then
                local b = s.create_entity{name = 'boiler', position = at, direction = d, force = f}
                if b and mod('power').boiler_by(engine) then boiler = b elseif b then b.destroy() end
              end
            end
          end
          assert(boiler, 'no boiler by the engine')
          local pole = put('small-electric-pole', -247.5, 3.5)
          for x = -214, -204 do for y = -6, 6 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 5000} end end
          rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = -250, y = 0}}
          local st = rec.auto
          local w = {engine = engine, poles = {pole}, count = {}}
          mod('autopilot_coal').coal_belt(rec, w)
          assert(st.coal_work and not st.coal_line, 'the search is over in one decision')
          -- (Across the straight way from the boiler to the coal.)
          local wall = geometry.box(-232, -12, -220, 12)
          storage.goals[7] = {next = 2, list = {{id = 'g1', item = 'pipe', origin = 'PLAYER', status = 'ACTIVE', surface = s.name, tasks = {},
            trace = {}, made = 0, block = {area = wall, outputs = {}, cells = {}, inputs = {}}}}}
          G.touch(storage.goals[7].list[1])
          local why
          for _ = 1, 600 do
            if st.coal_line then break end
            local _, said, final = mod('autopilot_coal').coal_belt(rec, w) why = said or why
            assert(not final, 'given up: ' .. tostring(said))
          end
          local plan = assert(st.coal_line, 'no belt: ' .. tostring(why))
          local on = 0 for _, pl in ipairs(plan.places) do if not claims.free({wall}, claims.place_box(pl)) then on = on + 1 end end
          assert(on == 0, on .. ' parts of the coal belt on the ground a goal took while it was searched for')
        end)
        if storage.goals[7] then local g = storage.goals[7].list[1] g.status = 'CANCELLED' G.touch(g) storage.goals[7] = nil end
        clear() rec.auto = was e.clear_items_inside()
        assert(ok, err)"#,
    )
    .await
}

/// "Not here" over ground not made yet is kept only a moment: the chunks come and what is in them is seen. Over made ground
/// it is kept a minute, as before. (A chest stands for the trees: the map never puts one there by itself.)
async fn unmade_ground(server: &Server) -> R<()> {
    const NAME: &str = "unmade_ground";
    if !super::wanted(NAME) {
        return Ok(());
    }
    const ASK: &str = r#"local S, o = mod('sources'), {x = 0, y = 0}
        local function ask(f, ...) storage.sources_refresh = nil return f(...) end
        local u = game.surfaces['aie-unmade'] or game.create_surface('aie-unmade')
        local function chest() return ask(S.present, u, 'u-wood', {'wooden-chest'}, o) end
        local function chests() return ask(S.count_near, u, 'u-count', {'wooden-chest'}, o, 3) end
        local function prime() ask(S.prime, u, {{key = 'u-one', names = {'wooden-chest'}}, {key = 'u-two', names = {'steel-chest'}}}, o) end
        local function one() return ask(S.present, u, 'u-one', {'wooden-chest'}, o) end
        local function iron() return ask(S.present, u, 'u-iron', {'iron-chest'}, o) end
        "#;
    case(
        server,
        NAME,
        &[
            ASK,
            r#"assert(not u.is_chunk_generated({7, 7}), 'the ground is made already')
            prime()
            assert(not chest() and chests() == 0 and not one(), 'a chest on unmade ground')
            u.request_to_generate_chunks(o, 9) u.force_generate_chunk_requests()
            assert(not iron(), 'a chest nobody built')
            u.create_entity{name = 'wooden-chest', position = {10.5, 10.5}, force = f}
            u.create_entity{name = 'iron-chest', position = {12.5, 10.5}, force = f}"#,
        ]
        .concat(),
    )
    .await?;
    wait_ticks(server, 660).await?;
    case(
        server,
        NAME,
        &[
            ASK,
            r#"local got = {chest(), chests(), one(), iron()}
            game.delete_surface(u)
            assert(got[1] and got[2] == 1 and got[3] and not got[4], 'after the ground was made: ' .. serpent.line(got))"#,
        ]
        .concat(),
    )
    .await
}
