//! Part one: up to the hub, and what works aboard.
use super::*;
use crate::suites::util::modl;

pub(super) async fn part_one(server: &Server, save: &std::path::Path) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let made = server.lua(&setup()).await?;
    check_eq!(T, made.trim(), "ok", "the platform and its hub stand");
    silo_ready(server).await?;
    server
        .game("travel")
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;
    // (The kit is off until the set-up is read: with ten magazines and iron plates a free engineer's kit makes ten more, as it
    // should, and the plates are then not the hundred given.)
    modl(server, "local r=storage.engineers[0] r.defense=r.defense or {} r.defense.kit_on=false local e=r.entity while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000} end r.crafts=nil rcon.print(1)").await?;
    // Armor with a grid, a gun, ammo in its slot and a pack with something in it.
    server
        .lua(concat!(
            "local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.clear_items_inside() ",
            "local a=e.get_inventory(defines.inventory.character_armor)[1] a.set_stack{name='power-armor'} a.grid.put{name='solar-panel-equipment'} ",
            "e.get_inventory(defines.inventory.character_guns).insert{name='pistol'} e.get_inventory(defines.inventory.character_ammo).insert{name='firearm-magazine',count=10} ",
            "e.insert{name='iron-plate',count=100} e.insert{name='coal',count=40} rcon.print(1)",
        ))
        .await?;
    let before = state(server).await?;
    check!(
        T,
        before["armor"] == json!("power-armor")
            && before["grid"] == json!(1)
            && before["plates"] == json!(100),
        "set up: {before}"
    );
    modl(
        server,
        "storage.engineers[0].defense.kit_on=nil rcon.print(1)",
    )
    .await?;

    // Its build-order state belongs to the planet: a home here (the surface it leaves keeps it, the platform starts with none).
    m(server, &format!("{REC}.auto = {{home = {{x = 11, y = 22}}, fails = {{}}, skip = {{}}, skipped = {{}}}} rcon.print('{{}}')")).await?;
    // Nothing remembered: it asks, listing the ships; it never picks one itself.
    let ask = refused(
        server,
        "travel",
        json!({"to": "nauvis"}),
        "I'm already on nauvis",
    )
    .await?;
    let _ = ask;
    let ask = refused(
        server,
        "travel",
        json!({"to": "vulcanus"}),
        "Which ship do I travel on",
    )
    .await?;
    check!(T, ask.contains("Probe Ship"), "it lists the ships: {ask}");
    let ships = tool_ok(server, "memory", json!({"action": "ship"})).await?;
    check!(
        T,
        ships["remembered"].is_null() && ships["ships"][0]["name"] == json!("Probe Ship"),
        "no ship remembered, the list says where: {ships}"
    );
    refused(
        server,
        "memory",
        json!({"action": "ship", "name": "Nonesuch"}),
        "No ship called",
    )
    .await?;
    let kept = tool_ok(
        server,
        "memory",
        json!({"action": "ship", "name": "the probe ship"}),
    )
    .await?;
    check!(
        T,
        kept["remembered"] == json!("ship Probe Ship"),
        "remembered: {kept}"
    );
    let listing = tool_ok(server, "memory", json!({"action": "list"})).await?;
    check_eq!(
        T,
        listing["ship"].clone(),
        json!("Probe Ship"),
        "and it is in the memory list"
    );

    // With no spidertron at all, `drive all` still says why none is sent.
    refused(
        server,
        "drive",
        json!({"all": true, "vehicle": "tank", "x": 5, "y": 5}),
        "None can be sent. only spidertrons can be sent together",
    )
    .await?;

    // A ship that can't move is said from the ground, before the pack is looked at, with `fly` too.
    for args in [
        json!({"to": "vulcanus"}),
        json!({"to": "vulcanus", "fly": true}),
    ] {
        refused(server, "travel", args, "can't move: it has no thrusters").await?;
    }

    // A pack with something in it and no chest: refused, nothing dropped or destroyed.
    let e = refused(
        server,
        "travel",
        json!({"to": "Probe Ship"}),
        "nowhere to leave it",
    )
    .await?;
    check!(
        T,
        e.contains("iron-plate"),
        "it says what would stay over: {e}"
    );
    let still = state(server).await?;
    check!(
        T,
        still["plates"] == json!(100) && still["ammo_empty"] == json!(false),
        "nothing was dropped or lost: {still}"
    );
    check_eq!(
        T,
        server.lua("local n=0 for _,x in pairs(game.surfaces[1].find_entities_filtered{type='item-entity'}) do n=n+1 end rcon.print(n)").await?.trim(),
        "0",
        "and nothing lies on the ground"
    );

    // A chest with room: the pack goes into it (and the first answer says what it can't carry).
    server.lua("local c=game.surfaces[1].create_entity{name='steel-chest',position={8.5,8.5},force='player'} rcon.print(c.valid)").await?;
    tool_ok(
        server,
        "memory",
        json!({"action": "chest", "x": 8.5, "y": 8.5, "role": "storage"}),
    )
    .await?;
    let before_ends = count_ends(server).await?;
    let started = tool_ok(server, "travel", json!({"to": "Probe Ship"})).await?;
    println!("travel started: {started}");
    check!(
        T,
        started["warnings"]
            .as_array()
            .is_some_and(|w| w.iter().any(|x| x
                .as_str()
                .is_some_and(|t| t.contains("no ammo, food or tools")))),
        "it says it arrives with no ammo, food or tools: {started}"
    );
    // While it works: the pack is emptied into the chest first.
    server
        .until("the pack to be in the chest", 120.0, async || {
            let n = server.lua("local c=game.surfaces[1].find_entities_filtered{name='steel-chest'}[1] rcon.print(c.get_item_count('iron-plate'))").await?;
            Ok((n.trim() == "100").then_some(()))
        })
        .await?;
    let ends = job_ends(server, "the trip up to end", before_ends).await?;
    check_eq!(
        T,
        ends["failed"].as_array().map(Vec::len),
        Some(0),
        "the trip up didn't fail: {ends}"
    );
    let done = ends["done"]
        .as_array()
        .and_then(|d| d.last())
        .cloned()
        .unwrap_or_default();
    println!("trip up: {done}");
    check!(
        T,
        done["result"]["aboard"] == json!("Probe Ship")
            && done["result"]["inside"] == json!("the hub"),
        "it is aboard, in the hub: {done}"
    );
    check!(
        T,
        done["result"]["left_in_chests"]
            .as_str()
            .is_some_and(|t| t.contains("storage chest")),
        "one line says what it left where: {done}"
    );
    let up = state(server).await?;
    println!("aboard: {up}");
    check!(
        T,
        up["surface"]
            .as_str()
            .is_some_and(|s| s.starts_with("platform"))
            && up["hub"] == json!(true)
            && up["stage"] == json!("aboard")
            && up["x"].as_f64() == Some(0.0)
            && up["y"].as_f64() == Some(0.0),
        "inside the hub, at its middle: {up}"
    );
    check!(
        T,
        up["main_empty"] == json!(true)
            && up["ammo_empty"] == json!(true)
            && up["armor"] == json!("power-armor")
            && up["grid"] == json!(1)
            && up["guns"] == json!(1),
        "armor, grid and the gun came; the pack and the ammo slots are empty: {up}"
    );
    let chest = server.lua("local c=game.surfaces[1].find_entities_filtered{name='steel-chest'}[1] rcon.print(c.get_item_count('iron-plate')..' '..c.get_item_count('coal')..' '..c.get_item_count('firearm-magazine'))").await?;
    check_eq!(
        T,
        chest.trim(),
        "100 40 10",
        "everything else is in the chest"
    );

    // Aboard: the ground tools say where it is; what asks and remembers works; the world profile and people near work on a platform.
    let e = refused(
        server,
        "walk_to",
        json!({"x": 5, "y": 5}),
        "aboard Probe Ship in the hub",
    )
    .await?;
    let _ = e;
    refused(server, "follow_me", json!({}), "in the hub").await?;
    let seen = tool_ok(server, "observe", json!({"radius": 20})).await?;
    check!(
        T,
        seen["engineer"]["surface"]
            .as_str()
            .is_some_and(|s| s.starts_with("platform")),
        "observe works aboard: {}",
        seen["engineer"]["surface"]
    );
    let aboard = seen.to_string();
    check!(
        T,
        !aboard.contains("water-like tile"),
        "the empty space round the platform is no fluid: {aboard}"
    );
    // A stop only an interrupt would send the ship to counts: it is heading there, or will.
    let heads = modl(server, "local p for _,x in pairs(game.forces.player.platforms) do if x.name=='Probe Ship' then p=x end end local sch=p.get_schedule() sch.add_interrupt{name='probe', conditions={}, targets={{station='vulcanus'}}, inside_interrupt=false} local heads=mod('crew.ship').heads_for(p,'vulcanus') sch.remove_interrupt(1) rcon.print(tostring(heads))").await?;
    check_eq!(T, heads.trim(), "true", "an interrupt's stop counts");
    let text = m(
        server,
        &format!("rcon.print(helpers.table_to_json({{t = mod('memory').text({REC})}}))"),
    )
    .await?;
    println!("memory text aboard: {text}");
    check!(
        T,
        text["t"]
            .as_str()
            .is_some_and(|t| t.contains("ship: Probe Ship")
                && t.contains("On another planet or platform")
                && t.contains("storage chest")
                && t.contains("on nauvis")),
        "the memory index puts what is on nauvis apart and names the ship: {text}"
    );
    let homes = m(server, &format!("local r = {REC} rcon.print(helpers.table_to_json({{here = r.auto and r.auto.home, kept = r.auto_by_surface and r.auto_by_surface.nauvis and r.auto_by_surface.nauvis.home}}))")).await?;
    check!(
        T,
        homes["here"].is_null() && homes["kept"]["x"] == json!(11),
        "nauvis' home is kept apart, the platform has none of its own yet: {homes}"
    );
    let aboard_paused = m(server, &format!("rcon.print(helpers.table_to_json({{a = mod('where').aboard({REC}), s = {REC}.auto == nil or next({REC}.auto) == nil or true}}))")).await?;
    check_eq!(
        T,
        aboard_paused["a"].clone(),
        json!(true),
        "autopilot and the queue see it as away from the ground"
    );
    server.keep_save(save).await?;
    Ok(())
}
