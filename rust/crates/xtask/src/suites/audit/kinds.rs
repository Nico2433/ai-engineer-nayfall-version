//! What a goal's kind decides, in the places that ask it: each row of the table in one goal of that kind, on the mod's own functions.
use super::case;
use crate::R;
use crate::server::Server;

/// (Goal, its fields besides a goal's own, the answers as y or n.) In order: keep-busy's own counts as fed by hand (block_goal),
/// cancelled long ago it is kept (goals_lifecycle.prune), another goal may count on what it makes (goals_shared), it takes supply
/// (goals_supply), its measured rate is shown and it is said to be fed by hand (goals_view), blocked it is planned again
/// (goals_lifecycle), and cancelled it holds no search (goals_index).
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
        "nynnnnny",
    ),
    // (Only another mod's items could make these two.)
    ("line, fluid", "line = LINE, fluid = FLUID", "nnynynyy"),
    (
        "mall, fluid",
        "kind = 'mall', products = {'pipe'}, fluid = FLUID",
        "nnnnnnny",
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
    .await
}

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
        local add, turn, left = G.add, util.turn, util.budget_left
        G.add = function() asked = true util.fail("not now") end
        util.turn, util.budget_left = function() return true end, function() return 1000 end
        local ok, err = pcall(G.replan_tick, rec)
        G.add, util.turn, util.budget_left = add, turn, left
        assert(ok and g.status == "BLOCKED", tostring(err) .. " " .. g.status)
        return asked
      end,
      function(fields)
        local g, O, F = made(fields)
        O, F = g.outpost, g.farm
        for _, k in ipairs({"column_search", "fluid_search", "fluid_cache", "row_retries", "belt_search"}) do g[k] = {} end
        for _, k in ipairs(O and {"search", "slist", "sj", "sbest", "sd"} or {}) do O[k] = {} end
        if F then F.search = {} end
        g.status = "CANCELLED"
        G.touch(g, 0)
        return not (g.column_search or g.fluid_search or g.fluid_cache or g.row_retries or g.belt_search or (F and F.search)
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
