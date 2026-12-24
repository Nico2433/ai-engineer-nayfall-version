//! Trips with a ship that really flies (Space Age; docs/research/space-travel.md). A minimal platform (a thruster fed by script, the hub and the
//! thruster made indestructible and the asteroid chunks cleared by script, because nothing defends it) flies Nauvis <-> Vulcanus with
//! three engineers aboard its hub at once. Covered: a pack with several qualities and a spoilable stored into a chest; two and more
//! passengers in one hub; `fly` stopped halfway (the schedule is back as it was); the ship's own schedule (nothing of it touched); a planet
//! whose surface doesn't exist yet (made on the first landing); `fly` the other way with two engineers leaving at once and the owner
//! editing the schedule meanwhile (his edit stays, our stop goes); dying on the other planet (comes back there with a pistol and two magazines).
use super::multi_engineer::RUN;
use super::util::modj;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const T: &str = "travel-flight";

pub async fn run() -> R<()> {
    let mut o = StartOptions::port(ports::TRAVEL_FLIGHT);
    o.space_age = true;
    with_server("travel-flight", o, body).await
}

async fn m(server: &Server, code: &str) -> R<Value> {
    modj(server, &format!("{RUN} {code}")).await
}

async fn call(server: &Server, id: i64, tool: &str, args: Value) -> R<Value> {
    m(
        server,
        &format!("rcon.print(helpers.table_to_json(run({id}, '{tool}', helpers.json_to_table([=[{args}]=]))))"),
    )
    .await
}

async fn ok_call(server: &Server, id: i64, tool: &str, args: Value) -> R<Value> {
    let r = call(server, id, tool, args.clone()).await?;
    check!(T, r["ok"] == json!(true), "{tool} {args} of {id}: {r}");
    Ok(r["result"].clone())
}

/// What `kind` events engineer `id` has.
async fn events(server: &Server, id: i64, kind: &str) -> R<Vec<Value>> {
    let v = m(
        server,
        &format!("local o = {{}} for _, e in ipairs(storage.events) do if e.engineer == {id} and e.kind == '{kind}' then o[#o + 1] = e.data or {{}} end end rcon.print(helpers.table_to_json({{list = o}}))"),
    )
    .await?;
    Ok(v["list"].as_array().cloned().unwrap_or_default())
}

async fn ends(server: &Server, id: i64) -> R<(usize, usize)> {
    Ok((
        events(server, id, "job_done").await?.len(),
        events(server, id, "job_failed").await?.len(),
    ))
}

/// Waits for engineer `id`'s next job end after `before`; the new `job_done` and `job_failed`.
async fn job_ends(server: &Server, id: i64, what: &str, before: (usize, usize)) -> R<Value> {
    server
        .until(what, 600.0, async || {
            let (d, f) = ends(server, id).await?;
            Ok((d + f > before.0 + before.1).then_some(()))
        })
        .await?;
    let done = events(server, id, "job_done").await?;
    let failed = events(server, id, "job_failed").await?;
    Ok(json!({"done": done[before.0..].to_vec(), "failed": failed[before.1..].to_vec()}))
}

async fn me(server: &Server, id: i64) -> R<Value> {
    m(
        server,
        &format!(
            "local r = storage.engineers[{id}] local e = r.entity if not e.valid then rcon.print(helpers.table_to_json({{valid = false, died_on = r.died_on, travel = r.travel ~= nil}})) return end local armor = e.get_inventory(defines.inventory.character_armor)[1] \
             rcon.print(helpers.table_to_json({{valid = e.valid, surface = e.surface.name, hub = e.hub ~= nil, stage = r.travel and r.travel.stage, token = r.travel and r.travel.token ~= nil, \
             x = e.position.x, y = e.position.y, main_empty = e.get_main_inventory().is_empty(), ammo_empty = e.get_inventory(defines.inventory.character_ammo).is_empty(), \
             armor = armor.valid_for_read and armor.name or '', guns = e.get_inventory(defines.inventory.character_guns).get_item_count(), job = r.job and r.job.kind}}))"
        ),
    )
    .await
}

/// The ship's schedule as a comparable value: its records (station, temporary, wait conditions) and where it heads.
async fn schedule(server: &Server) -> R<Value> {
    let v = server
        .lua_json(
            "local p for _,x in pairs(game.forces.player.platforms) do if x.name=='Flyer' then p=x end end local sch=p.get_schedule() local o={} \
             for i,r in ipairs(sch.get_records() or {}) do local w={} for _,c in ipairs(r.wait_conditions or {}) do w[#w+1]=c.type..':'..tostring(c.ticks) end o[i]={r.station, r.temporary and 'temp' or 'kept', table.concat(w,'+')} end \
             rcon.print(helpers.table_to_json({records=o, current=sch.current}))",
        )
        .await?;
    Ok(v)
}

async fn ship_state(server: &Server) -> R<Value> {
    server
        .lua_json(
            "local p for _,x in pairs(game.forces.player.platforms) do if x.name=='Flyer' then p=x end end local names={} for k,v in pairs(defines.space_platform_state) do names[v]=k end \
             rcon.print(helpers.table_to_json({state=names[p.state], at=p.space_location and p.space_location.name or '', conn=p.space_connection and p.space_connection.name or '', way=p.distance or 0, tick=game.tick}))",
        )
        .await
}

/// The ship: a thruster at the southern edge, the hub and the thruster unbreakable (`p` the platform, `th` its thruster; `f` is the force).
const SHIP: &str = concat!(
    "local p=f.create_space_platform{name='Flyer', planet='nauvis', starter_pack='space-platform-starter-pack'} p.apply_starter_pack() local ps=p.surface ",
    "local tt={} for x=-9,9 do for y=-12,10 do tt[#tt+1]={name='space-platform-foundation',position={x,y}} end end ps.set_tiles(tt) ",
    "local th=ps.create_entity{name='thruster',position={0,8},direction=defines.direction.north,force=f} th.destructible=false p.hub.destructible=false storage.th=th ",
);
/// Its own schedule: at Nauvis for an hour.
const SCHEDULE: &str = "local sch=p.get_schedule() sch.add_record{station='nauvis', wait_conditions={{type='time', ticks=216000}}} sch.set_stopped(false) ";

fn setup() -> String {
    [
        "local s=game.surfaces[1] s.peaceful_mode=true local f=game.forces.player f.research_all_technologies() game.speed=10 ",
        "for _,e in pairs(s.find_entities_filtered{area={{-80,-80},{80,80}}}) do e.destroy() end ",
        "local t={} for x=-80,80 do for y=-80,80 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
        "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end ",
        "local eei=s.create_entity{name='electric-energy-interface',position={20,5},force=f} eei.power_production=100000000/60 eei.electric_buffer_size=1000000000 ",
        "s.create_entity{name='substation',position={20,0},force=f} s.create_entity{name='substation',position={24,-10},force=f} ",
        "s.create_entity{name='rocket-silo',position={32,0},force=f} ",
        SHIP,
        // (Fed by script, the chunks in its way cleared: a real ship has tanks, asteroid collectors and defences; this one only has to fly.)
        "script.on_nth_tick(5, function() local th=storage.th if th and th.valid then th.insert_fluid{name='thruster-fuel',amount=50} th.insert_fluid{name='thruster-oxidizer',amount=50} local pl=th.surface.platform if pl then pl.destroy_asteroid_chunks{} end end end) ",
        SCHEDULE,
        "rcon.print(th.valid and p.hub.valid and 'ok' or 'no ship')",
    ]
    .concat()
}

const READY_SILO: &str = "local silo=game.surfaces[1].find_entities_filtered{type='rocket-silo'}[1] silo.rocket_parts=silo.prototype.rocket_parts_required rcon.print(1)";

pub(super) async fn silo_ready(server: &Server) -> R<()> {
    server.lua(READY_SILO).await?;
    server
        .until("the silo to have a rocket ready", 180.0, async || {
            let v = server
                .lua("local s=game.surfaces[1].find_entities_filtered{type='rocket-silo'}[1] for k,v in pairs(defines.entity_status) do if v==s.status then rcon.print(k) return end end")
                .await?;
            Ok((v.trim() == "waiting_to_launch_rocket").then_some(()))
        })
        .await
}

/// A silo with its power on cleared grass north-east of the start, and a ship over Nauvis (`SHIP`), for suites with no world of their
/// own for a flight.
pub(super) async fn silo_and_ship(server: &Server) -> R<()> {
    let built = server
        .lua(
            &[
                "local s = game.surfaces[1] local f = game.forces.player f.research_all_technologies() s.request_to_generate_chunks({65, -85}, 2) s.force_generate_chunk_requests() ",
                "for _, e in pairs(s.find_entities_filtered{area = {{40, -110}, {90, -60}}}) do if e.type ~= 'character' then e.destroy() end end ",
                "local t = {} for x = 40, 90 do for y = -110, -60 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) ",
                "local eei = s.create_entity{name = 'electric-energy-interface', position = {60, -68}, force = f} eei.power_production = 100000000 / 60 eei.electric_buffer_size = 1000000000 ",
                "s.create_entity{name = 'substation', position = {60, -74}, force = f} s.create_entity{name = 'rocket-silo', position = {70, -82}, force = f} ",
                SHIP,
                SCHEDULE,
                "rcon.print(th.valid and p.hub.valid and 'ok' or 'no ship')",
            ]
            .concat(),
        )
        .await?;
    check!(
        "travel-flight/setup",
        built.trim() == "ok",
        "the ship: {built}"
    );
    Ok(())
}

/// Where an engineer stands to ride up from `silo_and_ship`'s silo.
pub(super) const BY_SILO: (f64, f64) = (56.0, -82.0);

async fn up(server: &Server, id: i64) -> R<()> {
    silo_ready(server).await?;
    up_ready(server, id).await
}

async fn up_ready(server: &Server, id: i64) -> R<()> {
    let before = ends(server, id).await?;
    ok_call(server, id, "travel", json!({"to": "Flyer"})).await?;
    let e = job_ends(server, id, &format!("#{id} to ride up"), before).await?;
    check!(
        T,
        e["failed"].as_array().is_some_and(Vec::is_empty),
        "#{id} went up: {e}"
    );
    let s = me(server, id).await?;
    check!(
        T,
        s["hub"] == json!(true) && s["stage"] == json!("aboard"),
        "#{id} is in the hub: {s}"
    );
    Ok(())
}

async fn body(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    check_eq!(
        T,
        server.lua(&setup()).await?.trim(),
        "ok",
        "the ship stands"
    );
    server
        .raw("flight", "test_pair", json!({"owner": 7}))
        .await?;
    for (owner, id, name, x) in [
        (7, 11, "First", 0.0),
        (7, 12, "Second", 3.0),
        (7, 13, "Third", 6.0),
        (7, 14, "Fourth", 9.0),
        (8, 15, "Fifth", 12.0),
    ] {
        server
            .game("flight")
            .test_engineer(owner, id, Some(name), Some((x, 0.0)))
            .await?;
    }
    // Each: armor with a grid, a gun, ammo in its slot. #11's pack has qualities and a spoilable.
    server
        .lua(concat!(
            "for _,e in pairs(game.surfaces[1].find_entities_filtered{type='character'}) do e.clear_items_inside() ",
            "local a=e.get_inventory(defines.inventory.character_armor)[1] a.set_stack{name='power-armor'} a.grid.put{name='solar-panel-equipment'} ",
            "e.get_inventory(defines.inventory.character_guns).insert{name='pistol'} e.get_inventory(defines.inventory.character_ammo).insert{name='firearm-magazine',count=10} end rcon.print(1)",
        ))
        .await?;

    server.lua("local c=game.surfaces[1].create_entity{name='steel-chest',position={8.5,8.5},force='player'} rcon.print(c.valid)").await?;
    for id in [11, 12, 13, 14, 15] {
        ok_call(
            server,
            id,
            "memory",
            json!({"action": "chest", "x": 8.5, "y": 8.5, "role": "storage"}),
        )
        .await?;
    }
    for id in [11, 12, 13, 14, 15] {
        ok_call(
            server,
            id,
            "memory",
            json!({"action": "ship", "name": "Flyer"}),
        )
        .await?;
    }

    // ---- A pack with qualities and a spoilable goes into the chest first; then three engineers are in the one hub.
    // (The rocket first: an idle engineer with plates in its pack crafts ammo from them.)
    silo_ready(server).await?;
    m(
        server,
        "local e = storage.engineers[11].entity e.insert{name='iron-plate',count=50} e.insert{name='iron-plate',count=20,quality='uncommon'} e.insert{name='nutrients',count=10} \
         for i = 1, #e.get_main_inventory() do local st = e.get_main_inventory()[i] if st.valid_for_read and st.name == 'nutrients' then st.spoil_percent = 0.5 end end rcon.print('{}')",
    )
    .await?;
    up_ready(server, 11).await?;
    let chest = server
        .lua_json(
            "local c=game.surfaces[1].find_entities_filtered{name='steel-chest'}[1] local sp=0 local inv=c.get_inventory(defines.inventory.chest) \
             for i=1,#inv do local st=inv[i] if st.valid_for_read and st.name=='nutrients' then sp=st.spoil_percent end end \
             rcon.print(helpers.table_to_json({normal=c.get_item_count{name='iron-plate',quality='normal'}, uncommon=c.get_item_count{name='iron-plate',quality='uncommon'}, nutrients=c.get_item_count('nutrients'), spoil=sp, mags=c.get_item_count('firearm-magazine')}))",
        )
        .await?;
    check!(
        T,
        chest["normal"] == json!(50)
            && chest["uncommon"] == json!(20)
            && chest["nutrients"] == json!(10)
            && chest["mags"] == json!(10)
            && chest["spoil"]
                .as_f64()
                .is_some_and(|p| (0.49..0.99).contains(&p)),
        "both qualities, the spoilable (its spoilage kept) and the ammo are in the chest: {chest}"
    );
    up(server, 12).await?;
    up(server, 13).await?;
    for id in [11, 12, 13] {
        let s = me(server, id).await?;
        check!(
            T,
            s["hub"] == json!(true)
                && s["armor"] == json!("power-armor")
                && s["guns"] == json!(1)
                && s["ammo_empty"] == json!(true),
            "#{id} in the one hub with its armor and gun: {s}"
        );
    }
    let in_hub = m(server, "local n = 0 for _, id in ipairs({11, 12, 13}) do if storage.engineers[id].entity.hub then n = n + 1 end end rcon.print(helpers.table_to_json({n = n}))").await?;
    check_eq!(
        T,
        in_hub["n"].clone(),
        json!(3),
        "the engine's hub holds all three passengers: there is nothing to refuse"
    );

    // ---- `fly` stopped halfway: the ship's schedule is exactly as before.
    let s0 = schedule(server).await?;
    println!("schedule before: {s0}");
    check_eq!(
        T,
        s0["records"].clone(),
        json!([["nauvis", "kept", "time:216000"]]),
        "the ship's own schedule"
    );
    let before = ends(server, 13).await?;
    ok_call(server, 13, "travel", json!({"to": "vulcanus", "fly": true})).await?;
    server
        .until("the ship to leave", 120.0, async || {
            Ok((ship_state(server).await?["state"] == json!("on_the_path")).then_some(()))
        })
        .await?;
    let during = schedule(server).await?;
    check!(
        T,
        during["records"]
            .as_array()
            .is_some_and(|r| r.len() == 2 && r[1][1] == json!("temp")),
        "while it flies there is our temporary stop: {during}"
    );
    ok_call(server, 13, "stop", json!({})).await?;
    server
        .until("the schedule to be back", 60.0, async || {
            let s = schedule(server).await?;
            Ok((s == s0).then_some(()))
        })
        .await?;
    check_eq!(
        T,
        me(server, 13).await?["token"].clone(),
        json!(false),
        "nothing left to put back"
    );
    let _ = before;
    server
        .until("the ship to be back at nauvis", 400.0, async || {
            let s = ship_state(server).await?;
            Ok((s["at"] == json!("nauvis") && s["state"] != json!("on_the_path")).then_some(()))
        })
        .await?;
    check!(
        T,
        me(server, 13).await?["hub"] == json!(true),
        "#13 is still aboard: the stop was cancelled, not the ship"
    );

    // ---- Vulcanus' surface doesn't exist yet. The ship's own schedule takes #13 there (no `fly`: nothing of it is touched).
    check_eq!(
        T,
        server
            .lua("rcon.print(game.planets.vulcanus.surface == nil)")
            .await?
            .trim(),
        "true",
        "no surface at Vulcanus yet"
    );
    let n = ends(server, 13).await?;
    ok_call(server, 13, "travel", json!({"to": "vulcanus"})).await?;
    server
        .lua("local p for _,x in pairs(game.forces.player.platforms) do p=x end local sch=p.get_schedule() sch.set_records({{station='vulcanus', wait_conditions={{type='time', ticks=1800}}}}) sch.go_to_station(1) rcon.print(1)")
        .await?;
    let s1 = schedule(server).await?;
    // (What a pack emptied on the way out leaves behind; one of the chests is gone by the time it lands.)
    m(server, "local s = game.surfaces[1] local gone = s.create_entity{name='wooden-chest', position={-60,-60}, force='player'} storage.engineers[13].job.left_at = {{chest = s.find_entities_filtered{name='steel-chest'}[1], count = 8}, {chest = gone, count = 3}} gone.destroy() rcon.print('{}')").await?;
    let e = job_ends(server, 13, "#13 to reach Vulcanus", n).await?;
    println!("trip to vulcanus: {e}");
    let left = e["done"][0]["result"]["left_in_chests"]
        .as_str()
        .unwrap_or("");
    check!(
        T,
        left.starts_with("on nauvis: 8 items in the storage chest at ")
            && left.ends_with("; 3 items in a chest that is gone"),
        "where its pack is, told on landing too: {e}"
    );
    check!(
        T,
        e["failed"].as_array().is_some_and(Vec::is_empty),
        "it went by the ship's own schedule: {e}"
    );
    let done = e["done"][0].clone();
    check!(
        T,
        done["result"]["arrived_on"] == json!("vulcanus")
            && done["result"]["at"] == json!("the spawn"),
        "down at Vulcanus' spawn: {done}"
    );
    // (The game itself makes the surface when the ship arrives at the planet: of what is said to be by script, leaving the hub is all.)
    check!(
        T,
        done["result"]["by_script"]
            .as_str()
            .is_some_and(|b| b.contains("ship's hub") && !b.contains("the surface of")),
        "the game made Vulcanus' surface when the ship came, not us: {done}"
    );
    check_eq!(
        T,
        server
            .lua("rcon.print(game.planets.vulcanus.surface ~= nil)")
            .await?
            .trim(),
        "true",
        "and it exists now, made by the game"
    );
    check_eq!(
        T,
        schedule(server).await?,
        s1,
        "the ship's schedule is as the owner left it: nothing of ours in it"
    );
    let landed = me(server, 13).await?;
    check!(
        T,
        landed["surface"] == json!("vulcanus")
            && landed["main_empty"] == json!(true)
            && landed["armor"] == json!("power-armor"),
        "#13 on Vulcanus with what it wears: {landed}"
    );

    // ---- Dying on the other planet: it comes back there, armed like a fresh character.
    server.lua("for _,e in pairs(game.surfaces.vulcanus.find_entities_filtered{type='character'}) do e.die() end rcon.print(1)").await?;
    server
        .until("the death to be told", 60.0, async || {
            Ok((!events(server, 13, "engineer_died").await?.is_empty()).then_some(()))
        })
        .await?;
    let back = m(
        server,
        "local r = storage.engineers[13] mod('engineer').respawn({force = game.forces.player, color = {1, 1, 1}, surface = game.surfaces[1]}, r) local e = r.entity \
         rcon.print(helpers.table_to_json({surface = e.surface.name, pistol = e.get_inventory(defines.inventory.character_guns).get_item_count('pistol'), mags = e.get_inventory(defines.inventory.character_ammo).get_item_count('firearm-magazine')}))",
    )
    .await?;
    check!(
        T,
        back["surface"] == json!("vulcanus")
            && back["pistol"] == json!(1)
            && back["mags"] == json!(2),
        "it came back on Vulcanus with a pistol and two magazines: {back}"
    );

    // ---- The other way, with `fly`: the ship is at Vulcanus; #11 and #12 ask for Nauvis together; the owner edits the schedule on the way.
    let s_own = schedule(server).await?;
    let (n11, n12) = (ends(server, 11).await?, ends(server, 12).await?);
    ok_call(server, 11, "travel", json!({"to": "nauvis", "fly": true})).await?;
    ok_call(server, 12, "travel", json!({"to": "nauvis", "fly": true})).await?;
    server
        .until("the ship to leave Vulcanus", 200.0, async || {
            Ok((ship_state(server).await?["state"] == json!("on_the_path")).then_some(()))
        })
        .await?;
    server
        .lua("local p for _,x in pairs(game.forces.player.platforms) do p=x end p.get_schedule().add_record{station='vulcanus', wait_conditions={{type='time', ticks=1234}}} rcon.print(1)")
        .await?;
    server
        .lua("game.surfaces[1].find_entities_filtered{name='steel-chest'}[1].insert{name='firearm-magazine', count=5} rcon.print(1)")
        .await?;
    let e11 = job_ends(server, 11, "#11 to land on Nauvis", n11).await?;
    let e12 = job_ends(server, 12, "#12 to land on Nauvis", n12).await?;
    println!("both down: {e11} {e12}");
    check!(
        T,
        e11["failed"].as_array().is_some_and(Vec::is_empty)
            && e12["failed"].as_array().is_some_and(Vec::is_empty),
        "both landed: {e11} {e12}"
    );

    for id in [11, 12] {
        let s = me(server, id).await?;
        check!(
            T,
            s["surface"] == json!("nauvis") && s["token"].is_null(),
            "#{id} on Nauvis: {s}"
        );
    }
    // Each takes back the ten magazines it left in the shared chest (#11 makes more of the plates it left there too); #13's ten stay, and so do
    // the five somebody put there since.
    let held = "local o = {chest = game.surfaces[1].find_entities_filtered{name='steel-chest'}[1].get_item_count('firearm-magazine')} \
                for _, id in ipairs({11, 12}) do o['m' .. id] = storage.engineers[id].entity.get_item_count('firearm-magazine') end rcon.print(helpers.table_to_json(o))";
    let fetched = server
        .until("#11 and #12 to fetch what they left", 60.0, async || {
            let h = m(server, held).await?;
            let has = |k: &str| h[k].as_i64().is_some_and(|n| n >= 10);
            Ok((has("m11") && has("m12")).then_some(()))
        })
        .await;
    let h = m(server, held).await?;
    check!(
        T,
        fetched.is_ok() && h["chest"] == json!(15),
        "back on Nauvis their gear stays in the chest, or they took what isn't theirs: {h}"
    );
    let after = schedule(server).await?;
    let mut expected = s_own["records"].as_array().cloned().unwrap_or_default();
    expected.push(json!(["vulcanus", "kept", "time:1234"]));
    check_eq!(
        T,
        after["records"].clone(),
        json!(expected),
        "the owner's edit stays and our temporary stop is gone: {after}"
    );
    // (It goes back to what it was doing: heading for Vulcanus, or already there and moving on down the owner's list.)
    let back = ship_state(server).await?;
    check!(
        T,
        back["conn"] == json!("nauvis-vulcanus") || back["at"] == json!("vulcanus"),
        "the ship heads where it was heading before our stop: {back} {after}"
    );

    // ---- A planet's name beats a ship's partial name: "vulcanus" is the planet even with a ship called "Vulcanus Runner".
    server
        .lua("local p=game.forces.player.create_space_platform{name='Vulcanus Runner', planet='nauvis', starter_pack='space-platform-starter-pack'} p.apply_starter_pack() rcon.print(1)")
        .await?;
    let named = m(server, "local rec = storage.engineers[11] local exact = mod('ship').find(rec, 'vulcanus', true) local part = mod('ship').find(rec, 'vulcanus') rcon.print(helpers.table_to_json({exact = exact and exact.name or false, partial = part and part.name or false}))").await?;
    check!(
        T,
        named["exact"] == json!(false) && named["partial"] == json!("Vulcanus Runner"),
        "a partial name is only the last resort: {named}"
    );
    let e = call(server, 11, "travel", json!({"to": "vulcanus"})).await?;
    check!(
        T,
        e["ok"] == json!(false) && e["error"].as_str().is_some_and(|t| t.contains("Flyer is")),
        "travel to vulcanus is the planet (the remembered ship Flyer is asked about), not the ship called Vulcanus Runner: {e}"
    );

    // ---- Called down from the ground with another stop current: the ship waits above Nauvis while the engineer packs and rides up, and then
    // goes back to where it was heading.
    let owners_own = json!([
        ["nauvis", "kept", "time:216000"],
        ["vulcanus", "kept", "time:216000"]
    ]);
    server
        .lua("local p for _,x in pairs(game.forces.player.platforms) do if x.name=='Flyer' then p=x end end local sch=p.get_schedule() sch.set_records({{station='nauvis', wait_conditions={{type='time', ticks=216000}}},{station='vulcanus', wait_conditions={{type='time', ticks=216000}}}}) sch.go_to_station(2) rcon.print(1)")
        .await?;
    server
        .until("the ship to be at Vulcanus", 400.0, async || {
            let s = ship_state(server).await?;
            Ok((s["at"] == json!("vulcanus")).then_some(()))
        })
        .await?;
    silo_ready(server).await?;
    let n = ends(server, 14).await?;
    ok_call(server, 14, "travel", json!({"to": "Flyer", "fly": true})).await?;
    server
        .until("the ship to come above Nauvis", 400.0, async || {
            let s = ship_state(server).await?;
            Ok((s["at"] == json!("nauvis")).then_some(()))
        })
        .await?;
    server
        .until("#14 to be on its way up", 200.0, async || {
            Ok((me(server, 14).await?["stage"] == json!("pod")).then_some(()))
        })
        .await?;
    let still = ship_state(server).await?;
    check!(
        T,
        still["at"] == json!("nauvis"),
        "the ship waited above Nauvis until the engineer was in its pod: {still}"
    );
    let e = job_ends(server, 14, "#14 to be aboard", n).await?;
    check!(
        T,
        e["failed"].as_array().is_some_and(Vec::is_empty),
        "#14 came up: {e}"
    );
    check_eq!(
        T,
        schedule(server).await?["records"].clone(),
        owners_own,
        "the ship's stops are the owner's again"
    );
    server
        .until(
            "the ship to go back where it was heading",
            100.0,
            async || {
                let s = ship_state(server).await?;
                // (Well on its way: sent back to Nauvis while still beside it, it is there at once and the engineer is in its pod before the
                // trip is cancelled.)
                Ok((s["conn"] == json!("nauvis-vulcanus")
                    && s["way"].as_f64().is_some_and(|w| w > 0.1))
                .then_some(()))
            },
        )
        .await?;

    // ---- The owner pauses the ship in the middle of a trip, and the engineer's trip is cancelled: the stop goes, the pause stays.
    ok_call(server, 14, "travel", json!({"to": "nauvis", "fly": true})).await?;
    server
        .until("our stop on the schedule", 60.0, async || {
            let r = schedule(server).await?;
            Ok((r["records"].as_array().is_some_and(|r| r.len() == 3)).then_some(()))
        })
        .await?;
    server.lua("local p for _,x in pairs(game.forces.player.platforms) do if x.name=='Flyer' then p=x end end p.get_schedule().set_stopped(true) rcon.print(1)").await?;
    ok_call(server, 14, "stop", json!({})).await?;
    server
        .until("the stop to go", 60.0, async || {
            Ok((schedule(server).await?["records"] == owners_own).then_some(()))
        })
        .await?;
    check_eq!(
        T,
        server.lua("local p for _,x in pairs(game.forces.player.platforms) do if x.name=='Flyer' then p=x end end rcon.print(p.paused)").await?.trim(),
        "true",
        "the owner's pause is still there: a cancelled trip never unpauses"
    );
    // The ship is parked at Nauvis for the rest (the owner's choice again).
    let park = "local p for _,x in pairs(game.forces.player.platforms) do if x.name=='Flyer' then p=x end end local sch=p.get_schedule() sch.set_records({{station='nauvis', wait_conditions={{type='time', ticks=216000}}}}) sch.go_to_station(1) sch.set_stopped(false) rcon.print(1)";
    server.lua(park).await?;
    server
        .until("the ship to be at Nauvis", 600.0, async || {
            let s = ship_state(server).await?;
            Ok((s["at"] == json!("nauvis") && s["state"] != json!("on_the_path")).then_some(()))
        })
        .await?;

    // ---- A trip replaced by another: the first one's stop goes before the new one is sent (the ship never keeps a stop nobody waits for).
    ok_call(server, 14, "travel", json!({"to": "vulcanus", "fly": true})).await?;
    server
        .until("a stop for Vulcanus", 60.0, async || {
            let r = schedule(server).await?;
            Ok((r["records"].as_array().is_some_and(|r| {
                r.iter()
                    .any(|x| x[0] == json!("vulcanus") && x[1] == json!("temp"))
            }))
            .then_some(()))
        })
        .await?;
    ok_call(server, 14, "travel", json!({"to": "gleba", "fly": true})).await?;
    server
        .until("the stop for Gleba instead", 60.0, async || {
            let r = schedule(server).await?;
            let temps: Vec<&Value> = r["records"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|x| x[1] == json!("temp"))
                .collect();
            Ok((temps.len() == 1 && temps[0][0] == json!("gleba")).then_some(()))
        })
        .await?;
    ok_call(server, 14, "stop", json!({})).await?;
    server
        .until("the schedule to be the owner's again", 60.0, async || {
            let r = schedule(server).await?;
            Ok((r["records"]
                .as_array()
                .is_some_and(|r| r.iter().all(|x| x[1] != json!("temp"))))
            .then_some(()))
        })
        .await?;
    // A delivery pod coming down somewhere else on the planet doesn't hold the landing: only one near the spot does.
    server
        .lua("local s=game.surfaces[1] local p=s.create_entity{name='cargo-pod', position={60,60}, force='player'} rcon.print(p and p.valid)")
        .await?;
    ok_call(server, 14, "travel", json!({"to": "nauvis"})).await?;
    let landed = server
        .until("#14 to land despite the pod elsewhere", 300.0, async || {
            Ok((me(server, 14).await?["surface"] == json!("nauvis")).then_some(()))
        })
        .await;
    check!(
        T,
        landed.is_ok(),
        "a pod far from the spot doesn't hold the landing"
    );
    server.lua("for _,p in pairs(game.surfaces[1].find_entities_filtered{type='cargo-pod'}) do p.destroy() end rcon.print(1)").await?;
    up(server, 14).await?;

    // ---- Two engineers of two owners aboard asking for different places: one claim a ship.
    up(server, 15).await?;
    // (The name over its head, and its marker, are drawn for the owner's colour: a made-up owner gets a stand-in.)
    m(server, "local W = mod('where') W.real_owner_player = W.real_owner_player or W.owner_player W.owner_player = function() return {color = {1, 1, 1}} end rcon.print('{}')").await?;
    // (#13, back at Vulcanus' spawn, stands where the pods come down: it steps aside, as a player would.)
    server
        .lua("local e = game.surfaces.vulcanus.find_entities_filtered{type='character'}[1] if e then e.teleport({25, 25}) end rcon.print(1)")
        .await?;
    let n14 = ends(server, 14).await?;
    let n15 = ends(server, 15).await?;
    // (An allowed guest, Gil, asks #14 to fly the ship it names as its own to Vulcanus: the owner is told who.)
    server
        .raw(
            "flight",
            "test_player",
            json!({"index": 301, "name": "Gil", "x": 3, "y": 3}),
        )
        .await?;
    m(server, "settings.global['ai-engineer-access'] = {value = 'everyone'} storage.engineers[14].speaker = {index = 301, tick = game.tick} rcon.print('{}')").await?;
    ok_call(server, 14, "travel", json!({"to": "vulcanus", "fly": true})).await?;
    let told = m(server, "local o = {} for _, l in ipairs(storage.chat_log[14] or {}) do if (l.text or ''):find('^Gil ') then o[#o + 1] = l.text end end rcon.print(helpers.table_to_json({lines = o}))").await?;
    check!(
        T,
        told["lines"].as_array().is_some_and(|l| l.iter().any(|x| x
            .as_str()
            .is_some_and(|t| t.contains("sent me to vulcanus") && t.contains("flying it there")))),
        "a guest who may talk to it made it fly, and the owner is told: {told}"
    );
    m(server, "storage.engineers[14].speaker = nil settings.global['ai-engineer-access'] = {value = 'owner'} rcon.print('{}')").await?;
    server
        .until("our stop for Vulcanus", 60.0, async || {
            let r = schedule(server).await?;
            Ok((r["records"].as_array().is_some_and(|r| r.len() == 2)).then_some(()))
        })
        .await?;
    ok_call(server, 15, "travel", json!({"to": "gleba", "fly": true})).await?;
    let e15 = job_ends(server, 15, "#15's refusal", n15).await?;
    check!(
        T,
        e15["failed"][0]["reason"]
            .as_str()
            .is_some_and(|r| r.contains("already sent to vulcanus")),
        "a second ship's claim for another place is refused, truthfully: {e15}"
    );
    check_eq!(
        T,
        me(server, 15).await?["hub"].clone(),
        json!(true),
        "and #15 is still aboard, not left waiting"
    );
    let e14 = job_ends(server, 14, "#14 to land on Vulcanus", n14).await?;
    check!(
        T,
        e14["failed"].as_array().is_some_and(Vec::is_empty),
        "#14 landed on Vulcanus: {e14}"
    );
    let label = m(server, "local r = storage.engineers[14] rcon.print(helpers.table_to_json({label = r.label ~= nil and r.label.valid, surface = r.label and r.label.valid and r.label.surface.name, marker = r.marker ~= nil and r.marker.valid}))").await?;
    check!(
        T,
        label["label"] == json!(true)
            && label["surface"] == json!("vulcanus")
            && label["marker"] == json!(true),
        "the name above its head and its map marker are back on the new planet: {label}"
    );
    // (The mod's storage: the scenario's has no claims whatever the mod does.)
    let claims = m(server, "local n = 0 for _ in pairs(storage.ship_claims or {}) do n = n + 1 end rcon.print(helpers.table_to_json({n = n}))").await?;
    check_eq!(
        T,
        claims["n"],
        json!(0),
        "both trips done, no ship is still claimed"
    );

    // ---- A death on the platform during a trip: one death, nothing left on the ship, and it comes back on the planet the ship orbits.
    let before_deaths = events(server, 15, "engineer_died").await?.len();
    ok_call(server, 15, "travel", json!({"to": "nauvis", "fly": true})).await?;
    server
        .until("a stop for #15", 120.0, async || {
            let r = schedule(server).await?;
            Ok((r["records"]
                .as_array()
                .is_some_and(|r| r.iter().any(|x| x[1] == json!("temp"))))
            .then_some(()))
        })
        .await?;
    m(
        server,
        "storage.engineers[15].entity.die() rcon.print('{}')",
    )
    .await?;
    server
        .until("the death to be told", 60.0, async || {
            Ok((events(server, 15, "engineer_died").await?.len() > before_deaths).then_some(()))
        })
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    check_eq!(
        T,
        events(server, 15, "engineer_died").await?.len(),
        before_deaths + 1,
        "told once: the sweep doesn't report a second death"
    );
    let after_death = schedule(server).await?;
    check!(
        T,
        after_death["records"]
            .as_array()
            .is_some_and(|r| r.iter().all(|x| x[1] != json!("temp"))),
        "no stop of #15's is left on the ship: {after_death}"
    );
    let state15 = m(server, "local r = storage.engineers[15] rcon.print(helpers.table_to_json({travel = r.travel ~= nil, died_on = r.died_on}))").await?;
    check!(
        T,
        state15["travel"] == json!(false),
        "the trip is over: {state15}"
    );
    let respawned = m(
        server,
        "local r = storage.engineers[15] mod('engineer').respawn({force = game.forces.player, color = {1, 1, 1}, surface = game.surfaces[1]}, r) rcon.print(helpers.table_to_json({surface = r.entity.surface.name}))",
    )
    .await?;
    check_eq!(
        T,
        respawned["surface"].clone(),
        json!("nauvis"),
        "it comes back on a planet (the one the ship orbits, else Nauvis), not on the platform"
    );
    m(
        server,
        "local W = mod('where') W.owner_player = W.real_owner_player rcon.print('{}')",
    )
    .await?;
    Ok(())
}
