//! What a machine a drill feeds is a source of: a furnace of what its ore smelts into and of nothing else, a chest of the ore. An order for
//! ore beside a drill and its furnace digs it; for plates it waits there, and says so. `CASE=pair`.
use super::*;
use crate::suites::util::{modj, modl};

/// `pair`: the engineer's own drill on iron ore with its furnace; `chest`: the same with a chest; `other`: an empty furnace beside them.
const SCENE: &str = r#"local J, E = mod("job.jobs"), mod("crew.engineer")
local s, f = game.surfaces[1], game.forces.player
local _, rec = next(storage.engineers)
local e = rec.entity
local function own(name, x, y, dir)
  local m = s.create_entity{name = name, position = {x, y}, direction = dir, force = f}
  rec.built[m.unit_number] = m
  return m
end
local function fresh()
  if rec.job then J.cancel(rec) end
  for _, x in ipairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x.type ~= "character" then x.destroy() end end
  for _, k in ipairs({"built_index", "built_info", "own_view", "given_view", "crafts", "starter", "held_order"}) do rec[k] = nil end
  rec.built, rec.defense, storage.drill_fed, storage.sources_seen, storage.base_supply = {}, {kit_on = false}, nil, nil, nil
  e.clear_items_inside() e.teleport({0, 0}) e.insert{name = "coal", count = 5}
  for x = 8, 15 do for y = -4, 3 do s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 5000} end end
  T = {other = own("stone-furnace", 0, 8), drill = own("burner-mining-drill", 9, 1, defines.direction.west), from = game.tick, said = {}, mined = 0}
end
local function pair() T.furnace = own("stone-furnace", 7, 1) T.furnace.insert{name = "coal", count = 20} T.drill.insert{name = "coal", count = 20} end
local function chest(fuel) T.chest = own("wooden-chest", T.drill.drop_position.x, T.drill.drop_position.y) if fuel then T.drill.insert{name = "coal", count = 20} end end
fresh() game.speed = 20 "#;

struct Row {
    name: &'static str,
    /// What stands there besides `other`, and the order.
    act: &'static str,
    /// Lua that is true once it went right; the minutes of the game it may take.
    want: &'static str,
    minutes: f64,
}

const ROWS: [Row; 7] = [
    Row {
        name: "ore for a furnace",
        act: "pair() J.start(rec, 'insert', {item = 'iron-ore', count = 19, x = 0, y = 8}, 'auto')",
        want: "T.other.get_item_count('iron-ore') == 19",
        minutes: 3.0,
    },
    Row {
        name: "ore for somebody",
        act: "pair() T.to = E.create(rec.owner, s, f, {x = 3, y = 3}, {1, 1, 1}, 'Taker', 891) J.start(rec, 'give', {item = 'iron-ore', count = 10, engineer = 891})",
        want: "T.to.entity.get_item_count('iron-ore') == 10",
        minutes: 3.0,
    },
    // (They stay: the plates of that furnace, and the ore of a chest.)
    Row {
        name: "plates of that furnace",
        act: "pair() T.box = own('wooden-chest', -3.5, 8.5) J.start(rec, 'insert', {item = 'iron-plate', count = 8, x = -3.5, y = 8.5}, 'auto')",
        want: "T.box.get_item_count('iron-plate') == 8 and T.furnace.products_finished >= 8 and T.words:find('waiting for iron%-plate at the stone%-furnace at %(7,1%)')",
        minutes: 3.0,
    },
    Row {
        name: "ore of a chest",
        act: "chest(true) J.start(rec, 'insert', {item = 'iron-ore', count = 19, x = 0, y = 8}, 'auto')",
        want: "T.other.get_item_count('iron-ore') == 19 and T.words:find('waiting for iron%-ore at the wooden%-chest at') and T.mined == 0",
        minutes: 4.0,
    },
    // (Too little wood in its fuel slot, and the engineer holds coal: the wood comes out first, or no coal goes in.)
    Row {
        name: "a furnace holding another fuel",
        act: "T.other.insert{name = 'wood', count = 1} T.box = own('wooden-chest', -3.5, 8.5) J.start(rec, 'insert', {item = 'iron-plate', count = 8, x = -3.5, y = 8.5}, 'auto')",
        want: "T.box.get_item_count('iron-plate') == 8 and e.get_item_count('wood') == 1 and T.other.get_fuel_inventory().get_item_count('wood') == 0",
        minutes: 4.0,
    },
    // (Set by recipe with none set, the inserter gets nothing in: the engineer's own is set when its plates are asked for.)
    Row {
        name: "a furnace an inserter feeds",
        act: "local from = own('wooden-chest', -2.5, 8.5) from.insert{name = 'iron-ore', count = 5} own('burner-inserter', -1.5, 8.5, defines.direction.west).insert{name = 'coal', count = 2} T.other.insert{name = 'coal', count = 2} J.start(rec, 'take', {item = 'iron-plate', count = 1, x = 0, y = 8}, 'auto')",
        want: "T.other.type == 'furnace' or T.other.get_recipe() ~= nil",
        minutes: 2.0,
    },
    // (Its drill has nothing to burn: no ore ever comes.)
    Row {
        name: "a chest that gets none",
        act: "chest(false) e.clear_items_inside() J.start(rec, 'insert', {item = 'iron-ore', count = 19, x = 0, y = 8}, 'auto')",
        want: "T.other.get_item_count('iron-ore') == 19",
        minutes: 14.0,
    },
];

/// Looked at every half second: what the engineer says it is at, and whether it digs.
const LOOK: &str = r#"local J = mod("job.jobs") local s, f = game.surfaces[1], game.forces.player local rec
for _, r in pairs(storage.engineers) do if r.id ~= 891 then rec = r end end local e = rec.entity
local now = J.describe(rec) now = now and now.doing or "nothing"
if T.said[#T.said] ~= now then T.said[#T.said + 1] = now end
if e.mining_state.mining then T.mined = T.mined + 1 end
T.words = table.concat(T.said, " | ") "#;

pub(super) async fn pair(server: &Server, feed: &mut Feed) -> R<()> {
    let mut wrong = vec![];
    for row in &ROWS {
        feed.game
            .tool("stop", json!({"crafting": true, "queue": true}))
            .await?;
        server.lua(&flat(60, true)).await?;
        // (A refusal is a table, which a command may not raise.)
        let refused = modl(
            server,
            &format!("{SCENE} local ok, why = pcall(function() {} end) rcon.print(ok and '' or serpent.line(why))", row.act),
        )
        .await?;
        if !refused.trim().is_empty() {
            wrong.push(format!("{}: {refused}", row.name));
            continue;
        }
        let mut seen = Value::Null;
        for _ in 0..600 {
            wait_ticks(server, 30).await?;
            seen = modj(
                server,
                &format!(
                    "{LOOK} rcon.print(helpers.table_to_json{{right = ({}) and true or false, minutes = (game.tick - T.from) / 3600, busy = rec.job ~= nil, words = T.words, mined = T.mined, pack = e.get_main_inventory().get_contents()}})",
                    row.want
                ),
            )
            .await?;
            let late = seen["minutes"].as_f64().unwrap_or(99.0) > row.minutes;
            if seen["right"] == json!(true) || late || seen["busy"] == json!(false) {
                break;
            }
        }
        println!("pair, {}: {seen}", row.name);
        if seen["right"] != json!(true) {
            wrong.push(format!("{}: {seen}", row.name));
        }
        modl(server, "local E = storage.engineers[891] if E then if E.entity and E.entity.valid then E.entity.destroy() end storage.engineers[891], storage.engineer_order = nil, nil end game.speed = 1 rcon.print(1)").await?;
    }
    // Somebody else's furnace with no recipe: said, neither set nor waited for. (Only where furnaces are set by recipe.)
    server.lua(&flat(60, true)).await?;
    let kind = modl(server, &format!("{SCENE} T.drill.insert{{name = 'coal', count = 20}} \
        local m = s.create_entity{{name = 'stone-furnace', position = {{7, 1}}, force = f}} m.insert{{name = 'coal', count = 5}} rcon.print(m.type)")).await?;
    if kind.trim() != "furnace" {
        feed.poll().await?;
        let failed = feed.count("job_failed");
        let r = feed
            .game
            .tool(
                "take",
                json!({"item": "iron-plate", "count": 8, "x": 7, "y": 1}),
            )
            .await?;
        let said = if r.ok {
            feed.until(server, "the take to end", 60.0, |f| {
                f.count("job_failed") > failed
            })
            .await?;
            json!(feed.field("job_failed", "reason").pop()).to_string()
        } else {
            r.error.clone()
        };
        println!("pair, somebody's furnace with no recipe: {said}");
        if !said.contains("has no recipe set: set it, or ping it") {
            wrong.push(format!("somebody's furnace with no recipe: {said}"));
        }
        server.lua("game.speed = 1").await?;
    }
    check!("tasks/pair", wrong.is_empty(), "{wrong:#?}");
    Ok(())
}
