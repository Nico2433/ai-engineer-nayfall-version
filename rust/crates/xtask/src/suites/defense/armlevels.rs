use super::*;

/// Every chest and enemy gone, the engineer at the middle with nothing, no job, no memory, the kit off.
async fn reset(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    modl(server, "local r=storage.engineers[0] r.job=nil r.crafts=nil r.memory=nil r.pack_left=nil r.defense={kit_on=false} storage.pings={} \
         local e=r.entity while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000} end rcon.print(1)")
        .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] for _,c in ipairs(s.find_entities_filtered{{type={{'container','unit','unit-spawner','turret','item-entity','corpse','character-corpse'}}}}) do c.destroy() end \
             local e={E} e.clear_items_inside() e.teleport({{0,0}}) game.speed=1 rcon.print(1)"
        ))
        .await?;
    feed.poll().await?;
    feed.events.clear();
    Ok(())
}

/// A steel chest the engineer built at `x`,`y` holding `items` (a Lua list of {name, count}), as `storage[key]`.
async fn chest(server: &Server, key: &str, x: f64, y: f64, items: &str) -> R<()> {
    server
        .lua(&format!(
            "local c=game.surfaces[1].create_entity{{name='steel-chest',position={{{x},{y}}},force='player'}} \
             for _,i in ipairs({items}) do c.insert{{name=i[1],count=i[2]}} end storage.{key}=c rcon.print(1)"
        ))
        .await?;
    modl(server, &format!(
        "local c=game.surfaces[1].find_entities_filtered{{name='steel-chest',position={{{x},{y}}}}}[1] local r=storage.engineers[0] r.built=r.built or {{}} r.built[c.unit_number]=c rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// The chest at `x`,`y` is the engineer's `role` chest.
async fn role(server: &Server, x: f64, y: f64, role: &str) -> R<()> {
    modl(server, &format!(
        "mod('memory').designate(storage.engineers[0], game.surfaces[1].find_entities_filtered{{name='steel-chest',position={{{x},{y}}}}}[1], '{role}') rcon.print(1)"
    ))
    .await?;
    Ok(())
}

async fn give(server: &Server, items: &str) -> R<()> {
    server
        .lua(&format!(
            "local e={E} for _,i in ipairs({items}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)"
        ))
        .await?;
    Ok(())
}

/// Until the engineer has no job left (one that waited behind it included), its events read.
async fn idle(server: &Server, feed: &mut Feed, what: &str) -> R<()> {
    server.lua("game.speed=5 rcon.print(1)").await?;
    let _ = server
        .until(what, 90.0, async || {
            let busy = modl(
                server,
                "rcon.print(tostring(storage.engineers[0].job~=nil))",
            )
            .await?;
            Ok((busy.trim() == "false").then_some(()))
        })
        .await;
    server.lua("game.speed=1 rcon.print(1)").await?;
    feed.poll().await?;
    Ok(())
}

fn ends(feed: &Feed) -> String {
    feed.events
        .iter()
        .filter(|e| e["kind"] == "job_done" || e["kind"] == "job_failed")
        .map(|e| format!("{} {}", e["kind"], e["data"]))
        .collect::<Vec<_>>()
        .join(" | ")
}

async fn held(server: &Server, item: &str) -> R<f64> {
    num(server, &format!("rcon.print({E}.get_item_count('{item}'))")).await
}

/// The chest `supply` planned is emptied, or left with less, while it walks there.
async fn short(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    for (left, clear) in [(0, false), (50, false), (0, true), (50, true)] {
        let case = format!("armshort left={left} clear={clear}");
        reset(server, feed).await?;
        give(server, "{{'submachine-gun',1},{'heavy-armor',1}}").await?;
        chest(server, "lv", 40.5, 0.5, "{{'firearm-magazine',200}}").await?;
        let started = if clear {
            server
                .lua("assert(game.surfaces[1].create_entity{name='biter-spawner',position={0,90},force='enemy'}) rcon.print(1)")
                .await?;
            tool(feed, "clear", json!({"x": 0, "y": 90})).await?
        } else {
            tool(feed, "defense", json!({"action": "arm"})).await?
        };
        println!("{case}: {started}");
        let walking = server
            .until("half-way to the chest", 30.0, async || {
                let x = num(server, &format!("rcon.print({E}.position.x)")).await?;
                Ok((x > 15.0).then_some(()))
            })
            .await;
        if walking.is_err() {
            bad.push(format!("{case}: never walked to the chest: {started}"));
            continue;
        }
        server
            .lua(&format!(
                "local i=storage.lv.get_inventory(defines.inventory.chest) i.clear() if {left}>0 then i.insert{{name='firearm-magazine',count={left}}} end rcon.print(1)"
            ))
            .await?;
        idle(server, feed, &case).await?;
        let said = ends(feed);
        let worn = modl(server, "local a=storage.engineers[0].entity.get_inventory(defines.inventory.character_armor)[1] rcon.print(a.valid_for_read and a.name or 'none')").await?;
        println!("{case}: worn {} / {said}", worn.trim());
        if worn.trim() != "heavy-armor" {
            bad.push(format!("{case}: no armor on ({})", worn.trim()));
        }
        if said.contains("arming failed") || said.contains("Step ") {
            bad.push(format!("{case}: the arming failed"));
        }
        // (With nothing to shoot with, the clear says so itself, of the fight. A clear plans by its own sizing: any count.)
        let lack = if clear {
            " firearm-magazine short".to_string()
        } else {
            format!("{} firearm-magazine short", 200 - left)
        };
        if !(clear && left == 0) && !said.contains(&lack) {
            bad.push(format!("{case}: doesn't say what it lacks ({lack})"));
        }
    }
    Ok(())
}

/// Four guns wanted and three slots: with them in a kit chest, a second arming finds no gun to fetch.
async fn slots(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    // (The bulk gun up close, a launcher for groups, a heavy long one, and one that reaches farther than the first.)
    chest(server, "lv", 6.5, 0.5, "{{'submachine-gun',1},{'rocket-launcher',1},{'railgun',1},{'combat-shotgun',1},\
        {'uranium-rounds-magazine',200},{'explosive-rocket',200},{'railgun-ammo',60},{'piercing-shotgun-shell',200}}").await?;
    role(server, 6.5, 0.5, "kit").await?;
    let first = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("armslots first: {first}");
    idle(server, feed, "armslots first").await?;
    let again = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("armslots again: {again}");
    idle(server, feed, "armslots again").await?;
    let fetching = again["fetching"].to_string();
    for gun in [
        "submachine-gun x",
        "railgun x",
        "rocket-launcher x",
        "combat-shotgun x",
    ] {
        if fetching.contains(gun) {
            bad.push(format!("armslots: fetches a gun again: {fetching}"));
        }
    }
    Ok(())
}

/// After a fight the building items come back: what it was told to take and its standing stock stay with it.
async fn keep(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    chest(server, "lv", 6.5, 0.5, "{}").await?;
    chest(server, "lvb", -6.5, 0.5, "{{'transport-belt',20}}").await?;
    chest(server, "lvt", 0.5, 6.5, "{{'gun-turret',30}}").await?;
    role(server, 6.5, 0.5, "kit").await?;
    role(server, -6.5, 0.5, "build").await?;
    give(server, "{{'repair-pack',5}}").await?;
    feed.game
        .tool(
            "take",
            json!({"item": "gun-turret", "count": 30, "x": 0.5, "y": 6.5}),
        )
        .await?;
    idle(server, feed, "armkeep take").await?;
    modl(server, "local r=storage.engineers[0] r.defense.swapped={items={['transport-belt']=20},from={{item='transport-belt',count=20,x=-6.5,y=0.5}},tick=game.tick-4000} \
         r.defense.kit_on=true r.defense.kit_next=0 rcon.print(1)")
    .await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    let back = server
        .until("armkeep: the belts back", 60.0, async || {
            Ok((held(server, "transport-belt").await? == 20.0).then_some(()))
        })
        .await;
    set_kit(server, false).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let state = modj(server, &format!(
        "local e={E} local k=game.surfaces[1].find_entities_filtered{{name='steel-chest',position={{6.5,0.5}}}}[1] \
         rcon.print(helpers.table_to_json({{turrets=e.get_item_count('gun-turret'),packs=e.get_item_count('repair-pack'),chest_turrets=k.get_item_count('gun-turret'),chest_packs=k.get_item_count('repair-pack')}}))"
    ))
    .await?;
    println!("armkeep: {state} / belts back: {}", back.is_ok());
    if back.is_err() || state["chest_turrets"] != json!(0) || state["chest_packs"] != json!(0) {
        bad.push(format!("armkeep: put away what it keeps: {state}"));
    }
    Ok(())
}

/// Stopped before it put anything in the build chest: nothing is owed, nothing taken out of that chest later.
async fn cut(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    chest(
        server,
        "lv",
        40.5,
        0.5,
        "{{'submachine-gun',1},{'firearm-magazine',200}}",
    )
    .await?;
    chest(server, "lvb", -40.5, 0.5, "{{'transport-belt',50}}").await?;
    role(server, 40.5, 0.5, "kit").await?;
    role(server, -40.5, 0.5, "build").await?;
    give(server, "{{'transport-belt',20}}").await?;
    let started = tool(feed, "defense", json!({"action": "arm"})).await?;
    feed.game.tool("stop", json!({})).await?;
    println!("armcut: {started}");
    modl(server, "local d=storage.engineers[0].defense if d.swapped then d.swapped.tick=game.tick-4000 end d.kit_on=true d.kit_next=0 rcon.print(1)").await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    wait_ticks(server, 600).await?;
    set_kit(server, false).await?;
    idle(server, feed, "armcut").await?;
    let chest = num(server, "rcon.print(game.surfaces[1].find_entities_filtered{name='steel-chest',position={-40.5,0.5}}[1].get_item_count('transport-belt'))").await?;
    let belts = held(server, "transport-belt").await?;
    println!("armcut: held {belts}, chest {chest}");
    if chest != 50.0 || belts != 20.0 {
        bad.push(format!(
            "armcut: took belts it never put in (held {belts}, chest {chest})"
        ));
    }
    Ok(())
}

/// A pack with no room for the pieces in the worn armor's grid: they don't leave it inside an armor in the pack.
async fn off(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    server
        .lua(&format!(
            "local e={E} e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             local g=e.get_inventory(defines.inventory.character_armor)[1].grid for _=1,3 do assert(g.put{{name='energy-shield-equipment'}}) end \
             local main=e.get_main_inventory() main.insert{{name='power-armor'}} \
             while main.count_empty_stacks()>1 do main.insert{{name='stone',count=50}} end rcon.print(1)"
        ))
        .await?;
    let done = tool(feed, "defense", json!({"action": "arm"})).await?;
    idle(server, feed, "armoff").await?;
    println!("armoff: {done}");
    let state = modj(server, &format!(
        "local e={E} local worn=e.get_inventory(defines.inventory.character_armor)[1] local packed=0 local main=e.get_main_inventory() \
         for i=1,#main do local st=main[i] if st.valid_for_read and st.is_armor and st.grid then packed=packed+#st.grid.equipment end end \
         rcon.print(helpers.table_to_json({{worn=worn.name,in_worn=#worn.grid.equipment,packed=packed}}))"
    ))
    .await?;
    println!("armoff: {state}");
    if state["packed"] != json!(0) {
        bad.push(format!(
            "armoff: equipment left inside an armor in the pack: {state}"
        ));
    }
    Ok(())
}

/// Arming's faults (`.local/clean-030/arm-levels.md`, section 7), one small case each on one world.
pub(super) async fn levels(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-levels"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.surfaces[1].peaceful_mode=true rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let mut bad = Vec::new();
    if wanted("armshort") {
        short(server, &mut feed, &mut bad).await?;
    }
    if wanted("armslots") {
        slots(server, &mut feed, &mut bad).await?;
    }
    if wanted("armkeep") {
        keep(server, &mut feed, &mut bad).await?;
    }
    if wanted("armcut") {
        cut(server, &mut feed, &mut bad).await?;
    }
    if wanted("armoff") {
        off(server, &mut feed, &mut bad).await?;
    }
    check!("defense/armlevels", bad.is_empty(), "{}", bad.join("\n"));
    Ok(())
}
