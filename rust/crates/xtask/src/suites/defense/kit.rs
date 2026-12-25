use super::*;

pub(super) async fn set_kit(server: &Server, on: bool) -> R<()> {
    server
        .mod_lua(&format!("local r=storage.engineers[0] r.defense=r.defense or {{}} r.defense.kit_on={on} r.defense.kit_next=0 rcon.print(1)"))
        .await?;
    Ok(())
}

/// Where the kit is built from: far from every building the other cases made.
pub(super) const KIT_AT: &str = "{150,-150}";

/// The standing kit: three weapon roles in the gun slots with ammo, a personal roboport fitted, repair packs, robots, healing, grenades,
/// turrets and ammo for them, raw materials from a chest; and the spare-materials rule.
pub(super) async fn kit(server: &Server, feed: &mut Feed) -> R<()> {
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
             rcon.print(helpers.table_to_json({{grid=names,cell=(e.logistic_cell~=nil)}}))"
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

    // Spare materials only. One set of repair-pack materials: nothing is crafted; a goal saving plates: only an empty gun's five magazines; plenty: crafted.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name=\"light-armor\"}} \
             while e.get_craftable_count('repair-pack')<1 do e.insert{{name='iron-plate',count=1}} e.insert{{name='copper-plate',count=1}} end \
             storage.plates_before=e.get_item_count('iron-plate')..'/'..e.get_item_count('copper-plate') rcon.print(storage.plates_before..' craftable='..e.get_craftable_count('repair-pack'))"
        ))
        .await?;
    wait_ticks(server, 7500).await?;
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
    server.mod_lua("local r=storage.engineers[0] r.auto=r.auto or {} r.auto.saving_plates={till=game.tick+1000000} r.entity.insert{name='submachine-gun',count=1} r.entity.insert{name='firearm-magazine',count=5} rcon.print(1)").await?;
    wait_ticks(server, 7500).await?;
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
    // The gun's own five magazines come before what is saved, and no more than those.
    server
        .lua(&format!(
            "local e={E} e.remove_item{{name='firearm-magazine',count=100}} rcon.print(1)"
        ))
        .await?;
    wait_ticks(server, 2400).await?;
    let first = server
        .lua(&format!("local e={E} rcon.print(e.get_item_count('firearm-magazine')..' magazines of '..(storage.plates_before-e.get_item_count('iron-plate'))..' plates')"))
        .await?;
    check_eq!(
        "defense/kit-surplus",
        first.trim(),
        "5 magazines of 20 plates",
        "an empty gun gets its five of the saved plates"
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
    // A pass is not repeated while nothing it reads has changed, and is once something has (all in one call: no upkeep between).
    let idle = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local d=r.defense local K=mod('defense').kit \
             if storage.kit_chest.valid then r.built[storage.kit_chest.unit_number]=nil storage.kit_chest.destroy() end \
             r.job=nil r.crafts=nil while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000} end e.clear_items_inside() d.swapped=nil d.kit_run=nil d.kit_idle=nil d.busy_at=game.tick \
             local function pass() d.kit_next=0 K.tick(r,e) end local out={} \
             pass() for _=1,20 do if d.kit_run then d.kit_run.tick=0 K.step_all() end end out[1]=tostring(d.kit_idle~=nil) \
             pass() out[2]=tostring(d.kit_run==nil and d.kit_idle~=nil) \
             e.insert{name='iron-plate',count=1} pass() out[3]=tostring(d.kit_run~=nil) d.kit_run=nil \
             rcon.print(table.concat(out,' '))",
        )
        .await?;
    check_eq!(
        "defense/kit-idle",
        idle.trim(),
        "true true true",
        "a pass with nothing to do is remembered, skipped while unchanged and run again on a change"
    );
    set_kit(server, false).await?;
    Ok(())
}

/// Healing from what the game says heals, not a name: the item is read from its capsule action, used when health is low.
pub(super) async fn heal(server: &Server, _feed: &mut Feed) -> R<()> {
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

/// The kit is crafted from spare materials, not only rearranged: with only raw materials it makes turrets, magazines, repair packs.
pub(super) async fn crafted(server: &Server, feed: &mut Feed) -> R<()> {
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
    wait_ticks(server, 12000).await?;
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
    check!(
        "defense/crafted",
        !guns.is_empty()
            && guns.iter().collect::<std::collections::BTreeSet<_>>().len() == guns.len(),
        "it has guns, and none is made twice: {guns:?}"
    );
    set_kit(server, false).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}
