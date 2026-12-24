use super::*;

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
        .mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.defense.last=nil rcon.print(1)")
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

/// Item 1: the kit fetches the best construction robot by what it does (not the first by name), as many as the roboports keep, and the
/// roboport that keeps most; repair packs come with them.
async fn c79_robots(server: &Server) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] \
             e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             local c=s.create_entity{{name='steel-chest',position={{20.5,0.5}},force='player'}} \
             for _,i in ipairs({{{{'aaa-slow-construction-robot',50}},{{'zzz-fast-construction-robot',50}},{{'personal-roboport-equipment',1}},{{'c79-big-roboport-equipment',1}}, \
             {{'solar-panel-equipment',6}},{{'battery-equipment',2}},{{'repair-pack',30}},{{'submachine-gun',1}},{{'firearm-magazine',100}}}}) do c.insert{{name=i[1],count=i[2]}} end \
             mod('memory').designate(r, c, 'kit') rcon.print(1)"
        ))
        .await?;
    let plan = modj(
        server,
        "local r=storage.engineers[0] local w=mod('kit').fetch_plan(r) local o={} for _,x in ipairs(w) do o[x.item]=(o[x.item] or 0)+x.count end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    println!("c79 robots, the fetch: {plan}");
    check!(
        "defense/c79-robots",
        plan["zzz-fast-construction-robot"].as_i64().unwrap_or(0) >= 40,
        "the robot that does most, as many as the roboport keeps: {plan}"
    );
    check!(
        "defense/c79-robots",
        plan.get("aaa-slow-construction-robot").is_none(),
        "not the first robot by name: {plan}"
    );
    check!(
        "defense/c79-robots",
        plan.get("c79-big-roboport-equipment").is_some()
            && plan.get("personal-roboport-equipment").is_none(),
        "the roboport that keeps the most robots: {plan}"
    );
    check!(
        "defense/c79-robots",
        plan["repair-pack"].as_i64().unwrap_or(0) >= 3,
        "repair packs come with the robots: {plan}"
    );
    // Holding the weak robots doesn't make them the kit's choice either.
    server
        .mod_lua(&format!(
            "local e={E} e.insert{{name='aaa-slow-construction-robot',count=5}} rcon.print(1)"
        ))
        .await?;
    let kit = modl(
        server,
        "local r=storage.engineers[0] local k=mod('kit').summary(r) local t={} for _,x in ipairs(k.missing or {}) do t[#t+1]=x end rcon.print(table.concat(t,';'))",
    )
    .await?;
    println!("c79 robots, missing: {kit}");
    check!(
        "defense/c79-robots",
        !kit.contains("aaa-slow-construction-robot"),
        "what is held doesn't beat what is better: {kit}"
    );
    Ok(())
}

/// Item 2: area ammo whose blast doesn't fit where the turret stands is never chosen, kept, or loaded: a standing rocket turret with the
/// huge ammo loaded gets it taken out and the small one put in.
async fn c79_blast(server: &Server, _feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    let room = modl(
        server,
        "local A=mod('arms') local p=prototypes.entity['c79-rocket-turret'] \
         local own=A.blast_room(p) local near=A.blast_room(p,{x=0,y=0},{{x=10,y=0,r=0.7}}) local band=A.blast_room(p,{x=0,y=0},{{x=40,y=0,r=0.7}}) \
         local plain=A.blast_room(prototypes.entity['gun-turret']) \
         rcon.print(string.format('%.1f %.1f %.1f %.1f %.1f %.1f', own, near, band, plain, mod('threat').blast('c79-small-blast'), mod('threat').blast('c79-huge-blast')))",
    )
    .await?;
    println!("c79 blast room: {room}");
    let v: Vec<f64> = room
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    check!(
        "defense/c79-blast",
        v.len() == 6
            && v[0] > 28.0
            && (v[1] - 19.3).abs() < 0.1
            && v[2] == 0.0
            && v[3] < 1.0
            && v[4] >= 3.0
            && v[5] >= 20.0,
        "the room is the dead zone's edge, less a neighbour inside it, nothing with one in the firing band, little for a plain turret: {room}"
    );
    // The choice: both held, the huge one does five times the damage and wins while its blast (and the margin) fits, never where it doesn't.
    let pick = modl(
        server,
        "local A=mod('arms') local T=mod('threat') local p=prototypes.entity['c79-rocket-turret'] local e=storage.engineers[0].entity \
         local bs,bh=T.blast('c79-small-blast')+A.BLAST_MARGIN,T.blast('c79-huge-blast')+A.BLAST_MARGIN \
         local function pick(room) return tostring((A.pick{cats=A.categories(p.attack_parameters),holder={get_item_count=function() return 100 end},force=e.force,ap=p.attack_parameters,enemies={},turret=p.name,room=room})) end \
         rcon.print(pick(bs-0.1)..' '..pick(bs)..' '..pick(bh-0.1)..' '..pick(bh))",
    )
    .await?;
    println!("c79 blast pick: {pick}");
    let picks: Vec<&str> = pick.split_whitespace().collect();
    check!(
        "defense/c79-blast",
        picks
            == [
                "nil",
                "c79-small-blast",
                "c79-small-blast",
                "c79-huge-blast"
            ],
        "no ammo fits below the small blast and the margin, only the small one below the huge one's, the huge one (five times the damage) once it fits: {pick}"
    );
    // A standing rocket turret, 14 tiles from another one and a wall: loaded with the huge ammo, the upkeep takes it out and loads the small.
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() \
             local t=s.create_entity{{name='c79-rocket-turret',position={{0,20}},force='player'}} local n=s.create_entity{{name='c79-rocket-turret',position={{14,20}},force='player'}} \
             t.insert{{name='c79-huge-blast',count=12}} n.insert{{name='c79-small-blast',count=12}} r.built=r.built or {{}} r.built[t.unit_number]=t r.built[n.unit_number]=n \
             e.insert{{name='c79-small-blast',count=100}} e.insert{{name='c79-huge-blast',count=100}} r.defense=r.defense or {{}} r.defense.next_upkeep=0 storage.c79_t=t rcon.print(1)"
        ))
        .await?;
    server
        .until("the huge ammo out of the turret", 60.0, async || {
            let loaded = server
                .mod_lua("local t=storage.c79_t local i=t.get_inventory(defines.inventory.turret_ammo) rcon.print(i[1].valid_for_read and i[1].name or '-')")
                .await?;
            Ok((loaded.trim() == "c79-small-blast").then_some(()))
        })
        .await?;
    Ok(())
}

/// Items 3 and 4: the turrets of a fortification cover [0, the longest reach]: a gun turret in front, the rocket turret (a dead zone of 30)
/// behind it, loaded with the small blast; the artillery's real ranges decide whether the long reach is needed.
async fn c79_set(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='gun-turret',count=3}} e.insert{{name='c79-rocket-turret',count=3}} \
             e.insert{{name='firearm-magazine',count=200}} e.insert{{name='c79-small-blast',count=100}} e.insert{{name='c79-huge-blast',count=100}} \
             e.insert{{name='submachine-gun'}} rcon.print(1)"
        ))
        .await?;
    let set = modj(
        server,
        "local r=storage.engineers[0] local e=r.entity local A=mod('arms') local set,_,gap=A.turret_set(e.force,function(n) return e.get_item_count(n) end,e,{x=0,y=0},{enemies={}}) \
         local o={} for _,x in ipairs(set) do o[#o+1]={item=x.item,role=x.role,min=x.min,range=x.range} end rcon.print(helpers.table_to_json({set=o,gap=gap or false}))",
    )
    .await?;
    println!("c79 set: {set}");
    let roles: Vec<String> = set["set"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| {
            format!(
                "{}={}",
                x["item"].as_str().unwrap_or(""),
                x["role"].as_str().unwrap_or("")
            )
        })
        .collect();
    check!(
        "defense/c79-set",
        roles.len() == 2
            && roles.iter().any(|r| r.ends_with("=inner"))
            && roles.iter().any(|r| r == "c79-rocket-turret=outer"),
        "an inner turret with no dead zone and the rocket turret as the outer one: {roles:?}"
    );
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 12, "turrets": 6, "walls": false, "layout": "ring"}),
    )
    .await?;
    println!("c79 fortify: {}", fort["coverage"]);
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let placed = modj(
        server,
        "local o={} for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do o[#o+1]={n=t.name,d=math.sqrt(t.position.x^2+t.position.y^2),ammo=t.get_inventory(defines.inventory.turret_ammo)[1].valid_for_read and t.get_inventory(defines.inventory.turret_ammo)[1].name or '-'} end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let list = placed.as_array().cloned().unwrap_or_default();
    println!("c79 placed: {placed}");
    let rockets: Vec<&Value> = list
        .iter()
        .filter(|t| t["n"] == "c79-rocket-turret")
        .collect();
    let guns: Vec<&Value> = list
        .iter()
        .filter(|t| t["n"] != "c79-rocket-turret")
        .collect();
    check!(
        "defense/c79-set",
        !rockets.is_empty() && !guns.is_empty(),
        "both roles stand: {placed}"
    );
    check!(
        "defense/c79-set",
        rockets
            .iter()
            .all(|t| t["d"].as_f64().unwrap_or(99.0) < 10.0)
            && guns
                .iter()
                .all(|t| (t["d"].as_f64().unwrap_or(0.0) - 12.0).abs() <= 1.6),
        "the ones with a dead zone behind (inside the ring), the others on it: {placed}"
    );
    check!(
        "defense/c79-set",
        rockets.iter().all(|t| t["ammo"] == "c79-small-blast"),
        "the rocket turrets load the ammo whose blast fits, never the huge one: {placed}"
    );
    // The artillery's automatic range covers the outer band: no long turret is added. In manual mode it doesn't, whatever its manual range.
    for (mode, expect_rocket) in [("auto", false), ("manual", true)] {
        tidy(server).await?;
        server
            .lua(&format!(
                "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.insert{{name='gun-turret',count=3}} e.insert{{name='c79-rocket-turret',count=3}} \
                 e.insert{{name='firearm-magazine',count=200}} e.insert{{name='c79-small-blast',count=100}} e.insert{{name='submachine-gun'}} \
                 local a=s.create_entity{{name='artillery-turret',position={{0,-95}},force='player'}} a.insert{{name='artillery-shell',count=5}} a.artillery_auto_targeting={} rcon.print(1)",
                mode == "auto"
            ))
            .await?;
        let done = feed.count("job_done");
        let fort = tool(
            feed,
            "fortify",
            json!({"x": 0, "y": 0, "radius": 12, "turrets": 4, "walls": false, "layout": "ring"}),
        )
        .await?;
        println!(
            "c79 fortify with {mode} artillery: {} {}",
            fort["coverage"], fort["artillery"]
        );
        feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
            .await?;
        let n = num(
            server,
            "rcon.print(game.surfaces[1].count_entities_filtered{name='c79-rocket-turret',force='player'})",
        )
        .await?;
        check!(
            "defense/c79-set",
            (n > 0.0) == expect_rocket,
            "with the artillery in {mode} mode the long-range turret is {}: {n} stand ({})",
            if expect_rocket { "added" } else { "left out" },
            fort["artillery"]
        );
        let a = &fort["artillery"][0];
        check!(
            "defense/c79-set",
            a["auto_range"].as_i64().unwrap_or(0) > 0
                && a["manual_range"].as_i64().unwrap_or(0) >= a["auto_range"].as_i64().unwrap_or(0)
                && a["mode"] == mode,
            "the result gives the artillery's own ranges and its mode: {}",
            fort["artillery"]
        );
    }
    Ok(())
}

/// Items 5 and 6: the wall closes all the way round (a gap only for a gate that can't be had), and the shape follows the ground and
/// the asked layout: a square on its perimeter, a line across the threat's way, a line chosen by itself when water closes the back.
async fn c79_layout(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    // 1. A ring with plenty of walls: every direction has a wall, none of the tiles stands inside the turrets' ring.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='gun-turret',count=4}} e.insert{{name='firearm-magazine',count=200}} e.insert{{name='stone-wall',count=200}} e.insert{{name='submachine-gun'}} rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 4, "walls": true}),
    )
    .await?;
    println!("c79 ring: {} {}", fort["layout"], fort["walls"]);
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let geo = modj(
        server,
        "local o={} for _,w in ipairs(game.surfaces[1].find_entities_filtered{type='wall',force='player'}) do o[#o+1]={x=w.position.x,y=w.position.y} end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let walls = geo.as_array().cloned().unwrap_or_default();
    let mut gaps = 0;
    for deg in 0..72 {
        let a = (deg as f64) * 5.0f64.to_radians();
        let has = walls.iter().any(|w| {
            let (x, y) = (
                w["x"].as_f64().unwrap_or(0.0),
                w["y"].as_f64().unwrap_or(0.0),
            );
            let wa = y.atan2(x);
            let diff = ((wa - a + std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI))
                - std::f64::consts::PI;
            diff.abs() < 4.0f64.to_radians()
        });
        if !has {
            gaps += 1;
        }
    }
    println!(
        "c79 ring walls: {} tiles, {gaps} of 72 directions without a wall",
        walls.len()
    );
    check!(
        "defense/c79-wall",
        walls.len() >= 60 && gaps <= 2,
        "the wall closes all the way round (only the gate's tile may be open): {} walls, {gaps} directions open",
        walls.len()
    );
    check!(
        "defense/c79-wall",
        fort["walls"]["closes"] == "all the way round" && fort["layout"]["shape"] == "ring",
        "the result says it: {} {}",
        fort["walls"],
        fort["layout"]
    );

    // 2. A square: the turrets on the perimeter of half-side 10, the walls on the one 3 tiles out.
    tidy(server).await?;
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='gun-turret',count=4}} e.insert{{name='firearm-magazine',count=200}} e.insert{{name='stone-wall',count=200}} e.insert{{name='submachine-gun'}} rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 10, "turrets": 4, "walls": true, "layout": "square"}),
    )
    .await?;
    println!("c79 square: {}", fort["layout"]);
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let sq = modj(
        server,
        "local o={t={},w={}} for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do o.t[#o.t+1]=math.max(math.abs(t.position.x),math.abs(t.position.y)) end \
         for _,w in ipairs(game.surfaces[1].find_entities_filtered{type='wall',force='player'}) do o.w[#o.w+1]=math.max(math.abs(w.position.x),math.abs(w.position.y)) end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let ok_t = sq["t"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|d| (d.as_f64().unwrap_or(0.0) - 10.0).abs() <= 1.6);
    let ok_w = sq["w"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|d| (d.as_f64().unwrap_or(0.0) - 13.0).abs() <= 1.0);
    check!(
        "defense/c79-layout",
        ok_t && ok_w
            && fort["layout"]["shape"] == "square"
            && sq["w"].as_array().map_or(0, |a| a.len()) >= 50,
        "a square: turrets on its perimeter, walls 3 tiles outside: {sq}"
    );

    // 3. Water on the back of a known threat: the shape is chosen by itself, a line across the way.
    tidy(server).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() local t={{}} for x=-40,-6 do for y=-40,40 do t[#t+1]={{name='water',position={{x,y}}}} end end s.set_tiles(t) \
             e.insert{{name='gun-turret',count=4}} e.insert{{name='firearm-magazine',count=200}} e.insert{{name='stone-wall',count=100}} e.insert{{name='submachine-gun'}} rcon.print(1)"
        ))
        .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.defense.last={position={x=60,y=0},tick=game.tick,what='medium-biter'} rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 4, "walls": true}),
    )
    .await?;
    println!("c79 line: {} {}", fort["layout"], fort["turrets"]["spots"]);
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let ys = modj(
        server,
        "local o={} for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do o[#o+1]={x=t.position.x,y=t.position.y} end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let pts = ys.as_array().cloned().unwrap_or_default();
    let xs: Vec<f64> = pts.iter().filter_map(|p| p["x"].as_f64()).collect();
    let spread_y = pts
        .iter()
        .filter_map(|p| p["y"].as_f64())
        .fold((99.0f64, -99.0f64), |a, y| (a.0.min(y), a.1.max(y)));
    check!(
        "defense/c79-layout",
        fort["layout"]["shape"] == "line"
            && xs.iter().all(|x| (x - 8.0).abs() <= 1.6)
            && spread_y.1 - spread_y.0 >= 8.0,
        "water behind, the threat east: a line across (x = 8, spread over y): {} {ys}",
        fort["layout"]
    );
    Ok(())
}

/// Item 7: a fortify takes the turrets' ammo from the kit chest when the pack has none, loads each for the wave that attacked (not the
/// floor), and a fight tops up the engineer's guns and the turrets within its reach from the pack.
async fn c79_ammo(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.insert{{name='gun-turret',count=4}} e.insert{{name='submachine-gun'}} \
             local c=s.create_entity{{name='steel-chest',position={{30.5,0.5}},force='player'}} c.insert{{name='firearm-magazine',count=400}} mod('memory').designate(r, c, 'kit') \
             r.defense=r.defense or {{}} r.defense.last={{position={{x=40,y=0}},tick=game.tick,what='medium-biter',attackers=80}} rcon.print(1)"
        ))
        .await?;
    // Four behemoths stand near; 80 attackers came in the attack that sent it here.
    server
        .lua("local s=game.surfaces[1] for i=1,4 do local b=s.create_entity{name='behemoth-biter',position={30+i,6},force='enemy'} b.disabled_by_script=true end rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 4, "walls": false}),
    )
    .await?;
    println!("c79 ammo: {}", fort["turrets"]);
    check!(
        "defense/c79-ammo",
        fort["turrets"]["ammo_each"].as_i64().unwrap_or(0) > 10,
        "loaded for the wave that attacked (80 attackers of the kind near), not the floor of 10: {}",
        fort["turrets"]
    );
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let loaded = modj(
        server,
        "local o={} for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do o[#o+1]=t.get_inventory(defines.inventory.turret_ammo).get_item_count() end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let list: Vec<i64> = loaded
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_i64())
        .collect();
    println!("c79 ammo, loaded: {list:?}");
    check!(
        "defense/c79-ammo",
        list.len() == 4 && list.iter().all(|n| *n > 10),
        "the ammo came from the kit chest: every turret loaded well past the floor: {list:?}"
    );

    // The engineer's guns and the turrets in its reach, topped up from the pack in a fight.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.insert{{name='submachine-gun'}} \
             e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=3}} e.insert{{name='firearm-magazine',count=300}} \
             local b=s.create_entity{{name='medium-biter',position={{20,0}},force='enemy'}} b.disabled_by_script=true \
             local t=s.create_entity{{name='gun-turret',position={{4,3}},force='player'}} t.insert{{name='firearm-magazine',count=1}} r.built=r.built or {{}} r.built[t.unit_number]=t storage.c79_t=t rcon.print(1)"
        ))
        .await?;
    let n: f64 = modl(
        server,
        &format!("mod('defense').tick() rcon.print({E}.get_inventory(defines.inventory.character_ammo)[1].count)"),
    )
    .await?
    .trim()
    .parse()
    .unwrap_or(0.0);
    check!(
        "defense/c79-ammo",
        n >= 30.0,
        "enemies near: the gun's slot is topped up from the pack (3 -> {n})"
    );
    let topped = modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local t=storage.c79_t local H=mod('defense').h local ai=t.get_inventory(defines.inventory.turret_ammo) ai.clear() ai.insert{name='firearm-magazine',count=1} \
         local given=H.fight_topup(e,{{t=t,n=1,fill=25}}) local nm,hv=H.reload_ammo(e,t,1) rcon.print(given..' '..t.get_inventory(defines.inventory.turret_ammo).get_item_count()..' dbg '..tostring(nm)..' '..tostring(hv)..' reach='..e.reach_distance..' d='..math.floor(((e.position.x-t.position.x)^2+(e.position.y-t.position.y)^2)^0.5)..' hostile='..#mod('defense').hostile_near(t,35))",
    )
    .await?;
    println!("c79 ammo, turret in reach: {topped}");
    check!(
        "defense/c79-ammo",
        topped.trim().starts_with("1 ")
            && topped
                .trim()
                .split(' ')
                .nth(1)
                .and_then(|x| x.parse::<i64>().ok())
                .unwrap_or(0)
                >= 20,
        "a turret in reach, nearly dry in a fight, is loaded from the pack at once: {topped}"
    );
    Ok(())
}

/// Items 8 and 9: a fitted roboport stays in the grid whether or not robots are in the pack (they may all be in it), and the arm gives back
/// what the loadout doesn't keep - the weaker magazines of a kind the guns and turrets fire too, not only what was fetched.
async fn c79_grid(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local r=storage.engineers[0] e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             local g=e.get_inventory(defines.inventory.character_armor)[1].grid g.put{{name='personal-roboport-equipment'}} g.put{{name='solar-panel-equipment'}} g.put{{name='solar-panel-equipment'}} g.put{{name='battery-equipment'}} \
             rcon.print(1)"
        ))
        .await?;
    let kept = modl(
        server,
        &format!("local e={E} local g=e.get_inventory(defines.inventory.character_armor)[1].grid local H=mod('defense').h H.grid_fill(g, e.get_main_inventory()) local n=0 for _,q in ipairs(g.equipment) do if q.type=='roboport-equipment' then n=n+1 end end rcon.print(n)"),
    )
    .await?;
    println!("c79 grid: roboports after a re-plan with no robots in the pack: {kept}");
    check_eq!(
        "defense/c79-grid",
        kept.trim(),
        "1",
        "a fitted roboport is never taken out because the pack holds no robots: {kept}"
    );

    // The pack goes into a chest, fuel and all (`insert all`): what is worn stays through the standing pass, the burner generator
    // and the roboport it powers too.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.get_inventory(defines.inventory.character_armor).clear() e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             local g=e.get_inventory(defines.inventory.character_armor)[1].grid g.put{{name='c79-burner-generator-equipment'}} g.put{{name='personal-roboport-equipment'}} g.put{{name='battery-equipment'}} \
             e.insert{{name='coal',count=30}} e.insert{{name='iron-plate',count=10}} s.create_entity{{name='steel-chest',position={{2.5,0.5}},force='player'}} rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    tool(feed, "insert", json!({"x": 2.5, "y": 0.5, "all": true})).await?;
    feed.until(server, "the pack put away", 60.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let held = format!(
        "local e={E} local o={{}} for _,q in ipairs(e.get_inventory(defines.inventory.character_armor)[1].grid.equipment) do o[#o+1]=q.name..(q.burner and (q.burner.inventory.is_empty() and ' dry' or ' fuelled') or '') end table.sort(o) rcon.print(table.concat(o,','))"
    );
    let pass = async || -> R<String> {
        server
            .mod_lua("local d=storage.engineers[0].defense d.kit_idle=nil d.kit_run=nil d.kit_next=0 rcon.print(1)")
            .await?;
        set_kit(server, true).await?;
        server
            .until("a pass of the standing kit", 60.0, async || {
                Ok((modl(
                    server,
                    "rcon.print(tostring(storage.engineers[0].defense.kit_idle ~= nil))",
                )
                .await?
                .trim()
                    == "true")
                    .then_some(()))
            })
            .await?;
        set_kit(server, false).await?;
        Ok(modl(server, &held).await?.trim().to_string())
    };
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    let kept = pass().await?;
    println!("c79 grid: after insert all and a pass: {kept}");
    check_eq!(
        "defense/c79-grid",
        kept,
        "battery-equipment,c79-burner-generator-equipment fuelled,personal-roboport-equipment",
        "nothing worn comes off, the pack having no fuel"
    );
    // Burnt out, too: it is still worn.
    server.lua(&format!("local e={E} for _,q in ipairs(e.get_inventory(defines.inventory.character_armor)[1].grid.equipment) do if q.burner then q.burner.inventory.clear() end end rcon.print(1)")).await?;
    let dry = pass().await?;
    println!("c79 grid: burnt out: {dry}");
    check_eq!(
        "defense/c79-grid",
        dry,
        "battery-equipment,c79-burner-generator-equipment dry,personal-roboport-equipment",
        "nothing worn comes off for want of fuel"
    );
    server
        .lua(&format!(
            "local e={E} e.insert{{name='coal',count=30}} rcon.print(1)"
        ))
        .await?;
    let fuelled = pass().await?;
    println!("c79 grid: with fuel in the pack: {fuelled}");
    check!(
        "defense/c79-grid",
        fuelled.contains("c79-burner-generator-equipment fuelled")
            && fuelled.contains("personal-roboport-equipment"),
        "it is refuelled: {fuelled}"
    );
    // A better piece held still replaces a worse one, with no room for both.
    server
        .mod_lua(&format!(
            "local e={E} e.get_main_inventory().clear() local g=e.get_inventory(defines.inventory.character_armor)[1].grid g.clear() \
             for i=1,24 do g.put{{name='solar-panel-equipment'}} end g.put{{name='battery-equipment'}} \
             e.insert{{name='battery-mk2-equipment'}} mod('defense').h.grid_fill(g, e.get_main_inventory()) rcon.print(1)"
        ))
        .await?;
    let better = modl(server, &held).await?;
    println!("c79 grid: a better battery held: {better}");
    check!(
        "defense/c79-grid",
        better.contains("battery-mk2-equipment")
            && !better.split(',').any(|n| n == "battery-equipment"),
        "the better piece replaces the worse one: {better}"
    );

    // No generator: the reason says that, and the roboports stay in the pack, as many as the free cells take (25: six of 2x2).
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} e.get_inventory(defines.inventory.character_armor).clear() e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             e.insert{{name='personal-roboport-equipment',count=8}} e.insert{{name='construction-robot',count=10}} rcon.print(1)"
        ))
        .await?;
    let report = tool(feed, "defense", json!({"action": "arm"})).await?;
    let spare = modl(
        server,
        "local o={} for _,x in ipairs(mod('kit').surplus(storage.engineers[0])) do if x.item=='personal-roboport-equipment' then o[#o+1]=x.count end end rcon.print(table.concat(o,','))",
    )
    .await?;
    let why = report["grids"].to_string();
    println!("c79 no generator: spare {spare} / {why}");
    check!(
        "defense/c79-grid",
        why.contains("no working generator")
            && why.contains("craft solar-panel-equipment")
            && spare.trim() == "2",
        "the reason names the generator and what the grid can take stays: spare {spare} {why}"
    );

    // Old magazines go back to the kit chest.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='piercing-rounds-magazine',count=40}} \
             e.insert{{name='gun-turret',count=2}} e.insert{{name='firearm-magazine',count=30}} e.insert{{name='piercing-rounds-magazine',count=60}} e.insert{{name='iron-plate',count=50}} \
             local c=s.create_entity{{name='steel-chest',position={{30.5,0.5}},force='player'}} mod('memory').designate(r, c, 'kit') storage.c79_chest=c rcon.print(1)"
        ))
        .await?;
    let surplus = modl(
        server,
        "local r=storage.engineers[0] local o={} local ok,res=pcall(function() return mod('kit').surplus(r) end) if not ok then rcon.print('ERROR '..tostring(res)) return end for _,x in ipairs(res) do o[#o+1]=x.item end table.sort(o) rcon.print(table.concat(o,','))",
    )
    .await?;
    println!("c79 put back: {surplus}");
    check!(
        "defense/c79-grid",
        surplus.contains("firearm-magazine")
            && !surplus.contains("piercing-rounds-magazine")
            && !surplus.contains("iron-plate")
            && !surplus.contains("gun-turret"),
        "the weaker magazines go back, the ones the guns and turrets use and the materials stay: {surplus}"
    );
    let done = feed.count("job_done");
    let started = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!(
        "c79 arm: {}",
        started.to_string().chars().take(300).collect::<String>()
    );
    feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
        .await?;
    let back: f64 = server
        .mod_lua("rcon.print(storage.c79_chest.valid and storage.c79_chest.get_item_count('firearm-magazine') or -1)")
        .await?
        .trim()
        .parse()
        .unwrap_or(f64::NAN);
    check!(
        "defense/c79-grid",
        back >= 30.0,
        "the old magazines went to the kit chest after arming: {back}"
    );
    Ok(())
}

/// Item 10: arm fits the grid of a spidertron of ours (beside the chests or 30 tiles away) by the grid planner, never taking out what was
/// fitted; an `insert` of equipment into it goes into the grid, not the trunk, and says why when it doesn't fit; a spidertron that is
/// only an item in the pack is no vehicle to equip.
async fn c79_vehicle(server: &Server, feed: &mut Feed) -> R<()> {
    // Three cars parked beside it, none of them its own: `arm` leaves them their empty slots and keeps the pack's ammo and fuel for
    // them, in one line; the one it drives gets served.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] r.memory=nil e.clear_items_inside() e.teleport({{0,0}}) storage.c79_cars={{}} \
             for i=1,3 do storage.c79_cars[i]=s.create_entity{{name='car',position={{i*3-6,4}},force='player'}} end \
             e.insert{{name='coal',count=30}} e.insert{{name='firearm-magazine',count=60}} rcon.print(1)"
        ))
        .await?;
    let loaded = "local o={} for i,c in ipairs(storage.c79_cars) do o[i]=(c.get_fuel_inventory().get_item_count()>0 and 'f' or '-')..(c.get_inventory(defines.inventory.car_ammo).get_item_count()>0 and 'a' or '-') end rcon.print(table.concat(o,' '))";
    let parked = tool(feed, "defense", json!({"action": "arm"})).await?;
    let cars = modl(server, loaded).await?;
    println!("c79 parked: {cars} / {}", parked["other_vehicles"]);
    check!(
        "defense/c79-vehicle",
        cars.trim() == "-- -- --"
            && parked["other_vehicles"]
                .as_str()
                .is_some_and(|t| t.starts_with("3 more"))
            && parked["vehicles"].is_null()
            && parked["grids"].to_string().matches("car at").count() == 0,
        "three parked cars are left alone, one line: {cars} {parked}"
    );
    // Named, on an arm that fetches from a chest first: the equip step serves the one named.
    server
        .mod_lua("local r=storage.engineers[0] local c=game.surfaces[1].create_entity{name='steel-chest',position={-6.5,0.5},force='player'} c.insert{name='submachine-gun'} mod('memory').designate(r, c, 'kit') storage.c79_chest=c rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let started = tool(feed, "defense", json!({"action": "arm", "vehicle": "car"})).await?;
    feed.until(server, "the arm for the named car", 120.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let cars = modl(server, loaded).await?;
    println!("c79 named: {} / {}", cars.trim(), started["started"]);
    check!(
        "defense/c79-vehicle",
        started["started"].is_string()
            && cars.split_whitespace().filter(|c| *c != "--").count() == 1,
        "the named car is served after the trip to the chest: {cars} {started}"
    );
    server
        .mod_lua(&format!("local e={E} storage.c79_chest.destroy() e.teleport({{0,0}}) for _,c in ipairs(storage.c79_cars) do c.clear_items_inside() end e.clear_items_inside() e.insert{{name='coal',count=30}} e.insert{{name='firearm-magazine',count=60}} storage.engineers[0].memory=nil rcon.print(1)"))
        .await?;
    server
        .mod_lua(&format!(
            "local e={E} storage.c79_cars[2].set_driver(e) rcon.print(1)"
        ))
        .await?;
    let seated = tool(feed, "defense", json!({"action": "arm"})).await?;
    let cars = modl(server, loaded).await?;
    println!("c79 seated: {cars} / {}", seated["other_vehicles"]);
    check!(
        "defense/c79-vehicle",
        cars.trim() == "-- fa --"
            && seated["other_vehicles"]
                .as_str()
                .is_some_and(|t| t.starts_with("2 more")),
        "the one it drives gets served: {cars} {seated}"
    );
    server
        .mod_lua(&format!("local e={E} storage.c79_cars[2].set_driver(nil) storage.engineers[0].memory=nil rcon.print(1)"))
        .await?;
    // 1 and 2: the spidertron near the chest and 30 tiles from it.
    for (label, at) in [
        ("beside the chests", 6.0),
        ("30 tiles from the chests", -30.0),
    ] {
        tidy(server).await?;
        server
            .mod_lua(&format!(
                "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) \
                 e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
                 local c=s.create_entity{{name='steel-chest',position={{14.5,0.5}},force='player'}} \
                 for _,i in ipairs({{{{'energy-shield-equipment',6}},{{'solar-panel-equipment',10}},{{'battery-equipment',4}},{{'submachine-gun',1}},{{'firearm-magazine',100}}}}) do c.insert{{name=i[1],count=i[2]}} end \
                 mod('memory').designate(r, c, 'kit') \
                 local v=s.create_entity{{name='spidertron',position={{{at},8}},force='player'}} v.grid.put{{name='battery-equipment'}} storage.c79_v=v rcon.print(1)"
            ))
            .await?;
        let done = feed.count("job_done");
        let started = tool(feed, "defense", json!({"action": "arm"})).await?;
        println!("c79 vehicle {label}: {}", started["vehicle"]);
        check!(
            "defense/c79-vehicle",
            started["vehicle"]
                .as_str()
                .is_some_and(|t| t.contains("spidertron")),
            "arm names the spidertron it equips ({label}): {started}"
        );
        feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
            .await?;
        let grid = modj(
            server,
            "local v=storage.c79_v local o={} for _,q in ipairs(v.grid.equipment) do o[q.name]=(o[q.name] or 0)+1 end rcon.print(helpers.table_to_json({grid=o,trunk=v.get_inventory(defines.inventory.spider_trunk).get_item_count('energy-shield-equipment')}))",
        )
        .await?;
        println!("c79 vehicle {label}, its grid: {grid}");
        check!(
            "defense/c79-vehicle",
            grid["grid"]["energy-shield-equipment"]
                .as_i64()
                .unwrap_or(0)
                >= 1
                && grid["grid"]["battery-equipment"].as_i64().unwrap_or(0) >= 1
                && grid["trunk"].as_i64().unwrap_or(0) == 0,
            "the spidertron's grid took shields ({label}), what it had (a battery) stays, nothing in the trunk: {grid}"
        );
    }
    // 3 and 4: insert of a shield into the spidertron: into the grid; a grid with no room says why and keeps the item in the pack.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='energy-shield-equipment',count=3}} \
             local v=s.create_entity{{name='spidertron',position={{4,4}},force='player'}} storage.c79_v=v rcon.print(1)"
        ))
        .await?;
    let res = tool(
        feed,
        "insert",
        json!({"item": "energy-shield-equipment", "count": 2, "x": 4.0, "y": 4.0}),
    )
    .await?;
    println!("c79 vehicle insert: {res}");
    let putting = |f: &Feed, kind: &str| {
        f.of(kind).iter().any(|e| {
            e["data"]["job"]
                .as_str()
                .is_some_and(|j| j.contains("putting energy-shield-equipment"))
        })
    };
    feed.until(server, "the insert", 120.0, |f| {
        putting(f, "job_done") || putting(f, "job_failed")
    })
    .await?;
    println!(
        "c79 vehicle insert, failed: {:?}",
        feed.of("job_failed")
            .iter()
            .rev()
            .find(|e| e["data"]["job"]
                .as_str()
                .is_some_and(|j| j.contains("putting")))
            .map(|e| e["data"].to_string())
    );
    println!(
        "c79 vehicle insert, done: {:?}",
        feed.of("job_done")
            .iter()
            .rev()
            .find(|e| e["data"]["job"]
                .as_str()
                .is_some_and(|j| j.contains("putting")))
            .map(|e| e["data"].to_string())
    );
    let after = modj(
        server,
        "local v=storage.c79_v local n=0 for _,q in ipairs(v.grid.equipment) do if q.name=='energy-shield-equipment' then n=n+1 end end rcon.print(helpers.table_to_json({grid=n,trunk=v.get_inventory(defines.inventory.spider_trunk).get_item_count('energy-shield-equipment')}))",
    )
    .await?;
    check!(
        "defense/c79-vehicle",
        after["grid"].as_i64().unwrap_or(0) == 2 && after["trunk"].as_i64().unwrap_or(0) == 0,
        "an inserted shield goes into the grid, two of the three asked, none in the trunk: {after}"
    );
    server
        .mod_lua("local v=storage.c79_v local g=v.grid for i=1,400 do if not g.put{name='battery-equipment'} then break end end rcon.print(1)")
        .await?;
    let failed = feed.count("job_failed");
    let _ = tool(
        feed,
        "insert",
        json!({"item": "energy-shield-equipment", "count": 1, "x": 4.0, "y": 4.0}),
    )
    .await?;
    feed.until(server, "the refused insert", 120.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"]["reason"].to_string())
        .unwrap_or_default();
    println!("c79 vehicle full grid: {why}");
    let kept = num_mod(server, "rcon.print(game.surfaces[1].find_entities_filtered{type='character'}[1].get_item_count('energy-shield-equipment'))").await?;
    check!(
        "defense/c79-vehicle",
        why.contains("no room") && why.contains("stays in my pack") && kept == 1.0,
        "a full grid says so and keeps the shield in the pack, not the trunk: {why} (pack {kept})"
    );
    // 5: a spidertron that is only an item in the pack is no vehicle to equip.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='spidertron'}} e.insert{{name='energy-shield-equipment',count=2}} \
             e.insert{{name='submachine-gun'}} rcon.print(1)"
        ))
        .await?;
    let armed = tool(feed, "defense", json!({"action": "arm"})).await?;
    check!(
        "defense/c79-vehicle",
        armed["vehicle"].is_null(),
        "a spidertron that isn't placed is no vehicle: {armed}"
    );
    Ok(())
}

/// A number the mod's own Lua printed.
async fn num_mod(server: &Server, code: &str) -> R<f64> {
    Ok(server
        .mod_lua(code)
        .await?
        .trim()
        .parse()
        .unwrap_or(f64::NAN))
}

/// Items 12 and 13: an empty spidertron is called (remote) from 100+ tiles and over water, an occupied one and a tank are refused; a vehicle
/// 86+ tiles away is walked to; a tank leaving from right below a row of chests breaks none of them.
async fn c79_drive(server: &Server, feed: &mut Feed) -> R<()> {
    // Two tanks and a ping on the farther one: `drive` with no name takes that one, the one `arm` would serve.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] storage.engineers[0].memory=nil e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='coal',count=20}} \
             storage.c79_a=s.create_entity{{name='tank',position={{6,0}},force='player'}} storage.c79_b=s.create_entity{{name='tank',position={{-24,0}},force='player'}} rcon.print(1)"
        ))
        .await?;
    ping_at(server, -24.0, 0.0).await?;
    let both = modl(server, "local r=storage.engineers[0] local a=mod('defense').arm_vehicle(r) rcon.print(tostring(a==storage.c79_b))").await?;
    tool(feed, "drive", json!({"x": -15.0, "y": -80.0})).await?;
    let taken = modl(server, "local r=storage.engineers[0] local v=r.job and r.job.vehicle or r.entity.vehicle rcon.print(v==storage.c79_b and 'B' or v==storage.c79_a and 'A' or tostring(v))").await?;
    println!("c79 drive ping: arm {} drive {}", both.trim(), taken.trim());
    check!(
        "defense/c79-drive",
        both.trim() == "true" && taken.trim() == "B",
        "drive takes the pinged tank, as arm does: {both} {taken}"
    );
    server
        .mod_lua("local r=storage.engineers[0] if r.job then mod('jobs').cancel(r) end storage.pings={} storage.c79_a.destroy() storage.c79_b.destroy() r.memory=nil rcon.print(1)")
        .await?;
    // The tank under the kit chests drives north through them without touching one.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.teleport({{3,10}}) \
             for i=0,4 do s.create_entity{{name='steel-chest',position={{-3.5+i,4.5}},force='player'}} end \
             local t=s.create_entity{{name='tank',position={{3,8.5}},force='player',direction=defines.direction.north}} t.insert{{name='coal',count=50}} storage.c79_t=t rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let res = tool(
        feed,
        "drive",
        json!({"x": -15.0, "y": -80.0, "vehicle": "tank"}),
    )
    .await?;
    println!("c79 tank: {res}");
    feed.until(server, "the tank drive", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    let chests = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{name='steel-chest',force='player'})",
    )
    .await?;
    check!(
        "defense/c79-drive",
        chests == 5.0,
        "the tank left from under the chests without destroying one: {chests} of 5 stand"
    );

    // An empty spidertron 95 tiles away is called to the engineer by remote (no remote item, nobody in it).
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.teleport({{0,0}}) \
             local v=s.create_entity{{name='spidertron',position={{95,0}},force='player'}} storage.c79_v=v rcon.print(1)"
        ))
        .await?;
    let res = tool(
        feed,
        "drive",
        json!({"remote": true, "here": true, "vehicle": "spidertron"}),
    )
    .await?;
    println!("c79 remote: {res}");
    let putting = |f: &Feed, kind: &str| {
        f.of(kind).iter().any(|e| {
            e["data"]["job"]
                .as_str()
                .is_some_and(|j| j.contains("by remote"))
        })
    };
    feed.until(server, "the spidertron called", 300.0, |f| {
        putting(f, "job_done") || putting(f, "job_failed")
    })
    .await?;
    println!(
        "c79 remote, events: done {:?} failed {:?}",
        feed.of("job_done").last().map(|e| e["data"].to_string()),
        feed.of("job_failed").last().map(|e| e["data"].to_string())
    );
    let near = num_mod(
        server,
        &format!("local v=storage.c79_v local e={E} rcon.print(math.floor(((v.position.x-e.position.x)^2+(v.position.y-e.position.y)^2)^0.5))"),
    )
    .await?;
    check!(
        "defense/c79-drive",
        putting(feed, "job_done") && near <= 8.0,
        "the empty spidertron walked to the engineer by itself: {near} tiles away"
    );
    // A lake across its way: it stops at the shore, and the job says so (it fails, never "arrived").
    server
        .mod_lua(&format!(
            "local s=game.surfaces[1] local e={E} e.teleport({{-60,0}}) local t={{}} for x=-40,-20 do for y=-120,120 do t[#t+1]={{name='water',position={{x,y}}}} end end s.set_tiles(t) \
             storage.c79_v.teleport({{20,0}}) rcon.print(1)"
        ))
        .await?;
    let failed = feed.count("job_failed");
    let _ = tool(
        feed,
        "drive",
        json!({"remote": true, "here": true, "vehicle": "spidertron"}),
    )
    .await?;
    feed.until(server, "the lake", 300.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"]["reason"].to_string())
        .unwrap_or_default();
    println!("c79 remote, lake: {why}");
    check!(
        "defense/c79-drive",
        why.contains("stuck at") && why.contains("tiles from"),
        "stopped by a lake it says it is stuck, where and how far from the target: {why}"
    );
    server
        .mod_lua(&format!(
            "local e={E} storage.c79_v.teleport({{-58,5}}) local t={{}} for x=-40,-20 do for y=-120,120 do t[#t+1]={{name='grass-1',position={{x,y}}}} end end game.surfaces[1].set_tiles(t) rcon.print(1)"
        ))
        .await?;
    // Occupied: refused, naming who. A tank (remote driving since 0.2.80) with no fuel: refused, saying so.
    server
        .mod_lua(&format!(
            "local s=game.surfaces[1] local v=storage.c79_v local c=s.create_entity{{name='character',position={{v.position.x+3,v.position.y}},force='player'}} v.set_driver(c) rcon.print(1)"
        ))
        .await?;
    let refused = tool(
        feed,
        "drive",
        json!({"remote": true, "x": 10.0, "y": 10.0, "vehicle": "spidertron"}),
    )
    .await;
    println!("c79 remote, occupied: {refused:?}");
    check!(
        "defense/c79-drive",
        refused
            .as_ref()
            .is_err_and(|m| m.contains("in it") || m.contains("driving")),
        "an occupied spidertron is refused: {refused:?}"
    );
    server
        .mod_lua(&format!(
            "local s=game.surfaces[1] storage.c79_v.set_driver(nil) for _,c in ipairs(s.find_entities_filtered{{type='character'}}) do if c ~= storage.engineers[0].entity then c.destroy() end end local t=s.create_entity{{name='tank',position={{-20,20}},force='player'}} rcon.print(1)"
        ))
        .await?;
    let tank = tool(
        feed,
        "drive",
        json!({"remote": true, "x": 10.0, "y": 10.0, "vehicle": "tank"}),
    )
    .await;
    println!("c79 remote, tank: {tank:?}");
    // A tank 150 tiles away is found (no 80-tile limit) and walked to.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.teleport({{0,-80}}) local t=s.create_entity{{name='tank',position={{0,70}},force='player'}} t.insert{{name='coal',count=50}} storage.c79_t=t rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let res = tool(
        feed,
        "drive",
        json!({"x": 10.0, "y": -80.0, "vehicle": "tank"}),
    )
    .await;
    println!("c79 far tank: {res:?}");
    check!(
        "defense/c79-drive",
        res.is_ok(),
        "a tank 150 tiles away is found and walked to, not refused for its distance: {res:?}"
    );
    feed.until(server, "the far tank", 300.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    check!(
        "defense/c79-drive",
        tank.as_ref().is_err_and(|m| m.contains("no fuel")),
        "a tank can be sent by remote (0.2.80), this one has no fuel and is refused saying so: {tank:?}"
    );
    Ok(())
}

/// Item 11: chests far away and a vehicle of ours beside the engineer: it goes with the vehicle and is armed there (vehicle fitted by the
/// chests); chests near, or a tank with no fuel: on foot.
async fn c79_ride(server: &Server, feed: &mut Feed) -> R<()> {
    for (label, chest_y, vehicle, fuel, rides) in [
        (
            "spidertron beside, chests 110 tiles away",
            -20.0,
            "spidertron",
            0,
            true,
        ),
        (
            "spidertron beside, chests 12 tiles away",
            78.0,
            "spidertron",
            0,
            false,
        ),
        (
            "a tank without fuel, chests 110 tiles away",
            -20.0,
            "tank",
            0,
            false,
        ),
    ] {
        tidy(server).await?;
        server
            .mod_lua(&format!(
                "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,90}}) \
                 e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
                 local c=s.create_entity{{name='steel-chest',position={{0.5,{chest_y}}},force='player'}} \
                 for _,i in ipairs({{{{'energy-shield-equipment',6}},{{'solar-panel-equipment',10}},{{'submachine-gun',1}},{{'firearm-magazine',100}}}}) do c.insert{{name=i[1],count=i[2]}} end \
                 mod('memory').designate(r, c, 'kit') \
                 local v=s.create_entity{{name='{vehicle}',position={{4,92}},force='player'}} if {fuel}>0 then v.insert{{name='coal',count={fuel}}} end \
                 if '{vehicle}'=='spidertron' then local f=v.get_fuel_inventory() if f then for _,n in ipairs({{'coal','solid-fuel','rocket-fuel','nuclear-fuel','wood'}}) do if f.is_empty() then v.insert{{name=n,count=20}} end end end end \
                 storage.c79_v=v storage.c79_chest=c rcon.print(1)"
            ))
            .await?;
        let arming = |f: &Feed| {
            f.of("job_done")
                .iter()
                .filter(|e| {
                    e["data"]["job"]
                        .as_str()
                        .is_some_and(|j| j.contains("arming myself"))
                })
                .count()
        };
        let done = arming(feed);
        let started = tool(feed, "defense", json!({"action": "arm"})).await?;
        println!("c79 ride, {label}: {}", started["ride"]);
        check!(
            "defense/c79-ride",
            started["ride"].is_string() == rides,
            "{label}: rides {rides}: {started}"
        );
        // (The arm's own job_done: a late one of an earlier case - the far tank's drive - must not end the wait before the vehicle is fitted.)
        feed.until(server, "the arm job", 300.0, |f| arming(f) > done)
            .await?;
        let state = modj(
            server,
            &format!("local e={E} local v=storage.c79_v local c=storage.c79_chest local function d(a,b) return math.floor(((a.x-b.x)^2+(a.y-b.y)^2)^0.5) end \
                 local n=0 if v.grid then for _,q in ipairs(v.grid.equipment) do if q.name=='energy-shield-equipment' then n=n+1 end end end \
                 rcon.print(helpers.table_to_json({{engineer_to_chest=d(e.position,c.position),vehicle_to_chest=d(v.position,c.position),shields=n}}))"),
        )
        .await?;
        println!("c79 ride, {label}, at the end: {state}");
        // Fitted by the arm itself, with the vehicle where it stands by then: not by the idle kit a moment later, after a walk of 110 tiles
        // back to where the vehicle was before the ride.
        let grids = feed
            .of("job_done")
            .iter()
            .rfind(|e| {
                e["data"]["job"]
                    .as_str()
                    .is_some_and(|j| j.contains("arming myself"))
            })
            .map(|e| e["data"]["result"].to_string())
            .unwrap_or_default();
        check!(
            "defense/c79-ride",
            grids.contains(&format!("\"of\":\"{vehicle} at")),
            "{label}: the arm fitted the vehicle itself: {grids}"
        );
        if rides {
            check!(
                "defense/c79-ride",
                state["engineer_to_chest"].as_i64().unwrap_or(999) <= 14
                    && state["vehicle_to_chest"].as_i64().unwrap_or(999) <= 16
                    && state["shields"].as_i64().unwrap_or(0) >= 1,
                "it arrived with the vehicle and armed there, the vehicle fitted: {state}"
            );
        }
    }
    Ok(())
}

/// Item 14: once the fighting is over the combat gear beyond the loadout goes back to the kit chest in one trip and the loadout stays; not
/// between two clears in a row, not with enemies near; what a standing order names stays.
async fn c79_hoard(server: &Server) -> R<()> {
    let stock_with = |extra: &str| {
        format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} local d=r.defense d.kit_on=true d.kit_next=0 d.hoard_next=0 d.busy_at=game.tick-5000 d.last=nil d.clear_target=nil \
         e.get_inventory(defines.inventory.character_armor).insert{{name='light-armor'}} \
         e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='piercing-rounds-magazine',count=40}} \
         for _,i in ipairs({{{{'gun-turret',34}},{{'firearm-magazine',600}},{{'piercing-rounds-magazine',200}},{{'atomic-bomb',40}},{{'iron-plate',100}}}}) do e.insert{{name=i[1],count=i[2]}} end \
         local c=storage.c79_chest if not (c and c.valid) then c=s.create_entity{{name='steel-chest',position={{30.5,0.5}},force='player'}} storage.c79_chest=c mod('memory').designate(r, c, 'kit') end {extra} rcon.print(1)"
        )
    };
    let stock = stock_with("");
    let counts = |what: &str| {
        format!(
            "local e={E} local c=storage.c79_chest local o={{}} for _,n in ipairs({{{what}}}) do o[n]={{pack=e.get_item_count(n),chest=c.get_item_count(n)}} end rcon.print(helpers.table_to_json(o))"
        )
    };
    let names =
        "'gun-turret','firearm-magazine','piercing-rounds-magazine','atomic-bomb','iron-plate'";
    tidy(server).await?;
    server.mod_lua(&stock).await?;
    let before = modj(server, &counts(names)).await?;
    println!("c79 hoard, before: {before}");
    // 1. Idle for a while, nothing going on: it goes back, once.
    server
        .until("the gear going back", 240.0, async || {
            let now = modj(server, &counts(names)).await?;
            // (One put after another, in the items' order: the turrets go in last.)
            Ok((now["atomic-bomb"]["chest"].as_i64().unwrap_or(0) >= 40
                && now["gun-turret"]["chest"].as_i64().unwrap_or(0) > 0)
                .then_some(now))
        })
        .await?;
    let after = modj(server, &counts(names)).await?;
    println!("c79 hoard, after: {after}");
    check!(
        "defense/c79-hoard",
        after["gun-turret"]["chest"].as_i64().unwrap_or(0) >= 25
            && after["gun-turret"]["pack"].as_i64().unwrap_or(0) >= 1
            && after["firearm-magazine"]["chest"].as_i64().unwrap_or(0) >= 600
            && after["iron-plate"]["pack"].as_i64() == Some(100)
            && after["piercing-rounds-magazine"]["pack"]
                .as_i64()
                .unwrap_or(0)
                >= 1,
        "the surplus went to the kit chest, the loadout (turrets of the target, the gun's ammo) and the materials stayed: {after}"
    );
    // 2. A clear was sent a minute ago (two in a row): nothing goes back.
    // (Set in the same breath as the stock: the kit's pass may run between two calls.)
    server
        .mod_lua(&stock_with(
            "d.clear_target={x=100,y=0,tick=game.tick-3600}",
        ))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
    let kept = modj(server, &counts("'atomic-bomb'")).await?;
    check!(
        "defense/c79-hoard",
        kept["atomic-bomb"]["pack"].as_i64().unwrap_or(0) == 40,
        "between two clears in a row the gear stays in the pack: {kept}"
    );
    // 3. What a standing order names stays; the rest goes back.
    server
        .mod_lua(&stock_with("r.memory=r.memory or {chests={},vehicles={},places={},entries={},next=1} r.memory.entries[#r.memory.entries+1]={id=99,kind='order',text='carry the atomic-bomb the owner gave you'}"))
        .await?;
    server
        .until("the rest going back", 240.0, async || {
            let now = modj(server, &counts(names)).await?;
            Ok((now["firearm-magazine"]["chest"].as_i64().unwrap_or(0) >= 600).then_some(now))
        })
        .await?;
    let gift = modj(server, &counts("'atomic-bomb'")).await?;
    check!(
        "defense/c79-hoard",
        gift["atomic-bomb"]["pack"].as_i64().unwrap_or(0) == 40,
        "gear a standing order names stays with it: {gift}"
    );
    Ok(())
}

/// Item 15: a hunt of loose enemy units (no nest, so no safe spot of a nest group's) in which the engineer gets badly hurt falls back to a
/// spot of its own and ends saying so, with no Lua error ("attempt to index local 'to'").
async fn c79_hunt(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.teleport({{0,0}}) \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=40}} \
             for i=1,4 do local b=s.create_entity{{name='small-biter',position={{30+i,i}},force='enemy'}} b.disabled_by_script=true end rcon.print(1)"
        ))
        .await?;
    let before = feed.count("job_failed") + feed.count("job_done");
    let started = tool(feed, "clear", json!({"x": 30.0, "y": 0.0, "radius": 30})).await;
    println!("c79 hunt: {started:?}");
    server
        .mod_lua(&format!(
            "local e={E} e.health=e.max_health*0.2 rcon.print(1)"
        ))
        .await?;
    feed.until(server, "the hunt ending", 240.0, |f| {
        f.count("job_failed") + f.count("job_done") > before
    })
    .await?;
    let failed = feed.of("job_failed").last().map(|e| e["data"].to_string());
    let ended = failed
        .or_else(|| feed.of("job_done").last().map(|e| e["data"].to_string()))
        .unwrap_or_default();
    println!("c79 hunt, ended: {ended}");
    check!(
        "defense/c79-hunt",
        ended.contains("badly hurt") && !ended.contains("scripts/"),
        "a hunt that gets badly hurt falls back to a spot of its own and says so, with no Lua error: {ended}"
    );
    Ok(())
}

/// Item 16: gear the model took on purpose (a `take` with no tag of arm's or the kit's) isn't given back by an arm that follows; a launcher
/// whose bombs are too big to fire here stays in the pack, and the result says when it would be used.
async fn c79_taken(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='pistol'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=2}} \
             local c=s.create_entity{{name='steel-chest',position={{14.5,0.5}},force='player'}} c.insert{{name='atomic-bomb',count=80}} c.insert{{name='rocket-launcher',count=2}} \
             mod('memory').designate(r, c, 'kit') storage.c79_chest=c rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let _ = tool(
        feed,
        "steps",
        json!({"steps": [
            {"action": "take", "item": "atomic-bomb", "count": 40, "x": 14.5, "y": 0.5},
            {"action": "take", "item": "rocket-launcher", "count": 1, "x": 14.5, "y": 0.5}
        ]}),
    )
    .await?;
    feed.until(server, "the takes", 120.0, |f| f.count("job_done") > done)
        .await?;
    let done = feed.count("job_done");
    let started = tool(feed, "defense", json!({"action": "arm"})).await?;
    if started["started"].is_string() {
        feed.until(server, "the arm", 240.0, |f| f.count("job_done") > done)
            .await?;
    }
    let after = modj(
        server,
        &format!("local e={E} local c=storage.c79_chest rcon.print(helpers.table_to_json({{pack_bombs=e.get_item_count('atomic-bomb'),pack_launcher=e.get_item_count('rocket-launcher'),chest_bombs=c.get_item_count('atomic-bomb'),chest_launcher=c.get_item_count('rocket-launcher')}}))"),
    )
    .await?;
    println!("c79 taken: {after}");
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].to_string())
        .unwrap_or_default();
    check!(
        "defense/c79-taken",
        after["pack_bombs"].as_i64() == Some(40)
            && after["pack_launcher"].as_i64().unwrap_or(0) >= 1,
        "what was taken on purpose stays with the engineer after an arm: {after}"
    );
    check!(
        "defense/c79-taken",
        result.contains("long_shot") || started.to_string().contains("long_shot"),
        "the arm says the launcher with the big bombs is kept for a long shot: {result}"
    );
    Ok(())
}

/// The pre-release audit's cases: arm with `held_only` (a clear that starts its own job) fetches nothing and puts the better armor in the
/// pack on; enemies on the engineer stop a fetch and are said; a tolerant steps job skips a step stuck over three minutes instead of failing.
async fn c79_audit(server: &Server, _feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil \
             e.get_inventory(defines.inventory.character_armor).insert{{name='light-armor'}} e.insert{{name='heavy-armor'}} \
             local c=s.create_entity{{name='steel-chest',position={{14.5,0.5}},force='player'}} c.insert{{name='submachine-gun',count=1}} c.insert{{name='firearm-magazine',count=100}} c.insert{{name='gun-turret',count=3}} \
             mod('memory').designate(r, c, 'kit') rcon.print(1)"
        ))
        .await?;
    // 1. held_only: nothing fetched, no job, the heavier armor from the pack worn.
    let held = modj(
        server,
        &format!("local r=storage.engineers[0] local e={E} local res=mod('defense').arm_up(r,{{held_only=true}}) rcon.print(helpers.table_to_json({{job=r.job and r.job.kind or false, armor=e.get_inventory(defines.inventory.character_armor)[1].name, equipped=res.equipped~=nil, fetching=res.fetching~=nil}}))"),
    )
    .await?;
    println!("c79 audit, held_only: {held}");
    check!(
        "defense/c79-audit",
        held["job"] == false
            && held["armor"] == "heavy-armor"
            && held["equipped"] == true
            && held["fetching"] == false,
        "held_only equips what is in the pack (the better armor) and starts no fetch job: {held}"
    );
    // 2. Enemies within 40 tiles: no trip to the chests, said, and no job.
    server
        .mod_lua(&format!(
            "local s=game.surfaces[1] local e={E} local b=s.create_entity{{name='medium-biter',position={{20,0}},force='enemy'}} b.disabled_by_script=true rcon.print(1)"
        ))
        .await?;
    let chased = modj(
        server,
        "local r=storage.engineers[0] local res=mod('defense').arm_up(r,{}) rcon.print(helpers.table_to_json({job=r.job and r.job.kind or false, why=res.not_fetched or false}))",
    )
    .await?;
    println!("c79 audit, chased: {chased}");
    check!(
        "defense/c79-audit",
        chased["job"] == false
            && chased["why"]
                .as_str()
                .is_some_and(|w| w.contains("enemies within 40")),
        "with enemies on it arm fetches nothing and says why: {chased}"
    );
    // 3. A tolerant steps job skips a step stuck for over three minutes (a long ride to far chests) and goes on; a plain one fails.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local r=storage.engineers[0] e.teleport({{0,0}}) local j=mod('jobs').start(r,'steps',{{steps={{{{action='walk_to',x=60,y=0}},{{action='walk_to',x=61,y=0}}}},tolerant=true,describe='a slow ride'}}) \
             j.watched=j.index j.watched_since=game.tick-20000 rcon.print(1)"
        ))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    let skipped = modj(
        server,
        "local r=storage.engineers[0] local j=r.job rcon.print(helpers.table_to_json({skipped=j and j.skipped and #j.skipped or -1, alive=j~=nil}))",
    )
    .await?;
    println!("c79 audit, stuck step: {skipped}");
    check!(
        "defense/c79-audit",
        skipped["skipped"].as_i64().unwrap_or(0) >= 1 || skipped["alive"] == false,
        "a tolerant job skips the step that took over three minutes (or has ended without failing): {skipped}"
    );
    Ok(())
}

/// The owner's chest (0.2.80, messages 0-24 of the 6fe5ff4d conversation): submachine guns, shotguns, a rocket launcher with rockets, a spidertron
/// and a tank as items, and the engineer standing with two pistols and a tank's cannon in its slots. After an arm the submachine gun is the
/// general gun, the vehicle's hidden cannon is no gun of the character's, two pistols are not two roles, every gun weighed is said, and the
/// vehicles that are only items are named with how to use them.
async fn c79_guns(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    // The better gun in slot 2 and the bullets on the pistol (or in the pack): it becomes the general gun, loaded; the launcher in
    // slot 3 stays. Twice by `arm`, once by the standing kit's own pass, it stays so.
    for (short, long, on_pistol, packed) in [
        ("pistol", "submachine-gun", 20, 0),
        ("pistol", "submachine-gun", 0, 20),
        ("c79-short-gun", "c79-long-gun", 20, 0),
    ] {
        let roles = "local R=mod('kit').roles(e) local t={} for _,k in ipairs({'general','area','priority','backup','spare'}) do t[#t+1]=k..'='..(R[k] and R[k].name or '-') end";
        let out = modl(
            server,
            &format!(
                "local e={E} local r=storage.engineers[0] local D=mod('defense') e.clear_items_inside() \
                 local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) \
                 g[1].set_stack{{name='{short}'}} g[2].set_stack{{name='{long}'}} g[3].set_stack{{name='rocket-launcher'}} a[3].set_stack{{name='rocket',count=10}} \
                 if {on_pistol}>0 then a[1].set_stack{{name='firearm-magazine',count={on_pistol}}} end if {packed}>0 then e.insert{{name='firearm-magazine',count={packed}}} end \
                 {roles} local o={{table.concat(t,' ')}} for i,args in ipairs{{{{}},{{}},{{surplus=true,quiet=true,unread=true}}}} do D.arm(r,args) \
                 o[i+1]=g[1].name..' '..(a[1].valid_for_read and a[1].name or 'empty')..' '..e.selected_gun_index..' '..(g[3].valid_for_read and g[3].name or 'none')..' '..(a[3].valid_for_read and a[3].count or 0) end \
                 rcon.print(table.concat(o,';'))"
            ),
        )
        .await?;
        println!("c79 guns, slot 2: {out}");
        let want = format!("{long} firearm-magazine 1 rocket-launcher 10");
        check_eq!(
            "defense/c79-guns",
            out.trim().split_once(';').map_or("", |(_, v)| v),
            [want.as_str(); 3].join(";"),
            "the better gun of another slot is the general one, loaded, and stays"
        );
    }
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil \
             e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             local g=e.get_inventory(defines.inventory.character_guns) g[1].set_stack{{name='pistol'}} g[2].set_stack{{name='pistol'}} g[3].set_stack{{name='tank-cannon'}} \
             local a=e.get_inventory(defines.inventory.character_ammo) a[1].set_stack{{name='uranium-rounds-magazine',count=100}} a[2].set_stack{{name='firearm-magazine',count=2}} \
             local c=s.create_entity{{name='steel-chest',position={{-4.5,4.5}},force='player'}} \
             for _,i in ipairs({{{{'submachine-gun',5}},{{'combat-shotgun',5}},{{'shotgun',5}},{{'flamethrower',5}},{{'rocket-launcher',5}},{{'rocket',100}},{{'piercing-shotgun-shell',100}},{{'spidertron',1}},{{'tank',1}},{{'cannon-shell',100}},{{'explosive-cannon-shell',100}},{{'uranium-cannon-shell',100}},{{'pistol',2}},{{'tank-cannon',1}},{{'piercing-rounds-magazine',100}}}}) do c.insert{{name=i[1],count=i[2]}} end \
             mod('memory').designate(r, c, 'kit') storage.c79_chest=c rcon.print(1)"
        ))
        .await?;
    let before = modj(
        server,
        "local A=mod('arms') local hidden=false for _,g in ipairs(A.hand_guns()) do if g=='tank-cannon' then hidden=true end end local v=mod('kit').vehicle_items_at_hand(storage.engineers[0]) rcon.print(helpers.table_to_json({tank_cannon_is_hand_gun=hidden,vehicles=v}))",
    )
    .await?;
    println!("c79 guns, before: {before}");
    check!(
        "defense/c79-guns",
        before["tank_cannon_is_hand_gun"] == false
            && before["vehicles"].to_string().contains("spidertron")
            && before["vehicles"].to_string().contains("tank")
            && before["vehicles"].to_string().contains("place"),
        "a vehicle's hidden gun is no hand gun, and the vehicles in the chest are named with how to use them: {before}"
    );
    // What beats what it wears and holds is told, hand-filled chests too, with the call; with nothing better, nothing.
    server
        .mod_lua("storage.c79_chest.destroy() rcon.print(1)")
        .await?;
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='light-armor'}} \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='pistol'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=40}} \
             local a=s.create_entity{{name='steel-chest',position={{20.5,0.5}},force='player'}} a.insert{{name='submachine-gun'}} \
             local b=s.create_entity{{name='steel-chest',position={{20.5,3.5}},force='player'}} b.insert{{name='copper-plate',count=200}} b.insert{{name='steel-plate',count=100}} rcon.print(1)"
        ))
        .await?;
    let report = tool(feed, "defense", json!({"action": "arm"})).await?;
    let better = report["better"].to_string();
    println!("c79 better: {better}");
    check!(
        "defense/c79-guns",
        better.contains("heavy-armor: take ")
            && better.contains("then craft item=heavy-armor")
            && better.contains(
                "submachine-gun x1 in the steel-chest at (20.5, 0.5): take it from there, then defense arm"
            )
            && better.contains("filled by hand"),
        "better armor from the chest's plates and the gun kept by hand are named: {report}"
    );
    server
        .mod_lua(&format!(
            "local e={E} for _,c in ipairs(game.surfaces[1].find_entities_filtered{{name='steel-chest'}}) do c.destroy() end e.clear_items_inside() \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=40}} rcon.print(1)"
        ))
        .await?;
    let report = tool(feed, "defense", json!({"action": "arm"})).await?;
    check!(
        "defense/c79-guns",
        report["better"].is_null(),
        "nothing better anywhere: no list: {report}"
    );
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() \
             e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             local g=e.get_inventory(defines.inventory.character_guns) g[1].set_stack{{name='pistol'}} g[2].set_stack{{name='pistol'}} g[3].set_stack{{name='tank-cannon'}} \
             local a=e.get_inventory(defines.inventory.character_ammo) a[1].set_stack{{name='uranium-rounds-magazine',count=100}} a[2].set_stack{{name='firearm-magazine',count=2}} \
             local c=s.create_entity{{name='steel-chest',position={{-4.5,4.5}},force='player'}} \
             for _,i in ipairs({{{{'submachine-gun',5}},{{'combat-shotgun',5}},{{'shotgun',5}},{{'flamethrower',5}},{{'rocket-launcher',5}},{{'rocket',100}},{{'piercing-shotgun-shell',100}},{{'spidertron',1}},{{'tank',1}}}}) do c.insert{{name=i[1],count=i[2]}} end \
             mod('memory').designate(storage.engineers[0], c, 'kit') storage.c79_chest=c rcon.print(1)"
        ))
        .await?;

    let done = feed.count("job_done");
    let started = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("c79 guns, arm: {}", started["guns_considered"]);
    if started["started"].is_string() {
        feed.until(server, "the arm", 240.0, |f| f.count("job_done") > done)
            .await?;
    }
    let after = modj(
        server,
        &format!("local e={E} local g=e.get_inventory(defines.inventory.character_guns) local o={{}} for i=1,#g do o[#o+1]=g[i].valid_for_read and g[i].name or '-' end rcon.print(helpers.table_to_json({{slots=o,launcher=e.get_item_count('rocket-launcher'),smg=e.get_item_count('submachine-gun')}}))"),
    )
    .await?;
    println!("c79 guns, after: {after}");
    let slots = after["slots"].to_string();
    check!(
        "defense/c79-guns",
        slots.contains("rocket-launcher")
            && slots.contains("combat-shotgun")
            && slots.contains("submachine-gun")
            && !slots.contains("tank-cannon")
            && !slots.contains("pistol"),
        "the launcher and the combat shotgun in their roles, the submachine gun in the slot left (the owner asked why it stayed in the chest), no cannon and no pistol: {after}"
    );
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].to_string())
        .unwrap_or_default();
    check!(
        "defense/c79-guns",
        started.to_string().contains("guns_considered") || result.contains("guns_considered"),
        "the arm says every gun it weighed: {result}"
    );
    Ok(())
}

/// 0.2.80: pick_up on the owner's chest (not placed by the engineer, or holding items) is refused with the way out (take, or force); a take of an
/// item the chest lacks names the other allowed chest that holds it.
async fn c79_pickup(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.teleport({{0,0}}) \
             local a=s.create_entity{{name='steel-chest',position={{-4.5,4.5}},force='player'}} a.insert{{name='tank',count=1}} \
             local b=s.create_entity{{name='steel-chest',position={{-3.5,4.5}},force='player'}} b.insert{{name='spidertron',count=1}} \
             mod('memory').designate(r, a, 'kit') rcon.print(1)"
        ))
        .await?;
    let refused = tool(feed, "pick_up", json!({"x": -3.5, "y": 4.5})).await;
    let text = format!("{refused:?}");
    check!(
        "defense/c79-pickup",
        text.contains("use take") && text.contains("force true"),
        "pick_up on the owner's chest is refused with take and force as the way out: {text}"
    );
    let failed = feed.count("job_failed");
    tool(
        feed,
        "take",
        json!({"x": -4.5, "y": 4.5, "item": "spidertron", "count": 1}),
    )
    .await
    .ok();
    feed.until(server, "the take", 60.0, |f| f.count("job_failed") > failed)
        .await?;
    let text = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    check!(
        "defense/c79-pickup",
        text.contains("(-3.5,4.5)") && text.contains("holds 1"),
        "a take of what the chest lacks names the chest that holds it: {text}"
    );
    Ok(())
}

/// 0.2.80, the spidertron's ammo by the situation (`defense.tune_vehicle_ammo`): the trunk holds both rockets that blast and plain ones. Far from
/// everything with a dense group in the blast: area ammo in all but the one launcher kept plain; enemies coming within the blast + margin of the
/// vehicle: all plain; a building of ours within it: all plain; only plain rockets held: nothing swaps and the gap is said in one line.
async fn c79_tune(server: &Server) -> R<()> {
    tidy(server).await?;
    let lua = format!(
        "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.teleport({{0,0}}) e.clear_items_inside() \
         local D=mod('defense') local out={{}} local made={{}} \
         local function kill() for _,x in ipairs(made) do if x.valid then x.destroy() end end made={{}} end \
         local function mk(n,p,f) local x=s.create_entity{{name=n,position=p,force=f or 'player'}} made[#made+1]=x return x end \
         local function slots(v) local inv=v.get_inventory(defines.inventory.spider_ammo) local t={{}} for i=1,#inv do t[i]=inv[i].valid_for_read and inv[i].name or '-' end return t end \
         local function fresh(area) kill() local v=mk('spidertron',{{60,60}}) local t=v.get_inventory(defines.inventory.spider_trunk) \
           t.insert{{name='rocket',count=200}} if area then t.insert{{name='explosive-rocket',count=200}} end \
           local inv=v.get_inventory(defines.inventory.spider_ammo) for i=1,#inv do inv[i].set_stack{{name='rocket',count=20}} end return v end \
         local function group(at) for i=1,6 do mk('small-biter',{{at[1]+(i%3)*0.6,at[2]+math.floor(i/3)*0.6}},'enemy') end end \
         local v=fresh(true) group({{60,90}}) D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.dense_far=slots(v) \
         v=fresh(true) group({{60,90}}) mk('small-biter',{{62,61}},'enemy') D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.enemy_close=slots(v) \
         v=fresh(true) group({{60,90}}) mk('wooden-chest',{{63,60}}) D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.own_in_blast=slots(v) \
         v=fresh(false) group({{60,90}}) local res=D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.plain_only=slots(v) out.swapped=res and res.swapped out.gap=D.area_gap(r,v,nil) \
         kill() rcon.print(helpers.table_to_json(out))"
    );
    let out = modj(server, &lua).await?;
    println!("c79 tune: {out}");
    let plain = |v: &Value| {
        v.as_array()
            .map(|a| a.iter().filter(|x| *x == "rocket").count())
            .unwrap_or(0)
    };
    let area = |v: &Value| {
        v.as_array()
            .map(|a| a.iter().filter(|x| *x == "explosive-rocket").count())
            .unwrap_or(0)
    };
    check!(
        "defense/c79-tune",
        area(&out["dense_far"]) == 3 && plain(&out["dense_far"]) == 1,
        "far from everything, a dense group in the blast: area rockets in three of the four launchers, one kept plain: {out}"
    );
    check!(
        "defense/c79-tune",
        area(&out["enemy_close"]) == 0,
        "an enemy within the blast + margin of the vehicle: every launcher plain: {out}"
    );
    check!(
        "defense/c79-tune",
        area(&out["own_in_blast"]) == 0,
        "a building of ours within the blast + margin: every launcher plain: {out}"
    );
    check!(
        "defense/c79-tune",
        out["swapped"] == 0
            && area(&out["plain_only"]) == 0
            && out["gap"]
                .as_str()
                .is_some_and(|g| g.contains("in your chests") && g.contains("I use rocket")),
        "only plain rockets held: nothing swaps and the gap is said in one line: {out}"
    );
    Ok(())
}

/// What arm fetches for a spidertron stays in its trunk (its launchers are fed from there), nothing is carried back and forth, and with
/// only area rockets in the chest those are fetched. Its aim: what its owner had set is given back, whoever of two engineers switched it.
async fn c79_trunk(server: &Server, feed: &mut Feed) -> R<()> {
    for area_only in [false, true] {
        tidy(server).await?;
        let plain = if area_only { "" } else { "{'rocket',1000}," };
        server
            .mod_lua(&format!(
                "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil r.memory=nil \
                 for _,o in ipairs(s.find_entities_filtered{{type={{'spider-vehicle','container'}},force='player'}}) do o.destroy() end \
                 local c=s.create_entity{{name='steel-chest',position={{-6.5,0.5}},force='player'}} \
                 for _,i in ipairs({{{plain}{{'explosive-rocket',1000}},{{'submachine-gun',1}},{{'piercing-rounds-magazine',200}}}}) do c.insert{{name=i[1],count=i[2]}} end \
                 storage.c79_chest=c storage.c79_spider=s.create_entity{{name='spidertron',position={{6,0}},force='player'}} mod('memory').designate(r, c, 'kit') rcon.print(1)"
            ))
            .await?;
        let count = "local c,v=storage.c79_chest,storage.c79_spider local e=storage.engineers[0].entity local t=v.get_inventory(defines.inventory.spider_trunk) local g=v.get_inventory(defines.inventory.spider_ammo) \
             local function of(n) return {chest=c.get_item_count(n),trunk=t.get_item_count(n),guns=g.get_item_count(n),pack=e.get_item_count(n)} end \
             rcon.print(helpers.table_to_json({plain=of('rocket'),area=of('explosive-rocket')}))";
        let mut seen = vec![];
        for _ in 0..2 {
            let done = feed.count("job_done");
            let started = tool(feed, "defense", json!({"action": "arm"})).await?;
            if started["started"].is_string() {
                feed.until(server, "the arm", 240.0, |f| f.count("job_done") > done)
                    .await?;
            }
            seen.push(modj(server, count).await?);
        }
        println!("c79 trunk, area only {area_only}: {seen:?}");
        let n = |i: usize, kind: &str, at: &str| seen[i][kind][at].as_i64().unwrap_or(-1);
        check!(
            "defense/c79-trunk",
            n(0, "area", "trunk") + n(0, "area", "guns") >= 160
                && n(0, "area", "pack") == 0
                && (area_only || n(0, "plain", "trunk") + n(0, "plain", "guns") >= 80),
            "what was fetched for the launchers is in them and in the trunk: {seen:?}"
        );
        check!(
            "defense/c79-trunk",
            n(0, "area", "chest") == n(1, "area", "chest")
                && n(0, "plain", "chest") == n(1, "plain", "chest"),
            "arming again takes nothing more and brings nothing back: {seen:?}"
        );
    }
    // Little plain ammo is shared between the launchers; and the aim.
    let out = modj(
        server,
        &format!(
            "local D=mod('defense') local r=storage.engineers[0] local e={E} local v=storage.c79_spider local s=v.surface local out={{}} \
             local g,t=v.get_inventory(defines.inventory.spider_ammo),v.get_inventory(defines.inventory.spider_trunk) g.clear() t.clear() e.clear_items_inside() \
             for i=1,#g do g[i].set_stack{{name='explosive-rocket',count=20}} end t.insert{{name='rocket',count=12}} \
             v.vehicle_automatic_targeting_parameters={{auto_target_with_gunner=false,auto_target_without_gunner=true}} \
             local b=s.create_entity{{name='small-biter',position={{v.position.x+2,v.position.y+1}},force='enemy'}} \
             D.tune_vehicle_ammo(r,v,nil) local n=0 for i=1,#g do if g[i].valid_for_read and g[i].name=='rocket' then n=n+1 end end out.plain=n b.destroy() \
             local function aim() local p=v.vehicle_automatic_targeting_parameters return tostring(p.auto_target_without_gunner)..' '..tostring(p.auto_target_with_gunner) end \
             out.used=aim() local other={{entity=e,defense={{}},id=99}} D.tune_vehicle_ammo(other,v,nil) out.other_was=other.defense.aim and (tostring(other.defense.aim.was.auto_target_without_gunner)..' '..tostring(other.defense.aim.was.auto_target_with_gunner)) \
             D.restore_aim(r) out.back=aim() rcon.print(helpers.table_to_json(out))"
        ),
    )
    .await?;
    println!("c79 trunk, shared: {out}");
    check!(
        "defense/c79-trunk",
        out["plain"] == 4,
        "twelve plain rockets are shared by the four launchers with an enemy close: {out}"
    );
    check!(
        "defense/c79-trunk",
        out["other_was"] == "true false" && out["back"] == "true false",
        "its owner's aim is what is remembered by both engineers and given back: {out}"
    );
    Ok(())
}

/// A clear refused and asked again with the same gear says so and makes no trip; once the chest holds something new it goes for it.
async fn c79_refusal(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil r.defense.clear_refused=nil r.memory=nil \
             for _,o in ipairs(s.find_entities_filtered{{type={{'spider-vehicle','container'}},force='player'}}) do o.destroy() end \
             s.request_to_generate_chunks({{90,0}},3) s.force_generate_chunk_requests() \
             for i=0,11 do local n=s.create_entity{{name=i%2==0 and 'biter-spawner' or 'behemoth-worm-turret',position={{90+(i%4)*7,-12+math.floor(i/4)*9}},force='enemy'}} if n then n.disabled_by_script=true end end \
             local c=s.create_entity{{name='steel-chest',position={{-4.5,0.5}},force='player'}} c.insert{{name='submachine-gun',count=1}} c.insert{{name='firearm-magazine',count=200}} \
             storage.c79_chest=c mod('memory').designate(r, c, 'kit') rcon.print(1)"
        ))
        .await?;
    let ask = json!({"x": 100, "y": 0, "radius": 40});
    let mut answers = vec![];
    for _ in 0..4 {
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let r = tool(feed, "clear", ask.clone()).await;
        let refused = r.is_err();
        answers.push(match r {
            Ok(v) => v.to_string(),
            Err(e) => e,
        });
        if answers.last().unwrap().contains("The same gear") {
            break;
        }
        if !refused {
            feed.until(server, "the arming and the judgement", 240.0, |f| {
                f.count("job_done") > done || f.count("job_failed") > failed
            })
            .await?;
        }
    }
    println!("c79 refusal: {answers:?}");
    check!(
        "defense/c79-refusal",
        answers.last().is_some_and(|a| a.contains("The same gear")),
        "asked again with nothing new, it says so: {answers:?}"
    );
    server
        .mod_lua("storage.c79_chest.insert{name='rocket-launcher',count=1} storage.c79_chest.insert{name='rocket',count=200} rcon.print(1)")
        .await?;
    let again = match tool(feed, "clear", ask).await {
        Ok(v) => v.to_string(),
        Err(e) => e,
    };
    println!("c79 refusal, restocked: {again}");
    check!(
        "defense/c79-refusal",
        !again.contains("The same gear") && again.contains("rocket-launcher"),
        "with a launcher put into the chest meanwhile it goes for it: {again}"
    );
    Ok(())
}
