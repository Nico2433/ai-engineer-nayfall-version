//! The engineer travelling by rocket as a player does (Space Age; docs/research/space-travel.md), on a flat Nauvis with a powered rocket silo and a
//! space platform above it. Part one: nothing remembered asks which ship; a full pack with no chest is refused and nothing is lost; with a
//! chest it empties the pack (only the armor, its grid and the guns stay), rides up to the hub and stays in it; tools that need the
//! ground say where it is; the memory text and observe work aboard. The world is saved there. Part two (loaded): still in the hub;
//! busy hatches wait; an enemy at the spawn is said first; down to the spawn with nothing but what it wears; up again and down to a cargo
//! landing pad; a platform deleted with it aboard is a death said as it is.
use super::util::modj;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const T: &str = "travel";
const REC: &str = "storage.engineers[mod('util').first_engineer(0)]";

pub async fn run() -> R<()> {
    with_session("travel", async |s: &Session| {
        let save = root().join(".local").join("travel-save.zip");
        std::fs::create_dir_all(save.parent().expect("a parent")).map_err(|e| e.to_string())?;
        let _remove = RemoveOnDrop(save.clone());
        let mut first = StartOptions::port(ports::TRAVEL);
        first.space_age = true;
        s.server(first, async |server: &Server| part_one(server, &save).await)
            .await?;
        let mut again = StartOptions::port(ports::TRAVEL_2);
        again.space_age = true;
        again.save = Some(save.clone());
        s.server(again, async |server: &Server| part_two(server).await)
            .await?;
        super::travel_lignumis::run(s).await?;
        println!("Travel test passed.");
        Ok(())
    })
    .await
}

struct RemoveOnDrop(std::path::PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The mod's Lua with `mod` in scope, as JSON.
async fn m(server: &Server, code: &str) -> R<Value> {
    modj(server, code).await
}

async fn tool(server: &Server, name: &str, args: Value) -> R<(bool, Value, String)> {
    let r = server.game("travel").tool(name, args).await?;
    Ok((r.ok, r.result, r.error))
}

async fn tool_ok(server: &Server, name: &str, args: Value) -> R<Value> {
    let (ok, result, error) = tool(server, name, args.clone()).await?;
    check!(T, ok, "{name} {args} failed: {error}");
    Ok(result)
}

async fn refused(server: &Server, name: &str, args: Value, why: &str) -> R<String> {
    let (ok, _, error) = tool(server, name, args.clone()).await?;
    check!(
        T,
        !ok && error.contains(why),
        "{name} {args} fails with '{why}': {error}"
    );
    Ok(error)
}

/// How many `kind` events the engineer has been sent.
async fn events(server: &Server, kind: &str) -> R<Vec<Value>> {
    let v = m(
        server,
        &format!("local o = {{}} for _, e in ipairs(storage.events) do if e.kind == '{kind}' then o[#o + 1] = e.data or {{}} end end rcon.print(helpers.table_to_json({{list = o}}))"),
    )
    .await?;
    Ok(v["list"].as_array().cloned().unwrap_or_default())
}

/// A job's ends since `before` (`count_ends` earlier): the new `job_done` and `job_failed` events.
async fn job_ends(server: &Server, what: &str, before: (usize, usize)) -> R<Value> {
    server
        .until(what, 400.0, async || {
            let (d, f) = count_ends(server).await?;
            Ok((d + f > before.0 + before.1).then_some(()))
        })
        .await?;
    let done = events(server, "job_done").await?;
    let failed = events(server, "job_failed").await?;
    Ok(json!({"done": done[before.0..].to_vec(), "failed": failed[before.1..].to_vec()}))
}

async fn count_ends(server: &Server) -> R<(usize, usize)> {
    Ok((
        events(server, "job_done").await?.len(),
        events(server, "job_failed").await?.len(),
    ))
}

async fn state(server: &Server) -> R<Value> {
    m(
        server,
        &format!(
            "local r = {REC} local e = r.entity local armor = e.get_inventory(defines.inventory.character_armor)[1] \
             rcon.print(helpers.table_to_json({{valid = e.valid, surface = e.surface.name, hub = e.hub ~= nil, pod = e.cargo_pod ~= nil, x = e.position.x, y = e.position.y, \
             stage = r.travel and r.travel.stage, plates = e.get_item_count('iron-plate'), main_empty = e.get_main_inventory().is_empty(), \
             ammo_empty = e.get_inventory(defines.inventory.character_ammo).is_empty(), armor = armor.valid_for_read and armor.name or '', \
             grid = armor.valid_for_read and armor.grid and #armor.grid.equipment or 0, guns = e.get_inventory(defines.inventory.character_guns).get_item_count(), \
             job = r.job and r.job.describe, kit_given = r.kit_given}}))"
        ),
    )
    .await
}

fn setup() -> String {
    concat!(
        "local s=game.surfaces[1] s.peaceful_mode=true local f=game.forces.player f.research_all_technologies() game.speed=5 ",
        "for _,e in pairs(s.find_entities_filtered{area={{-80,-80},{80,80}}}) do e.destroy() end ",
        "local t={} for x=-80,80 do for y=-80,80 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
        "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end ",
        "local eei=s.create_entity{name='electric-energy-interface',position={20,5},force=f} eei.power_production=100000000/60 eei.electric_buffer_size=1000000000 ",
        "s.create_entity{name='substation',position={20,0},force=f} s.create_entity{name='substation',position={24,-10},force=f} ",
        "s.create_entity{name='rocket-silo',position={32,0},force=f} ",
        "local p=f.create_space_platform{name='Probe Ship', planet='nauvis', starter_pack='space-platform-starter-pack'} p.apply_starter_pack() ",
        "rcon.print(p.hub and p.hub.valid and 'ok' or 'no hub')",
    )
    .to_string()
}

/// A rocket ready in the silo (its parts set, then the game builds the rocket).
const READY_SILO: &str = "local silo=game.surfaces[1].find_entities_filtered{type='rocket-silo'}[1] silo.rocket_parts=silo.prototype.rocket_parts_required rcon.print(1)";

async fn silo_ready(server: &Server) -> R<()> {
    server.lua(READY_SILO).await?;
    server
        .until("the silo to have a rocket ready", 120.0, async || {
            let v = server
                .lua("local s=game.surfaces[1].find_entities_filtered{type='rocket-silo'}[1] for k,v in pairs(defines.entity_status) do if v==s.status then rcon.print(k) return end end")
                .await?;
            Ok((v.trim() == "waiting_to_launch_rocket").then_some(()))
        })
        .await
}

async fn part_one(server: &Server, save: &std::path::Path) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let made = server.lua(&setup()).await?;
    check_eq!(T, made.trim(), "ok", "the platform and its hub stand");
    silo_ready(server).await?;
    server
        .game("travel")
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;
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

async fn part_two(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let loaded = state(server).await?;
    check!(
        T,
        loaded["hub"] == json!(true)
            && loaded["stage"] == json!("aboard")
            && loaded["armor"] == json!("power-armor"),
        "after the save and load it is still in the hub: {loaded}"
    );
    let homes = m(server, &format!("local r = {REC} rcon.print(helpers.table_to_json({{kept = r.auto_by_surface and r.auto_by_surface.nauvis and r.auto_by_surface.nauvis.home}}))")).await?;
    check_eq!(
        T,
        homes["kept"]["y"].clone(),
        json!(22),
        "and nauvis' home came through the save"
    );

    // What the app asks of a game with the engineer aboard (a platform's surface has no planet, no resources): the world notes and the tips answer.
    let world = server.game("travel").world(json!({})).await?;
    check!(
        T,
        world["brief"].is_string() && world["world_rev"].is_number(),
        "the world op answers aboard: {world}"
    );
    let poll_surface = m(server, "rcon.print(helpers.table_to_json({s = mod('util').first_engineer(0) and storage.engineers[mod('util').first_engineer(0)].entity.surface.name}))").await?;
    check!(
        T,
        poll_surface["s"]
            .as_str()
            .is_some_and(|s| s.starts_with("platform")),
        "the poll's surface is the platform's, so the app asks for the world again: {poll_surface}"
    );
    server.game("travel").tips(None).await?;

    // An enemy at the spawn: said before dropping, and the job stays up in the hub; only `force` goes (and never a deadly place).
    server
        .lua("local s=game.surfaces[1] local p=s.find_non_colliding_position('medium-worm-turret',{14,14},20,1) local w=s.create_entity{name='medium-worm-turret',position=p,force='enemy'} w.disabled_by_script=true rcon.print(w.valid)")
        .await?;
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "nauvis"})).await?;
    let ends = job_ends(server, "the danger answer", n).await?;
    let reason = ends["failed"]
        .as_array()
        .and_then(|f| f.last())
        .and_then(|f| f["reason"].as_str())
        .unwrap_or("")
        .to_string();
    println!("danger: {reason}");
    check!(
        T,
        reason.contains("Not going down"),
        "it says where it would land is dangerous and doesn't go: {reason}"
    );
    let still = state(server).await?;
    check!(
        T,
        still["hub"] == json!(true)
            && still["surface"]
                .as_str()
                .is_some_and(|s| s.starts_with("platform")),
        "still in the hub: {still}"
    );
    if reason.contains("risky") {
        let n = count_ends(server).await?;
        tool_ok(server, "travel", json!({"to": "nauvis", "force": true})).await?;
        server.lua("for _,w in pairs(game.surfaces[1].find_entities_filtered{type='turret',force='enemy'}) do w.destroy() end rcon.print(1)").await?;
        let _ = n;
    } else {
        // (A deadly place is never gone to, force or not.)
        let n = count_ends(server).await?;
        tool_ok(server, "travel", json!({"to": "nauvis", "force": true})).await?;
        let ends = job_ends(server, "the forced answer", n).await?;
        let again = ends["failed"]
            .as_array()
            .and_then(|f| f.last())
            .and_then(|f| f["reason"].as_str())
            .unwrap_or("")
            .to_string();
        check!(
            T,
            again.contains("deadly"),
            "deadly stays refused with force: {again}"
        );
        server.lua("for _,w in pairs(game.surfaces[1].find_entities_filtered{type='turret',force='enemy'}) do w.destroy() end rcon.print(1)").await?;
    }
    // Busy hatches: every free hatch of the hub holds a pod; it waits in the hub for one, and goes when one frees.
    let busy = server
        .lua("local hub for _,p in pairs(game.forces.player.platforms) do hub=p.hub end storage.busy={} while true do local q=hub.create_cargo_pod() if not q then break end storage.busy[#storage.busy+1]=q end rcon.print(#storage.busy)")
        .await?;
    check!(
        T,
        busy.trim().parse::<i32>().unwrap_or(0) > 0,
        "hatches taken: {busy}"
    );
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "nauvis"})).await?;
    server
        .until("it waits for a hatch", 60.0, async || {
            let v = m(server, &format!("rcon.print(helpers.table_to_json({{w = {REC}.job and {REC}.job.hatch ~= nil}}))")).await?;
            Ok((v["w"] == json!(true)).then_some(()))
        })
        .await?;
    check_eq!(
        T,
        count_ends(server).await?,
        n,
        "it neither failed nor left while the hatches were busy"
    );
    check_eq!(
        T,
        state(server).await?["hub"].clone(),
        json!(true),
        "and it is still in the hub"
    );
    server
        .lua("for _,q in ipairs(storage.busy) do if q.valid then q.destroy() end end rcon.print(1)")
        .await?;
    let ends = job_ends(server, "the trip down to the spawn", n).await?;
    check_eq!(
        T,
        ends["failed"].as_array().map(Vec::len),
        Some(0),
        "the trip down didn't fail: {ends}"
    );
    let down = ends["done"]
        .as_array()
        .and_then(|d| d.last())
        .cloned()
        .unwrap_or_default();
    println!("trip down: {down}");
    check!(
        T,
        down["result"]["arrived_on"] == json!("nauvis")
            && down["result"]["at"] == json!("the spawn"),
        "down at the spawn (no cargo landing pad): {down}"
    );
    check!(
        T,
        down["result"]["ship_cargo"]
            .as_str()
            .is_some_and(|t| t.contains("nothing down")),
        "the ship's cargo is left out and it says so: {down}"
    );
    let landed = state(server).await?;
    let spawn = server.lua("local p=game.forces.player.get_spawn_position(game.surfaces[1]) rcon.print(p.x..' '..p.y)").await?;
    let sp: Vec<f64> = spawn
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    let far = ((landed["x"].as_f64().unwrap_or(0.0) - sp[0]).powi(2)
        + (landed["y"].as_f64().unwrap_or(0.0) - sp[1]).powi(2))
    .sqrt();
    check!(
        T,
        landed["surface"] == json!("nauvis")
            && landed["hub"] == json!(false)
            && landed["stage"].is_null()
            && far < 40.0,
        "on nauvis near its spawn ({far} tiles): {landed}"
    );
    check!(
        T,
        landed["main_empty"] == json!(true)
            && landed["ammo_empty"] == json!(true)
            && landed["armor"] == json!("power-armor")
            && landed["grid"] == json!(1)
            && landed["guns"] == json!(1),
        "it arrives with its armor, grid and gun only: the starting kit is not given again and the pack stays empty: {landed}"
    );
    let home = m(server, &format!("local r = {REC} rcon.print(helpers.table_to_json({{home = r.auto and r.auto.home, platform = r.auto_by_surface and r.auto_by_surface['platform-1'] ~= nil}}))")).await?;
    check!(
        T,
        home["home"]["x"] == json!(11),
        "nauvis' own home is back: {home}"
    );

    // Up again and down to a cargo landing pad.
    silo_ready(server).await?;
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "Probe Ship"})).await?;
    let ends = job_ends(server, "the second trip up", n).await?;
    check_eq!(
        T,
        ends["failed"].as_array().map(Vec::len),
        Some(0),
        "the second trip up: {ends}"
    );
    server.lua("game.surfaces[1].create_entity{name='cargo-landing-pad',position={-30,30},force='player'} rcon.print(1)").await?;
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "nauvis"})).await?;
    let ends = job_ends(server, "the trip down to the pad", n).await?;
    let down = ends["done"]
        .as_array()
        .and_then(|d| d.last())
        .cloned()
        .unwrap_or_default();
    check!(
        T,
        down["result"]["at"] == json!("the cargo landing pad"),
        "down at the cargo landing pad: {ends}"
    );
    let pad = state(server).await?;
    let near = ((pad["x"].as_f64().unwrap_or(0.0) + 30.0).powi(2)
        + (pad["y"].as_f64().unwrap_or(0.0) - 30.0).powi(2))
    .sqrt();
    check!(
        T,
        pad["surface"] == json!("nauvis") && near < 14.0,
        "beside the pad ({near} tiles): {pad}"
    );

    // ---- One rule for everything it remembers and every trip: whoever may talk to it (Gil, allowed by the setting) may send it, name its ship and
    // give it chests, vehicles, places and orders, forget the owner's; the owner is told each time and every entry says who. Revoked, his messages
    // no longer reach it and what he set stays; a third player's ping is never used; nobody answerable (lapsed) sets nothing.
    server
        .raw(
            "travel",
            "test_player",
            json!({"index": 301, "name": "Gil", "x": 3, "y": 3}),
        )
        .await?;
    server
        .raw(
            "travel",
            "test_player",
            json!({"index": 302, "name": "Hal", "x": 4, "y": 4}),
        )
        .await?;
    m(
        server,
        "settings.global['ai-engineer-access'] = {value = 'everyone'} rcon.print('{}')",
    )
    .await?;
    let says = |who: i64| {
        format!(
            "local r = {REC} r.speaker = {{index = {who}, tick = game.tick}} rcon.print('{{}}')"
        )
    };
    // Pings: Gil's at a chest, Hal's at another, the owner's at a third.
    server
        .lua("local s=game.surfaces[1] for i,p in ipairs({{10.5,10.5},{14.5,10.5},{18.5,10.5}}) do local c=s.create_entity{name='steel-chest',position=p,force='player'} end rcon.print(1)")
        .await?;
    m(
        server,
        &format!("storage.pings = storage.pings or {{}} local r = {REC} storage.pings[r.id] = {{{{x = 10.5, y = 10.5, surface = 'nauvis', tick = game.tick, by = 'Gil', index = 301, force = 'player'}}, {{x = 14.5, y = 10.5, surface = 'nauvis', tick = game.tick, by = 'Hal', index = 302, force = 'player'}}, {{x = 18.5, y = 10.5, surface = 'nauvis', tick = game.tick, by = 'owner', index = 0, force = 'player'}}}} rcon.print('{{}}')"),
    )
    .await?;
    m(server, &says(301)).await?;
    let used = m(server, &format!("local p = mod('marks').recalled({REC}) local xs = {{}} for _, q in ipairs(p) do xs[#xs + 1] = q.x end rcon.print(helpers.table_to_json({{xs = xs}}))")).await?;
    check_eq!(
        T,
        used["xs"].clone(),
        json!([10.5]),
        "asked by Gil: his own earlier ping only, never Hal's or the owner's"
    );
    let chest = tool(
        server,
        "memory",
        json!({"action": "chest", "x": 10.5, "y": 10.5, "role": "storage"}),
    )
    .await?;
    check!(T, chest.0, "Gil saved the chest he pinged: {}", chest.2);
    let car = server.lua("local c=game.surfaces[1].create_entity{name='car',position={22,10},force='player'} rcon.print(c.valid)").await?;
    let _ = car;
    let v = tool(
        server,
        "memory",
        json!({"action": "vehicle", "x": 22, "y": 10, "name": "Gil's car"}),
    )
    .await?;
    check!(T, v.0, "Gil named a vehicle: {}", v.2);
    let o = tool(
        server,
        "memory",
        json!({"action": "order", "text": "never use poison"}),
    )
    .await?;
    check!(T, o.0, "Gil gave an order: {}", o.2);
    let place = tool(
        server,
        "memory",
        json!({"action": "place", "name": "gils spot", "x": 5, "y": 5}),
    )
    .await?;
    check!(T, place.0, "and a place: {}", place.2);
    let ship_by = tool(
        server,
        "memory",
        json!({"action": "ship", "name": "Probe Ship"}),
    )
    .await?;
    check!(T, ship_by.0, "and the ship: {}", ship_by.2);
    let list = tool(server, "memory", json!({"action": "list"})).await?;
    let l = list.1;
    check!(
        T,
        l["chests"][1]["by"] == json!("Gil")
            && l["vehicles"][0]["by"] == json!("Gil")
            && l["orders"][0]["by"] == json!("Gil")
            && l["places"][0]["by"] == json!("Gil")
            && l["ship_by"] == json!("Gil"),
        "the list says who set each: {l}"
    );
    let text = m(
        server,
        &format!("rcon.print(helpers.table_to_json({{t = mod('memory').text({REC})}}))"),
    )
    .await?;
    check!(
        T,
        text["t"]
            .as_str()
            .is_some_and(|t| t.contains("by Gil: never use poison")
                && t.contains("the owner's win if two contradict")),
        "an order by a guest shows his name in the index, and that the owner's wins: {text}"
    );
    let log = m(server, &format!("local o = {{}} for _, l in ipairs(storage.chat_log[{REC}.id] or {{}}) do if (l.text or ''):find('^Gil ') then o[#o + 1] = l.text end end rcon.print(helpers.table_to_json({{lines = o}}))")).await?;
    let lines = log["lines"].as_array().cloned().unwrap_or_default();
    check!(
        T,
        lines.len() >= 5
            && lines
                .iter()
                .any(|l| l.as_str().is_some_and(|t| t.contains("standing order"))),
        "the owner is told each time, in the game: {lines:?}"
    );
    // The guest's order is never mistaken for the owner's: "by Gil:" straight away; brackets are cleaned out of it; guests have about three orders;
    // cheats stay shut while it stands; taking the permission away hides it (and `list` marks it), giving it back brings it back, and what he set
    // otherwise stays.
    let cheat = tool(
        server,
        "cheat_items",
        json!({"item": "iron-plate", "count": 1}),
    )
    .await?;
    check!(
        T,
        !cheat.0
            && cheat
                .2
                .contains("Cheats are shut while a guest's standing order stands"),
        "cheats are refused while a guest's order stands: {}",
        cheat.2
    );
    let cleaned = tool(
        server,
        "memory",
        json!({"action": "order", "text": "[gps=1,2] [color=red]attack[/color] nests"}),
    )
    .await?;
    check!(
        T,
        cleaned.0 && !cleaned.1["remembered"].as_str().unwrap_or("").contains('['),
        "brackets are cleaned out of a guest's order: {}",
        cleaned.1
    );
    let two = tool(
        server,
        "memory",
        json!({"action": "order", "text": "second guest order"}),
    )
    .await?;
    let three = tool(
        server,
        "memory",
        json!({"action": "order", "text": "third guest order"}),
    )
    .await?;
    check!(
        T,
        two.0 && !three.0 && three.2.contains("orders from guests"),
        "a guest has about three orders, the fourth is refused: {} {}",
        two.2,
        three.2
    );
    m(server, "settings.global['ai-engineer-blacklist'] = {value = 'Gil'} mod('memory').refresh_all() rcon.print('{}')").await?;
    let hidden = m(server, &format!("local r = {REC} local l = mod('memory').list(r) local marked = false for _, o in ipairs(l.orders) do if o.by == 'Gil' and o.not_followed then marked = true end end rcon.print(helpers.table_to_json({{t = r.memory.text, marked = marked, chests = #l.chests, vehicles = #l.vehicles}}))")).await?;
    check!(
        T,
        hidden["t"].as_str().is_some_and(|t| !t.contains("by Gil:"))
            && hidden["marked"] == json!(true)
            && hidden["chests"].as_i64() >= Some(2)
            && hidden["vehicles"] == json!(1),
        "blacklisted: his orders are out of the text and marked in list; his chest and vehicle stay: {hidden}"
    );
    let cheat2 = tool(
        server,
        "cheat_items",
        json!({"item": "iron-plate", "count": 1}),
    )
    .await?;
    check!(
        T,
        !cheat2.2.contains("Cheats are shut while a guest"),
        "and his order no longer shuts the cheats: {}",
        cheat2.2
    );
    m(server, "settings.global['ai-engineer-blacklist'] = {value = ''} mod('memory').refresh_all() rcon.print('{}')").await?;
    let back = m(
        server,
        &format!("rcon.print(helpers.table_to_json({{t = {REC}.memory.text}}))"),
    )
    .await?;
    check!(
        T,
        back["t"]
            .as_str()
            .is_some_and(|t| t.contains("by Gil: never use poison")),
        "allowed again: the order is back: {back}"
    );
    // The owner's order forgotten by the guest; the owner's own words are not announced.
    m(server, &format!("local r = {REC} r.speaker = nil mod('memory').add(r, 'order', 'keep 50 repair packs') rcon.print('{{}}')")).await?;
    let id = m(server, &format!("local l = mod('memory').list({REC}) local id for _, o in ipairs(l.orders) do if o.text:find('repair') then id = o.id end end rcon.print(helpers.table_to_json({{id = id}}))")).await?["id"].clone();
    m(server, &says(301)).await?;
    let gone = tool(server, "memory", json!({"action": "forget", "id": id})).await?;
    check!(T, gone.0, "Gil forgot the owner's order: {}", gone.2);
    // Not announced: a note of its own, and the owner's own memory calls.
    m(
        server,
        &format!("local r = {REC} r.speaker = nil rcon.print('{{}}')"),
    )
    .await?;
    let before = m(
        server,
        &format!(
            "rcon.print(helpers.table_to_json({{n = #(storage.chat_log[{REC}.id] or {{}})}}))"
        ),
    )
    .await?["n"]
        .as_i64()
        .unwrap_or(0);
    tool(
        server,
        "memory",
        json!({"action": "place", "name": "owners spot", "x": 6, "y": 6}),
    )
    .await?;
    let after = m(
        server,
        &format!(
            "rcon.print(helpers.table_to_json({{n = #(storage.chat_log[{REC}.id] or {{}})}}))"
        ),
    )
    .await?["n"]
        .as_i64()
        .unwrap_or(0);
    check_eq!(
        T,
        after,
        before,
        "the owner's own calls say nothing to the owner"
    );
    // Gil travels: the ship is above Nauvis; the owner is told.
    silo_ready(server).await?;
    m(server, &says(301)).await?;
    let n = count_ends(server).await?;
    let trip = tool(server, "travel", json!({"to": "Probe Ship"})).await?;
    check!(T, trip.0, "an allowed guest sends it: {}", trip.2);
    let told_trip = m(server, &format!("local o = {{}} for _, l in ipairs(storage.chat_log[{REC}.id] or {{}}) do if (l.text or ''):find('sent me to') then o[#o + 1] = l.text end end rcon.print(helpers.table_to_json({{lines = o}}))")).await?;
    check!(
        T,
        told_trip["lines"]
            .as_array()
            .is_some_and(|l| l.iter().any(|x| x
                .as_str()
                .is_some_and(|t| t.starts_with("Gil sent me to Probe Ship")))),
        "and the owner is told: {told_trip}"
    );
    let e = job_ends(server, "Gil's trip up", n).await?;
    check!(
        T,
        e["failed"].as_array().is_some_and(Vec::is_empty),
        "it went: {e}"
    );
    // Revoked: his messages don't reach it (the game drops them: bridge_chat), and if his word is still what it answers, nothing is set or sent.
    m(
        server,
        "settings.global['ai-engineer-access'] = {value = 'owner'} rcon.print('{}')",
    )
    .await?;
    let refused_travel = tool(server, "travel", json!({"to": "nauvis"})).await?;
    check!(
        T,
        !refused_travel.0 && refused_travel.2.contains("Nobody I can answer"),
        "a guest who may not talk to it any more can't send it: {}",
        refused_travel.2
    );
    let refused_set = tool(
        server,
        "memory",
        json!({"action": "order", "text": "build a wall"}),
    )
    .await?;
    check!(
        T,
        !refused_set.0 && refused_set.2.contains("Nobody I can answer"),
        "nor give an order: {}",
        refused_set.2
    );
    let kept = tool(server, "memory", json!({"action": "list"})).await?.1;
    check!(
        T,
        kept["chests"][1]["by"] == json!("Gil")
            && kept["orders"]
                .as_array()
                .is_some_and(|o| o.iter().any(|x| x["by"] == json!("Gil"))),
        "what he set stays: {kept}"
    );
    // The owner brings it down again.
    m(
        server,
        &format!("local r = {REC} r.speaker = nil rcon.print('{{}}')"),
    )
    .await?;
    let n = count_ends(server).await?;
    tool(server, "travel", json!({"to": "nauvis"})).await?;
    let e = job_ends(server, "the trip down", n).await?;
    check!(
        T,
        e["failed"].as_array().is_some_and(Vec::is_empty),
        "the owner's trip down: {e}"
    );

    // The ship deleted with it aboard: a death, said as it is, and it comes back where it left.
    silo_ready(server).await?;
    let n = count_ends(server).await?;
    tool_ok(server, "travel", json!({"to": "Probe Ship"})).await?;
    job_ends(server, "the third trip up", n).await?;
    check_eq!(
        T,
        state(server).await?["hub"].clone(),
        json!(true),
        "aboard again"
    );
    server
        .lua("for _,p in pairs(game.forces.player.platforms) do p.destroy(0) end rcon.print(1)")
        .await?;
    server
        .until("the loss to be told", 120.0, async || {
            Ok((!events(server, "engineer_died").await?.is_empty()).then_some(()))
        })
        .await?;
    let died = events(server, "engineer_died").await?;
    let last = died.last().cloned().unwrap_or_default();
    check!(
        T,
        last["cause"]
            .as_str()
            .is_some_and(|c| c.contains("Probe Ship") && c.contains("aboard"))
            && last["note"]
                .as_str()
                .is_some_and(|n| n.contains("lost with the platform")),
        "a truthful death: {last}"
    );
    let back = m(
        server,
        &format!("local r = {REC} local gone = not r.entity.valid mod('engineer').respawn({{force = game.forces.player, color = {{1, 1, 1}}, surface = game.surfaces[1]}}, r) rcon.print(helpers.table_to_json({{n = gone and 1 or 0, valid = r.entity.valid, surface = r.entity.surface.name, travel = r.travel ~= nil}}))"),
    )
    .await?;
    check!(
        T,
        back["n"] == json!(1)
            && back["surface"] == json!("nauvis")
            && back["travel"] == json!(false),
        "it comes back on nauvis, where it left from: {back}"
    );

    // Any other change of surface also takes the build-order state along (a script moved it; its home on the first surface stays there).
    server
        .lua("game.create_surface('aux') rcon.print(1)")
        .await?;
    m(server, &format!("{REC}.auto = {{home = {{x = 5, y = 6}}, fails = {{}}, skip = {{}}, skipped = {{}}}} mod('ship').sweep() rcon.print('{{}}')")).await?;
    server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.teleport({0,0}, game.surfaces.aux) rcon.print(1)").await?;
    let moved = m(server, &format!("mod('ship').sweep() local r = {REC} rcon.print(helpers.table_to_json({{here = r.auto and r.auto.home, kept = r.auto_by_surface.nauvis.home, text = mod('memory').text(r)}}))")).await?;
    check!(
        T,
        moved["here"].is_null() && moved["kept"]["x"] == json!(5),
        "on another surface its home is its own (none yet) and nauvis' is kept: {moved}"
    );
    server.lua("local e=game.surfaces.aux.find_entities_filtered{type='character'}[1] e.teleport({0,0}, game.surfaces[1]) rcon.print(1)").await?;
    let back = m(server, &format!("mod('ship').sweep() local r = {REC} rcon.print(helpers.table_to_json({{here = r.auto and r.auto.home}}))")).await?;
    check!(
        T,
        back["here"]["x"] == json!(5),
        "and back on nauvis it is back: {back}"
    );

    // A task queued on Nauvis isn't run at the same coordinates on another surface, and the defense's remembered places are of the planet they were
    // seen on (fortify with no x, y builds "where it was last attacked").
    m(
        server,
        &format!("local r = {REC} r.defense = r.defense or {{}} r.defense.last = {{position = {{x = 40, y = 40}}, tick = game.tick, what = 'a test'}} mod('tasks').act(r.id, 'pause') mod('tasks').add(r.id, 'walk_to', {{x = 2, y = 2}}, 'walk', 'owner') rcon.print('{{}}')"),
    )
    .await?;
    server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.teleport({0,0}, game.surfaces.aux) rcon.print(1)").await?;
    m(server, "mod('ship').sweep() mod('tasks').act(storage.engineers[mod('util').first_engineer(0)].id, 'resume') rcon.print('{}')").await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let held = m(
        server,
        &format!("local r = {REC} local q = mod('tasks').list(r.id) rcon.print(helpers.table_to_json({{status = q.tasks[1] and q.tasks[1].status, last = r.defense and r.defense.last ~= nil}}))"),
    )
    .await?;
    check!(
        T,
        held["status"] == json!("queued") && held["last"] == json!(false),
        "on another surface the task waits and the old attack spot is not there: {held}"
    );
    server.lua("local e=game.surfaces.aux.find_entities_filtered{type='character'}[1] e.teleport({0,0}, game.surfaces[1]) rcon.print(1)").await?;
    m(server, "mod('ship').sweep() rcon.print('{}')").await?;
    server
        .until("the task to run on nauvis", 60.0, async || {
            let v = m(server, &format!("local r = {REC} local q = mod('tasks').list(r.id) rcon.print(helpers.table_to_json({{status = q.tasks[1] and q.tasks[1].status, last = r.defense and r.defense.last ~= nil}}))")).await?;
            Ok((v["status"] != json!("queued")).then_some(v))
        })
        .await?;
    let backd = m(server, &format!("local r = {REC} rcon.print(helpers.table_to_json({{last = r.defense and r.defense.last ~= nil}}))")).await?;
    check_eq!(
        T,
        backd["last"].clone(),
        json!(true),
        "back on nauvis, its attack spot is there again"
    );
    Ok(())
}
