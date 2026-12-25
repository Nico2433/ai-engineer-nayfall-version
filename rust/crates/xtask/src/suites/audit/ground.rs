//! The audit's cases of whose ground the build order's own growth and coal belt take, and of what a player upgraded.
use super::case;
use crate::R;
use crate::server::Server;

/// A smelting area as the ore lines leave it, at (200.5, 0.5) on its own flat ground: `area()` builds it, `st` is its state
/// (`rec.auto`, put back by `done()`), `claim(box)` another owner's goal holding that ground, `full()` five minutes of the
/// iron column flat out.
const AREA: &str = r#"local ap, claims, G, geometry = mod('autopilot'), mod('claims'), mod('goals'), mod('geometry')
    local key_of = mod('autopilot_survey').key_of
    local was, built = rec.auto, rec.built
    s.request_to_generate_chunks({220, 30}, 4) s.force_generate_chunk_requests()
    local tiles = {} for x = 180, 270 do for y = -30, 100 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(tiles)
    local function clear() for _, x in pairs(s.find_entities_filtered{area = {{180, -30}, {270, 100}}}) do if x ~= e then x.destroy() end end end
    clear()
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

pub(super) async fn cases(server: &Server) -> R<()> {
    // A column whose belts, arms and furnaces a player upgraded grows by what is new alone, and its furnaces still count.
    case(
        server,
        "smelting_tiers",
        &in_area(
            r#"area()
        local up = {['stone-furnace'] = 'steel-furnace', ['transport-belt'] = 'fast-transport-belt', inserter = 'fast-inserter'}
        local n = 0
        for _, x in ipairs(s.find_entities_filtered{area = box, name = {'stone-furnace', 'transport-belt', 'inserter'}}) do
          local was_name = x.name local y = s.create_entity{name = up[was_name], position = x.position, direction = x.direction, force = f, fast_replace = true, spill = false}
          assert(y, was_name) rec.built[y.unit_number] = y n = n + 1
        end
        assert(n > 20, n)
        full()
        local job = assert(grow(), 'the column does not grow')
        local over = {}
        for _, pl in ipairs(job.places) do
          if s.count_entities_filtered{position = pl[2].position, radius = 0.1, force = f} > 0 then
            over[#over + 1] = pl[1] .. ' ' .. pl[2].position.x .. ',' .. pl[2].position.y
          end
        end
        assert(#over == 0, #over .. ' of ' .. #job.places .. ' parts planned where something stands: ' .. tostring(over[1]))
        st.growing, st.grow_samples, st.grow_sample_at = nil, nil, nil
        ap.smelting_sample(rec)
        local c = st.grow_samples['iron-ore']
        assert(c.n > 0, 'upgraded furnaces are not counted')"#,
        ),
    )
    .await?;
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
          -- (A plant whose room is the engine alone: the inserter beside the boiler is outside it.)
          st.plant = {room = engine.bounding_box, steam_engine = {position = engine.position}}
          local w = {engine = engine, poles = {pole}, count = {}}
          mod('autopilot_coal').coal_belt(rec, w)
          assert(st.coal_work and not st.coal_line, 'the search is over in one decision')
          -- (Across the straight way from the boiler to the coal.)
          local wall = geometry.box(-232, -12, -229, 12)
          storage.goals[7] = {next = 2, list = {{id = 'g1', item = 'pipe', origin = 'PLAYER', status = 'ACTIVE', surface = s.name, tasks = {},
            trace = {}, made = 0, block = {area = wall, outputs = {}, cells = {}, inputs = {}}}}}
          G.touch(storage.goals[7].list[1])
          local why
          for _ = 1, 600 do
            if st.coal_line then break end
            local _, said = mod('autopilot_coal').coal_belt(rec, w) why = said or why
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
