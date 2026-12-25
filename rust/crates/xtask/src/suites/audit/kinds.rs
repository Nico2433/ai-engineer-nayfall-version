//! What a goal's kind decides, in the places that ask it: each row of the table in one goal of that kind, on the mod's own functions.
use super::case;
use crate::R;
use crate::server::Server;

/// (Goal, its fields besides a goal's own, the answers as y or n.) In order: keep-busy's own counts as fed by hand (block_goal),
/// cancelled long ago it is kept (goals_lifecycle.prune), another goal may count on what it makes (goals_shared), it takes supply
/// (goals_supply), its measured rate is shown and it is said to be fed by hand (goals_view), blocked its plan is looked for and
/// it is planned again (goals_lifecycle), and cancelled it holds no search (goals_index).
const ROWS: [(&str, &str, &str); 15] = [
    ("plain", "", "ynyyyyyy"),
    ("line", "line = LINE", "nnynynyy"),
    ("fluid", "fluid = FLUID", "ynyyynyy"),
    ("hung", "hung = {boxes = {}}", "nyynynny"),
    ("farm", "kind = 'farm', farm = FARM", "nynnnnny"),
    ("outpost", "kind = 'outpost', outpost = OUTPOST", "nynnnnny"),
    (
        "recycle, no place yet",
        "kind = 'recycle', recycle = {from = 'scrap', machine = 'recycler', chest = 'wooden-chest', collected = 0, count = 5}",
        "nnnnnnyy",
    ),
    (
        "recycle",
        "kind = 'recycle', recycle = {from = 'scrap', machine = 'recycler', chest = 'wooden-chest', collected = 0, count = 5, at = {x = 1, y = 1}}",
        "nynnnnyy",
    ),
    (
        "supply, line",
        "add_tag = 'supply1', line = LINE",
        "nyynynyy",
    ),
    ("supply, plain", "add_tag = 'supply:for:g9'", "nyynyyyy"),
    (
        "supply, fluid",
        "add_tag = 'supply:for:g9', fluid = FLUID",
        "nyynynyy",
    ),
    ("on a bus slot", "block = SLOT", "nyyyyyyy"),
    (
        "mall on a bus slot",
        "kind = 'mall', products = {'pipe'}, block = SLOT",
        "nynnnnyy",
    ),
    // (Only another mod's items could make these two.)
    ("line, fluid", "line = LINE, fluid = FLUID", "nnynynyy"),
    (
        "mall, fluid",
        "kind = 'mall', products = {'pipe'}, fluid = FLUID",
        "nnnnnnyy",
    ),
];

/// (Goal, its fields, what it holds.) Three parts between bars: the ground it holds (goals_ledger.boxes_of, in order), what nobody takes
/// from (base_supply.reservations: areas, `+` where the chests in it may be used, and single spots), and which chests and assemblers are its
/// own fuel's (goals_ledger.fuel_chest). A block's one area is B, its boxes C and D, a farm's area F, an outpost's box O, a hung
/// block's H; the spots: b a belt's fuel chest, f a farm's harvest chest, l and a its loop's fuel chest and assembler, o an outpost's.
const GROUND: [(&str, &str, &str); 15] = [
    ("plain", "block = BLOCK", "B|B|"),
    ("line", "line = {}, block = BELT", "B|Bb|b"),
    ("fluid", "fluid = {}, block = BOXED", "CD|B|"),
    ("hung", "hung = HUNG", "H|H+|"),
    ("farm", "kind = 'farm', farm = FARM", "F|Ff|la"),
    ("outpost", "kind = 'outpost', outpost = OUTPOST", "O||o"),
    (
        "recycle, no place yet",
        "kind = 'recycle', recycle = {}",
        "||",
    ),
    (
        "recycle",
        "kind = 'recycle', recycle = {at = {x = 1, y = 1}}",
        "||",
    ),
    (
        "supply, line",
        "add_tag = 'supply1', line = {}, block = BELT",
        "B|Bb|b",
    ),
    (
        "supply, plain",
        "add_tag = 'supply:for:g9', block = BLOCK",
        "B|B|",
    ),
    (
        "supply, fluid",
        "add_tag = 'supply:for:g9', fluid = {}, block = BOXED",
        "CD|B|",
    ),
    ("on a bus slot", "block = SLOT", "B|B|"),
    (
        "mall on a bus slot",
        "kind = 'mall', products = {'pipe'}, block = SLOT",
        "B|B|",
    ),
    // (Only another mod's items could make these two.)
    (
        "line, fluid",
        "line = {}, fluid = {}, block = BELT",
        "B|Bb|b",
    ),
    (
        "mall, fluid",
        "kind = 'mall', products = {'pipe'}, fluid = {}, block = BOXED",
        "CD|B|",
    ),
];

/// (Goal, its fields, its tasks, what it says of itself: goals_view.describe, without what every goal says.) The kinds with an engine of
/// their own, whose words are theirs.
const VIEW: [(&str, &str, &str, &str); 9] = [
    (
        "farm, no site yet",
        "kind = 'farm', farm = {tower = 'agricultural-tower', seed = 'tree-seed', seeds_left = 3, harvested = 0}",
        "{kind = 'BUILD', target = 'wood', item = 'wood', executor = 'farm', machine = 'agricultural-tower'}, {kind = 'VERIFY', target = 'wood', farm = true}",
        r#"{fed = "planted by a tower (agricultural-tower, not placed yet); seeds: finite (3 tree-seed left, about as many harvests)", tasks = {"[available] place a agricultural-tower planting wood, an inserter and a chest for the harvest", "[available] check wood reaches the farm's chest"}}"#,
    ),
    (
        "farm with its loop",
        "kind = 'farm', farm = {tower = 'agricultural-tower', seed = 'tree-seed', harvested = 7, growing = 4, carried = 2, chest_max = 5, site = {tower = {x = 1.5, y = 2.5}}, loop = {input = 'wood', returned = 1, crafted = 2, built = true}}",
        "{kind = 'BUILD', target = 'wood', item = 'wood', executor = 'farm', machine = 'agricultural-tower', built = 1}, {kind = 'VERIFY', target = 'wood', farm = true, loop = true, measured = 7}",
        r#"{carried = 2, fed = "planted by a tower (agricultural-tower at {x = 1.5, y = 2.5}); seeds: made from its own wood", growing = 4, harvested = 7, seed_loop = {built = true, fuel = "hand", harvested = 7, planned = true, seed_crafted = 2, seed_returned = 1, wood_exported = 5}, tasks = {"[available] place a agricultural-tower planting wood, an inserter and a chest for the harvest, placed", "[available] check wood reaches the farm's chest and a seed made from it returns to the tower, 7 so far"}}"#,
    ),
    (
        "outpost, planned",
        "kind = 'outpost', outpost = {resource = 'iron-ore', product = 'iron-ore'}",
        "{kind = 'BUILD', target = 'iron-ore', executor = 'outpost'}, {kind = 'VERIFY', target = 'iron-ore', outpost = true}",
        r#"{fed = "an outpost on iron-ore (being planned)", per_second = 1, tasks = {"[available] build the iron-ore outpost: drills, a belt and a chest", "[available] measure iron-ore delivered into the outpost's chest over a game minute"}}"#,
    ),
    (
        "outpost",
        "kind = 'outpost', outpost = {resource = 'iron-ore', product = 'iron-ore', places = {}, drills_built = 2, n = 3, drill = {item = 'burner-mining-drill'}, expect_s = 0.75, kit = {chest = 'wooden-chest'}, chest = {x = 5.5, y = 6.5}, mode = 'burner', fuel = 'coal', rows = 1, measured = 0.7, operating = 'RUNNING'}",
        "{kind = 'BUILD', target = 'iron-ore', executor = 'outpost', built = 2}, {kind = 'VERIFY', target = 'iron-ore', outpost = true, measured = 0.7}",
        r#"{fed = "mined by its own 2 of 3 burner-mining-drills (0.75 iron-ore/s) onto a belt into a wooden-chest at {x = 5.5, y = 6.5}; burner drills fed coal off a lane, the lane's chest filled by the engineer", measured_per_second = 0.7, operating = "RUNNING", per_second = 1, tasks = {"[available] build the iron-ore outpost: drills, a belt and a chest, 2 drills built", "[available] measure iron-ore delivered into the outpost's chest over a game minute, now 0.7/s"}}"#,
    ),
    (
        "hung",
        "hung = {boxes = {}, doing = 'tapping the lines', short = 'coal ran short', warning = 'few plates to spare'}",
        "{kind = 'BUILD', target = 'iron-plate', item = 'iron-plate', executor = 'hung', rate = 60}, {kind = 'VERIFY', target = 'iron-plate', rate = 60}",
        r#"{fed = "from the bus's lines, by a block of machines hung beside it", now = "tapping the lines", problem = "coal ran short", tasks = {"[available] hang a block making iron-plate from the bus (1/s)", "[available] check 1/s of iron-plate over 5 minutes"}, warning = "few plates to spare"}"#,
    ),
    (
        "recycle",
        "kind = 'recycle', recycle = {from = 'scrap', machine = 'recycler', chest = 'wooden-chest', collected = 2, count = 5, at = {x = 1, y = 1}}",
        "{kind = 'BUILD', target = 'recycler', machine = 'recycler', executor = 'recycle'}, {kind = 'VERIFY', target = 'iron-plate', recycle = true, measured = 2}",
        r#"{collected = 2, fed = "by hand-fed recycling (the engineer feeds scrap into its recycler and carries the iron-plate to a wooden-chest); not an automated line", target_count = 5, tasks = {"[available] set up a recycler with its power and a chest, fed by hand", "[available] collect iron-plate into the chest by hand-fed recycling, 2 so far"}}"#,
    ),
    (
        "sorting cell",
        "kind = 'recycle', recycle = {from = 'scrap', machine = 'recycler', chest = 'wooden-chest', collected = 0, count = 5, sort = {}, gears = 3, expect_drill = true}",
        "{kind = 'BUILD', target = 'recycler', machine = 'recycler', executor = 'sort'}, {kind = 'VERIFY', target = 'iron-plate', recycle = true}",
        r#"{collected = 0, fed = "by a sorting cell: the engineer brings scrap by hand into its chest, recyclers and filtered inserters sort it into gears and iron-plate chests; the scrap is not an automated feed", gears = 3, target_count = 5, tasks = {"[available] set up a sorting cell (two recyclers, filtered inserters, chests, lightning power)", "[available] collect iron-plate into the chest by hand-fed recycling"}}"#,
    ),
    (
        "sorting cell, science",
        "kind = 'recycle', recycle = {from = 'scrap', machine = 'recycler', chest = 'wooden-chest', collected = 0, count = 5, sort = {}, sci = {}, drilled = true}",
        "{kind = 'BUILD', target = 'recycler', machine = 'recycler', executor = 'sort', sci = true, status = 'COMPLETE'}, {kind = 'VERIFY', target = 'iron-plate', recycle = true}",
        r#"{collected = 0, fed = "by a sorting cell: a scrap drill drops into the input chest, recyclers and filtered inserters sort it into gears and copper plates that an assembler makes iron-plate from; nothing is carried by hand (the engineer only empties the overflow chests), all of it on lightning power", gears = 0, target_count = 5, tasks = {"[complete] set up a sorting cell (two recyclers, filtered inserters, chests, lightning power, an assembler), done", "[available] collect iron-plate into the chest by hand-fed recycling"}}"#,
    ),
    (
        "mall",
        "kind = 'mall', products = {'pipe'}",
        "{kind = 'VERIFY', target = 'mall', measured = 0}",
        r#"{tasks = {"[available] check every mall item comes out, 0 so far"}}"#,
    ),
];

pub(super) async fn kinds(server: &Server) -> R<()> {
    let rows: String = ROWS
        .iter()
        .map(|(name, fields, answers)| {
            format!("{{'{name}', function() return {{{fields}}} end, '{answers}'}}, ")
        })
        .collect();
    case(
        server,
        "kinds",
        &format!(
            "local LINE = {{drill = 'burner-mining-drill', furnace = 'stone-furnace', units = 1}} \
            local FLUID = {{pump_entity = 'offshore-pump', fluid = 'water', machine = 'chemical-plant', recipe = 'sulfur'}} \
            local FARM = {{tower = 'agricultural-tower', seed = 'tree-seed', harvested = 0}} \
            local OUTPOST = {{resource = 'iron-ore', product = 'iron-ore', home = {{x = 0, y = 0}}}} \
            local SLOT = {{bus = {{slot = 0}}, cells = {{}}, machines = {{}}, recipes = {{}}}} \
            local rows = {{{rows}}} {ASK}"
        ),
    )
    .await?;
    let rows: String = GROUND
        .iter()
        .map(|(name, fields, holds)| {
            format!("{{'{name}', function() return {{{fields}}} end, '{holds}'}}, ")
        })
        .collect();
    case(
        server,
        "kinds_ground",
        &format!("{PLACES} local rows = {{{rows}}} {HOLDS}"),
    )
    .await?;
    let rows: String = VIEW
        .iter()
        .map(|(name, fields, tasks, says)| {
            format!("{{'{name}', {{{fields}}}, {{{tasks}}}, [==[{says}]==]}}, ")
        })
        .collect();
    case(
        server,
        "kinds_view",
        &format!("local rows = {{{rows}}} {SAYS}"),
    )
    .await
}

const SAYS: &str = r#"local bad = {}
    for _, row in ipairs(rows) do
      local g = {id = "g1", kind = "automate", item = "iron-plate", rate = 60, origin = "PLAYER", status = "ACTIVE", surface = s.name, force = f.name, trace = {}}
      for k, v in pairs(row[2]) do g[k] = v end
      g.tasks = row[3]
      for _, t in ipairs(g.tasks) do t.status, t.rate = t.status or "AVAILABLE", t.rate or 60 end
      local d = G.describe(g, true)
      for _, k in ipairs({"id", "item", "status", "origin", "plan", "next", "target_per_second"}) do d[k] = nil end
      local got = serpent.line(d, {comment = false, sortkeys = true})
      if got ~= row[4] then bad[#bad + 1] = row[1] .. ": " .. got end
    end
    assert(#bad == 0, table.concat(bad, "\n@@"))"#;

const PLACES: &str = r#"local names = {}
    local function box(name, x) names[x] = name return {left_top = {x = x, y = 0}, right_bottom = {x = x + 1, y = 1}} end
    local function at(name, x) names[x] = name return {x = x, y = 0.5} end
    local BLOCK = {area = box("B", 10)}
    local BOXED = {area = BLOCK.area, boxes = {box("C", 12), box("D", 14)}}
    local BELT = {area = BLOCK.area, belt = {fuel_chest = at("b", 30.5)}}
    local SLOT = {area = BLOCK.area, bus = {slot = 0}}
    local FARM = {area = box("F", 16), site = {chest = at("f", 32.5)}, loop = {parts = {{role = "chest", fuel = true, position = at("l", 34.5)},
      {role = "assembler", position = at("a", 36.5)}, {role = "arm", position = at("?", 40.5)}}}}
    local OUTPOST = {boxes = {box("O", 18)}, fuel_chests = {at("o", 38.5)}}
    local HUNG = {boxes = {box("H", 20)}}"#;

const HOLDS: &str = r#"local ledger, supply, bad = mod('production.goals_ledger'), mod('production.base_supply'), {}
    local function holds()
      local ground, kept, fuel = "", "", ""
      for _, b in ipairs(ledger.areas(0)) do ground = ground .. names[b.left_top.x] end
      local res = supply.reservations(s, true)
      for _, a in ipairs(res.areas) do kept = kept .. names[a[1]] .. (a.chests and "+" or "") end
      for _, q in ipairs(res.spots) do kept = kept .. names[q[1]] end
      for _, x in ipairs({30.5, 32.5, 34.5, 36.5, 38.5, 40.5}) do
        for _, kind in ipairs({"container", "assembling-machine"}) do
          local found = ledger.fuel_chest({valid = true, type = kind, position = {x = x, y = 0.5}, surface = s})
          -- (A loop's assembler is one whatever stands there; everything else counts as a chest only.)
          if found and (kind == "container") == (names[x] ~= "a") then fuel = fuel .. names[x] end
          if found and kind == "assembling-machine" and names[x] ~= "a" then fuel = fuel .. "!" end
        end
      end
      return ground .. "|" .. kept .. "|" .. fuel
    end
    for _, row in ipairs(rows) do
      local g = {id = "g1", kind = "automate", item = "iron-plate", rate = 60, origin = "PLAYER", status = "ACTIVE", surface = s.name, force = f.name,
        trace = {}, tasks = {}}
      for k, v in pairs(row[2]()) do g[k] = v end
      storage.goals = {[0] = {next = 10, list = {g}}}
      local got = holds()
      if got ~= row[3] then bad[#bad + 1] = row[1] .. ": " .. got .. ", not " .. row[3] end
      -- (Cancelled, or on another planet: nothing of it is held here.)
      g.status = "CANCELLED"
      if holds() ~= "||" then bad[#bad + 1] = row[1] .. ", cancelled: " .. holds() end
      g.status, g.surface = "ACTIVE", "elsewhere"
      if holds():match("|.*") ~= "||" then bad[#bad + 1] = row[1] .. ", elsewhere: " .. holds() end
    end
    storage.goals = {}
    if storage.base_supply then storage.base_supply.res = nil end
    assert(#bad == 0, table.concat(bad, "; "))"#;

const ASK: &str = r#"local bus, bad = mod('production.block_goal'), {}
    local function made(fields, more)
      local g = {id = "g1", kind = "automate", item = "iron-plate", rate = 60, origin = "PLAYER", status = "ACTIVE", surface = s.name, force = f.name, trace = {},
        tasks = {{id = "g1/verify", kind = "VERIFY", target = "iron-plate", rate = 60, measured = 30, status = "ACTIVE"}}}
      for k, v in pairs(fields()) do g[k] = v end
      for k, v in pairs(more or {}) do g[k] = v end
      storage.goals = {[0] = {next = 10, list = {g}}}
      return g, storage.goals[0]
    end
    local ask = {
      function(fields)
        made(fields, {origin = "AUTONOMOUS"})
        return bus.measured(rec, {id = "g8", item = "iron-plate", surface = s.name}) == 1
      end,
      function(fields)
        local _, book = made(fields, {status = "CANCELLED", cancelled_at = game.tick - 100000})
        G.prune(rec, book)
        return #book.list == 1
      end,
      function(fields)
        made(fields)
        local p, counted = {recipes = {{item = "pipe", rate = 1}, {item = "iron-plate", rate = 1}}, raw = {}}, false
        G.share_parts(rec, "pipe", p, {}, function() counted = true return p end)
        return counted
      end,
      function(fields) return G.takes_supply((made(fields))) end,
      function(fields) return G.describe((made(fields))).measured_per_second ~= nil end,
      function(fields)
        local d = {}
        G.say_by_hand(d, (made(fields)), false)
        return d.fed ~= nil
      end,
      function(fields)
        local g, book = made(fields)
        G.blocked(g, {{code = "NOT_MADE", text = "a test"}})
        book.replan_at = 0
        local util, asked = mod('core.util'), false
        local add, add_mall, turn, left = G.add, G.add_mall, util.turn, util.budget_left
        G.add = function() asked = true util.fail("not now") end
        G.add_mall = G.add
        util.turn, util.budget_left = function() return true end, function() return 1000 end
        -- (First its plan is looked for, over ticks; with that there it is planned again.)
        G.drop_plans(rec)
        local ok, err = pcall(G.replan_tick, rec)
        local early = asked
        local looked = plan_out(rec)
        if ok then ok, err = pcall(G.replan_tick, rec) end
        G.add, G.add_mall, util.turn, util.budget_left = add, add_mall, turn, left
        G.drop_plans(rec)
        assert(ok and g.status == "BLOCKED", tostring(err) .. " " .. g.status)
        assert(not early and looked == asked, "planned again before its plan was looked for, or without")
        return asked
      end,
      function(fields)
        local g, O, F = made(fields)
        O, F = g.outpost, g.farm
        for _, k in ipairs({"column_search", "fluid_search", "fluid_cache", "row_retries", "belt_search", "line_search"}) do g[k] = {} end
        for _, k in ipairs(O and {"search", "slist", "sj", "sbest", "sd"} or {}) do O[k] = {} end
        if F then F.search = {} end
        g.status = "CANCELLED"
        G.touch(g, 0)
        return not (g.column_search or g.fluid_search or g.fluid_cache or g.row_retries or g.belt_search or g.line_search or (F and F.search)
          or (O and (O.search or O.slist or O.sj or O.sbest or O.sd)))
      end,
    }
    for _, row in ipairs(rows) do
      local got = {}
      for i, f in ipairs(ask) do got[i] = f(row[2]) and "y" or "n" end
      got = table.concat(got)
      if got ~= row[3] then bad[#bad + 1] = row[1] .. ": " .. got .. ", not " .. row[3] end
    end
    -- (On the main bus nothing is carried by hand.)
    local d = {}
    G.say_by_hand(d, (made(rows[1][2])), true)
    if d.fed then bad[#bad + 1] = "plain beside the bus: " .. d.fed end
    storage.goals = {}
    assert(#bad == 0, table.concat(bad, "; "))"#;
