//! A pack that removed buildings the base game has (`steel-chest`, `stone-furnace`): what the mod would have made by name, it takes
//! from the prototypes there are.
use super::super::util::{modj, num};
use super::{j, raw_ok};
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::json;

/// Both buildings gone, with their items and recipes; what was made of them is made of something else.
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
                r#"local instead = {["steel-chest"] = "iron-chest", ["stone-furnace"] = "stone"}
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
    removed_player(server).await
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
