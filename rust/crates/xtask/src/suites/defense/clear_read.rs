//! What was only read of clearing and of the corpse trip, played (0.3.0, step 0). Each case ends in one word, printed
//! `read<TAB>case<TAB>word`; `clear_read.txt` keeps today's wrong ones, as `where_is_it.txt` does: a wrong word has its line there, a
//! right one must not. A scene that can't be made fails. Two tables are only printed, for their steps to judge: `threeways` (where
//! each of the three answers sends it) and `judges` (what the two judges of a way say of the same way).
//! `CASE=siegedepth,noround,heldfire,fallturrets,fallstay,huntsaid,wayout,again,threeways,judges`.

use super::clear_ends::{gun_only, say, until};
use super::siege_guns::gear;
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("siegedepth") {
        session.server(options(), siege_depth).await?;
    }
    if wanted("clearmaking") {
        session.server(options(), clear_making).await?;
    }
    if wanted("noround") {
        session.server(options(), no_round).await?;
    }
    if wanted("heldfire") {
        session.server(options(), held_fire).await?;
    }
    if wanted("fallturrets") {
        session.server(options(), fall_turrets).await?;
        session.server(options(), fall_won).await?;
        session.server(options(), fall_killed).await?;
    }
    if wanted("fallstay") {
        session.server(options(), fall_stay).await?;
        session.server(options(), fall_stopped).await?;
        session.server(options(), fall_death).await?;
    }
    if wanted("huntsaid") {
        session.server(options(), hunt_said).await?;
    }
    if wanted("wayout") {
        session.server(options(), way_out).await?;
    }
    if wanted("again") {
        session.server(options(), sent_again).await?;
    }
    if wanted("threeways") {
        session.server(options(), three_ways).await?;
    }
    if wanted("judges") {
        session.server(options(), judges).await?;
    }
    Ok(())
}

/// The word `case` ended in, against the `right` one and the list of those kept wrong.
fn verdict(case: &str, word: &str, right: &str) -> R<()> {
    println!("read\t{case}\t{word}");
    let kept = include_str!("clear_read.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.split_once('\t').filter(|(c, _)| *c == case))
        .map(|(_, w)| w);
    let label = format!("defense/{case}");
    if word == right {
        check!(
            &label,
            kept.is_none(),
            "right now ({word}): take its line out of clear_read.txt"
        );
    } else {
        check!(
            &label,
            kept == Some(word),
            "'{word}', not '{right}'; clear_read.txt has {kept:?}"
        );
    }
    Ok(())
}

/// Lets the game run `n` ticks and holds it again.
async fn step(server: &Server, n: u32) -> R<()> {
    server
        .lua(&format!(
            "game.tick_paused=true game.ticks_to_run={n} rcon.print(1)"
        ))
        .await?;
    server
        .until("the ticks to run", 30.0, async || {
            let left = server.lua("rcon.print(game.ticks_to_run)").await?;
            Ok((left.trim() == "0").then_some(()))
        })
        .await
}

/// Building, two small biters come from 30 tiles (moved by hand: they never bite), `extra` set up first. The word: what it does by
/// the time they are 5 tiles off.
async fn coming(server: &Server, case: &str, rounds: i32, extra: &str) -> R<()> {
    let feed = kitnext::world(server).await?;
    gun_only(server, rounds).await?;
    modl(server, &format!(
        "local e={E} local s=e.surface e.insert{{name='transport-belt',count=40}} {extra} \
         for i=-20,19 do s.create_entity{{name='entity-ghost',inner_name='transport-belt',position={{-2.5,i+0.5}},force=e.force}} end rcon.print(1)"
    ))
    .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    tool(
        &feed,
        "build_ghosts",
        json!({"x": -2, "y": 0, "radius": 24, "by_hand": true}),
    )
    .await?;
    step(server, 30).await?;
    let started = say(
        server,
        "local j=storage.engineers[0].job rcon.print(j and j.kind or 'none')",
    )
    .await?;
    check!(
        &format!("defense/{case}"),
        started == "ghosts",
        "scene: it isn't building: {started}"
    );
    modl(server, "local e=storage.engineers[0].entity storage.come={d=30} for i=1,2 do \
        local u=e.surface.create_entity{name='small-biter',position={e.position.x+30,e.position.y+i-1.5},force='enemy'} u.disabled_by_script=true storage.come[i]=u end rcon.print(1)").await?;
    let mut word = "";
    while word.is_empty() {
        let now = say(server, "local r=storage.engineers[0] local e=r.entity local c=storage.come local j=r.job \
            if j and j.kind=='evade' then rcon.print(e.health<e.max_health and 'bitten' or 'steps back') return end \
            if c.d<=5 then rcon.print(e.health<e.max_health and 'bitten' or 'works on') return end \
            c.d=c.d-0.8 for i=1,2 do if c[i].valid then c[i].teleport({e.position.x+c.d,e.position.y+i-1.5}) end end rcon.print('')").await?;
        match now.as_str() {
            "" => step(server, 4).await?,
            "steps back" => word = "steps back",
            "works on" => word = "works on",
            other => {
                return Err(format!("[defense/{case}] scene: {other}"));
            }
        }
    }
    server.lua("game.tick_paused=false rcon.print(1)").await?;
    verdict(case, word, "steps back")
}

async fn no_round(server: &Server) -> R<()> {
    coming(server, "noround", 0, "").await
}

async fn held_fire(server: &Server) -> R<()> {
    // (Its own wall between: the row it builds runs beside it, so it stays between.)
    coming(
        server,
        "heldfire",
        100,
        "for i=-40,40 do s.create_entity{name='stone-wall',position={2.5,i+0.5},force=e.force} end",
    )
    .await
}

/// A clear or a reaction somewhere in what it is at.
const BUSY: &str = "local r=storage.engineers[0] rcon.print(tostring(mod('core.job_chain').find(r,function(j) return j.kind=='clear' or j.kind=='evade' end)~=nil))";

/// An assault with its turrets standing (silent, the nest mustn't fall), then a crowd it can't meet: it falls back. 10 s after it
/// has turned the crowd is taken away, or (`stays`) goes to stand by the turrets. The word: the turrets, fetched or left.
/// What happens once it has turned: the crowd is taken away, or stays by the turrets; a Stop; or the crowd gone and the way back
/// to them death (worms about them); two nests only, the turrets shooting while it gets away (`Won`); or the engineer killed in
/// the retreat.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    Gone,
    Stays,
    Stop,
    Death,
    Won,
    Killed,
}

async fn fall(server: &Server, case: &str, then: Then, right: &str) -> R<()> {
    let stays = then == Then::Stays;
    let label = format!("defense/{case}");
    let mut feed = kitnext::world(server).await?;
    gear(server, 1, 100).await?;
    let nests = if then == Then::Won {
        "{{80,0},{80,6}}"
    } else {
        "{{80,0},{80,6},{80,-6},{86,3},{86,-3},{86,9}}"
    };
    let setup = "local e=storage.engineers[0].entity e.get_inventory(defines.inventory.character_guns)[2].clear() e.get_inventory(defines.inventory.character_ammo)[2].clear() \
        for _,p in ipairs(NESTS_HERE) do local n=e.surface.create_entity{name='biter-spawner',position=p,force='enemy'} n.disabled_by_script=true end \
        e.insert{name='gun-turret',count=8} e.insert{name='piercing-rounds-magazine',count=200} rcon.print(1)";
    modl(server, &setup.replace("NESTS_HERE", nests)).await?;
    tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let begin = std::time::Instant::now();
    let up = loop {
        // (Silent and unhurt as soon as they are down: neither the nest nor they may fall before the crowd is there.)
        let n = say(server, "local r=storage.engineers[0] local j=r.job local up=0 \
            for _,t in pairs(r.entity.surface.find_entities_filtered{name='gun-turret'}) do t.disabled_by_script=true t.destructible=false up=up+1 end \
            rcon.print(j and j.kind=='clear' and j.stage=='wait' and j.walked_off and up or '')").await?;
        if !n.is_empty() {
            break n;
        }
        if begin.elapsed().as_secs() >= 90 {
            feed.poll().await?;
            let at = say(server, "local j=storage.engineers[0].job rcon.print(j and (j.kind..' '..tostring(j.stage)..' '..serpent.line(j.plan and j.plan.method)) or 'none')").await?;
            return Err(format!(
                "[{label}] scene: no assault: {at}; {:?}",
                feed.events
            ));
        }
    };
    // The crowd, 40 tiles from it on the side away from the nest.
    let crowd = say(server, "local e=storage.engineers[0].entity local dx,dy=e.position.x-80,e.position.y local l=math.sqrt(dx*dx+dy*dy) \
        local c={x=e.position.x+dx/l*40,y=e.position.y+dy/l*40} storage.crowd={} \
        for i=1,8 do local u=e.surface.create_entity{name='behemoth-biter',position={c.x+i%4*2,c.y+math.floor(i/4)*2},force='enemy'} u.disabled_by_script=true storage.crowd[i]=u end \
        rcon.print(math.floor(math.sqrt((c.x-80)^2+c.y^2)))").await?;
    println!("{case}: {up} turrets stand, the crowd {crowd} tiles from the nest");
    check!(
        &label,
        up == "4" || (then == Then::Won && up != "0"),
        "scene: {up} turrets stand, not 4"
    );
    let turned = until(server, "it falls back", 20.0, "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.kind=='evade' and tostring(j.describe):find('^falling back')~=nil))").await;
    check!(&label, turned.is_ok(), "scene: it never falls back");
    wait_ticks(server, 10).await?;
    feed.poll().await?;
    check!(
        &label,
        feed.of("goal_note")
            .iter()
            .any(|e| e["data"].to_string().contains("falling back")),
        "not told as it turns: {:?}",
        feed.events
    );
    if then == Then::Stop {
        let said = tool(&feed, "stop", json!({})).await?.to_string();
        let left = say(
            server,
            "rcon.print(game.surfaces[1].count_entities_filtered{name='gun-turret'})",
        )
        .await?;
        check!(
            &label,
            left == "4" && said.contains("4 of my turrets stay"),
            "a Stop in the retreat: {left} stand; {said}"
        );
        return Ok(());
    }
    if then == Then::Killed {
        let failed = feed.count("job_failed");
        modl(
            server,
            "local e=storage.engineers[0].entity e.die(game.forces.enemy) rcon.print(1)",
        )
        .await?;
        feed.until(server, "the death's report", 30.0, |f| {
            f.count("job_failed") > failed
        })
        .await?;
        let why = feed.of("job_failed")[failed]["data"].to_string();
        check!(
            &label,
            why.contains("The engineer died") && why.contains("falling back"),
            "the death's report says why it was falling back: {why}"
        );
        return Ok(());
    }
    if then == Then::Won {
        modl(server, "for _,t in pairs(game.surfaces[1].find_entities_filtered{name='gun-turret'}) do t.disabled_by_script=false end rcon.print(1)").await?;
    }
    // (It is back for them within seconds: whatever is to be in its way comes in the retreat's first second.)
    let wait = match then {
        Then::Gone => 600,
        Then::Won => 180,
        _ => 60,
    };
    wait_ticks(server, wait).await?;
    let move_crowd = if stays {
        "local t=game.surfaces[1].find_entities_filtered{name='gun-turret'} for i,u in ipairs(storage.crowd) do local at=t[(i-1)%#t+1].position u.teleport({at.x+2,at.y+2}) end rcon.print(#t)"
    } else {
        "for _,u in ipairs(storage.crowd) do u.destroy() end rcon.print(1)"
    };
    modl(server, move_crowd).await?;
    if then == Then::Death {
        modl(server, "local s=game.surfaces[1] for _,t in pairs(s.find_entities_filtered{name='gun-turret'}) do for i=-1,1,2 do \
            local w=s.create_entity{name='medium-worm-turret',position={t.position.x+i*4,t.position.y+i*4},force='enemy'} if w then w.disabled_by_script=true end end end rcon.print(1)").await?;
    }
    server.lua("game.speed=4 rcon.print(1)").await?;
    let mut quiet = None;
    server
        .until("it has done with it", 240.0, async || {
            let now = super::super::util::tick(server).await?;
            if say(server, BUSY).await? == "true" {
                quiet = None;
                return Ok(None);
            }
            let since = *quiet.get_or_insert(now);
            Ok((now - since >= 600).then_some(()))
        })
        .await?;
    feed.poll().await?;
    let standing = say(
        server,
        "rcon.print(game.surfaces[1].count_entities_filtered{name='gun-turret'})",
    )
    .await?;
    let told = feed.events.iter().any(|e| {
        e["data"]["result"]["left_behind"].is_string()
            || e["data"].to_string().contains("of my turrets")
    });
    println!(
        "{case}: {standing} of {up} turrets stand at the end; said: {:?}",
        feed.events
            .iter()
            .filter(|e| e["kind"] == "job_done" || e["kind"] == "job_failed")
            .map(|e| e["data"].to_string().chars().take(500).collect::<String>())
            .collect::<Vec<_>>()
    );
    if then == Then::Won {
        let done = feed.of("job_done");
        let result = done
            .last()
            .map(|e| e["data"]["result"].clone())
            .unwrap_or_default();
        check!(
            &label,
            result["nests_left"] == 0 && result["stopped"].is_null(),
            "every nest fell while it got away, so it wasn't stopped: nests_left {}, stopped {}",
            result["nests_left"],
            result["stopped"]
        );
        return Ok(());
    }
    if then == Then::Death {
        check!(
            &label,
            standing == up && told,
            "a way back that is death: {standing} of {up} stand, told {told}"
        );
        return Ok(());
    }
    let word = match (standing.as_str(), told) {
        ("0", _) => "fetched",
        _ if !stays => "left",
        (_, true) => "left, said",
        (_, false) => "left, unsaid",
    };
    verdict(case, word, right)
}

async fn fall_stopped(server: &Server) -> R<()> {
    fall(server, "fallstay", Then::Stop, "").await
}

async fn fall_death(server: &Server) -> R<()> {
    fall(server, "fallstay", Then::Death, "").await
}

async fn fall_won(server: &Server) -> R<()> {
    fall(server, "fallturrets", Then::Won, "").await
}

async fn fall_killed(server: &Server) -> R<()> {
    fall(server, "fallturrets", Then::Killed, "").await
}

async fn fall_turrets(server: &Server) -> R<()> {
    fall(server, "fallturrets", Then::Gone, "fetched").await
}

async fn fall_stay(server: &Server) -> R<()> {
    fall(server, "fallstay", Then::Stays, "left, said").await
}

async fn hunt_said(server: &Server) -> R<()> {
    let case = "defense/huntsaid";
    let mut feed = kitnext::world(server).await?;
    gun_only(server, 100).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity r.defense={kit_on=true} \
        e.surface.create_entity{name='transport-belt',position={40.5,0.5},force='player'} rcon.print(1)").await?;
    modl(server, "local s=game.surfaces[1] local b=s.find_entities_filtered{name='transport-belt'}[1] local first \
        for i=1,3 do local u=s.create_entity{name='small-biter',position={42+i*0.6,0.5},force='enemy'} u.disabled_by_script=true u.destructible=false first=first or u end \
        b.damage(1,game.forces.enemy,'physical',first) rcon.print(1)").await?;
    until(server, "it hunts them", 60.0, "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.sally~=nil and j.stage=='hunt'))").await?;
    feed.poll().await?;
    modl(
        server,
        "local e=storage.engineers[0].entity e.health=e.max_health*0.2 rcon.print(1)",
    )
    .await?;
    let fled = until(server, "it flees", 20.0, "local j=storage.engineers[0].job rcon.print(tostring(j~=nil and j.sally~=nil and j.stage=='flee'))").await;
    check!(case, fled.is_ok(), "scene: hurt, it doesn't flee");
    until(
        server,
        "the flight is over",
        60.0,
        "local j=storage.engineers[0].job rcon.print(tostring(not (j and j.sally)))",
    )
    .await?;
    wait_ticks(server, 30).await?;
    feed.poll().await?;
    let told = feed.of("job_done").iter().any(|e| {
        e["data"]["job"]
            .as_str()
            .is_some_and(|j| j.contains("biters at the"))
    });
    verdict("huntsaid", if told { "told" } else { "silent" }, "told")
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
        "refused"
    };
    verdict("again", word, "refused")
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
/// reaction's refuge (read off its job), a trip's (`calm.refuge`) and a clear that flees (read off its job). Tiles from where it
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
             local C=mod('knowledge.calm') local p=C.refuge(e,{{x=0,y=0}}) \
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
    }
    Ok(())
}

/// What `danger.assess_route` and `calm.walk` say of the same way, (0, 0) to (60, 0), with something beside it, for a bare body and
/// an armored one.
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
        ("12 biters at 30", biters(12, 30)),
        ("12 biters at 45", biters(12, 45)),
    ];
    println!("table\tjudges\trow\tbody\tdanger\tcalm");
    for (name, setup) in &rows {
        for (body, armor) in [("bare", false), ("armored", true)] {
            clean(server, 0, armor).await?;
            let said = say(server, &format!(
                "local r=storage.engineers[0] local e=r.entity local s=e.surface {setup}\
                 local to={{x=60,y=0}} local a=mod('danger').assess_route(s,e.position,to,e.force) \
                 local level,v=mod('knowledge.calm').walk(e,to) \
                 rcon.print(a.level..'\\t'..level..(v and (' '..math.ceil(v.damage)..'/'..math.floor(v.pool)) or ''))"
            ))
            .await?;
            println!("table\tjudges\t{name}\t{body}\t{said}");
        }
    }
    Ok(())
}

/// A siege's stand is as far from the nearest target as the side it stands on asks: out of every reach there and all the way out
/// from there, and no farther. Three nests with one medium worm (behind, to the side, toward the flank), each from eight sides;
/// what it should be is found by walking the way out from far away, not by the mod's own sum. Then two nests 40 apart on a map
/// whose mod takes away what is built within 50 tiles of one (`keep_out`, stood in for): no turret spot within that of either.
async fn siege_depth(server: &Server) -> R<()> {
    let case = "defense/siegedepth";
    let _feed = kitnext::world(server).await?;
    let mut wrong = Vec::new();
    for (name, other, at, keep) in [
        ("behind", "medium-worm-turret", "110,0", 0),
        ("side", "medium-worm-turret", "80,30", 0),
        ("flank", "medium-worm-turret", "62,24", 0),
        ("kept out", "biter-spawner", "120,0", 50),
    ] {
        let rows = say(server, &format!(
            "local e=storage.engineers[0].entity local s=e.surface for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             local group={{}} for _,n in ipairs({{{{'biter-spawner',{{80,0}}}},{{'{other}',{{{at}}}}}}}) do local t=s.create_entity{{name=n[1],position=n[2],force='enemy'}} t.disabled_by_script=true group[#group+1]=t end \
             local S,C,P=mod('clear_siege_spot'),mod('clear_scan'),mod('compat.loader') local out={{}} local real,keep=P.keep_out,{keep} \
             if keep>0 then P.keep_out=function() return keep,{{'unit-spawner','turret'}} end end \
             local function ways(f) local all,bad={{}},{{}} for i=1,8 do local p=S.positions(e,group,{{bad=bad}}) if not p then break end all[#all+1]=p bad[#bad+1]=p.at end return all end \
             local function R(t) return math.max(C.reach_of(t)+5, keep>0 and keep+6 or 0) end \
             for k=0,7 do local a=k*math.pi/4 e.teleport({{80+math.cos(a)*60,math.sin(a)*60}}) \
               local all=ways() local p=all[1] local f=p.first.position local ux,uy=(p.stand.x-f.x)/p.depth,(p.stand.y-f.y)/p.depth \
               local want,today=0,0 for _,t in ipairs(group) do today=math.max(today,C.reach_of(t)+math.sqrt((t.position.x-f.x)^2+(t.position.y-f.y)^2)+5,keep>0 and keep+6 or 0) end \
               for i=0,3000 do local d=i/10 for _,t in ipairs(group) do if math.sqrt((f.x+ux*d-t.position.x)^2+(f.y+uy*d-t.position.y)^2)<R(t) then want=d end end end \
               local reached=0 for i=0,28 do local d=p.depth+i/2 for _,t in ipairs(group) do if math.sqrt((f.x+ux*d-t.position.x)^2+(f.y+uy*d-t.position.y)^2)<=C.reach_of(t) then reached=reached+1 end end end \
               local near,off=10000,0 for _,w in ipairs(all) do local wx,wy=(w.stand.x-f.x)/w.depth,(w.stand.y-f.y)/w.depth local right=0 \
                 for i=0,3000 do local d=i/10 for _,t in ipairs(group) do if math.sqrt((f.x+wx*d-t.position.x)^2+(f.y+wy*d-t.position.y)^2)<R(t) then right=d end end end \
                 off=math.max(off,math.abs(w.depth-right)) \
                 for _,t in ipairs(group) do near=math.min(near,math.sqrt((w.at.x-t.position.x)^2+(w.at.y-t.position.y)^2)) end end \
               out[#out+1]=string.format('%d %.1f %.1f %.1f %d %.1f %d %.1f',k*45,p.depth,want,today,reached,near,#all,off) end \
             P.keep_out=real rcon.print(table.concat(out,';'))"
        )).await?;
        for row in rows.split(';') {
            let n: Vec<f64> = row.split(' ').filter_map(|w| w.parse().ok()).collect();
            check!(case, n.len() == 8 && n[6] == 8.0, "scene: {rows}");
            println!(
                "siegedepth\t{name}\tfrom {:>3.0}\tdepth {:>5.1}\tright {:>5.1}\tfarthest reach+distance {:>5.1}\treached {}\tall ways: turrets from the nearest {:>5.1}, depth off by {:.1}",
                n[0], n[1], n[2], n[3], n[4], n[5], n[7]
            );
            if n[7] > 0.2 || n[4] > 0.0 || (keep > 0 && n[5] < f64::from(keep)) {
                wrong.push(format!(
                    "{name} from {}: {} for {}, turrets {} from a nest",
                    n[0], n[1], n[2], n[5]
                ));
            }
        }
    }
    check!(case, wrong.is_empty(), "the stand: {wrong:?}");
    // The gun's reach says how far out of that it stands: a long one out of the biters' sight (30, and the margin), one that only
    // reaches out of every reach there, one between three tiles inside its reach.
    let rows = say(server, "local e=storage.engineers[0].entity local s=e.surface for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
         local group={} for _,n in ipairs({{'biter-spawner',{80,0}},{'medium-worm-turret',{110,0}}}) do local t=s.create_entity{name=n[1],position=n[2],force='enemy'} t.disabled_by_script=true group[#group+1]=t end \
         local S=mod('clear_siege_spot') e.teleport({20,0}) local out={} local must=S.positions(e,group).depth \
         for _,range in ipairs({1000,must+1,29}) do local p=S.positions(e,group,{range=range}) out[#out+1]=string.format('%.1f %.1f %d',range,p.depth,p.reached and 1 or 0) end \
         rcon.print(must..' '..table.concat(out,' '))").await?;
    let n: Vec<f64> = rows.split(' ').filter_map(|w| w.parse().ok()).collect();
    println!("siegedepth\tby the gun's reach: must, then range depth reached: {rows}");
    check!(
        case,
        n.len() == 10
            && n[0] == 21.0
            && (n[2], n[3]) == (35.0, 1.0)
            && (n[5], n[6]) == (21.0, 1.0)
            && (n[8], n[9]) == (26.0, 1.0),
        "the wish where the gun reaches it: {rows}"
    );
    // Water where the wish would put it: a way round that holds the whole wish on land; with water all round, the last land that
    // way, never under what is out of every reach. The stand and where it waits are on land.
    let rows = say(server, "local e=storage.engineers[0].entity local s=e.surface local S=mod('clear_siege_spot') \
         local group={} for _,t in ipairs(s.find_entities_filtered{force='enemy'}) do group[#group+1]=t end \
         local function water(keep) local tiles={} for x=-10,180 do for y=-100,100 do if keep(x+0.5,y+0.5) then tiles[#tiles+1]={name='water',position={x,y}} end end end s.set_tiles(tiles,true,false) end \
         local function land(p) return s.find_non_colliding_position('character',p,1,0.5) and 1 or 0 end local out={} \
         local function ask() e.teleport({20,0}) local p=S.positions(e,group,{range=1000}) out[#out+1]=string.format('%.1f %d %d',p.depth,land(p.stand),land(p.safe)) end \
         water(function(x,y) return x<50 and math.abs(y)<12 end) ask() \
         water(function(x,y) return (x-80)^2+y^2>32.5^2 end) ask() \
         water(function(x,y) local d=(x-80)^2+y^2 return d>13^2 and d<60^2 end) local p=S.positions(e,group,{range=0}) out[#out+1]=p and string.format('%.1f',p.depth) or '0' \
         rcon.print(table.concat(out,' '))").await?;
    let n: Vec<f64> = rows.split(' ').filter_map(|w| w.parse().ok()).collect();
    println!(
        "siegedepth\twater on one side, then all round: depth, stand and waiting spot on land: {rows}"
    );
    check!(
        case,
        n.len() == 7
            && n[6] >= 21.0
            && (n[0], n[1], n[2]) == (35.0, 1.0, 1.0)
            && (21.0..=34.0).contains(&n[3])
            && (n[4], n[5]) == (1.0, 1.0),
        "on land: {rows}"
    );
    Ok(())
}

/// Biters on it while it makes what a clear lacks: the turrets put down against them are picked up when the fight is over, as
/// in the clear's own fight, so what was made for it is still at hand.
async fn clear_making(server: &Server) -> R<()> {
    let case = "defense/clearmaking";
    let mut feed = kitnext::world(server).await?;
    say(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface e.clear_items_inside() \
         e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} \
         e.insert{name='submachine-gun'} e.insert{name='gun-turret',count=1} e.insert{name='firearm-magazine',count=8} \
         local c=s.create_entity{name='steel-chest',position={0.5,-5.5},force='player'} c.insert{name='iron-plate',count=900} c.insert{name='copper-plate',count=300} \
         mod('memory').designate(r,c,'storage') r.own_view=nil \
         for _,n in ipairs({{'biter-spawner',60,-6},{'biter-spawner',60,6},{'small-worm-turret',56,0},{'small-worm-turret',66,0}}) do s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'}.disabled_by_script=true end \
         rcon.print(1)").await?;
    feed.poll().await?;
    tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    // (Bitten while the clear's making is under way.)
    until(server, "the making", 60.0, "local r=storage.engineers[0] local e=r.entity local j=r.job if not (j and j.kind=='steps' and j.then_job) then rcon.print('') return end \
         for i=1,4 do local u=e.surface.create_entity{name='small-biter',position={e.position.x+14,e.position.y+i*2-5},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} end \
         rcon.print('true')").await?;
    let look = "local r=storage.engineers[0] local j=r.job local n=0 while j do if j.kind=='evade' then n=1 end j=j.aside end \
         rcon.print(n..' '..game.surfaces[1].count_entities_filtered{type='ammo-turret'})";
    let (mut evaded, mut up) = (false, 0);
    let begin = std::time::Instant::now();
    loop {
        let said = say(server, look).await?;
        let n: Vec<u32> = said
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect();
        if n.first() == Some(&1) {
            evaded = true;
            up = up.max(n.get(1).copied().unwrap_or(0));
        } else if evaded {
            println!(
                "clearmaking: {up} turrets up against them, {:?} after",
                n.get(1)
            );
            check!(case, up > 0, "it puts turrets down");
            check!(
                case,
                n.get(1) == Some(&0),
                "and picks them up: {said} standing"
            );
            break;
        }
        check!(
            case,
            begin.elapsed().as_secs() < 90,
            "no fight and its end: {said}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Ok(())
}
