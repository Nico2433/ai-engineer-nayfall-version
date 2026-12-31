//! What a vehicle's clear does to what is ours by the nest: crew/shot's blast rule, counted by the damage done. `CASE=blast`.
use super::*;

/// The engineer at 0,0 on an emptied map; `ring` puts walls of ours round a spot, `lost` says what they have lost.
const STAGE: &str = r#"
local r = storage.engineers[0]
local e = r.entity
local s = e.surface
mod('jobs').cancel(r)
for _, x in pairs(s.find_entities_filtered{}) do if x ~= e and x.valid then x.destroy() end end
e.clear_items_inside() e.teleport({0, 0}) e.health = e.max_health
storage.walls = {}
local function nest(x, y) return s.create_entity{name = 'biter-spawner', position = {x, y}, force = 'enemy'} end
local function ring(x, y)
  for k = 0, 11 do
    local a = k * math.pi / 6
    storage.walls[#storage.walls + 1] = s.create_entity{name = 'stone-wall', position = {x + 5 * math.cos(a), y + 5 * math.sin(a)}, force = e.force}
  end
end
local function tank()
  e.get_inventory(defines.inventory.character_armor)[1].set_stack{name = 'heavy-armor'}
  local v = s.create_entity{name = 'tank', position = {6, 0}, force = e.force}
  v.insert{name = 'solid-fuel', count = 100} v.insert{name = 'explosive-cannon-shell', count = 100}
end
local function spiders(n)
  e.get_inventory(defines.inventory.character_armor)[1].set_stack{name = 'heavy-armor'}
  for i = 1, n do
    local v = s.create_entity{name = 'spidertron', position = {-10, (i - 1) * 32 - 8}, force = e.force}
    v.get_inventory(defines.inventory.spider_ammo).insert{name = 'explosive-rocket', count = 200}
    mod('memory').set_vehicle(r, v, 'S' .. i)
  end
end
"#;

const LOST: &str = "local lost = 0 for _, w in ipairs(storage.walls) do lost = lost + (w.valid and w.max_health - w.health or 350) end \
    rcon.print(helpers.table_to_json({lost = lost, nests = game.surfaces.nauvis.count_entities_filtered{force = 'enemy', type = 'unit-spawner'}, \
    stage = storage.engineers[0].job and storage.engineers[0].job.stage or false}))";

/// (name, what stands there, whether the order is for all the spidertrons, nests left standing, what the refusal or the end names)
const SCENES: [(&str, &str, bool, u64, &str); 5] = [
    (
        "tank, a wall by the nest",
        "tank() nest(90, 0) ring(90, 0)",
        false,
        1,
        "stone-wall",
    ),
    (
        "tank, a wall by another nest",
        "tank() nest(90, 0) nest(90, 20) ring(90, 20)",
        false,
        2,
        "stone-wall",
    ),
    (
        "spidertron, a wall by another nest",
        "spiders(1) nest(90, 0) nest(90, 20) ring(90, 20)",
        true,
        2,
        "stone-wall",
    ),
    (
        "two spidertrons, nothing of ours",
        "spiders(2) nest(90, 0)",
        true,
        0,
        "",
    ),
    // (The wall goes up on the way: it leaves, saying why, instead of holding fire until it stalls.)
    (
        "tank, a wall that goes up on the way",
        "tank() nest(90, 0)",
        false,
        1,
        "stone-wall",
    ),
];

pub(super) async fn own_blast(server: &Server) -> R<()> {
    let mut feed = kitnext::world(server).await?;
    let mut wrong = Vec::new();
    for (name, stands, all, left, says) in SCENES {
        modl(server, &format!("{STAGE}{stands} rcon.print(1)")).await?;
        let late = name.ends_with("on the way");
        server
            .lua(&format!(
                "game.speed = {} rcon.print(1)",
                if late { 0.5 } else { 5.0 }
            ))
            .await?;
        feed.poll().await?;
        feed.events.clear();
        let mut args = json!({"x": 90, "y": 0, "radius": 8});
        if all {
            args["all"] = json!(true);
        }
        let asked = tool(&feed, "clear", args).await;
        let mut told = match &asked {
            Ok(v) => v.to_string(),
            Err(why) => why.to_string(),
        };
        if asked.is_ok() {
            if late {
                server
                    .until("on the way", 60.0, async || {
                        let q: Value = serde_json::from_str(modl(server, LOST).await?.trim())
                            .map_err(|e| e.to_string())?;
                        Ok((q["stage"] == json!("drive")).then_some(()))
                    })
                    .await?;
                modl(server, &format!("local r = storage.engineers[0] local e = r.entity local s = e.surface \
                    for k = 0, 11 do local a = k * math.pi / 6 storage.walls[#storage.walls + 1] = s.create_entity{{name = 'stone-wall', \
                    position = {{90 + 5 * math.cos(a), 5 * math.sin(a)}}, force = e.force}} end game.speed = 5 rcon.print(1)")).await?;
            }
            feed.until(server, name, 120.0, |f| {
                f.count("job_done") + f.count("job_failed") > 0
            })
            .await?;
            told = format!("{told} {:?}", feed.events);
        }
        let q: Value =
            serde_json::from_str(modl(server, LOST).await?.trim()).map_err(|e| e.to_string())?;
        println!("{name}: {q}: {told}");
        if !(q["lost"].as_f64() == Some(0.0) && q["nests"] == json!(left) && told.contains(says)) {
            wrong.push(format!("{name}: {q}"));
        }
    }
    check!(
        "defense/blast",
        wrong.is_empty(),
        "our walls untouched, the nests left as told: {wrong:#?}"
    );
    Ok(())
}
