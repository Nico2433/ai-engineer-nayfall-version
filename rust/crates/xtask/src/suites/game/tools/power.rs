//! Power, stuck walking, enemies and what is said when a job starts.
use super::*;

pub(super) async fn power_and_steps(c: &Ctx<'_>) -> R<()> {
    let case = "game/steam";
    // The steps tool's action list is catalog.STEP_ACTIONS (the refusal names it in the catalog's order).
    refused(
        c,
        case,
        "steps",
        json!({"steps":[{"action":"fly"}]}),
        "Step 1: action must be one of walk_to, mine, place, pick_up, insert, take, give$",
    )
    .await?;
    // walk_to onto a building's center ends beside it (no free spot is within a tile of it).
    let before = c.lua(POSITION).await?;
    let center = parsed(&c.lua(r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] local p=s.find_non_colliding_position("assembling-machine-1",{e.position.x+8,e.position.y},16,1,true) local m=s.create_entity{name="assembling-machine-1",position=p,force="player"} rcon.print(helpers.table_to_json(m.position))"###).await?)?;
    c.tool("walk_to", center.clone()).await?;
    let walked = c.wait_for(JOB, 30_000).await?;
    check_eq!(
        "game/walk",
        walked["kind"],
        json!("job_done"),
        "walk to a building's center: {walked}"
    );
    c.lua(&format!(r#"local s=game.surfaces[1] s.find_entities_filtered{{name="assembling-machine-1",position={{{},{}}}}}[1].destroy() s.find_entities_filtered{{type="character"}}[1].teleport({{{}}}) rcon.print(1)"#, center["x"], center["y"], before.trim())).await?;
    let water = &c.tool("find", json!({"name":"water"})).await?["found"][0];
    check!(
        case,
        ["shore", "offshore_pump", "boiler", "steam_engine"]
            .iter()
            .all(|&k| !falsy(&water[k])),
        "shore and a power layout"
    );
    let deep = c.lua(&format!(r###"local s=game.surfaces[1] local w={{{},{}}} local best for _,t in pairs(s.find_tiles_filtered{{position=w,radius=40,collision_mask="water_tile"}}) do local p=t.position if s.count_tiles_filtered{{area={{{{p.x-4,p.y-4}},{{p.x+5,p.y+5}}}},collision_mask="water_tile"}}==81 then best=p break end end rcon.print(best and (best.x..","..best.y) or "")"###,water["position"]["x"],water["position"]["y"])).await?;
    if !deep.trim().is_empty() {
        let (dx, dy) = deep
            .trim()
            .split_once(',')
            .ok_or_else(|| format!("[game/walk] invalid deep position {deep}"))?;
        let target = json!({"x":crate::case::number(dx)+0.5,"y":crate::case::number(dy)+0.5});
        let from = c.lua(POSITION).await?;
        for on in [false, true] {
            c.lua(&format!(r#"__ai-engineer-nayfall__ settings.global["ai-engineer-teleport-when-stuck"] = {{value = {on}}} rcon.print(1)"#)).await?;
            c.tool("walk_to", target.clone()).await?;
            let lake = c.wait_for(JOB, 30_000).await?;
            check_eq!(
                "game/walk",
                lake["kind"],
                json!("job_failed"),
                "walk into lake with teleport {on}: {lake}"
            );
            if !on {
                check_match!(
                    "game/walk",
                    text(&lake["data"]["reason"]),
                    r"No path to .* \(no way there on foot: water, lava, cliffs or buildings in between\)",
                    "lake refusal"
                );
            }
        }
        check_eq!(
            "game/walk",
            c.lua(POSITION).await?.trim(),
            from.trim(),
            "not teleported"
        );
    } else {
        let why = format!("no open water found near {}", water["position"]);
        crate::case::skip("game: walk into the lake", &why);
    }
    silo_keeps_out_of_trash(c).await?;
    stuck_teleport(c).await?;
    c.lua(r###"game.surfaces[1].create_entity{name="crude-oil", position={-40.5,-40.5}, amount=300000} rcon.print(1)"###).await?;
    let oil = c.tool("find", json!({"name":"crude-oil"})).await?;
    check_eq!(
        "game/find",
        oil["found"][0]["name"],
        json!("crude-oil"),
        "find oil as a resource"
    );
    c.lua(r###"for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do for _,i in pairs({{"offshore-pump",1},{"boiler",1},{"steam-engine",1},{"small-electric-pole",1},{"automation-science-pack",10},{"coal",10}}) do e.insert{name=i[1],count=i[2]} end end"###).await?;
    let engine = &water["steam_engine"]["position"];
    let (ex, ey) = (num(&engine["x"]), num(&engine["y"]));
    let vertical = num(&water["steam_engine"]["direction"]) % 2. == 0.;
    let side = |offset: f64| {
        if vertical {
            json!({"x":ex-offset,"y":ey})
        } else {
            json!({"x":ex,"y":ey-offset})
        }
    };
    let lab_at = side(6.);
    let mut steps = Vec::new();
    for (item, k) in [
        ("offshore-pump", "offshore_pump"),
        ("boiler", "boiler"),
        ("steam-engine", "steam_engine"),
    ] {
        let s = &water[k];
        let mut place = with(json!({"action":"place","item":item}), s["position"].clone());
        if let Some(d) = s.get("direction") {
            place["direction"] = d.clone();
        }
        steps.push(place);
    }
    steps.extend([
        with(
            json!({"action":"place","item":"small-electric-pole"}),
            side(3.),
        ),
        with(json!({"action":"place","item":"lab"}), lab_at.clone()),
        with(
            json!({"action":"insert","item":"coal","count":5}),
            water["boiler"]["position"].clone(),
        ),
        with(
            json!({"action":"insert","item":"automation-science-pack"}),
            lab_at,
        ),
    ]);
    c.tool("steps", json!({"steps":steps})).await?;
    done(c, case, 90_000).await?;
    check_eq!(
        case,
        c.tool("research", json!({"technology":"automation"}))
            .await?["current"],
        json!("automation"),
        "automation set"
    );
    sleep(Duration::from_millis(3000)).await;
    let seen = c.tool("observe", json!({"radius":24})).await?;
    let lab = find(&seen["buildings"], "name", "lab");
    check_eq!(
        case,
        lab.map(|v| &v["status"]),
        Some(&json!("working")),
        "the lab runs on steam power"
    );
    check!(
        case,
        lab.is_some_and(|v| !falsy(&v["science"]) && falsy(&v["output"])),
        "the lab's packs are listed as science"
    );
    c.lua(r###"game.forces.player.technologies["automation"].researched=true for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="assembling-machine-1",count=1} end"###).await?;
    c.tool(
        "place",
        json!({"item":"assembling-machine-1","x":ex-3.,"y":ey-3.,"recipe":"iron-gear-wheel"}),
    )
    .await?;
    let assembler = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/place",
        assembler["data"]["result"]["recipe"],
        json!("iron-gear-wheel"),
        "{assembler}"
    );

    c.lua(r###"for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="stone",count=5} end"###).await?;
    let furnaces = inventory_count(c, "stone-furnace").await?;
    c.tool("craft", json!({"recipe":"stone-furnace","count":1}))
        .await?;
    let mut steps = Vec::new();
    for i in 0..=furnaces {
        steps.push(json!({"action":"place","item":"stone-furnace","x":10+i*2,"y":-6}));
    }
    for i in 0..=furnaces {
        steps.push(json!({"action":"insert","item":"coal","count":1,"x":10+i*2,"y":-6}));
    }
    c.tool("steps", json!({"steps":steps.clone()})).await?;
    let multi = done(c, "game/steps", 90_000).await?;
    check_eq!(
        "game/steps",
        multi["data"]["result"]["steps_done"],
        json!(steps.len()),
        "completed steps"
    );
    c.tool("steps",json!({"steps":[{"action":"walk_to","x":8,"y":-9},{"action":"place","item":"stone-furnace","x":10,"y":-6}]})).await?;
    let partial = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/steps",
        partial["kind"],
        json!("job_failed"),
        "partial steps"
    );
    check_match!(
        "game/steps",
        text(&partial["data"]["reason"]),
        r"^Step 2 of 2 failed .*first step is done",
        "reports progress"
    );
    c.tool("walk_to", json!({"x":50,"y":50})).await?;
    check!(
        "game/stop",
        !falsy(&c.tool("stop", json!({})).await?["stopped"]),
        "job stopped"
    );
    let remind = c
        .tool("remind_me", json!({"seconds":10,"note":"check furnaces"}))
        .await?;
    check_eq!(
        "game/reminder",
        remind["remind_in_seconds"],
        json!(10),
        "reminder set"
    );
    let reminder = c.wait_for(&["reminder"], 30_000).await?;
    check_eq!(
        "game/reminder",
        reminder["data"]["note"],
        json!("check furnaces"),
        "reminder arrived"
    );
    check!(
        "game/inventory",
        num(&c.tool("inventory", json!({})).await?["free_slots"]) > 0.,
        "free slots"
    );
    Ok(())
}

/// More than a silo's slot holds stays in the pack: its trash slots would take the rest, and robots carry that off.
pub(super) async fn silo_keeps_out_of_trash(c: &Ctx<'_>) -> R<()> {
    let out = c
        .lua(r###"__ai-engineer-nayfall__ local e = game.surfaces[1].find_entities_filtered{type="character"}[1] local s = e.surface
            local silo = s.create_entity{name="rocket-silo", position=s.find_non_colliding_position("rocket-silo", e.position, 120, 1), force=e.force}
            silo.set_recipe("rocket-part") local pack = game.create_inventory(20) pack.insert{name="rocket-fuel", count=150}
            local I = mod("core.inventory") local moved = I.move_items(pack, silo, "rocket-fuel")
            local again = I.move_items(pack, silo, "rocket-fuel") local input = silo.get_inventory(defines.inventory.crafter_input)
            local trash = silo.get_inventory(defines.inventory.rocket_silo_trash)
            rcon.print(helpers.table_to_json({moved=moved, again=again, input=input.get_item_count("rocket-fuel"), trash=trash and trash.get_item_count() or -1,
              left=pack.get_item_count("rocket-fuel")})) pack.destroy() silo.destroy()"###)
        .await?;
    let v = parsed(&out)?;
    println!("silo filled past its slot: {v}");
    check!(
        "game/silo-trash",
        num(&v["moved"]) > 0. && v["input"] == v["moved"],
        "the slot took what it holds: {v}"
    );
    check_eq!(
        "game/silo-trash",
        v["trash"],
        json!(0),
        "nothing in its trash"
    );
    check!(
        "game/silo-trash",
        num(&v["left"]) + num(&v["input"]) == 150.,
        "the rest stays in the pack: {v}"
    );
    Ok(())
}

/// A walk inside another job (an `insert`) with water all round the engineer: with the teleport setting off the job says it is stuck;
/// with it on it goes on and its result says it was carried over by script. (The chest is out of reach from the shore.) The ground is put back.
pub(super) async fn stuck_teleport(c: &Ctx<'_>) -> R<()> {
    c.lua(
        r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] local p=s.find_non_colliding_position("rocket-silo",e.position,120,1) storage.stuck={from=e.position,tiles={}} e.teleport(p) local set={} for x=-6,6 do for y=-6,6 do if math.max(math.abs(x),math.abs(y))>=4 then local at={x=math.floor(p.x)+x,y=math.floor(p.y)+y} storage.stuck.tiles[#storage.stuck.tiles+1]={name=s.get_tile(at.x,at.y).name,position=at} set[#set+1]={name="deepwater",position=at} end end end s.set_tiles(set) local c=s.create_entity{name="iron-chest",position=s.find_non_colliding_position("iron-chest",{p.x+22,p.y},8,1),force="player"} storage.stuck.chest=c e.insert{name="coal",count=10} rcon.print(c.position.x..","..c.position.y)"###,
    )
    .await?;
    let at = c
        .lua(r#"local p=storage.stuck.chest.position rcon.print(p.x..","..p.y)"#)
        .await?;
    let (x, y) = at
        .trim()
        .split_once(',')
        .ok_or_else(|| format!("[game/stuck] invalid chest position {at}"))?;
    let args = json!({"x": crate::case::number(x), "y": crate::case::number(y), "item": "coal", "count": 5});
    for on in [false, true] {
        c.lua(&format!(r#"__ai-engineer-nayfall__ settings.global["ai-engineer-teleport-when-stuck"] = {{value = {on}}} rcon.print(1)"#)).await?;
        c.tool("insert", args.clone()).await?;
        let end = c.wait_for(JOB, 60_000).await?;
        check_eq!(
            "game/stuck",
            end["kind"],
            json!(if on { "job_done" } else { "job_failed" }),
            "an insert across water with teleport {on}: {end}"
        );
        let said = if on {
            &end["data"]["result"]["by_script"]
        } else {
            &end["data"]["reason"]
        };
        check_match!(
            "game/stuck",
            text(said),
            if on {
                r"^teleported \d+ tiles when stuck"
            } else {
                r"^Stuck"
            },
            "what it says with teleport {on}: {end}"
        );
    }
    c.lua(r###"local k=storage.stuck game.surfaces[1].set_tiles(k.tiles) k.chest.destroy() game.surfaces[1].find_entities_filtered{type="character"}[1].teleport(k.from) storage.stuck=nil rcon.print(1)"###).await?;
    Ok(())
}

pub(super) async fn enemies(c: &Ctx<'_>) -> R<()> {
    let case = "game/enemies";
    c.lua(r###"local c=game.surfaces[1].find_entities_filtered{type="character"}[1] storage.test_biter=game.surfaces[1].create_entity{name="small-biter",position={c.position.x+8,c.position.y},force="enemy"}"###).await?;
    let enemies = &c.tool("observe", json!({"radius":16})).await?["enemies"];
    check_eq!(case, enemies["biters"], json!(1), "biter count");
    check!(
        case,
        (6. ..=9.).contains(&num(&enemies["distance"])),
        "distance from the engineer"
    );
    check_match!(case, text(&enemies["threat"]), "^close", "close biter");
    c.lua(r###"local c=game.surfaces[1].find_entities_filtered{type="character"}[1] storage.test_nest=game.surfaces[1].create_entity{name="biter-spawner",position={c.position.x-100,c.position.y},force="enemy"}"###).await?;
    let nest = &c
        .tool("find", json!({"name":"biter-spawner","limit":1}))
        .await?["found"][0];
    // (Armed, the walk is no sure death: it goes, and says which nest it ends by and what comes out of it.)
    let near = c
        .tool(
            "walk_to",
            json!({"x":num(&nest["position"]["x"])+10.,"y":nest["position"]["y"]}),
        )
        .await?;
    check_match!(
        case,
        text(&near["warning"]),
        r"nests whose units aren't out yet \(biter-spawner, which sends [a-z-]*biter\)",
        "what a walk that ends by a nest says"
    );
    c.tool("stop", json!({})).await?;
    c.lua(r#"storage.test_nest.destroy()"#).await?;
    check_match!(
        case,
        text(&nest["threat"]),
        "^far",
        "find labels enemies, and 100 tiles is far"
    );
    let deadline = Instant::now() + Duration::from_millis(20_000);
    let valid = r#"rcon.print(storage.test_biter.valid)"#;
    while c.lua(valid).await?.trim() == "true" && Instant::now() < deadline {
        sleep(Duration::from_millis(250)).await;
    }
    check_eq!(
        case,
        c.lua(valid).await?.trim(),
        "false",
        "the engineer killed the biter"
    );
    c.tool("mine", json!({"name":"wood","count":200})).await?;
    sleep(Duration::from_millis(1000)).await;
    c.lua(r###"local c=game.surfaces[1].find_entities_filtered{type="character"}[1] storage.test_biter=game.surfaces[1].create_entity{name="small-biter",position={c.position.x+20,c.position.y},force="enemy"} storage.test_biter.disabled_by_script=true"###).await?;
    let fled = c.wait_for(JOB, 30_000).await?;
    check_match!(
        case,
        fled["data"].to_string(),
        "biters came within",
        "mining stops for a biter nearby"
    );
    c.lua(r#"if storage.test_biter.valid then storage.test_biter.destroy() end"#)
        .await?;
    Ok(())
}

/// The app ends a turn on `started` as text and on nothing else, so every tool the catalog marks as able to start a job says it
/// whenever one is running after its call. A new job tool needs a sample here.
/// Run last: it leaves jobs and events behind in the shared world.
pub(in super::super::super) async fn started_is_said(c: &Ctx<'_>) -> R<()> {
    let case = "game/started";
    // (tool, args, whether it must start a job here: None, either way)
    let samples: &[(&str, Value, Option<bool>)] = &[
        ("walk_to", json!({"x": 40, "y": 40}), Some(true)),
        ("come_to_me", json!({"player": "Pal"}), Some(true)),
        ("follow_me", json!({"player": "Pal"}), Some(true)),
        ("mine", json!({"name": "wood", "count": 50}), Some(true)),
        (
            "place",
            json!({"item": "wooden-chest", "x": 6, "y": 6}),
            None,
        ),
        ("pick_up", json!({"x": 6, "y": 6}), None),
        (
            "insert",
            json!({"x": 6, "y": 6, "item": "coal", "count": 1}),
            None,
        ),
        (
            "take",
            json!({"x": 6, "y": 6, "item": "coal", "count": 1}),
            None,
        ),
        (
            "give",
            json!({"item": "coal", "count": 1, "player": "Pal"}),
            Some(true),
        ),
        ("recover_corpse", json!({"forget": true}), Some(false)),
        (
            "steps",
            json!({"steps": [{"action": "walk_to", "x": 40, "y": 40}]}),
            Some(true),
        ),
        ("build_ghosts", json!({}), None),
        ("defense", json!({"action": "arm"}), None),
        (
            "defense",
            json!({"action": "artillery", "mode": "auto"}),
            Some(false),
        ),
        ("fortify", json!({"x": 10, "y": 10}), None),
        ("clear", json!({}), None),
        ("drive", json!({"leave": true}), Some(false)),
        ("blueprint", json!({"action": "list"}), Some(false)),
        ("deconstruct", json!({"action": "clear"}), None),
        ("travel", json!({"to": "nauvis"}), None),
    ];
    for tool in crate::suites::util::expected_catalog()?
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["job"] == true || t["job_actions"].is_array())
    {
        check!(
            case,
            samples.iter().any(|(name, ..)| tool["name"] == *name),
            "no sample call for the job tool {}",
            tool["name"]
        );
    }
    // Healthy and left alone: what earlier cases did to the engineer or left on the map is not what this one is about.
    c.server
        .mod_lua("for _, x in ipairs(game.surfaces[1].find_entities_filtered{force = 'enemy'}) do x.destroy() end local e = storage.engineers[0].entity e.health = e.max_health rcon.print(1)")
        .await?;
    // (Someone to go to, far enough off that going is a job: no real player exists here, and a made-up one is nobody's owner, so
    // everyone may talk to the engineer meanwhile.)
    c.server
        .mod_lua("settings.global['ai-engineer-access'] = {value = 'everyone'} local e = storage.engineers[0].entity e.insert{name = 'coal', count = 5} storage.test_players = storage.test_players or {} storage.test_players[88] = {index = 88, name = 'Pal', connected = true, valid = true, surface = e.surface, force = e.force, position = {x = e.position.x + 40, y = e.position.y}} rcon.print(1)")
        .await?;
    for (name, args, must) in samples {
        c.tool("stop", json!({})).await?;
        let r = c.game.tool(name, args.clone()).await?;
        let said = r.ok && r.result["started"].is_string();
        if let Some(must) = must {
            check_eq!(case, said, *must, "{name} {args}: {} {}", r.result, r.error);
        }
        if r.ok && !said {
            let seen = c.tool("observe", json!({"radius": 8})).await?;
            check!(
                case,
                seen["engineer"].get("job").is_none_or(falsy),
                "{name} {args} left a job running and didn't say `started`: {}",
                r.result
            );
        }
    }
    // Asked again while it runs, the same mine says it is still the job being waited for.
    c.tool("stop", json!({})).await?;
    let args = json!({"name": "wood", "count": 50});
    c.tool("mine", args.clone()).await?;
    let again = c.tool("mine", args).await?;
    check!(
        case,
        again["already_running"] == true && again["started"].is_string(),
        "{again}"
    );
    c.tool("stop", json!({})).await?;
    c.server
        .mod_lua("storage.test_players[88] = nil settings.global['ai-engineer-access'] = {value = 'owner'} rcon.print(1)")
        .await?;
    Ok(())
}
