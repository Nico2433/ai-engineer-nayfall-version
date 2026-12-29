use super::*;

mod chores;
mod gear;
mod vehicles;
mod weapons;
use chores::{c79_audit, c79_hoard, c79_hunt, c79_taken};
use gear::{c79_guns, c79_pickup, c79_refusal, c79_trunk, c79_tune};
use vehicles::{c79_drive, c79_grid, c79_ride, c79_vehicle};
use weapons::{c79_ammo, c79_blast, c79_layout, c79_robots, c79_set};

/// The fixture of the 0.2.79 combat cases: two construction robots (the weak one first by name), a roboport equipment that keeps many
/// robots, a rocket turret with a dead zone (min_range 30, reach 45) that takes two kinds of area ammo - one with a small blast, one that
/// dwarfs any spacing - and a long-range gun turret without a dead zone.
pub(super) fn c79_fixture_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"c79-fixture","version":"0.0.1","title":"combat 0.2.79 fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"data:extend{{type = "ammo-category", name = "c79-rocket"}}
-- Construction robots: aaa is slow and carries one, zzz is fast and carries four (the names are the wrong way round on purpose).
for _, spec in ipairs{{"aaa-slow", 0.01, 1}, {"zzz-fast", 0.12, 4}} do
  local r = table.deepcopy(data.raw["construction-robot"]["construction-robot"])
  r.name = spec[1] .. "-construction-robot"
  r.speed, r.max_payload_size = spec[2], spec[3]
  r.minable = {mining_time = 0.1, result = r.name}
  local it = table.deepcopy(data.raw.item["construction-robot"])
  it.name, it.place_result = r.name, r.name
  data:extend{r, it}
end
-- A roboport that keeps sixty robots.
local port = table.deepcopy(data.raw["roboport-equipment"]["personal-roboport-equipment"])
port.name, port.take_result = "c79-big-roboport-equipment", "c79-big-roboport-equipment"
port.robot_limit, port.construction_radius = 60, 25
local port_item = table.deepcopy(data.raw.item["personal-roboport-equipment"])
port_item.name, port_item.place_as_equipment_result = "c79-big-roboport-equipment", "c79-big-roboport-equipment"
data:extend{port, port_item}
-- Two hand guns of one ammo, the second reaching farther (as a modpack's pistol and submachine gun: 20 and 30).
for _, spec in ipairs{{"c79-short-gun", "pistol", 20}, {"c79-long-gun", "submachine-gun", 30}} do
  local g = table.deepcopy(data.raw.gun[spec[2]])
  g.name, g.attack_parameters.range = spec[1], spec[3]
  data:extend{g}
end
-- A grid generator that burns something (vanilla has none).
local gen = table.deepcopy(data.raw["solar-panel-equipment"]["solar-panel-equipment"])
gen.type, gen.name, gen.take_result, gen.power = "generator-equipment", "c79-burner-generator-equipment", "c79-burner-generator-equipment", "600kW"
gen.burner = {type = "burner", fuel_categories = {"chemical"}, effectivity = 1, fuel_inventory_size = 1}
local gen_item = table.deepcopy(data.raw.item["solar-panel-equipment"])
gen_item.name, gen_item.place_as_equipment_result = gen.name, gen.name
data:extend{gen, gen_item}
-- Rifle rounds that fly straight and spare their own force (as Krastorio2's), and the same without that.
for _, spec in ipairs{{"c79-sparing-magazine", "not-same"}, {"c79-plain-magazine"}} do
  local p = table.deepcopy(data.raw.projectile["shotgun-pellet"])
  p.name, p.force_condition = spec[1] .. "-projectile", spec[2]
  local m = table.deepcopy(data.raw.ammo["firearm-magazine"])
  m.name = spec[1]
  m.ammo_type = {target_type = "direction", action = {type = "direct", action_delivery = {type = "projectile", projectile = p.name,
    starting_speed = 1, max_range = 25}}}
  data:extend{p, m}
end
-- Rocket ammo: a small blast (radius 4) and one with a blast of radius 20 that does five times the damage.
local function rocket(name, radius, factor)
  local proj = table.deepcopy(data.raw.projectile["explosive-rocket"])
  proj.name = name .. "-projectile"
  local function walk(t)
    if type(t) ~= "table" then return end
    if t.type == "area" and t.radius then t.radius = radius end
    if t.type == "damage" and t.damage and t.damage.amount then t.damage.amount = t.damage.amount * factor end
    for _, v in pairs(t) do walk(v) end
  end
  walk(proj)
  local ammo = table.deepcopy(data.raw.ammo["explosive-rocket"])
  ammo.name, ammo.ammo_category = name, "c79-rocket"
  local function retarget(t)
    if type(t) ~= "table" then return end
    if t.projectile == "explosive-rocket" then t.projectile = proj.name end
    if t.category then t.category = "c79-rocket" end
    for _, v in pairs(t) do retarget(v) end
  end
  retarget(ammo.ammo_type)
  data:extend{proj, ammo}
end
rocket("c79-small-blast", 4, 1)
rocket("c79-huge-blast", 20, 5)
local function turret(name, range, min_range, category)
  local t = table.deepcopy(data.raw["ammo-turret"]["gun-turret"])
  t.name = name
  t.minable = {mining_time = 0.5, result = name}
  t.attack_parameters.range, t.attack_parameters.min_range, t.attack_parameters.ammo_category = range, min_range, category
  t.circuit_connector, t.circuit_wire_max_distance = nil, nil
  local item = table.deepcopy(data.raw["item"]["gun-turret"])
  item.name, item.place_result = name, name
  data:extend{t, item}
end
turret("c79-rocket-turret", 45, 30, "c79-rocket")
turret("c79-long-gun-turret", 26, 0, "bullet")
"#;
    (
        "c79-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

async fn tidy(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             s.set_tiles((function() local t={{}} for x=-60,59 do for y=-60,59 do t[#t+1]={{name='grass-1',position={{x,y}}}} end end return t end)()) \
             if e.vehicle then e.vehicle.set_driver(nil) end e.clear_items_inside() e.teleport({{0,0}}) rcon.print(1)"
        ))
        .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.defense.last=nil mod('stopped').let_go(r) rcon.print(1)")
        .await?;
    Ok(())
}

fn sub(case: &'static str) -> bool {
    wanted("c79") || wanted(case)
}

/// 0.2.79: the kit's robots, the blast guard of turrets, the set of turrets, the closed wall and the shapes.
pub(super) async fn c79(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-c79"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    if sub("c79-robots") {
        c79_robots(server).await?;
    }
    if sub("c79-blast") {
        c79_blast(server, &mut feed).await?;
    }
    if sub("c79-set") {
        c79_set(server, &mut feed).await?;
    }
    if sub("c79-layout") {
        c79_layout(server, &mut feed).await?;
    }
    if sub("c79-ammo") {
        c79_ammo(server, &mut feed).await?;
    }
    if sub("c79-grid") {
        c79_grid(server, &mut feed).await?;
    }
    if sub("c79-vehicle") {
        c79_vehicle(server, &mut feed).await?;
    }
    if sub("c79-drive") {
        c79_drive(server, &mut feed).await?;
    }
    if sub("c79-ride") {
        c79_ride(server, &mut feed).await?;
    }
    if sub("c79-hoard") {
        c79_hoard(server).await?;
    }
    if sub("c79-hunt") {
        c79_hunt(server, &mut feed).await?;
    }
    if sub("c79-taken") {
        c79_taken(server, &mut feed).await?;
    }
    if sub("c79-tune") {
        c79_tune(server).await?;
    }
    if sub("c79-trunk") {
        c79_trunk(server, &mut feed).await?;
    }
    if sub("c79-refusal") {
        c79_refusal(server, &mut feed).await?;
    }
    if sub("c79-pickup") {
        c79_pickup(server, &mut feed).await?;
    }
    if sub("c79-guns") {
        c79_guns(server, &mut feed).await?;
    }
    if sub("c79-audit") {
        c79_audit(server, &mut feed).await?;
    }
    if sub("c79-line") {
        fire_line(server).await?;
    }
    Ok(())
}
