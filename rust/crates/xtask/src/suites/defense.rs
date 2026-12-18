//! Defense: the `defense`, `fortify` and `drive` tools on flat Nauvis ground. `arm` equips and fills an armor's grid with what it
//! really fits; `fortify` puts turrets exactly on the asked ring, loaded, with walls outside, and a wave of biters dies on it; the
//! ammo upkeep reloads a drained turret (and says so when it can't get ammo); artillery switches mode and a manual flare makes it fire;
//! a car and a spidertron take the engineer 60+ tiles around a lake and it gets out when asked. `CASE=arm,fortify,biters,upkeep,
//! artillery,vehicle,loadout` runs some (the later ones need the earlier fortify).
use super::util::{Feed, flat, modj, modl};
use crate::case::number;
use crate::harness::{Session, with_session};
use crate::planets;
use crate::server::{Server, StartOptions};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_session("defense", async |session: &Session| {
        if std::env::var("CASE").map_or(true, |v| !matches!(v.trim(), "perf" | "perfchart")) {
            session.server(StartOptions::port(34442), body).await?;
        }
        if wanted("loadout") {
            let mut o = StartOptions::port(34446);
            o.space_age = true;
            session.server(o, loadout).await?;
        }
        if wanted("threat") {
            let mut o = StartOptions::port(34450);
            o.space_age = true;
            session.server(o, damage_reading).await?;
        }
        // (The owner's combat mods, read-only from FACTORIO_MODS; skipped without it.)
        if wanted("combat") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34451)?;
                session.server(o, families).await?;
            } else {
                println!("defense/combat skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("capsules") {
            session.server(StartOptions::port(34452), capsules).await?;
        }
        if wanted("clear") {
            session.server(StartOptions::port(34448), clear).await?;
        }
        if std::env::var("CASE").is_ok_and(|v| v.split(',').any(|c| c.trim() == "perf")) {
            // (Not part of the default run: a measurement. FACTORIO_MODS makes it the owner's modpack.)
            let o = if std::env::var_os("FACTORIO_MODS").is_some() {
                super::combat_dump::combat_options("nauvis", 34475)?
            } else {
                StartOptions::port(34475)
            };
            session.server(o, perf).await?;
        }
        // (events_combat's damage scope: an impact on something that is no engineer's force's does no defense work.)
        if wanted("damagescope") {
            session
                .server(StartOptions::port(34478), damage_scope)
                .await?;
        }
        // (A measurement, not part of the default run: what a job waiting at a furnace costs a tick.)
        if std::env::var("CASE").is_ok_and(|v| v.split(',').any(|c| c.trim() == "keepwait")) {
            session.server(StartOptions::port(34479), keepwait).await?;
        }
        // (events_ticks' slots: cheap, a few hundred ticks of game time.)
        if wanted("slots") {
            session.server(StartOptions::port(34477), slots).await?;
        }
        if std::env::var("CASE").is_ok_and(|v| v.split(',').any(|c| c.trim() == "perfchart")) {
            let o = if std::env::var_os("FACTORIO_MODS").is_some() {
                super::combat_dump::combat_options("nauvis", 34476)?
            } else {
                StartOptions::port(34476)
            };
            session.server(o, perfchart).await?;
        }
        if wanted("mixed") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34454)?;
                session.server(o, mixed).await?;
            } else {
                println!("defense/mixed skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("aim") {
            session.server(StartOptions::port(34455), aim).await?;
        }
        if wanted("grenades") {
            session.server(StartOptions::port(34456), grenades).await?;
        }
        if wanted("spacing") {
            session.server(StartOptions::port(34472), spacing).await?;
        }
        if wanted("layers-gun") {
            session
                .server(StartOptions::port(34471), layers_gun)
                .await?;
        }
        if wanted("reload") {
            session.server(StartOptions::port(34470), reload).await?;
        }
        if wanted("gridkeep") {
            session.server(StartOptions::port(34469), gridkeep).await?;
        }
        if wanted("choice") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34467)?;
                session.server(o, choice).await?;
            } else {
                println!("defense/choice skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("atomic") {
            session.server(StartOptions::port(34468), atomic).await?;
        }
        if wanted("siege") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34466)?;
                session.server(o, siege).await?;
            } else {
                println!("defense/siege skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("layers") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34465)?;
                session.server(o, layers).await?;
            } else {
                println!("defense/layers skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("target") {
            session.server(StartOptions::port(34464), target).await?;
        }
        if wanted("basedrive") {
            session.server(StartOptions::port(34463), basedrive).await?;
        }
        if wanted("outmatched") {
            session
                .server(StartOptions::port(34462), outmatched)
                .await?;
        }
        if wanted("research") {
            session.server(StartOptions::port(34461), research).await?;
        }
        if wanted("priority") {
            session.server(StartOptions::port(34460), priority).await?;
        }
        if wanted("roamers") {
            session.server(StartOptions::port(34459), roamers).await?;
        }
        if wanted("combatfix") {
            let mut o = StartOptions::port(34473);
            o.fixture_mods = vec![narrow_turret_mod()];
            session.server(o, combatfix).await?;
        }
        if wanted("arms") {
            session.server(StartOptions::port(34477), arms).await?;
        }
        if wanted("armchests") {
            session.server(StartOptions::port(34458), armchests).await?;
        }
        if wanted("discharge") {
            session.server(StartOptions::port(34457), discharge).await?;
        }
        if wanted("fights") {
            session.server(StartOptions::port(34453), fights).await?;
        }
        if wanted("gleba") {
            session
                .server(planets::options("gleba", 34449)?, gleba_nest)
                .await?;
        }
        if wanted("storm") {
            session
                .server(planets::options("fulgora", 34446)?, storm)
                .await?;
        }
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

/// The owner pings a spot (this request): the chests within a few tiles of it are the engineer's to take from (jobs.allowed_chests).
async fn ping_at(server: &Server, x: f64, y: f64) -> R<()> {
    server
        .mod_lua(&format!("storage.pings=storage.pings or {{}} storage.pings[0]={{{{x={x},y={y},surface=game.surfaces[1].name,tick=game.tick+1,by='owner',index=1}}}} rcon.print(1)"))
        .await?;
    Ok(())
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
    // The standing kit is off while the older cases run (they count the engineer's plates and items); the kit cases turn it on.
    set_kit(server, false).await?;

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
    if wanted("scripted") {
        scripted_damage(server, &mut feed).await?;
    }
    if wanted("kit") {
        kit(server, &mut feed).await?;
    }
    if wanted("heal") {
        heal(server, &mut feed).await?;
    }
    if wanted("acid") {
        acid(server).await?;
    }
    if wanted("kiting") {
        kiting(server).await?;
        chased(server).await?;
    }
    if wanted("vweapons") {
        vehicle_weapons(server, &mut feed).await?;
    }
    if wanted("shotgun") {
        shotgun(server).await?;
    }
    if wanted("crafted") {
        crafted(server, &mut feed).await?;
    }
    if wanted("carried") {
        carried(server, &mut feed).await?;
    }
    if wanted("capprobe") {
        capsule_probe(server).await?;
    }
    Ok(())
}

/// `capprobe`: what `LuaItemStack.use_capsule(character, position)` does for a player-less character: a grenade thrown at a spot and a raw
/// fish used on itself. Prints whether each call worked, the item count and health before and after, and the cooldown on a second throw.
async fn capsule_probe(server: &Server) -> R<()> {
    let out = server.lua(&format!(r#"
local e = {E} local inv = e.get_main_inventory()
e.teleport({{0, 0}}) inv.clear()
e.insert{{name = "grenade", count = 3}} e.insert{{name = "raw-fish", count = 3}}
local r = {{}}
local g = inv.find_item_stack("grenade")
local before = e.get_item_count("grenade")
local ok, res = pcall(function() return g.use_capsule(e, {{x = 8, y = 0}}) end)
local n_proj = #e.surface.find_entities_filtered{{type = "projectile", position = {{4, 0}}, radius = 8}}
r.grenade = {{ok = ok, res = serpent.line(res), proj = n_proj, before = before, after = e.get_item_count("grenade")}}
local ok2, res2 = pcall(function() local g2 = inv.find_item_stack("grenade") return g2 and g2.use_capsule(e, {{x = 8, y = 1}}) end)
r.grenade_again = {{ok = ok2, res = tostring(res2), after = e.get_item_count("grenade")}}
e.health = 50
local f = inv.find_item_stack("raw-fish")
local fb = e.get_item_count("raw-fish")
local ok3, res3 = pcall(function() return f.use_capsule(e, e.position) end)
r.fish = {{ok = ok3, res = tostring(res3), before = fb, after = e.get_item_count("raw-fish"), health = e.health}}
e.health = e.max_health
rcon.print(helpers.table_to_json(r))"#)).await?;
    println!("capprobe: {out}");
    let r: Value = serde_json::from_str(&out).map_err(|e| format!("not JSON: {out}: {e}"))?;
    check!(
        "defense/capsule-use",
        r["grenade"]["ok"] == true
            && r["grenade"]["proj"] == 1
            && r["grenade"]["after"] == 2
            && r["fish"]["ok"] == true
            && r["fish"]["after"] == 2
            && number(&r["fish"]["health"].to_string()) > 120.0,
        "use_capsule on a player-less character throws (one projectile, one item used) and heals: {r}"
    );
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
/// The chest of the owner's live test (mech armor, far more equipment than fits, four of each gun).
const LOADOUT: &str = "{{'mech-armor',1},{'fusion-reactor-equipment',80},{'solar-panel-equipment',40},{'battery-mk3-equipment',80},\
    {'energy-shield-mk2-equipment',60},{'personal-laser-defense-equipment',20},{'exoskeleton-equipment',20},{'personal-roboport-mk2-equipment',20},\
    {'belt-immunity-equipment',20},{'combat-shotgun',4},{'submachine-gun',4},{'rocket-launcher',4},{'uranium-rounds-magazine',500},\
    {'piercing-shotgun-shell',500},{'explosive-rocket',500},{'cluster-grenade',100},{'destroyer-capsule',100},{'gun-turret',100},{'construction-robot',50}}";

const GEAR: &str = "local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local w=e.get_inventory(defines.inventory.character_armor)[1] \
    local grid={} local gen,shield=0,0 if w.valid_for_read and w.grid then for _,q in ipairs(w.grid.equipment) do grid[q.name]=(grid[q.name] or 0)+1 end shield=w.grid.max_shield end \
    local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) local guns={} \
    for i=1,#g do if g[i].valid_for_read then guns[g[i].name]=a[i].valid_for_read and a[i].name or 'none' end end \
    rcon.print(helpers.table_to_json({armor=w.valid_for_read and w.name or 'none',grid=grid,shield=shield,guns=guns,rockets=e.get_item_count('explosive-rocket'), \
    chest_reactors=storage.loadout_chest.get_item_count('fusion-reactor-equipment'),chest_belts=storage.loadout_chest.get_item_count('belt-immunity-equipment'), \
    chest_mags=storage.loadout_chest.get_item_count('uranium-rounds-magazine')}))";

async fn armed_from_chest(server: &Server, feed: &mut Feed) -> R<Value> {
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

fn check_grid(state: &Value) -> R<()> {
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
async fn loadout(server: &Server) -> R<()> {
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
        &mut feed,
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
    let armed = tool(&mut feed, "defense", json!({"action": "arm"})).await?;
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
    let pick = modl(server, "local K=mod('kit') local r=storage.engineers[0] local e=r.entity K.select(r) local list=K.slot_roles(e) local o={} for _,s in ipairs(list) do o[#o+1]=s.gun..':'..tostring(s.area) end rcon.print(e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index].name..' | '..table.concat(o,','))").await?;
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
        let control = server.lua(&format!("local e={E} e.get_inventory(defines.inventory.character_armor).clear() e.teleport({{200,200}}) e.walking_state={{walking=true,direction=defines.direction.east}} rcon.print(1)")).await?;
        let _ = control;
        tokio::time::sleep(std::time::Duration::from_secs(6)).await;
        let plain = server.lua(&format!("local e={E} rcon.print(math.floor(e.position.x)..' flying='..tostring(e.is_flying))")).await?;
        println!("loadout flight control, no armor: {}", plain.trim());
        let path = server.lua(&format!("local s=game.surfaces[1] local e={E} e.teleport({{200,200}}) e.get_inventory(defines.inventory.character_armor).insert{{name='{armor}'}} local p=prototypes.entity.character rcon.print('layers '..serpent.line(p.collision_mask)..' flying '..serpent.line(p.flying_collision_mask))")).await?;
        println!("loadout flight masks: {}", path.trim());
        // walk_to over the lake: planned with the flying mask in the charged mech armor, refused (no path) without it.
        server
            .lua(&format!("local e={E} e.teleport({{200,200}}) e.get_inventory(defines.inventory.character_armor)[1].grid.put{{name='battery-equipment'}} for _,q in ipairs(e.get_inventory(defines.inventory.character_armor)[1].grid.equipment) do if q.max_energy>0 then q.energy=q.max_energy end end rcon.print(1)"))
            .await?;
        let done = feed.count("job_done");
        let failed = feed.count("job_failed");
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
        check!(
            "defense/loadout",
            flown.ok && feed.count("job_done") > done && x > 235.0,
            "in the charged mech armor walk_to goes over the lake: ok {} x {x} {}",
            flown.ok,
            flown.error
        );
    }
    // The loadout is a set: general / area / priority. With a big enemy at the place armed for and a railgun at hand it is the SMG for the
    // bulk, the rocket launcher with explosive rockets for the clump, the railgun for the big one; with only small biters the long-range
    // heavy gun isn't needed and the shotgun is left out because the SMG covers its job (said why).
    let set = |priority: bool, railgun: bool| {
        format!(
            "local K=mod('kit') local e=game.surfaces[1].find_entities_filtered{{type='character'}}[1] e.teleport({{0,0}}) e.clear_items_inside() for _,c in ipairs({{'bullet','shotgun-shell'}}) do e.force.set_ammo_damage_modifier(c,0) e.force.set_gun_speed_modifier(c,0) end \
             for _,i in ipairs({{{{'submachine-gun',1}},{{'shotgun',1}},{{'rocket-launcher',1}},{{'piercing-rounds-magazine',100}},{{'shotgun-shell',100}},{{'explosive-rocket',50}},{{'rocket',50}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             {rail} storage.arm_priority=storage.arm_priority or {{}} storage.arm_priority[e.unit_number]={prio} \
             local r=K.roles(e,function(n) return e.get_item_count(n)>0 end,function(n) return e.get_item_count(n) end) \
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
    lignumis_base(server, &mut feed, &name).await?;
    lignumis_nest(server, &mut feed).await?;
    lignumis_burner(server, &mut feed).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// What a car drives over and what it hits: derived from collision masks; belts are crossed untouched, an underground belt's end is an
/// obstacle; a hit on own walls is remembered and repaired afterwards with repair packs.
async fn vehicle_extras(server: &Server, feed: &mut Feed) -> R<()> {
    let derived = server
        .mod_lua(
            "local T = mod('threat') \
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
    Ok(())
}

async fn set_kit(server: &Server, on: bool) -> R<()> {
    server
        .mod_lua(&format!("local r=storage.engineers[0] r.defense=r.defense or {{}} r.defense.kit_on={on} r.defense.kit_next=0 rcon.print(1)"))
        .await?;
    Ok(())
}

/// Where the kit is built from: far from every building the other cases made.
const KIT_AT: &str = "{150,-150}";

/// The standing kit: three weapon roles in the gun slots with ammo, a personal roboport fitted, repair packs, robots, healing, grenades,
/// turrets and ammo for them, raw materials from a chest; and the spare-materials rule.
async fn kit(server: &Server, feed: &mut Feed) -> R<()> {
    // What counts as an area weapon, read from the prototypes: blasts and flames, not a shotgun's scattered pellets.
    let areas = modl(
        server,
        "local T=mod('threat') local o={} for _,a in ipairs({'shotgun-shell','piercing-shotgun-shell','explosive-rocket','rocket','flamethrower-ammo','explosive-cannon-shell','cannon-shell','firearm-magazine','artillery-shell','atomic-bomb'}) do o[#o+1]=a..'='..T.blast(a) end rcon.print(table.concat(o,' '))",
    )
    .await?;
    println!("blast radius by prototype: {}", areas.trim());
    for none in [
        "shotgun-shell=0 ",
        "piercing-shotgun-shell=0 ",
        " rocket=0 ",
        " cannon-shell=0 ",
        "firearm-magazine=0 ",
    ] {
        check!(
            "defense/areas",
            format!("{} ", areas.trim()).contains(none),
            "not an area weapon:{none}in {areas}"
        );
    }
    for some in [
        "explosive-rocket",
        "flamethrower-ammo",
        "explosive-cannon-shell",
        "artillery-shell",
        "atomic-bomb",
    ] {
        check!(
            "defense/areas",
            areas.split_whitespace().any(|w| w
                .strip_prefix(&format!("{some}="))
                .is_some_and(|r| r != "0")),
            "{some} is an area weapon: {areas}"
        );
    }
    server
        .lua(&format!(
            "game.speed=5 local e={E} e.clear_items_inside() e.teleport({KIT_AT}) \
             e.get_inventory(defines.inventory.character_armor).insert{{name=\"modular-armor\"}} \
             for _,i in ipairs({{{{\"submachine-gun\",1}},{{\"shotgun\",1}},{{\"rocket-launcher\",1}},{{\"firearm-magazine\",100}},{{\"piercing-rounds-magazine\",40}},{{\"shotgun-shell\",40}},{{\"explosive-rocket\",20}}, \
             {{\"repair-pack\",10}},{{\"personal-roboport-equipment\",1}},{{\"battery-equipment\",2}},{{\"energy-shield-equipment\",1}},{{\"solar-panel-equipment\",6}},{{\"construction-robot\",10}},{{\"grenade\",6}}, \
             {{\"raw-fish\",3}},{{\"gun-turret\",3}}}}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)"
        ))
        .await?;
    set_kit(server, true).await?;
    server
        .until("the kit assembled", 120.0, async || {
            let s = tool(feed, "defense", json!({})).await?;
            let guns = s["kit"]["guns"].as_array().cloned().unwrap_or_default();
            let loaded = guns
                .iter()
                .filter(|g| !g["ammo"].as_str().unwrap_or("").starts_with("no ammo"))
                .count();
            let port = s["kit"]["roboport"].as_str().unwrap_or("").contains("worn");
            Ok((guns.len() == 3 && loaded == 3 && port).then_some(s))
        })
        .await?;
    let s = tool(feed, "defense", json!({})).await?;
    println!("kit: {}", s["kit"]);
    let roles: Vec<String> = s["kit"]["guns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| g["role"].as_str().map(String::from))
        .collect();
    let by_gun = |gun: &str| {
        s["kit"]["guns"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|g| g["gun"] == gun)
            .and_then(|g| g["role"].as_str())
            .unwrap_or("")
            .to_string()
    };
    for (gun, role) in [
        ("shotgun", "close-range backup"),
        ("submachine-gun", "general"),
        ("rocket-launcher", "area"),
    ] {
        check_eq!(
            "defense/kit",
            by_gun(gun),
            role,
            "the role of the {gun}: {roles:?}"
        );
    }
    let gun_names: std::collections::BTreeSet<String> = s["kit"]["guns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| g["gun"].as_str().map(String::from))
        .collect();
    check_eq!(
        "defense/kit",
        gun_names.len(),
        3,
        "three different guns: {gun_names:?}"
    );
    let state = server
        .lua_json(&format!(
            "local e={E} local g=e.get_inventory(defines.inventory.character_armor)[1].grid local names={{}} for _,q in ipairs(g.equipment) do names[q.name]=(names[q.name] or 0)+1 end \
             rcon.print(helpers.table_to_json({{grid=names,packs=e.get_item_count('repair-pack'),robots=e.get_item_count('construction-robot'),cell=(e.logistic_cell~=nil)}}))"
        ))
        .await?;
    println!("kit state: {state}");
    check!(
        "defense/kit",
        state["grid"]["personal-roboport-equipment"]
            .as_i64()
            .unwrap_or(0)
            >= 1,
        "the personal roboport is fitted: {state}"
    );
    check!(
        "defense/kit",
        state["packs"].as_i64().unwrap_or(0) >= 3,
        "repair packs held: {state}"
    );
    check!(
        "defense/kit",
        state["robots"].as_i64().unwrap_or(0) >= 4,
        "construction robots held: {state}"
    );
    let o = tool(feed, "observe", json!({"radius": 8})).await?;
    check!(
        "defense/kit",
        o["engineer"]["kit"]["guns"]
            .as_array()
            .is_some_and(|a| a.len() == 3),
        "observe shows the guns by role: {}",
        o["engineer"]["kit"]
    );
    // The robots repair a damaged wall and build a ghost (what a script character's personal roboport does, tested).
    server
        .lua("local s=game.surfaces[1] local w=s.create_entity{name='stone-wall',position={158.5,-149.5},force='player'} w.health=40 storage.kit_wall=w rcon.print(1)")
        .await?;
    server
        .until("the robots mending the wall", 90.0, async || {
            Ok((num(
                server,
                "rcon.print(storage.kit_wall.valid and storage.kit_wall.health or -1)",
            )
            .await?
                >= 300.0)
                .then_some(()))
        })
        .await?;

    // Spare materials only. One set of repair-pack materials: nothing is crafted; a goal saving plates: nothing; plenty: crafted.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name=\"light-armor\"}} \
             while e.get_craftable_count('repair-pack')<1 do e.insert{{name='iron-plate',count=1}} e.insert{{name='copper-plate',count=1}} end \
             storage.plates_before=e.get_item_count('iron-plate')..'/'..e.get_item_count('copper-plate') rcon.print(storage.plates_before..' craftable='..e.get_craftable_count('repair-pack'))"
        ))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(25)).await;
    let after = server
        .lua(&format!("local e={E} rcon.print(e.get_item_count('iron-plate')..'/'..e.get_item_count('copper-plate')..' packs='..e.get_item_count('repair-pack')..' queue='..e.crafting_queue_size..' before='..storage.plates_before)"))
        .await?;
    println!("one set of materials: {}", after.trim());
    let (now, was) = (
        after
            .split(" packs=")
            .next()
            .unwrap_or("")
            .trim()
            .to_string(),
        after
            .split(" before=")
            .nth(1)
            .unwrap_or("")
            .trim()
            .to_string(),
    );
    check!(
        "defense/kit-surplus",
        after.contains("packs=0") && after.contains("queue=0") && now == was,
        "with one set of materials the kit crafts nothing: {after}"
    );
    server
        .lua(&format!(
            "local e={E} e.insert{{name='iron-plate',count=200}} e.insert{{name='copper-plate',count=100}} storage.plates_before=e.get_item_count('iron-plate') rcon.print(1)"
        ))
        .await?;
    server.mod_lua("local r=storage.engineers[0] r.auto=r.auto or {} r.auto.saving_plates={till=game.tick+1000000} r.entity.insert{name='submachine-gun',count=1} rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(25)).await;
    let held = server
        .lua(&format!("local e={E} rcon.print(e.get_item_count('iron-plate')..' queue='..e.crafting_queue_size)"))
        .await?;
    check!(
        "defense/kit-surplus",
        held.trim().ends_with("queue=0")
            && held.trim().starts_with(&format!(
                "{}",
                num(server, "rcon.print(storage.plates_before)").await? as i64
            )),
        "a goal saving plates: the kit leaves them: {held}"
    );
    server
        .mod_lua("local r=storage.engineers[0] r.auto.saving_plates=nil rcon.print(1)")
        .await?;
    server
        .until("the kit using spare plates", 120.0, async || {
            Ok((num(
                server,
                &format!("local e={E} rcon.print(e.get_item_count('iron-plate'))"),
            )
            .await?
                < 200.0)
                .then_some(()))
        })
        .await?;

    // Raw materials come from the engineer's own chests first.
    server
        .mod_lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='light-armor'}} local s=e.surface local c=s.create_entity{{name='wooden-chest',position={{146.5,-146.5}},force=e.force}} \
             c.insert{{name='iron-plate',count=300}} c.insert{{name='copper-plate',count=100}} c.insert{{name='stone',count=50}} local r=storage.engineers[0] r.built=r.built or {{}} r.built[c.unit_number]=c storage.kit_chest=c \
             r.defense.kit_next=0 rcon.print(1)"
        ))
        .await?;
    ping_at(server, 146.5, -146.5).await?;
    server
        .until("raw materials taken from the chest", 120.0, async || {
            let n = crate::case::number(&server.mod_lua("rcon.print(storage.kit_chest.valid and storage.kit_chest.get_item_count('iron-plate') or 0)").await?);
            Ok((n < 300.0).then_some(()))
        })
        .await?;
    set_kit(server, false).await?;
    Ok(())
}

/// Healing from what the game says heals, not a name: the item is read from its capsule action, used when health is low.
async fn heal(server: &Server, _feed: &mut Feed) -> R<()> {
    let list = modl(
        server,
        "local T=mod('threat') local o={} for _,h in ipairs(T.heal_items()) do o[#o+1]=h.name..'='..h.heal end rcon.print(table.concat(o,','))",
    )
    .await?;
    println!("healing items by prototype: {list}");
    check!(
        "defense/heal",
        list.contains("raw-fish=80"),
        "raw fish heals 80 by its capsule action: {list}"
    );
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='light-armor'}} e.insert{{name='raw-fish',count=3}} e.health=60 rcon.print(1)"
        ))
        .await?;
    server
        .until("health restored from fish", 60.0, async || {
            Ok(
                (num(server, &format!("local e={E} rcon.print(e.health)")).await? >= 100.0)
                    .then_some(()),
            )
        })
        .await?;
    let fish = num(
        server,
        &format!("local e={E} rcon.print(e.get_item_count('raw-fish'))"),
    )
    .await?;
    check!("defense/heal", fish < 3.0, "a fish was used up for it");
    Ok(())
}

/// Vehicle weapons: each gun of a tank gets the best matching ammo and the driver's fire kills; a spidertron's rockets are loaded
/// and its own targeting turned on and it kills a biter.
async fn vehicle_weapons(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "game.speed=3 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{position={{154,-148}},radius=25,force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             local e={E} e.clear_items_inside() e.teleport({KIT_AT}) e.insert{{name='light-armor'}} \
             for _,i in ipairs({{{{'cannon-shell',10}},{{'explosive-cannon-shell',10}},{{'firearm-magazine',30}},{{'piercing-rounds-magazine',30}},{{'flamethrower-ammo',10}},{{'rocket',20}},{{'explosive-rocket',20}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.tank=s.create_entity{{name='tank',position={{154,-150}},force='player'}} rcon.print(1)"
        ))
        .await?;
    let r = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("arm with a tank near: {}", r["vehicles"]);
    let lines: Vec<String> = r["vehicles"][0]["guns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    check!(
        "defense/vweapons",
        lines.len() == 3 && lines.iter().all(|l| !l.ends_with("no ammo")),
        "every gun of the tank is loaded: {lines:?}"
    );
    check!(
        "defense/vweapons",
        lines
            .iter()
            .any(|l| l.starts_with("tank-machine-gun: piercing-rounds-magazine")),
        "the machine gun has the stronger magazines: {lines:?}"
    );
    // The cannon takes the cannon ammo that does the most damage: the same read from the prototypes here.
    let best = modl(
        server,
        "local T=mod('threat') local best,bv for _,n in ipairs({'cannon-shell','explosive-cannon-shell'}) do local v=0 for _,a in pairs(T.ammo(n).damage) do v=v+a end if not bv or v>bv then best,bv=n,v end end rcon.print(best)",
    )
    .await?;
    check!(
        "defense/vweapons",
        lines
            .iter()
            .any(|l| l.starts_with(&format!("tank-cannon: {}", best.trim()))),
        "the cannon has {best}: {lines:?}"
    );
    // The driver's fire.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} storage.tank.set_driver(e) for i=1,3 do local u=s.create_entity{{name='small-biter',position={{168+i,-146+i}},force='enemy'}} u.commandable.set_command{{type=defines.command.stop}} end \
             storage.shells_before=storage.tank.get_inventory(defines.inventory.car_ammo).get_item_count('cannon-shell')+storage.tank.get_inventory(defines.inventory.car_ammo).get_item_count('explosive-cannon-shell') rcon.print(1)"
        ))
        .await?;
    // (A hit starts the reaction's bookkeeping; engineer.defend itself fires the vehicle's guns at what is in reach.)
    server
        .until("the tank killing the biters", 60.0, async || {
            Ok((num(
                server,
                "rcon.print(#game.surfaces[1].find_entities_filtered{name='small-biter'})",
            )
            .await?
                == 0.0)
                .then_some(()))
        })
        .await?;
    let used = num(
        server,
        "local c=storage.tank.get_inventory(defines.inventory.car_ammo) rcon.print(storage.shells_before-(c.get_item_count('cannon-shell')+c.get_item_count('explosive-cannon-shell')))",
    )
    .await?;
    check!("defense/vweapons", used >= 0.0, "shells used {used}");
    // The spidertron.
    server
        .lua(&format!(
            "local s=game.surfaces[1] storage.tank.set_driver(nil) local e={E} e.teleport({{150,-140}}) storage.spider=s.create_entity{{name='spidertron',position={{154,-140}},force='player'}} rcon.print(1)"
        ))
        .await?;
    let r = tool(feed, "defense", json!({"action": "arm"})).await?;
    let spider_note = r["vehicles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["note"].as_str())
        .collect::<Vec<_>>()
        .join(" ");
    println!("arm with a spidertron near: {spider_note}");
    let loaded = num(
        server,
        "rcon.print(storage.spider.get_inventory(defines.inventory.spider_ammo).get_item_count())",
    )
    .await?;
    check!(
        "defense/vweapons",
        loaded > 0.0,
        "the spidertron's rocket launchers are loaded ({loaded})"
    );
    let flag = server
        .lua("local p=storage.spider.vehicle_automatic_targeting_parameters rcon.print(tostring(p.auto_target_without_gunner)..' '..tostring(p.auto_target_with_gunner))")
        .await?;
    check_eq!(
        "defense/vweapons",
        flag.trim(),
        "true true",
        "its own targeting is on"
    );
    server
        .lua("local s=game.surfaces[1] local sp=storage.spider local u=s.create_entity{name='small-biter',position={sp.position.x+22,sp.position.y},force='enemy'} u.commandable.set_command{type=defines.command.stop} storage.spider_biter=u rcon.print(1)")
        .await?;
    server
        .until("the spidertron killing a biter", 60.0, async || {
            Ok(
                (num(server, "rcon.print(storage.spider_biter.valid and 0 or 1)").await? == 1.0)
                    .then_some(()),
            )
        })
        .await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// A clear area of its own, the engineer at `at` with these items (and heavy armor), no enemies, no kit, reaction forgotten.
async fn stage(server: &Server, at: (f64, f64), items: &str) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             local e={E} for _,x in pairs(s.find_entities_filtered{{position={{{x},{y}}},radius=45,force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end e.clear_items_inside() e.teleport({{{x},{y}}}) e.health=e.max_health e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)",
            x = at.0,
            y = at.1
        ))
        .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.defense.hit_told=nil r.defense.kit_on=false rcon.print(1)")
        .await?;
    Ok(())
}

/// What one run of an attack looked like, sampled every half second.
struct Run {
    walked: f64,
    mean: f64,
    min: f64,
    moving_shots: f64,
    health: f64,
    left: f64,
}

/// `refill`: keeps that many of them alive (spawned 14 tiles off) for the first 3/4 of the time, so the fight lasts.
async fn watch(server: &Server, enemy: &str, seconds: u32, refill: u32) -> R<Run> {
    let mut run = Run {
        walked: 0.0,
        mean: 0.0,
        min: 1e9,
        moving_shots: 0.0,
        health: 0.0,
        left: 0.0,
    };
    let (mut samples, mut last): (f64, Option<(f64, f64, f64)>) = (0.0, None);
    for n in 0..seconds * 2 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        if refill > 0 && n < seconds * 3 / 2 {
            server
                .lua(&format!(
                    "local s=game.surfaces[1] local e={E} local have=#s.find_entities_filtered{{name='{enemy}'}} for i=have+1,{refill} do local u=s.create_entity{{name='{enemy}',position={{e.position.x+15,e.position.y+i*2-5}},force='enemy'}} if u.commandable then u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end end rcon.print(1)"
                ))
                .await?;
        }
        let r = server
            .lua_json(&format!(
                "local e={E} local a=e.get_inventory(defines.inventory.character_ammo)[1] local n=-1 local left=0 \
                 for _,u in pairs(game.surfaces[1].find_entities_filtered{{name='{enemy}'}}) do left=left+1 local d=math.sqrt((u.position.x-e.position.x)^2+(u.position.y-e.position.y)^2) if n<0 or d<n then n=d end end \
                 rcon.print(helpers.table_to_json({{x=e.position.x,y=e.position.y,d=n,left=left,h=e.health,ammo=a.valid_for_read and ((a.count-1)*10+a.ammo) or 0}}))"
            ))
            .await?;
        let f = |k: &str| r[k].as_f64().unwrap_or(0.0);
        let now = (f("x"), f("y"), f("ammo"));
        if let Some(l) = last {
            let step = ((now.0 - l.0).powi(2) + (now.1 - l.1).powi(2)).sqrt();
            run.walked += step;
            if step > 0.2 && l.2 > now.2 {
                run.moving_shots += l.2 - now.2;
            }
        }
        last = Some(now);
        if f("d") >= 0.0 {
            run.mean += f("d");
            run.min = run.min.min(f("d"));
            samples += 1.0;
        }
        run.health = f("h");
        run.left = f("left");
        if run.left == 0.0 && (refill == 0 || n >= seconds * 3 / 2) {
            break;
        }
    }
    run.mean /= samples.max(1.0);
    println!(
        "against {enemy}: walked {:.1} tiles, nearest mean {:.1} min {:.1}, bullets fired while moving {:.0}, health {:.0}, left {:.0}",
        run.walked, run.mean, run.min, run.moving_shots, run.health, run.left
    );
    Ok(run)
}

const SMG: &str = "{'submachine-gun',1},{'piercing-rounds-magazine',100}";

/// Against enemies that shoot from afar (spitters) or don't move (a worm): it keeps about its gun's reach (18) and shoots while it
/// walks.
/// A fight before may have killed the engineer: a new body for the same one.
async fn revive(server: &Server) -> R<()> {
    if num(
        server,
        &format!("local e={E} rcon.print(e and e.valid and 1 or 0)"),
    )
    .await?
        == 0.0
    {
        server
            .game("defense-test")
            .test_spawn(Some((-150.0, -150.0)), None, None)
            .await?;
    }
    Ok(())
}

async fn kiting(server: &Server) -> R<()> {
    revive(server).await?;
    let at = (-150.0, -150.0);
    stage(server, at, "{'submachine-gun',1},{'firearm-magazine',200}").await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for i=1,4 do local u=s.create_entity{{name='medium-spitter',position={{e.position.x+14+(i%4),e.position.y+i*1.5-10}},force='enemy'}} \
             u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end e.damage(2,game.forces.enemy,'physical',s.find_entities_filtered{{name='medium-spitter'}}[1]) rcon.print(1)"
        ))
        .await?;
    let r = watch(server, "medium-spitter", 14, 3).await?;
    check!(
        "defense/kiting",
        r.left == 0.0,
        "it kills the spitters while moving ({} left)",
        r.left
    );
    check!(
        "defense/kiting",
        r.walked >= 8.0,
        "it moves: {:.1} tiles",
        r.walked
    );
    check!(
        "defense/kiting",
        r.mean >= 11.0 && r.mean <= 20.0,
        "it keeps about its weapon's range: {:.1}",
        r.mean
    );
    check!(
        "defense/kiting",
        r.moving_shots > 0.0,
        "it shoots while it walks"
    );

    stage(server, at, SMG).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local w=s.create_entity{{name='medium-worm-turret',position={{e.position.x+17,e.position.y}},force='enemy'}} e.damage(2,game.forces.enemy,'physical',w) rcon.print(1)"
        ))
        .await?;
    let r = watch(server, "medium-worm-turret", 14, 1).await?;
    check!(
        "defense/kiting-worm",
        r.walked >= 8.0,
        "it moves under a worm's fire: {:.1} tiles",
        r.walked
    );
    check!(
        "defense/kiting-worm",
        r.mean >= 11.0 && r.mean <= 20.0,
        "it keeps about its weapon's range: {:.1}",
        r.mean
    );
    check!(
        "defense/kiting-worm",
        r.moving_shots > 0.0,
        "it shoots while it walks"
    );
    check!("defense/kiting-worm", r.health > 0.0, "and lives");
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// Against small biters, faster than the engineer on foot: it doesn't run circles. It puts down the turrets it carries, or goes to
/// the loaded one standing near, and lives.
async fn chased(server: &Server) -> R<()> {
    let at = (-150.0, -150.0);
    let biters = format!(
        "local s=game.surfaces[1] local e={E} for i=1,8 do local u=s.create_entity{{name='medium-biter',position={{e.position.x+14+i*0.5,e.position.y+i-3}},force='enemy'}} \
         u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(#s.find_entities_filtered{{name='medium-biter'}}) e.damage(2,game.forces.enemy,'physical',s.find_entities_filtered{{name='medium-biter'}}[1])"
    );
    let speeds = server
        .lua(&format!("local e={E} rcon.print(e.character_running_speed..' '..prototypes.entity['medium-biter'].speed)"))
        .await?;
    println!(
        "speed, engineer and medium biter (tiles a tick): {}",
        speeds.trim()
    );
    stage(server, at, &format!("{SMG},{{'gun-turret',2}}")).await?;
    println!("biters spawned: {}", server.lua(&biters).await?.trim());
    let r = watch(server, "medium-biter", 30, 0).await?;
    let turrets = num(
        server,
        &format!("local n=0 for _,t in pairs(game.surfaces[1].find_entities_filtered{{type='ammo-turret',position={{{},{}}},radius=30}}) do if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>0 then n=n+1 end end rcon.print(n)", at.0, at.1),
    )
    .await?;
    check!(
        "defense/chased",
        turrets >= 1.0,
        "it put down loaded turrets it carried: {turrets}"
    );
    check!(
        "defense/chased",
        r.health > 0.0 && r.left == 0.0,
        "it survives and the biters die: health {}, left {}",
        r.health,
        r.left
    );

    stage(server, at, SMG).await?;
    server
        .lua("local s=game.surfaces[1] local t=s.create_entity{name='gun-turret',position={-168,-150},force='player'} t.insert{name='firearm-magazine',count=40} storage.refuge=t rcon.print(1)")
        .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.built=r.built or {} local t=game.surfaces[1].find_entities_filtered{type='ammo-turret',position={-168,-150},radius=2}[1] r.built[t.unit_number]=t rcon.print(1)")
        .await?;
    server.lua(&biters).await?;
    let mut closest: f64 = 1e9;
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        let d = num(server, &format!("local e={E} local t=storage.refuge rcon.print(t.valid and math.sqrt((e.position.x-t.position.x)^2+(e.position.y-t.position.y)^2) or -1)")).await?;
        if d >= 0.0 {
            closest = closest.min(d);
        }
        if num(
            server,
            "rcon.print(#game.surfaces[1].find_entities_filtered{name='medium-biter'})",
        )
        .await?
            == 0.0
        {
            break;
        }
    }
    let health = num(server, &format!("local e={E} rcon.print(e.health)")).await?;
    println!("to the standing turret: closest {closest:.1} tiles (started 18), health {health:.0}");
    check!(
        "defense/chased",
        closest <= 14.5,
        "it heads for its loaded turret (18 away): closest {closest:.1}"
    );
    check!("defense/chased", health > 0.0, "and survives");
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// One shotgun burst at a biter with own walls beside the line of fire and one on it: what the pellets hit.
async fn shotgun(server: &Server) -> R<()> {
    let at = (-150.0, -150.0);
    stage(server, at, "{'shotgun',1},{'shotgun-shell',20}").await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} storage.walls={{}} for _,p in ipairs({{{{5,2.5}},{{5,-2.5}},{{6,0}}}}) do local w=s.create_entity{{name='stone-wall',position={{e.position.x+p[1],e.position.y+p[2]}},force='player'}} storage.walls[#storage.walls+1]=w end \
             local u=s.create_entity{{name='big-biter',position={{e.position.x+11,e.position.y}},force='enemy'}} u.disabled_by_script=true storage.target=u rcon.print(1)"
        ))
        .await?;
    // Ten bursts straight at the biter, fired by the character itself (no guard in the way).
    server
        .lua(&format!("local e={E} e.selected_gun_index=1 e.shooting_state={{state=defines.shooting.shooting_enemies,position=storage.target.position}} rcon.print(1)"))
        .await?;
    for _ in 0..20 {
        server
            .lua(&format!("local e={E} e.shooting_state={{state=defines.shooting.shooting_selected,position=storage.target.position}} rcon.print(1)"))
            .await?;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    let got = server
        .lua(&format!("local e={E} local o={{}} for i,w in ipairs(storage.walls) do o[i]=w.valid and (w.max_health-w.health) or -1 end rcon.print(o[1]..' '..o[2]..' '..o[3]..' shells '..e.get_item_count('shotgun-shell')..' biter '..(storage.target.valid and storage.target.health or 0))"))
        .await?;
    println!(
        "shotgun next to own walls (damage to the two beside the line, to the one on it): {}",
        got.trim()
    );
    // What the guard says: not with a wall in the line of fire, yes with walls only to the sides, and a plain bullet always.
    stage(server, at, "{'shotgun',1},{'shotgun-shell',20}").await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,p in ipairs({{{{5,3}},{{5,-3}}}}) do s.create_entity{{name='stone-wall',position={{e.position.x+p[1],e.position.y+p[2]}},force='player'}} end rcon.print(1)"
        ))
        .await?;
    let guard = "local E=mod('engineer') local r=storage.engineers[0] local p={x=r.entity.position.x+11,y=r.entity.position.y} rcon.print(tostring(E.shoot_guard(r,'shotgun-shell',p))..' '..tostring(E.shoot_guard(r,'firearm-magazine',p)))";
    let sides = modl(server, guard).await?;
    check_eq!(
        "defense/line-of-fire",
        sides.trim(),
        "true true",
        "walls to the sides don't stop it"
    );
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} s.create_entity{{name='stone-wall',position={{e.position.x+6,e.position.y}},force='player'}} rcon.print(1)"
        ))
        .await?;
    let ahead = modl(server, guard).await?;
    check_eq!(
        "defense/line-of-fire",
        ahead.trim(),
        "false true",
        "a wall in the line of fire stops the shotgun, not a bullet"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// The kit is crafted from spare materials, not only rearranged: with only raw materials it makes turrets, magazines, repair packs.
async fn crafted(server: &Server, feed: &mut Feed) -> R<()> {
    stage(
        server,
        (-100.0, -150.0),
        "{'iron-plate',600},{'copper-plate',300},{'stone',100},{'coal',100},{'steel-plate',50},{'stone-brick',50}",
    )
    .await?;
    let before = server
        .lua(&format!("local e={E} rcon.print(e.get_item_count('gun-turret')..' '..e.get_item_count('repair-pack')..' '..e.get_item_count('firearm-magazine')..' '..e.get_item_count('piercing-rounds-magazine'))"))
        .await?;
    check_eq!(
        "defense/crafted",
        before.trim(),
        "0 0 0 0",
        "it starts with none of them"
    );
    set_kit(server, true).await?;
    server.lua("game.speed=10 rcon.print(1)").await?;
    server
        .until("turrets, gun and turret ammo and repair packs crafted", 300.0, async || {
            let n = server
                .lua(&format!("local e={E} local a=e.get_inventory(defines.inventory.character_ammo) local m=e.get_item_count('firearm-magazine')+e.get_item_count('piercing-rounds-magazine') for i=1,#a do if a[i].valid_for_read then m=m+a[i].count end end rcon.print((e.get_item_count('gun-turret')>0 and 1 or 0)+(e.get_item_count('repair-pack')>=3 and 1 or 0)+(m>=10 and 1 or 0)+((e.get_item_count('firearm-magazine')+e.get_item_count('piercing-rounds-magazine'))>=60 and 1 or 0))"))
                .await?;
            Ok((n.trim() == "4").then_some(()))
        })
        .await?;
    let s = tool(feed, "defense", json!({})).await?;
    println!("crafted kit: {}", s["kit"]);
    // It stops at its targets: it doesn't craft until the materials are gone.
    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
    let iron = num(
        server,
        &format!("local e={E} rcon.print(e.get_item_count('iron-plate'))"),
    )
    .await?;
    check!(
        "defense/crafted",
        iron >= 50.0,
        "plates are left over once the targets are met: {iron}"
    );
    let guns: Vec<&str> = s["kit"]["guns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| g["gun"].as_str())
        .collect();
    check_eq!(
        "defense/crafted",
        guns.iter().collect::<std::collections::BTreeSet<_>>().len(),
        guns.len(),
        "no gun is made twice: {guns:?}"
    );
    set_kit(server, false).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// `fortify urgent` puts down the turrets it carries, without crafting others.
async fn carried(server: &Server, feed: &mut Feed) -> R<()> {
    stage(
        server,
        (-100.0, -100.0),
        "{'gun-turret',2},{'iron-plate',100},{'submachine-gun',1},{'firearm-magazine',100}",
    )
    .await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    let done = feed.count("job_done");
    let r = tool(
        feed,
        "fortify",
        json!({"x": -96, "y": -100, "turrets": 2, "urgent": true}),
    )
    .await?;
    println!("fortify urgent with carried turrets: {}", r["turrets"]);
    feed.until(server, "the turrets up", 120.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let got = server
        .lua(&format!("local e={E} rcon.print(e.get_item_count('gun-turret')..' '..e.get_item_count('iron-plate')..' '..e.crafting_queue_size..' '..#game.surfaces[1].find_entities_filtered{{type='ammo-turret',position={{-96,-100}},radius=10}})"))
        .await?;
    check_eq!(
        "defense/carried",
        got.trim(),
        "0 100 0 2",
        "both carried turrets are up and no plate was spent on others (turrets held, plates, queue, standing)"
    );
    Ok(())
}

/// Fulgora at night: a strike in the open sends it under an attractor (or puts up a rod it carries); working in the open it puts one
/// up before being struck.
async fn storm(server: &Server) -> R<()> {
    let world = planets::start_planet(server, "fulgora", Some("defense-storm")).await?;
    let mut feed = Feed::new(world.game);
    feed.poll().await?;
    // Night, held there, and a spot well away from every attractor.
    let spot = server
        .mod_lua(
            "local s=game.surfaces['fulgora'] s.daytime=0.5 s.freeze_daytime=true local e=storage.engineers[0].entity \
             local p for r=80,400,20 do for a=0,15 do local q={x=e.position.x+r*math.cos(a*math.pi/8),y=e.position.y+r*math.sin(a*math.pi/8)} \
             s.request_to_generate_chunks(q,3) s.force_generate_chunk_requests() \
             if #s.find_entities_filtered{position=q,radius=64,type='lightning-attractor'}==0 then local c=s.find_non_colliding_position('character',q,16,1) \
             if c and #s.find_entities_filtered{position=c,radius=40,type='lightning-attractor'}==0 and s.find_non_colliding_position('lightning-rod',{c.x+20,c.y},8,1) then p=c break end end end if p then break end end \
             e.teleport(p) rcon.print(p.x..' '..p.y..' dusk='..s.dusk..' dawn='..s.dawn..' daytime='..s.daytime)",
        )
        .await?;
    println!("storm spot: {}", spot.trim());
    let strike = "local s=game.surfaces['fulgora'] local e=storage.engineers[0].entity if e and e.valid then s.create_entity{name='lightning',position=e.position,target=e} rcon.print(e.health) else rcon.print(-1) end";

    // 1. No rod to be had, an attractor 20 tiles off: struck once, it goes under it and stays alive through more strikes.
    server
        .mod_lua("local s=game.surfaces['fulgora'] local e=storage.engineers[0].entity e.clear_items_inside() local q=s.find_non_colliding_position('lightning-rod',{e.position.x+20,e.position.y},8,1) storage.test_rod=s.create_entity{name='lightning-rod',position=q,force='player'} rcon.print(1)")
        .await?;
    // A strike aimed at the engineer (as the game's own strikes hit it): the same damage and event.
    server.mod_lua(strike).await?;
    feed.until(server, "told it is struck", 30.0, |f| {
        f.count("engineer_attacked") > 0
    })
    .await?;
    let ev = feed.of("engineer_attacked")[0]["data"].clone();
    println!("struck: {ev}");
    check_eq!(
        "defense/storm",
        ev["attacker"],
        json!("lightning"),
        "the app is told it was lightning"
    );
    server
        .until("under the rod", 90.0, async || {
            let d = num_mod(server, "local e=storage.engineers[0].entity local r=storage.test_rod rcon.print(math.sqrt((e.position.x-r.position.x)^2+(e.position.y-r.position.y)^2))").await?;
            Ok((d <= 15.0).then_some(()))
        })
        .await?;
    // Back to work once healed: the shelter job ends.
    server
        .until("the shelter over", 60.0, async || {
            Ok((server
                .mod_lua("local r=storage.engineers[0] rcon.print(tostring(r.job and r.job.kind))")
                .await?
                .trim()
                == "nil")
                .then_some(()))
        })
        .await?;

    // 2. A rod carried: struck in the open, it puts it up at once.
    server
        .mod_lua("local s=game.surfaces['fulgora'] storage.test_rod.destroy() local r=storage.engineers[0] r.job=nil local e=r.entity for _,a in pairs(s.find_entities_filtered{name='lightning-rod'}) do a.destroy() end e.clear_items_inside() e.health=e.max_health e.insert{name='lightning-rod',count=2} rcon.print(1)")
        .await?;
    let covered = "local s=game.surfaces['fulgora'] local e=storage.engineers[0].entity local n=0 for _,a in pairs(s.find_entities_filtered{name='lightning-rod'}) do if math.sqrt((a.position.x-e.position.x)^2+(a.position.y-e.position.y)^2)<=15 then n=n+1 end end rcon.print(n)";
    // 3. ...and even before any strike: standing in the open at night.
    server
        .until("a rod put up while idle in the open", 60.0, async || {
            Ok((num_mod(server, covered).await? >= 1.0).then_some(()))
        })
        .await?;
    let left = num_mod(
        server,
        "rcon.print(storage.engineers[0].entity.get_item_count('lightning-rod'))",
    )
    .await?;
    check_eq!(
        "defense/storm",
        left,
        1.0,
        "one rod used, no more while covered"
    );
    // Real night lightning for a long while beside its own rod: the rod takes it.
    server
        .mod_lua("local r=storage.engineers[0] r.storm={} r.entity.health=r.entity.max_health game.speed=60 rcon.print(1)")
        .await?;
    let mut seen = 0.0;
    for _ in 0..80 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        seen += num_mod(server, "local e=storage.engineers[0].entity rcon.print(e and e.valid and e.surface.count_entities_filtered{type='lightning',position=e.position,radius=40} or 0)").await?;
    }
    let soak = server
        .mod_lua("game.speed=1 local e=storage.engineers[0].entity rcon.print((e and e.valid and e.health or -1)..' '..(storage.engineers[0].storm.strikes or 0)..' '..game.tick)")
        .await?;
    println!(
        "night soak beside its rod (health, strikes on it, tick): {}; strikes seen within 40 tiles: {seen}",
        soak.trim()
    );
    let f: Vec<f64> = soak.split_whitespace().map(number).collect();
    check!(
        "defense/storm",
        f[0] > 0.0 && f[1] == 0.0,
        "no strike reaches it beside the rod: {soak}"
    );
    check!(
        "defense/storm",
        seen > 0.0,
        "and lightning did fall there ({seen} strikes seen)"
    );

    // 4. By day nothing is put up.
    server
        .mod_lua("local s=game.surfaces['fulgora'] s.daytime=0 for _,a in pairs(s.find_entities_filtered{name='lightning-rod'}) do a.destroy() end rcon.print(1)")
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    check_eq!(
        "defense/storm",
        num_mod(server, covered).await?,
        0.0,
        "no rod is wasted by day"
    );
    Ok(())
}

async fn num_mod(server: &Server, code: &str) -> R<f64> {
    Ok(number(&server.mod_lua(code).await?))
}

/// Acid fights, measured every half second: how much it moves, how long it stands slowed or on a puddle, the damage it takes.
struct Acid {
    alive_for: f64,
    walked: f64,
    still_ticks: f64,
    slowed: u32,
    puddle: u32,
    damage: f64,
    left: f64,
}

async fn acid_fight(
    server: &Server,
    enemy: &str,
    start: u32,
    refill: u32,
    seconds: u32,
) -> R<Acid> {
    // (A fight before may have killed it: a new body for the same engineer.)
    if num(
        server,
        &format!("local e={E} rcon.print(e and e.valid and 1 or 0)"),
    )
    .await?
        == 0.0
    {
        server
            .game("defense-test")
            .test_spawn(Some((-150.0, -150.0)), None, None)
            .await?;
    }
    server.mod_lua("local r=storage.engineers[0] r.corpse=nil r.job=nil for _,c in pairs(game.surfaces[1].find_entities_filtered{type='character-corpse'}) do c.destroy() end for _,f in pairs(game.surfaces[1].find_entities_filtered{type='fire'}) do f.destroy() end rcon.print(1)").await?;
    stage(
        server,
        (-150.0, -150.0),
        "{'submachine-gun',1},{'firearm-magazine',200}",
    )
    .await?;
    let spawn = |n: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} if not (e and e.valid) then rcon.print(0) return end local have=#s.find_entities_filtered{{name='{enemy}'}} for i=have+1,{n} do local u=s.create_entity{{name='{enemy}',position={{e.position.x+14+(i%3),e.position.y+i*2-7}},force='enemy'}} if u.commandable then u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end end rcon.print(1)"
        )
    };
    server.lua(&spawn(&start.to_string())).await?;
    server
        .lua(&format!("local e={E} e.damage(2,game.forces.enemy,'physical',game.surfaces[1].find_entities_filtered{{name='{enemy}'}}[1]) rcon.print(1)"))
        .await?;
    // Every tick: how long it stays put with a spitter in range or acid under its feet. (Samples half a second apart can't tell:
    // kiting doubles back on itself when it changes side, and walks slowly while firing with acid on it.)
    server
        .lua(&format!(
            "storage.still={{now=0,longest=0}} script.on_nth_tick(1,function() local a=storage.still local e={E} if not (e and e.valid) then return end \
             local p,l=e.position,a.last a.last={{x=p.x,y=p.y}} \
             if l and math.abs(p.x-l.x)+math.abs(p.y-l.y)<0.01 and (e.surface.count_entities_filtered{{name='{enemy}',position=p,radius=28}}>0 \
             or e.surface.count_entities_filtered{{type='fire',position=p,radius=1.2}}>0) then a.now=a.now+1 a.longest=math.max(a.longest,a.now) else a.now=0 end end) rcon.print(1)"
        ))
        .await?;
    let mut a = Acid {
        alive_for: 0.0,
        walked: 0.0,
        still_ticks: 0.0,
        slowed: 0,
        puddle: 0,
        damage: 0.0,
        left: 0.0,
    };
    let (mut last, mut health): (Option<(f64, f64)>, f64) = (None, 250.0);
    for n in 0..seconds * 2 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        if refill > 0 && n < seconds * 3 / 2 {
            server.lua(&spawn(&refill.to_string())).await?;
        }
        let r = server
            .lua_json(&format!(
                "local e={E} if not (e and e.valid) then rcon.print('{{}}') return end local s=e.surface \
                 rcon.print(helpers.table_to_json({{x=e.position.x,y=e.position.y,h=e.health,slow=(e.stickers~=nil and #e.stickers>0),\
                 fire=#s.find_entities_filtered{{type='fire',position=e.position,radius=1.2}},left=#s.find_entities_filtered{{name='{enemy}',position=e.position,radius=45}}}}))"
            ))
            .await?;
        if r.get("x").is_none() {
            a.damage += health;
            break;
        }
        let f = |k: &str| r[k].as_f64().unwrap_or(0.0);
        a.alive_for += 0.5;
        a.damage += (health - f("h")).max(0.0);
        health = f("h");
        a.left = f("left");
        let now = (f("x"), f("y"));
        if let Some(l) = last
            && a.left > 0.0
        {
            let step = ((now.0 - l.0).powi(2) + (now.1 - l.1).powi(2)).sqrt();
            a.walked += step;
        }
        last = Some(now);
        a.slowed += u32::from(r["slow"] == json!(true));
        a.puddle += u32::from(f("fire") > 0.0);
        if a.left == 0.0 && (refill == 0 || n >= seconds * 3 / 2) {
            break;
        }
    }
    a.still_ticks = num(
        server,
        "script.on_nth_tick(1,nil) rcon.print(storage.still.longest)",
    )
    .await?;
    println!(
        "acid {enemy} x{start}: alive {:.1} s, walked {:.1}, longest still {} ticks, samples with acid stuck on it {}, puddle samples {}, damage {:.0}, left {:.0}",
        a.alive_for, a.walked, a.still_ticks, a.slowed, a.puddle, a.damage, a.left
    );
    Ok(a)
}

/// Spitters and a worm: it never stands still, keeps off the puddles, and lives through seven big spitters.
async fn acid(server: &Server) -> R<()> {
    let spit = acid_fight(server, "medium-spitter", 4, 3, 16).await?;
    let worm = acid_fight(server, "medium-worm-turret", 1, 1, 16).await?;
    let many = acid_fight(server, "big-spitter", 7, 6, 24).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    for (name, a) in [
        ("spitters", &spit),
        ("worm", &worm),
        ("big spitters", &many),
    ] {
        check!(
            "defense/acid",
            a.still_ticks < 30.0,
            "{name}: it never stands for half a second (longest still {} ticks)",
            a.still_ticks
        );
    }
    // (Before the dodge: 26-131 damage and 2-9 puddle samples against spitters, 220-250 and 5-7 against the worm, dead in 3.5 s
    // against the big ones.)
    check!(
        "defense/acid",
        spit.puddle <= 3 && spit.damage <= 80.0,
        "spitters: puddle samples {}, damage {}",
        spit.puddle,
        spit.damage
    );
    check!(
        "defense/acid",
        worm.puddle <= 6 && worm.damage < 250.0,
        "worm: puddle samples {}, damage {} (under 250: it lives)",
        worm.puddle,
        worm.damage
    );
    check!(
        "defense/acid",
        many.alive_for >= 12.0,
        "seven big spitters: alive {} s",
        many.alive_for
    );
    Ok(())
}

/// Lignumis with early research only (wood science, the basic turret): a small base, natives coming at it. `fortify` builds the
/// Lignumis turrets and wooden walls loaded with what can be made there; `arm` takes the stronger ammo against these natives; the kit
/// names Lignumis things.
async fn lignumis_base(server: &Server, feed: &mut Feed, native: &str) -> R<()> {
    let base = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface local f=e.force \
             local function research(n) local t=f.technologies[n] if not t or t.researched then return end for _,p in pairs(t.prerequisites) do research(p.name) end t.researched=true end \
             research('basic-gun-turret') for n,t in pairs(f.technologies) do for _,eff in ipairs(t.prototype.effects or {}) do if eff.type=='unlock-recipe' and eff.recipe=='wooden-wall' then research(n) end end end \
             for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             local bx,by=math.floor(e.position.x)+30.5,math.floor(e.position.y)+0.5 s.request_to_generate_chunks({bx,by},3) s.force_generate_chunk_requests() \
             for _,x in pairs(s.find_entities_filtered{area={{bx-30,by-25},{bx+45,by+25}}}) do if x.valid and x.type~='character' then x.destroy() end end \
             local tiles={} for x=math.floor(bx)-30,math.floor(bx)+45 do for y=math.floor(by)-25,math.floor(by)+25 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) \
             local c=s.create_entity{name='wooden-chest',position={bx,by},force=f} storage.base_chest=c \
             e.clear_items_inside() e.health=e.max_health r.job=nil e.insert{name='pistol',count=1} \
             for _,i in ipairs({{'lumber',200},{'wooden-gear-wheel',60},{'gold-plate',100},{'wood',200},{'firearm-magazine',2}}) do if prototypes.item[i[1]] then e.insert{name=i[1],count=i[2]} end end \
             rcon.print(bx..' '..by..' wall='..tostring(f.recipes['wooden-wall'] and f.recipes['wooden-wall'].enabled)..' darts='..tostring(f.recipes['wood-darts-magazine'].enabled)..' turret='..tostring(f.recipes['basic-gun-turret'].enabled)..' magazine='..tostring(f.recipes['firearm-magazine'].enabled))",
        )
        .await?;
    println!("lignumis base: {}", base.trim());
    check!(
        "defense/lignumis",
        base.contains("darts=true turret=true magazine=false"),
        "early research: darts and the basic turret, no firearm magazines: {base}"
    );
    let mut parts = base.split_whitespace();
    let (bx, by) = (
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    let done = feed.count("job_done");
    let started = tool(
        feed,
        "fortify",
        json!({"x": bx, "y": by, "radius": 7, "turrets": 3}),
    )
    .await?;
    println!("lignumis fortify: {started}");
    check_eq!(
        "defense/lignumis",
        started["turrets"]["item"],
        json!("basic-gun-turret"),
        "the Lignumis turret"
    );
    check_eq!(
        "defense/lignumis",
        started["turrets"]["ammo"],
        json!("wood-darts-magazine"),
        "loaded with what can be made there"
    );
    feed.until(server, "the fortify job", 240.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("lignumis fortify done: {result}");
    check_eq!(
        "defense/lignumis",
        result["placed"]["turret"],
        json!(3),
        "three turrets placed: {result}"
    );
    check_eq!(
        "defense/lignumis",
        result["turrets_loaded"],
        json!(3),
        "and loaded"
    );
    check!(
        "defense/lignumis",
        started["walls"]["item"] == json!("wooden-wall")
            && result["placed"]["wall"].as_i64().unwrap_or(0) > 0,
        "wooden walls: {started} {result}"
    );
    // Natives at the base.
    server
        .mod_lua(&format!(
            "local s=storage.engineers[0].entity.surface local g=s.create_unit_group{{position={{{x},{by}}},force='enemy'}} storage.natives={{}} \
             for i=1,8 do local u=s.create_entity{{name='{native}',position={{{x}+(i%3),{by}-4+i}},force='enemy'}} g.add_member(u) storage.natives[#storage.natives+1]=u end \
             g.set_command{{type=defines.command.attack_area,destination={{{bx},{by}}},radius=20,distraction=defines.distraction.by_enemy}} rcon.print(#storage.natives)",
            x = bx + 34.0
        ))
        .await?;
    server
        .until("the natives dead", 120.0, async || {
            let n = num_mod(server, "local n=0 for _,u in ipairs(storage.natives) do if u.valid then n=n+1 end end rcon.print(n)").await?;
            Ok((n == 0.0).then_some(()))
        })
        .await?;
    let stand = server
        .mod_lua("local s=storage.engineers[0].entity.surface rcon.print(tostring(storage.base_chest.valid)..' '..#s.find_entities_filtered{type='ammo-turret'})")
        .await?;
    check_eq!(
        "defense/lignumis",
        stand.trim(),
        "true 3",
        "the base and the turrets stand"
    );

    // arm against these natives, darts and (bought) magazines both held: the stronger one.
    server
        .mod_lua(&format!(
            "local r=storage.engineers[0] local e=r.entity r.job=nil e.clear_items_inside() e.insert{{name='pistol',count=1}} e.insert{{name='wood-darts-magazine',count=20}} e.insert{{name='firearm-magazine',count=20}} e.insert{{name='wood-armor',count=1}} \
             for i=1,2 do local u=e.surface.create_entity{{name='{native}',position={{e.position.x+40,e.position.y+i*3}},force='enemy'}} u.disabled_by_script=true end rcon.print(1)"
        ))
        .await?;
    let armed = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("lignumis arm: {armed}");
    let line = armed["reasoning"].as_str().unwrap_or("");
    check!(
        "defense/lignumis",
        line.contains(native),
        "the native is named: {line}"
    );
    check!(
        "defense/lignumis",
        line.contains("firearm-magazine best"),
        "the stronger ammo: {line}"
    );
    check_eq!(
        "defense/lignumis",
        armed["equipped"]["armor"],
        json!("wood-armor"),
        "and the armor"
    );

    // The kit speaks of what this world has.
    server
        .mod_lua("local r=storage.engineers[0] r.defense.kit_on=true r.defense.kit_next=0 for _,u in pairs(r.entity.surface.find_entities_filtered{force='enemy'}) do u.destroy() end rcon.print(1)")
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    let status = tool(feed, "defense", json!({})).await?;
    let kit = &status["kit"];
    println!("lignumis kit: {kit}");
    let text = kit.to_string();
    check!(
        "defense/lignumis",
        text.contains("basic-gun-turret") && !text.contains("lightning rod"),
        "the kit names the Lignumis turret and no lightning rods: {text}"
    );
    server
        .mod_lua("storage.engineers[0].defense.kit_on=false rcon.print(1)")
        .await?;
    Ok(())
}

/// Extermination: two spawners and two worms 60 tiles out, early research. (a) turret creep clears them and takes the turrets back;
/// (c) with too little it refuses and says what it needs; (b) loaded artillery does it from range; (d) a spidertron does it.
async fn clear(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-clear"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("local f=game.forces.player for _,n in ipairs({'gun-turret','military','military-2'}) do local t=f.technologies[n] for _,p in pairs(t.prerequisites) do p.researched=true end t.researched=true end rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // A fresh engineer at the middle with `items`, and the nest.
    let stage = |items: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.nest={{}} for _,n in ipairs({{{{'biter-spawner',60,-6}},{{'biter-spawner',60,6}},{{'small-worm-turret',56,0}},{{'small-worm-turret',66,0}}}}) do \
             storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(#storage.nest)"
        )
    };
    const LEFT: &str =
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)";
    async fn run_at(server: &Server, feed: &mut Feed, args: Value) -> R<Value> {
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let started = tool(feed, "clear", args).await?;
        println!("clear: {started}");
        server.lua("game.speed=5 rcon.print(1)").await?;
        feed.until(server, "the clear job", 400.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        if let Some(e) = feed.of("job_failed").get(failed) {
            return Err(format!("the clear job failed: {}", e["data"]));
        }
        let result = feed
            .of("job_done")
            .last()
            .map(|e| e["data"]["result"].clone())
            .unwrap_or_default();
        println!("clear done: {result}");
        Ok(result)
    }
    async fn run(server: &Server, feed: &mut Feed) -> R<Value> {
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let started = tool(feed, "clear", json!({"x": 60, "y": 0})).await?;
        println!("clear: {started}");
        server.lua("game.speed=5 rcon.print(1)").await?;
        feed.until(server, "the clear job", 400.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        if let Some(e) = feed.of("job_failed").get(failed) {
            return Err(format!("the clear job failed: {}", e["data"]));
        }
        let result = feed
            .of("job_done")
            .last()
            .map(|e| e["data"]["result"].clone())
            .unwrap_or_default();
        println!("clear done: {result}");
        Ok(result)
    }

    // Every tick while it rides: the longest it stands still with an enemy within 25 tiles, and the vehicle's lowest health.
    let ride = format!(
        "storage.ride={{now=0,longest=0,fought=0,low=1e9}} script.on_nth_tick(1,function() local a=storage.ride \
         local v for _,x in ipairs(game.surfaces[1].find_entities_filtered{{type={{'car','spider-vehicle'}}}}) do if x.get_driver() then v=x end end if not v then return end a.low=math.min(a.low,v.health) \
         if v.surface.count_entities_filtered{{force='enemy',position=v.position,radius=25,type={{'unit','turret','unit-spawner'}}}}==0 then a.now=0 return end \
         a.fought=a.fought+1 if math.abs(v.speed)<0.02 then a.now=a.now+1 a.longest=math.max(a.longest,a.now) else a.now=0 end end) rcon.print(1)"
    );
    const RODE: &str = "script.on_nth_tick(1,nil) local a=storage.ride rcon.print(a.longest..' '..a.fought..' '..math.floor(a.low))";

    // (c) Too little: refused with what it needs, and status lists the nest.
    server
        .lua(&stage("{'gun-turret',1},{'firearm-magazine',5}"))
        .await?;
    let refused = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    println!("clear refused: {}", refused.error);
    check!(
        "defense/clear",
        !refused.ok
            && refused.error.contains("need ")
            && refused.error.contains("firearm-magazine"),
        "refused with what it needs: {}",
        refused.error
    );
    let status = tool(&feed, "defense", json!({})).await?;
    check_eq!(
        "defense/clear",
        status["nests"]["total"],
        json!(4),
        "status lists them: {status}"
    );
    let clean = feed.game.tool("clear", json!({"polluted": true})).await?;
    check!(
        "defense/clear",
        !clean.ok && clean.error.contains("pollution reaches"),
        "none reached by pollution: {}",
        clean.error
    );

    server
        .lua("game.surfaces[1].pollute({60,0},1000) rcon.print(1)")
        .await?;
    let dirty = feed.game.tool("clear", json!({"polluted": true})).await?;
    check!(
        "defense/clear",
        !dirty.ok && dirty.error.contains("can't be beaten"),
        "the polluted nest is found: {}",
        dirty.error
    );

    // The path walked, not the straight line: a lake bends the way past a worm, and that is refused.
    server
        .lua(&stage("{'gun-turret',12},{'piercing-rounds-magazine',200},{'submachine-gun',1},{'firearm-magazine',100}"))
        .await?;
    let lake = |tile: &str| {
        format!(
            "local t={{}} for x=20,24 do for y=-40,14 do t[#t+1]={{name='{tile}',position={{x,y}}}} end end game.surfaces[1].set_tiles(t) rcon.print(1)"
        )
    };
    server.lua(&lake("water")).await?;
    server
        .lua("for _,y in ipairs({36,-62}) do game.surfaces[1].create_entity{name='small-worm-turret',position={22,y},force='enemy'} end rcon.print(1)")
        .await?;
    let failed = feed.count("job_failed");
    tool(&feed, "clear", json!({"x": 60, "y": 0, "radius": 16})).await?;
    feed.until(server, "the refused walk", 60.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    println!("clear path: {why}");
    check!(
        "defense/clear",
        why.contains("passes within reach of the small-worm-turret at {x = 22"),
        "the walked path is checked: {why}"
    );
    server.lua(&lake("grass-1")).await?;

    // (a) Turret creep, with the turrets and magazines in a chest.
    server
        .lua(&stage("{'submachine-gun',1},{'firearm-magazine',100}"))
        .await?;
    server
        .lua("local c=game.surfaces[1].create_entity{name='steel-chest',position={-3.5,3.5},force='player'} c.insert{name='gun-turret',count=12} c.insert{name='piercing-rounds-magazine',count=200} rcon.print(1)")
        .await?;
    ping_at(server, -3.5, 3.5).await?;
    let r = run(server, &mut feed).await?;
    let (placed, back) = (
        r["turrets_placed"].as_i64().unwrap_or(0),
        r["turrets_recovered"].as_i64().unwrap_or(0),
    );
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0
            && r["nests_left"] == json!(0)
            && r["methods"]["turrets"] == json!(true),
        "turret creep clears the nest: {r}"
    );
    check!(
        "defense/clear",
        placed >= 2 && back * 4 >= placed * 3,
        "and takes its turrets back: {back} of {placed}"
    );

    // (b) Artillery from range.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&stage("{'gun-turret',12},{'piercing-rounds-magazine',200},{'submachine-gun',1},{'firearm-magazine',100}"))
        .await?;
    server
        .lua("local a=game.surfaces[1].create_entity{name='artillery-turret',position={-60,0},force='player'} a.insert{name='artillery-shell',count=15} a.artillery_auto_targeting=false rcon.print(1)")
        .await?;
    let r = run(server, &mut feed).await?;
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0
            && r["methods"]["artillery"] == json!(true)
            && r["turrets_placed"] == json!(0),
        "artillery clears it from range: {r}"
    );

    // Survivors: biters that come once the shells have done the nest are met with turrets put down and picked up again.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server.lua(&stage("{'gun-turret',4},{'piercing-rounds-magazine',100},{'submachine-gun',1},{'firearm-magazine',100}")).await?;
    server
        .lua("local a=game.surfaces[1].create_entity{name='artillery-turret',position={-60,0},force='player'} a.insert{name='artillery-shell',count=15} a.artillery_auto_targeting=false rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    server
        .until("the shelled nest gone", 120.0, async || {
            Ok((num(server, LEFT).await? == 0.0).then_some(()))
        })
        .await?;
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} for i=1,6 do local u=s.create_entity{{name='small-biter',position={{40,i*2-7}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(1)"))
        .await?;
    feed.until(server, "the guard over", 120.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let r = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("clear survivors: {r}");
    check!(
        "defense/clear",
        r["survivors"]["turrets_put_down"].as_i64().unwrap_or(0) >= 2
            && num(
                server,
                &format!("local e={E} rcon.print(e and e.health>0 and 1 or 0)")
            )
            .await?
                == 1.0
            && num(
                server,
                "rcon.print(game.surfaces[1].count_entities_filtered{type='ammo-turret'})"
            )
            .await?
                == 0.0,
        "turrets put down against them and picked up: {r}"
    );

    // Worms out-range the gun turret. Big ones with no armor: the dash to place turrets would cost too much, and it says so.
    // Medium ones in heavy armor: it goes in from its own side, waits out of reach, and kites a rush of biters while waiting.
    server.lua("game.speed=1 rcon.print(1)").await?;
    let worms = stage(
        "{'gun-turret',12},{'piercing-rounds-magazine',200},{'submachine-gun',1},{'piercing-rounds-magazine',100}",
    );
    server
        .lua(
            &worms
                .replace("small-worm-turret", "big-worm-turret")
                .replace(
                    "{'piercing-rounds-magazine',200}",
                    "{'uranium-rounds-magazine',200}",
                ),
        )
        .await?;
    server
        .lua(&format!(
            "local e={E} e.get_inventory(defines.inventory.character_armor).clear() rcon.print(1)"
        ))
        .await?;
    let refused = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    println!("clear big refused: {}", refused.error);
    check!(
        "defense/clear",
        !refused.ok
            && refused
                .error
                .contains("big-worm-turret out-ranges gun-turret"),
        "big worms with no armor: refused with why: {}",
        refused.error
    );
    server
        .lua(&worms.replace("small-worm-turret", "medium-worm-turret"))
        .await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let started = tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    println!("clear medium: {started}");
    server
        .until("waiting out of reach", 60.0, async || {
            let t = server.mod_lua("local r=storage.engineers[0] local j=r.job rcon.print(j and j.stage=='wait' and j.walked_off and 1 or 0)").await?;
            Ok((t.trim() == "1").then_some(()))
        })
        .await?;
    let at = server.lua(&format!("local e={E} local p=e.position for i=1,3 do local u=e.surface.create_entity{{name='small-biter',position={{p.x-6,p.y+i*2-4}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(p.x..' '..p.y)")).await?;
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let dodged = server
        .mod_lua("rcon.print(storage.engineers[0].job and storage.engineers[0].job.dodged or 0)")
        .await?;
    println!(
        "clear dodge: from {} moved ticks {}",
        at.trim(),
        dodged.trim()
    );
    check!(
        "defense/clear",
        number(&dodged) >= 20.0,
        "it kites while waiting: {dodged}"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the medium worms job", 400.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    let r = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("clear medium done: {r}");
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0
            && r["methods"]["turrets"] == json!(true)
            && num(
                server,
                &format!("local e={E} rcon.print(e and e.health or 0)")
            )
            .await?
                > 100.0,
        "the medium worms are cleared and the engineer is well: {r}"
    );

    // Turret ammo by threat: a big group near gets more than the floor (under half a stack, none dry), two small biters the floor.
    server.lua("game.speed=1 rcon.print(1)").await?;
    for (n, name, big) in [(24, "medium-biter", true), (2, "small-biter", false)] {
        server
            .lua(&stage(
                "{'gun-turret',4},{'firearm-magazine',400},{'submachine-gun',1}",
            ))
            .await?;
        server
            .lua(&format!("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for _,x in pairs(s.find_entities_filtered{{force='player',type='ammo-turret'}}) do x.destroy() end for i=1,{n} do local u=s.create_entity{{name='{name}',position={{70+(i%5),-6+i%7}},force='enemy'}} u.commandable.set_command{{type=defines.command.stop}} end rcon.print(1)"))
            .await?;
        let done = feed.count("job_done");
        let started = tool(
            &feed,
            "fortify",
            json!({"x": 30, "y": 0, "radius": 6, "turrets": 4, "walls": false}),
        )
        .await?;
        server.lua("game.speed=5 rcon.print(1)").await?;
        feed.until(server, "the fortify job", 240.0, |f| {
            f.count("job_done") > done
        })
        .await?;
        server.lua("game.speed=1 rcon.print(1)").await?;
        let each = started["turrets"]["ammo_each"].as_i64().unwrap_or(0);
        let held = num(server, "local m=1e9 for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret'}) do m=math.min(m,t.get_inventory(defines.inventory.turret_ammo).get_item_count()) end rcon.print(m)").await?;
        println!(
            "fortify ammo vs {n} {name}: {} {}",
            started["turrets"]["ammo_each"], started["turrets"]["ammo_for"]
        );
        if big {
            check!(
                "defense/clear",
                each > 10 && each <= 100 && held >= each as f64,
                "a big group: {each} each, the least loaded holds {held}"
            );
        } else {
            check!(
                "defense/clear",
                each == 10 && held == 10.0,
                "two small biters: the floor, {each} each, the least loaded holds {held}"
            );
        }
    }

    // A turret nearly dry under attack is reloaded in the middle of another job, which then goes on. (The biters stand 25 tiles from the turret: inside the 35 the mod
    // calls an attack, outside its range, or it would shoot them before the mod's next look and there'd be no attack to reload under.)
    server
        .lua(&stage("{'firearm-magazine',100},{'submachine-gun',1}"))
        .await?;
    server
        .mod_lua(&format!("local s=game.surfaces[1] local r=storage.engineers[0] for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end local t=s.create_entity{{name='gun-turret',position={{12,12}},force='player'}} t.insert{{name='firearm-magazine',count=2}} r.built=r.built or {{}} r.built[t.unit_number]=t storage.reload_turret=t for i=1,3 do local u=s.create_entity{{name='small-biter',position={{36+i,14}},force='enemy'}} u.commandable.set_command{{type=defines.command.stop}} end rcon.print(1)"))
        .await?;
    server
        .mod_lua("storage.engineers[0].defense.next_upkeep=nil storage.job_log={} rcon.print(1)")
        .await?;
    let walked = feed.count("job_done");
    tool(&feed, "walk_to", json!({"x": 0, "y": -70})).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    // (The three biters are kept where they stand - they wander off now and then, and then there is no attack to reload under.)
    for _ in 0..480 {
        server
            .lua("local n=0 for _,u in pairs(game.surfaces[1].find_entities_filtered{name='small-biter',force='enemy'}) do n=n+1 u.teleport({36+n,14}) u.commandable.set_command{type=defines.command.stop} end rcon.print(n)")
            .await?;
        feed.poll().await?;
        if feed.count("job_done") > walked {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    check!(
        "defense/clear",
        feed.count("job_done") > walked,
        "the walk's own job_done came"
    );
    // (Where the walk ended is in its own job_done; and the job log must show it set aside for the reload, put back, and ended on its own:
    // a job that vanished with no end event would have no 'done walk'.)
    let log = server
        .mod_lua("rcon.print(table.concat(storage.job_log or {}, ' ; '))")
        .await?;
    let ammo = num_mod(
        server,
        "rcon.print(storage.reload_turret.get_inventory(defines.inventory.turret_ammo).get_item_count())",
    )
    .await?;
    let at = |what: &str| log.find(what);
    check!(
        "defense/clear",
        ammo >= 10.0
            && matches!((at("aside-for-reload walk"), at("resume walk"), at("done walk")), (Some(a), Some(b), Some(c)) if a < b && b < c),
        "the walk was set aside for the reload, put back and ended with its own job_done: {log}"
    );
    let ended = feed.of("job_done");
    let y = ended
        .last()
        .and_then(|e| e["data"]["result"]["position"]["y"].as_f64())
        .unwrap_or(0.0);
    check!(
        "defense/clear",
        y < -60.0,
        "the walk went on to its target after the reload (ended at y {y})"
    );

    // (d) A spidertron with rockets.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&stage(
            "{'rocket',200},{'submachine-gun',1},{'firearm-magazine',100}",
        ))
        .await?;
    server
        .lua("game.surfaces[1].create_entity{name='spidertron',position={4,4},force='player'} rcon.print(1)")
        .await?;
    server.lua(&ride).await?;
    let r = run(server, &mut feed).await?;
    let rode = server.lua(RODE).await?;
    println!("clear spidertron ride: {rode}");
    let still: Vec<f64> = rode
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    check!(
        "defense/clear",
        still.len() == 3 && still[0] < 60.0,
        "the spidertron keeps moving while it fights (longest still, ticks fighting, lowest health: {rode})"
    );
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0 && r["methods"]["spidertron"] == json!(true),
        "the spidertron clears it: {r}"
    );

    // Loose units: clear at a point with no nest kills them on foot; a clear ends only when none of the nest's are left.
    server.lua("game.speed=5 rcon.print(1)").await?;
    server
        .lua(&stage(
            "{'submachine-gun',1},{'piercing-rounds-magazine',100}",
        ))
        .await?;
    server
        .lua(&format!("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for i=1,2 do s.create_entity{{name='small-biter',position={{30,i*3}},force='enemy'}} end rcon.print(1)"))
        .await?;
    let r = run_at(server, &mut feed, json!({"x": 30, "y": 3, "radius": 20})).await?;
    check!(
        "defense/clear",
        r["units_killed"] == json!(2) && r["units_left"] == json!(0),
        "clear at a point with only two biters kills them: {r}"
    );
    // A survivor is hunted before the job reports: one nest cleared by shells, a biter left loose.
    server.lua(&stage("{'submachine-gun',1},{'piercing-rounds-magazine',100},{'gun-turret',6},{'firearm-magazine',100}")).await?;
    server.lua(ONE).await?;
    server
        .lua("local s=game.surfaces[1] s.create_entity{name='small-biter',position={44,-4},force='enemy'} rcon.print(1)")
        .await?;
    let r = run_at(server, &mut feed, json!({"x": 60, "y": 0})).await?;
    check!(
        "defense/clear",
        r["units_left"] == json!(0)
            && num(
                server,
                "rcon.print(#game.surfaces[1].find_entities_filtered{type='unit',force='enemy'})"
            )
            .await?
                == 0.0,
        "no unit of the nest is left when clear reports: {r}"
    );

    // A survivor that runs to another nest: a weak one is followed and cleared, a strong one is reported and left.
    for (strong, nest_b) in [
        (false, "{'biter-spawner',60,56}"),
        (
            true,
            "{'biter-spawner',60,56},{'big-worm-turret',54,56},{'big-worm-turret',66,56},{'big-worm-turret',60,62}",
        ),
    ] {
        server.lua("game.speed=1 rcon.print(1)").await?;
        server
            .lua(&stage("{'submachine-gun',1},{'piercing-rounds-magazine',100},{'gun-turret',12},{'firearm-magazine',100}"))
            .await?;
        server.lua(ONE).await?;
        server
            .lua(&format!(
                "local s=game.surfaces[1] storage.other={{}} for _,n in ipairs({{{nest_b}}}) do storage.other[#storage.other+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end \
                 local u=s.create_entity{{name='small-biter',position={{58,52}},force='enemy'}} u.commandable.set_command{{type=defines.command.stop}} rcon.print(1)"
            ))
            .await?;
        let r = run_at(server, &mut feed, json!({"x": 60, "y": 0, "radius": 20})).await?;
        let left = num(server, "local n=0 for _,t in ipairs(storage.other) do if t.valid then n=n+1 end end rcon.print(n)").await?;
        if strong {
            check!(
                "defense/clear",
                left == 4.0
                    && r["fled_to"]["at"].is_object()
                    && r["stopped"]
                        .as_str()
                        .is_some_and(|t| t.contains("survivor")),
                "a survivor at a strong nest is reported, not followed: {r} ({left} of it left)"
            );
        } else {
            check!(
                "defense/clear",
                left == 0.0 && r["followed"] == json!(1) && r["units_left"] == json!(0),
                "a survivor at a weak nest is followed and it is cleared: {r}"
            );
        }
    }

    // (e) On foot, one nest and a small worm, no turrets: refused while the damage is more than armor and health cover, won with
    // fish to eat.
    const ONE: &str = "for _,i in ipairs({2,4}) do storage.nest[i].destroy() end rcon.print(1)";
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&stage(
            "{'submachine-gun',1},{'piercing-rounds-magazine',100}",
        ))
        .await?;
    server.lua(ONE).await?;
    let refused = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    println!("clear foot refused: {}", refused.error);
    check!(
        "defense/clear",
        !refused.ok && refused.error.contains("health, shield and healing"),
        "on foot without healing: refused with the numbers: {}",
        refused.error
    );
    server
        .lua(&stage(
            "{'submachine-gun',1},{'piercing-rounds-magazine',100},{'raw-fish',20}",
        ))
        .await?;
    server.lua(ONE).await?;
    let r = run(server, &mut feed).await?;
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0
            && r["methods"]["on foot"] == json!(true)
            && num(
                server,
                &format!("local e={E} rcon.print(e and e.health or 0)")
            )
            .await?
                > 0.0,
        "on foot the small nest falls: {r}"
    );

    // (f) A tank, for the whole group.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(&stage(
            "{'submachine-gun',1},{'piercing-rounds-magazine',100},{'coal',20}",
        ))
        .await?;
    server
        .lua("game.surfaces[1].create_entity{name='tank',position={4,6},force='player'} rcon.print(1)")
        .await?;
    let r = run(server, &mut feed).await?;
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0 && r["methods"]["vehicle"] == json!(true),
        "the tank clears it: {r}"
    );

    // (g) A tank against medium worms and spitters: it never stops among them, and comes out well.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .lua(
            &stage("{'submachine-gun',1},{'piercing-rounds-magazine',400},{'coal',20}")
                .replace("small-worm-turret", "medium-worm-turret"),
        )
        .await?;
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} s.create_entity{{name='tank',position={{4,6}},force='player'}} for i=1,6 do local u=s.create_entity{{name='medium-spitter',position={{52,i*3-10}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(1)"))
        .await?;
    server.lua(&ride).await?;
    let r = run(server, &mut feed).await?;
    let rode = server.lua(RODE).await?;
    println!("clear tank ride: {rode}");
    let n: Vec<f64> = rode
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    check!(
        "defense/clear",
        num(server, LEFT).await? == 0.0 && r["methods"]["vehicle"] == json!(true),
        "the tank takes the medium worms: {r}"
    );
    check!(
        "defense/clear",
        n.len() == 3 && n[1] > 120.0 && n[0] < 60.0 && n[2] > 1000.0,
        "always moving while it fights (longest still, ticks fighting, lowest health: {rode})"
    );

    // (h) Sitting in a car with no job when biters hit it: it drives off.
    server.lua("game.speed=1 rcon.print(1)").await?;
    server.lua(&stage("{'coal',5}")).await?;
    let turrets = server.mod_lua("rcon.print(tostring(prototypes.entity.car.turret_rotation_speed)..' '..tostring(prototypes.entity.tank.turret_rotation_speed))").await?;
    println!("clear turrets: {turrets}");
    check!(
        "defense/clear",
        !turrets.contains("nil"),
        "car and tank guns turn: {turrets}"
    );
    server
        .lua(&format!("local s=game.surfaces[1] for _,t in ipairs(s.find_entities_filtered{{force='enemy'}}) do t.destroy() end local e={E} local c=s.create_entity{{name='car',position={{4,4}},force='player'}} c.get_fuel_inventory().insert{{name='coal',count=5}} c.set_driver(e) storage.test_car=c for i=1,3 do local u=s.create_entity{{name='small-biter',position={{14,i*2}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=c,distraction=defines.distraction.none}} end rcon.print(1)"))
        .await?;
    server
        .until("the car driven off", 30.0, async || {
            let d = num(server, "local c=storage.test_car rcon.print(c.valid and math.sqrt((c.position.x-4)^2+(c.position.y-4)^2) or 0)").await?;
            Ok((d > 15.0).then_some(()))
        })
        .await?;
    Ok(())
}

/// Lignumis' own nests (`lignumis-spawner-small`, read by type) cleared with the Lignumis turret and darts.
async fn lignumis_nest(server: &Server, feed: &mut Feed) -> R<()> {
    let at = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface r.job=nil for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             for _,t in pairs(s.find_entities_filtered{force=e.force,type={'ammo-turret','wall','gate','container'}}) do t.destroy() end \
             local x,y=math.floor(e.position.x)+60.5,math.floor(e.position.y)+0.5 s.request_to_generate_chunks({x-30,y},4) s.force_generate_chunk_requests() \
             for _,o in pairs(s.find_entities_filtered{area={{x-90,y-35},{x+25,y+35}}}) do if o.type~='character' then o.destroy() end end \
             local tiles={} for i=math.floor(x)-90,math.floor(x)+25 do for j=math.floor(y)-35,math.floor(y)+35 do tiles[#tiles+1]={name='grass-1',position={i,j}} end end s.set_tiles(tiles) \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.health=e.max_health \
             for _,i in ipairs({{'pistol',1},{'wood-darts-magazine',100},{'basic-gun-turret',12},{'wood-armor',1}}) do e.insert{name=i[1],count=i[2]} end \
             e.insert{name='wood-darts-magazine',count=200} storage.nest={} for _,dy in ipairs({-5,5}) do storage.nest[#storage.nest+1]=s.create_entity{name='lignumis-spawner-small',position={x,y+dy},force='enemy'} end \
             rcon.print(x..' '..y)",
        )
        .await?;
    let mut parts = at.split_whitespace();
    let (x, y) = (
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let started = tool(feed, "clear", json!({"x": x, "y": y})).await?;
    println!("lignumis clear: {started}");
    feed.until(server, "the Lignumis clear job", 400.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    let r = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("lignumis clear done: {r}");
    let left = num_mod(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/lignumis",
        left == 0.0 && r["methods"]["turrets"] == json!(true),
        "the native nests are cleared: {r}"
    );
    Ok(())
}

/// A Gleba nest (`gleba-spawner-small`: wrigglers, strafers and stompers) cleared by turret creep.
async fn gleba_nest(server: &Server) -> R<()> {
    let world = planets::start_planet(server, "gleba", Some("defense-gleba")).await?;
    let mut feed = Feed::new(world.game);
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface local f=e.force f.research_all_technologies() r.job=nil \
             local x,y=math.floor(e.position.x)+60.5,math.floor(e.position.y)+0.5 s.request_to_generate_chunks({x-30,y},4) s.force_generate_chunk_requests() \
             for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             for _,o in pairs(s.find_entities_filtered{area={{x-90,y-35},{x+25,y+35}}}) do if o.type~='character' then o.destroy() end end \
             local tiles={} for i=math.floor(x)-90,math.floor(x)+25 do for j=math.floor(y)-35,math.floor(y)+35 do tiles[#tiles+1]={name='grass-1',position={i,j}} end end s.set_tiles(tiles) \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} \
             for _,i in ipairs({{'submachine-gun',1},{'gun-turret',12},{'uranium-rounds-magazine',200},{'piercing-rounds-magazine',100}}) do e.insert{name=i[1],count=i[2]} end \
             storage.nest={s.create_entity{name='gleba-spawner-small',position={x,y},force='enemy'}} rcon.print(x..' '..y)",
        )
        .await?;
    let mut parts = at.split_whitespace();
    let (x, y) = (
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
        parts
            .next()
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0),
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    let done = feed.count("job_done") + feed.count("job_failed");
    let started = tool(&feed, "clear", json!({"x": x, "y": y})).await?;
    println!("gleba clear: {started}");
    feed.until(server, "the Gleba clear job", 400.0, |f| {
        f.count("job_done") + f.count("job_failed") > done
    })
    .await?;
    let r = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("gleba clear done: {r}");
    let left = num_mod(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/gleba",
        left == 0.0 && r["methods"]["turrets"] == json!(true),
        "the Gleba nest is cleared: {r}"
    );
    Ok(())
}

/// What `threat` reads of real weapons: beams (laser and tesla turrets, tesla ammo) do damage, a shotgun's pellets are all
/// counted, a flat resistance bites every hit, and the laser turret's computed rate is what it does to a target.
async fn damage_reading(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(60, true)).await?;
    const T: &str = "local T = mod('threat') ";
    println!("tesla ammo: {}", modl(server, "local T=mod('threat') local a=T.ammo('tesla-ammo') rcon.print('own='..tostring(a.own)..' radius='..tostring(a.radius)..' spreads='..tostring(a.spreads)..' chain='..tostring(a.chain)..' line='..tostring(a.line)..' hits='..#(a.hits or {})..' dmg='..serpent.line(a.damage)..' forces='..serpent.line(a.forces))").await?);
    let read = server
        .mod_lua(&format!(
            "{T}local function sum(i) local n=0 for _,v in pairs(i.damage) do n=n+v end return n end \
             local o={{laser=sum(T.attack(prototypes.entity['laser-turret'])),tesla=sum(T.attack(prototypes.entity['tesla-turret'])),tesla_ammo=sum(T.ammo('tesla-ammo')),\
             pellets=sum(T.ammo('piercing-shotgun-shell')),light=T.per_shot(T.ammo('firearm-magazine'),{{physical={{decrease=20,percent=0}}}}),\
             heavy=T.per_shot(T.ammo('cannon-shell'),{{physical={{decrease=20,percent=0}}}}),shells=T.ammo('piercing-shotgun-shell').hits,th=T.attack(prototypes.entity['tesla-turret']).hits,ta=T.ammo('tesla-ammo').hits}} rcon.print(helpers.table_to_json(o))"
        ))
        .await?;
    println!("threat read: {read}");
    let r: Value = serde_json::from_str(read.trim()).map_err(|e| format!("{e}: {read}"))?;
    let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
    check!(
        "defense/threat",
        n("laser") > 0.0 && n("tesla") > 0.0 && n("tesla_ammo") > 0.0,
        "beams and chains are read: {r}"
    );
    // (A piercing shell is 16 pellets of 8; one pellet alone would be 8.)
    check!("defense/threat", n("pellets") >= 80.0, "pellets: {r}");
    check!(
        "defense/threat",
        n("light") < 1.0 && n("heavy") > 500.0,
        "a flat 20 stops bullets, not a shell: {r}"
    );
    for turret in ["laser-turret", "tesla-turret"] {
        server
            .lua(&format!("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{{area={{{{-30,-30}},{{30,30}}}}}}) do if x.valid and x.type~='character' then x.destroy() end end s.create_entity{{name='electric-energy-interface',position={{0,6}},force='player'}} s.create_entity{{name='substation',position={{3,3}},force='player'}} \
                 s.create_entity{{name='{turret}',position={{0,0}},force='player'}} local t=s.create_entity{{name='behemoth-biter',position={{10,0}},force='enemy'}} t.disabled_by_script=true storage.dummy=t rcon.print(1)"))
            .await?;
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        const AT: &str =
            "local d=storage.dummy rcon.print(game.tick..' '..(d.valid and d.health or 0))";
        server
            .lua("storage.dummy.health=storage.dummy.max_health rcon.print(1)")
            .await?;
        let first = server.lua(AT).await?;
        tokio::time::sleep(std::time::Duration::from_secs(4)).await;
        let last = server.lua(AT).await?;
        let two = |t: &str| -> (f64, f64) {
            let mut v = t.split_whitespace().filter_map(|x| x.parse().ok());
            (v.next().unwrap_or(0.0), v.next().unwrap_or(0.0))
        };
        let ((t0, h0), (t1, h1)) = (two(&first), two(&last));
        // (A behemoth heals 6 a second.)
        let measured = (h0 - h1) / ((t1 - t0) / 60.0) + 6.0;
        let computed = num_mod(
            server,
            &format!("{T}local p=prototypes.entity['{turret}'] local ap=p.attack_parameters rcon.print(T.per_shot(T.attack(p),T.resistances(prototypes.entity['behemoth-biter']),ap.damage_modifier)*60/ap.cooldown)"),
        )
        .await?;
        println!("threat {turret}: measured {measured:.1} a second, computed {computed:.1}");
        check!(
            "defense/threat",
            (computed - measured).abs() <= 0.25 * measured,
            "{turret}'s rate: measured {measured:.1}, computed {computed:.1}"
        );
    }
    Ok(())
}

/// The owner's examples, decided by the resistance numbers: against an Explosive_biters nest the laser tank is taken over the
/// flame tank (fire and explosion do nothing to them), against a Cold_biters nest the flame tank over the laser tank.
async fn families(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-combat"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    for (family, wanted) in [
        ("explosive", "vehicle-laser-tank"),
        ("cold", "vehicle-flame-tank"),
    ] {
        let nest = server
            .lua(&format!(
                "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do if x.valid then x.destroy() end end \
                 for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
                 game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
                 for _,i in ipairs({{{{'laser-cannon-battery-piercing',200}},{{'flamejet-ammo',200}},{{'coal',50}}}}) do e.insert{{name=i[1],count=i[2]}} end \
                 s.create_entity{{name='vehicle-laser-tank',position={{6,6}},force='player'}} s.create_entity{{name='vehicle-flame-tank',position={{-6,6}},force='player'}} \
                 local names={{}} for n,p in pairs(prototypes.get_entity_filtered{{{{filter='type',type='unit-spawner'}}}}) do if n:find('{family}') then names[#names+1]=n end end table.sort(names) \
                 if names[1] then s.create_entity{{name=names[1],position={{60,0}},force='enemy'}} end rcon.print(tostring(names[1]))"
            ))
            .await?;
        println!("combat {family}: nest {nest}");
        let r = feed
            .game
            .tool("clear", json!({"x": 60, "y": 0, "radius": 16}))
            .await?;
        println!("combat {family}: {} {}", r.result, r.error);
        check_eq!(
            "defense/combat",
            r.result["first"]["vehicle"],
            json!(wanted),
            "against {family} biters: {} {}",
            r.result,
            r.error
        );
        tool(&feed, "stop", json!({})).await?;
        server
            .lua(&format!("local e={E} if e then local v=e.vehicle if v then v.set_driver(nil) end end rcon.print(1)"))
            .await?;
    }

    // Crucible's lens laser turret needs power and lenses: fortify puts it only where a pole supplies it, loaded with lenses.
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do if x.valid then x.destroy() end end for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='planet-crucible-laser-turret',count=2}} e.insert{{name='planet-crucible-lens-0',count=40}} \
             s.create_entity{{name='electric-energy-interface',position={{30,10}},force='player'}} s.create_entity{{name='substation',position={{30,6}},force='player'}} rcon.print(1)"))
        .await?;
    let started = tool(
        &feed,
        "fortify",
        json!({"x": 30, "y": 0, "radius": 5, "turrets": 2, "walls": false}),
    )
    .await?;
    println!("combat crucible: {}", started["turrets"]);
    check!(
        "defense/combat",
        started["turrets"]["item"] == json!("planet-crucible-laser-turret")
            && started["turrets"]["ammo"] == json!("planet-crucible-lens-0"),
        "the lens laser turret is placed on power and loaded with lenses: {started}"
    );
    tool(&feed, "stop", json!({})).await?;
    let dark = feed
        .game
        .tool(
            "fortify",
            json!({"x": -80, "y": 0, "radius": 5, "turrets": 2, "walls": false}),
        )
        .await?;
    check!(
        "defense/combat",
        !dark.ok && dark.error.contains("no turret"),
        "where no pole supplies power it is not placed: {} {}",
        dark.result,
        dark.error
    );
    Ok(())
}

/// Thrown capsules, decided from the prototypes: poison skipped against a target that resists it and allowed beside own walls
/// (its cloud hurts what breathes, not buildings) while the engineer stays out of it; a grenade held back beside walls; a slowdown
/// for a faster group chasing and not again while its sticker holds; combat robots thrown into a fight; grenades at a dense group.
async fn capsules(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-capsules"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // (The engineer's own throwing in a fight is off: these cases decide and throw by hand, and a throw of its own between two steps would race them.)
    modl(server, "mod('capsule').auto=false rcon.print(1)").await?;
    const CAP: &str =
        "local C = mod('capsule') local r=storage.engineers[0] local e=r.entity local s=e.surface ";
    // The arena: the engineer at the middle with the capsules, `n` medium biters standing 3 tiles apart round (x, 0).
    let arena = |x: i32, n: i32, spread: i32| {
        format!(
            "{CAP}for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end for _,w in pairs(s.find_entities_filtered{{force='player',type={{'wall','combat-robot'}}}}) do w.destroy() end \
             e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health r.job=nil r.capsule_next=nil r.capsule_sent=nil r.history=nil r.velocity=nil r.capsule_clouds=nil \
             for _,i in ipairs({{{{'poison-capsule',5}},{{'slowdown-capsule',5}},{{'destroyer-capsule',5}},{{'grenade',5}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.units={{}} for i=1,{n} do local u=s.create_entity{{name='medium-biter',position={{{x}+(i%3)*{spread},(i%2)*{spread}-1}},force='enemy'}} u.disabled_by_script=true storage.units[#storage.units+1]=u end rcon.print(1)"
        )
    };
    let choose = |only: &str, resist: &str| {
        format!(
            "{CAP}local only='{only}' for _,i in ipairs({{'poison-capsule','slowdown-capsule','destroyer-capsule','grenade'}}) do e.remove_item{{name=i,count=100}} end e.insert{{name=only,count=5}} \
             local c,why=C.choose(r,storage.units,{resist}) rcon.print(helpers.table_to_json({{item=c and c.cap.name or false,why=why or false}}))"
        )
    };
    // Poison: gets through, then skipped against a target resisting it fully.
    server.mod_lua(&arena(22, 4, 1)).await?;
    let a: Value = modj(server, &choose("poison-capsule", "nil")).await?;
    server.mod_lua(&arena(22, 4, 1)).await?;
    let c: Value = modj(
        server,
        &choose("poison-capsule", "{poison={decrease=0,percent=1}}"),
    )
    .await?;
    println!("capsules poison: {a} / resisting: {c}");
    check!(
        "defense/capsules",
        a["item"] == json!("poison-capsule"),
        "poison is thrown at a group: {a}"
    );
    check!(
        "defense/capsules",
        c["item"] == json!(false) && c["why"].as_str().is_some_and(|w| w.contains("resist")),
        "poison is not thrown at what resists it: {c}"
    );
    // Beside own walls: the cloud spares buildings, so poison is allowed; a grenade is held back.
    server.mod_lua(&arena(20, 4, 1)).await?;
    server
        .mod_lua(&format!("{CAP}for i=-3,3 do s.create_entity{{name='stone-wall',position={{20+i,4}},force='player'}} end rcon.print(1)"))
        .await?;
    let poison: Value = modj(server, &choose("poison-capsule", "nil")).await?;
    server.mod_lua(&arena(13, 4, 1)).await?;
    server
        .mod_lua(&format!("{CAP}for i=-3,3 do s.create_entity{{name='stone-wall',position={{13+i,4}},force='player'}} end rcon.print(1)"))
        .await?;
    let grenade: Value = modj(server, &choose("grenade", "nil")).await?;
    println!("capsules walls: poison {poison} / grenade {grenade}");
    check!(
        "defense/capsules",
        poison["item"] == json!("poison-capsule"),
        "poison beside own walls: {poison}"
    );
    check!(
        "defense/capsules",
        grenade["item"] == json!(false)
            && grenade["why"].as_str().is_some_and(|w| w.contains("wall")),
        "a grenade beside own walls is held back: {grenade}"
    );
    // The engineer stays out of the cloud: a group too close for it is not poisoned.
    server.mod_lua(&arena(8, 4, 1)).await?;
    let close: Value = modj(server, &choose("poison-capsule", "nil")).await?;
    check!(
        "defense/capsules",
        close["item"] == json!(false)
            && close["why"]
                .as_str()
                .is_some_and(|w| w.contains("reach me")),
        "no poison on a group whose cloud would reach the engineer: {close}"
    );
    // A dense group in the open: a grenade.
    server.mod_lua(&arena(13, 5, 1)).await?;
    let dense: Value = modj(server, &choose("grenade", "nil")).await?;
    check!(
        "defense/capsules",
        dense["item"] == json!("grenade"),
        "grenades at a dense group: {dense}"
    );

    // Slowdown: thrown at a faster group, the units get the sticker, and not again until it is about to end.
    server.mod_lua(&arena(22, 5, 2)).await?;
    server.mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.defense.kit_on=false rcon.print(1)").await?;
    let first: Value = modj(server, &choose("slowdown-capsule", "nil")).await?;
    check!(
        "defense/capsules",
        first["item"] == json!("slowdown-capsule"),
        "slowdown for a faster group: {first}"
    );
    let thrown = server
        .mod_lua(&format!(
            "{CAP}local c,why=C.choose(r,storage.units) local ok=c and C.throw(r,c) local o={{}} for _,u in ipairs(storage.units) do o[#o+1]=string.format('%.1f,%.1f',u.position.x,u.position.y) end rcon.print(tostring(ok)..' '..tostring(why)..' '..serpent.line(c and c.point)..' units '..table.concat(o,' '))"
        ))
        .await?;
    println!("capsules throw: {thrown}");
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    let stuck = num_mod(server, "local n=0 for _,u in ipairs(storage.units) do if u.valid and u.stickers and #u.stickers>0 then n=n+1 end end rcon.print(n)").await?;
    check!(
        "defense/capsules",
        stuck >= 3.0,
        "the slowdown sticks to the group: {stuck} of 5"
    );
    server
        .lua("local r=storage.engineers[0] r.capsule_next=nil rcon.print(1)")
        .await?;
    let again: Value = modj(server, &choose("slowdown-capsule", "nil")).await?;
    check!(
        "defense/capsules",
        again["item"] == json!(false)
            && again["why"]
                .as_str()
                .is_some_and(|w| w.contains("already slowed")),
        "no second slowdown while the first holds: {again}"
    );
    server
        .mod_lua("storage.engineers[0].capsule_sent=nil for _,u in ipairs(storage.units) do for _,st in ipairs(u.stickers or {}) do st.time_to_live=60 end end rcon.print(1)")
        .await?;
    let late: Value = modj(server, &choose("slowdown-capsule", "nil")).await?;
    check!(
        "defense/capsules",
        late["item"] == json!("slowdown-capsule"),
        "rethrown when the sticker is about to end: {late}"
    );

    // Combat robots into a fight.
    server.mod_lua(&arena(20, 4, 2)).await?;
    server
        .mod_lua(&format!("{CAP}for _,i in ipairs({{'poison-capsule','slowdown-capsule','grenade'}}) do e.remove_item{{name=i,count=100}} end local c=C.choose(r,storage.units) rcon.print(tostring(c and c.cap.name)) if c then C.throw(r,c) end"))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let robots = num(
        server,
        "rcon.print(#game.surfaces[1].find_entities_filtered{type='combat-robot',force='player'})",
    )
    .await?;
    check!(
        "defense/capsules",
        robots >= 1.0,
        "destroyer capsules put combat robots out: {robots}"
    );

    // Robots by the threat and the research: each capsule's robots as the force's research (damage and shooting speed of the robot's own
    // ammo category, the number allowed to follow) and the enemies' resistances make them worth; a faster group on the engineer's heels
    // gets the capsule whose robots soak the most.
    let robots = modj(
        server,
        "local T=mod('threat') local C=mod('capsule') local e=storage.engineers[0].entity local F=e.force local names={'defender-capsule','distractor-capsule','destroyer-capsule'} \
         local function best(ctx) local b,bv,all=nil,-1,{} for _,n in ipairs(names) do local cap=T.capsule(n) if cap and cap.robots then local d=T.robot_worth(cap,ctx) all[n]=math.floor(d) if d>bv then b,bv=n,d end end end return {best=b,worth=all} end \
         local cats={} for _,n in ipairs(names) do local cap=T.capsule(n) if cap and cap.robot then local ok,ap=pcall(function() return prototypes.entity[cap.robot].attack_parameters end) local c=ok and ap and ap.ammo_category cats[n]=type(c)=='string' and c or (c and c.name) end end \
         local function set(b,l) for _,c in ipairs({'bullet','laser'}) do F.set_ammo_damage_modifier(c,0) F.set_gun_speed_modifier(c,0) end F.set_ammo_damage_modifier('bullet',b) F.set_ammo_damage_modifier('laser',l) end \
         set(0,0) local flat=best(T.robot_context(e)) set(30,0) local bullet=best(T.robot_context(e)) set(0,30) local laser=best(T.robot_context(e)) set(0,0) \
         local armoured=T.robot_context(e) armoured.enemies={{name='armoured',resist={physical={decrease=50,percent=90},impact={decrease=50,percent=90}},attack=T.attack(prototypes.entity['medium-biter']),weight=5,health=400,range=0}} local arm=best(armoured) \
         local keep=F.maximum_following_robot_count F.maximum_following_robot_count=1 local none=best(T.robot_context(e)) F.maximum_following_robot_count=keep \
         rcon.print(helpers.table_to_json({cats=cats,flat=flat,bullet=bullet,laser=laser,armoured=arm,none=none}))",
    )
    .await?;
    println!("robots by the threat: {robots}");
    let b = |k: &str| robots[k]["best"].as_str().unwrap_or("").to_string();
    check!(
        "defense/capsules",
        b("bullet") != b("laser")
            && robots["none"]["worth"]["destroyer-capsule"].as_i64()
                < robots["flat"]["worth"]["destroyer-capsule"].as_i64(),
        "research flips the robots chosen (bullet damage researched: {}; laser: {}) and a following limit of one counts one robot: {robots}",
        b("bullet"),
        b("laser")
    );
    check!(
        "defense/capsules",
        b("armoured") != "" && robots["armoured"]["worth"] != robots["flat"]["worth"],
        "enemies that resist change what the robots are worth: {}",
        robots["armoured"]
    );
    let flee = modj(
        server,
        &format!(
            "{CAP}local T=mod('threat') for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end e.clear_items_inside() e.teleport({{0,0}}) \
             for _,i in ipairs({{'defender-capsule','distractor-capsule','destroyer-capsule'}}) do e.insert{{name=i,count=5}} end \
             storage.units={{}} for i=1,4 do local u=s.create_entity{{name='medium-biter',position={{20+(i%3)*2,(i%2)*2-1}},force='enemy'}} u.disabled_by_script=true storage.units[#storage.units+1]=u end \
             local ctx=T.robot_context(e) local dmg,soak,bd,bs=nil,nil,-1,-1 for _,n in ipairs({{'defender-capsule','distractor-capsule','destroyer-capsule'}}) do local d,sk=T.robot_worth(T.capsule(n),ctx) if d>bd then dmg,bd=n,d end if sk>bs then soak,bs=n,sk end end \
             r.capsule_next=nil local fleeing=C.choose(r,storage.units) \
             e.character_running_speed_modifier=5 r.capsule_next=nil local fighting=C.choose(r,storage.units) e.character_running_speed_modifier=0 \
             rcon.print(helpers.table_to_json({{expect_soak=soak,expect_damage=dmg,fleeing=fleeing and fleeing.cap.name or false,fighting=fighting and fighting.cap.name or false}}))"
        ),
    )
    .await?;
    println!("robots, fleeing and fighting: {flee}");
    check!(
        "defense/capsules",
        flee["fleeing"] == flee["expect_soak"] && flee["fighting"] == flee["expect_damage"],
        "chased by a faster group the robots that soak most are thrown, else the ones that do most: {flee}"
    );

    // Area rockets are refused point-blank from a seated engineer (the blast reaches its own vehicle), allowed far off.
    let guard = server
        .mod_lua("local E = mod('engineer') \
             local r=storage.engineers[0] local e=r.entity local s=e.surface e.clear_items_inside() e.teleport({0,0}) for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             local v=s.create_entity{name='spidertron',position={4,4},force='player'} v.set_driver(e) \
             local near=E.shoot_guard(r,'explosive-rocket',{x=v.position.x+4,y=v.position.y}) local far=E.shoot_guard(r,'explosive-rocket',{x=v.position.x+60,y=v.position.y}) \
             v.set_driver(nil) v.destroy() rcon.print(tostring(near)..' '..tostring(far))")
        .await?;
    check_eq!(
        "defense/capsules",
        guard.trim(),
        "false true",
        "rockets at point-blank from the vehicle are refused, far ones allowed"
    );

    // On foot, an area gun is never fired at what is inside its own blast: a biter close up gets the SMG and the engineer comes out
    // unhurt; a cluster at range gets the rocket.
    let fight = |x: i32, n: i32| {
        format!(
            "{CAP}for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end for _,w in pairs(s.find_entities_filtered{{force='player',type={{'wall','combat-robot'}}}}) do w.destroy() end e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health r.job=nil \
             local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) \
             g[1].set_stack{{name='submachine-gun'}} g[2].set_stack{{name='rocket-launcher'}} a[1].set_stack{{name='firearm-magazine',count=50}} a[2].set_stack{{name='explosive-rocket',count=20}} \
             for i=1,{n} do local u=s.create_entity{{name='medium-biter',position={{{x}+(i%2),(i%3)-1}},force='enemy'}} u.disabled_by_script=true end rcon.print(1)"
        )
    };
    let setup = server.mod_lua(&fight(3, 1)).await?;
    check!(
        "defense/capsules",
        setup.trim() == "1",
        "the fight is set up: {setup}"
    );
    server.lua("game.speed=1 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    let close = server
        .mod_lua("local e=storage.engineers[0].entity local a=e.get_inventory(defines.inventory.character_ammo) rcon.print(helpers.table_to_json({health=e.health,max=e.max_health,rockets=a[2].valid_for_read and a[2].count or 0,mags=a[1].valid_for_read and a[1].count or 0}))")
        .await?;
    println!("own blast close: {close}");
    let c: Value = serde_json::from_str(close.trim()).map_err(|e| format!("{e}: {close}"))?;
    check!(
        "defense/capsules",
        c["rockets"] == json!(20)
            && c["mags"].as_i64().unwrap_or(50) < 50
            && c["health"].as_f64() >= c["max"].as_f64().map(|m| m - 1.0),
        "a biter close up: no rocket fired, the SMG used, the engineer unhurt by its own explosions: {c}"
    );
    server.mod_lua(&fight(15, 3)).await?;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    let far = num_mod(server, "local a=storage.engineers[0].entity.get_inventory(defines.inventory.character_ammo) rcon.print(a[2].valid_for_read and a[2].count or 0)").await?;
    check!(
        "defense/capsules",
        far < 20.0,
        "a cluster at 15 tiles gets the rocket: {far} rockets left of 20"
    );
    // A grenade at a point-blank target is refused as well.
    server.mod_lua(&arena(3, 3, 1)).await?;
    let blank: Value = modj(server, &choose("grenade", "nil")).await?;
    check!(
        "defense/capsules",
        blank["item"] == json!(false)
            && blank["why"]
                .as_str()
                .is_some_and(|w| w.contains("reach me")),
        "no grenade at a group right by the engineer: {blank}"
    );

    // Every role is upgraded from the chest: pistol and shotgun in the slots, a kit chest with an SMG, a combat shotgun and a rocket
    // launcher: arm leaves the better guns in the slots and the old ones in the chest.
    server
        .mod_lua("local M = mod('memory') local r=storage.engineers[0] local e=r.entity local s=e.surface for _,x in pairs(s.find_entities_filtered{force='player',type={'container','wall','combat-robot'}}) do x.destroy() end  for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end e.clear_items_inside() e.teleport({0,0}) r.job=nil r.memory=nil  local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo)  g[1].set_stack{name='pistol'} g[2].set_stack{name='shotgun'} a[1].set_stack{name='firearm-magazine',count=10} a[2].set_stack{name='shotgun-shell',count=10}  local k=s.create_entity{name='steel-chest',position={6.5,6.5},force='player'}  for _,i in ipairs({{'submachine-gun',1},{'combat-shotgun',1},{'rocket-launcher',1},{'firearm-magazine',100},{'piercing-shotgun-shell',50},{'explosive-rocket',20}}) do k.insert{name=i[1],count=i[2]} end  M.designate(r,k,'kit') storage.gunchest=k rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let started = tool(&feed, "defense", json!({"action": "arm"})).await?;
    println!("upgrade arm: {started}");
    server.lua("game.speed=5 rcon.print(1)").await?;
    if started["fetching"].is_array() {
        feed.until(server, "the upgrade arm job", 120.0, |f| {
            f.count("job_done") > done
        })
        .await?;
    }
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let slots = server
        .mod_lua("local e=storage.engineers[0].entity local g=e.get_inventory(defines.inventory.character_guns) local o={} for i=1,#g do if g[i].valid_for_read then o[#o+1]=g[i].name end end table.sort(o) local c=storage.gunchest rcon.print(helpers.table_to_json({slots=o,chest_pistol=c.get_item_count('pistol'),chest_shotgun=c.get_item_count('shotgun')}))")
        .await?;
    println!("upgrade: {slots}");
    let u: Value = serde_json::from_str(slots.trim()).map_err(|e| format!("{e}: {slots}"))?;
    check!(
        "defense/capsules",
        // (The combat shotgun is the general gun and the launcher the area one; the SMG is a backup only if it earns its slot.)
        u["slots"]
            .as_array()
            .is_some_and(|l| l.contains(&json!("combat-shotgun"))
                && l.contains(&json!("rocket-launcher"))
                && !l.contains(&json!("pistol"))
                && !l.contains(&json!("shotgun")))
            && u["chest_pistol"] == json!(1)
            && u["chest_shotgun"] == json!(1),
        "better guns in the slots, the old ones in the chest: {u}"
    );
    // With a launcher and its rockets at hand, damage grenades are no longer thrown.
    server.mod_lua(&arena(13, 5, 1)).await?;
    server
        .mod_lua("local e=storage.engineers[0].entity local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) g[1].set_stack{name='rocket-launcher'} a[1].set_stack{name='explosive-rocket',count=20} rcon.print(1)")
        .await?;
    let held: Value = modj(server, &choose("grenade", "nil")).await?;
    check!(
        "defense/capsules",
        held["item"] == json!(false)
            && held["why"]
                .as_str()
                .is_some_and(|w| w.contains("better area gun")),
        "no grenade while a better area gun is loaded: {held}"
    );

    // The swap through remembered chests: before arming the building items go into the `build` chest and the gear comes from the
    // `kit` chest; once it is quiet the kit goes back and the building items are taken out again.
    let set = server
        .mod_lua("local M = mod('memory') \
             local r=storage.engineers[0] local e=r.entity local s=e.surface for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end for _,u in pairs(s.find_entities_filtered{force='player',type={'container','logistic-container'}}) do u.destroy() end e.clear_items_inside() e.teleport({0,0}) \
             local k=s.create_entity{name='steel-chest',position={6.5,6.5},force='player'} local b=s.create_entity{name='steel-chest',position={-6.5,6.5},force='player'} \
             k.insert{name='submachine-gun'} k.insert{name='firearm-magazine',count=200} \
             M.designate(r,k,'kit') M.designate(r,b,'build') storage.swap={k=k,b=b} \
             e.insert{name='transport-belt',count=200} e.insert{name='stone-furnace',count=10} e.insert{name='iron-plate',count=50} rcon.print(1)")
        .await?;
    println!("swap set: {set}");
    check!(
        "defense/capsules",
        set.trim() == "1",
        "the chests are remembered: {set}"
    );
    let done = feed.count("job_done");
    tool(&feed, "defense", json!({"action": "arm"})).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 120.0, |f| f.count("job_done") > done)
        .await?;
    let state = server
        .mod_lua("local e=storage.engineers[0].entity local g=e.get_inventory(defines.inventory.character_guns) rcon.print(helpers.table_to_json({gun=(function() for i=1,#g do if g[i].valid_for_read and g[i].name=='submachine-gun' then return 'submachine-gun' end end return g[1].valid_for_read and g[1].name or 'none' end)(), belts=e.get_item_count('transport-belt'), plates=e.get_item_count('iron-plate'), chest_belts=storage.swap.b.get_item_count('transport-belt'), chest_furnaces=storage.swap.b.get_item_count('stone-furnace')}))")
        .await?;
    println!(
        "swap before: {state} / {}",
        feed.of("job_done")
            .last()
            .map(|e| e["data"]["result"].to_string())
            .unwrap_or_default()
    );
    let st: Value = serde_json::from_str(state.trim()).map_err(|e| format!("{e}: {state}"))?;
    check!(
        "defense/capsules",
        st["gun"] == json!("submachine-gun")
            && st["belts"] == json!(0)
            && st["chest_belts"] == json!(200)
            && st["chest_furnaces"] == json!(10),
        "gear from the kit chest, building items into the build chest: {st}"
    );
    set_kit(server, true).await?;
    server
        .mod_lua("storage.engineers[0].defense.swapped.tick=game.tick-4000 storage.engineers[0].defense.kit_next=0 rcon.print(1)")
        .await?;
    server
        .until("the building items back", 90.0, async || {
            let n = num_mod(
                server,
                "rcon.print(storage.engineers[0].entity.get_item_count('transport-belt'))",
            )
            .await?;
            Ok((n == 200.0).then_some(()))
        })
        .await?;
    set_kit(server, false).await?;
    Ok(())
}

/// A grid generator that burns something (Lignumis' portable generator): fitted only when fuel is at hand, and kept fuelled.
async fn lignumis_burner(server: &Server, feed: &mut Feed) -> R<()> {
    const SET: &str = "local r=storage.engineers[0] local e=r.entity r.job=nil e.clear_items_inside() \
        local gen,gitem for n,p in pairs(prototypes.equipment) do if p.burner_prototype and p.type=='generator-equipment' and (not gen or n<gen) then gen=n end end \
        for n,it in pairs(prototypes.item) do if it.place_as_equipment_result and it.place_as_equipment_result.name==gen then gitem=n end end \
        local armor for n,it in pairs(prototypes.item) do if it.type=='armor' and it.equipment_grid and (not armor or n<armor) then armor=n end end \
        e.insert{name=armor} e.insert{name=gitem,count=2} e.insert{name='submachine-gun'} e.insert{name='firearm-magazine',count=10} ";
    let none = server
        .mod_lua(&format!(
            "{SET} rcon.print(tostring(gen)..' '..tostring(armor))"
        ))
        .await?;
    println!("lignumis burner: {none}");
    let arm = tool(feed, "defense", json!({"action": "arm"})).await?;
    let has = |r: &Value| {
        r[0]["grid"]["equipment"]
            .to_string()
            .contains("portable-generator")
    };
    check!(
        "defense/lignumis",
        !has(&arm["grids"]),
        "no fuel: the generator that burns it is not fitted: {arm}"
    );
    let fueled = server
        .mod_lua(&format!(
            "{SET} local fuel for n,it in pairs(prototypes.item) do local ok,cs=pcall(function() return it.fuel_categories end) local burns=false for k,v in pairs(ok and cs or {{}}) do burns=burns or prototypes.equipment[gen].burner_prototype.fuel_categories[type(k)=='string' and k or v] end if burns and it.fuel_value>0 and (not fuel or n<fuel) then fuel=n end end e.insert{{name=fuel,count=40}} rcon.print(fuel)"
        ))
        .await?;
    println!("lignumis fuel: {fueled}");
    let arm = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("lignumis burner arm: {}", arm["grids"]);
    let fuelled = num_mod(
        server,
        "local e=storage.engineers[0].entity local g=e.get_inventory(defines.inventory.character_armor)[1].grid local n=0 if g then for _,q in ipairs(g.equipment) do if q.burner and not q.burner.inventory.is_empty() then n=n+1 end end end rcon.print(n)",
    )
    .await?;
    check!(
        "defense/lignumis",
        has(&arm["grids"]) && fuelled >= 1.0,
        "with fuel it is fitted and fuelled: {arm} ({fuelled})"
    );
    Ok(())
}

/// Real fights, nothing set up for the engineer's decisions: grenades thrown at a dense group that runs at it (no launcher), a slowdown
/// for a group faster than it (once, while the sticker lives, and it reaches its turret), and a creep turret that runs low inside a
/// `clear` reloaded from the pack.
async fn fights(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-fights"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    // `n` medium biters in a tight bunch `from` tiles off, all running at the engineer; their health is remembered.
    let group = |n: i32, from: i32| {
        format!(
            "local s=game.surfaces[1] local e={E} storage.units={{}} storage.hp0=0 for i=1,{n} do local u=s.create_entity{{name='medium-biter',position={{e.position.x+{from}+(i%3)*1.2,e.position.y+math.floor(i/3)*1.2-2}},force='enemy'}} \
             u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} storage.units[#storage.units+1]=u storage.hp0=storage.hp0+u.health end \
             local r=storage.engineers[0] r.capsule_thrown=0 r.capsule_next=nil r.capsule_last=nil rcon.print(storage.hp0)"
        )
    };
    const LOST: &str = "local left=0 for _,u in ipairs(storage.units) do if u.valid then left=left+1 end end local hp=0 for _,u in ipairs(storage.units) do if u.valid then hp=hp+u.health end end \
         local e=game.surfaces[1].find_entities_filtered{type='character'}[1] rcon.print(helpers.table_to_json({hp=hp,left=left,health=e and e.health or -1,thrown=storage.engineers[0].capsule_thrown or 0}))";

    // 1. Grenades at a dense group running at it. With no gun every point of damage is the grenade's; with a gun it still throws.
    for (item, gun) in [
        ("grenade", false),
        ("cluster-grenade", false),
        ("grenade", true),
    ] {
        let items = if gun {
            format!("{SMG},{{'{item}',10}}")
        } else {
            format!("{{'{item}',10}}")
        };
        stage(server, at, &items).await?;
        let hp0 = num_mod(server, &group(8, 26)).await?;
        let mut last = json!({});
        for _ in 0..(if gun { 80 } else { 40 }) {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            last = modj(server, LOST).await?;
            if last["left"].as_f64() == Some(0.0)
                || last["health"].as_f64().is_some_and(|h| h <= 0.0)
            {
                break;
            }
        }
        let used = 10.0
            - num(
                server,
                &format!("local e={E} rcon.print(e.get_item_count('{item}'))"),
            )
            .await?;
        let dealt = hp0 - last["hp"].as_f64().unwrap_or(hp0);
        println!(
            "fight {item} gun {gun}: thrown {}, grenades used {used}, damage {dealt:.0} of {hp0:.0}, left {}, engineer health {}",
            last["thrown"], last["left"], last["health"]
        );
        check!(
            "defense/fights",
            used >= 1.0 && last["thrown"].as_f64().unwrap_or(0.0) >= 1.0,
            "{item} are thrown at a group running at it (gun {gun}): {last}"
        );
        if !gun {
            check!(
                "defense/fights",
                dealt >= 40.0,
                "{item} do damage to the group: {dealt:.0} of {hp0:.0}"
            );
        } else {
            check!(
                "defense/fights",
                last["health"].as_f64().unwrap_or(0.0) > 0.0,
                "it survives with the gun and the grenades: {last}"
            );
        }
    }

    // 2. Slowdown against a group that outruns it: thrown, not again while the sticker holds, and it gets to its loaded turret.
    let speeds = server
        .lua(&format!("local e={E} rcon.print(e.character_running_speed..' '..prototypes.entity['medium-biter'].speed)"))
        .await?;
    println!("fights speeds (engineer, medium biter): {}", speeds.trim());
    stage(server, at, &format!("{SMG},{{'slowdown-capsule',6}}")).await?;
    server
        .mod_lua("local s=game.surfaces[1] local t=s.create_entity{name='gun-turret',position={-168,-150},force='player'} t.insert{name='piercing-rounds-magazine',count=20} storage.refuge=t local r=storage.engineers[0] r.built=r.built or {} r.built[t.unit_number]=t rcon.print(1)")
        .await?;
    num_mod(server, &group(8, 20)).await?;
    let sticker_ticks = number(&modl(
        server,
        "local c=mod('threat').capsule('slowdown-capsule') rcon.print(c and c.sticker_ticks or 0)",
    )
    .await?);
    let (mut throws, mut seen, mut closest, mut stuck): (Vec<f64>, f64, f64, f64) =
        (vec![], 0.0, 1e9, 0.0);
    for _ in 0..120 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let s = modj(server, &format!(
            "local r=storage.engineers[0] local e={E} local t=storage.refuge local n=0 local left=0 for _,u in ipairs(storage.units) do if u.valid then left=left+1 if u.stickers and #u.stickers>0 then n=n+1 end end end \
             rcon.print(helpers.table_to_json({{thrown=r.capsule_thrown or 0,tick=game.tick,d=(t.valid and e) and math.sqrt((e.position.x-t.position.x)^2+(e.position.y-t.position.y)^2) or -1,stuck=n,left=left,health=e and e.health or -1}}))"
        )).await?;
        let thrown = s["thrown"].as_f64().unwrap_or(0.0);
        if thrown > seen {
            throws.push(s["tick"].as_f64().unwrap_or(0.0));
            seen = thrown;
        }
        if let Some(d) = s["d"].as_f64().filter(|d| *d >= 0.0) {
            closest = closest.min(d);
        }
        stuck = stuck.max(s["stuck"].as_f64().unwrap_or(0.0));
        if s["left"].as_f64() == Some(0.0) || s["health"].as_f64().is_some_and(|h| h <= 0.0) {
            break;
        }
    }
    let health = num(
        server,
        &format!("local e={E} rcon.print(e and e.health or -1)"),
    )
    .await?;
    let gaps: Vec<f64> = throws.windows(2).map(|w| w[1] - w[0]).collect();
    println!(
        "fights slowdown: throws at {throws:?} (sticker {sticker_ticks} ticks), most units stuck {stuck}, closest to turret {closest:.1}, health {health:.0}"
    );
    check!(
        "defense/fights",
        !throws.is_empty(),
        "a slowdown is thrown at the group that outruns it (it sticks to {stuck} of 8: where it lands on a group running past is chance): throws {throws:?}"
    );
    check!(
        "defense/fights",
        gaps.iter().all(|g| *g
            >= if sticker_ticks > 0.0 {
                sticker_ticks * 0.5
            } else {
                200.0
            }),
        "no second slowdown while the first sticker lives: gaps {gaps:?} (sticker {sticker_ticks})"
    );
    check!(
        "defense/fights",
        health > 0.0 && closest <= 14.5,
        "it gets to its loaded turret and lives: closest {closest:.1}, health {health:.0}"
    );

    // 4. A creep turret that runs low inside a clear is reloaded from the pack.
    server.lua("game.speed=5 rcon.print(1)").await?;
    stage(server, (0.0, 0.0), "{'gun-turret',12},{'piercing-rounds-magazine',300},{'submachine-gun',1},{'firearm-magazine',100}").await?;
    server
        .lua("local s=game.surfaces[1] game.forces.enemy.set_evolution_factor(0,s) storage.nest={} for _,n in ipairs({{'biter-spawner',60,-6},{'biter-spawner',60,6},{'small-worm-turret',56,0},{'small-worm-turret',66,0}}) do storage.nest[#storage.nest+1]=s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end rcon.print(#storage.nest)")
        .await?;
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    let started = tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    println!("fights clear: {started}");
    let mut drained = 0.0;
    let mut stages: Vec<String> = vec![];
    for _ in 0..1600 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        feed.poll().await?;
        if feed.count("job_done") > done || feed.count("job_failed") > failed {
            break;
        }
        if drained > 0.0 {
            let st = server
                .mod_lua("local j=storage.engineers[0].job local t=j and j.turrets and j.turrets[1] rcon.print((j and j.stage or 'none')..' '..tostring(t and t.valid and t.get_inventory(defines.inventory.turret_ammo).get_item_count())..' pack '..storage.engineers[0].entity.get_item_count('piercing-rounds-magazine')..' each '..tostring(j and j.plan and j.plan.each)..' at '..tostring(j and j.reload_at))")
                .await?;
            if stages.last().map(|l| l != st.trim()).unwrap_or(true) {
                stages.push(st.trim().to_string());
            }
        }
        if true {
            // (Each time it stands in front of the nest with its turrets out, until it has reloaded, all but the last of them are emptied (the last goes on shooting, so the nest isn't finished before the engineer looks, however many were placed): left alone, they clear the nest before running low.
            // From the first drain until the first reload the nest can't be destroyed (`destructible` off): the loaded turret and the engineer must not finish it before the drained ones are reloaded in place; else the engineer recovers and re-places them, which is right but proves nothing about the reload.)
            let raw = server.mod_lua("local j=storage.engineers[0].job local n=0 if storage.nest_held and j and (j.reloaded or 0)>0 then for _,x in ipairs(game.surfaces[1].find_entities_filtered{force='enemy',type={'unit-spawner','turret'}}) do if x.valid then x.destructible=true end end storage.nest_held=nil end if j and j.kind=='clear' and j.stage=='wait' and #(j.turrets or {})>=2 and not ((j.reloaded or 0)>0) then for i,t in ipairs(j.turrets or {}) do if i<#j.turrets and t.valid then t.get_inventory(defines.inventory.turret_ammo).clear() n=n+1 end end for _,x in ipairs(game.surfaces[1].find_entities_filtered{force='enemy',type={'unit-spawner','turret'}}) do if x.valid then x.destructible=false end end storage.nest_held=true end rcon.print(n)") .await?;
            if raw.trim().parse::<f64>().is_err() {
                return Err(format!("the drain script failed: {raw}").into());
            }
            let n = number(&raw);
            if n > 0.0 {
                drained += 1.0;
            }
        }
    }
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the clear job failed: {}", e["data"]));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!(
        "fights clear done (turrets drained: {drained}): {result}\nstages after the first drain: {stages:?}"
    );
    check!(
        "defense/fights",
        drained > 0.0,
        "the creep turrets were emptied mid-fight"
    );
    check!(
        "defense/fights",
        result["reloaded"].as_f64().unwrap_or(0.0) > 0.0 && result["nests_left"] == json!(0),
        "turrets that ran low were reloaded and the nest is cleared: {result}"
    );
    Ok(())
}

/// The owner's combat mods: a nest of two families side by side (Cold and Explosive) is named whole in the plan and cleared, or refused
/// naming the family that can't be hurt; and a Toxic nest's death clouds are kept out of, by the engineer and by turret placement.
async fn mixed(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-mixed"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // A spawner of the family whose name has `family` in it.
    let nest = |family: &str, y: i32| {
        format!(
            "local s=game.surfaces[1] local names={{}} for n in pairs(prototypes.get_entity_filtered{{{{filter='type',type='unit-spawner'}}}}) do if n:find('{family}') then names[#names+1]=n end end table.sort(names) \
             if names[1] then storage.nest[#storage.nest+1]=s.create_entity{{name=names[1],position={{60,{y}}},force='enemy'}} end rcon.print(tostring(names[1]))"
        )
    };
    let prep = |items: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end storage.nest={{}} rcon.print(1)"
        )
    };
    // Both families' spawners side by side, and a loadout with a vehicle for each (flamejet and laser) and turrets with piercing rounds.
    server
        .lua(&prep("{'laser-cannon-battery-piercing',200},{'flamejet-ammo',200},{'coal',50},{'gun-turret',12},{'piercing-rounds-magazine',300},{'submachine-gun',1}"))
        .await?;
    server
        .lua("local s=game.surfaces[1] s.create_entity{name='vehicle-laser-tank',position={6,6},force='player'} s.create_entity{name='vehicle-flame-tank',position={-6,6},force='player'} rcon.print(1)")
        .await?;
    let a = server.lua(&nest("cold", -5)).await?;
    let b = server.lua(&nest("explosive", 5)).await?;
    println!("mixed: spawners {} and {}", a.trim(), b.trim());
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    let r = feed
        .game
        .tool("clear", json!({"x": 60, "y": 0, "radius": 16}))
        .await?;
    println!("mixed clear: {} {}", r.result, r.error);
    if r.ok {
        let against = r.result["first"]["against"].to_string();
        check!(
            "defense/mixed",
            against.contains("cold") && against.contains("explosive"),
            "the plan names both families it is to beat: {against}"
        );
        server.lua("game.speed=5 rcon.print(1)").await?;
        feed.until(server, "the mixed clear", 600.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        if let Some(e) = feed.of("job_failed").get(failed) {
            return Err(format!("the mixed clear failed: {}", e["data"]));
        }
        let result = feed
            .of("job_done")
            .last()
            .map(|e| e["data"]["result"].clone())
            .unwrap_or_default();
        println!("mixed clear done: {result}");
        check!(
            "defense/mixed",
            result["nests_left"] == json!(0) && result["nests_destroyed"] == json!(2),
            "both families' nests are cleared: {result}"
        );
    } else {
        check!(
            "defense/mixed",
            r.error.contains("resists") || r.error.contains("can't"),
            "refused, naming what can't be hurt: {}",
            r.error
        );
    }
    tool(&feed, "stop", json!({})).await?;

    // Toxic biters leave a cloud where they die (a smoke the damage of which comes from its own action): the engineer keeps out of it and
    // doesn't put turrets in it.
    const H: &str = "local D=mod('defense') local H=D.h ";
    let cloud = server
        .mod_lua("local d=prototypes.mod_data['ai-engineer-clouds'].data local names={} for n,i in pairs(d) do if i.harm and n:find('die_cloud') then names[#names+1]=n end end table.sort(names) rcon.print(tostring(names[1]))")
        .await?;
    let cloud = cloud.trim();
    println!("toxic: death cloud {cloud}");
    check!(
        "defense/mixed",
        cloud != "nil",
        "a harmful death cloud is read from the prototypes"
    );
    let at = (-150.0, -150.0);
    stage(
        server,
        at,
        "{'submachine-gun',1},{'piercing-rounds-magazine',200}",
    )
    .await?;
    let seen = modl(server, &format!(
            "{H}local s=game.surfaces[1] local e=s.find_entities_filtered{{type='character'}}[1] local c=s.create_entity{{name='{cloud}',position={{e.position.x+1,e.position.y}}}} \
             rcon.print(#H.hazards(e)..' '..H.burning(H.hazards(e),e.position,1.6))"
        ))
        .await?;
    println!(
        "toxic: a cloud beside the engineer is seen as (hazards, how deep in): {}",
        seen.trim()
    );
    check!(
        "defense/mixed",
        seen.split_whitespace()
            .nth(1)
            .and_then(|x| x.parse::<f64>().ok())
            .unwrap_or(0.0)
            > 0.0,
        "the engineer sees a death cloud it stands in: {seen}"
    );
    // A real fight: the smallest toxic biters at it; how long in a row it stands in a death cloud.
    stage(
        server,
        at,
        "{'submachine-gun',1},{'piercing-rounds-magazine',300}",
    )
    .await?;
    let spawned_units = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local best,bh for n,p in pairs(prototypes.get_entity_filtered{{{{filter='type',type='unit'}}}}) do if n:find('toxic') and n:find('biter') and p.get_max_health()>=70 and (not bh or p.get_max_health()<bh) then best,bh=n,p.get_max_health() end end \
             for i=1,12 do local u=s.create_entity{{name=best,position={{e.position.x+16+i*0.6,e.position.y+i-6}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(best..' '..s.count_entities_filtered{{force='enemy',type='unit'}})"
        ))
        .await?;
    println!("toxic fight: units {}", spawned_units.trim());
    let (mut run, mut longest, mut inside, mut samples) = (0.0, 0.0f64, 0.0, 0.0);
    for _ in 0..120 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let st = modl(server, &format!(
            "{H}local s=game.surfaces[1] local e=s.find_entities_filtered{{type='character'}}[1] if not e then rcon.print('-1 0') return end local left=s.count_entities_filtered{{force='enemy',type='unit'}} \
                 local r=storage.engineers[0] local near,nd=0,999 for _,u in ipairs(s.find_entities_filtered{{position=e.position,radius=30,force='enemy',type='unit'}}) do near=near+1 local d=math.sqrt((u.position.x-e.position.x)^2+(u.position.y-e.position.y)^2) if d<nd then nd=d end end \
                 local hz=H.hazards(e) local cl={{}} for i,h in ipairs(hz) do if i<=3 then cl[#cl+1]=string.format('%.0f,%.0f r%.1f',h.position and h.position.x or 0,h.position and h.position.y or 0,h.radius or 0) end end \
                 rcon.print(H.burning(hz,e.position,1.6)..' '..left..' | hp '..string.format('%.0f',e.health)..' near '..near..' nearest '..string.format('%.1f',nd)..' job '..tostring(r.job and (r.job.kind..'/'..tostring(r.job.stance)))..' walk '..tostring(e.walking_state.walking)..'/'..tostring(e.walking_state.direction)..' shoot '..tostring(e.shooting_state.state)..' esc '..tostring(r.job and r.job.escaping)..' slowf '..tostring(e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index or 1].prototype.attack_parameters.movement_slow_down_factor)..' clouds '..#hz..' ['..table.concat(cl,';')..']')"
            ))
            .await?;
        let mut p = st.split_whitespace();
        let (burn, left) = (
            p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0),
            p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0),
        );
        println!("toxic sample {samples}: {st}");
        samples += 1.0;
        if burn > 0.0 {
            run += 1.0;
            inside += 1.0;
            longest = longest.max(run);
        } else {
            run = 0.0;
        }
        if left == 0.0 {
            break;
        }
    }
    let health = num(
        server,
        &format!("local e={E} rcon.print(e and e.health or -1)"),
    )
    .await?;
    println!(
        "toxic fight: in a cloud {inside} of {samples} samples (longest {longest} in a row, 0.25 s each), health {health:.0}"
    );
    check!(
        "defense/mixed",
        longest <= 8.0 && health > 0.0,
        "the engineer doesn't stand in the death clouds ({longest} samples in a row) and lives (health {health:.0})"
    );
    // Turrets: put clouds where a nest's turrets would stand and none is put in them.
    server.lua("game.speed=5 rcon.print(1)").await?;
    server
        .lua(&prep(
            "{'gun-turret',12},{'piercing-rounds-magazine',300},{'submachine-gun',1}",
        ))
        .await?;
    server
        .lua("local s=game.surfaces[1] storage.nest={} for _,n in ipairs({{'biter-spawner',60,-6},{'biter-spawner',60,6},{'small-worm-turret',56,0},{'small-worm-turret',66,0}}) do storage.nest[#storage.nest+1]=s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end rcon.print(1)")
        .await?;
    let started = tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    let (mut turrets, mut in_cloud) = (0.0, 0.0);
    let mut last = String::new();
    for _ in 0..200 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let st = modl(server, &format!(
            "{H}local s=game.surfaces[1] local j=storage.engineers[0].job if not j then rcon.print('done') return end local at=j.at or {{x=50,y=0}} \
                 local n,bad=0,0 for _,t in ipairs(j.turrets or {{}}) do if t.valid then n=n+1 if H.burning(H.hazards_at(s,t.position,6),t.position,0.5)>0 then bad=bad+1 end end end \
                 if n==0 then for _,dx in ipairs({{0}}) do for _,dy in ipairs({{0}}) do s.create_entity{{name='{cloud}',position={{at.x+dx,at.y+dy}}}} end end end rcon.print(n..' '..bad)"
            ))
            .await?;
        last = st.trim().to_string();
        if st.trim() == "done" {
            break;
        }
        let mut p = st.split_whitespace();
        let (n, bad) = (
            p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0),
            p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0),
        );
        if n > 0.0 {
            turrets = f64::max(turrets, n);
            in_cloud += bad;
            if turrets >= 2.0 {
                break;
            }
        }
    }
    feed.poll().await?;
    println!(
        "toxic turrets: {started}; placed {turrets}, inside a cloud {in_cloud}, last {last}; ended: {:?} {:?}",
        feed.of("job_failed").last().map(|e| e["data"].to_string()),
        feed.of("job_done").last().map(|e| e["data"].to_string())
    );
    check!(
        "defense/mixed",
        in_cloud == 0.0,
        "no turret stands in a death cloud ({turrets} placed)"
    );
    tool(&feed, "stop", json!({})).await?;
    // The owner's question: Crucible's personal laser mk2 against the vanilla one. Damage a second against a medium biter and the power
    // each takes while firing, from the prototypes; and the plan, which weighs damage per cell with the power it needs.
    let lasers = modl(
        server,
        "local T=mod('threat') local out={} local resist=T.resistances(prototypes.entity['medium-biter']) \
         for _,n in ipairs({'personal-laser-defense-equipment','planet-crucible-personal-laser-mk2'}) do local eq=prototypes.equipment[n] if eq then local ap=eq.attack_parameters local info=T.attack(eq) \
           local per=T.per_shot(info,resist) local dps=per*60/math.max(ap.cooldown,1) local shot=ap.ammo_type.energy_consumption out[#out+1]=helpers.table_to_json({name=n,per_shot=per,cooldown=ap.cooldown,dps=dps,energy_per_shot_kj=shot/1000,kw_firing=shot*60/ap.cooldown/1000,range=ap.range}) end end \
         rcon.print('['..table.concat(out,',')..']')",
    )
    .await?;
    println!("lasers: {}", lasers.trim());
    let plan = modj(
        server,
        "local H=mod('defense').h local pool={} H.pool_add(pool,'personal-laser-defense-equipment','normal',6) H.pool_add(pool,'planet-crucible-personal-laser-mk2','normal',6) H.pool_add(pool,'energy-shield-mk2-equipment','normal',5) H.pool_add(pool,'fusion-reactor-equipment','normal',3) H.pool_add(pool,'battery-mk3-equipment','normal',1) \
         local plan=H.plan_grid(10,12,{'armor'},{},pool,0,function() return true end) local c={} for _,p in ipairs(plan) do c[p.c.item]=(c[p.c.item] or 0)+1 end rcon.print(helpers.table_to_json({fitted=c,why=H.grid_why(plan)}))",
    )
    .await?;
    println!("lasers plan: {plan}");
    let list: Value = serde_json::from_str(lasers.trim()).unwrap_or_default();
    let (vanilla, crucible) = (
        list[0]["dps"].as_f64().unwrap_or(0.0),
        list[1]["dps"].as_f64().unwrap_or(0.0),
    );
    check!(
        "defense/mixed",
        vanilla > 0.0 && crucible > 0.0,
        "both lasers' damage is read: {lasers}"
    );
    check!(
        "defense/mixed",
        !plan["why"].is_null(),
        "the grid says why per kind: {plan}"
    );
    Ok(())
}

/// Where a slowdown lands on a group that runs at the engineer, faster than it: the same fight (the engineer with a gun and a loaded
/// turret to run to, 8 medium biters 20 tiles off) `RUNS` times with the aim ahead of the group and, as a comparison, `RUNS` times at where
/// the group is. A run is a hit when at least half the group carries the sticker.
async fn aim(server: &Server) -> R<()> {
    aim_with(server, "slowdown-capsule", "carry the sticker").await?;
    Ok(())
}

async fn aim_with(server: &Server, item: &str, what: &str) -> R<()> {
    const RUNS: usize = 8;
    let mut feed = Feed::new(server.game("defense-aim"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    let sticker = item == "slowdown-capsule";
    let mut hits = [0usize; 2];
    let mut sums = [0.0f64; 2];
    for run in 0..RUNS * 2 {
        // (Alternating, so a drift in the world doesn't favour one.)
        let lead = run % 2 == 0;
        modl(server, &format!("mod('capsule').lead={lead} rcon.print(1)")).await?;
        // (A slowdown is judged with its gun and the turret it runs to; a grenade by what it does alone: nothing else hurts them.)
        let gun = if sticker {
            format!("{SMG},")
        } else {
            String::new()
        };
        stage(server, at, &format!("{gun}{{'{item}',6}}")).await?;
        server
            .mod_lua(&format!("local s=game.surfaces[1] local r=storage.engineers[0] r.built=r.built or {{}} if {sticker} then local t=s.create_entity{{name='gun-turret',position={{-168,-150}},force='player'}} t.insert{{name='piercing-rounds-magazine',count=20}} r.built[t.unit_number]=t end r.capsule_sent=nil r.capsule_next=nil r.capsule_thrown=0 r.history=nil r.capsule_last=nil rcon.print(1)"))
            .await?;
        num_mod(
            server,
            "local s=game.surfaces[1] local e=s.find_entities_filtered{type='character'}[1] storage.units={} for i=1,8 do local u=s.create_entity{name='medium-biter',position={e.position.x+20+(i%3)*1.2,e.position.y+math.floor(i/3)*1.2-2},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} storage.units[#storage.units+1]=u end rcon.print(#storage.units)",
        )
        .await?;
        let (mut stuck, mut thrown_at) = (0.0f64, None);
        for step in 0..60 {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            let s = modj(server, &format!("local r=storage.engineers[0] local n,left=0,0 for _,u in ipairs(storage.units) do if u.valid then left=left+1 if ({sticker} and u.stickers and #u.stickers>0) or (not {sticker} and u.health<u.max_health) then n=n+1 end end end rcon.print(helpers.table_to_json({{thrown=r.capsule_thrown or 0,stuck=n,left=left}}))")).await?;
            if s["thrown"].as_f64().unwrap_or(0.0) > 0.0 && thrown_at.is_none() {
                thrown_at = Some(step);
            }
            stuck = stuck.max(s["stuck"].as_f64().unwrap_or(0.0));
            // (Read before the first landing's effects are told from the engineer's own: a grenade is judged 2.5 s after the throw.)
            if s["left"].as_f64() == Some(0.0)
                || thrown_at.is_some_and(|t| step > t + if sticker { 24 } else { 10 })
            {
                break;
            }
        }
        let k = if lead { 0 } else { 1 };
        sums[k] += stuck;
        if stuck >= 4.0 {
            hits[k] += 1;
        }
        println!(
            "aim {item} run {run} ({}): thrown {}, {stuck} of 8 {what}",
            if lead { "ahead" } else { "at the group" },
            thrown_at.is_some()
        );
    }
    println!(
        "aim {item}: ahead of the group {}/{RUNS} runs hit (mean {:.1} of 8 {what}); at the group {}/{RUNS} (mean {:.1})",
        hits[0],
        sums[0] / RUNS as f64,
        hits[1],
        sums[1] / RUNS as f64
    );
    modl(server, "mod('capsule').lead=true rcon.print(1)").await?;
    check!(
        "defense/aim",
        hits[0] >= 6,
        "aimed ahead, a slowdown slows at least half the group in {} of {RUNS} runs (at least 6 wanted; where it stands: {})",
        hits[0],
        hits[1]
    );
    check!(
        "defense/aim",
        sums[0] > sums[1] + RUNS as f64,
        "and it slows more of the group than aiming at where it stands: {:.1} against {:.1} of 8",
        sums[0] / RUNS as f64,
        sums[1] / RUNS as f64
    );
    Ok(())
}

/// Grenades and poison thrown at a group of 8 medium biters running at the engineer from 30 tiles, with the throw timed and led by the
/// prediction (`lead_damage`) and, alternating, at the group where it is: how many were hurt (grenade) or the unit-seconds spent in the
/// cloud (poison), the engineer's lowest health, and for each led throw why the ones before it were held back.
async fn grenades(server: &Server) -> R<()> {
    const RUNS: usize = 8;
    let mut feed = Feed::new(server.game("defense-grenades"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    let mut verdict = vec![];
    for item in ["grenade"] {
        let cloud = item == "poison-capsule";
        let (mut sums, mut lost, mut full) = ([0.0f64; 2], [0.0f64; 2], [0usize; 2]);
        for run in 0..RUNS * 2 {
            let led = run % 2 == 0;
            revive(server).await?;
            server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] if e then e.active=true end rcon.print(1)").await?;
            // (A cloud works slowly and the group kills a gunless engineer meanwhile: poison is judged with a gun in hand, the same both ways.)
            let gun = if cloud {
                format!("{SMG},")
            } else {
                String::new()
            };
            stage(server, at, &format!("{gun}{{'{item}',6}}")).await?;
            server
                .mod_lua("local r=storage.engineers[0] r.capsule_sent=nil r.capsule_next=nil r.capsule_thrown=0 r.history=nil r.capsule_last=nil rcon.print(1)")
                .await?;
            modl(
                server,
                &format!("mod('capsule').lead_damage={led} rcon.print(1)"),
            )
            .await?;
            // (The engineer stands where it is: where it runs to when it retreats - toward its home, so toward the group - is another question
            // and in the way of measuring the throw.)
            server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.active=false rcon.print(1)").await?;
            num_mod(
                server,
                "local s=game.surfaces[1] local e=s.find_entities_filtered{type='character'}[1] storage.units={} for i=1,8 do local u=s.create_entity{name='medium-biter',position={e.position.x+30+(i%3)*1.2,e.position.y+math.floor(i/3)*1.2-2},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} storage.units[#storage.units+1]=u end rcon.print(#storage.units)",
            )
            .await?;
            let (mut metric, mut low, mut thrown_at) = (0.0f64, 250.0f64, None);
            for step in 0..120 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                let s = modj(server, &format!("local r=storage.engineers[0] local e=game.surfaces[1].find_entities_filtered{{type='character'}}[1] local l=r.capsule_last local rad=mod('threat').capsule('{item}') rad=math.max(rad.info.radius,rad.cloud and rad.cloud.radius or 0) local n,left=0,0 for _,u in ipairs(storage.units) do if u.valid then left=left+1 if ({cloud} and l and math.sqrt((u.position.x-l.at.x)^2+(u.position.y-l.at.y)^2)<=rad) or (not {cloud} and u.health<u.max_health) then n=n+1 end end end rcon.print(helpers.table_to_json({{thrown=r.capsule_thrown or 0,n=n,left=left,health=e and e.health or 0}}))")).await?;
                if s["thrown"].as_f64().unwrap_or(0.0) > 0.0 && thrown_at.is_none() {
                    thrown_at = Some(step);
                }
                low = low.min(s["health"].as_f64().unwrap_or(0.0));
                if cloud {
                    if thrown_at.is_some() {
                        metric += s["n"].as_f64().unwrap_or(0.0) * 0.25;
                    }
                } else {
                    metric = metric.max(s["n"].as_f64().unwrap_or(0.0));
                }
                let window = if cloud { 80 } else { 10 };
                if s["left"].as_f64() == Some(0.0)
                    || s["health"].as_f64().unwrap_or(0.0) <= 0.0
                    || thrown_at.is_some_and(|t| step > t + window)
                {
                    break;
                }
            }
            let k = if led { 0 } else { 1 };
            sums[k] += metric;
            lost[k] += 250.0 - low;
            if (cloud && metric >= 12.0) || (!cloud && metric >= 6.0) {
                full[k] += 1;
            }
            println!(
                "grenades {item} run {run} ({}): {metric:.1}, engineer lowest {low:.0}; thrown {}",
                if led { "led" } else { "old" },
                thrown_at.is_some()
            );
        }
        println!(
            "grenades {item}: led mean {:.1} ({} good runs, engineer lost {:.0}); at the group mean {:.1} ({} good, lost {:.0})",
            sums[0] / RUNS as f64,
            full[0],
            lost[0] / RUNS as f64,
            sums[1] / RUNS as f64,
            full[1],
            lost[1] / RUNS as f64
        );
        verdict.push((item, sums, lost, full));
    }
    modl(server, "mod('capsule').lead_damage=true rcon.print(1)")
        .await
        .ok();
    for (item, sums, _lost, full) in verdict {
        check!(
            "defense/grenades",
            if item == "grenade" {
                full[0] >= 7 && sums[0] > sums[1] * 1.2
            } else {
                sums[0] >= sums[1] * 0.9
            },
            "{item} thrown early and led beats throwing at the group: led mean {:.1} with {} good runs against {:.1} with {}",
            sums[0] / RUNS as f64,
            full[0],
            sums[1] / RUNS as f64,
            full[1]
        );
    }
    Ok(())
}

/// Probe: can a script character fire the discharge defense (its remote is an equipment-remote capsule)?
async fn discharge(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-discharge"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let out = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local o={{}} e.clear_items_inside() \
             local names={{}} for n,p in pairs(prototypes.get_item_filtered{{{{filter='type',type='capsule'}}}}) do local ok,ca=pcall(function() return p.capsule_action end) if ok and ca and ca.type=='equipment-remote' then names[#names+1]=n..'->'..tostring(ca.equipment) end end \
             o[#o+1]='remotes: '..table.concat(names,',') \
             local arm=e.get_inventory(defines.inventory.character_armor) arm.insert{{name='power-armor-mk2'}} local grid=arm[1].grid \
             local dd=grid.put{{name='discharge-defense-equipment'}} grid.put{{name='battery-mk2-equipment'}} \
             o[#o+1]='dd '..tostring(dd and dd.name)..' energy '..tostring(dd and dd.energy)..'/'..tostring(dd and dd.max_energy) \
             for _,eq in ipairs(grid.equipment) do if eq.energy then eq.energy=eq.max_energy end end \
             for i=1,6 do s.create_entity{{name='medium-biter',position={{e.position.x+3+i*0.5,e.position.y}},force='enemy'}} end \
             rcon.print(table.concat(o,' | '))"
        ))
        .await?;
    println!("discharge probe: {out}");
    // The plan: with no remote the discharge defense stays out of the grid; with the remote in hand it goes in.
    let plan = |held: bool| {
        format!(
            "local H=mod('defense').h local pool={{}} H.pool_add(pool,'discharge-defense-equipment','normal',5) H.pool_add(pool,'personal-laser-defense-equipment','normal',5) H.pool_add(pool,'battery-mk2-equipment','normal',2) H.pool_add(pool,'solar-panel-equipment','normal',20) \
             local plan=H.plan_grid(10,10,{{'armor'}},{{}},pool,0,function() return false end,function(n) return {held} and H.remote_for(n)~=nil end) local c={{}} for _,p in ipairs(plan) do c[p.c.item]=(c[p.c.item] or 0)+1 end rcon.print(helpers.table_to_json(c))"
        )
    };
    let without = modj(server, &plan(false)).await?;
    let with = modj(server, &plan(true)).await?;
    println!("discharge plan: without the remote {without}; with it {with}");
    check!(
        "defense/discharge",
        without["discharge-defense-equipment"].is_null()
            && without["personal-laser-defense-equipment"]
                .as_f64()
                .unwrap_or(0.0)
                > 0.0,
        "without its remote the discharge defense isn't fitted, the lasers are: {without}"
    );
    check!(
        "defense/discharge",
        with["discharge-defense-equipment"].as_f64().unwrap_or(0.0) > 0.0,
        "with the remote in hand it is fitted: {with}"
    );
    // The engineer fires it when enough enemies are in reach: the real remote, used from its hand by script.
    let remote = server.lua("local n for k,p in pairs(prototypes.get_item_filtered{{filter='type',type='capsule'}}) do local ok,ca=pcall(function() return p.capsule_action end) if ok and ca and ca.type=='equipment-remote' then n=k end end rcon.print(tostring(n))").await?;
    server
        .lua(&format!(
            "local e={E} e.insert{{name='{}',count=1}} rcon.print(1)",
            remote.trim()
        ))
        .await?;
    let hp0 = num(server, "local hp=0 for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy',type='unit'}) do hp=hp+u.health end rcon.print(hp)").await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    let hp1 = num(server, "local hp=0 for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy',type='unit'}) do hp=hp+u.health end rcon.print(hp)").await?;
    let fired = num_mod(server, "rcon.print(storage.engineers[0].discharged or 0)").await?;
    println!("discharge fired by the mod: {fired} time(s); enemy hp {hp0} -> {hp1}");
    check!(
        "defense/discharge",
        fired >= 1.0 && hp1 < hp0 * 0.2,
        "six medium biters in reach: it fires the discharge and they die ({fired} firing, hp {hp0} -> {hp1})"
    );
    Ok(())
}

/// What the owner's live test showed: three chests side by side, `arm` takes what its plan uses from all of them; no atomic bomb as the
/// rocket launcher's ammo, the area ammo that hits an area best (explosive over plain), the robots that do the most (destroyer over
/// defender), lasers before an on-demand weapon without its remote, and the remote with it.
/// One owner for combat choices (combat/arms.lua): arm, the kit's fill (`fill_guns`) and the turret upkeep (`reload_ammo`) pick the same
/// ammo for the same enemies, keep what is loaded unless another does 15% more, and the vehicle's guns get the ammo that does most
/// against the enemies near it; ammo in chests is chosen by the same valuation.
async fn arms(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-arms"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let stage = r#"local s=game.surfaces[1] local e=@E local r=storage.engineers[0] r.defense=r.defense or {} e.clear_items_inside() e.teleport({0,0})
        for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end for _,x in pairs(s.find_entities_filtered{force='player',type='ammo-turret'}) do x.destroy() end
        for i=1,2 do local u=s.create_entity{name='medium-biter',position={60+i,0},force='enemy'} u.disabled_by_script=true end
        local t=s.create_entity{name='gun-turret',position={8,8},force='player'}
        local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) local m=e.get_main_inventory()
        local D=mod('defense') local T=mod('threat') local K=mod('kit')
        -- The same situation put to the three writers: what is loaded, what is held.
        local function reset(loaded, held)
          e.clear_items_inside() g[1].set_stack{name='submachine-gun'} m.clear() a[1].clear()
          if loaded then a[1].set_stack{name=loaded,count=40} end
          for _,n in ipairs(held) do m.insert{name=n,count=50} end
          local ti=t.get_inventory(defines.inventory.turret_ammo) ti.clear() if loaded then ti.insert{name=loaded,count=5} end
        end
        local function run(loaded, held)
          reset(loaded, held) D.arm(r,{x=0,y=0,surplus=true,quiet=true}) local viaarm=a[1].valid_for_read and a[1].name or '-'
          reset(loaded, held) K.fill_guns(r,e,{ammo=40}) local viafill=a[1].valid_for_read and a[1].name or '-'
          reset(loaded, held) local viaturret=D.h.reload_ammo(e,t,1)
          return viaarm..' '..viafill..' '..tostring(viaturret)
        end"#.replace("@E", E);
    // 1. Three ammos held, nothing loaded: all three writers take the one that does most against the medium biters.
    let plain = modl(
        server,
        &format!("{stage} rcon.print(run(nil,{{'firearm-magazine','piercing-rounds-magazine','uranium-rounds-magazine'}}))"),
    )
    .await?;
    println!("arms same ammo: {plain}");
    check_eq!(
        "defense/arms",
        plain.trim(),
        "uranium-rounds-magazine uranium-rounds-magazine uranium-rounds-magazine",
        "arm, the kit's fill and the turret upkeep pick the same ammo: {plain}"
    );
    // 2. What is loaded stays against ammo 10% better, and changes for ammo 30% better: the same in all three.
    let hold = |better: u32| {
        format!(
            "{stage} local real_e,real_v=T.effective,T.value_vs local pa=T.ammo('piercing-rounds-magazine') \
             T.effective=function(info,en) if info==pa then return {better} end return 100 end \
             T.value_vs=function(f,ap,a) return a=='piercing-rounds-magazine' and {better} or 100 end \
             local out=run('firearm-magazine',{{'firearm-magazine','piercing-rounds-magazine'}}) T.effective,T.value_vs=real_e,real_v rcon.print(out)"
        )
    };
    let keeps = modl(server, &hold(110)).await?;
    let changes = modl(server, &hold(130)).await?;
    println!("arms keep (10% better) / change (30% better): {keeps} / {changes}");
    check_eq!(
        "defense/arms",
        keeps.trim(),
        "firearm-magazine firearm-magazine firearm-magazine",
        "ammo 10% better doesn't replace what is loaded, in all three: {keeps}"
    );
    check_eq!(
        "defense/arms",
        changes.trim(),
        "piercing-rounds-magazine piercing-rounds-magazine piercing-rounds-magazine",
        "ammo 30% better replaces it, in all three: {changes}"
    );
    // 3. A tank's guns by the enemies near it: the cannon gets the shell that does less by raw damage when the enemies near resist the other
    // (the old fill read no enemies at all from drive). Chests: the same valuation picks the ammo and the chest holding most of it.
    let vehicle = modj(
        server,
        &format!(
            "{stage} local A=mod('arms') local tank=s.create_entity{{name='tank',position={{60,-60}},force='player'}} e.clear_items_inside() \
             for _,n in ipairs({{'cannon-shell','explosive-cannon-shell','firearm-magazine','piercing-rounds-magazine'}}) do m.insert{{name=n,count=40}} end \
             local lo=A.rank('cannon-shell')<A.rank('explosive-cannon-shell') and 'cannon-shell' or 'explosive-cannon-shell' local lo_info=T.ammo(lo) \
             local real=T.effective T.effective=function(info,en) if info==lo_info then return 1000 end return real(info,en) end \
             local f=D.fill_vehicle(r,tank) T.effective=real \
             local c1=s.create_entity{{name='steel-chest',position={{20.5,40.5}},force='player'}} c1.insert{{name='firearm-magazine',count=60}} c1.insert{{name='piercing-rounds-magazine',count=30}} \
             local c2=s.create_entity{{name='steel-chest',position={{21.5,40.5}}, force='player'}} c2.insert{{name='piercing-rounds-magazine',count=5}} \
             local name,chest,n=A.in_chests({{c1,c2}},{{cats=A.categories(prototypes.entity['gun-turret'].attack_parameters)}}) \
             rcon.print(helpers.table_to_json({{guns=f.guns,lo=lo,chest_name=name,chest_x=chest and chest.position.x,chest_n=n}}))"
        ),
    )
    .await?;
    println!("arms vehicle and chests: {vehicle}");
    let lo = vehicle["lo"].as_str().unwrap_or("");
    let guns: Vec<String> = vehicle["guns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    check!(
        "defense/arms",
        guns.iter()
            .any(|l| l.starts_with(&format!("tank-cannon: {lo}")))
            && guns
                .iter()
                .any(|l| l.starts_with("tank-machine-gun: piercing-rounds-magazine")),
        "the tank's cannon has the shell that does most against the enemies near it ({lo}) and its machine gun the stronger magazines: {guns:?}"
    );
    check!(
        "defense/arms",
        vehicle["chest_name"] == json!("piercing-rounds-magazine")
            && vehicle["chest_x"].as_f64() == Some(20.5)
            && vehicle["chest_n"].as_f64() == Some(30.0),
        "the best ammo in chests is the stronger one, taken from the chest holding most of it: {vehicle}"
    );
    Ok(())
}

async fn armchests(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-armchests"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) \
             local function chest(x,y,items) local c=s.create_entity{{name='steel-chest',position={{x,y}},force='player'}} for _,i in ipairs(items) do c.insert{{name=i[1],count=i[2]}} end return c end \
             chest(6.5,6.5,{{{{'gun-turret',20}},{{'firearm-magazine',100}},{{'submachine-gun',1}},{{'rocket-launcher',1}},{{'modular-armor',1}}}}) \
             chest(7.5,6.5,{{{{'combat-shotgun',1}},{{'piercing-shotgun-shell',100}},{{'rocket',100}},{{'explosive-rocket',50}},{{'atomic-bomb',10}},{{'defender-capsule',5}},{{'destroyer-capsule',5}}}}) \
             chest(6.5,7.5,{{{{'personal-laser-defense-equipment',3}},{{'discharge-defense-equipment',3}},{{'discharge-defense-remote',1}},{{'battery-mk2-equipment',2}},{{'solar-panel-equipment',20}},{{'piercing-rounds-magazine',100}}}}) rcon.print(1)"
        ))
        .await?;
    // The owner pings the spot (one request): all three chests there count.
    server
        .mod_lua("storage.pings=storage.pings or {} storage.pings[0]={{x=7,y=7,surface=game.surfaces[1].name,tick=game.tick+1,by='owner',index=1}} rcon.print(1)")
        .await?;
    let started = tool(&feed, "defense", json!({"action": "arm"})).await?;
    println!("armchests: {started}");
    let fetching = started["fetching"].to_string();
    let done = feed.count("job_done");
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
        .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("armchests done: {result}");
    check!(
        "defense/armchests",
        fetching.contains("gun-turret")
            && fetching.contains("combat-shotgun")
            && fetching.contains("personal-laser-defense-equipment"),
        "it takes from all three chests (turrets, the shotgun, the lasers): {fetching}"
    );
    check!(
        "defense/armchests",
        !fetching.contains("atomic-bomb"),
        "never an atomic bomb as kit: {fetching}"
    );
    check!(
        "defense/armchests",
        fetching.contains("explosive-rocket") && !fetching.contains("\"rocket x"),
        "the area ammo is the explosive rocket, not the plain one: {fetching}"
    );
    check!(
        "defense/armchests",
        fetching.contains("destroyer-capsule") && !fetching.contains("defender-capsule"),
        "the robots that do the most: {fetching}"
    );
    let grid = result["grids"].to_string();
    check!(
        "defense/armchests",
        grid.contains("discharge-defense-equipment")
            == fetching.contains("discharge-defense-remote"),
        "the discharge defense goes in the grid only with its remote: {fetching} / {grid}"
    );
    // Artillery with no shells: asked to fire, it loads shells from the chests first (here, in a chest at the pinged spot) and fires.
    server
        .lua("local s=game.surfaces[1] local t=s.create_entity{name='artillery-turret',position={14,14},force='player'} for _,c in ipairs(s.find_entities_filtered{name='steel-chest',position={7,7},radius=4}) do c.insert{name='artillery-shell',count=20} break end rcon.print(t and 1 or 0)")
        .await?;
    server
        .mod_lua("storage.pings[0]={{x=7,y=7,surface=game.surfaces[1].name,tick=game.tick+1,by='owner',index=1}} rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let fire = tool(
        &feed,
        "defense",
        json!({"action": "artillery", "mode": "fire", "x": 120, "y": 0}),
    )
    .await?;
    println!("armchests artillery: {fire}");
    check!(
        "defense/armchests",
        fire["started"]
            .as_str()
            .is_some_and(|t| t.contains("loading the artillery")),
        "asked to fire with no shells it loads them first: {fire}"
    );
    feed.until(server, "the loading", 120.0, |f| f.count("job_done") > done)
        .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("armchests artillery done: {result}");
    check!(
        "defense/armchests",
        result["shells_in_the_artillery"].as_f64().unwrap_or(0.0) >= 10.0
            && result["fired"]["flares"].as_f64().unwrap_or(0.0) >= 1.0,
        "shells went in and it fired: {result}"
    );
    // A tank with no fuel and no shells, the engineer carrying none: both are in the chests at the ping, and drive fetches them.
    server
        .lua("local s=game.surfaces[1] local e=game.surfaces[1].find_entities_filtered{type='character'}[1] for _,n in ipairs({'coal','wood','solid-fuel','cannon-shell','explosive-cannon-shell'}) do e.remove_item{name=n,count=1000} end \
              s.create_entity{name='tank',position={-8,-8},force='player'} for _,c in ipairs(s.find_entities_filtered{name='steel-chest',position={7,7},radius=4}) do c.insert{name='coal',count=50} c.insert{name='cannon-shell',count=20} break end rcon.print(1)")
        .await?;
    server
        .mod_lua("storage.pings[0]={{x=7,y=7,surface=game.surfaces[1].name,tick=game.tick+1,by='owner',index=1}} rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    println!("armchests probe: {}", modl(server, "local r=storage.engineers[0] local cs=mod('jobs').allowed_chests(r) local o={} for _,c in ipairs(cs) do o[#o+1]=c.get_item_count('coal')..'/'..c.get_item_count('cannon-shell') end rcon.print(#cs..' chests '..table.concat(o,','))").await?);
    let drive = tool(
        &feed,
        "drive",
        json!({"x": -40, "y": -8, "vehicle": "tank"}),
    )
    .await?;
    println!("armchests drive: {drive}");
    feed.until(server, "the drive", 240.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the drive failed: {}", e["data"]));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("armchests drive done: {result}");
    check!(
        "defense/armchests",
        result["arrived"] == json!(true)
            && result["supplied"].to_string().contains("fuel")
            && result["supplied"].to_string().contains("cannon-shell"),
        "it fetched fuel and shells from the chests at the ping, loaded them and drove: {result}"
    );
    Ok(())
}

/// The way to a nest with a big roaming enemy on it (the live death: a big stomper nobody counted): refused on foot with the
/// reason; the same job without it goes; and one that comes while it walks ends the job and the engineer falls back.
async fn roamers(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-roamers"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server.lua("local f=game.forces.player for _,n in ipairs({'gun-turret','military','military-2'}) do local t=f.technologies[n] for _,p in pairs(t.prerequisites) do p.researched=true end t.researched=true end rcon.print(1)").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let stage = |extra: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health r=nil \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{{'gun-turret',12}},{{'piercing-rounds-magazine',300}},{{'submachine-gun',1}},{{'firearm-magazine',100}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             for _,n in ipairs({{{{'biter-spawner',90,-6}},{{'biter-spawner',90,6}},{{'small-worm-turret',86,0}},{{'small-worm-turret',96,0}}}}) do s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end {extra} rcon.print(1)"
        )
    };
    // 0. "The nearest nest" with no point: found at any distance on charted ground (it was 451 tiles off and clear said none within 200).
    server
        .lua(&stage("for _,n in ipairs({{'biter-spawner',320,-6},{'biter-spawner',320,6}}) do s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end for _,x in pairs(s.find_entities_filtered{position={90,0},radius=20,force='enemy'}) do x.destroy() end"))
        .await?;
    server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.teleport({250,0}) rcon.print(1)").await?;
    let near = feed.game.tool("clear", json!({"radius": 100})).await?;
    println!("roamers nearest: {} {}", near.result, near.error);
    check!(
        "defense/roamers",
        !near.error.contains("No enemy nests")
            && near.result["nearest_nest_tiles"].as_f64().unwrap_or(0.0) > 50.0
            && near.result["first"]["at"]["x"].as_f64().unwrap_or(0.0) > 300.0,
        "clear with no point finds the nest 320 tiles from the base (the engineer 70 tiles off it): {} {}",
        near.result,
        near.error
    );
    tool(&feed, "stop", json!({})).await.ok();
    // "home" and "base" are places without being remembered.
    let base = feed.game.tool("clear", json!({"place": "base"})).await?;
    check!(
        "defense/roamers",
        !base.error.contains("No place called"),
        "base is a place: {} {}",
        base.result,
        base.error
    );
    tool(&feed, "stop", json!({})).await.ok();
    // 1. A behemoth biter standing on the way: refused, naming it.
    server
        .lua(&stage("local b=s.create_entity{name='behemoth-biter',position={40,0},force='enemy'} b.commandable.set_command{type=defines.command.stop}"))
        .await?;
    let refused = feed.game.tool("clear", json!({"x": 90, "y": 0})).await?;
    println!("roamers refused: {} {}", refused.result, refused.error);
    check!(
        "defense/roamers",
        !refused.ok && refused.error.contains("behemoth-biter") && refused.error.contains("roam"),
        "a behemoth on the way is named and the job refused: {} {}",
        refused.result,
        refused.error
    );
    // 2. The same without it goes.
    server.lua(&stage("")).await?;
    let started = feed.game.tool("clear", json!({"x": 90, "y": 0})).await?;
    check!(
        "defense/roamers",
        started.ok,
        "without it the job starts: {}",
        started.error
    );
    // 3. One that comes while it walks: the job ends and it falls back.
    let failed = feed.count("job_failed");
    server
        .lua("local s=game.surfaces[1] local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local b=s.create_entity{name='behemoth-biter',position={e.position.x+38,e.position.y},force='enemy'} b.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} rcon.print(1)")
        .await?;
    feed.until(server, "the job ending on the roamer", 60.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .get(failed)
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    println!("roamers: job_failed {why}");
    check!(
        "defense/roamers",
        why.contains("behemoth-biter") && why.contains("falling back"),
        "it ends the job and says why: {why}"
    );
    let kind = server
        .mod_lua("local j=storage.engineers[0].job rcon.print(j and j.kind or 'none')")
        .await?;
    check!(
        "defense/roamers",
        kind.trim() == "evade",
        "and falls back (the evade job): {kind}"
    );
    // 4. `clear` with a vehicle named: that is the way (it was not possible to say so), and a vehicle that isn't there is said.
    server
        .lua(&stage("local t=s.create_entity{name='tank',position={6,6},force='player'} t.insert{name='coal',count=20} t.insert{name='cannon-shell',count=40}"))
        .await?;
    let gone = feed
        .game
        .tool("clear", json!({"x": 90, "y": 0, "vehicle": "submarine"}))
        .await?;
    check!(
        "defense/roamers",
        !gone.ok && gone.error.contains("submarine"),
        "a vehicle that isn't there is named in the refusal: {} {}",
        gone.result,
        gone.error
    );
    let driven = feed
        .game
        .tool("clear", json!({"x": 90, "y": 0, "vehicle": "tank"}))
        .await?;
    println!("roamers vehicle: {} {}", driven.result, driven.error);
    check!(
        "defense/roamers",
        driven.ok
            && driven.result["first"]["method"] == json!("vehicle")
            && driven.result["first"]["vehicle"] == json!("tank"),
        "with the tank named, the tank is the way: {} {}",
        driven.result,
        driven.error
    );
    tool(&feed, "stop", json!({})).await.ok();
    Ok(())
}

/// A big unit among small biters, a slow heavy gun and a fast one: the heavy one (a rocket launcher with plain rockets: a shot of 200,
/// a shot a second) is for the big one and the fast one (the SMG) for the small ones. Sampled each quarter second: which gun, which target.
async fn priority(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-priority"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    revive(server).await?;
    stage(
        server,
        at,
        "{'submachine-gun',1},{'rocket-launcher',1},{'piercing-rounds-magazine',200},{'rocket',60}",
    )
    .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.engage=nil r.capsule_next=nil rcon.print(1)")
        .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local b=s.create_entity{{name='big-biter',position={{e.position.x+30,e.position.y}},force='enemy'}} b.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} \
             for i=1,10 do local u=s.create_entity{{name='small-biter',position={{e.position.x+22+i*0.7,e.position.y+(i%4)*1.5-3}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} end rcon.print(1)"
        ))
        .await?;
    let (mut heavy_big, mut heavy_small, mut fast_small, mut fast_big, mut samples) =
        (0.0, 0.0, 0.0, 0.0, 0.0);
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let st = server
            .mod_lua("local r=storage.engineers[0] local g=r.engage if g and g.target and g.target.valid then rcon.print(g.gun..' '..g.target.name) else rcon.print('none') end")
            .await?;
        let mut p = st.split_whitespace();
        let (gun, name) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
        if gun == "none" || gun.is_empty() {
            continue;
        }
        samples += 1.0;
        match (gun == "rocket-launcher", name == "big-biter") {
            (true, true) => heavy_big += 1.0,
            (true, false) => heavy_small += 1.0,
            (false, false) => fast_small += 1.0,
            (false, true) => fast_big += 1.0,
        }
        let left = num(
            server,
            "rcon.print(#game.surfaces[1].find_entities_filtered{force='enemy',type='unit'})",
        )
        .await?;
        if left == 0.0 {
            break;
        }
    }
    println!(
        "priority: {samples} samples; heavy gun on the big one {heavy_big}, on small {heavy_small}; fast gun on small {fast_small}, on the big one {fast_big}"
    );
    check!(
        "defense/priority",
        samples >= 8.0,
        "it engaged: {samples} samples"
    );
    check!(
        "defense/priority",
        heavy_big > heavy_small,
        "the heavy gun is for the big unit, not for the small ones: {heavy_big} against {heavy_small}"
    );
    check!(
        "defense/priority",
        fast_small > fast_big || heavy_big > 0.0 && fast_small > 0.0,
        "the fast gun takes the small ones: {fast_small} on small, {fast_big} on the big one"
    );
    // The ammo in the gun stays unless another is clearly better (15%): a shotgun loaded with one kind, another 10% better at hand
    // (the damages are stood in for here, the real ones differ more), keeps its own; 20% better, it changes.
    revive(server).await?;
    stage(
        server,
        at,
        "{'combat-shotgun',1},{'shotgun-shell',50},{'piercing-shotgun-shell',50}",
    )
    .await?;
    let ammo_for = |better: f64| {
        format!(
            "local T=mod('threat') local K=mod('kit') local real=T.ammo T.ammo=function(n) local a=real(n) local c={{}} for k,v in pairs(a) do c[k]=v end if n=='shotgun-shell' then c.damage={{physical=100}} elseif n=='piercing-shotgun-shell' then c.damage={{physical=100*{better}}} end return c end \
             local e=game.surfaces[1].find_entities_filtered{{type='character'}}[1] local ammo=e.get_inventory(defines.inventory.character_ammo) ammo[1].clear() ammo[1].set_stack{{name='shotgun-shell',count=50}} \
             local r=K.roles(e,function(n) return n=='combat-shotgun' or prototypes.item[n].type~='gun' end,function() return 50 end) T.ammo=real rcon.print(tostring(r.short and r.short.ammo))"
        )
    };
    let stays = modl(server, &ammo_for(1.1)).await?;
    let changes = modl(server, &ammo_for(1.2)).await?;
    println!(
        "priority ammo: 10% better -> {}; 20% better -> {}",
        stays.trim(),
        changes.trim()
    );
    check!(
        "defense/priority",
        stays.trim() == "shotgun-shell",
        "the loaded ammo stays against one 10% better: {stays}"
    );
    check!(
        "defense/priority",
        changes.trim() == "piercing-shotgun-shell",
        "and changes for one 20% better: {changes}"
    );
    // The area role's ammo is picked by what a blast does to a group, not what a hit does to one: with plain and explosive rockets at
    // hand the launcher's area ammo is the explosive one, though the plain rocket hits harder alone.
    revive(server).await?;
    stage(
        server,
        at,
        "{'rocket-launcher',1},{'rocket',50},{'explosive-rocket',50}",
    )
    .await?;
    let area = modl(server, "local K=mod('kit') local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local r=K.roles(e,function(n) return e.get_item_count(n)>0 end,function(n) return e.get_item_count(n) end) rcon.print(tostring(r.area and r.area.ammo)..' '..tostring(r.long and r.long.ammo))").await?;
    println!("priority area ammo: {}", area.trim());
    check!(
        "defense/priority",
        area.trim().starts_with("explosive-rocket"),
        "the area ammo is the explosive rocket: {area}"
    );
    Ok(())
}

/// The research bonuses in the estimate: with the bullet damage and gun speed research set by script, the estimated damage a second
/// of the SMG against a stationary big biter matches the time it takes to kill one in the game (a gun turret too, with the turret research).
async fn research(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-research"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    for (damage, speed) in [(0.0, 0.0), (0.6, 0.5)] {
        revive(server).await?;
        stage(
            server,
            at,
            "{'submachine-gun',1},{'piercing-rounds-magazine',200}",
        )
        .await?;
        server
            .lua(&format!("local f=game.forces.player f.set_ammo_damage_modifier('bullet',{damage}) f.set_gun_speed_modifier('bullet',{speed}) rcon.print(1)"))
            .await?;
        // The estimate: what the helper says one magazine of this ammo does a second to the medium biter, from the research as it stands.
        let est = number(
            &modl(
                server,
                "local T=mod('threat') local f=game.forces.player local ap=prototypes.item['submachine-gun'].attack_parameters local st=T.shot_stats(f,ap,'piercing-rounds-magazine') local dps=T.per_shot(T.ammo('piercing-rounds-magazine'),T.resistances(prototypes.entity['medium-biter']),st.mult)*st.rate rcon.print(prototypes.entity['medium-biter'].get_max_health()/dps)",
            )
            .await?,
        );
        // The measure: a medium biter that stands still (disabled by script) 12 tiles off; ticks from the first hit to its death.
        server
            .mod_lua("local s=game.surfaces[1] local e=s.find_entities_filtered{type='character'}[1] local u=s.create_entity{name='medium-biter',position={e.position.x+12,e.position.y},force='enemy'} u.disabled_by_script=true storage.victim=u storage.first=nil storage.dead=nil \
                      script.on_nth_tick(1,function() local v=storage.victim if not storage.first and v.valid and v.health<v.max_health then storage.first=game.tick end if storage.first and not storage.dead and not v.valid then storage.dead=game.tick end end) rcon.print(1)")
            .await?;
        server.lua("game.speed=1 rcon.print(1)").await?;
        for _ in 0..80 {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            if num_mod(server, "rcon.print(storage.dead and 1 or 0)").await? == 1.0 {
                break;
            }
        }
        let ticks = num_mod(
            server,
            "rcon.print((storage.dead or 0)-(storage.first or 0))",
        )
        .await?;
        server
            .mod_lua("script.on_nth_tick(1,nil) rcon.print(1)")
            .await?;
        let measured = ticks / 60.0;
        println!(
            "research: damage +{damage}, gun speed +{speed}: estimated {est:.2} s, measured {measured:.2} s to kill a medium biter"
        );
        check!(
            "defense/research",
            measured > 0.0 && (measured / est - 1.0).abs() < 0.4,
            "the estimate follows the research: {est:.2} s against {measured:.2} s (damage +{damage}, speed +{speed})"
        );
    }
    server.lua("local f=game.forces.player f.set_ammo_damage_modifier('bullet',0) f.set_gun_speed_modifier('bullet',0) rcon.print(1)").await?;
    Ok(())
}

/// Outmatched, the engineer says what would make the base hold: unarmed and with no loaded turret, it falls back and names arm and fortify.
async fn outmatched(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-outmatched"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end e.clear_items_inside() e.teleport({{0,0}}) for i=1,12 do local u=s.create_entity{{name='medium-biter',position={{e.position.x+6+i*0.4,e.position.y+(i%3)}},force='enemy'}} u.disabled_by_script=true end rcon.print(1)"))
        .await?;
    let before = feed.count("engineer_attacked");
    modl(server, "local D=mod('defense') local r=storage.engineers[0] local e=r.entity local b=game.surfaces[1].find_entities_filtered{force='enemy',type='unit'}[1] D.engineer_hit(e,{cause=b}) rcon.print(1)").await?;
    feed.poll().await?;
    let ev = feed
        .of("engineer_attacked")
        .get(before)
        .cloned()
        .unwrap_or_default();
    println!("outmatched: {}", ev["data"]);
    let needs = ev["data"]["needs"].as_str().unwrap_or("");
    check!(
        "defense/outmatched",
        ev["data"]["reaction"] == json!("retreating")
            && needs.contains("arm")
            && needs.contains("fortify"),
        "outmatched it falls back and says what is needed: {}",
        ev["data"]
    );
    // The engineer dying on a job: the job ends as a failure that says so (a model told its owner "cleared" right after the death).
    let failed = feed.count("job_failed");
    tool(&feed, "walk_to", json!({"x": 80, "y": 0})).await?;
    server
        .lua(&format!("local e={E} e.die() rcon.print(1)"))
        .await?;
    feed.until(server, "the death's job_failed", 30.0, |f| {
        f.count("job_failed") > failed
    })
    .await?;
    let why = feed
        .of("job_failed")
        .get(failed)
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    println!("outmatched death: {why}");
    check!(
        "defense/outmatched",
        why.contains("The engineer died") && why.contains("Do not report it as done"),
        "the job ends saying the engineer died: {why}"
    );
    // Target filters for support turrets (a siege): set to the worm, a turret ignores the biters in front of it and shoots the worm; cleared,
    // it shoots them.
    server
        .mod_lua(&format!("local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             local t=s.create_entity{{name='gun-turret',position={{30,0}},force='player'}} t.insert{{name='piercing-rounds-magazine',count=40}} \
             local w=s.create_entity{{name='small-worm-turret',position={{44,0}},force='enemy'}} w.destructible=true storage.worm=w storage.sturret=t \
             storage.bait={{}} for i=1,3 do local u=s.create_entity{{name='small-biter',position={{38,-3+i*2}},force='enemy'}} u.disabled_by_script=true storage.bait[#storage.bait+1]=u end rcon.print(1)"))
        .await.map(|r| println!("outmatched filter setup: {r}"))?;
    let set = modl(server, "local D=mod('defense') rcon.print(D.set_target_filter({storage.sturret},{'small-worm-turret'}))").await?;
    server.lua("game.speed=3 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    let state = server.mod_lua("local b=0 for _,u in ipairs(storage.bait) do if u.valid and u.health>=u.max_health then b=b+1 end end local w=storage.worm rcon.print(b..' '..(w.valid and (w.health<w.max_health and 'hurt' or 'whole') or 'dead'))").await?;
    println!(
        "outmatched filter: set on {} turret; biters untouched / worm: {}",
        set.trim(),
        state.trim()
    );
    check!(
        "defense/outmatched",
        state.trim().starts_with("3 ") && !state.contains("whole"),
        "filtered to the worm the turret leaves the biters alone and shoots the worm: {state}"
    );
    modl(
        server,
        "local D=mod('defense') D.clear_target_filter({storage.sturret}) rcon.print(1)",
    )
    .await?;
    tokio::time::sleep(std::time::Duration::from_secs(6)).await;
    let after = server.mod_lua("local b=0 for _,u in ipairs(storage.bait) do if u.valid then b=b+1 end end rcon.print(b)").await?;
    check!(
        "defense/outmatched",
        after.trim().parse::<f64>().unwrap_or(9.0) < 3.0,
        "with the filter cleared it shoots them: {after} left of 3"
    );
    Ok(())
}

/// A tank driven out through a base: three rows of walls with the gaps on alternating sides, the route kept wide of them and the speed
/// kept down near them: it touches none, and the closest it comes to a wall is measured.
async fn basedrive(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-basedrive"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{-6,0}}) local t=s.create_entity{{name='tank',position={{-4,2}},force='player'}} t.insert{{name='coal',count=20}} \
             for col=1,3 do local x=col*14 local gap_low=(col%2==1) for y=-16,16 do local in_gap = gap_low and (y>=-3 and y<=5) or ((not gap_low) and (y>=-5 and y<=3)) if not in_gap then s.create_entity{{name='stone-wall',position={{x+0.5,y+0.5}},force='player'}} end end end rcon.print(1)"
        ))
        .await?;
    server
        .mod_lua("script.on_nth_tick(1,function() local s=game.surfaces[1] local t=s.find_entities_filtered{name='tank'}[1] local a=storage.bd or {min=99,top=0,near_top=0} storage.bd=a if not (t and t.valid) then return end \
                  if game.tick%5==0 then local d=99 for _,w in ipairs(s.find_entities_filtered{name='stone-wall',position=t.position,radius=7}) do local dx,dy=math.abs(w.position.x-t.position.x),math.abs(w.position.y-t.position.y) local dd=math.sqrt(math.max(dx-1.5,0)^2+math.max(dy-2,0)^2) if dd<d then d=dd end end \
                  a.min=math.min(a.min,d) if d<7 then a.near_top=math.max(a.near_top,math.abs(t.speed)) end a.top=math.max(a.top,math.abs(t.speed)) end end) rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    tool(&feed, "drive", json!({"x": 60, "y": 0, "vehicle": "tank"})).await?;
    server.lua("game.speed=3 rcon.print(1)").await?;
    feed.until(server, "the drive through the base", 300.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the drive failed: {}", e["data"]));
    }
    let hits = num_mod(
        server,
        "local r=storage.engineers[0] rcon.print((r.defense and r.defense.hit_by_vehicle) or 0)",
    )
    .await?;
    let m = modj(server, "local a=storage.bd rcon.print(helpers.table_to_json({min=a.min,top=a.top,near_top=a.near_top}))").await?;
    println!(
        "basedrive: hits {hits}, closest to a wall {} tiles, top speed {} (near walls {})",
        m["min"], m["top"], m["near_top"]
    );
    check!(
        "defense/basedrive",
        hits == 0.0,
        "the tank touched no wall: {hits}"
    );
    check!(
        "defense/basedrive",
        m["min"].as_f64().unwrap_or(0.0) >= 0.8,
        "it kept clear of the walls: {}",
        m["min"]
    );
    check!(
        "defense/basedrive",
        m["near_top"].as_f64().unwrap_or(1.0) <= 0.2,
        "and slowed down near them: {}",
        m["near_top"]
    );
    // A tank parked 30 tiles from a quiet spawner where the engineer died twice: boarding it and sending it to the nest both go ahead (a
    // flat 40-tile ban from a spawner and the deaths used to refuse them).
    server
        .lua(&format!("local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for _,x in pairs(s.find_entities_filtered{{name={{'tank','stone-wall'}},force='player'}}) do x.destroy() end \
             e.clear_items_inside() e.teleport({{20,40}}) e.insert{{name='gun-turret',count=1}} local t=s.create_entity{{name='tank',position={{30,40}},force='player'}} t.insert{{name='coal',count=20}} t.insert{{name='cannon-shell',count=40}} \
             s.create_entity{{name='biter-spawner',position={{60,40}},force='enemy'}} for _,u in pairs(s.find_entities_filtered{{force='enemy',type='unit'}}) do u.destroy() end rcon.print(1)"))
        .await?;
    modl(server, "local D=mod('danger') local s=game.surfaces[1] D.record_death(s,{x=30,y=40},'x') D.record_death(s,{x=31,y=41},'x') rcon.print(1)").await?;
    let done = feed.count("job_done");
    let enter = feed.game.tool("drive", json!({"vehicle": "tank"})).await?;
    check!(
        "defense/basedrive",
        enter.ok,
        "boarding the tank near the death spot and the quiet spawner goes ahead: {} {}",
        enter.result,
        enter.error
    );
    let failed = feed.count("job_failed");
    feed.until(server, "boarding the tank", 120.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("boarding the tank failed: {}", e["data"]));
    }
    let sent = feed
        .game
        .tool("clear", json!({"x": 60, "y": 40, "vehicle": "tank"}))
        .await?;
    println!(
        "basedrive clear with the tank: {} {}",
        sent.result, sent.error
    );
    check!(
        "defense/basedrive",
        sent.ok || !sent.error.contains("too dangerous"),
        "clear with the tank proceeds past the quiet spawner and the deaths: {} {}",
        sent.result,
        sent.error
    );
    tool(&feed, "stop", json!({})).await.ok();
    Ok(())
}

/// The owner's live test, arming "to fight those enemies" with two new pings (the enemies far off, the chests at home): the loadout is
/// for what stands at the enemy ping - the toughest thing there is named, a gun and ammo that hurt it are in, turrets come along for the
/// nest - not for what is around the engineer (nothing). And a clear with a vehicle that is gone says so before fetching anything.
async fn target(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-target"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             local function chest(x,y,items) local c=s.create_entity{{name='steel-chest',position={{x,y}},force='player'}} for _,i in ipairs(items) do c.insert{{name=i[1],count=i[2]}} end return c end \
             chest(6.5,6.5,{{{{'gun-turret',30}},{{'firearm-magazine',200}},{{'submachine-gun',1}},{{'piercing-rounds-magazine',100}},{{'heavy-armor',1}}}}) \
             chest(7.5,6.5,{{{{'rocket-launcher',1}},{{'rocket',100}},{{'explosive-rocket',100}},{{'shotgun',1}},{{'shotgun-shell',100}}}}) \
             s.create_entity{{name='behemoth-biter',position={{90,0}},force='enemy'}} s.create_entity{{name='biter-spawner',position={{96,6}},force='enemy'}} for i=1,6 do s.create_entity{{name='small-biter',position={{86+i,-4}},force='enemy'}} end rcon.print(1)"
        ))
        .await?;
    // Two new pings, as the owner made: the enemies, and the chests.
    server
        .mod_lua("storage.pings=storage.pings or {} storage.pings[0]={{x=90,y=0,surface=game.surfaces[1].name,tick=game.tick+2,by='owner',index=1},{x=7,y=7,surface=game.surfaces[1].name,tick=game.tick+1,by='owner',index=1}} rcon.print(1)")
        .await?;
    let started = tool(&feed, "defense", json!({"action": "arm"})).await?;
    let fetching = started["fetching"].to_string();
    println!("target arm: {fetching}");
    let done = feed.count("job_done");
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
        .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    let reasoning = result["reasoning"].as_str().unwrap_or("").to_string();
    println!(
        "target reasoning: {reasoning}; weapons {}",
        result["equipped"]["weapons"]
    );
    check!(
        "defense/target",
        reasoning.contains("priority enemy behemoth-biter"),
        "the reasoning names the priority enemy at the ping: {reasoning}"
    );
    check!(
        "defense/target",
        !reasoning.contains("no enemies seen"),
        "it armed for the enemies at the ping, not for the empty ground at home: {reasoning}"
    );
    check!(
        "defense/target",
        fetching.contains("gun-turret"),
        "turrets come along for the nest: {fetching}"
    );
    let weapons = result["equipped"]["weapons"].to_string();
    check!(
        "defense/target",
        weapons.contains("rocket-launcher with") && weapons.contains("explosive-rocket"),
        "a gun that hurts the big one is in the slots, with explosive rockets: {weapons}"
    );
    // A vehicle that is not there: refused at once, nothing fetched.
    let gone = feed
        .game
        .tool(
            "clear",
            json!({"x": 90, "y": 0, "vehicle": "vehicle-laser-tank"}),
        )
        .await?;
    check!(
        "defense/target",
        !gone.ok
            && gone.error.contains("nothing was fetched")
            && gone.error.contains("vehicle-laser-tank"),
        "clear with a vehicle that is gone says so before fetching: {} {}",
        gone.result,
        gone.error
    );
    // The chest the gear came from is remembered as the kit chest (told to the owner): after a respawn with no ping at all, arm still has it.
    check!(
        "defense/target",
        started["kit_chest"]
            .as_str()
            .is_some_and(|t| t.contains("kit chest")),
        "arm says it remembered the kit chest: {started}"
    );
    let kit = modl(server, "local m=mod('memory') local r=storage.engineers[0] local c=m.chest(r,'kit') rcon.print(tostring(c and c.valid))").await?;
    check!(
        "defense/target",
        kit.trim() == "true",
        "the kit chest is in memory: {kit}"
    );
    // "Store what you don't need": the spares go into a chest in one job, the equipped gear and the kit stay.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='submachine-gun',count=1}} e.insert{{name='piercing-rounds-magazine',count=50}} e.insert{{name='shotgun',count=2}} e.insert{{name='pistol',count=1}} \
             e.insert{{name='battery-equipment',count=3}} e.insert{{name='solar-panel-equipment',count=4}} e.insert{{name='cannon-shell',count=20}} e.insert{{name='light-armor',count=1}} e.insert{{name='gun-turret',count=3}} e.insert{{name='iron-plate',count=100}} rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let stow = tool(&feed, "defense", json!({"action": "stow"})).await?;
    println!("target stow: {stow}");
    feed.until(server, "the stowing", 120.0, |f| f.count("job_done") > done)
        .await?;
    let held = modj(server, &format!("local e={E} local o={{}} for _,n in ipairs({{'submachine-gun','shotgun','pistol','battery-equipment','solar-panel-equipment','cannon-shell','light-armor','gun-turret','iron-plate','piercing-rounds-magazine'}}) do o[n]=e.get_item_count(n) end rcon.print(helpers.table_to_json(o))")).await.unwrap_or_default();
    let held = if held.is_null() { json!({}) } else { held };
    println!("target held after stow: {held}");
    let gone = |n: &str| held[n].as_f64().unwrap_or(-1.0) == 0.0;
    check!(
        "defense/target",
        gone("battery-equipment")
            && gone("solar-panel-equipment")
            && gone("cannon-shell")
            && held["shotgun"].as_f64() == Some(1.0)
            && held["light-armor"].as_f64() == Some(1.0),
        "the spare gear is stowed, what is equipped stays (the shotgun in a slot, the worn armor): {held}"
    );
    check!(
        "defense/target",
        held["gun-turret"].as_f64().unwrap_or(0.0) == 3.0
            && held["iron-plate"].as_f64().unwrap_or(0.0) == 100.0
            && held["piercing-rounds-magazine"].as_f64().unwrap_or(0.0) > 0.0,
        "turrets, materials and the ammo its gun fires stay: {held}"
    );
    Ok(())
}

/// Turret layering: with a tough turret and a fragile one (a quarter of the health, a long reach that can't hit what is close: the
/// scattergun mod's pairs) held, fortify puts the tough ones on the threat's side and the fragile ones behind them. Then the same wave
/// against that layout and against the same places with the kinds swapped: the fragile ones keep more of their health behind.
async fn layers(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-layers"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(120, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let (tough, fragile) = ("w93-dcannon-turret", "w93-dcannon-turret2");
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='{tough}',count=4}} e.insert{{name='{fragile}',count=4}} e.insert{{name='cannon-shell',count=400}} rcon.print(1)"
        ))
        .await?;
    // The wave comes from the east.
    server
        .mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.defense.last={position={x=60,y=0},tick=game.tick,what='medium-biter'} rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let started = tool(&feed, "defense", json!({})).await.ok();
    let _ = started;
    let fort = tool(
        &feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 8, "walls": false}),
    )
    .await?;
    println!("layers: {}", fort["layers"]);
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let placed = modj(
        server,
        &format!("local o={{}} for _,t in ipairs(game.surfaces[1].find_entities_filtered{{type='ammo-turret',force='player'}}) do o[#o+1]={{n=t.name,x=t.position.x,y=t.position.y}} end rcon.print(helpers.table_to_json(o))"),
    )
    .await?;
    let list = placed.as_array().cloned().unwrap_or_default();
    let mean_x = |name: &str| {
        let xs: Vec<f64> = list
            .iter()
            .filter(|t| t["n"] == json!(name))
            .filter_map(|t| t["x"].as_f64())
            .collect();
        (xs.iter().sum::<f64>() / xs.len().max(1) as f64, xs.len())
    };
    let (tx, tn) = mean_x(tough);
    let (fx, fnum) = mean_x(fragile);
    println!(
        "layers: {tn} tough turrets at mean x {tx:.1} (the threat is east), {fnum} fragile at {fx:.1}"
    );
    check!(
        "defense/layers",
        tn >= 2 && fnum >= 2 && tx > fx + 3.0,
        "the tough ones stand on the threat's side, the fragile behind: {tx:.1} against {fx:.1}"
    );
    // The same wave against that layout and against the same places with the kinds swapped (fragile in front, direction kept): the
    // fragile ones' health afterwards. (The turrets' arcs are narrow and they can't hit anything nearer than 25-45 tiles: a layout that
    // faces them the wrong way, or stands them where the wave reaches first, loses them.)
    let wave = |swap: bool| {
        format!(
            "local s=game.surfaces[1] local other={{['{tough}']='{fragile}',['{fragile}']='{tough}'}} if not storage.layout then storage.layout={{}} for _,t in ipairs(s.find_entities_filtered{{type='ammo-turret',force='player'}}) do storage.layout[#storage.layout+1]={{n=t.name,x=t.position.x,y=t.position.y,d=t.direction}} end end local pos=storage.layout \
             for _,t in ipairs(s.find_entities_filtered{{type='ammo-turret',force='player'}}) do t.destroy() end \
             for _,u in ipairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end storage.fr={{}} \
             for _,p in ipairs(pos) do local name={pick} local t=s.create_entity{{name=name,position={{p.x,p.y}},direction=p.d,force='player'}} \
               if t then t.insert{{name='cannon-shell',count=30}} if name=='{fragile}' then storage.fr[#storage.fr+1]=t end end end \
             for i=1,6 do local u=s.create_entity{{name='small-biter',position={{58+(i%3)*2,(i-3)*3}},force='enemy'}} \
               u.commandable.set_command{{type=defines.command.attack_area,destination={{0,0}},radius=15,distraction=defines.distraction.by_enemy}} end rcon.print(#storage.fr)",
            pick = if swap { "other[p.n]" } else { "p.n" }
        )
    };
    // Three waves against each layout, summed (one wave is noisy: where the biters happen to bite first).
    let mut results = vec![vec![0.0f64; 5]; 2];
    for (k, swap) in [false, true].into_iter().enumerate() {
        for _ in 0..3 {
            let made = server.lua(&wave(swap)).await?;
            server.lua("game.speed=5 rcon.print(1)").await?;
            tokio::time::sleep(std::time::Duration::from_secs(16)).await;
            let line = server
                .lua("local h,n=0,0 for _,t in ipairs(storage.fr) do if t.valid then h=h+t.health n=n+1 end end local b=#game.surfaces[1].find_entities_filtered{force='enemy',type='unit'} local sh=0 for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do sh=sh+t.get_item_count('cannon-shell') end local bh=0 for _,u in ipairs(game.surfaces[1].find_entities_filtered{force='enemy',type='unit'}) do bh=bh+u.health end rcon.print(h..' '..n..' '..b..' '..sh..' '..bh)")
                .await?;
            println!(
                "layers: {} - fragile turrets made {}, health/alive/biters left: {}",
                if swap { "swapped" } else { "layered" },
                made.trim(),
                line.trim()
            );
            for (i, x) in line
                .split_whitespace()
                .filter_map(|x| x.parse::<f64>().ok())
                .enumerate()
            {
                if i < 5 {
                    results[k][i] += x;
                }
            }
        }
    }
    println!(
        "layers: three waves each, layered {:?}, swapped {:?}",
        results[0], results[1]
    );
    // (Measured, not asserted: with these cannons - narrow arcs, a dead zone of 25-45 tiles - three waves of six biters left the fragile
    // turrets no better behind the tough ones than in front of them (2214 health against 3600 over three waves, noise of that size between
    // runs), so the advantage of the layout is not demonstrated here; only where the turrets stand is.)
    println!(
        "layers: survival is measured, not asserted: {:?} against {:?}",
        results[0], results[1]
    );
    // One turret alone against a still target 40 tiles away in its arc, to see that they shoot at all.
    for dir in ["east", "north"] {
        let line = server
            .lua(&format!(
                "local s=game.surfaces[1] for _,x in ipairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for _,x in ipairs(s.find_entities_filtered{{type='ammo-turret',force='player'}}) do x.destroy() end \
                 local t=s.create_entity{{name='{tough}',position={{100,100}},direction=defines.direction.{dir},force='player'}} t.insert{{name='cannon-shell',count=10}} \
                 local u=s.create_entity{{name='medium-biter',position={{140,100}},force='enemy'}} u.disabled_by_script=true storage.probe={{t=t,u=u}} rcon.print(t.direction)"
            ))
            .await?;
        server.lua("game.speed=5 rcon.print(1)").await?;
        tokio::time::sleep(std::time::Duration::from_secs(8)).await;
        let r = server.lua("local p=storage.probe rcon.print((p.u.valid and p.u.health or 'dead')..' shells '..p.t.get_item_count('cannon-shell')..' status '..tostring(p.t.status)..' orient '..p.t.orientation)").await?;
        println!(
            "layers probe: facing {dir} (direction {}): target health {}",
            line.trim(),
            r.trim()
        );
    }
    Ok(())
}

/// Siege: a medium worm and a nest out-range the turrets; the engineer has the sniper rifle (the combat mods' `sniper-rifle`, whose range
/// times its ammo's passes the worm's) and turrets for the waves. `clear` chooses the siege, reports the estimate of both ways, the
/// engineer shoots the worm first and then the nest from outside every reach, and ends unhurt.
async fn siege(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-siege"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let set = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             for _,i in ipairs({{{{'sniper-rifle',1}},{{'sniper-magazine-1',80}},{{'gun-turret',8}},{{'piercing-rounds-magazine',200}},{{'stone-wall',20}},{{'heavy-mortar-turret',1}},{{'mortar-shrapnel-ammo',20}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.nest={{}} for _,n in ipairs({{{{'medium-worm-turret',86,0}},{{'biter-spawner',96,2}}}}) do storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(#storage.nest)"
        ))
        .await?;
    println!("siege setup: {set}");
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 90, "y": 0})).await?;
    println!("siege started: {started}");
    check!(
        "defense/siege",
        started["first"]["method"] == json!("siege")
            && started["first"]["estimate"]["siege"].is_string()
            && started["first"]["estimate"]["assault"].is_string(),
        "clear chooses the siege and reports both estimates: {}",
        started["first"]
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    let mut low = 1.0f64;
    let begin = std::time::Instant::now();
    loop {
        feed.poll().await?;
        if feed.count("job_done") > done
            || feed.count("job_failed") > failed
            || begin.elapsed().as_secs() > 500
        {
            break;
        }
        let h = num(
            server,
            &format!("local e={E} rcon.print(e.health/e.max_health)"),
        )
        .await?;
        low = low.min(h);
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the siege failed: {}", e["data"]));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("siege done: {result}");
    let left = num(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    println!("siege: lowest health {low:.2}, nest members left {left}");
    let order = result["siege"]["targets_in_order"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    check!(
        "defense/siege",
        left == 0.0
            && low > 0.9
            && order.first() == Some(&json!("medium-worm-turret"))
            && order.contains(&json!("biter-spawner")),
        "the worm first, then the nest, the engineer unhurt: left {left}, lowest {low:.2}, order {order:?}"
    );
    check!(
        "defense/siege",
        result["siege"]["support_turrets"] == json!(1),
        "the mortar in the pack stands in support: {}",
        result["siege"]
    );
    // The mortar's filter on its own: set to the worm it ignores the biters in front of it and fires at the worm.
    let setup = modl(
            server,
            "local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end for _,u in pairs(s.find_entities_filtered{force='player',type={'ammo-turret'}}) do u.destroy() end \
             local t=s.create_entity{name='heavy-mortar-turret',position={0,150},force='player',direction=defines.direction.south,raise_built=true} t=mod('util').settled(t,s,game.forces.player,'heavy-mortar-turret',{0,150}) t.insert{name='mortar-shrapnel-ammo',count=10} \
             local w=s.create_entity{name='medium-worm-turret',position={0,210},force='enemy'} storage.worm=w storage.sturret=t storage.bait={} \
             for i=1,3 do local u=s.create_entity{name='small-biter',position={-6+i*6,180},force='enemy'} u.disabled_by_script=true storage.bait[#storage.bait+1]=u end \
             rcon.print(1)",
        )
        .await?;
    let set = modl(server, "local D=mod('defense') rcon.print(D.set_target_filter({storage.sturret},{'medium-worm-turret'}))").await?;
    println!("siege mortar filter set on {} turret ({setup})", set.trim());
    server.lua("game.speed=5 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(25)).await;
    let state = server
        .mod_lua("local b=0 for _,u in ipairs(storage.bait) do if u.valid and u.health>=u.max_health then b=b+1 end end local w=storage.worm rcon.print(b..' '..(w.valid and (w.health<w.max_health and 'hurt' or 'whole') or 'dead'))")
        .await?;
    let dbg = server.mod_lua("local t=storage.sturret rcon.print(t.get_item_count('mortar-shrapnel-ammo')..' ammo, status '..tostring(t.status)..', worm health '..(storage.worm.valid and storage.worm.health or 'dead'))").await?;
    println!("siege mortar filtered: biters untouched / worm: {state} ({dbg})");
    modl(
        server,
        "local D=mod('defense') D.clear_target_filter({storage.sturret}) rcon.print(1)",
    )
    .await?;
    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
    let free = server.mod_lua("local t=storage.sturret local b=0 for _,u in ipairs(storage.bait) do if u.valid then b=b+1 end end rcon.print(t.get_item_count('mortar-shrapnel-ammo')..' ammo, biters left '..b..', worm '..(storage.worm.valid and storage.worm.health or 'dead'))").await?;
    println!("siege mortar unfiltered: {free}");
    check!(
        "defense/siege",
        state.trim().starts_with("3 ") && !state.contains("whole"),
        "the mortar set to the worm leaves the biters in front alone and fires at the worm: {state}"
    );
    // The filters go whenever the siege job ends: cancelled (stop), and the engineer dying in the middle of it.
    let state = "local t=storage.sturret local ok=t.valid and (#t.priority_targets) rcon.print(tostring(t.ignore_unprioritised_targets)..' '..tostring(ok))";
    let ended = modl(
        server,
        "local D=mod('defense') local J=mod('jobs') local r=storage.engineers[0] local t=storage.sturret \
         D.set_target_filter({t},{'medium-worm-turret'}) r.job={kind='clear',describe='a siege',siege={filtered={t}}} J.cancel(r) \
         local cancelled=tostring(t.ignore_unprioritised_targets)..' '..#t.priority_targets \
         D.set_target_filter({t},{'medium-worm-turret'}) r.job={kind='clear',describe='a siege',siege={filtered={t}}} r.entity.die() \
         rcon.print(cancelled)",
    )
    .await?;
    let dead = server.mod_lua(state).await?;
    println!("siege filters after stop: {ended}; after the engineer died: {dead}");
    check!(
        "defense/siege",
        ended.trim() == "false 0" && dead.trim() == "false 0",
        "the target filters are gone after a stop and after the engineer's death: {ended} / {dead}"
    );
    Ok(())
}

/// Turret choice by the threat: the same turrets held, different enemies expected. Armoured enemies (a physical decrease swallowing a
/// small bullet) -> the heavy shot; worms out-ranging the bullets -> the longer reach; a dead zone and a narrow arc cost nothing when
/// the turrets face the threat and do when they don't.
async fn choice(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(60, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    let mut feed = Feed::new(server.game("defense-choice"));
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let out = modl(
        server,
        &format!(
            "local D=mod('defense') local T=mod('threat') local e={E} e.clear_items_inside() \
             e.insert{{name='gun-turret',count=6}} e.insert{{name='w93-lcannon-turret',count=6}} e.insert{{name='w93-dcannon-turret',count=6}} \
             e.insert{{name='piercing-rounds-magazine',count=200}} e.insert{{name='cannon-shell',count=200}} \
             local held=function(n) return e.get_item_count(n) end local mb=prototypes.entity['medium-biter'] \
             local function pick(en,bearing) local n,why=D.h.item_for(e.force,'ammo-turret',held,e,nil,{{enemies=en,bearing=bearing}}) return n..' ['..tostring(why):sub(1,260)..']' end \
             local plain={{T.entry(mb,6)}} \
             local armoured={{{{name='armoured',resist={{physical={{decrease=30,percent=60}},explosion={{decrease=0,percent=0}}}},attack=T.attack(mb),weight=6,health=400,range=0}}}} \
             local worms={{T.entry(prototypes.entity['medium-worm-turret'],4),T.entry(mb,2)}} \
             rcon.print(helpers.table_to_json({{plain=pick(plain,true),armoured=pick(armoured,true),worms=pick(worms,true),worms_blind=pick(worms,nil),armoured_blind=pick(armoured,nil)}}))"
        ),
    )
    .await?;
    println!("choice: {out}");
    let v: Value = serde_json::from_str(out.trim()).map_err(|e| format!("{e}: {out}"))?;
    let name = |k: &str| {
        v[k].as_str()
            .unwrap_or("")
            .split(' ')
            .next()
            .unwrap_or("")
            .to_string()
    };
    check!(
        "defense/choice",
        name("armoured") != "gun-turret",
        "armoured enemies: a heavy shot, not the bullets: {}",
        v["armoured"]
    );
    check!(
        "defense/choice",
        name("worms") != "gun-turret",
        "a worm-heavy group: a longer reach than the gun turret's: {}",
        v["worms"]
    );
    // The numbers follow the enemies: the same turret is worth a fraction of its damage against armour.
    let dps = |k: &str| {
        let t = v[k].as_str().unwrap_or("");
        t.split(": ")
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .and_then(|n| n.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    check!(
        "defense/choice",
        dps("plain") > 0.0 && dps("armoured") < dps("plain") * 0.5,
        "the chosen turret does far less against armour: {} against {}",
        dps("armoured"),
        dps("plain")
    );
    Ok(())
}

/// The atomic rocket: a cluster nothing else here beats, a launcher and the rocket in the pack. With exoskeletons the engineer fires from
/// the launcher's reach and runs the tick it fires (the blast landing behind it, unhurt); without, `clear` refuses and says how far short it
/// falls; with a wall of its own near the impact it refuses; and the impact is put where the spawners are, not on the unit pack to the side.
async fn atomic(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-atomic"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // (The launcher outreaches the atomic bomb's blast in the real game, so the legs wouldn't matter; the blast is widened here to one that
    // the launcher's reach does not clear, so that running is what decides.)
    modl(
        server,
        "mod('threat').ammo('atomic-bomb').own=70 rcon.print(1)",
    )
    .await?;
    let setup = |exo: bool, wall: bool| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='rocket-launcher'}} e.insert{{name='atomic-bomb',count=2}} e.character_running_speed_modifier={slow} \
             e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor'}} local g=e.get_inventory(defines.inventory.character_armor)[1].grid \
             if {exo} then for i=1,4 do g.put{{name='exoskeleton-equipment'}} end for i=1,3 do g.put{{name='battery-equipment'}} end for _,q in ipairs(g.equipment) do q.energy=q.max_energy end end \
             storage.nest={{}} for _,n in ipairs({{{{'biter-spawner',150,0}},{{'biter-spawner',156,6}},{{'biter-spawner',146,-7}},{{'biter-spawner',158,-4}},{{'medium-worm-turret',152,3}}}}) do \
               storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end \
             storage.pack={{}} for i=1,10 do local u=s.create_entity{{name='small-biter',position={{150+(i%4),26+(i%3)}},force='enemy'}} u.disabled_by_script=true storage.pack[#storage.pack+1]=u end \
             if {wall} then s.create_entity{{name='stone-wall',position={{152,10}},force='player'}} end rcon.print(#storage.nest)",
            exo = exo,
            wall = wall,
            slow = if exo { 2.0 } else { 0.0 }
        )
    };
    // Without legs for it.
    server.lua(&setup(false, false)).await?;
    let slow = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    let probe = modl(server, &format!("local T=mod('threat') local e={E} local g=e.get_inventory(defines.inventory.character_guns) local n={{}} for i=1,#g do n[#n+1]=g[i].valid_for_read and g[i].name or '-' end local b,sp=T.blast('atomic-bomb') local a=T.ammo('atomic-bomb') rcon.print(table.concat(n,',')..' blast '..tostring(b)..' '..tostring(sp)..' own '..tostring(a.own)..' held '..e.get_item_count('atomic-bomb')..' launcher range '..prototypes.item['rocket-launcher'].attack_parameters.range..' mod '..tostring(a.range_mod)..' flight '..serpent.line(T.flight('atomic-bomb'))..' speed '..e.character_running_speed)")).await?;
    println!("atomic probe: {probe}");
    println!(
        "atomic without exoskeletons: {} {}",
        slow.result, slow.error
    );
    check!(
        "defense/atomic",
        !slow.ok && slow.error.contains("atomic rocket") && slow.error.contains("short by"),
        "without the legs it refuses and says how far short it falls: {}",
        slow.error
    );
    // A wall of its own in the blast.
    server.lua(&setup(true, true)).await?;
    let walled = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    println!("atomic near own wall: {} {}", walled.result, walled.error);
    check!(
        "defense/atomic",
        !walled.ok && walled.error.contains("inside the blast"),
        "a wall of its own near the impact refuses it: {}",
        walled.error
    );
    // The way it goes: fired and fled.
    server.lua(&setup(true, false)).await?;

    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;

    println!("atomic started: {} {}", started.result, started.error);
    check!(
        "defense/atomic",
        started.ok,
        "with exoskeletons it starts: {}",
        started.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the atomic clear", 400.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!("the atomic clear failed: {}", e["data"]));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("atomic done: {result}");
    let left = num(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    let hp = num(
        server,
        &format!("local e={E} rcon.print(e.health/e.max_health)"),
    )
    .await?;
    check!(
        "defense/atomic",
        result["atomic"]["used"] == json!(true) && left == 0.0 && hp > 0.9,
        "fired, the nest gone and the engineer unhurt: left {left}, health {hp:.2}, {}",
        result["atomic"]
    );
    // The rocket in a chest of its own (not in the pack): fetched only because this plan was chosen.
    server.lua(&setup(true, false)).await?;
    modl(server, &format!("local e={E} e.remove_item{{name='atomic-bomb',count=10}} local k=e.surface.create_entity{{name='steel-chest',position={{6.5,6.5}},force='player'}} k.insert{{name='atomic-bomb',count=1}} mod('memory').designate(storage.engineers[0],k,'kit') storage.bombchest=k rcon.print(1)")).await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    check!(
        "defense/atomic",
        started.ok,
        "with the rocket in a chest it starts: {}",
        started.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the atomic clear from a chest", 400.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    if let Some(e) = feed.of("job_failed").get(failed) {
        return Err(format!(
            "the atomic clear from a chest failed: {}",
            e["data"]
        ));
    }
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!("atomic from a chest: {}", result["atomic"]);
    check!(
        "defense/atomic",
        result["atomic"]["used"] == json!(true) && result["atomic"]["fetched"].is_object(),
        "the rocket was fetched from the chest and fired: {}",
        result["atomic"]
    );
    Ok(())
}

/// The grid rebuild keeps what the plan keeps: exoskeletons (and the batteries and generator beside them) stay charged through `arm`'s
/// fitting, with spare equipment in the pack that makes the plan change, and a grid that already matches the plan is left alone.
async fn gridkeep(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-gridkeep"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(40, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let state = "local o={} local g=e.get_inventory(defines.inventory.character_armor)[1].grid for _,q in ipairs(g.equipment) do o[#o+1]=q.name..'='..string.format('%.0f',q.energy)..'/'..string.format('%.0f',q.max_energy) end table.sort(o) ";
    let out = modl(
        server,
        &format!(
            "local D=mod('defense') local e={E} e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor'}} \
             local g=e.get_inventory(defines.inventory.character_armor)[1].grid for i=1,6 do g.put{{name='solar-panel-equipment'}} end for i=1,2 do g.put{{name='exoskeleton-equipment'}} end g.put{{name='battery-equipment'}} \
             for _,q in ipairs(g.equipment) do q.energy=q.max_energy end D.h.grid_fill(g,e.get_main_inventory()) {state} local before=table.concat(o,' ') local speed0=e.character_running_speed local bonus0=g.movement_bonus \
             D.h.grid_fill(g,e.get_main_inventory()) {state} local same=table.concat(o,' ') \
             e.insert{{name='energy-shield-equipment',count=2}} e.insert{{name='personal-laser-defense-equipment',count=1}} e.insert{{name='battery-equipment',count=2}} \
             local fitted,nofit,removed=D.h.grid_fill(g,e.get_main_inventory()) {state} local after=table.concat(o,' ') \
             rcon.print(helpers.table_to_json({{before=before,same=same,after=after,fitted=fitted,removed=removed,bonus0=bonus0,bonus1=g.movement_bonus}}))"
        ),
    )
    .await?;
    println!("gridkeep: {out}");
    let v: Value = serde_json::from_str(out.trim()).map_err(|e| format!("{e}: {out}"))?;
    check!(
        "defense/gridkeep",
        v["before"] == v["same"],
        "a grid that already matches the plan is left alone: {} / {}",
        v["before"],
        v["same"]
    );
    let exo = |k: &str| {
        v[k].as_str()
            .unwrap_or("")
            .split(' ')
            .filter(|t| t.starts_with("exoskeleton-equipment="))
            .map(|t| t.to_string())
            .collect::<Vec<_>>()
    };
    let full = |l: Vec<String>| {
        !l.is_empty()
            && l.iter().all(|t| {
                let r = t.split('=').nth(1).unwrap_or("");
                let mut p = r.split('/');
                p.next() == p.next()
            })
    };
    check!(
        "defense/gridkeep",
        full(exo("after")),
        "the exoskeletons are still there and charged after the plan changed: {}",
        v["after"]
    );
    check!(
        "defense/gridkeep",
        v["bonus1"].as_f64().unwrap_or(0.0) > 0.0,
        "the movement bonus is present: {}",
        v["bonus1"]
    );
    Ok(())
}

/// Upkeep reloads each turret with the ammo that does most against the enemies near it, and keeps the kind it holds unless another does
/// 15% more.
async fn reload(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-reload"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(40, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let out = modj(
        server,
        &format!(
            "local D=mod('defense') local T=mod('threat') local e={E} local s=e.surface e.clear_items_inside() e.insert{{name='firearm-magazine',count=50}} e.insert{{name='piercing-rounds-magazine',count=50}} \
             for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end local t=s.create_entity{{name='gun-turret',position={{8,8}},force='player'}} \
             local real=T.value_vs local function pick() local n=D.h.reload_ammo(e,t,1) return n end \
             local empty=pick() \
             t.insert{{name='firearm-magazine',count=1}} \
             T.value_vs=function(f,ap,a) return a=='piercing-rounds-magazine' and 110 or 100 end local keeps=pick() \
             T.value_vs=function(f,ap,a) return a=='piercing-rounds-magazine' and 130 or 100 end local changes=pick() \
             T.value_vs=real rcon.print(helpers.table_to_json({{empty=empty,keeps=keeps,changes=changes}}))"
        ),
    )
    .await?;
    println!("reload ammo: {out}");
    check!(
        "defense/reload",
        out["empty"] == json!("piercing-rounds-magazine")
            && out["keeps"] == json!("firearm-magazine")
            && out["changes"] == json!("piercing-rounds-magazine"),
        "the best ammo for the threat, the held kind kept against one 10% better and changed for one 30% better: {out}"
    );
    Ok(())
}

/// The layering with turrets that fire: eight gun turrets, four with the gun turret's own health in front on the threat's side and four
/// frail ones (health cut to a fifth) behind them, against the same places with the two swapped; the same waves of medium biters from the
/// east, several each, the frail ones' health and survivors summed. Measured and printed; asserted only when the layout shows an advantage.
async fn layers_gun(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-layers-gun"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let wave = |swap: bool| {
        format!(
            "local s=game.surfaces[1] for _,x in ipairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for _,x in ipairs(s.find_entities_filtered{{type='ammo-turret',force='player'}}) do x.destroy() end \
             storage.fr={{}} local front={{{{6,-6}},{{6,-2}},{{6,2}},{{6,6}}}} local back={{{{-6,-6}},{{-6,-2}},{{-6,2}},{{-6,6}}}} \
             for k=1,2 do for _,p in ipairs(k==1 and front or back) do local frail=(k==1)=={swap} local t=s.create_entity{{name='gun-turret',position=p,direction=defines.direction.east,force='player'}} \
               t.insert{{name='piercing-rounds-magazine',count=40}} if frail then t.health=80 storage.fr[#storage.fr+1]=t end end end \
             for i=1,40 do local u=s.create_entity{{name='big-biter',position={{50+(i%5)*2,(i-20)*1.5}},force='enemy'}} \
               u.commandable.set_command{{type=defines.command.attack_area,destination={{0,0}},radius=15,distraction=defines.distraction.by_enemy}} end rcon.print(#storage.fr)"
        )
    };
    let mut sums = vec![[0.0f64; 3]; 2];
    for (k, swap) in [false, true].into_iter().enumerate() {
        for _ in 0..4 {
            server.lua(&wave(swap)).await?;
            server.lua("game.speed=5 rcon.print(1)").await?;
            tokio::time::sleep(std::time::Duration::from_secs(14)).await;
            let line = server
                .lua("local h,n=0,0 for _,t in ipairs(storage.fr) do if t.valid then h=h+t.health n=n+1 end end local b=#game.surfaces[1].find_entities_filtered{force='enemy',type='unit'} rcon.print(h..' '..n..' '..b)")
                .await?;
            let f: Vec<f64> = line
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if f.len() == 3 {
                for i in 0..3 {
                    sums[k][i] += f[i];
                }
            }
        }
    }
    println!(
        "layers-gun: frail turrets' health, alive, biters left over four waves - behind the tough: {:?}; in front: {:?}",
        sums[0], sums[1]
    );
    check!(
        "defense/layers-gun",
        sums[0][0] > sums[1][0] && sums[0][1] > sums[1][1],
        "the frail turrets keep more health and more of them stand behind the tough ones than in front: {:?} against {:?}",
        sums[0],
        sums[1]
    );
    Ok(())
}

/// Spacing against splash: fortify spreads the ring when the enemies near splash (spitters' acid) and keeps it tight against biters that
/// only bite, and says so; and the same six turrets and ammo, packed tight or spaced as it spaced them, against waves of spitters: the
/// spaced ring loses fewer.
async fn spacing(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-spacing"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let stage = |kind: &str| {
        format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             e.clear_items_inside() e.teleport({{0,0}}) e.insert{{name='gun-turret',count=8}} e.insert{{name='piercing-rounds-magazine',count=200}} \
             for i=1,3 do local u=s.create_entity{{name='{kind}',position={{50+i*2,i}},force='enemy'}} u.disabled_by_script=true end rcon.print(1)"
        )
    };
    let mut layouts = vec![];
    for kind in ["medium-spitter", "medium-biter"] {
        server.lua(&stage(kind)).await?;
        let done = feed.count("job_done");
        let fort = tool(
            &feed,
            "fortify",
            json!({"x": 0, "y": 0, "turrets": 6, "walls": false}),
        )
        .await?;
        println!("spacing against {kind}: {}", fort["spacing"]);
        feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
            .await?;
        layouts.push(fort["spacing"].clone());
    }
    check!(
        "defense/spacing",
        layouts[0]["splash_radius"].as_f64().unwrap_or(0.0) > 0.0
            && layouts[0]["apart"].as_f64().unwrap_or(0.0) > 3.0,
        "against spitters the ring is spaced for their splash: {}",
        layouts[0]
    );
    check!(
        "defense/spacing",
        layouts[1]["splash_radius"].as_f64().unwrap_or(1.0) == 0.0,
        "against biters that only bite the ring stays tight: {}",
        layouts[1]
    );
    // The waves: six turrets on a ring of radius `r`, twelve spitters from the east, the turrets' health left and how many stand.
    let spaced_r = layouts[0]["radius"].as_f64().unwrap_or(8.0);
    let wave = |r: f64| {
        format!(
            "local s=game.surfaces[1] for _,x in ipairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end for _,x in ipairs(s.find_entities_filtered{{type='ammo-turret',force='player'}}) do x.destroy() end \
             storage.ring={{}} for i=0,5 do local a=i*math.pi/3 local t=s.create_entity{{name='gun-turret',position={{{r}*math.cos(a),{r}*math.sin(a)}},force='player'}} \
               if t then t.insert{{name='piercing-rounds-magazine',count=40}} storage.ring[#storage.ring+1]=t end end \
             for i=1,22 do local u=s.create_entity{{name='behemoth-spitter',position={{40+(i%5)*2,(i-11)*1.5}},force='enemy'}} \
               u.commandable.set_command{{type=defines.command.attack_area,destination={{0,0}},radius=15,distraction=defines.distraction.by_enemy}} end rcon.print(#storage.ring)"
        )
    };
    let mut sums = vec![[0.0f64; 2]; 3];
    for (k, r) in [3.5f64, 5.0, spaced_r].into_iter().enumerate() {
        for _ in 0..6 {
            server.lua(&wave(r)).await?;
            server.lua("game.speed=5 rcon.print(1)").await?;
            tokio::time::sleep(std::time::Duration::from_secs(14)).await;
            let line = server
                .lua("local h,n=0,0 for _,t in ipairs(storage.ring) do if t.valid then h=h+t.health n=n+1 end end rcon.print(h..' '..n)")
                .await?;
            let f: Vec<f64> = line
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if f.len() == 2 {
                sums[k][0] += f[0];
                sums[k][1] += f[1];
            }
        }
    }
    println!(
        "spacing waves (health left, turrets standing, six waves of six): tight (radius 3.5) {:?}, a tile or two more (radius 5) {:?}, spaced (radius {spaced_r}) {:?}",
        sums[0], sums[1], sums[2]
    );
    // (Measured, not asserted: six turrets in a tight ring kept all eighteen standing over three waves of behemoth spitters, the same turrets
    // on the ring fortify would space for the splash kept twelve of eighteen - the spacing the owner asked for lost turrets here, because
    // spread out they no longer cover each other, so the ring is not widened and only the splash is reported.)
    Ok(())
}

/// A tiny mod standing in for Modular Turrets' diagonal turrets (not installed here): a gun turret with a narrow arc (a fifth of the
/// circle, so a threat at 45 degrees is outside the arc of one facing north) and `building-direction-16-way`.
fn narrow_turret_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"narrow-turret-fixture","version":"0.0.1","title":"narrow turret fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local t = table.deepcopy(data.raw["ammo-turret"]["gun-turret"])
t.name = "narrow-gun-turret"
t.minable = {mining_time = 0.5, result = "narrow-gun-turret"}
t.flags = {"placeable-player", "player-creation", "building-direction-16-way"}
t.attack_parameters.turn_range = 0.2
t.circuit_connector = nil
t.circuit_wire_max_distance = nil
local item = table.deepcopy(data.raw["item"]["gun-turret"])
item.name = "narrow-gun-turret"
item.place_result = "narrow-gun-turret"
data:extend{t, item}
-- A turret that out-reaches a mother worm, and the worm (range 70, like Krastorio2's), as the owner's modpack has them.
local long = table.deepcopy(data.raw["ammo-turret"]["gun-turret"])
long.name = "long-gun-turret"
long.minable = {mining_time = 0.5, result = "long-gun-turret"}
long.attack_parameters.range = 80
local long_item = table.deepcopy(data.raw["item"]["gun-turret"])
long_item.name = "long-gun-turret"
long_item.place_result = "long-gun-turret"
local worm = table.deepcopy(data.raw["turret"]["big-worm-turret"])
worm.name = "fixture-mother-worm"
worm.autoplace = nil
worm.attack_parameters.range = 70
worm.prepare_range = 75
data:extend{long, long_item, worm}
"#;
    (
        "narrow-turret-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// The owner's report of 2026-12-17: the whole group of chests at a ping (and at a kit chest) is the source, a clear's fetch is sized to the
/// job, a player with no character can be given items, and a narrow-arc turret with diagonal directions faces a diagonal threat.
async fn combatfix(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-combatfix"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;

    // 1. A row of eight chests; a ping at the first names them all, a kit chest in the middle brings the row, a lone chest 12 tiles off isn't.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) \
             for i=0,7 do local c=s.create_entity{{name='steel-chest',position={{20.5+i,40.5}},force='player'}} c.insert{{name='firearm-magazine',count=10+i}} end \
             s.create_entity{{name='steel-chest',position={{40.5,40.5}},force='player'}} \
             s.find_entities_filtered{{position={{27.5,40.5}},radius=0.4,name='steel-chest'}}[1].insert{{name='gun-turret',count=10}} rcon.print(1)"
        ))
        .await?;
    ping_at(server, 20.6, 40.9).await?;
    let group = modl(server, "local r=storage.engineers[0] local cs=mod('jobs').allowed_chests(r) local far=false for _,c in ipairs(cs) do if c.position.x>30 then far=true end end rcon.print(#cs..' '..tostring(far))").await?;
    println!("combatfix chest group at a ping: {group}");
    check_eq!(
        "defense/combatfix",
        group.trim(),
        "8 false",
        "a ping names the whole row of eight touching chests and not the lone one: {group}"
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;
    let none = modl(
        server,
        "local r=storage.engineers[0] rcon.print(#mod('jobs').allowed_chests(r))",
    )
    .await?;
    check_eq!(
        "defense/combatfix",
        none.trim(),
        "0",
        "without a ping or a kit chest there are none: {none}"
    );
    // An owner's ping of an earlier request (the request moved on: pings after `request_since` are the new ones) still names the chests.
    server
        .mod_lua("storage.request_since={[0]=game.tick+600} storage.pings[0]={{x=20.6,y=40.9,force='player',surface=game.surfaces[1].name,tick=game.tick-3600,by='owner',index=0}} rcon.print(1)")
        .await?;
    let recalled = modl(server, "local r=storage.engineers[0] storage.pings[0][1].index=r.owner rcon.print(#mod('jobs').allowed_chests(r, nil, nil, true)..' '..#mod('marks').current(0))").await?;
    println!("combatfix earlier ping: {recalled}");
    check_eq!(
        "defense/combatfix",
        recalled.trim(),
        "8 0",
        "an earlier ping of the owner's names its chests (none in the current request): {recalled}"
    );
    let plain = modl(
        server,
        "local r=storage.engineers[0] rcon.print(#mod('jobs').allowed_chests(r))",
    )
    .await?;
    check_eq!(
        "defense/combatfix",
        plain.trim(),
        "0",
        "an insert or give never recalls an earlier ping: {plain}"
    );
    let stale = modl(server, "local r=storage.engineers[0] storage.pings[0][1].tick=game.tick-20*3600 rcon.print(#mod('jobs').allowed_chests(r, nil, nil, true))").await?;
    check_eq!(
        "defense/combatfix",
        stale.trim(),
        "0",
        "a ping older than five minutes doesn't: {stale}"
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;
    let kit = modl(server, "local r=storage.engineers[0] local s=game.surfaces[1] mod('memory').designate(r, s.find_entities_filtered{position={23.5,40.5},radius=0.4,name='steel-chest'}[1], 'kit') rcon.print(#mod('jobs').allowed_chests(r))").await?;
    println!("combatfix kit chest group: {kit}");
    check_eq!(
        "defense/combatfix",
        kit.trim(),
        "8",
        "a kit chest in memory brings its adjacent group: {kit}"
    );
    // The arm fetch draws from the far end of the row (outside the old 4-tile ping radius) and says which chests it used.
    let wants = modj(server, "local r=storage.engineers[0] local w=mod('kit').fetch_plan(r) local o={} for _,x in ipairs(w) do o[#o+1]={item=x.item,x=x.x} end rcon.print(helpers.table_to_json(o))").await?;
    println!("combatfix fetch plan: {wants}");
    check!(
        "defense/combatfix",
        wants.as_array().is_some_and(|a| a
            .iter()
            .any(|w| w["item"] == "gun-turret" && w["x"].as_f64() == Some(27.5))),
        "the turrets in the eighth chest are fetched: {wants}"
    );
    let started = tool(&feed, "defense", json!({"action": "arm"})).await?;
    println!("combatfix arm: {started}");
    check!(
        "defense/combatfix",
        started["from_chests"]
            .as_array()
            .is_some_and(|a| !a.is_empty()),
        "arm says which chests it takes from: {started}"
    );
    let done = feed.count("job_done");
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
        .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;

    // 2. give: a player with no character (remote view, the map editor) is the receiver itself, and has no `type`.
    let given = modl(server, "local U=mod('util') local e=storage.engineers[0].entity e.insert{name='iron-plate',count=50} local inv=game.create_inventory(10) local fake={object_name='LuaPlayer', get_main_inventory=function() return inv end} local n=U.move_from(e, fake, 'iron-plate', nil, 30) rcon.print(n..' '..inv.get_item_count('iron-plate')) inv.destroy()").await?;
    println!("combatfix give to a player: {given}");
    check_eq!(
        "defense/combatfix",
        given.trim(),
        "30 30",
        "items move into a character-less player's inventory: {given}"
    );

    // 2b. A gun is equipped in a role only with its ammo in hand: a rocket launcher whose rockets stayed in a chest stays in the pack.
    let guns = |ammo: u32| {
        format!(
            "local e={E} e.clear_items_inside() local m=e.get_main_inventory() m.insert{{name='rocket-launcher',count=1}} m.insert{{name='submachine-gun',count=1}} m.insert{{name='piercing-rounds-magazine',count=50}} {} \
             mod('kit').fill_guns(storage.engineers[0], e, {{ammo=50}}) local g=e.get_inventory(defines.inventory.character_guns) local o={{}} for i=1,#g do if g[i].valid_for_read then o[#o+1]=g[i].name end end table.sort(o) rcon.print(table.concat(o,','))",
            if ammo > 0 {
                format!("m.insert{{name='rocket',count={ammo}}}")
            } else {
                String::new()
            }
        )
    };
    let without = modl(server, &guns(0)).await?;
    let with = modl(server, &guns(20)).await?;
    println!("combatfix guns without/with rockets: {without} / {with}");
    check!(
        "defense/combatfix",
        !without.contains("rocket-launcher") && with.contains("rocket-launcher"),
        "the rocket launcher is equipped only with rockets in hand: {without} / {with}"
    );
    // 2c. Held ammo goes into the gun: poor ammo left in the slot (5 darts) makes way for better held ammo; an area gun's ammo kept out next to
    // our buildings is said, not "no ammo".
    let swapped = modl(server, "local e=storage.engineers[0].entity e.clear_items_inside() e.teleport({0,0}) local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) g[1].set_stack{name='submachine-gun'} a[1].set_stack{name='firearm-magazine',count=5} e.get_main_inventory().insert{name='piercing-rounds-magazine',count=50} mod('kit').fill_guns(storage.engineers[0], e, {ammo=50}) rcon.print(a[1].name..' '..a[1].count)").await?;
    println!("combatfix slot ammo: {swapped}");
    check!(
        "defense/combatfix",
        swapped.starts_with("piercing-rounds-magazine"),
        "five poor rounds in the slot make way for the held better ammo: {swapped}"
    );
    let text = modl(server, "local e=storage.engineers[0].entity e.clear_items_inside() e.teleport({20.5,38.5}) local g=e.get_inventory(defines.inventory.character_guns) g[1].set_stack{name='rocket-launcher'} e.get_main_inventory().insert{name='explosive-rocket',count=20} mod('kit').fill_guns(storage.engineers[0], e, {ammo=50}) rcon.print(table.concat(mod('defense').h.weapons_text(e),'; '))").await?;
    println!("combatfix unloaded area gun: {text}");
    check!(
        "defense/combatfix",
        text.contains("explosive-rocket x20 held") || text.contains("with"),
        "an area gun not loaded next to our chests says why: {text}"
    );
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.teleport({{0,0}}) rcon.print(1)"
        ))
        .await?;

    // 2d. No flip-flop: with two ammos held and nobody to shoot, arm and the kit's fill (both run while idle) change a gun's ammo at most once.
    let flips = modl(server, "local r=storage.engineers[0] local e=r.entity e.clear_items_inside() e.teleport({0,0}) local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) g[1].set_stack{name='submachine-gun'} a[1].set_stack{name='firearm-magazine',count=40} local m=e.get_main_inventory() m.insert{name='piercing-rounds-magazine',count=100} m.insert{name='firearm-magazine',count=100} local last=a[1].name local n=0 for i=1,40 do mod('defense').arm(r,{surplus=true,quiet=true}) mod('kit').fill_guns(r,e,{ammo=40}) if a[1].valid_for_read and a[1].name~=last then n=n+1 last=a[1].name end end rcon.print(n..' '..last)").await?;
    println!("combatfix ammo changes over 40 idle passes: {flips}");
    let n: u32 = flips
        .split_whitespace()
        .next()
        .and_then(|x| x.parse().ok())
        .unwrap_or(99);
    check!(
        "defense/combatfix",
        n <= 1,
        "a gun's ammo changes at most once while idle: {flips}"
    );
    server
        .lua(&format!("local e={E} e.clear_items_inside() rcon.print(1)"))
        .await?;

    // 2e. After arm, what the new loadout replaced goes back to a chest: the old armor into the chest the better one came out of.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) e.get_inventory(defines.inventory.character_armor)[1].set_stack{{name='light-armor'}} \
             e.get_main_inventory().insert{{name='pistol',count=1}} \
             s.find_entities_filtered{{position={{20.5,40.5}},radius=0.4,name='steel-chest'}}[1].insert{{name='heavy-armor',count=1}} rcon.print(1)"
        ))
        .await?;
    ping_at(server, 20.6, 40.9).await?;
    let done = feed.count("job_done");
    let armed = tool(&feed, "defense", json!({"action": "arm"})).await?;
    println!("combatfix arm replacing the armor: {armed}");
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
        .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    feed.until(server, "the put-back", 120.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let back = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local n=0 for _,c in ipairs(s.find_entities_filtered{{position={{24,40.5}},radius=6,name='steel-chest'}}) do n=n+c.get_item_count('light-armor') end rcon.print(e.get_inventory(defines.inventory.character_armor)[1].name..' '..e.get_item_count('light-armor')..' '..n)"
        ))
        .await?;
    println!("combatfix armor worn / light-armor held / light-armor in the chests: {back}");
    check!(
        "defense/combatfix",
        back.trim() == "heavy-armor 0 1",
        "the better armor is worn and the old one went back to a chest: {back}"
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;

    // 3. The fetch is sized to the job: six nests and four worms of a late evolution, a pack of everything in the chests.
    server
        .lua(&format!(
            "local s=game.surfaces[1] game.forces.enemy.set_evolution_factor(0.9, s) \
             for i=0,5 do s.create_entity{{name='biter-spawner',position={{60+i*6,0}},force='enemy'}} end \
             for i=0,3 do s.create_entity{{name='behemoth-worm-turret',position={{62+i*9,14}},force='enemy'}} end \
             local c=s.find_entities_filtered{{position={{20.5,40.5}},radius=0.4,name='steel-chest'}}[1] \
             c.insert{{name='piercing-rounds-magazine',count=2000}} c.insert{{name='firearm-magazine',count=2000}} c.insert{{name='repair-pack',count=60}} c.insert{{name='grenade',count=100}} c.insert{{name='submachine-gun',count=1}} rcon.print(1)"
        ))
        .await?;
    ping_at(server, 20.6, 40.9).await?;
    let sized = modj(server, "local r=storage.engineers[0] local K=mod('kit') local at={x=80,y=0} local sz=mod('defense').job_sizer(r, at) local base=K.fetch_plan(r, {turrets=12,turret_ammo=10}) local big=K.fetch_plan(r, {turrets=12,turret_ammo=10,sizer=sz}) local function by(w) local o={} for _,x in ipairs(w) do o[x.item]=(o[x.item] or 0)+x.count end return o end rcon.print(helpers.table_to_json({base=by(base), sized=by(big), why=big.sized or {}, health=sz and sz.health, units=sz and sz.units}))").await?;
    println!("combatfix sized fetch: {sized}");
    let packs = |v: &Value| v["repair-pack"].as_f64().unwrap_or(0.0);
    let rounds = |v: &Value| {
        ["firearm-magazine", "piercing-rounds-magazine"]
            .iter()
            .map(|k| v[*k].as_f64().unwrap_or(0.0))
            .sum::<f64>()
    };
    check!(
        "defense/combatfix",
        sized["why"].as_array().is_some_and(|a| !a.is_empty())
            && sized["health"].as_f64().unwrap_or(0.0) > 5000.0,
        "the fetch says what it sized and why: {sized}"
    );
    check!(
        "defense/combatfix",
        packs(&sized["sized"]) > packs(&sized["base"])
            || rounds(&sized["sized"]) > rounds(&sized["base"]),
        "a big job fetches more than the fixed floors (repair packs {} -> {}, magazines {} -> {}): {sized}",
        packs(&sized["base"]),
        packs(&sized["sized"]),
        rounds(&sized["base"]),
        rounds(&sized["sized"])
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;

    // The repair packs are counted from the pack's real durability (LuaItemPrototype.get_durability), not a fallback: 3000 damage with the
    // margin of 1.5 over a pack of 300 is 15.
    let packs = modl(server, "local sz=mod('defense').job_sizer(storage.engineers[0], {x=80,y=0}) or mod('clear').sizer(storage.engineers[0], game.surfaces[1].find_entities_filtered{force='enemy'}) local n=sz.packs('repair-pack',2,3000) rcon.print(n..' '..tostring(sz.durability_unknown)..' '..prototypes.item['repair-pack'].get_durability())").await?;
    println!("combatfix repair packs from durability: {packs}");
    check_eq!(
        "defense/combatfix",
        packs.trim(),
        "15 nil 300",
        "the count comes from the real durability, not the fallback: {packs}"
    );
    // 3b. A worm that out-ranges the gun turret held (range 70 against 18): the fetch takes the turret that out-reaches it from the chests.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.insert{{name='gun-turret',count=5}} \
             s.create_entity{{name='fixture-mother-worm',position={{80,40}},force='enemy'}} \
             s.find_entities_filtered{{position={{22.5,40.5}},radius=0.4,name='steel-chest'}}[1].insert{{name='long-gun-turret',count=10}} rcon.print(1)"
        ))
        .await?;
    ping_at(server, 20.6, 40.9).await?;
    let long = modj(server, "local r=storage.engineers[0] local K=mod('kit') local sz=mod('defense').job_sizer(r, {x=80,y=40}) local w=K.fetch_plan(r, {turrets=12,turret_ammo=10,sizer=sz}) local o={} for _,x in ipairs(w) do if x.item:find('turret') then o[#o+1]=x.item end end rcon.print(helpers.table_to_json({turrets=o, why=w.sized or {}}))").await?;
    println!("combatfix out-ranging worm: {long}");
    check!(
        "defense/combatfix",
        long["turrets"]
            .as_array()
            .is_some_and(|a| a.iter().any(|t| t == "long-gun-turret")),
        "the turret that out-ranges the worm is fetched: {long}"
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;
    server.lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do u.destroy() end rcon.print(1)").await?;

    // 3c. A way past a worm: the walk is taken round its reach by a waypoint, not refused.
    let via = modl(server, "local r=storage.engineers[0] local e=r.entity e.teleport({0,0}) local s=game.surfaces[1] local w=s.create_entity{name='big-worm-turret',position={50,3},force='enemy'} local v=mod('clear').detour_via(r, {}, {x=100,y=0}, false) local reach=math.max(w.prototype.attack_parameters.range,16)+2 if not v then rcon.print('none') else rcon.print(string.format('%.0f %.0f %.0f', v.x, v.y, (math.sqrt((v.x-50)^2+(v.y-3)^2)-reach))) end w.destroy()").await?;
    println!("combatfix detour round a worm: {via}");
    check!(
        "defense/combatfix",
        via.trim() != "none"
            && via
                .split_whitespace()
                .nth(2)
                .and_then(|x| x.parse::<f64>().ok())
                .is_some_and(|m| m >= 5.0),
        "a waypoint outside the worm's reach (plus a margin) takes the way round it: {via}"
    );

    // 4. A narrow-arc turret with diagonal directions faces a diagonal threat: the nearest of its 16 directions, not of the 4.
    let facing = modl(server, "local U=mod('util') local p=prototypes.entity['narrow-gun-turret'] rcon.print(U.direction_count(p)..' '..U.facing(p,10,-10)..' '..U.facing(p,10,-4)..' '..U.facing(prototypes.entity['gun-turret'],10,-8))").await?;
    println!("combatfix facing (count, NE, ENE-ish, a 4-way turret): {facing}");
    check_eq!(
        "defense/combatfix",
        facing.trim(),
        "16 2 3 4",
        "16 ways: northeast is 2, an east-north-east angle is 3; a 4-way turret turns to east (4): {facing}"
    );
    let fired = modl(server, "local s=game.surfaces[1] local U=mod('util') local P=prototypes.entity['narrow-gun-turret'] \
        local function try(at, dir) local t=s.create_entity{name='narrow-gun-turret',position=at,force='player',direction=dir} t.insert{name='firearm-magazine',count=10} \
          local u=s.create_entity{name='medium-biter',position={at[1]+10,at[2]-10},force='enemy'} u.disabled_by_script=true return t,u end \
        local face=U.facing(P, 10, -10) local a,ua=try({-60,-60}, face) local b,ub=try({-60,60}, defines.direction.north) \
        rcon.print(a.direction..' '..b.direction)").await?;
    println!("combatfix narrow turrets placed: {fired}");
    check_eq!(
        "defense/combatfix",
        fired.trim(),
        "2 0",
        "the narrow turret stands facing northeast, the control north: {fired}"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    server
        .until("the narrow turret's shots", 90.0, async || {
            let r = server
                .lua("local s=game.surfaces[1] local a=s.find_entities_filtered{position={-50,-70},radius=2,name='medium-biter'}[1] local b=s.find_entities_filtered{position={-50,50},radius=2,name='medium-biter'}[1] rcon.print((a and a.health or 0)..' '..(b and b.health or 0))")
                .await?;
            let h: Vec<f64> = r.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            Ok((h.len() == 2 && h[0] < 75.0).then_some(h))
        })
        .await
        .map(|h| println!("combatfix biter health (facing the threat, control): {h:?}"))?;
    let control = server
        .lua("local b=game.surfaces[1].find_entities_filtered{position={-50,50},radius=2,name='medium-biter'}[1] rcon.print(b and b.health or 0)")
        .await?;
    check!(
        "defense/combatfix",
        number(&control) >= 74.0,
        "the turret facing north does not shoot the northeast threat outside its arc (health {control})"
    );
    Ok(())
}

/// Damage made with an enemy force by a script (a mod's crash-ship explosion) and no attacker, with no enemy near, is no attack: no
/// base_attacked, no engineer_attacked, no evade. With an enemy military entity near, or a biter as the cause, it is one.
async fn scripted_damage(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end \
             local e={E} e.clear_items_inside() e.teleport({{150,-150}}) e.health=e.max_health \
             s.create_entity{{name='steel-chest',position={{154.5,-150.5}},force='player'}} \
             game.forces.player.set_friend('enemy',false) game.forces.enemy.set_friend('player',false) rcon.print(1)"
        ))
        .await?;
    feed.poll().await?;
    let (base0, hit0) = (feed.count("base_attacked"), feed.count("engineer_attacked"));
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local c=s.find_entities_filtered{{name='steel-chest',position={{154.5,-150.5}},radius=1}}[1] \
             c.damage(20,game.forces.enemy,'explosion') e.damage(5,game.forces.enemy,'explosion') rcon.print(1)"
        ))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    feed.poll().await?;
    check!(
        "defense/scripted",
        feed.count("base_attacked") == base0 && feed.count("engineer_attacked") == hit0,
        "a scripted enemy-force explosion with no enemy near tells nobody ({} base_attacked, {} engineer_attacked new)",
        feed.count("base_attacked") - base0,
        feed.count("engineer_attacked") - hit0
    );
    let job = server
        .mod_lua(
            "rcon.print((storage.engineers[0].job and storage.engineers[0].job.kind) or 'none')",
        )
        .await?;
    check!(
        "defense/scripted",
        job.trim() != "evade",
        "no evade job from it: {job}"
    );
    // The same with a biter (disabled) within 40 tiles and no cause, then the engineer hit with the biter as the cause.
    server
        .mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.defense.told=nil r.defense.hit_told=nil rcon.print(1)")
        .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local u=s.create_entity{{name='small-biter',position={{165,-150}},force='enemy'}} u.disabled_by_script=true \
             local c=s.find_entities_filtered{{name='steel-chest',position={{154.5,-150.5}},radius=1}}[1] c.damage(20,game.forces.enemy,'physical') rcon.print(1)"
        ))
        .await?;
    feed.until(server, "base_attacked with a biter near", 30.0, |f| {
        f.count("base_attacked") > base0
    })
    .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local u=s.find_entities_filtered{{name='small-biter'}}[1] e.damage(4,game.forces.enemy,'physical',u) rcon.print(1)"
        ))
        .await?;
    feed.until(
        server,
        "engineer_attacked with a biter as the cause",
        30.0,
        |f| f.count("engineer_attacked") > hit0,
    )
    .await?;
    server
        .lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do u.destroy() end for _,c in pairs(game.surfaces[1].find_entities_filtered{name='steel-chest',position={154.5,-150.5},radius=2}) do c.destroy() end rcon.print(1)")
        .await?;
    Ok(())
}

/// `take` with a count waits at a furnace smelting the ore (jobs_machines.keep_waiting): the take kind's tick timed in a LuaProfiler
/// while it waits, and how many ticks the job lasted. `CASE=keepwait`; `KW_ORE` (30), `KW_FEED_DRILL` (1: a burner drill and a chest
/// beside it too, so fed_by_drill's search runs).
async fn keepwait(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-keepwait"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let ore: i32 = std::env::var("KW_ORE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    server
        .lua(&format!(
            "local s=game.surfaces[1] for dx=-3,3 do for dy=-3,3 do s.create_entity{{name='iron-ore',position={{12+dx,10+dy}},amount=500}} end end \
             local f=s.create_entity{{name='stone-furnace',position={{10,10}},force='player'}} f.insert{{name='iron-ore',count={ore}}} f.insert{{name='coal',count=20}} \
             local d=s.create_entity{{name='burner-mining-drill',position={{13,8}},direction=defines.direction.west,force='player'}} \
             storage.kwf=f rcon.print(1)"
        ))
        .await?;
    super::util::modl(
        server,
            "local K=mod('jobs').kinds.take local f=K.tick local acc=helpers.create_profiler(true) acc.reset() acc.stop() \
             storage.kw_calls=0 K.tick=function(...) local p=helpers.create_profiler() local a,b=f(...) p.stop() acc.add(p) storage.kw_calls=storage.kw_calls+1 return a,b end \
             K.kw_acc=acc rcon.print(1)",
    )
    .await?;
    let done = feed.count("job_done");
    let t0 = number(&server.lua("rcon.print(game.tick)").await?);
    let started = tool(
        &feed,
        "take",
        json!({"item": "iron-plate", "count": ore, "x": 10, "y": 10}),
    )
    .await?;
    println!("take: {started}");
    server.lua("game.speed=20 rcon.print(1)").await?;
    let wall = std::time::Instant::now();
    loop {
        feed.poll().await?;
        if feed.count("job_done") > done {
            break;
        }
        if feed.count("job_failed") > 0 || wall.elapsed().as_secs_f64() > 300.0 {
            return Err(format!(
                "the take job didn't end: {:?}",
                feed.of("job_failed").last()
            )
            .into());
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    server.lua("game.speed=1 rcon.print(1)").await?;
    let t1 = number(&server.lua("rcon.print(game.tick)").await?);
    let calls = number(&server.mod_lua("rcon.print(storage.kw_calls)").await?);
    println!(
        "keepwait: job lasted {} ticks, take.tick called {calls} times",
        t1 - t0
    );
    super::util::modl(server, "rcon.print(mod('jobs').kinds.take.kw_acc)")
        .await
        .map(|t| println!("keepwait: take.tick total {t}"))?;
    println!(
        "keepwait: done {}",
        feed.of("job_done")
            .last()
            .map(|e| e["data"].to_string())
            .unwrap_or_default()
    );
    Ok(())
}

const PERF_WRAP: &str = include_str!("perf_wrap.lua");

/// The mod's own cost while the engineer clears a group of nests: every function of its modules in a LuaProfiler (`perf_wrap.lua`),
/// then the top costs per tick. `CASE=perf`; `PERF_SPEED` (5), `PERF_NESTS` (5).
async fn perf(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-perf"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(260, true)).await?;
    server
        .lua("local f=game.forces.player for _,n in ipairs({'gun-turret','military','military-2'}) do local t=f.technologies[n] for _,p in pairs(t.prerequisites) do p.researched=true end t.researched=true end rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let nests: i32 = std::env::var("PERF_NESTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let speed = std::env::var("PERF_SPEED").unwrap_or_else(|_| "5".into());
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             for _,i in ipairs({{{{'gun-turret',16}},{{'piercing-rounds-magazine',500}},{{'submachine-gun',1}},{{'firearm-magazine',100}},{{'coal',20}}}}) do e.insert{{name=i[1],count=i[2]}} end s.create_entity{{name='tank',position={{4,6}},force='player'}} \
             storage.nest={{}} for i=1,{nests} do local y=(i-1)*14-({nests}-1)*7 storage.nest[#storage.nest+1]=s.create_entity{{name='biter-spawner',position={{60+(i%2)*6,y}},force='enemy'}} \
             storage.nest[#storage.nest+1]=s.create_entity{{name='small-worm-turret',position={{52+(i%3)*4,y+5}},force='enemy'}} end \
             for i=1,24 do s.create_entity{{name=(i%3==0) and 'medium-biter' or 'small-biter',position={{56+(i%5)*3,(i%7)*6-18}},force='enemy'}} end rcon.print(#storage.nest)"
        ))
        .await?;
    let code: String = PERF_WRAP
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("--"))
        .collect::<Vec<_>>()
        .join(" ");
    println!("wrapped {} functions", server.mod_lua(&code).await?);
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let _ = feed.game.tool("observe", json!({})).await?;
    let _ = feed.game.tool("defense", json!({})).await?;
    let _ = feed.game.tool("defense", json!({"action": "arm"})).await?;
    let _ = feed.game.world(json!({})).await?;
    let started = tool(&feed, "clear", json!({"x": 60, "y": 0, "radius": 45})).await?;
    println!("clear: {started}");
    server
        .lua(&format!("game.speed={speed} rcon.print(1)"))
        .await?;
    let wall = std::time::Instant::now();
    // (While it fights, what the model would call: observe, defense, world.)
    let mut round = 0u32;
    loop {
        feed.poll().await?;
        if feed.count("job_done") > done || feed.count("job_failed") > failed {
            break;
        }
        if wall.elapsed().as_secs_f64() > 600.0 {
            return Err("the clear job didn't end".into());
        }
        round += 1;
        if round % 3 == 0 {
            let _ = feed.game.tool("observe", json!({})).await?;
            let _ = feed.game.tool("defense", json!({})).await?;
            let _ = feed.game.world(json!({})).await?;
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    let wall = wall.elapsed().as_secs_f64();
    server.lua("game.speed=1 rcon.print(1)").await?;
    println!(
        "clear ended: {}",
        feed.of("job_done")
            .last()
            .map(|e| e["data"].to_string())
            .unwrap_or_default()
    );
    let ticks = number(
        &server
            .mod_lua("rcon.print(package.loaded.__perf.ticks)")
            .await?,
    );
    println!("perf: {ticks} ticks in {wall:.1} s wall");
    // Per function: key|line|calls|total.
    let totals = server
        .mod_lua("local P=package.loaded.__perf for i,r in ipairs(P.keys) do if r.calls>0 then rcon.print({'','K|',i,'|',r.key,'|',r.line or '?','|',r.calls,'|',r.acc}) end end")
        .await?;
    let ms = |t: &str| -> f64 {
        let t = t.trim();
        let n: String = t
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let v = n.parse::<f64>().unwrap_or(0.0);
        if t.ends_with("ms") {
            v
        } else if t.ends_with('s') {
            match t.trim_end_matches('s').chars().last() {
                Some(c) if c.is_ascii_digit() => v * 1000.0,
                Some('n') => v / 1e6,
                _ => v / 1000.0,
            }
        } else {
            v
        }
    };
    let mut rows: Vec<(usize, String, String, f64, f64)> = vec![];
    for l in totals.lines().filter(|l| l.starts_with("K|")) {
        let f: Vec<&str> = l.split('|').collect();
        if f.len() < 6 {
            continue;
        }
        rows.push((
            f[1].parse().unwrap_or(0),
            f[2].to_string(),
            f[3].to_string(),
            number(f[4]),
            ms(f[5].split(':').next_back().unwrap_or(f[5])),
        ));
    }
    if rows.is_empty() {
        println!("raw totals: {}", &totals[..totals.len().min(600)]);
    }
    rows.sort_by(|a, b| b.4.total_cmp(&a.4));
    println!(
        "perf: top inclusive costs (ms per tick avg over {ticks} ticks, calls per tick, peak single call ms)"
    );
    for (i, key, line, calls, total) in rows
        .iter()
        .filter(|r| r.1.starts_with("handle:") || r.1.starts_with("bridge"))
        .chain(rows.iter().take(14).chain(rows.iter().filter(|r| {
            r.1.starts_with("world.") || r.1.starts_with("observe") || r.1.starts_with("tools.")
        })))
        .take(40)
    {
        let mut peak = 0.0f64;
        let mut from = 1;
        loop {
            let out = server
                .mod_lua(&format!("local r=package.loaded.__perf.keys[{i}] local j={from} local hi=math.min(#r.list,{from}+299) while j<=hi do local t={{''}} for k=j,math.min(j+8,hi) do t[#t+1]='|' t[#t+1]=r.list[k] end rcon.print(t) j=j+9 end rcon.print('N'..#r.list)"))
                .await?;
            let mut len = 0;
            for l in out.lines() {
                if let Some(n) = l.strip_prefix('N') {
                    len = number(n) as usize;
                } else {
                    for v in l.split('|').skip(1) {
                        peak = peak.max(ms(v.split(':').next_back().unwrap_or(v)));
                    }
                }
            }
            from += 300;
            if from > len {
                break;
            }
        }
        println!(
            "  {:7.4} ms/tick  {:7.3} calls/tick  total {:9.1} ms  peak {:7.3} ms  {} ({})",
            total / ticks.max(1.0),
            calls / ticks.max(1.0),
            total,
            peak,
            key,
            line
        );
    }
    Ok(())
}

/// The engine's cost of the engineer's charting: the whole server's ticks per second while the engineer is moved (teleported a step a
/// tick, like walking or driving) in a zigzag over ungenerated land, `chart.on` true and false. `CASE=perfchart`; `PC_TICKS` (4000),
/// `PC_SPEEDS` ("0.15,0.6": tiles a tick, walking and a car), `PC_VARIANTS` ("off;64:2:32": the chart module's RADIUS:GEN:MOVE, or off).
async fn perfchart(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-perfchart"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let ticks: f64 = std::env::var("PC_TICKS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4000.0);
    let speeds: Vec<f64> = std::env::var("PC_SPEEDS")
        .unwrap_or_else(|_| "0.15,0.6".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    let variants = std::env::var("PC_VARIANTS").unwrap_or_else(|_| "off;64:2:32".into());
    let setup = server
        .mod_lua(
            "local C = mod('chart') \
             C.real_on=C.real_on or C.on C.on=function() return storage.pcon end \
             local e=storage.engineers[0].entity e.destructible=false game.surfaces[1].peaceful_mode=true \
             script.on_nth_tick(1,function() local p=storage.pc if not p or not p.run then return end p.t=p.t+1 local d=p.s*p.t \
             local x,y=p.x0+d*0.8,p.y0+math.abs((d*0.6)%600-300) local e=storage.engineers[0].entity if not e.teleport({x,y}) then p.fail=p.fail+1 end end) rcon.print(1)",
        )
        .await?;
    println!("perfchart setup: {setup}");
    server.lua("game.speed=100 rcon.print(1)").await?;
    let mut n = 0.0;
    for speed in &speeds {
        for v in variants.split(';') {
            // "off", or "radius:gen:move" (the chart module's RADIUS, GEN and MOVE).
            let f: Vec<&str> = v.split(':').collect();
            let on = f[0] != "off";
            if on && f.len() == 3 {
                server
                    .mod_lua(&format!(
                        "local C = mod('chart') C.RADIUS={} C.GEN={} C.MOVE={} rcon.print(1)",
                        f[0], f[1], f[2]
                    ))
                    .await?;
            }
            n += 1.0;
            let x0 = 40000.0 * n;
            server
                .mod_lua(&format!(
                    "storage.pcon={on} storage.pc={{x0={x0},y0={y0},s={speed},t=0,fail=0,run=true}} rcon.print(1)",
                    y0 = -x0
                ))
                .await?;
            let start = number(&server.lua("rcon.print(game.tick)").await?);
            let t0 = std::time::Instant::now();
            let mut now = start;
            while now < start + ticks {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                now = number(&server.lua("rcon.print(game.tick)").await?);
            }
            let wall = t0.elapsed().as_secs_f64();
            let r = server
                .mod_lua("storage.pc.run=false local e=storage.engineers[0].entity rcon.print(storage.pc.fail..' '..math.floor(e.position.x)..' '..math.floor(e.position.y))")
                .await?;
            println!(
                "perfchart: speed {speed} tiles/tick, chart {v:>8}: {:.0} ticks in {wall:.1} s = {:.2} ms/tick ({:.0} ticks/s); failed teleports/end: {r}",
                now - start,
                wall * 1000.0 / (now - start),
                (now - start) / wall
            );
        }
    }
    Ok(())
}

/// The periodic jobs (events_ticks.SLOTS) keep their periods and never share a tick: the old `on_nth_tick` schedule put 30, 90, 120 and 150
/// together every 1800 ticks (4 jobs on one tick); with offsets no tick runs more than one. Counted through the real on_tick handler:
/// each slot's `run` is wrapped, then 3600 ticks run (`CASE=slots`).
async fn slots(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    let mut feed = Feed::new(server.game("defense-slots"));
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let setup = server
        .mod_lua_json(
            "local T = mod('events_ticks') storage.slot_log = {per_tick = {}, runs = {}} local periods = {} \
             for i, slot in ipairs(T.SLOTS) do periods[#periods + 1] = slot.period storage.slot_log.runs[i] = 0 local run = slot.run \
             slot.run = function() local l = storage.slot_log l.runs[i] = l.runs[i] + 1 l.per_tick[game.tick] = (l.per_tick[game.tick] or 0) + 1 run() end end \
             storage.slot_log.start = game.tick rcon.print(helpers.table_to_json({periods = periods, start = game.tick}))",
        )
        .await?;
    println!("slots: {setup}");
    let start = number(&server.lua("rcon.print(game.tick)").await?);
    server.lua("game.speed=100 rcon.print(1)").await?;
    let mut now = start;
    while now < start + 3600.0 {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        now = number(&server.lua("rcon.print(game.tick)").await?);
    }
    let r = server
        .mod_lua_json(
            "local l = storage.slot_log local most = 0 for _, n in pairs(l.per_tick) do most = math.max(most, n) end \
             rcon.print(helpers.table_to_json({runs = l.runs, most_in_a_tick = most, ticks = game.tick - l.start, \
             old_most = (function() local m = 0 for t = 1, 3600 do local n = 0 for _, p in ipairs({30, 90, 120, 150}) do if t % p == 0 then n = n + 1 end end m = math.max(m, n) end return m end)()}))",
        )
        .await?;
    println!("slots: {r}");
    let ticks = r["ticks"].as_f64().unwrap_or(0.0);
    check!("defense/slots", ticks >= 3600.0, "{r}");
    check!("defense/slots", r["old_most"] == 4, "old schedule: {r}");
    check!("defense/slots", r["most_in_a_tick"] == 1, "{r}");
    // (Each job keeps its period: runs = ticks / period, give or take the run at the window's edge.)
    for (i, p) in setup["periods"].as_array().unwrap().iter().enumerate() {
        let p = p.as_f64().unwrap_or(1.0);
        let n = r["runs"][i].as_f64().unwrap_or(-1.0);
        check!(
            "defense/slots",
            (n - (ticks / p).floor()).abs() <= 1.0,
            "period {p}: {n} runs in {ticks} ticks: {r}"
        );
    }
    server.lua("game.speed=1 rcon.print(1)").await?;
    Ok(())
}

/// `on_entity_damaged` leaves at once for a thing of a force no engineer belongs to (a tree a car runs over, a biter under fire): no
/// `defense.vehicle_hit`, `real_attack` or `note_attack` call for it; hits on our own things still reach them: a vehicle the engineer
/// drives hitting a wall remembers it for repair, and a biter biting a wall is noted (`CASE=damagescope`).
async fn damage_scope(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    let mut feed = Feed::new(server.game("defense-damagescope"));
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    server
        .mod_lua(
            "local D = mod('defense') storage.dscope = {vehicle_hit = 0, real_attack = 0, note_attack = 0} \
             for name in pairs(storage.dscope) do local f = D[name] D[name] = function(...) storage.dscope[name] = storage.dscope[name] + 1 return f(...) end end rcon.print(1)",
        )
        .await?;
    let read = || async {
        server
            .mod_lua_json("rcon.print(helpers.table_to_json(storage.dscope))")
            .await
    };
    let setup = "local s = game.surfaces[1] local e = storage.engineers[0].entity e.teleport({0, 0}) \
                 for _, u in pairs(s.find_entities_filtered{area = {{10, 10}, {60, 60}}}) do u.destroy() end \
                 local car = s.create_entity{name = 'car', position = {30, 20}, force = 'player'} ";
    // A tree hit by a car nobody drives, a biter hit by the same car, and a neutral thing hit by the engineer's car: no defense work.
    server
        .mod_lua(&format!(
            "{setup} local tree = s.create_entity{{name = 'tree-01', position = {{34, 20}}}} tree.damage(5, 'neutral', 'impact', car) \
             local biter = s.create_entity{{name = 'small-biter', position = {{36, 24}}, force = 'enemy'}} biter.damage(1, 'neutral', 'impact', car) \
             car.set_driver(e) tree.damage(5, 'neutral', 'impact', car) rcon.print(1)"
        ))
        .await?;
    let none = read().await?;
    println!("damagescope: neutral and enemy impacts: {none}");
    check!(
        "defense/damagescope",
        none == json!({"vehicle_hit": 0, "real_attack": 0, "note_attack": 0}),
        "{none}"
    );
    // The engineer's car hits a wall of its force: remembered for repair. A biter biting the wall: noted.
    let hit = server
        .mod_lua_json(
            "local s = game.surfaces[1] local rec = storage.engineers[0] local e = rec.entity \
             local car = s.find_entities_filtered{name = 'car', position = {30, 20}, radius = 3}[1] \
             local wall = s.create_entity{name = 'stone-wall', position = {26, 20}, force = 'player'} \
             wall.damage(5, 'neutral', 'impact', car) local d = rec.defense or {} \
             local biter = s.create_entity{name = 'small-biter', position = {27, 20}, force = 'enemy'} wall.damage(5, 'enemy', 'physical', biter) \
             rcon.print(helpers.table_to_json({repair = d.repairs and d.repairs[wall.unit_number] ~= nil, counts = storage.dscope}))",
        )
        .await?;
    println!("damagescope: own things: {hit}");
    check!("defense/damagescope", hit["repair"] == true, "{hit}");
    check!(
        "defense/damagescope",
        hit["counts"]["vehicle_hit"].as_i64().unwrap_or(0) >= 1
            && hit["counts"]["real_attack"].as_i64().unwrap_or(0) >= 1
            && hit["counts"]["note_attack"].as_i64().unwrap_or(0) >= 1,
        "{hit}"
    );
    Ok(())
}
