//! A player's steam net as pipe_net reads it: what its machines make and take, what an added machine needs, and the joint.
use crate::R;
use crate::check;
use crate::planets::World;
use serde_json::{Value, json};

// A desiccation furnace at work piped to two steam assemblers, on ground of its own.
const BUILD: &str = r##"local s = game.surfaces["lignumis"] local x, y = 300, 300
s.request_to_generate_chunks({x, y}, 2) s.force_generate_chunk_requests()
for _, e in pairs(s.find_entities_filtered{area = {{x - 20, y - 20}, {x + 30, y + 20}}}) do e.destroy() end
local tiles = {} for tx = x - 20, x + 30 do for ty = y - 20, y + 20 do tiles[#tiles + 1] = {name = "landfill", position = {tx, ty}} end end s.set_tiles(tiles)
local function put(n, px, py) return s.create_entity{name = n, position = {px, py}, force = "player"} end
local fur = put("desiccation-furnace", x, y)
local c = fur.get_fluid_box_pipe_connections(1)[1].target_position
for i = 0, 4 do put("gold-pipe", c.x + i, c.y) end
put("steam-assembling-machine", c.x + 6, c.y) put("steam-assembling-machine", c.x + 9, c.y)
local r = game.forces.player.recipes["moist-stromatolite-remnant-desiccation"] local was = r.enabled r.enabled = true
fur.get_fuel_inventory().insert{name = "coal", count = 50}
fur.get_inventory(defines.inventory.crafter_input).insert{name = "moist-stromatolite-remnant", count = 100}
rcon.print(helpers.table_to_json({x = c.x, y = c.y, was = was}))"##;

pub(super) async fn check_pipe_net(w: &World<'_>) -> R<String> {
    let case = "planets/steam-net";
    let at: Value = serde_json::from_str(&w.lua(BUILD).await?).map_err(|e| e.to_string())?;
    let read = async |count: u32| -> R<Value> {
        let r = w
            .server
            .raw(
                "planet-lignumis",
                "test_pipe_net",
                json!({"surface": "lignumis", "position": at, "radius": 20, "fluid": "steam", "machine": "steam-assembling-machine", "count": count}),
            )
            .await?;
        check!(case, r["ok"] == json!(true), "test_pipe_net ({r})");
        Ok(r["nets"][0].clone())
    };
    let n = |v: &Value| v.as_f64().unwrap_or(-1.0);
    let mut net = read(2).await?;
    // (The furnace takes a moment to light: a net with nothing in it isn't one to join.)
    for _ in 0..60 {
        if n(&net["made"]) > 0.0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        net = read(2).await?;
    }
    // 200 steam in 12 s; a 25 kW assembler on 165 steam takes 25/30 a second.
    check!(
        case,
        (n(&net["made"]) - 200.0 / 12.0).abs() < 0.01,
        "made ({net})"
    );
    check!(
        case,
        (n(&net["taken"]) - 2.0 * 25.0 / 30.0).abs() < 0.01,
        "taken ({net})"
    );
    check!(
        case,
        (n(&net["added"]) - 2.0 * 25.0 / 30.0).abs() < 0.01,
        "added ({net})"
    );
    check!(
        case,
        net["spares"] == json!(true) && net["joint"].is_object(),
        "spare and a joint ({net})"
    );
    let many = read(13).await?;
    check!(
        case,
        many["spares"] == json!(false),
        "13 more are more than it spares ({many})"
    );
    // (Its own ground and recipe put back: the rest of the suite runs on this world.)
    w.lua(&format!(
        r#"for _, e in pairs(game.surfaces["lignumis"].find_entities_filtered{{area = {{{{280, 280}}, {{330, 320}}}}, force = "player"}}) do e.destroy() end game.forces.player.recipes["moist-stromatolite-remnant-desiccation"].enabled = {} rcon.print("")"#,
        at["was"] == json!(true)
    ))
    .await?;
    Ok(
        "steam net: 16.7/s made, 1.7 taken, a joint beside its pipes, no spare for thirteen more"
            .into(),
    )
}
