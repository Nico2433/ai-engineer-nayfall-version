//! What a goal's kind decides, in the places that ask it: each row of the table in one goal of that kind, on the mod's own functions.
use super::case;
use crate::R;
use crate::server::Server;

/// (Goal, its fields besides a goal's own, the six answers as y or n.) In order: keep-busy's own counts as fed by hand (block_goal),
/// cancelled long ago it is kept (goals_lifecycle.prune), another goal may count on what it makes (goals_shared), it takes supply
/// (goals_supply), its measured rate is shown and it is said to be fed by hand (goals_view).
const ROWS: [(&str, &str, &str); 15] = [
    ("plain", "", "ynyyyy"),
    ("line", "line = LINE", "nnynyn"),
    ("fluid", "fluid = FLUID", "ynyyyn"),
    ("hung", "hung = {boxes = {}}", "nyynyn"),
    ("farm", "kind = 'farm', farm = FARM", "nynnnn"),
    ("outpost", "kind = 'outpost', outpost = OUTPOST", "nynnnn"),
    (
        "recycle, no place yet",
        "kind = 'recycle', recycle = {from = 'scrap', machine = 'recycler', chest = 'wooden-chest', collected = 0, count = 5}",
        "nnnnnn",
    ),
    (
        "recycle",
        "kind = 'recycle', recycle = {from = 'scrap', machine = 'recycler', chest = 'wooden-chest', collected = 0, count = 5, at = {x = 1, y = 1}}",
        "nynnnn",
    ),
    ("supply, line", "add_tag = 'supply1', line = LINE", "nyynyn"),
    ("supply, plain", "add_tag = 'supply:for:g9'", "nyynyy"),
    (
        "supply, fluid",
        "add_tag = 'supply:for:g9', fluid = FLUID",
        "nyynyn",
    ),
    ("on a bus slot", "block = SLOT", "nyyyyy"),
    (
        "mall on a bus slot",
        "kind = 'mall', products = {'pipe'}, block = SLOT",
        "nynnnn",
    ),
    // (Only another mod's items could make these two.)
    ("line, fluid", "line = LINE, fluid = FLUID", "nnynyn"),
    (
        "mall, fluid",
        "kind = 'mall', products = {'pipe'}, fluid = FLUID",
        "nnnnnn",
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
    .await
}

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
