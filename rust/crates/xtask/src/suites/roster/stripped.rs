//! A pack that removed buildings the base game has (`steel-chest`, `stone-furnace`): what the mod would have made by name, it takes
//! from the prototypes there are.
use super::super::util::{modj, num};
use super::{j, raw_ok};
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::json;

/// Both buildings gone, with their items and recipes; what was made of them is made of something else. In the furnace's place the
/// pack has a kiln, its recipe not researched yet.
pub(super) fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-stripped";
    (
        name.into(),
        vec![
            (
                "info.json".into(),
                json!({"name": name, "version": "1.0.0", "title": name, "author": "test",
                    "factorio_version": "2.1", "dependencies": ["base"]})
                .to_string(),
            ),
            (
                "data-final-fixes.lua".into(),
                r#"local kiln = table.deepcopy(data.raw.furnace["stone-furnace"])
kiln.name, kiln.minable.result, kiln.next_upgrade, kiln.fast_replaceable_group = "aie-test-kiln", "aie-test-kiln", nil, nil
local item = table.deepcopy(data.raw.item["stone-furnace"])
item.name, item.place_result = "aie-test-kiln", "aie-test-kiln"
data:extend({kiln, item, {type = "recipe", name = "aie-test-kiln", enabled = false,
  ingredients = {{type = "item", name = "stone", amount = 6}}, results = {{type = "item", name = "aie-test-kiln", amount = 1}}}})
local instead = {["steel-chest"] = "iron-chest", ["stone-furnace"] = "stone"}
for name in pairs(instead) do
  data.raw.item[name], data.raw.recipe[name] = nil, nil
  data.raw.container[name], data.raw.furnace[name] = nil, nil
end
for _, kind in pairs(data.raw) do
  for _, p in pairs(kind) do
    if instead[p.next_upgrade] then p.next_upgrade = nil end
  end
end
for _, recipe in pairs(data.raw.recipe) do
  for _, i in pairs(recipe.ingredients or {}) do i.name = instead[i.name] or i.name end
end
for _, tech in pairs(data.raw.technology) do
  local effects = {}
  for _, e in pairs(tech.effects or {}) do
    if not instead[e.recipe] then effects[#effects + 1] = e end
  end
  tech.effects = effects
end
"#
                .into(),
            ),
        ],
    )
}

pub(super) async fn run(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?; // (the game swallows a save's first Lua command)
    check_eq!(
        "stripped/fixture",
        j(server, "rcon.print(tostring(prototypes.entity['steel-chest'] == nil and prototypes.entity['stone-furnace'] == nil))").await?,
        json!(true),
        "both are gone"
    );
    // (Paused: an idle engineer spends plates on armor of its own between two commands.)
    server.lua("game.tick_paused = true rcon.print(1)").await?;
    removed_player(server).await?;
    server.lua("game.tick_paused = false rcon.print(1)").await?;
    smelting_by_hand(server).await
}

/// Plates asked for with no furnace standing: without one it can have, it says so; with one, it builds that one and smelts.
async fn smelting_by_hand(server: &Server) -> R<()> {
    // (The rescued plates lie in a chest it could take from.)
    server.lua("for _, c in pairs(game.surfaces[1].find_entities_filtered{name = 'iron-chest'}) do c.destroy() end rcon.print(1)").await?;
    raw_ok(
        server,
        "test_engineer",
        json!({"owner": 17, "id": 92, "name": "Smith", "position": {"x": 0, "y": -30}}),
    )
    .await?;
    let plan = "local rec = storage.engineers[92] local ok, steps, why = pcall(mod('jobs').make_steps, rec, 'iron-plate', 5, 'owner', true) ";
    let v = j(
        server,
        &format!(
            "local e = storage.engineers[92].entity e.insert{{name = 'iron-ore', count = 10}} e.insert{{name = 'coal', count = 5}} \
             e.insert{{name = 'stone', count = 6}} {plan} rcon.print(helpers.table_to_json({{ok = ok, steps = steps, why = why or (not ok and tostring(steps))}}))"
        ),
    )
    .await?;
    check!(
        "stripped/no-furnace",
        v["ok"] == true
            && v["steps"].is_null()
            && v["why"]
                .as_str()
                .is_some_and(|w| w.contains("no furnace to smelt in")),
        "it says there's no furnace to be had: {v}"
    );
    let v = j(
        server,
        &format!(
            "storage.engineers[92].entity.force.recipes['aie-test-kiln'].enabled = true {plan} \
             local placed = {{}} for _, s in ipairs(ok and steps or {{}}) do if s.action == 'place' then placed[#placed + 1] = s.item end end \
             if ok and steps then steps[#steps] = nil mod('jobs').start(rec, 'steps', {{steps = steps}}) end \
             game.speed = 20 rcon.print(helpers.table_to_json({{placed = placed, why = why or (not ok and tostring(steps))}}))"
        ),
    )
    .await?;
    check_eq!(
        "stripped/kiln",
        v["placed"],
        json!(["aie-test-kiln"]),
        "the furnace the pack has: {v}"
    );
    let plates = server
        .until("the plates", 60.0, async || {
            let n = j(
                server,
                "rcon.print(storage.engineers[92].entity.get_item_count('iron-plate'))",
            )
            .await?;
            Ok((num(&n) >= 5.0).then_some(()))
        })
        .await;
    server.lua("game.speed = 1 rcon.print(1)").await?;
    check!(
        "stripped/kiln",
        plates.is_ok(),
        "the plates are smelted: {}",
        j(server, "local r = storage.engineers[92] rcon.print(helpers.table_to_json({job = r.job and r.job.kind, step = r.job and r.job.index, have = r.entity.get_item_count('iron-plate')}))").await?
    );
    Ok(())
}

/// A removed player whose engineer's things can be put nowhere else: into a chest the game has; none, and everybody is told.
async fn removed_player(server: &Server) -> R<()> {
    for (owner, id, x) in [(15, 90, -20), (16, 91, 20)] {
        raw_ok(
            server,
            "test_engineer",
            json!({"owner": owner, "id": id, "name": "Rescue", "position": {"x": x, "y": 30}}),
        )
        .await?;
    }
    modj(
        server,
        "local R = mod('roster') R.spill = function() return false end \
         for _, id in pairs({90, 91}) do storage.engineers[id].entity.insert{name = 'iron-plate', count = 77} end \
         rcon.print('[]')",
    )
    .await?;
    raw_ok(server, "test_player_removed", json!({"index": 15})).await?;
    let v = j(
        server,
        "local o = {gone = storage.engineers[90] == nil, plates = 0} \
         for _, c in pairs(game.surfaces[1].find_entities_filtered{name = 'iron-chest', position = {-20, 30}, radius = 14}) do \
           o.plates = o.plates + c.get_inventory(defines.inventory.chest).get_item_count('iron-plate') end \
         rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    check!(
        "stripped/rescue",
        v["gone"] == true && num(&v["plates"]) == 77.0,
        "the plates are in the largest chest there is: {v}"
    );
    // No chest at all: it stays with everything, and its force is told where.
    modj(
        server,
        "local R = mod('roster') local real = R.stranded R.rescue_chest = function() return nil end \
         R.stranded = function(rec) storage.test_stranded = rec.id real(rec) end rcon.print('[]')",
    )
    .await?;
    raw_ok(server, "test_player_removed", json!({"index": 16})).await?;
    check_eq!(
        "stripped/stranded",
        j(server, "rcon.print(helpers.table_to_json({told = storage.test_stranded, plates = storage.engineers[91] and storage.engineers[91].entity.get_item_count('iron-plate')}))").await?,
        json!({"told": 91, "plates": 77}),
        "it stays whole, and it was said"
    );
    Ok(())
}
