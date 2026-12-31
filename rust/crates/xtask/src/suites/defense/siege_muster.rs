//! On the way to a siege's stand: what has it in sight and can't be met on foot has the turrets go up where it stands, and
//! its own gun is silent while nothing has. `CASE=siegemet,siegequiet,siegeworm`.

use super::*;

pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("siegemet") {
        // Near the nest (they count as the nest's), far from it (they don't), and with no turret left to put up.
        session
            .server(options(), async |s| met(s, "near", 165, true).await)
            .await?;
        session
            .server(options(), async |s| met(s, "far", 60, true).await)
            .await?;
        session
            .server(options(), async |s| met(s, "bare", 60, false).await)
            .await?;
        // A worm beside the way, reaching where it is met: it steps out of the reach and the turrets go up there.
        session
            .server(options(), async |s| met(s, "worm", 60, true).await)
            .await?;
    }
    if wanted("siegequiet") {
        session.server(options(), quiet).await?;
    }
    if wanted("siegeworm") {
        session.server(options(), felling).await?;
        session.server(options(), felling_nothing).await?;
        let mut o = options();
        o.fixture_mods = vec![fat_turret_mod()];
        session.server(o, ringed).await?;
        session.server(options(), short_of_it).await?;
        session
            .server(options(), async |s| taken_up(s, false, false).await)
            .await?;
        session
            .server(options(), async |s| taken_up(s, true, false).await)
            .await?;
        session
            .server(options(), async |s| taken_up(s, true, true).await)
            .await?;
        session.server(options(), closing).await?;
        session.server(options(), crowded).await?;
    }
    Ok(())
}

/// A rocket launcher alone, turrets in the pack, a nest 250 tiles east; the clear ordered and walked until `muster` past `x`.
async fn set_off(server: &Server, x: i32) -> R<(Feed, usize, usize)> {
    let mut feed = kitnext::world(server).await?;
    siege_guns::gear(server, 200, 0).await?;
    modl(server, "local e=storage.engineers[0].entity local s=e.surface \
        s.request_to_generate_chunks({140,0},8) s.force_generate_chunk_requests() \
        for _,v in pairs(s.find_entities_filtered{area={{-20,-90},{300,90}}}) do if v~=e then v.destroy() end end \
        local tiles={} for x=-20,300 do for y=-90,90 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) \
        e.get_inventory(defines.inventory.character_guns)[1].clear() \
        e.insert{name='gun-turret',count=10} e.insert{name='piercing-rounds-magazine',count=400} \
        for _,n in ipairs({{'small-worm-turret',250,0},{'biter-spawner',254,6},{'biter-spawner',254,-6}}) do s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end rcon.print(1)").await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    tool(&feed, "clear", json!({"x": 250, "y": 0})).await?;
    server.lua("game.speed=2 rcon.print(1)").await?;
    server
        .until("it musters", 120.0, async || {
            let at = modl(server, &format!("local e={E} local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.stage=='siege_muster' and e.position.x>{x}))")).await?;
            Ok((at.trim() == "true").then_some(()))
        })
        .await?;
    Ok((feed, done, failed))
}

const LOADED: &str = "local n=0 for _,t in ipairs(e.surface.find_entities_filtered{type='ammo-turret',force='player'}) do \
    if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>0 then n=n+1 end end ";

/// The nest is dead and a biter stands 30 tiles off: its turrets stay up until that is gone, or (`stays`) ten seconds.
/// `apart`: two more turrets, one to each side, farther from each other than its hands reach: one wait in all.
async fn taken_up(server: &Server, stays: bool, apart: bool) -> R<()> {
    let case = "defense/siegeworm";
    let (mut feed, done, failed) = set_off(server, 60).await?;
    let up = "local n=e.surface.count_entities_filtered{type='ammo-turret',force=e.force} ";
    server
        .until("the siege fires", 120.0, async || {
            let at = modl(server, &format!("local e={E} local j=storage.engineers[0].job \
                if not (j and j.stage=='siege_fire') then rcon.print('') return end \
                for _,t in ipairs(j.group) do if t.valid then t.destroy() end end \
                storage.wave=e.surface.create_entity{{name='medium-biter',position={{e.position.x+30,e.position.y}},force='enemy'}} \
                storage.wave.commandable.set_command{{type=defines.command.stop,distraction=defines.distraction.none}} storage.wave.destructible=false storage.dead=game.tick rcon.print('dead')")).await?;
            Ok((at.trim() == "dead").then_some(()))
        })
        .await?;
    if apart {
        modl(server, &format!("local e={E} local j=storage.engineers[0].job j.siege.stands={{}} j.turrets=j.turrets or {{}} \
            for _,side in ipairs({{-18,18}}) do local t=e.surface.create_entity{{name='gun-turret',position={{e.position.x,e.position.y+side}},force=e.force}} \
              j.turrets[#j.turrets+1]=t j.placed=j.placed+1 j.siege.stands[#j.siege.stands+1]={{at={{x=t.position.x,y=t.position.y}},turrets={{t}}}} end rcon.print(1)")).await?;
    }
    let count = format!("local e={E} {up} rcon.print(n..' '..(game.tick-storage.dead))");
    let mut early = String::new();
    let mut took = None;
    let begin = std::time::Instant::now();
    while took.is_none() && begin.elapsed().as_secs() < 60 {
        feed.poll().await?;
        let got = modl(server, &count).await?;
        let (n, ticks) = got.trim().split_once(' ').ok_or("no count")?;
        let ticks: u32 = ticks.parse().map_err(|_| "no tick")?;
        if !stays && early.is_empty() && ticks >= 240 {
            early = format!("{n} up at {ticks}");
            modl(server, "storage.wave.destroy() rcon.print(1)").await?;
        }
        if n == "0" {
            took = Some(ticks);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    println!(
        "{case}: taken up, stays {stays} apart {apart}: after {took:?}, {early:?}, ended {} {}",
        feed.count("job_done") > done,
        feed.count("job_failed") > failed
    );
    if apart {
        check!(
            case,
            took.is_some_and(|t| (590..1200).contains(&t)),
            "with turrets apart it waits for the wave once: {took:?}"
        );
    } else if stays {
        check!(
            case,
            took.is_some_and(|t| (590..900).contains(&t)),
            "with a wave that doesn't go, it takes them up after ten seconds: {took:?}"
        );
    } else {
        check!(
            case,
            !early.is_empty() && !early.starts_with('0') && took.is_some_and(|t| t < 560),
            "they stay up while the wave is near, and are taken up once it is gone: {early}, {took:?}"
        );
    }
    Ok(())
}

/// Five minutes on the nest is no reason to leave one that is still falling: the clock runs from the last one felled.
async fn felling(server: &Server) -> R<()> {
    let case = "defense/siegeworm";
    let (mut feed, done, failed) = set_off(server, 60).await?;
    server
        .until("the siege fires", 120.0, async || {
            let at = modl(server, "local j=storage.engineers[0].job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
                j.since=game.tick-5*60*60-1 rcon.print('old')").await?;
            Ok((at.trim() == "old").then_some(()))
        })
        .await?;
    server
        .until("the siege ends", 120.0, async || {
            feed.poll().await?;
            Ok((feed.count("job_done") > done || feed.count("job_failed") > failed).then_some(()))
        })
        .await?;
    let end = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    check!(
        case,
        end["nests_left"] == 0 && end["worms_left"] == 0,
        "five minutes in, with nests still falling, it goes on to the end: {end}"
    );
    Ok(())
}

/// Nothing falls: it gives up after two minutes, and says why.
async fn felling_nothing(server: &Server) -> R<()> {
    let case = "defense/siegeworm";
    let (mut feed, done, failed) = set_off(server, 60).await?;
    server
        .until("the siege fires", 120.0, async || {
            let at = modl(server, &format!("local e={E} local j=storage.engineers[0].job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
                for _,t in ipairs(j.all) do if t.valid then t.destructible=false end end e.insert{{name='rocket',count=800}} \
                storage.fired=game.tick game.speed=8 rcon.print('hard')")).await?;
            Ok((at.trim() == "hard").then_some(()))
        })
        .await?;
    server
        .until("the siege ends", 120.0, async || {
            feed.poll().await?;
            Ok((feed.count("job_done") > done || feed.count("job_failed") > failed).then_some(()))
        })
        .await?;
    let ticks: u32 = modl(server, "game.speed=1 rcon.print(game.tick-storage.fired)")
        .await?
        .trim()
        .parse()
        .map_err(|_| "no tick")?;
    let said = format!(
        "{:?} {:?}",
        feed.of("job_done")
            .last()
            .map(|e| e["data"]["result"]["stopped"].clone()),
        feed.of("job_failed")
            .last()
            .map(|e| e["data"]["reason"].clone())
    );
    println!("{case}: nothing felled, ended after {ticks}: {said}");
    check!(
        case,
        (7000..9500).contains(&ticks) && said.contains("didn't finish the nest in time"),
        "with nothing felled it gives up after two minutes and says why: {ticks} {said}"
    );
    Ok(())
}

/// A gun turret whose box leaves no body between two of them side by side.
fn fat_turret_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name": "fat-turret-fixture", "version": "1.0.0", "title": "Fat turret", "author": "test", "factorio_version": "2.1", "dependencies": ["base"]}"#;
    let data = "data.raw['ammo-turret']['gun-turret'].collision_box = {{-0.9, -0.9}, {0.9, 0.9}}";
    (
        "fat-turret-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// What is left is a tile past the gun's reach and its own turrets (mortars where a mod has them) stand all round it: no path,
/// and a straight step only presses into them. It takes one up, walks through and shoots.
async fn ringed(server: &Server) -> R<()> {
    let case = "defense/siegeworm";
    let (mut feed, done, failed) = set_off(server, 60).await?;
    server
        .until("the siege fires", 120.0, async || {
            let at = modl(server, "local r=storage.engineers[0] local e=r.entity local j=r.job local s=e.surface \
                if not (j and j.stage=='siege_fire') then rcon.print('') return end \
                for _,t in ipairs(j.group) do if t.valid then t.destroy() end end \
                for _,u in ipairs(s.find_entities_filtered{force='enemy',type='unit'}) do u.destroy() end \
                local x,y=math.floor(e.position.x)-8,math.floor(e.position.y) e.teleport({x,y}) \
                local n=s.create_entity{name='biter-spawner',position={x+j.plan.range+3,y},force='enemy'} \
                n.disabled_by_script=true j.group={n} j.all[#j.all+1]=n j.total=j.total+1 j.spawners=j.spawners+1 \
                local kind=prototypes.entity['mortar-turret'] and 'mortar-turret' or 'gun-turret' storage.ring={x=x,y=y} \
                for _,o in ipairs({{-2,-2},{0,-2},{2,-2},{-2,0},{2,0},{-2,2},{0,2},{2,2}}) do local t=s.create_entity{name=kind,position={x+o[1],y+o[2]},force=e.force} \
                  j.turrets[#j.turrets+1]=t j.placed=j.placed+1 end \
                storage.shut=game.tick rcon.print('shut')").await?;
            Ok((at.trim() == "shut").then_some(()))
        })
        .await?;
    let mut out = None;
    let begin = std::time::Instant::now();
    while out.is_none() && begin.elapsed().as_secs() < 40 {
        feed.poll().await?;
        let got = modl(server, &format!("local e={E} rcon.print(mod('util').distance(e.position,storage.ring)..' '..(game.tick-storage.shut))")).await?;
        let (far, ticks) = got.trim().split_once(' ').ok_or("no look")?;
        if far.parse::<f64>().map_err(|_| "no distance")? > 1.5 {
            out = Some(ticks.parse::<u32>().map_err(|_| "no tick")?);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    server
        .until("the siege ends", 120.0, async || {
            feed.poll().await?;
            Ok((feed.count("job_done") > done || feed.count("job_failed") > failed).then_some(()))
        })
        .await?;
    let end = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone())
        .unwrap_or_default();
    println!(
        "{case}: ringed, out after {out:?} ticks, nests left {}",
        end["nests_left"]
    );
    check!(
        case,
        out.is_some_and(|t| t < 200) && end["nests_left"] == 0,
        "shut in by its own turrets, it takes one up and goes on to shoot: {out:?} {end}"
    );
    Ok(())
}

/// Twenty-five medium biters 40 tiles off, sent at it.
async fn met(server: &Server, name: &str, x: i32, turrets: bool) -> R<()> {
    let case = "defense/siegemet";
    let (mut feed, done, failed) = set_off(server, x).await?;
    modl(server, "storage.worm=nil rcon.print(1)").await?;
    let bare = if turrets {
        ""
    } else {
        "e.remove_item{name='gun-turret',count=1000}"
    };
    if name == "worm" {
        modl(server, &format!("local e={E} storage.worm=e.surface.create_entity{{name='medium-worm-turret',position={{e.position.x+10,e.position.y+20}},force='enemy'}} rcon.print(1)")).await?;
    }
    let refused = modl(server, &format!("local e={E} local s=e.surface {bare} storage.met={{}} local all={{}} \
        local function add(i) local u=s.create_entity{{name='medium-biter',position={{e.position.x+40+(i%5),e.position.y-4+2*math.floor(i/5)}},force='enemy'}} \
          u.commandable.set_command{{type=defines.command.attack,target=e,distraction=defines.distraction.none}} all[#all+1]=u end \
        for i=0,24 do add(i) end \
        while mod('match').meets(storage.engineers[0],all,'together') and #all<60 do add(#all) end \
        rcon.print(tostring(not mod('match').meets(storage.engineers[0],all,'together')))")).await?;
    check!(
        case,
        refused.trim() == "true",
        "{name}: a group it can't meet on foot: {refused}"
    );
    let look = format!(
        "local e={E} if not e then rcon.print('{{\"dead\":true}}') return end local o=storage.met {LOADED} \
        if e and e.valid then o.low=math.min(o.low or 1e9,e.health) if e.health<e.max_health and not o.bitten then o.bitten=n end end \
        o.most=math.max(o.most or 0,n) local w=storage.worm \
        if w and w.valid then for _,t in ipairs(w.surface.find_entities_filtered{{type='ammo-turret',force='player',position=w.position,radius=w.prototype.attack_parameters.range}}) do o.reached=true end end \
        rcon.print(helpers.table_to_json{{bitten=o.bitten,most=o.most,low=o.low,reached=o.reached,dead=not (e and e.valid)}})"
    );
    let begin = std::time::Instant::now();
    let mut got = json!(null);
    while begin.elapsed().as_secs() < 200 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, &look).await?.trim()).map_err(|e| e.to_string())?;
        if got["dead"] == true || feed.count("job_done") > done || feed.count("job_failed") > failed
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    let end = feed.of("job_done")[done..]
        .last()
        .map_or(json!(null), |e| e["data"]["result"].clone());
    let notes: Vec<_> = feed
        .of("goal_note")
        .iter()
        .map(|e| e["data"]["result"].clone())
        .collect();
    println!(
        "{case} {name}: {got} {end} {notes:?} {:?}",
        &feed.of("job_failed")[failed..]
    );
    check!(case, got["dead"] == false, "{name}: alive: {got}");
    if name == "worm" {
        check!(
            case,
            got["reached"] != true,
            "{name}: no turret stands within the worm's reach: {got}"
        );
    }
    if turrets {
        check!(
            case,
            got["most"].as_u64() > Some(0) && got["bitten"].as_u64() != Some(0),
            "{name}: turrets up and loaded before the first bite: {got}"
        );
        check!(
            case,
            end["nests_left"] == 0 && end["worms_left"] == 0,
            "{name}: and the siege goes on to the end: {end}"
        );
    } else {
        check!(
            case,
            notes.iter().any(|n| n.to_string().contains("falling back")),
            "{name}: with no turret to put up it gets away: {notes:?}"
        );
    }
    Ok(())
}

/// What is left of the nest is a few tiles past the gun's reach, and a worm of no group of the order's reaches the spot
/// that closes on it: it doesn't walk there.
async fn closing(server: &Server) -> R<()> {
    let case = "defense/siegeworm";
    let (mut feed, done, failed) = set_off(server, 60).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    server
        .until("the siege fires", 120.0, async || {
            let at = modl(server, &format!("local e={E} local j=storage.engineers[0].job \
                if not (j and j.stage=='siege_fire') then rcon.print('') return end local s=e.surface \
                local ux,uy=j.first.x-e.position.x,j.first.y-e.position.y local d=math.sqrt(ux*ux+uy*uy) ux,uy=ux/d,uy/d \
                local function ahead(f,side) return {{e.position.x+ux*f-uy*side,e.position.y+uy*f+ux*side}} end \
                for _,t in ipairs(j.group) do if t.valid then t.destroy() end end \
                local n=s.create_entity{{name='biter-spawner',position=ahead(j.plan.range+5,0),force='enemy'}} \
                j.group={{n}} j.all[#j.all+1]=n j.total=j.total+1 j.spawners=j.spawners+1 \
                storage.worm=s.create_entity{{name='medium-worm-turret',position=ahead(33,6),force='enemy'}} storage.worm.destructible=false \
                storage.near=1e9 rcon.print('set')")).await?;
            Ok((at.trim() == "set").then_some(()))
        })
        .await?;
    let look = format!(
        "local e={E} local w=storage.worm if e and w.valid then storage.near=math.min(storage.near,mod('util').distance(e.position,w.position)) end \
        rcon.print(helpers.table_to_json{{near=storage.near,reach=w.valid and w.prototype.attack_parameters.range,low=e and e.health}})"
    );
    let begin = std::time::Instant::now();
    let mut got = json!(null);
    while begin.elapsed().as_secs() < 90 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, &look).await?.trim()).map_err(|e| e.to_string())?;
        if feed.count("job_done") > done || feed.count("job_failed") > failed {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    println!(
        "{case}: {got} {:?} {:?}",
        feed.of("job_done")
            .last()
            .map(|e| e["data"]["result"]["stopped"].clone()),
        &feed.of("job_failed")[failed..]
    );
    check!(
        case,
        got["near"].as_f64() > got["reach"].as_f64(),
        "it never stands within that worm's reach: {got}"
    );
    Ok(())
}

/// A nest with another group's worms all round it: no side has a stand out of their reach, and it is still taken from the
/// side it would have been.
async fn crowded(server: &Server) -> R<()> {
    let case = "defense/siegeworm";
    let _feed = kitnext::world(server).await?;
    siege_guns::gear(server, 200, 0).await?;
    let got = modl(server, &format!("local e={E} local s=e.surface \
        s.request_to_generate_chunks({{80,0}},4) s.force_generate_chunk_requests() \
        for _,v in pairs(s.find_entities_filtered{{area={{{{-20,-90}},{{180,90}}}}}}) do if v~=e then v.destroy() end end \
        local tiles={{}} for x=-20,180 do for y=-90,90 do tiles[#tiles+1]={{name='grass-1',position={{x,y}}}} end end s.set_tiles(tiles) \
        local nest=s.create_entity{{name='biter-spawner',position={{80,0}},force='enemy'}} \
        for i=0,5 do local a=math.rad(60*i) s.create_entity{{name='medium-worm-turret',position={{80+50*math.cos(a),50*math.sin(a)}},force='enemy'}} end \
        local p=mod('clear_siege_spot').positions(e,{{nest}},{{proto='gun-turret',range=36}}) \
        rcon.print(tostring(p~=nil and p.reached==true))")).await?;
    check!(
        case,
        got.trim() == "true",
        "a nest among another group's worms is still taken: {got}"
    );
    Ok(())
}

/// Walking away from a worm it stands near may start a few tiles toward it; standing out of its range, never into it.
async fn short_of_it(server: &Server) -> R<()> {
    let case = "defense/siegeworm";
    let _feed = kitnext::world(server).await?;
    let got = modl(server, "local e=storage.engineers[0].entity local s=e.surface e.teleport({0,0}) \
        local w=s.create_entity{name='medium-worm-turret',position={33.5,0},force='enemy'} local out={} \
        for _,d in ipairs({33.5,31,20}) do w.teleport({d,0}) local p={x=4,y=0} \
          out[#out+1]=tostring(mod('calm').may(e,p,'clear',{path={{x=0,y=0},p}}).go) end \
        rcon.print(table.concat(out,' '))").await?;
    check!(
        case,
        got.trim() == "false false true",
        "4 tiles nearer: not from 33.5 or 31 (range 30), and from 20, inside already, as before: {got}"
    );
    Ok(())
}

/// One big biter beside the way, within the rocket's reach and past its own notice: it isn't shot at.
async fn quiet(server: &Server) -> R<()> {
    let case = "defense/siegequiet";
    let (mut feed, _, failed) = set_off(server, 60).await?;
    modl(server, &format!("local e={E} local u=e.surface.create_entity{{name='big-biter',position={{e.position.x+24,e.position.y+34}},force='enemy'}} \
        u.commandable.set_command{{type=defines.command.stop,distraction=defines.distraction.none}} \
        storage.lone=u storage.had=e.get_item_count('rocket') rcon.print(1)")).await?;
    let look = format!(
        "local e={E} local u=storage.lone {LOADED} \
        if n==0 then storage.early=storage.had-e.get_item_count('rocket') storage.whole=u.valid and u.health==u.max_health end \
        rcon.print(helpers.table_to_json{{up=n,fired=storage.early or 0,whole=storage.whole,past=e.position.x}})"
    );
    let begin = std::time::Instant::now();
    let mut got = json!(null);
    while begin.elapsed().as_secs() < 120 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, &look).await?.trim()).map_err(|e| e.to_string())?;
        if got["up"].as_u64() > Some(0) || feed.count("job_failed") > failed {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    println!("{case}: {got} {:?}", &feed.of("job_failed")[failed..]);
    check!(
        case,
        got["up"].as_u64() > Some(0) && got["fired"] == 0 && got["whole"] == true,
        "no shot before the first turret stands: {got}"
    );
    Ok(())
}
