//! Vehicle grids, inserts, driving and riding.
use super::*;

/// Items 8 and 9: a fitted roboport stays in the grid whether or not robots are in the pack (they may all be in it), and the arm gives back
/// what the loadout doesn't keep - the weaker magazines of a kind the guns and turrets fire too, not only what was fetched.
pub(super) async fn c79_grid(server: &Server, feed: &mut Feed) -> R<()> {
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

    // Old magazines go back to the kit chest: with the gun's two stacks of the better held (less, and the weaker make them up).
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='piercing-rounds-magazine',count=40}} \
             e.insert{{name='gun-turret',count=2}} e.insert{{name='firearm-magazine',count=30}} e.insert{{name='piercing-rounds-magazine',count=160}} e.insert{{name='iron-plate',count=50}} \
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
pub(super) async fn c79_vehicle(server: &Server, feed: &mut Feed) -> R<()> {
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
pub(super) async fn num_mod(server: &Server, code: &str) -> R<f64> {
    Ok(server
        .mod_lua(code)
        .await?
        .trim()
        .parse()
        .unwrap_or(f64::NAN))
}

/// Items 12 and 13: an empty spidertron is called (remote) from 100+ tiles and over water, an occupied one and a tank are refused; a vehicle
/// 86+ tiles away is walked to; a tank leaving from right below a row of chests breaks none of them.
pub(super) async fn c79_drive(server: &Server, feed: &mut Feed) -> R<()> {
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
    let at = modl(server, "rcon.print(math.floor(storage.c79_t.position.y))").await?;
    check!(
        "defense/c79-drive",
        chests == 5.0 && number(at.trim()) <= -65.0,
        "the tank left from under the chests without destroying one: {chests} of 5 stand, it is at y {at} (sent to -80)"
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
        .mod_lua("local s=game.surfaces[1] local v=storage.c79_v local c=s.create_entity{name='character',position={v.position.x+3,v.position.y},force='player'} v.set_driver(c) rcon.print(1)")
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
        .mod_lua("local s=game.surfaces[1] storage.c79_v.set_driver(nil) for _,c in ipairs(s.find_entities_filtered{type='character'}) do if c ~= storage.engineers[0].entity then c.destroy() end end local t=s.create_entity{name='tank',position={-20,20},force='player'} rcon.print(1)")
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
pub(super) async fn c79_ride(server: &Server, feed: &mut Feed) -> R<()> {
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
