//! What a craft, a machine and a drill give, asked where the player sees it (`ONLY=goals-rates`), on a flat world of powered
//! machines: chance products, productivity, and what `products_finished` counts.
use super::util::flat;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("goals-rates", StartOptions::port(ports::GOALS), body).await
}

/// A powered centrifuge on uranium processing, and two assemblers with four productivity modules (gears; cables, two a craft).
const MACHINES: &str = "local _, rec = next(storage.engineers) local e = rec.entity local s, f = e.surface, e.force e.teleport({0, 0}) \
    local function put(name, x, y) return s.create_entity{name = name, position = {x, y}, force = f} end \
    local power = put('electric-energy-interface', -3, 0) power.power_production = 1e8 / 60 power.electric_buffer_size = 1e8 \
    put('substation', 4, 4) \
    f.recipes['uranium-processing'].enabled = true local c = put('centrifuge', 8.5, 0.5) c.set_recipe('uranium-processing') c.insert{name = 'uranium-ore', count = 500} \
    storage.rates_rig = {} \
    for i, r in ipairs({{'iron-gear-wheel', 'iron-plate'}, {'copper-cable', 'copper-plate'}}) do \
      f.recipes[r[1]].enabled = true \
      local a = put('assembling-machine-3', 0.5 + 4 * i, 8.5) a.set_recipe(r[1]) \
      for _ = 1, 4 do a.get_module_inventory().insert{name = 'productivity-module-3', count = 1} end \
      a.insert{name = r[2], count = 100} storage.rates_rig[i] = a end \
    rcon.print(1)";

async fn body(server: &Server) -> R<()> {
    let game = server.game("rates-test");
    server.lua(&flat(64, true)).await?;
    server.lua("rcon.print('ok')").await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.mod_lua(MACHINES).await?;
    server.lua("game.speed = 10 rcon.print(1)").await?;
    tokio::time::sleep(Duration::from_secs(6)).await;

    // What `products_finished` counts, with a productivity bonus: items made against crafts paid for.
    let counted = server
        .mod_lua_json(
            "local out = {} for i, a in ipairs(storage.rates_rig) do local r = a.get_recipe() \
             out[i] = {finished = a.products_finished, bonus = a.productivity_bonus, \
               made = a.get_output_inventory().get_item_count(r.products[1].name), each = r.products[1].amount, \
               used = 100 - a.get_inventory(defines.inventory.crafter_input).get_item_count(r.ingredients[1].name), \
               takes = r.ingredients[1].amount} end rcon.print(helpers.table_to_json(out))",
        )
        .await?;
    println!("  products_finished: {counted}");

    // (Emptied, so it's at work when asked.)
    server
        .mod_lua("game.speed = 1 for _, c in pairs(game.surfaces[1].find_entities_filtered{name = 'centrifuge'}) do \
            c.get_output_inventory().clear() c.insert{name = 'uranium-ore', count = 50} end rcon.print(1)")
        .await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let found: Value = game
        .tool("find", json!({"name": "uranium-235"}))
        .await?
        .result;
    let made = found["made"][0].as_str().unwrap_or_default().to_string();
    // 1 in 143 crafts (0.007) of one a 12 s craft, at the centrifuge's speed 1: 0.00058 a second, not 0.083.
    check!(
        "goals-rates/chance",
        made.contains(", 0.000583/s"),
        "find's rate of a chance product: {found}"
    );

    // With +30% mining productivity: a burner drill digs 0.325 ore a second, so 120 a minute takes 7 of them, not 8, and a
    // pumpjack on a well at its normal amount gives 13 a second, not 10.
    server
        .lua("game.forces.player.mining_drill_productivity_bonus = 0.3 rcon.print(1)")
        .await?;
    let planned = game
        .tool("plan", json!({"goal": "iron-ore", "per_minute": 120}))
        .await?
        .result
        .to_string();
    check!(
        "goals-rates/drills",
        planned.contains("7 burner-mining-drill"),
        "drills planned for 120 iron ore a minute: {planned}"
    );
    let well = server
        .mod_lua(
            "local _, rec = next(storage.engineers) local s = rec.entity.surface \
             local r = s.create_entity{name = 'crude-oil', position = {20.5, 20.5}, amount = prototypes.entity['crude-oil'].normal_resource_amount} \
             rcon.print(string.format('%.2f', mod('fluid_line').well_rate('pumpjack', r, rec.entity.force)))",
        )
        .await?;
    check!(
        "goals-rates/well",
        well.trim() == "13.00",
        "a pumpjack's units a second: {well}"
    );
    Ok(())
}
