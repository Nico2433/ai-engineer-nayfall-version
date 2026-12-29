//! What was only read of clearing, played (0.3.0, step 0); the corpse trip's half is in `corpse_read`. Each case ends in one word,
//! printed `read<TAB>case<TAB>word`; `clear_read.txt` keeps today's wrong ones, as `where_is_it.txt` does: a wrong word has its line
//! there, a right one must not. A scene that can't be made fails. `CASE=clearmaking,noround,heldfire,fallturrets,fallstay,huntsaid`.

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
    Ok(())
}

/// The word `case` ended in, against the `right` one and the list of those kept wrong.
pub(super) fn verdict(case: &str, word: &str, right: &str) -> R<()> {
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
