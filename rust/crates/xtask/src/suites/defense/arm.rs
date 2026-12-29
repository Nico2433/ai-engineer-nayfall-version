use super::*;

/// `arm`: the best gun, ammo and armor held go on; modular armor's grid is filled with what fits and nothing is claimed that isn't
/// in it; observe shows the same grid.
pub(super) async fn arm(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() \
             e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=50}} \
             e.insert{{name=\"piercing-rounds-magazine\",count=20}} e.insert{{name=\"heavy-armor\",count=1}} rcon.print(1)"
        ))
        .await?;
    let r = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("arm: {r}");
    let guns = server
        .lua(&format!(
            "local e={E} local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) \
             local w=e.get_inventory(defines.inventory.character_armor) \
             rcon.print(g[1].name..\"|\"..a[1].name..\"|\"..a[1].count..\"|\"..w[1].name)"
        ))
        .await?;
    check_eq!(
        "defense/arm",
        guns.split('|').take(2).collect::<Vec<_>>(),
        vec!["submachine-gun", "piercing-rounds-magazine"],
        "the best gun and the best ammo are equipped: {guns}"
    );
    check!(
        "defense/arm",
        guns.trim().ends_with("|heavy-armor"),
        "the better armor is worn: {guns}"
    );
    check!(
        "defense/arm",
        r["equipped"]["weapons"][0]
            .as_str()
            .unwrap_or("")
            .starts_with("submachine-gun with"),
        "the result reads the guns back: {r}"
    );

    // Modular armor with a grid, and more equipment than fits.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() \
             e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=20}} e.insert{{name=\"modular-armor\",count=1}} \
             e.insert{{name=\"solar-panel-equipment\",count=40}} e.insert{{name=\"battery-equipment\",count=2}} \
             e.insert{{name=\"energy-shield-equipment\",count=1}} e.insert{{name=\"personal-laser-defense-equipment\",count=1}} \
             e.insert{{name=\"exoskeleton-equipment\",count=1}} rcon.print(1)"
        ))
        .await?;
    let r = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("arm with a grid: {r}");
    let grid = &r["grids"][0];
    check_eq!(
        "defense/grid",
        r["equipped"]["armor"],
        json!("modular-armor"),
        "the armor with a grid is worn"
    );
    let fitted = server
        .lua(&format!(
            "local e={E} local g=e.get_inventory(defines.inventory.character_armor)[1].grid local by={{}} for _,q in ipairs(g.equipment) do by[q.name]=(by[q.name] or 0)+1 end \
             local main=e.get_main_inventory() \
             rcon.print(helpers.table_to_json({{by=by, solar_left=main.get_item_count(\"solar-panel-equipment\"), shield=g.max_shield, w=g.width, h=g.height, free=(function() local u=0 for _,q in ipairs(g.equipment) do u=u+q.shape.width*q.shape.height end return g.width*g.height-u end)()}}))"
        ))
        .await?;
    let f: Value = serde_json::from_str(&fitted).map_err(|e| format!("{e}: {fitted}"))?;
    println!("grid in the game: {f}");
    for name in [
        "energy-shield-equipment",
        "personal-laser-defense-equipment",
        "exoskeleton-equipment",
        "battery-equipment",
    ] {
        check!(
            "defense/grid",
            f["by"][name].as_i64().unwrap_or(0) >= 1,
            "{name} is in the grid even though solar panels were offered first: {f}"
        );
    }
    check!(
        "defense/grid",
        f["by"]["solar-panel-equipment"].as_i64().unwrap_or(0) >= 1
            && f["solar_left"].as_i64().unwrap_or(0) > 0,
        "solar panels fit up to the grid's room and the rest stay in the pack: {f}"
    );
    check!(
        "defense/grid",
        f["shield"].as_f64().unwrap_or(0.0) > 0.0,
        "the shield is real: {f}"
    );
    // What the tool says is what the grid holds.
    let said: Vec<String> = grid["grid"]["equipment"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    check!(
        "defense/grid",
        said.iter()
            .any(|s| s.starts_with("energy-shield-equipment x1"))
            && said
                .iter()
                .any(|s| s.starts_with("personal-laser-defense-equipment x1")),
        "the result names the equipment in the grid: {said:?}"
    );
    check!(
        "defense/grid",
        grid["did_not_fit"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v == "solar-panel-equipment")),
        "what didn't fit is said: {grid}"
    );
    check!(
        "defense/grid",
        grid["grid"]["free_cells"] == json!(f["free"]),
        "free cells agree with the game: {grid} vs {f}"
    );
    // observe shows the grid too.
    let o = tool(feed, "observe", json!({"radius": 8})).await?;
    check!(
        "defense/grid",
        o["engineer"]["equipment"]["armor"] == json!("modular-armor")
            && o["engineer"]["equipment"]["grid"]["equipment"]
                .as_array()
                .is_some_and(|a| !a.is_empty()),
        "observe lists the worn armor and its grid: {}",
        o["engineer"]["equipment"]
    );
    let s = tool(feed, "defense", json!({})).await?;
    check!(
        "defense/status",
        s["worn"]["armor"] == json!("modular-armor") && s["turrets"]["mine"] == json!(0),
        "status: {s}"
    );
    Ok(())
}

/// Lignumis: its natives are not named like biters, and the engineer still notices them.
/// The chest of the owner's live test (mech armor, far more equipment than fits, four of each gun).
pub(super) const LOADOUT: &str = "{{'mech-armor',1},{'fusion-reactor-equipment',80},{'solar-panel-equipment',40},{'battery-mk3-equipment',80},\
    {'energy-shield-mk2-equipment',60},{'personal-laser-defense-equipment',20},{'exoskeleton-equipment',20},{'personal-roboport-mk2-equipment',20},\
    {'belt-immunity-equipment',20},{'combat-shotgun',4},{'submachine-gun',4},{'rocket-launcher',4},{'uranium-rounds-magazine',500},\
    {'piercing-shotgun-shell',500},{'explosive-rocket',500},{'cluster-grenade',100},{'destroyer-capsule',100},{'gun-turret',100},{'construction-robot',50}}";

pub(super) const GEAR: &str = "local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local w=e.get_inventory(defines.inventory.character_armor)[1] \
    local grid={} local gen,shield=0,0 if w.valid_for_read and w.grid then for _,q in ipairs(w.grid.equipment) do grid[q.name]=(grid[q.name] or 0)+1 end shield=w.grid.max_shield end \
    local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) local guns={} \
    for i=1,#g do if g[i].valid_for_read then guns[g[i].name]=a[i].valid_for_read and a[i].name or 'none' end end \
    rcon.print(helpers.table_to_json({armor=w.valid_for_read and w.name or 'none',grid=grid,shield=shield,guns=guns,rockets=e.get_item_count('explosive-rocket'), \
    chest_reactors=storage.loadout_chest.get_item_count('fusion-reactor-equipment'),chest_belts=storage.loadout_chest.get_item_count('belt-immunity-equipment'), \
    chest_mags=storage.loadout_chest.get_item_count('uranium-rounds-magazine')}))";

pub(super) async fn armed_from_chest(server: &Server, feed: &mut Feed) -> R<Value> {
    feed.events.clear();
    let started = tool(feed, "defense", json!({"action": "arm"})).await?;
    check!(
        "defense/loadout",
        started["fetching"]
            .as_array()
            .is_some_and(|a| !a.is_empty()),
        "arm fetches from the chest itself: {started}"
    );
    for _ in 0..600 {
        feed.poll().await?;
        if let Some(done) = feed.of("job_done").first() {
            let report = done["data"]["result"].clone();
            println!("arm from the chest: {report}");
            check!(
                "defense/loadout",
                report["skipped"].is_null(),
                "nothing was skipped: {report}"
            );
            let state: Value = server.lua_json(GEAR).await?;
            println!("loadout in the game: {state}");
            let mut state = state;
            state["power"] = tool(feed, "defense", json!({})).await?["worn"]["grid"].clone();
            println!("loadout power: {}", state["power"]);
            return Ok(state);
        }
        check!(
            "defense/loadout",
            feed.of("job_failed").is_empty(),
            "the job failed: {}",
            feed.kinds()
        );
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    Err("defense/loadout: arm never finished".into())
}

pub(super) fn check_grid(state: &Value) -> R<()> {
    let n = |name: &str| state["grid"][name].as_i64().unwrap_or(0);
    check_eq!(
        "defense/loadout",
        state["armor"],
        json!("mech-armor"),
        "{state}"
    );
    check!(
        "defense/loadout",
        n("fusion-reactor-equipment") >= 1,
        "a generator is in: {state}"
    );
    check!(
        "defense/loadout",
        n("belt-immunity-equipment") <= 1,
        "one belt immunity at most: {state}"
    );
    check!(
        "defense/loadout",
        n("battery-mk3-equipment") <= 4,
        "a few batteries only: {state}"
    );
    for name in [
        "energy-shield-mk2-equipment",
        "personal-laser-defense-equipment",
        "exoskeleton-equipment",
        "personal-roboport-mk2-equipment",
    ] {
        check!("defense/loadout", n(name) >= 1, "{name} is fitted: {state}");
    }
    // The power rule: generation just over what is drawn all the time (not every peak at once), and no cell left empty.
    let p = |k: &str| state["power"][k].as_f64().unwrap_or(f64::NAN);
    let ratio = p("generation_kw") / p("sustained_kw");
    check!(
        "defense/loadout",
        (1.1..=1.6).contains(&ratio) && p("free_cells") == 0.0 && p("burst_kw") > p("sustained_kw"),
        "generation {ratio:.2} times the sustained draw, no empty cell: {}",
        state["power"]
    );
    Ok(())
}

/// `arm` with nothing in hand and the owner's chest beside it takes the loadout itself; then the live test's bad grid is put right.
pub(super) async fn loadout(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-loadout"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.speed=5 rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.insert{{name='pistol',count=1}} e.insert{{name='firearm-magazine',count=2}} \
             local c=s.create_entity{{name='steel-chest',position={{1.5,1.5}},force=e.force}} for _,i in ipairs({LOADOUT}) do assert(c.insert{{name=i[1],count=i[2]}}==i[2],i[1]) end \
             storage.loadout_chest=c rcon.print(1)"
        ))
        .await?;
    ping_at(server, 1.5, 1.5).await?;
    let state = armed_from_chest(server, &mut feed).await?;
    check_grid(&state)?;
    check!(
        "defense/loadout",
        state["guns"]["combat-shotgun"] == json!("piercing-shotgun-shell")
            && state["guns"]["submachine-gun"] == json!("uranium-rounds-magazine")
            && !state["guns"]["rocket-launcher"].is_null()
            && state["rockets"].as_i64().unwrap_or(0) > 0,
        "the three weapons with their ammo: {state}"
    );
    check!(
        "defense/loadout",
        state["chest_reactors"].as_i64().unwrap_or(0) >= 70
            && state["chest_belts"].as_i64().unwrap_or(0) >= 19
            && state["chest_mags"].as_i64().unwrap_or(0) >= 200,
        "the chest keeps the rest: {state}"
    );
    // Away from the chest the rocket launcher is loaded too (the kit does it).
    server
        .lua(&format!("local e={E} e.teleport({{40,40}}) rcon.print(1)"))
        .await?;
    set_kit(server, true).await?;
    server
        .until(
            "the rocket launcher loaded away from buildings",
            60.0,
            async || {
                let s: Value = server.lua_json(GEAR).await?;
                Ok((s["guns"]["rocket-launcher"] == json!("explosive-rocket")).then_some(()))
            },
        )
        .await?;
    set_kit(server, false).await?;

    // The grid of the live test, the chest 20 tiles away: the extra belt immunity and batteries come out, the reactor goes in.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.teleport({{21,1}}) e.get_inventory(defines.inventory.character_armor).insert{{name='mech-armor'}} \
             local g=e.get_inventory(defines.inventory.character_armor)[1].grid \
             for _=1,10 do assert(g.put{{name='belt-immunity-equipment'}}) end for _=1,20 do assert(g.put{{name='battery-mk3-equipment'}}) end \
             assert(g.put{{name='energy-shield-mk2-equipment'}}) assert(g.put{{name='exoskeleton-equipment'}}) rcon.print(1)"
        ))
        .await?;
    let state = armed_from_chest(server, &mut feed).await?;
    check_grid(&state)?;
    check!(
        "defense/loadout",
        state["shield"].as_f64().unwrap_or(0.0) > 0.0,
        "{state}"
    );
    // Armor merely handed over is put on (the old grid's equipment moving across), and `take` of gear wears it and names `arm`.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='modular-armor',count=1}} rcon.print(1)"
        ))
        .await?;
    server
        .until("the handed armor worn", 30.0, async || {
            let s: Value = server.lua_json(GEAR).await?;
            Ok((s["armor"] == json!("modular-armor")).then_some(()))
        })
        .await?;
    server
        .lua(&format!(
            "local e={E} local g=e.get_inventory(defines.inventory.character_armor)[1].grid assert(g.put{{name='solar-panel-equipment'}}) \
             storage.loadout_chest.clear_items_inside() storage.loadout_chest.insert{{name='mech-armor'}} e.teleport({{3,1.5}}) rcon.print(1)"
        ))
        .await?;
    feed.poll().await?;
    let done = feed.count("job_done");
    tool(
        &feed,
        "take",
        json!({"x": 1.5, "y": 1.5, "item": "mech-armor", "count": 1}),
    )
    .await?;
    feed.until(server, "the take job", 60.0, |f| f.count("job_done") > done)
        .await?;
    let taken = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("take armor: {taken}");
    let state: Value = server.lua_json(GEAR).await?;
    let text = taken.to_string();
    check!(
        "defense/loadout",
        state["armor"] == json!("mech-armor")
            && state["grid"]["solar-panel-equipment"] == json!(1)
            && text.contains("call defense arm"),
        "taken armor is worn with the equipment moved, and arm is named: {taken} {state}"
    );

    // A vehicle's grid (a tank beside it) is packed by the same rule.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{40,40}}) s.create_entity{{name='tank',position={{44,40}},force=e.force}} \
             for _,i in ipairs({{{{'fusion-reactor-equipment',4}},{{'personal-laser-defense-equipment',20}},{{'energy-shield-mk2-equipment',20}},{{'battery-mk3-equipment',6}},{{'solar-panel-equipment',40}}}}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)"
        ))
        .await?;
    let armed = tool(&feed, "defense", json!({"action": "arm"})).await?;
    let tank = armed["grids"]
        .as_array()
        .and_then(|a| {
            a.iter()
                .find(|g| g["of"].as_str().is_some_and(|of| of.starts_with("tank")))
        })
        .map(|g| g["grid"].clone())
        .unwrap_or_default();
    println!("tank grid: {tank}");
    // (48 cells: one reactor is already more than they can use, so it is the count that says no generation is wasted.)
    let has = |name: &str| tank["equipment"].to_string().contains(name);
    check!(
        "defense/loadout",
        tank["free_cells"] == json!(0)
            && has("fusion-reactor-equipment x1")
            && has("personal-laser-defense-equipment")
            && has("energy-shield-mk2-equipment"),
        "the tank's grid: one reactor, lasers and shields, no empty cell: {tank}"
    );

    // A tesla gun is an area gun that is safe (chain lightning hurts no friend, no blast to keep clear of): against a clump in its reach
    // it is the gun in hand, with buildings of ours beside the clump too.
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end e.clear_items_inside() e.teleport({{40,40}}) e.insert{{name='submachine-gun',count=1}} e.insert{{name='piercing-rounds-magazine',count=50}} e.insert{{name='teslagun',count=1}} e.insert{{name='tesla-ammo',count=20}} \
             s.create_entity{{name='stone-wall',position={{46,40}},force='player'}} for i=1,5 do local u=s.create_entity{{name='medium-biter',position={{e.position.x+7+(i%3)*0.8,e.position.y+(i%2)}},force='enemy'}} u.disabled_by_script=true end rcon.print(1)"))
        .await?;
    let pick = modl(server, "local K=mod('kit') local r=storage.engineers[0] local e=r.entity mod('engineer').select_gun(r) local list=K.slot_roles(e) local o={} for _,s in ipairs(list) do o[#o+1]=s.gun..':'..tostring(s.area) end rcon.print(e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index].name..' | '..table.concat(o,','))").await?;
    println!("loadout tesla: {}", pick.trim());
    check!(
        "defense/loadout",
        pick.trim().starts_with("teslagun") && pick.contains("teslagun:true"),
        "against a clump the tesla gun is in hand and counts as area, a wall of ours beside them: {pick}"
    );
    // Probe (mech armor flight): what the API says, and whether a script character walks over water in it.
    let fly = server
        .lua(&format!("local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{200,200}}) \
             local t={{}} for x=206,226 do for y=190,210 do t[#t+1]={{name='water',position={{x,y}}}} end end s.set_tiles(t) \
             local names={{}} for n,p in pairs(prototypes.get_item_filtered{{{{filter='type',type='armor'}}}}) do local ok,f=pcall(function() return p.provides_flight end) if ok and f then names[#names+1]=n end end \
             rcon.print('flight armors: '..table.concat(names,',')..' | character flying mask: '..serpent.line(prototypes.entity.character.flying_collision_mask)..' speed '..tostring(prototypes.entity.character.flying_speed))"))
        .await?;
    println!("loadout flight: {}", fly.trim());
    let armor = fly
        .split('|')
        .next()
        .unwrap_or("")
        .replace("flight armors:", "")
        .trim()
        .split(',')
        .next()
        .unwrap_or("")
        .to_string();
    if !armor.is_empty() {
        server
            .lua(&format!("local e={E} e.get_inventory(defines.inventory.character_armor).insert{{name='{armor}'}} local g=e.get_inventory(defines.inventory.character_armor)[1].grid if g then for _,q in ipairs(g.equipment) do if q.max_energy>0 then q.energy=q.max_energy end end end e.walking_state={{walking=true,direction=defines.direction.east}} rcon.print(1)"))
            .await?;
        let mut samples = vec![];
        for _ in 0..8 {
            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            samples.push(server.lua(&format!("local e={E} e.walking_state={{walking=true,direction=defines.direction.east}} rcon.print(math.floor(e.position.x)..' flying='..tostring(e.is_flying)..' h='..tostring(e.flight_height))")).await?.trim().to_string());
        }
        println!("loadout flight walk east over a lake (x 206..226) in {armor}: {samples:?}");
        // In the air nothing takes the flight armor off for one that doesn't fly: that kills. (No vanilla armor outclasses it, so the
        // guard both changes of armor ask is read itself, and `arm` is run with the other in the pack.)
        for _ in 0..100 {
            if server.lua(&format!("local e={E} e.walking_state={{walking=true,direction=defines.direction.east}} rcon.print(tostring(e.is_flying))")).await?.trim() == "true" { break; }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        let air = server
            .mod_lua(&format!("local e={E} local D=mod('defense') e.insert{{name='power-armor-mk2'}} D.arm(storage.engineers[0], {{}}) D.wear_best(storage.engineers[0]) rcon.print(tostring(e.is_flying)..' '..tostring(D.may_wear(e,'power-armor-mk2'))..' '..tostring(D.may_wear(e,'{armor}'))..' '..e.get_inventory(defines.inventory.character_armor)[1].name)"))
            .await?;
        check_eq!(
            "defense/loadout",
            air.trim(),
            format!("true false true {armor}"),
            "airborne, it keeps the flight armor"
        );
        // (On the ground before the armor comes off: taking flight armor off in the air kills the engineer.)
        server.lua(&format!("local e={E} e.walking_state={{walking=false}} e.teleport({{200,200}}) rcon.print(1)")).await?;
        server
            .until("the engineer landing", 30.0, async || {
                Ok((server
                    .lua(&format!("local e={E} rcon.print(tostring(e.is_flying))"))
                    .await?
                    .trim()
                    == "false")
                    .then_some(()))
            })
            .await?;
        let control = server.lua(&format!("local e={E} e.get_inventory(defines.inventory.character_armor).clear() e.teleport({{200,200}}) e.walking_state={{walking=true,direction=defines.direction.east}} rcon.print(1)")).await?;
        let _ = control;
        tokio::time::sleep(std::time::Duration::from_secs(6)).await;
        let plain = server.lua(&format!("local e={E} rcon.print(math.floor(e.position.x)..' flying='..tostring(e.is_flying))")).await?;
        println!("loadout flight control, no armor: {}", plain.trim());
        let path = server.lua(&format!("local s=game.surfaces[1] local e={E} e.teleport({{200,200}}) e.remove_item{{name='power-armor-mk2',count=10}} e.get_inventory(defines.inventory.character_armor)[1].set_stack{{name='{armor}'}} local p=prototypes.entity.character rcon.print('layers '..serpent.line(p.collision_mask)..' flying '..serpent.line(p.flying_collision_mask))")).await?;
        println!("loadout flight masks: {}", path.trim());
        // walk_to over the lake: planned with the flying mask in the charged mech armor, refused (no path) without it.
        server
            .lua(&format!("local e={E} e.teleport({{200,200}}) e.get_inventory(defines.inventory.character_armor)[1].grid.put{{name='battery-equipment'}} for _,q in ipairs(e.get_inventory(defines.inventory.character_armor)[1].grid.equipment) do if q.max_energy>0 then q.energy=q.max_energy end end rcon.print(1)"))
            .await?;
        let done = feed.count("job_done");
        let failed = feed.count("job_failed");
        // (Where it was on the way: a ground path round the lake ends at the same place.)
        server
            .lua(&format!("storage.over=false script.on_nth_tick(2,function() local p=({E}).position if p.x>=207 and p.x<=226 and p.y>=191 and p.y<=210 then storage.over=true end end) rcon.print(1)"))
            .await?;
        let flown = feed
            .game
            .tool("walk_to", json!({"x": 240, "y": 200}))
            .await?;
        if flown.ok {
            feed.until(server, "the walk over the lake", 120.0, |f| {
                f.count("job_done") > done || f.count("job_failed") > failed
            })
            .await?;
        }
        let x = num(server, &format!("local e={E} rcon.print(e.position.x)")).await?;
        let over = server
            .lua("script.on_nth_tick(2,nil) rcon.print(tostring(storage.over))")
            .await?;
        let worn = server
            .lua(&format!("local a=({E}).get_inventory(defines.inventory.character_armor)[1] rcon.print(a.valid_for_read and a.name or 'none')"))
            .await?;
        check!(
            "defense/loadout",
            flown.ok
                && feed.count("job_done") > done
                && x > 235.0
                && over.trim() == "true"
                && worn.trim() == armor,
            "in the charged mech armor walk_to goes over the lake: ok {} x {x}, over the water {over}, wearing {worn} {}",
            flown.ok,
            flown.error
        );
    } else {
        crate::case::skip(
            "loadout: the flight over the lake",
            "no flight armor in this game",
        );
    }
    // The loadout is a set: general / area / priority. With a big enemy at the place armed for and a railgun at hand it is the SMG for the
    // bulk, the rocket launcher with explosive rockets for the clump, the railgun for the big one; with only small biters the long-range
    // heavy gun isn't needed and the shotgun is left out because the SMG covers its job (said why).
    let set = |priority: bool, railgun: bool| {
        format!(
            "local e=game.surfaces[1].find_entities_filtered{{type='character'}}[1] e.teleport({{0,0}}) e.clear_items_inside() for _,c in ipairs({{'bullet','shotgun-shell'}}) do e.force.set_ammo_damage_modifier(c,0) e.force.set_gun_speed_modifier(c,0) end \
             for _,i in ipairs({{{{'submachine-gun',1}},{{'shotgun',1}},{{'rocket-launcher',1}},{{'piercing-rounds-magazine',100}},{{'shotgun-shell',100}},{{'explosive-rocket',50}},{{'rocket',50}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             {rail} storage.arm_priority=storage.arm_priority or {{}} storage.arm_priority[e.unit_number]={prio} \
             local r=mod('gear').roles_by(e,function(n) return e.get_item_count(n)>0 end,function(n) return e.get_item_count(n) end) \
             local function f(i) return i and (i.name..'+'..i.ammo) or 'none' end rcon.print(f(r.general)..' | '..f(r.area)..' | '..f(r.priority)..' | '..f(r.backup)..' | '..table.concat(r.notes,'; '))",
            rail = if railgun {
                "e.insert{name='railgun',count=1} e.insert{name='railgun-ammo',count=50}"
            } else {
                ""
            },
            prio = if priority {
                "{name='behemoth-biter',tick=game.tick}"
            } else {
                "nil"
            }
        )
    };
    // (After the flight walk over the lake the engineer may have died - flight ends over water: test_spawn makes a fresh one, as at the start.)
    let ensure = async |feed: &mut Feed| -> R<()> {
        let alive = num(
            server,
            "rcon.print(#game.surfaces[1].find_entities_filtered{type='character'})",
        )
        .await?;
        if alive < 1.0 {
            println!("loadout: the engineer died after the lake walk, a fresh one is made");
            feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
            feed.poll().await?;
        }
        Ok(())
    };
    ensure(&mut feed).await?;
    let with_big = modl(server, &set(true, true)).await?;
    ensure(&mut feed).await?;
    let small_only = modl(server, &set(false, false)).await?;
    println!("loadout set with a big enemy: {}", with_big.trim());
    println!("loadout set, small biters only: {}", small_only.trim());
    let parts: Vec<&str> = with_big.trim().split(" | ").collect();
    check!(
        "defense/loadout",
        parts.len() >= 4
            && parts[0].starts_with("submachine-gun")
            && parts[1].starts_with("rocket-launcher+explosive-rocket")
            && parts[2].starts_with("railgun"),
        "general SMG, area the launcher with explosive rockets, priority the railgun: {with_big}"
    );
    let small: Vec<&str> = small_only.trim().split(" | ").collect();
    check!(
        "defense/loadout",
        small.len() >= 4
            && small[0].starts_with("submachine-gun")
            && small[1].starts_with("rocket-launcher+explosive-rocket")
            && small[2] == "none"
            && (small[3].starts_with("shotgun")
                || small.get(4).is_some_and(|n| n.contains("shotgun"))),
        "small biters only: SMG, area, no priority gun, the shotgun as the backup or left out with its reason: {small_only}"
    );
    Ok(())
}
