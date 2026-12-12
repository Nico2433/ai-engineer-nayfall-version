//! Defense: the `defense`, `fortify` and `drive` tools on flat Nauvis ground. `arm` equips and fills an armor's grid with what it
//! really fits; `fortify` puts turrets exactly on the asked ring, loaded, with walls outside, and a wave of biters dies on it; the
//! ammo upkeep reloads a drained turret (and says so when it can't get ammo); artillery switches mode and a manual flare makes it fire;
//! a car and a spidertron take the engineer 60+ tiles around a lake and it gets out when asked. `CASE=arm,fortify,biters,upkeep,
//! artillery,vehicle` runs some (the later ones need the earlier fortify).
use super::util::{Feed, flat, modj, modl};
use crate::case::number;
use crate::harness::{Session, with_session};
use crate::planets;
use crate::server::{Server, StartOptions};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_session("defense", async |session: &Session| {
        session.server(StartOptions::port(34442), body).await?;
        if wanted("lignumis") {
            session
                .server(planets::options("lignumis", 34444)?, lignumis)
                .await?;
        }
        Ok(())
    })
    .await
}

const E: &str = "game.surfaces[1].find_entities_filtered{type=\"character\"}[1]";

fn wanted(case: &str) -> bool {
    match std::env::var("CASE") {
        Ok(v) if !v.is_empty() => v.split(',').any(|c| c.trim() == case),
        _ => true,
    }
}

async fn num(server: &Server, code: &str) -> R<f64> {
    Ok(number(&server.lua(code).await?))
}

async fn tool(feed: &Feed, name: &str, args: Value) -> R<Value> {
    let r = feed.game.tool(name, args).await?;
    if !r.ok {
        return Err(format!("{name} failed: {}", r.error));
    }
    Ok(r.result)
}

async fn body(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-test"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.speed=5 rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;

    if std::env::var("CASE").is_ok_and(|c| c == "probe") {
        for item in ["explosive-rocket", "artillery-shell", "firearm-magazine"] {
            let text = server
                .mod_lua(&format!(
                    "local it=prototypes.item['{item}'] local at=it.get_ammo_type('player') local out={{}} out[1]=serpent.line(at.action,{{nocode=true,maxlevel=9}}) \
                     local function names(a,acc) acc=acc or {{}} if type(a)=='table' then for k,v in pairs(a) do if (k=='projectile' or k=='entity_name') and type(v)=='string' then acc[v]=true end names(v,acc) end end return acc end \
                     for n in pairs(names(at.action)) do local p=prototypes.entity[n] if p then out[#out+1]=n..' type='..p.type..' attack_result='..serpent.line(p.attack_result,{{nocode=true,maxlevel=9}})..' final='..serpent.line(p.final_attack_result,{{nocode=true,maxlevel=9}}) end end \
                     rcon.print(table.concat(out,'\\n'))"
                ))
                .await?;
            println!(
                "PROBE {item}: {}",
                text.chars().take(3500).collect::<String>()
            );
        }
        return Ok(());
    }
    if wanted("arm") {
        arm(server, &mut feed).await?;
    }
    if wanted("fortify") || wanted("biters") || wanted("upkeep") {
        fortify(server, &mut feed).await?;
    }
    if wanted("counters") {
        counters(server, &mut feed).await?;
    }
    if wanted("artillery") {
        artillery(server, &mut feed).await?;
    }
    if wanted("vehicle") {
        vehicle(server, &mut feed).await?;
    }
    if wanted("attacked") {
        attacked(server, &mut feed).await?;
    }
    Ok(())
}

/// `arm`: the best gun, ammo and armor held go on; modular armor's grid is filled with what fits and nothing is claimed that isn't
/// in it; observe shows the same grid.
async fn arm(server: &Server, feed: &mut Feed) -> R<()> {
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

/// `fortify`, the wave, and the upkeep.
async fn fortify(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() \
             e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=200}} \
             e.insert{{name=\"gun-turret\",count=4}} e.insert{{name=\"stone-wall\",count=30}} rcon.print(1)"
        ))
        .await?;
    let started = tool(
        feed,
        "fortify",
        json!({"x": 60, "y": 40, "radius": 10, "turrets": 4, "walls": true}),
    )
    .await?;
    println!("fortify: {started}");
    check!(
        "defense/fortify",
        started["center"]["x"].as_f64() == Some(60.0)
            && started["center"]["y"].as_f64() == Some(40.0),
        "the center is the requested one: {}",
        started["center"]
    );
    check_eq!(
        "defense/fortify",
        started["radius"],
        json!(10),
        "and so is the radius"
    );
    feed.until(server, "the fortify job", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > 0
    })
    .await?;
    check_eq!(
        "defense/fortify",
        feed.count("job_failed"),
        0,
        "it didn't fail: {}",
        feed.kinds()
    );
    let done = feed
        .of("job_done")
        .last()
        .cloned()
        .cloned()
        .unwrap_or_default();
    println!("fortify done: {}", done["data"]);
    let result = &done["data"]["result"];
    check_eq!(
        "defense/fortify",
        result["placed"]["turret"],
        json!(4),
        "four turrets placed"
    );
    check_eq!(
        "defense/fortify",
        result["turrets_loaded"],
        json!(4),
        "each loaded"
    );
    check!(
        "defense/fortify",
        result["placed"]["wall"].as_i64().unwrap_or(0) > 0,
        "walls placed: {result}"
    );
    let geo = server
        .lua_json(
            "local s=game.surfaces[1] local out={turrets={},walls={}} \
             for _,t in pairs(s.find_entities_filtered{type=\"ammo-turret\"}) do out.turrets[#out.turrets+1]={d=math.sqrt((t.position.x-60)^2+(t.position.y-40)^2),ammo=t.get_inventory(defines.inventory.turret_ammo).get_item_count()} end \
             for _,w in pairs(s.find_entities_filtered{type=\"wall\"}) do out.walls[#out.walls+1]=math.sqrt((w.position.x-60)^2+(w.position.y-40)^2) end \
             rcon.print(helpers.table_to_json(out))",
        )
        .await?;
    println!("geometry: {geo}");
    let turrets = geo["turrets"].as_array().cloned().unwrap_or_default();
    check_eq!("defense/ring", turrets.len(), 4, "four turrets stand");
    for t in &turrets {
        let d = t["d"].as_f64().unwrap_or(0.0);
        check!(
            "defense/ring",
            (d - 10.0).abs() <= 1.5,
            "a turret at {d:.1} tiles from the asked center: the radius was 10"
        );
        check!(
            "defense/ring",
            t["ammo"].as_i64().unwrap_or(0) >= 10,
            "loaded with 10 magazines: {t}"
        );
    }
    for w in geo["walls"].as_array().into_iter().flatten() {
        let d = w.as_f64().unwrap_or(0.0);
        check!(
            "defense/ring",
            d >= 10.0 && d <= 15.5,
            "a wall at {d:.1} tiles: outside the turrets, never past the radius plus the gap"
        );
    }
    let st = tool(feed, "defense", json!({})).await?;
    check_eq!(
        "defense/status",
        st["turrets"]["mine"],
        json!(4),
        "status counts the engineer's own turrets: {st}"
    );

    if wanted("biters") {
        biters(server, feed).await?;
    }
    if wanted("upkeep") {
        upkeep(server, feed).await?;
    }
    Ok(())
}

/// A wave of small biters sent at the ring dies; the turrets stand; the app is told once.
async fn biters(server: &Server, feed: &mut Feed) -> R<()> {
    let before = feed.count("base_attacked");
    server
        .lua(
            "local s=game.surfaces[1] game.forces.enemy.set_friend(game.forces.player,false) \
             local g=s.create_unit_group{position={100,40},force=\"enemy\"} \
             for i=1,8 do local u=s.create_entity{name=\"small-biter\",position={98+i%3,38+i},force=\"enemy\"} g.add_member(u) end \
             g.set_command{type=defines.command.attack_area,destination={60,40},radius=25,distraction=defines.distraction.by_enemy} \
             rcon.print(#g.members)",
        )
        .await?;
    // A bite on a turret: the damage event (only enemy damage counts) is what tells the app.
    server
        .lua("local t=game.surfaces[1].find_entities_filtered{type=\"ammo-turret\"}[1] t.damage(5,game.forces.enemy,\"physical\") rcon.print(1)")
        .await?;
    server
        .until("the wave dead", 120.0, async || {
            let n = num(
                server,
                "rcon.print(game.surfaces[1].count_entities_filtered{name=\"small-biter\"})",
            )
            .await?;
            Ok((n == 0.0).then_some(()))
        })
        .await?;
    feed.poll().await?;
    let turrets = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{type=\"ammo-turret\"})",
    )
    .await?;
    check_eq!(
        "defense/biters",
        turrets,
        4.0,
        "all four turrets survived the wave"
    );
    let walls = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{type=\"wall\"})",
    )
    .await?;
    check!("defense/biters", walls > 0.0, "the walls stand");
    let alive = num(
        server,
        &format!("local e={E} rcon.print(e and e.valid and 1 or 0)"),
    )
    .await?;
    check_eq!("defense/biters", alive, 1.0, "the engineer lives");
    check_eq!(
        "defense/event",
        feed.count("base_attacked"),
        before + 1,
        "one base_attacked, not one per bite: {}",
        feed.kinds()
    );
    let ev = feed
        .of("base_attacked")
        .last()
        .cloned()
        .cloned()
        .unwrap_or_default();
    println!("base_attacked: {}", ev["data"]);
    check_eq!(
        "defense/event",
        ev["data"]["turrets"],
        json!(4),
        "it says how many turrets stand"
    );
    check_eq!(
        "defense/event",
        ev["data"]["armed"],
        json!(true),
        "and that the engineer is armed"
    );
    check!(
        "defense/event",
        ev["data"]["position"]["x"].is_number(),
        "and where: {}",
        ev["data"]
    );
    Ok(())
}

/// A drained turret is loaded again by the engineer; with nothing to load it says so once; given plates it makes magazines.
async fn upkeep(server: &Server, feed: &mut Feed) -> R<()> {
    let ammo = "local t=game.surfaces[1].find_entities_filtered{type=\"ammo-turret\"}[1] rcon.print(t.get_inventory(defines.inventory.turret_ammo).get_item_count())";
    server
        .lua("local t=game.surfaces[1].find_entities_filtered{type=\"ammo-turret\"}[1] storage.test_turret=t.unit_number t.get_inventory(defines.inventory.turret_ammo).clear() rcon.print(1)")
        .await?;
    check_eq!("defense/upkeep", num(server, ammo).await?, 0.0, "drained");
    server
        .until("the turret loaded again", 120.0, async || {
            Ok((num(server, ammo).await? >= 10.0).then_some(()))
        })
        .await?;
    // No ammo anywhere and no plates: the shortage is said once.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name=\"submachine-gun\",count=1}} \
             game.surfaces[1].find_entities_filtered{{type=\"ammo-turret\"}}[1].get_inventory(defines.inventory.turret_ammo).clear() rcon.print(1)"
        ))
        .await?;
    feed.until(server, "the shortage event", 120.0, |f| {
        f.count("defense_ammo_short") > 0
    })
    .await?;
    let short = feed.of("defense_ammo_short")[0]["data"].clone();
    println!("shortage: {short}");
    check!(
        "defense/short",
        short["turrets_low"].as_i64().unwrap_or(0) >= 1 && short["reason"].is_string(),
        "it says how many and why: {short}"
    );
    let st = tool(feed, "defense", json!({})).await?;
    check!(
        "defense/short",
        st["ammo_shortage"]["turrets_low"].as_i64().unwrap_or(0) >= 1,
        "status carries the shortage: {st}"
    );
    // Iron plates: it crafts magazines and loads.
    server
        .lua(&format!(
            "local e={E} e.insert{{name=\"iron-plate\",count=40}} rcon.print(1)"
        ))
        .await?;
    server
        .until("magazines made and loaded", 180.0, async || {
            Ok((num(server, ammo).await? >= 10.0).then_some(()))
        })
        .await?;
    Ok(())
}

/// Artillery: manual and automatic mode, and a manual flare past the automatic range that really makes the guns fire.
async fn artillery(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.insert{{name=\"artillery-shell\",count=10}} \
             s.request_to_generate_chunks({{300,0}},6) s.force_generate_chunk_requests() \
                          local a=s.create_entity{{name=\"artillery-turret\",position={{-100,100}},force=\"player\"}} \
             a.insert{{name=\"artillery-shell\",count=5}} storage.test_arty=a rcon.print(a.valid)"
        ))
        .await?;
    let none = feed
        .game
        .tool("defense", json!({"action": "artillery", "mode": "fire"}))
        .await?;
    check!(
        "defense/artillery",
        !none.ok && none.error.contains("fire needs x and y"),
        "fire without a target is refused: {}",
        none.error
    );
    let m = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "manual"}),
    )
    .await?;
    println!("manual: {m}");
    check_eq!(
        "defense/artillery",
        m["mode"],
        json!("manual"),
        "mode manual"
    );
    let flag = num(
        server,
        "rcon.print(storage.test_arty.artillery_auto_targeting and 1 or 0)",
    )
    .await?;
    check_eq!(
        "defense/artillery",
        flag,
        0.0,
        "auto targeting is off in the game"
    );
    let (auto, manual) = (
        m["range"]["auto"].as_f64().unwrap_or(0.0),
        m["range"]["manual"].as_f64().unwrap_or(0.0),
    );
    check!(
        "defense/artillery",
        auto > 0.0 && manual > auto,
        "the manual range ({manual}) is longer than the automatic one ({auto})"
    );
    // A nest inside the automatic range: manual mode leaves it alone.
    let near = auto * 0.6;
    let far = (auto + manual) / 2.0;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local n=s.create_entity{{name=\"biter-spawner\",position={{-100+{near:.0},100}},force=\"enemy\"}} n.disabled_by_script=true storage.test_near=n rcon.print(1)"
        ))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(12)).await;
    let shells = num(
        server,
        "rcon.print(storage.test_arty.get_item_count(\"artillery-shell\"))",
    )
    .await?;
    check_eq!(
        "defense/artillery",
        shells,
        5.0,
        "manual mode doesn't fire at a nest in range on its own"
    );
    // Auto: it does.
    let a = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "auto"}),
    )
    .await?;
    check_eq!("defense/artillery", a["mode"], json!("auto"), "mode auto");
    server
        .until("auto mode shelling the near nest", 120.0, async || {
            let n = num(
                server,
                "rcon.print(storage.test_arty.get_item_count(\"artillery-shell\"))",
            )
            .await?;
            Ok((n < 5.0).then_some(()))
        })
        .await?;
    // Manual fire beyond the automatic range.
    tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "manual"}),
    )
    .await?;
    let raw = server
        .lua(&format!(
            "local s=game.surfaces[1] if storage.test_near and storage.test_near.valid then storage.test_near.destroy() end storage.test_arty.insert{{name=\"artillery-shell\",count=10}} \
             local p={{-100+{far:.0},100}} for _,x in pairs(s.find_entities_filtered{{area={{{{p[1]-14,p[2]-14}},{{p[1]+14,p[2]+14}}}},type={{\"tree\",\"simple-entity\",\"cliff\"}}}}) do x.destroy() end \
             local q=s.find_non_colliding_position(\"biter-spawner\",p,20,1) local n=s.create_entity{{name=\"biter-spawner\",position=q,force=\"enemy\"}} n.disabled_by_script=true storage.test_far=n \
             storage.shells_before=storage.test_arty.get_item_count(\"artillery-shell\") rcon.print(helpers.table_to_json({{x=n.position.x,y=n.position.y}}))"
        ))
        .await?;
    let nest: Value = serde_json::from_str(&raw).map_err(|e| format!("far nest: {e}: {raw:?}"))?;
    println!("far nest: {nest}");
    let fired = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": nest["x"], "y": nest["y"]}),
    )
    .await?;
    println!("fire: {fired}");
    check_eq!(
        "defense/artillery",
        fired["flares"],
        json!(1),
        "a flare is placed"
    );
    server
        .until("the manual shot landing", 180.0, async || {
            let v = num(server, "local n=storage.test_far if not n.valid then rcon.print(1) elseif n.health<n.max_health or storage.test_arty.get_item_count(\"artillery-shell\")<storage.shells_before then rcon.print(1) else rcon.print(0) end").await?;
            Ok((v == 1.0).then_some(()))
        })
        .await?;
    let too_far = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": -100.0 + manual + 50.0, "y": 100.0}),
        )
        .await?;
    check_match!(
        "defense/artillery",
        too_far.error,
        "No loaded artillery reaches",
        "a target past the manual range is refused honestly"
    );
    // One call to switch and shell: back to automatic first, then manual with a target does both.
    tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "auto"}),
    )
    .await?;
    let both = tool(
        feed,
        "defense",
        json!({"action": "artillery", "mode": "manual", "x": nest["x"], "y": nest["y"]}),
    )
    .await?;
    println!("manual with a target: {both}");
    check!(
        "defense/artillery",
        both["mode"] == json!("manual")
            && both["flares"] == json!(1)
            && both["mode_now"] == json!("manual"),
        "manual with x, y switches and fires: {both}"
    );
    let flag = num(
        server,
        "rcon.print(storage.test_arty.artillery_auto_targeting and 1 or 0)",
    )
    .await?;
    check_eq!(
        "defense/artillery",
        flag,
        0.0,
        "and the guns are in manual mode in the game"
    );
    Ok(())
}

/// A car and a spidertron take the engineer around a lake to a point 90 tiles away; it gets out when asked.
async fn vehicle(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{-150,-60}}) \
             local t={{}} for x=-110,-100 do for y=-100,-20 do t[#t+1]={{name=\"water\",position={{x,y}}}} end end s.set_tiles(t) \
             local c=s.create_entity{{name=\"car\",position={{-140,-60}},force=\"player\"}} storage.test_car=c \
             e.insert{{name=\"coal\",count=40}} rcon.print(c.valid)"
        ))
        .await?;
    // Past the lake (water x -110..-100, y -100..-20): from x=-140 to x=-70 at y=-60, 70 tiles with a detour round its end.
    let started = tool(feed, "drive", json!({"x": -70, "y": -60, "leave": false})).await?;
    println!("drive: {started}");
    let before = feed.count("job_done") + feed.count("job_failed");
    feed.until(server, "the car arriving", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    let ev = feed.events.last().cloned().unwrap_or_default();
    check_eq!(
        "defense/car",
        feed.of("job_failed").len(),
        0,
        "the drive didn't fail: {ev}"
    );
    println!("car arrived: {}", ev["data"]);
    let pos = server
        .lua_json(&format!(
            "local c=storage.test_car local d=c.get_driver() rcon.print(helpers.table_to_json({{x=c.position.x,y=c.position.y,in_car=(d~=nil),fuel=c.get_fuel_inventory().get_item_count()}}))"
        ))
        .await?;
    println!("car at {pos}");
    let d = ((pos["x"].as_f64().unwrap_or(0.0) + 70.0).powi(2)
        + (pos["y"].as_f64().unwrap_or(0.0) + 60.0).powi(2))
    .sqrt();
    check!(
        "defense/car",
        d <= 5.0,
        "the car stopped {d:.1} tiles from the target"
    );
    check_eq!(
        "defense/car",
        pos["in_car"],
        json!(true),
        "leave false: the engineer is still in it"
    );
    check!(
        "defense/car",
        pos["fuel"].as_i64().unwrap_or(0) > 0,
        "it was fuelled from what the engineer carried: {pos}"
    );
    let o = tool(feed, "observe", json!({"radius": 8})).await?;
    check_eq!(
        "defense/car",
        o["engineer"]["driving"],
        json!("car"),
        "observe says it is driving"
    );
    let left = tool(feed, "drive", json!({"leave": true})).await?;
    check_eq!(
        "defense/car",
        left["left_vehicle"],
        json!(true),
        "got out on request: {left}"
    );
    let in_car = num(
        server,
        &format!("local e={E} rcon.print(e.vehicle and 1 or 0)"),
    )
    .await?;
    check_eq!("defense/car", in_car, 0.0, "it is on foot");

    vehicle_extras(server, feed).await?;

    // The spidertron: straight there over the lake, and it gets out by itself.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.teleport({{-150,-30}}) \
             local sp=s.create_entity{{name=\"spidertron\",position={{-145,-30}},force=\"player\"}} storage.test_spider=sp rcon.print(sp.valid)"
        ))
        .await?;
    let before = feed.count("job_done") + feed.count("job_failed");
    tool(
        feed,
        "drive",
        json!({"x": -60, "y": -30, "vehicle": "spidertron"}),
    )
    .await?;
    feed.until(server, "the spidertron arriving", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    let ev = feed.events.last().cloned().unwrap_or_default();
    println!("spidertron: {}", ev["data"]);
    check_eq!(
        "defense/spider",
        ev["kind"],
        json!("job_done"),
        "the spidertron trip finished: {ev}"
    );
    let p = server
        .lua_json(&format!(
            "local e={E} local c=storage.test_spider rcon.print(helpers.table_to_json({{x=c.position.x,y=c.position.y,in_it=(e.vehicle~=nil)}}))"
        ))
        .await?;
    let d = ((p["x"].as_f64().unwrap_or(0.0) + 60.0).powi(2)
        + (p["y"].as_f64().unwrap_or(0.0) + 30.0).powi(2))
    .sqrt();
    check!(
        "defense/spider",
        d <= 5.0,
        "the spidertron stopped {d:.1} tiles from the target"
    );
    check_eq!(
        "defense/spider",
        p["in_it"],
        json!(false),
        "and the engineer got out (leave defaults to true)"
    );
    Ok(())
}

/// Ammo and armor are chosen by what the enemies near the target really resist and deal (prototype data), and area ammo is never
/// the choice with own buildings in its blast.
async fn counters(server: &Server, feed: &mut Feed) -> R<()> {
    // The arithmetic on made-up enemies and two ammo kinds of known damage: against a flat physical resistance of 8 the explosive
    // 8 beats the physical 10, against explosion resistance 10 at 50% the physical one does.
    let r = modj(
        server,
        "local T=mod('threat') \
             local A={damage={physical=10},radius=0} local B={damage={explosion=8},radius=0} \
             local e1={{resist={physical={decrease=8,percent=0}},weight=1}} local e2={{resist={explosion={decrease=10,percent=0.5}},weight=1}} \
             rcon.print(helpers.table_to_json({a1=T.effective(A,e1),b1=T.effective(B,e1),a2=T.effective(A,e2),b2=T.effective(B,e2)}))",
    )
        .await?;
    check!(
        "defense/counters",
        r["b1"].as_f64() > r["a1"].as_f64() && r["a2"].as_f64() > r["b2"].as_f64(),
        "the better ammo changes with what the enemy resists: {r}"
    );
    // Real enemies far from the engineer: arm reads them from the prototypes and says so in a line.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() \
             e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=50}} e.insert{{name=\"piercing-rounds-magazine\",count=50}} \
             e.insert{{name=\"light-armor\"}} e.insert{{name=\"heavy-armor\"}} \
             for i=1,3 do local u=s.create_entity{{name=\"medium-biter\",position={{-150+i*3,150}},force=\"enemy\"}} u.commandable.set_command{{type=defines.command.stop}} end rcon.print(1)"
        ))
        .await?;
    let r = tool(
        feed,
        "defense",
        json!({"action": "arm", "x": -146, "y": 150}),
    )
    .await?;
    println!("counters: {r}");
    let line = r["reasoning"].as_str().unwrap_or("");
    check_match!(
        "defense/counters",
        line,
        "medium-biter",
        "the enemy is named: {line}"
    );
    check_match!(
        "defense/counters",
        line,
        "piercing-rounds-magazine best",
        "the stronger ammo is chosen: {line}"
    );
    check_eq!(
        "defense/counters",
        r["equipped"]["armor"],
        json!("heavy-armor"),
        "the armor that takes the most off their damage"
    );
    server
        .lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{name=\"medium-biter\"}) do u.destroy() end rcon.print(1)")
        .await?;

    // Friendly fire: own walls from the fortify ring stand near (60,40). Rockets are kept off near them, loaded far from them,
    // and the engineer's gun holds fire there.
    let wall = server
        .lua_json("local w=game.surfaces[1].find_entities_filtered{type=\"wall\"}[1] rcon.print(helpers.table_to_json(w.position))")
        .await?;
    let guard = modl(
        server,
        &format!(
            "local E=mod('engineer') \
             local R=storage.engineers[0] local near={{x={x},y={y}}} \
             rcon.print(tostring(E.shoot_guard(R,'explosive-rocket',near))..' '..tostring(E.shoot_guard(R,'explosive-rocket',{{x=-150,y=-150}}))..' '..tostring(E.shoot_guard(R,'firearm-magazine',near)))",
            x = wall["x"],
            y = wall["y"]
        ),
    )
        .await?;
    check_eq!(
        "defense/friendly-fire",
        guard.trim(),
        "false true true",
        "the engineer's gun holds fire with its walls in the blast, not elsewhere, and a plain bullet always"
    );
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name=\"rocket-launcher\",count=1}} e.insert{{name=\"explosive-rocket\",count=20}} e.insert{{name=\"light-armor\"}} \
             e.teleport({{{x},{y}}}) rcon.print(1)",
            x = wall["x"].as_f64().unwrap_or(0.0) + 4.0,
            y = wall["y"].as_f64().unwrap_or(0.0) + 4.0
        ))
        .await?;
    let near = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("arm among walls: {near}");
    let loaded = num(
        server,
        &format!("local e={E} local a=e.get_inventory(defines.inventory.character_ammo)[1] rcon.print(a.valid_for_read and a.count or 0)"),
    )
    .await?;
    check_eq!(
        "defense/friendly-fire",
        loaded,
        0.0,
        "no rockets are loaded among its own walls"
    );
    check!(
        "defense/friendly-fire",
        near["missing"].to_string().contains("blast would hit your"),
        "it says why: {}",
        near["missing"]
    );
    server
        .lua(&format!(
            "local e={E} e.teleport({{-150,-150}}) rcon.print(1)"
        ))
        .await?;
    tool(feed, "defense", json!({"action": "arm"})).await?;
    let loaded = num(
        server,
        &format!("local e={E} local a=e.get_inventory(defines.inventory.character_ammo)[1] rcon.print(a.valid_for_read and a.count or 0)"),
    )
    .await?;
    check!(
        "defense/friendly-fire",
        loaded > 0.0,
        "far from them the rockets are loaded"
    );
    Ok(())
}

/// A hostile hits the engineer: the app is told, the job waits and goes on, observe says it is under attack.
async fn attacked(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{-150,120}}) \
             e.insert{{name=\"submachine-gun\",count=1}} e.insert{{name=\"firearm-magazine\",count=100}} e.insert{{name=\"light-armor\"}} rcon.print(1)"
        ))
        .await?;
    let first = feed.count("engineer_attacked");
    let jobs_before = feed.count("job_done");
    tool(feed, "walk_to", json!({"x": -150, "y": 190})).await?;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for i=1,3 do local u=s.create_entity{{name=\"small-biter\",position={{e.position.x+1.5+i*0.3,e.position.y+i*0.4}},force=\"enemy\"}} \
             u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} if i==1 then e.damage(4,game.forces.enemy,\"physical\",u) end end rcon.print(1)"
        ))
        .await?;
    feed.until(server, "engineer_attacked", 60.0, |f| {
        f.count("engineer_attacked") > first
    })
    .await?;
    let ev = feed
        .of("engineer_attacked")
        .last()
        .cloned()
        .cloned()
        .unwrap_or_default();
    println!("engineer_attacked: {}", ev["data"]);
    check_eq!(
        "defense/attacked",
        ev["data"]["attacker"],
        json!("small-biter"),
        "it names the attacker"
    );
    check!(
        "defense/attacked",
        ev["data"]["health"].is_number() && ev["data"]["reaction"].is_string(),
        "health and reaction: {}",
        ev["data"]
    );
    let o = tool(feed, "observe", json!({"radius": 8})).await?;
    check!(
        "defense/attacked",
        o["engineer"]["under_attack"].is_string() || feed.count("job_done") > jobs_before,
        "observe says it is under attack while it lasts: {}",
        o["engineer"]
    );
    // It fights (armed, healthy) and the walk then goes on to its end.
    feed.until(server, "the walk resuming to its end", 120.0, |f| {
        f.count("job_done") > jobs_before
    })
    .await?;
    let at = server
        .lua_json(&format!(
            "local e={E} rcon.print(helpers.table_to_json(e.position))"
        ))
        .await?;
    check!(
        "defense/attacked",
        (at["y"].as_f64().unwrap_or(0.0) - 190.0).abs() < 3.0,
        "the walk went on to its target after the fight: {at}"
    );
    let left = num(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{name=\"small-biter\",position={-150,190},radius=40})",
    )
    .await?;
    check_eq!("defense/attacked", left, 0.0, "the biters are dead");
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// Lignumis: its natives are not named like biters, and the engineer still notices them.
async fn lignumis(server: &Server) -> R<()> {
    let world = planets::start_planet(server, "lignumis", Some("defense-lignumis")).await?;
    let game = world.game;
    let mut feed = Feed::new(game);
    feed.poll().await?;
    let name = server
        .lua("local n={} for k,p in pairs(prototypes.get_entity_filtered{{filter=\"type\",type=\"unit\"}}) do if k:find(\"lignumis\",1,true) then n[#n+1]=k end end table.sort(n) rcon.print(n[1] or \"none\")")
        .await?;
    let name = name.trim().to_string();
    check!(
        "defense/lignumis",
        name != "none",
        "Lignumis has native units: {name}"
    );
    server.lua("game.speed=1 rcon.print(1)").await?;
    let first = feed.count("engineer_attacked");
    let jobs_before = feed.count("job_done");
    let pos = server
        .lua_json("local e=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] if not e then for _,s in pairs(game.surfaces) do e=s.find_entities_filtered{type=\"character\"}[1] if e then break end end end rcon.print(helpers.table_to_json({x=e.position.x,y=e.position.y,s=e.surface.name}))")
        .await?;
    let (x, y) = (
        pos["x"].as_f64().unwrap_or(0.0),
        pos["y"].as_f64().unwrap_or(0.0),
    );
    let r = feed
        .game
        .tool("walk_to", json!({"x": x + 30.0, "y": y}))
        .await?;
    check!("defense/lignumis", r.ok, "a walk starts: {}", r.error);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let made = server
        .lua(&format!(
            "local s=game.surfaces[{surface}] local e=s.find_entities_filtered{{type=\"character\"}}[1] local q=s.find_non_colliding_position({name},{{e.position.x+2,e.position.y+1}},12,0.5) \
             local u=s.create_entity{{name={name},position=q,force=\"enemy\"}} \
             if u then u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} e.damage(4,game.forces.enemy,\"physical\",u) end rcon.print(u and u.name or \"none\")",
            surface = json!(pos["s"]),
            name = json!(name)
        ))
        .await?;
    check_eq!(
        "defense/lignumis",
        made.trim(),
        name.as_str(),
        "the native stands near the engineer"
    );
    feed.until(server, "engineer_attacked by a native", 90.0, |f| {
        f.count("engineer_attacked") > first
    })
    .await?;
    let ev = feed
        .of("engineer_attacked")
        .last()
        .cloned()
        .cloned()
        .unwrap_or_default();
    println!("lignumis engineer_attacked: {}", ev["data"]);
    check_eq!(
        "defense/lignumis",
        ev["data"]["attacker"],
        json!(name),
        "it names the native"
    );
    feed.until(server, "the walk done", 180.0, |f| {
        f.count("job_done") > jobs_before
    })
    .await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// What a car drives over and what it hits: derived from collision masks; belts are crossed untouched, an underground belt's end is an
/// obstacle; a hit on own walls is remembered and repaired afterwards with repair packs.
async fn vehicle_extras(server: &Server, feed: &mut Feed) -> R<()> {
    let derived = server
        .mod_lua(
            "local T for k,v in pairs(package.loaded) do if type(k)=='string' and (k:find('scripts/threat',1,true) or k:find('scripts.threat',1,true)) then T=v end end \
             local car=prototypes.entity['car'] rcon.print(tostring(T.collides(car,prototypes.entity['transport-belt']))..' '..tostring(T.collides(car,prototypes.entity['underground-belt']))..' '..tostring(T.collides(car,prototypes.entity['stone-wall'])))",
        )
        .await?;
    println!(
        "car collides with transport-belt, underground-belt, stone-wall (from the collision masks): {}",
        derived.trim()
    );
    let parts: Vec<&str> = derived.split_whitespace().collect();
    check!(
        "defense/passable",
        parts.first() == Some(&"false") && parts.get(2) == Some(&"true"),
        "a car drives over transport belts but not over a wall (collision masks): {derived}"
    );
    // A belt line across the route (an underground entrance in it): crossed, nothing damaged.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.insert{{name=\"coal\",count=20}} e.insert{{name=\"light-armor\"}} e.teleport({{-72,-60}}) \
             local c=storage.test_car c.teleport({{-70,-60}}) c.orientation=0.25 \
             for y=-72,-48 do if y==-60 then s.create_entity{{name=\"underground-belt\",position={{-40.5,y+0.5}},force=\"player\",direction=defines.direction.east,type=\"input\"}} else s.create_entity{{name=\"transport-belt\",position={{-40.5,y+0.5}},force=\"player\",direction=defines.direction.north}} end end rcon.print(1)"
        ))
        .await?;
    let before = feed.count("job_done") + feed.count("job_failed");
    tool(feed, "drive", json!({"x": -10, "y": -60})).await?;
    feed.until(server, "the car across the belts", 240.0, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    let ev = feed.events.last().cloned().unwrap_or_default();
    check_eq!(
        "defense/passable",
        ev["kind"],
        json!("job_done"),
        "the drive past the belt line finished: {ev}"
    );
    let hurt = num(
        server,
        "local n=0 for _,b in pairs(game.surfaces[1].find_entities_filtered{type={\"transport-belt\",\"underground-belt\"}}) do if b.health<b.max_health then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check_eq!("defense/passable", hurt, 0.0, "no belt was damaged");

    // A hit: the car (the engineer driving) runs into three of its own walls; they are remembered and mended from repair packs.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.insert{{name=\"repair-pack\",count=3}} e.insert{{name=\"light-armor\"}} storage.pack_full=e.get_main_inventory().find_item_stack(\"repair-pack\").durability \
             local c=storage.test_car c.teleport({{0,-100}}) c.orientation=0.25 \
             for y=-101,-99 do local w=s.create_entity{{name=\"stone-wall\",position={{9.5,y+0.5}},force=\"player\"}} end \
             e.teleport({{0,-100}}) c.set_driver(e) c.riding_state={{acceleration=defines.riding.acceleration.accelerating,direction=defines.riding.direction.straight}} rcon.print(1)"
        ))
        .await?;
    server
        .until("a wall hit", 60.0, async || {
            let n = num(server, "local n=0 for _,w in pairs(game.surfaces[1].find_entities_filtered{type=\"wall\",position={9.5,-100},radius=4}) do if w.health<w.max_health then n=n+1 end end rcon.print(n)").await?;
            Ok((n > 0.0).then_some(()))
        })
        .await?;
    let note = server
        .mod_lua("local r=storage.engineers[0] local n=0 for _ in pairs((r.defense or {}).repairs or {}) do n=n+1 end rcon.print(n)")
        .await?;
    check!(
        "defense/hit",
        note.trim().parse::<f64>().unwrap_or(0.0) > 0.0,
        "the walls it hit are remembered for repair ({note})"
    );
    server
        .lua("local c=storage.test_car c.riding_state={acceleration=defines.riding.acceleration.braking,direction=defines.riding.direction.straight} rcon.print(1)")
        .await?;
    let left = tool(feed, "drive", json!({"leave": true})).await?;
    check_eq!(
        "defense/hit",
        left["left_vehicle"],
        json!(true),
        "it gets out of the car"
    );
    server
        .until("the walls mended", 300.0, async || {
            let n = num(server, "local n=0 for _,w in pairs(game.surfaces[1].find_entities_filtered{type=\"wall\",position={9.5,-100},radius=4}) do if w.health<w.max_health then n=n+1 end end rcon.print(n)").await?;
            Ok((n == 0.0).then_some(()))
        })
        .await?;
    let packs = server
        .lua(&format!("local e={E} local st=e.get_main_inventory().find_item_stack(\"repair-pack\") rcon.print((st and (st.count..\" packs, top durability \"..st.durability) or \"none left\")..\" of 3, full is \"..tostring(storage.pack_full))"))
        .await?;
    println!("repair packs after: {packs}");
    let used = server
        .lua(&format!("local e={E} local st=e.get_main_inventory().find_item_stack(\"repair-pack\") local full=storage.pack_full rcon.print((not st) and 1 or ((st.count<3 or st.durability<full) and 1 or 0))"))
        .await?;
    check_eq!(
        "defense/hit",
        used.trim(),
        "1",
        "repair packs were used: {packs}"
    );
    // The game's own repair state is not driven by a script character: said, not assumed.
    let native = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local w=s.find_entities_filtered{{type=\"wall\",position={{9.5,-100}},radius=4}}[1] w.health=w.max_health/2 \
             e.insert{{name=\"repair-pack\",count=1}} e.teleport({{w.position.x-2,w.position.y}}) \
             local ok,err=pcall(function() e.repair_state={{repairing=true,position=w.position}} end) rcon.print(tostring(ok)..' '..tostring(err)..' '..w.health..'/'..w.max_health)"
        ))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    let after = server
        .lua("local w=game.surfaces[1].find_entities_filtered{type=\"wall\",position={9.5,-100},radius=4}[1] rcon.print(w.health..'/'..w.max_health)")
        .await?;
    println!(
        "native repair_state on a script character: set -> {}; wall health 4 s later {} (it was half)",
        native.trim(),
        after.trim()
    );
    Ok(())
}
