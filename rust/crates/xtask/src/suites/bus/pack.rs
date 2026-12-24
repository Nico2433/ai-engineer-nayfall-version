//! A science pack of a mod's rides the science belt to the labs, as red does.
use super::lay_out;
use crate::server::Server;
use crate::{R, check};
use serde_json::json;

/// One more pack, made of iron and copper plates, that the lab takes and one technology asks for.
pub(super) fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-pack-mod";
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
                "data-updates.lua".into(),
                r#"local pack = table.deepcopy(data.raw.item["automation-science-pack"])
pack.name = "aie-test-pack"
data:extend({pack,
  {type = "recipe", name = "aie-test-pack", energy_required = 5,
    ingredients = {{type = "item", name = "iron-plate", amount = 1}, {type = "item", name = "copper-plate", amount = 1}},
    results = {{type = "item", name = "aie-test-pack", amount = 1}}},
  {type = "technology", name = "aie-test-research", icon = "__base__/graphics/technology/automation.png", icon_size = 256,
    unit = {count = 1000, time = 10, ingredients = {{"aie-test-pack", 1}}}},
  -- (One of the first technologies asks for it, as a big mod's start card is asked for.)
  {type = "technology", name = "aie-test-start", icon = "__base__/graphics/technology/automation.png", icon_size = 256,
    unit = {count = 1, time = 10, ingredients = {{"aie-test-pack", 1}}}}})
table.insert(data.raw.lab.lab.inputs, "aie-test-pack")
"#
                .into(),
            ),
        ],
    )
}

pub(super) async fn run(server: &Server) -> R<()> {
    let mut run = lay_out(server).await?;
    // (The first rung, whatever its name.)
    let ladder = server
        .mod_lua("rcon.print(table.concat(mod('core.labs').ladder(), ' '))")
        .await?;
    check!(
        "bus/pack",
        ladder.starts_with("aie-test-pack automation-science-pack "),
        "the mod's start pack leads the ladder: {ladder}"
    );
    server
        .lua("game.forces.player.add_research(\"aie-test-research\") rcon.print(\"ok\")")
        .await?;
    run.run_goal(json!({"item": "aie-test-pack", "per_minute": 5}))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    let got = server
        .mod_lua("local lanes = storage.engineers[0].auto.science_lanes rcon.print(helpers.table_to_json({lane = lanes and lanes['aie-test-pack'], researched = game.forces.player.research_progress}))")
        .await?;
    let got: serde_json::Value = serde_json::from_str(&got).map_err(|e| format!("{e}: {got}"))?;
    check!(
        "bus/pack",
        got["lane"] == "south" && got["researched"].as_f64().unwrap_or(0.0) > 0.0,
        "the mod's pack goes to the labs by belt and they research with it: {got}"
    );
    server.lua("game.speed=1 rcon.print(\"ok\")").await?;
    println!("pack on the science belt: {got}");
    Ok(())
}
