//! The corpse trip and the ways it takes, only read of before, played (0.3.0, step 0): each case ends in one word, as in
//! `clear_read`, whose list `clear_read.txt` keeps the wrong ones of both. Two tables are only printed, for their steps to judge:
//! `threeways` (where each of the three answers sends it) and `judges` (what the two judges of a way say of the same way).
//! `CASE=wayout,again,threeways,judges`.

use super::clear_ends::{say, until};
use super::clear_read::verdict;
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("wayout") {
        session.server(options(), way_out).await?;
    }
    if wanted("again") {
        session.server(options(), sent_again).await?;
    }
    if wanted("threeways") {
        session.server(options(), three_ways).await?;
    }
    if wanted("huntfar") {
        session.server(options(), hunt_far).await?;
    }
    if wanted("judges") {
        session.server(options(), judges).await?;
    }
    Ok(())
}

/// A hunt 500 tiles from home, hurt, with no turret and nobody on the way home: it gets away as far as a flight would, not home.
async fn hunt_far(server: &Server) -> R<()> {
    let case = "defense/huntfar";
    kitnext::world(server).await?;
    clean(server, 500, true).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface \
        e.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{name='firearm-magazine',count=50} \
        s.request_to_generate_chunks({256,0},10) s.force_generate_chunk_requests() local tiles={} for x=-40,579 do for y=-24,23 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) \
        for _,o in pairs(s.find_entities_filtered{area={{-40,-24},{580,24}}}) do if o~=e and o.valid then o.destroy() end end e.force.chart(s,{{-40,-24},{580,24}}) \
        for i=-1,1 do local u=s.create_entity{name='medium-biter',position={525,i*3},force='enemy'} u.disabled_by_script=true end \
        e.health=80 local j=mod('combat.clear_walk').hunt_job({x=525,y=0},3) j.kind='clear' r.job=j storage.set_out=game.tick rcon.print(1)").await?;
    let mut got = String::new();
    for _ in 0..150 {
        wait_ticks(server, 30).await?;
        got = say(server, "local r=storage.engineers[0] local j=r.job while j and j.kind~='clear' do j=j.aside end local e=r.entity \
            local ev=storage.events[#storage.events] rcon.print((j and 'going' or 'over')..' '..math.floor(500-e.position.x)..' '..math.floor((game.tick-storage.set_out)/60)..' '..(j and tostring(j.stage) or serpent.line(ev and ev.data,{comment=false}):sub(1,200)))").await?;
        if got.starts_with("over") {
            break;
        }
    }
    println!("table\thuntfar\t{got} (tiles toward home, seconds)");
    let tiles = got.split(' ').nth(1).and_then(|n| n.parse::<i64>().ok());
    check!(
        case,
        got.starts_with("over") && tiles.is_some_and(|t| t < 200),
        "the flight from a hunt ends when nobody is after it: {got} (tiles toward home, seconds)"
    );
    Ok(())
}

/// A corpse of its own with things in it at `x` on the way east, not to be gone for unasked.
async fn corpse_at(server: &Server, x: i32) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local s=game.surfaces[1] local c=s.create_entity{{name='character-corpse',position={{{x},0}},inventory_size=20}} \
         c.get_inventory(defines.inventory.character_corpse).insert{{name='iron-plate',count=400}} \
         local entry=mod('deaths').add_corpse(r,c) entry.next_check=game.tick+1000000000 storage.body=c rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// Three small biters that sleep where `x`, `y` say.
async fn sleepers(server: &Server, x: i32, y: i32) -> R<()> {
    modl(server, &format!(
        "local s=game.surfaces[1] storage.asleep={{}} for i=1,3 do local u=s.create_entity{{name='small-biter',position={{{x}+i,{y}}},force='enemy'}} u.disabled_by_script=true storage.asleep[i]=u end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// Bare: nothing on it or in it, so that it shoots at nobody and a new body is the same as the old.
const BARE: &str = "local e=storage.engineers[0].entity e.clear_items_inside() rcon.print(1)";

async fn way_out(server: &Server) -> R<()> {
    let case = "defense/wayout";
    let mut feed = kitnext::world(server).await?;
    modl(server, BARE).await?;
    corpse_at(server, 60).await?;
    // (Far enough that, woken, they aren't on it when it takes the corpse; near enough to be about it.)
    sleepers(server, 103, 0).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    tool(&feed, "recover_corpse", json!({})).await?;
    // Woken 3 s before it takes the corpse: its walk has 27 tiles to go to where a grab reaches.
    let (mut emptied, mut woke) = (None, None);
    let at = server
        .until("the trip is done", 90.0, async || {
            feed.poll().await?;
            if let Some(failed) = feed.of("job_failed").first() {
                return Err(format!("[{case}] scene: {}", failed["data"]["reason"]));
            }
            let done = !feed.of("job_done").is_empty();
            let now = say(server, "local e=storage.engineers[0].entity local c=storage.body \
                local full=c.valid and c.get_inventory(defines.inventory.character_corpse).get_item_count()>0 \
                rcon.print(game.tick..' '..(full and 1 or 0)..' '..math.floor(math.sqrt((e.position.x-60)^2+e.position.y^2)))").await?;
            let n: Vec<i64> = now.split(' ').filter_map(|w| w.parse().ok()).collect();
            check!(case, n.len() == 3, "scene: {now}");
            if woke.is_none() && n[2] <= 37 {
                modl(server, "local e=storage.engineers[0].entity for _,u in ipairs(storage.asleep) do if u.valid then u.disabled_by_script=false \
                    u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.by_enemy} end end rcon.print(1)").await?;
                woke = Some(n[0]);
            }
            if n[1] == 0 {
                emptied.get_or_insert(n[0]);
            }
            Ok((done && emptied.is_some()).then_some(n[2]))
        })
        .await?;
    let before: Option<i64> = woke.zip(emptied).map(|(w, e): (i64, i64)| e - w);
    check!(
        case,
        before.is_some_and(|t| t > 0),
        "scene: it didn't take the corpse after they woke: {before:?}"
    );
    println!(
        "wayout: {at} tiles from the corpse's place when it says done; they woke {before:?} ticks before it took it"
    );
    // (A grab is at reach, about 10 tiles; getting away is a walk of some forty.)
    verdict("wayout", if at < 15 { "beside it" } else { "away" }, "away")
}

async fn sent_again(server: &Server) -> R<()> {
    let case = "defense/again";
    let mut feed = kitnext::world(server).await?;
    modl(server, BARE).await?;
    corpse_at(server, 60).await?;
    sleepers(server, 28, 20).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let first = tool(&feed, "recover_corpse", json!({"x": 60, "y": 0})).await?;
    until(
        server,
        "it is on the way",
        30.0,
        "rcon.print(tostring(storage.engineers[0].entity.position.x>20))",
    )
    .await?;
    modl(server, "storage.engineers[0].entity.die() rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    modl(server, BARE).await?;
    let again = feed
        .game
        .tool("recover_corpse", json!({"x": 60, "y": 0}))
        .await?;
    println!(
        "again: first {first}; then {:?} {}",
        again.result, again.error
    );
    let word = if again.ok {
        "sent again"
    } else {
        check!(
            case,
            again.error.contains("died on that very trip"),
            "scene: refused for something else: {}",
            again.error
        );
        check!(
            case,
            again.error.contains("nothing it goes by has changed"),
            "nothing did: {}",
            again.error
        );
        "refused"
    };
    verdict("again", word, "refused")?;

    // The trip it starts by itself too: what it was judged by stays with that corpse.
    modl(server, "local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil for _,u in ipairs(storage.asleep) do u.destroy() end \
        storage.body.destroy() r.corpses={} r.entity.teleport({0,0}) rcon.print(1)").await?;
    corpse_at(server, 60).await?;
    modl(
        server,
        "storage.engineers[0].corpses[1].next_check=0 rcon.print(1)",
    )
    .await?;
    until(server, "it goes by itself", 30.0, "local r=storage.engineers[0] rcon.print(tostring(r.job~=nil and r.job.kind=='recover' and r.entity.position.x>20))").await?;
    modl(server, "storage.engineers[0].entity.die() rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    let kept = say(server, "local c=mod('deaths').find(storage.engineers[0],storage.body) rcon.print(tostring(c~=nil and c.tried~=nil))").await?;
    check!(
        case,
        kept == "true",
        "a trip by itself it died on isn't remembered: {kept}"
    );

    // That way was safe when it died on it; three biters are beside it now. The same body isn't gone again, one in armor is.
    // (Before the new body, as below: a way with nobody on it the mod sets out on by itself.)
    sleepers(server, 28, 20).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    modl(server, BARE).await?;
    let why = refused_as_died(&feed, "bare as it was").await?;
    check!(
        case,
        why.contains("it looked safe then and looks worse now (3 enemy units"),
        "it says what changed: {why}"
    );
    modl(
        server,
        "storage.engineers[0].entity.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} rcon.print(1)",
    )
    .await?;
    let armored = feed
        .game
        .tool("recover_corpse", json!({"x": 60, "y": 0}))
        .await?;
    check!(
        case,
        armored.ok,
        "in heavy armor it goes: {}",
        armored.error
    );

    // The same with a gun: what it had then is no more now.
    const ARMED: &str = "local e=storage.engineers[0].entity e.clear_items_inside() e.insert{name='submachine-gun'} e.insert{name='firearm-magazine',count=30} rcon.print(1)";
    modl(server, "local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil for _,u in ipairs(storage.asleep) do u.destroy() end r.entity.teleport({0,0}) r.corpses={} rcon.print(1)").await?;
    modl(server, ARMED).await?;
    modl(server, "local r=storage.engineers[0] r.corpses={} mod('deaths').add_corpse(r,storage.body).next_check=0 rcon.print(1)").await?;
    until(server, "it goes by itself, armed", 30.0, "local r=storage.engineers[0] rcon.print(tostring(r.job~=nil and r.job.kind=='recover' and r.entity.position.x>20))").await?;
    modl(server, "storage.engineers[0].entity.die() rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    // (Before the new body: a way with nobody on it the mod sets out on by itself, and that trip's figures would be the last ones.)
    sleepers(server, 28, 20).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    modl(server, ARMED).await?;
    refused_as_died(&feed, "with the same gun").await?;

    // And with fish: what heals isn't a stronger body because the way got longer under fire.
    const FISH: &str = "local e=storage.engineers[0].entity e.clear_items_inside() e.insert{name='raw-fish',count=5} rcon.print(1)";
    modl(server, "local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil for _,u in ipairs(storage.asleep) do u.destroy() end r.entity.teleport({0,0}) r.corpses={} rcon.print(1)").await?;
    modl(server, FISH).await?;
    modl(server, "local r=storage.engineers[0] r.corpses={} mod('deaths').add_corpse(r,storage.body).next_check=0 rcon.print(1)").await?;
    until(server, "it goes by itself, with fish", 30.0, "local r=storage.engineers[0] rcon.print(tostring(r.job~=nil and r.job.kind=='recover' and r.entity.position.x>20))").await?;
    modl(server, "storage.engineers[0].entity.die() rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    // (Before the new body: a way with nobody on it the mod sets out on by itself, and that trip's figures would be the last ones.)
    sleepers(server, 28, 20).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    modl(server, FISH).await?;
    refused_as_died(&feed, "with the same fish").await?;
    Ok(())
}

/// The order for the corpse at (60, 0) is refused for the trip it died on; the reason.
async fn refused_as_died(feed: &Feed, body: &str) -> R<String> {
    let order = feed
        .game
        .tool("recover_corpse", json!({"x": 60, "y": 0}))
        .await?;
    check!(
        "defense/again",
        !order.ok && order.error.contains("died on that very trip"),
        "{body}: it isn't gone again: {:?} {}",
        order.result,
        order.error
    );
    Ok(order.error)
}

/// Nothing but the engineer at `x`, whole, in its armor or none, with no job.
async fn clean(server: &Server, x: i32, armor: bool) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil r.defense={{kit_on=false}} local e=r.entity \
         for _,o in pairs(e.surface.find_entities_filtered{{}}) do if o~=e and o.valid then o.destroy() end end \
         e.clear_items_inside() e.teleport({{{x},0}}) e.health=e.max_health \
         if {armor} then e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// Where each of the three answers sends it from (40, 0), three small biters 12 tiles east of it, home at the spawn (0, 0): the
/// reaction's refuge (read off its job), a trip's (`knowledge/refuge.back`) and a clear that flees (read off its job). Tiles from where it
/// stands, east and south.
async fn three_ways(server: &Server) -> R<()> {
    kitnext::world(server).await?;
    let turret = |x: i32| {
        format!(
            "local t=s.create_entity{{name='gun-turret',position={{{x},0}},force=e.force}} t.insert{{name='firearm-magazine',count=20}} "
        )
    };
    let rows = [
        ("turret 30", turret(10)),
        ("turret 80", turret(-40)),
        ("turret 150", turret(-110)),
        ("turret behind them", turret(80)),
        (
            "turret past a worm",
            turret(-30)
                + "local w=s.create_entity{name='small-worm-turret',position={5,0},force='enemy'} w.disabled_by_script=true ",
        ),
        ("no turret", String::new()),
    ];
    println!("table\tthreeways\trow\treaction\ttrip\tclear");
    for (name, setup) in rows {
        clean(server, 40, true).await?;
        modl(server, &format!(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface {setup}\
             for i=-1,1 do local u=s.create_entity{{name='small-biter',position={{52,i}},force='enemy'}} u.disabled_by_script=true end \
             local p=mod('knowledge.refuge').back(e,{{x=0,y=0}}) \
             storage.trip_way=p.x-e.position.x storage.trip_way_y=p.y-e.position.y \
             r.job={{kind='evade',defense='evade',started=game.tick,last_seen=game.tick,stance='retreating',keep='retreating'}} rcon.print(1)"
        ))
        .await?;
        wait_ticks(server, 20).await?;
        let reaction = say(server, "local r=storage.engineers[0] local j=r.job local e=r.entity local p=j and j.refuge and j.refuge.at \
            rcon.print(j and p and (j.to..' ('..math.floor(p.x-40)..', '..math.floor(p.y)..')') or 'nothing')").await?;
        let trip = say(server, "rcon.print('('..math.floor(storage.trip_way)..', '..math.floor(storage.trip_way_y)..')')").await?;
        // A clear that flees: a hunt's job, hurt, with no spot of a plan (armed, or the hunt's own alarm ends it first).
        modl(server, "local r=storage.engineers[0] r.job=nil local e=r.entity e.teleport({40,0}) \
            e.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{name='firearm-magazine',count=50} \
            local j=mod('combat.clear_walk').hunt_job({x=60,y=0},3) j.kind,j.stage='clear','flee' r.job=j rcon.print(1)").await?;
        wait_ticks(server, 4).await?;
        let clear = say(
            server,
            "local j=storage.engineers[0].job local p=j and j.safe \
            rcon.print(p and ('('..math.floor(p.x-40)..', '..math.floor(p.y)..')') or ('nothing: '..(j and (j.kind..' '..tostring(j.stage)) or 'no job')..' '..serpent.line((storage.events[#storage.events] or {}).data)))",
        )
        .await?;
        println!("table\tthreeways\t{name}\t{reaction}\t{trip}\t{clear}");
        // (The clear flees to the turrets a flight would take, not 40 tiles away from whoever is near.)
        if name == "turret 80" {
            let x = clear
                .trim_start_matches('(')
                .split(',')
                .next()
                .unwrap_or("");
            check!(
                "defense/threeways",
                x.parse::<i64>().is_ok_and(|x| x <= -70),
                "a clear that flees goes to the turret 80 off: {clear}"
            );
        }
        // (Farther than 100 tiles is a refuge too.)
        if name == "turret 150" {
            let x = say(server, "rcon.print(math.floor(storage.trip_way))").await?;
            check!(
                "defense/threeways",
                x.trim().parse::<i64>().is_ok_and(|x| x <= -140),
                "a trip that turns back goes to the turret 150 off: {x}"
            );
        }
    }
    Ok(())
}

/// A corpse of its own at the way's end, and what each door answers now: `itself`, whether the look that starts a trip started one.
const DOORS: &str = "local c=s.create_entity{name='character-corpse',position=to,inventory_size=20} \
    c.get_inventory(defines.inventory.character_corpse).insert{name='iron-plate',count=400} \
    r.corpses,r.corpse_forgotten={},nil mod('stopped').let_go(r) mod('deaths').add_corpse(r,c) mod('corpse').tick() \
    local itself=(r.job and r.job.kind=='recover') and 'goes' or 'stays' mod('jobs').cancel(r) r.job=nil \
    local ok,said=pcall(mod('jobs').start,r,'recover',{x=60,y=0}) local order=not ok and 'refused' or said.warning and 'goes, said' or 'goes' \
    mod('jobs').cancel(r) r.job=nil \
    local C,words=mod('knowledge.calm'),{} \
    local function grave(line,w) if line then words[#words+1]=((line:find('may well kill me: ',1,true) and line:find('What would help: ',1,true)) and 1 or 0)..((w.damage>=0.75*w.pool) and 1 or 0) end end \
    if ok then grave(said.warning,C.may(e,to,'work',{back=true}).v) end \
    local asked=C.may(e,to,'order') if asked.go then grave(asked.words,C.may(e,to,'work').v) end";

/// What `danger.assess_route` and `calm.may` say of the same way, (0, 0) to (60, 0), with something beside it, for a bare body and
/// an armored one, and what each door to a corpse at its end answers. One table for whoever starts the trip: by itself it goes a
/// safe way with no unit within 50 of it; an order goes any way but a sure death, and says when it is a risky one.
async fn judges(server: &Server) -> R<()> {
    kitnext::world(server).await?;
    let nest = "local n=s.create_entity{name='biter-spawner',position={30,20},force='enemy'} n.disabled_by_script=true ";
    let worm = |y: i32| {
        format!(
            "local w=s.create_entity{{name='small-worm-turret',position={{30,{y}}},force='enemy'}} w.disabled_by_script=true "
        )
    };
    let biters = |n: u32, y: i32| {
        format!(
            "for i=1,{n} do local u=s.create_entity{{name='small-biter',position={{28+i%4,{y}-1+math.floor((i-1)/4)*0.5}},force='enemy'}} u.disabled_by_script=true end "
        )
    };
    let rows = [
        ("quiet nest 20 off", nest.to_string()),
        (
            "nest 20 off, 4 units out",
            format!("{nest}{}", biters(4, 16)),
        ),
        ("small worm 23 off", worm(23)),
        ("small worm 27 off", worm(27)),
        ("3 biters at 30", biters(3, 30)),
        ("3 biters at 45", biters(3, 45)),
        ("7 biters at 30", biters(7, 30)),
        ("12 biters at 30", biters(12, 30)),
        ("12 biters at 45", biters(12, 45)),
    ];
    let (mut wrong, mut grave) = (Vec::new(), 0);
    println!("table\tjudges\trow\tbody\tdanger\tcalm\titself\torder");
    for (name, setup) in &rows {
        for (body, armor) in [("bare", false), ("armored", true)] {
            clean(server, 0, armor).await?;
            let said = say(server, &format!(
                "local r=storage.engineers[0] local e=r.entity local s=e.surface {setup}\
                 local to={{x=60,y=0}} local a=mod('danger').assess_route(s,e.position,to,e.force) \
                 local there=mod('knowledge.calm').may(e,to,'work') local level,v=there.code or 'safe',there.v \
                 local back=mod('knowledge.calm').may(e,to,'work',{{back=true}}).code or 'safe' \
                 local units=s.count_entities_filtered{{force='enemy',type='unit',area={{{{-50,-50}},{{110,50}}}}}} {DOORS} \
                 rcon.print(a.level..'\\t'..level..(v and (' '..math.ceil(v.damage)..'/'..math.floor(v.pool)) or '')..'\\t'..itself..'\\t'..order..'\\t'..((back=='safe' and units==0) and 'goes' or 'stays')..'\\t'..(back=='death' and 'refused' or back=='risky' and 'goes, said' or 'goes')..'\\t'..table.concat(words,' '))"
            ))
            .await?;
            let cells: Vec<&str> = said.split('\t').collect();
            check!("defense/judges", cells.len() >= 6, "scene: {said}");
            // Each warning: whether it says it may well die there, and whether the way costs that much.
            for pair in cells.get(6).unwrap_or(&"").split_whitespace() {
                grave += usize::from(pair.ends_with('1'));
                if pair != "00" && pair != "11" {
                    wrong.push(format!(
                        "{name}, {body}: the warning is {pair} (said grave, is grave)"
                    ));
                }
            }
            println!("table\tjudges\t{name}\t{body}\t{}", cells[..4].join("\t"));
            for (door, got, want) in [
                ("by itself", cells[2], cells[4]),
                ("an order", cells[3], cells[5]),
            ] {
                if got != want {
                    wrong.push(format!("{name}, {body}: {door} {got}, not {want}"));
                }
            }
        }
    }
    check!(
        "defense/judges",
        grave > 0,
        "scene: no way costs three quarters"
    );
    check!("defense/judges", wrong.is_empty(), "{}", wrong.join("; "));
    Ok(())
}
