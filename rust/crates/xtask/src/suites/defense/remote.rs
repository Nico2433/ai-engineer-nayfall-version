use super::*;

/// Remote driving (0.2.80): the vehicles a player could drive from the map (`allow_remote_driving`) are sent to a point by the engineer
/// without getting in. `CASE=remote-engine` shows what the engine does for an empty car or tank driven by script (the facts the design
/// stands on), `CASE=remote` the tool on flat ground with a fixture mod (a flagged car, an unflagged tank and spidertron), and
/// `CASE=remote-mods` the owner's modded vehicles (needs FACTORIO_MODS).

/// What the engine does for a car or tank nobody sits in, driven by script. Found by the first version of `CASE=remote-engine`, kept as the
/// regression for the design: `riding_state` written once on an empty car stays and moves it like a driven one (no hidden driver),
/// without fuel it stands, and `shooting_state` of a car or tank fails ("Entity is not character"), its guns not firing by themselves.
pub(super) async fn remote_engine(server: &Server) -> R<()> {
    server.lua(&flat(100, true)).await?;
    server.mod_lua("game.speed=1 local s=game.surfaces[1] for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end rcon.print(1)").await?;
    // car_once: riding_state written once; car_each: every tick; car_dry: every tick, no fuel; tank_each: every tick.
    server.mod_lua(
        "local s=game.surfaces[1] storage.p={log={}} \
         local function mk(n,x,fuel) local c=s.create_entity{name=n,position={x,0},force='player'} if fuel then c.insert{name='coal',count=20} end return c end \
         storage.p.v={car_once=mk('car',-30,true), car_each=mk('car',-20,true), car_dry=mk('car',-10,false), tank_each=mk('tank',0,true)} \
         storage.p.y0={} for k,c in pairs(storage.p.v) do storage.p.y0[k]=c.position.y end \
         storage.p.go={acceleration=defines.riding.acceleration.accelerating,direction=defines.riding.direction.straight} \
         storage.p.v.car_once.riding_state=storage.p.go rcon.print(1)",
    ).await?;
    server.mod_lua(
        "script.on_nth_tick(1,function() local p=storage.p if not p or not p.v then return end \
         for _,k in ipairs({'car_each','car_dry','tank_each'}) do local c=p.v[k] if c.valid then c.riding_state=p.go end end \
         local t=game.tick-(p.t0 or game.tick) if not p.t0 then p.t0=game.tick end \
         if t==1 or t==5 or t==30 or t==90 or t==180 then local row={t=t} for k,c in pairs(p.v) do row[k]=string.format('%.3f/%.3f/%s',p.y0[k]-c.position.y,c.speed,tostring(c.riding_state.acceleration)) end p.log[#p.log+1]=row end end) rcon.print(1)",
    ).await?;
    server
        .until("200 ticks", 60.0, async || {
            Ok(
                (num_mod(server, "rcon.print(game.tick-(storage.p.t0 or game.tick))").await?
                    >= 185.0)
                    .then_some(()),
            )
        })
        .await?;
    let log = server
        .mod_lua("rcon.print(serpent.line(storage.p.log))")
        .await?;
    println!(
        "remote-engine, riding_state (tiles north / speed / read-back acceleration) at ticks 1, 5, 30, 90, 180: {log}"
    );
    async fn moved(server: &Server, k: &str) -> R<Value> {
        let code = format!(
            "local p=storage.p local c=p.v.{k} rcon.print(helpers.table_to_json({{north=p.y0.{k}-c.position.y,speed=c.speed,state=c.riding_state.acceleration}}))"
        );
        server.mod_lua_json(&code).await
    }
    let once = moved(server, "car_once").await?;
    let each = moved(server, "car_each").await?;
    let dry = moved(server, "car_dry").await?;
    let tank = moved(server, "tank_each").await?;
    check!(
        "defense/remote-engine",
        once["north"].as_f64().unwrap_or(0.0) > 15.0 && once["state"] == json!(1),
        "an empty car given riding_state once keeps it and drives off (it ran 18 tiles in 90 ticks, as the one set every tick; the world stops it later): {once}"
    );
    check!(
        "defense/remote-engine",
        each["north"].as_f64().unwrap_or(0.0) > 40.0,
        "set every tick it moves too: {each}"
    );
    check!(
        "defense/remote-engine",
        tank["north"].as_f64().unwrap_or(0.0) > 15.0,
        "an empty tank moves: {tank}"
    );
    check!(
        "defense/remote-engine",
        dry["north"].as_f64().unwrap_or(1.0).abs() < 0.01,
        "with no fuel it stays where it is: {dry}"
    );
    // Guns: a tank with shells and a biter standing 12 tiles off, the tank not moving.
    server.mod_lua(
        "local s=game.surfaces[1] local p=storage.p local t=p.v.tank_each p.v=nil p.tank=t \
         local inv=t.get_inventory(defines.inventory.car_ammo) local a=inv.insert{name='cannon-shell',count=10} local b=inv.insert{name='firearm-magazine',count=20} \
         local u=s.create_entity{name='small-biter',position={t.position.x+12,t.position.y},force='enemy'} u.commandable.set_command{type=defines.command.stop} p.biter=u \
         p.ammo0=inv.get_item_count() p.hp0=u.health p.t1=game.tick rcon.print(1)",
    ).await?;
    server.mod_lua(
        "script.on_nth_tick(1,function() local p=storage.p if not p or not p.tank or not p.tank.valid then return end \
         p.tank.riding_state={acceleration=defines.riding.acceleration.nothing,direction=defines.riding.direction.straight} \
         if p.biter.valid and not p.err then local ok,err=pcall(function() p.tank.shooting_state={state=defines.shooting.shooting_selected,position=p.biter.position} end) if not ok then p.err=tostring(err) end end end) rcon.print(1)",
    ).await?;
    server
        .until("300 ticks", 60.0, async || {
            Ok(
                (num_mod(server, "rcon.print(game.tick-storage.p.t1)").await? >= 300.0)
                    .then_some(()),
            )
        })
        .await?;
    let g = server.mod_lua_json(
        "local p=storage.p local inv=p.tank.get_inventory(defines.inventory.car_ammo) rcon.print(helpers.table_to_json({write=p.err or 'accepted', before=p.ammo0, after=inv.get_item_count(), hp=(p.biter.valid and p.biter.health or 0), hp0=p.hp0}))",
    ).await?;
    println!("remote-engine, guns of a tank nobody sits in: {g}");
    check!(
        "defense/remote-engine",
        g["write"]
            .as_str()
            .is_some_and(|w| w.contains("not character")),
        "shooting_state of a vehicle can't be written (only a character's): {g}"
    );
    check!(
        "defense/remote-engine",
        g["before"] == g["after"] && g["hp"] == g["hp0"],
        "and an empty tank's guns don't fire by themselves: {g}"
    );
    Ok(())
}

/// The fixture: a car with `allow_remote_driving`, a tank and a spidertron that say it is off (a mod's choice) - what the owner's
/// modpack has in several shapes, without needing it.
pub(super) fn remote_fixture_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"remote-fixture","version":"0.0.1","title":"remote driving fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local car = table.deepcopy(data.raw.car.car)
car.name = "aie-remote-car"
car.allow_remote_driving = true
local tank = table.deepcopy(data.raw.car.tank)
tank.name = "aie-plain-tank"
tank.allow_remote_driving = false
local spider = table.deepcopy(data.raw["spider-vehicle"].spidertron)
spider.name = "aie-plain-spider"
spider.allow_remote_driving = false
data:extend{car, tank, spider}
"#;
    (
        "remote-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// Waits for the next job to end and gives its event.
async fn ended(server: &Server, feed: &mut Feed, what: &str, secs: f64, before: usize) -> R<Value> {
    feed.until(server, what, secs, |f| {
        f.count("job_done") + f.count("job_failed") > before
    })
    .await?;
    Ok(feed
        .events
        .iter()
        .rev()
        .find(|e| matches!(e["kind"].as_str(), Some("job_done" | "job_failed")))
        .cloned()
        .unwrap_or_default())
}

fn jobs_so_far(feed: &Feed) -> usize {
    feed.count("job_done") + feed.count("job_failed")
}

const SCRUB: &str = "local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force={'enemy','player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
    local t={} for x=-160,40 do for y=-90,90 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) \
    local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.clear_items_inside() e.teleport({0,0}) e.insert{name='coal',count=20} rcon.print(1)";

pub(super) async fn remote(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-remote"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.speed=5 rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;

    // The accessor reads the published flag: base tank and spidertron yes, base car no, the fixture's three as built.
    let flags = server
        .mod_lua("local u=mod('util') local o={} for _,n in ipairs({'tank','spidertron','car','aie-remote-car','aie-plain-tank','aie-plain-spider'}) do o[#o+1]=n..'='..tostring(u.remote_driving(n)) end rcon.print(table.concat(o,' '))")
        .await?;
    println!("remote_driving: {flags}");
    check_eq!(
        "defense/remote",
        flags.trim(),
        "tank=true spidertron=true car=false aie-remote-car=true aie-plain-tank=false aie-plain-spider=false",
        "the published flag"
    );

    // 1. A tank 134 tiles away with a lake between: called to the engineer by remote, round the lake; nobody gets in, the engineer stays put.
    server.lua(SCRUB).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local t={{}} for x=-80,-70 do for y=-70,70 do t[#t+1]={{name='water',position={{x,y}}}} end end s.set_tiles(t) \
             local k=s.create_entity{{name='tank',position={{-130,0}},force='player'}} k.insert{{name='coal',count=30}} storage.rt=k rcon.print(k.valid)"
        ))
        .await?;
    let before = jobs_so_far(&feed);
    let started = tool(&feed, "drive", json!({"here": true, "vehicle": "tank"})).await?;
    println!("remote tank: {started}");
    check!(
        "defense/remote",
        started["started"]
            .as_str()
            .is_some_and(|s| s.contains("by remote")),
        "a tank with remote driving is sent by remote without asking: {started}"
    );
    let ev = ended(
        server,
        &mut feed,
        "the tank called round the lake",
        400.0,
        before,
    )
    .await?;
    println!("remote tank ended: {}", ev["data"]);
    check_eq!(
        "defense/remote",
        ev["kind"],
        json!("job_done"),
        "the tank arrived: {ev}"
    );
    let p = server
        .lua_json(&format!(
            "local e={E} local k=storage.rt rcon.print(helpers.table_to_json({{kx=k.position.x,ky=k.position.y,ex=e.position.x,ey=e.position.y,in_it=(e.vehicle~=nil),driver=(k.get_driver()~=nil)}}))"
        ))
        .await?;
    let d = ((p["kx"].as_f64().unwrap_or(-99.0) - 4.0).powi(2)
        + p["ky"].as_f64().unwrap_or(99.0).powi(2))
    .sqrt();
    check!(
        "defense/remote",
        d <= 8.0,
        "the tank stands {d:.1} tiles from the engineer: {p}"
    );
    check!(
        "defense/remote",
        p["kx"].as_f64().unwrap_or(-99.0) > -70.0,
        "it came round the lake (it can't cross it): {p}"
    );
    check!(
        "defense/remote",
        p["in_it"] == json!(false)
            && p["driver"] == json!(false)
            && p["ex"].as_f64().unwrap_or(9.0).abs() < 1.0,
        "nobody was in it and the engineer never moved: {p}"
    );
    check!(
        "defense/remote",
        ev["data"]["result"]["by"]
            .as_str()
            .is_some_and(|b| b.starts_with("remote")),
        "the result says it went by remote: {ev}"
    );

    // 2. The base car has no remote driving: remote is refused saying so, and without it the engineer gets in and drives (as before).
    server.lua(SCRUB).await?;
    server.lua("local k=game.surfaces[1].create_entity{name='car',position={-40,0},force='player'} k.insert{name='coal',count=20} storage.rt=k rcon.print(1)").await?;
    let refused = tool(
        &feed,
        "drive",
        json!({"remote": true, "here": true, "vehicle": "car"}),
    )
    .await;
    println!("remote car: {refused:?}");
    check!(
        "defense/remote",
        refused
            .as_ref()
            .is_err_and(|m| m.contains("doesn't allow remote driving")),
        "the car is refused by remote, truthfully: {refused:?}"
    );
    let before = jobs_so_far(&feed);
    let started = tool(&feed, "drive", json!({"x": 40, "y": 30, "vehicle": "car"})).await?;
    check!(
        "defense/remote",
        started["started"]
            .as_str()
            .is_some_and(|s| s.starts_with("driving the car")),
        "without remote the engineer drives it from the seat: {started}"
    );
    let ev = ended(
        server,
        &mut feed,
        "the car driven from the seat",
        300.0,
        before,
    )
    .await?;
    check_eq!(
        "defense/remote",
        ev["kind"],
        json!("job_done"),
        "the car drive finished: {ev}"
    );
    let q = server
        .lua_json(&format!("local e={E} local k=storage.rt rcon.print(helpers.table_to_json({{kx=k.position.x,ky=k.position.y,ex=e.position.x,ey=e.position.y}}))"))
        .await?;
    check!(
        "defense/remote",
        (q["kx"].as_f64().unwrap_or(0.0) - 40.0).abs() < 6.0
            && (q["ex"].as_f64().unwrap_or(0.0) - 40.0).abs() < 8.0,
        "the engineer rode it to the point and got out there: {q}"
    );

    // 3. No fuel: refused by remote (nobody there to fuel it); without remote the seat's own check says the same.
    server.lua(SCRUB).await?;
    server.lua("local k=game.surfaces[1].create_entity{name='tank',position={-60,0},force='player'} storage.rt=k rcon.print(1)").await?;
    let r1 = tool(
        &feed,
        "drive",
        json!({"remote": true, "here": true, "vehicle": "tank"}),
    )
    .await;
    println!("remote no fuel: {r1:?}");
    check!(
        "defense/remote",
        r1.as_ref().is_err_and(|m| m.contains("no fuel")),
        "no fuel: refused by remote: {r1:?}"
    );
    server
        .lua(&format!("local e={E} e.clear_items_inside() rcon.print(1)"))
        .await?;
    let r2 = tool(&feed, "drive", json!({"here": true, "vehicle": "tank"})).await;
    check!(
        "defense/remote",
        r2.as_ref().is_err_and(|m| m.contains("no fuel")),
        "and from the seat with none carried: {r2:?}"
    );

    // 4. Someone in it: refused.
    server.lua(SCRUB).await?;
    server
        .lua("local s=game.surfaces[1] local k=s.create_entity{name='tank',position={-60,0},force='player'} k.insert{name='coal',count=20} \
              local c=s.create_entity{name='character',position={-57,0},force='player'} k.set_driver(c) storage.rt=k rcon.print(k.get_driver()~=nil)")
        .await?;
    let r = tool(
        &feed,
        "drive",
        json!({"remote": true, "here": true, "vehicle": "tank"}),
    )
    .await;
    println!("remote occupied: {r:?}");
    check!(
        "defense/remote",
        r.as_ref()
            .is_err_and(|m| m.contains("is taken: a character sits in it")),
        "an occupied tank is refused: {r:?}"
    );
    server
        .lua(
            "local k=storage.rt local c=k.get_driver() k.set_driver(nil) c.destroy() rcon.print(1)",
        )
        .await?;

    // 5. Enemies' reach on the way: a worm beside the straight way refuses it (nobody in the tank to flee), the tank stays where it is.
    server.lua(SCRUB).await?;
    server
        .lua("local s=game.surfaces[1] local k=s.create_entity{name='tank',position={-100,0},force='player'} k.insert{name='coal',count=20} storage.rt=k \
              s.create_entity{name='big-worm-turret',position={-50,6},force='enemy'} rcon.print(1)")
        .await?;
    let r = tool(
        &feed,
        "drive",
        json!({"remote": true, "here": true, "vehicle": "tank"}),
    )
    .await;
    println!("remote past a worm: {r:?}");
    check!(
        "defense/remote",
        r.as_ref()
            .is_err_and(|m| m.contains("Not sending") && m.contains("too dangerous")),
        "enemies' reach on the way refuses the remote: {r:?}"
    );
    check!(
        "defense/remote",
        num(server, "rcon.print(storage.rt.position.x)").await? < -99.0,
        "the tank didn't move"
    );

    // 6. A mod's vehicle: flagged car goes by remote; unflagged tank and spidertron are not sent (the engineer gets in), remote true is refused.
    server.lua(SCRUB).await?;
    server
        .lua("local s=game.surfaces[1] for _,n in ipairs({'aie-remote-car','aie-plain-tank','aie-plain-spider'}) do local k=s.create_entity{name=n,position={-50,({['aie-remote-car']=0,['aie-plain-tank']=20,['aie-plain-spider']=-20})[n]},force='player'} if k.get_fuel_inventory() then k.insert{name='coal',count=20} end end rcon.print(1)")
        .await?;
    for (name, flagged) in [
        ("aie-remote-car", true),
        ("aie-plain-tank", false),
        ("aie-plain-spider", false),
    ] {
        let r = tool(
            &feed,
            "drive",
            json!({"remote": true, "here": true, "vehicle": name}),
        )
        .await;
        if flagged {
            check!(
                "defense/remote",
                r.as_ref().is_ok_and(|v| v["started"]
                    .as_str()
                    .is_some_and(|s| s.contains("by remote"))),
                "{name} (flag on) goes by remote: {r:?}"
            );
        } else {
            check!(
                "defense/remote",
                r.as_ref()
                    .is_err_and(|m| m.contains("doesn't allow remote driving")),
                "{name} (flag off) is not sent by remote: {r:?}"
            );
        }
        tool(&feed, "stop", json!({})).await?;
        let started = tool(&feed, "drive", json!({"here": true, "vehicle": name})).await?;
        let text = started["started"].as_str().unwrap_or("").to_string();
        check!(
            "defense/remote",
            text.contains("by remote") == flagged,
            "{name} by default: {} ({text})",
            if flagged {
                "by remote"
            } else {
                "from the seat"
            }
        );
        tool(&feed, "stop", json!({})).await?;
    }

    // 7. Stopping a trip stops the car (an empty car keeps its last riding_state otherwise).
    server.lua(SCRUB).await?;
    server.lua("local k=game.surfaces[1].create_entity{name='tank',position={-120,0},force='player'} k.insert{name='coal',count=30} storage.rt=k rcon.print(1)").await?;
    tool(&feed, "drive", json!({"here": true, "vehicle": "tank"})).await?;
    server
        .until("the tank under way", 60.0, async || {
            Ok((num(server, "rcon.print(math.abs(storage.rt.speed))").await? > 0.08).then_some(()))
        })
        .await?;
    tool(&feed, "stop", json!({})).await?;
    server
        .until("the tank stopped", 60.0, async || {
            Ok(
                (num(server, "rcon.print(math.abs(storage.rt.speed))").await? < 0.005)
                    .then_some(()),
            )
        })
        .await?;
    check!(
        "defense/remote",
        num(server, "rcon.print(storage.rt.position.x)").await? < -4.0,
        "it stopped on the way, not at the end"
    );

    // 7b. Someone gets in mid-trip: the job fails saying so and the tank stops. Fuel runs out mid-trip: the same.
    server.lua(SCRUB).await?;
    server.lua("local k=game.surfaces[1].create_entity{name='tank',position={-120,0},force='player'} k.insert{name='coal',count=30} storage.rt=k rcon.print(1)").await?;
    let before = jobs_so_far(&feed);
    tool(&feed, "drive", json!({"here": true, "vehicle": "tank"})).await?;
    server
        .until("the tank under way", 60.0, async || {
            Ok((num(server, "rcon.print(math.abs(storage.rt.speed))").await? > 0.08).then_some(()))
        })
        .await?;
    server.lua("local k=storage.rt local c=k.surface.create_entity{name='character',position={k.position.x+4,k.position.y},force='player'} k.set_driver(c) storage.stray=c rcon.print(1)").await?;
    let ev = ended(server, &mut feed, "someone getting in", 60.0, before).await?;
    check!(
        "defense/remote",
        ev["kind"] == json!("job_failed")
            && ev["data"]["reason"]
                .as_str()
                .is_some_and(|r| r.contains("got into")),
        "someone getting into the tank fails the job saying so: {ev}"
    );
    server
        .until("the tank stopped", 60.0, async || {
            Ok(
                (num(server, "rcon.print(math.abs(storage.rt.speed))").await? < 0.005)
                    .then_some(()),
            )
        })
        .await?;
    server
        .lua("local k=storage.rt k.set_driver(nil) storage.stray.destroy() rcon.print(1)")
        .await?;
    server.lua(SCRUB).await?;
    server.lua("local k=game.surfaces[1].create_entity{name='tank',position={-120,0},force='player'} k.insert{name='coal',count=1} storage.rt=k rcon.print(1)").await?;
    let before = jobs_so_far(&feed);
    tool(&feed, "drive", json!({"here": true, "vehicle": "tank"})).await?;
    let ev = ended(server, &mut feed, "the fuel running out", 200.0, before).await?;
    check!(
        "defense/remote",
        ev["kind"] == json!("job_failed")
            && ev["data"]["reason"]
                .as_str()
                .is_some_and(|r| r.contains("ran out of fuel")),
        "fuel running out mid-trip fails the job saying so: {ev}"
    );
    server
        .until("the tank stopped", 60.0, async || {
            Ok(
                (num(server, "rcon.print(math.abs(storage.rt.speed))").await? < 0.005)
                    .then_some(()),
            )
        })
        .await?;

    // 7c. The engineer attacked during a remote trip: the job is set aside, the tank stops, the trip resumes and ends.
    server.lua(SCRUB).await?;
    server.lua("local k=game.surfaces[1].create_entity{name='tank',position={-100,0},force='player'} k.insert{name='coal',count=30} storage.rt=k rcon.print(1)").await?;
    let before = jobs_so_far(&feed);
    tool(&feed, "drive", json!({"here": true, "vehicle": "tank"})).await?;
    server
        .until("the tank under way", 60.0, async || {
            Ok((num(server, "rcon.print(math.abs(storage.rt.speed))").await? > 0.08).then_some(()))
        })
        .await?;
    server.mod_lua(&format!("local e={E} local s=e.surface local b=s.create_entity{{name='small-biter',position={{e.position.x+6,e.position.y}},force='enemy'}} b.commandable.set_command{{type=defines.command.stop}} storage.biter=b e.damage(1,b.force,'physical',b) rcon.print(1)")).await?;
    server
        .until("the tank stopped while aside", 60.0, async || {
            Ok(
                (num(server, "rcon.print(math.abs(storage.rt.speed))").await? < 0.005)
                    .then_some(()),
            )
        })
        .await?;
    check!("defense/remote", num_mod(server, "rcon.print(storage.engineers[0].job and storage.engineers[0].job.kind=='evade' and 1 or 0)").await? == 1.0, "the engineer's job was set aside for an evade");
    let x0 = num(server, "rcon.print(storage.rt.position.x)").await?;
    server
        .mod_lua("storage.biter.destroy() rcon.print(1)")
        .await?;
    let ev = ended(server, &mut feed, "the trip resumed", 400.0, before).await?;
    check!(
        "defense/remote",
        ev["kind"] == json!("job_done")
            && num(server, "rcon.print(storage.rt.position.x)").await? > x0 + 5.0,
        "the trip resumed after the attack and ended: {ev}"
    );

    // 7d. A ride step that times out while the tank is being called lets the tank go.
    server.lua(SCRUB).await?;
    server.lua("local k=game.surfaces[1].create_entity{name='tank',position={-120,0},force='player'} k.insert{name='coal',count=30} storage.rt=k rcon.print(1)").await?;
    modl(server, "local r=storage.engineers[0] mod('jobs').start(r,'steps',{steps={{action='ride',x=60,y=60,vehicle='tank'}},tolerant=true}) rcon.print(1)").await?;
    server
        .until("the tank being called", 60.0, async || {
            Ok((num(server, "rcon.print(math.abs(storage.rt.speed))").await? > 0.08).then_some(()))
        })
        .await?;
    modl(server, "local r=storage.engineers[0] r.job.watched=r.job.index r.job.watched_since=game.tick-11000 rcon.print(1)").await?;
    server
        .until("the tank let go", 60.0, async || {
            Ok(
                (num(server, "rcon.print(math.abs(storage.rt.speed))").await? < 0.005)
                    .then_some(()),
            )
        })
        .await?;
    modl(
        server,
        "local r=storage.engineers[0] mod('jobs').cancel(r) rcon.print(1)",
    )
    .await?;

    // 7e. The engineer on foot in the way of the car: it doesn't run into it.
    server.lua(SCRUB).await?;
    server.lua(&format!("local e={E} e.teleport({{-40,0}}) local k=game.surfaces[1].create_entity{{name='tank',position={{-110,0}},force='player'}} k.insert{{name='coal',count=30}} storage.rt=k rcon.print(1)")).await?;
    server.mod_lua("storage.near=99 storage.rt=game.surfaces[1].find_entities_filtered{name='tank'}[1] rcon.print(1)").await?;
    server.mod_lua(&format!("script.on_nth_tick(5,function() local k=storage.rt if not (k and k.valid) then return end local e={E} local d=math.sqrt((k.position.x-e.position.x)^2+(k.position.y-e.position.y)^2) if d<storage.near then storage.near=d end end) rcon.print(1)")).await?;
    tool(
        &feed,
        "drive",
        json!({"x": 0, "y": 0, "vehicle": "tank", "remote": true}),
    )
    .await?;
    let t = num_mod(server, "rcon.print(game.tick)").await?;
    server
        .until("a while by it", 60.0, async || {
            Ok((num_mod(server, "rcon.print(game.tick)").await? > t + 2400.0).then_some(()))
        })
        .await?;
    let near = num_mod(server, "rcon.print(storage.near)").await?;
    let hp = num(
        server,
        &format!("local e={E} rcon.print(e.health-e.max_health)"),
    )
    .await?;
    println!("engineer in the way: closest {near:.1} tiles, health change {hp}");
    check!(
        "defense/remote",
        hp >= 0.0 && near > 2.0,
        "the car stopped short of the engineer standing in its way (closest {near:.1}, health {hp})"
    );
    tool(&feed, "stop", json!({})).await?;

    // 8. The arm's ride: a tank 60 tiles away is brought to the engineer first (beats walking to it), then rides to the chests' spot; a
    // base car as far is not called (no remote driving): the ride finds none and the engineer walks.
    server.lua(SCRUB).await?;
    server
        .lua("local s=game.surfaces[1] local k=s.create_entity{name='tank',position={-60,0},force='player'} k.insert{name='coal',count=20} storage.rt=k \
              local c=s.create_entity{name='car',position={0,-60},force='player'} c.insert{name='coal',count=20} storage.rc=c rcon.print(1)")
        .await?;
    let ride = modl(server, "local r=storage.engineers[0] local D=mod('defense') local v=D.ride_vehicle(r,r.entity) local w=D.ride_vehicle(r,r.entity,'car') rcon.print((v and v.name or 'none')..' '..(w and w.name or 'none'))").await?;
    println!("ride_vehicle: {ride}");
    check_eq!(
        "defense/remote",
        ride.trim(),
        "tank none",
        "the ride takes the far tank (callable) and not the far car (it would have to be walked to)"
    );
    feed.poll().await?;
    let before = jobs_so_far(&feed);
    modl(server, "local r=storage.engineers[0] local J=mod('jobs') J.start(r,'ride',{x=60,y=60,vehicle='tank'}) rcon.print(1)").await?;
    server
        .until("the tank called to the engineer", 120.0, async || {
            Ok((num(server, "rcon.print(storage.rt.position.x)").await? > -50.0).then_some(()))
        })
        .await?;
    check!(
        "defense/remote",
        num(server, &format!("rcon.print({E}.vehicle==nil and 0 or 1)")).await? == 0.0,
        "the engineer waits on foot while it comes"
    );
    let ev = ended(server, &mut feed, "the ride", 400.0, before).await?;
    println!("ride ended: {}", ev["data"]);
    check_eq!(
        "defense/remote",
        ev["kind"],
        json!("job_done"),
        "the ride finished: {ev}"
    );
    let z = server.lua_json(&format!("local e={E} rcon.print(helpers.table_to_json({{x=e.position.x,y=e.position.y,in_it=(e.vehicle~=nil)}}))")).await?;
    check!(
        "defense/remote",
        (z["x"].as_f64().unwrap_or(0.0) - 60.0).abs() < 8.0
            && (z["y"].as_f64().unwrap_or(0.0) - 60.0).abs() < 8.0
            && z["in_it"] == json!(false),
        "it rode there and got out: {z}"
    );
    Ok(())
}

/// The owner's modded vehicles (FACTORIO_MODS): the AAI laser tank has `allow_remote_driving` and is called by remote; the chaingunner,
/// a car without it, is not.
pub(super) async fn remote_mods(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-remote-mods"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(120, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.speed=5 rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let flags = server
        .mod_lua("local u=mod('util') rcon.print(tostring(u.remote_driving('vehicle-laser-tank'))..' '..tostring(u.remote_driving('vehicle-chaingunner'))..' '..tostring(u.remote_driving('tank')))")
        .await?;
    println!("modded remote_driving (laser tank, chaingunner, base tank): {flags}");
    check_eq!(
        "defense/remote-mods",
        flags.trim(),
        "true false true",
        "the published flags of the modded vehicles"
    );
    server
        .lua("local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
              local k=s.create_entity{name='vehicle-laser-tank',position={-90,0},force='player'} k.insert{name='coal',count=30} storage.rt=k \
              local c=s.create_entity{name='vehicle-chaingunner',position={-90,30},force='player'} c.insert{name='coal',count=30} rcon.print(1)")
        .await?;
    let r = tool(
        &feed,
        "drive",
        json!({"remote": true, "here": true, "vehicle": "vehicle-chaingunner"}),
    )
    .await;
    check!(
        "defense/remote-mods",
        r.as_ref()
            .is_err_and(|m| m.contains("doesn't allow remote driving")),
        "the chaingunner is not sent by remote: {r:?}"
    );
    let before = jobs_so_far(&feed);
    let started = tool(
        &feed,
        "drive",
        json!({"here": true, "vehicle": "vehicle-laser-tank"}),
    )
    .await?;
    check!(
        "defense/remote-mods",
        started["started"]
            .as_str()
            .is_some_and(|s| s.contains("by remote")),
        "the laser tank goes by remote: {started}"
    );
    let ev = ended(server, &mut feed, "the laser tank called", 300.0, before).await?;
    println!("laser tank ended: {}", ev["data"]);
    check_eq!(
        "defense/remote-mods",
        ev["kind"],
        json!("job_done"),
        "the laser tank arrived: {ev}"
    );
    let d = num(server, &format!("local e={E} local k=storage.rt rcon.print(math.sqrt((k.position.x-e.position.x)^2+(k.position.y-e.position.y)^2))")).await?;
    check!(
        "defense/remote-mods",
        d <= 9.0,
        "it stands {d:.1} tiles from the engineer"
    );
    Ok(())
}
