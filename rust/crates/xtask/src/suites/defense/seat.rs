//! Leaving a vehicle's seat for a turret: the start of a way on foot (`CASE=seatreload`).

use super::clear_ends::say;
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    if wanted("seatreload") {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        session.server(o, seat_reload).await?;
    }
    Ok(())
}

/// Parked in a car with magazines in the pack, an empty turret of its own at `turret`, and (`biters`) eight that stand 17 tiles off
/// the other way.
async fn park(server: &Server, turret: i32, biters: bool) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e=r.entity or {E} local s=e.surface if e.vehicle then e.vehicle.set_driver(nil) end \
         mod('jobs').cancel(r) r.job=nil r.defense={{kit_on=false}} r.built={{}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health e.insert{{name='firearm-magazine',count=50}} \
         local v=s.create_entity{{name='car',position={{0,3}},force=e.force}} v.set_driver(e) \
         local t=s.create_entity{{name='gun-turret',position={{{turret},3}},force=e.force}} r.built[t.unit_number]=t storage.turret=t \
         if {biters} then for i=1,8 do s.create_entity{{name='small-biter',position={{17,i-1}},force='enemy'}}.disabled_by_script=true end end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// Whether it sits in the car, and the rounds in the turret.
const NOW: &str = "local e=storage.engineers[0].entity rcon.print((e.vehicle and 'in' or 'out')..' '..(storage.turret.get_inventory(defines.inventory.turret_ammo).is_empty() and 'empty' or 'loaded'))";

async fn seat_reload(server: &Server) -> R<()> {
    let case = "defense/seatreload";
    let mut feed = kitnext::world(server).await?;
    server.lua("game.speed=4 rcon.print(1)").await?;

    park(server, -60, true).await?;
    wait_ticks(server, 900).await?;
    let held = say(server, NOW).await?;
    check!(
        case,
        held == "in empty",
        "with biters 17 off it stays in its seat: {held}"
    );
    modl(server, "for _,x in pairs(game.surfaces[1].find_entities_filtered{type='unit',force='enemy'}) do x.destroy() end rcon.print(1)").await?;
    until(server, "it loads once they are gone", "loaded").await?;

    park(server, -60, false).await?;
    until(server, "with none about it goes", "out loaded").await?;

    // (With no rounds but plates in a chest of its own: it walks to fetch them, unless it was told to stay in.)
    for (told, right) in [(true, "in empty"), (false, "out loaded")] {
        park(server, -60, false).await?;
        modl(server, &format!(
            "local r=storage.engineers[0] local e=r.entity e.remove_item{{name='firearm-magazine',count=50}} if {told} then r.stay_in=e.vehicle end \
             local c=e.surface.create_entity{{name='iron-chest',position={{-8,8}},force=e.force}} c.insert{{name='iron-plate',count=100}} r.built[c.unit_number]=c rcon.print(1)"
        ))
        .await?;
        if told {
            wait_ticks(server, 900).await?;
            let held = say(server, NOW).await?;
            check!(
                case,
                held == right,
                "told to stay in, it fetches nothing: {held}"
            );
        } else {
            until(server, "it fetches plates, makes rounds and loads", right).await?;
        }
    }

    // (Two empty, one with a worm by it: it goes for the other and says once that one waits.)
    park(server, -60, false).await?;
    feed.poll().await?;
    feed.events.clear();
    modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface \
        local t=s.create_entity{name='gun-turret',position={80,3},force=e.force} r.built[t.unit_number]=t storage.far=t \
        s.create_entity{name='medium-worm-turret',position={92,3},force='enemy'}.disabled_by_script=true rcon.print(1)").await?;
    until(server, "it loads the one with a safe way", "loaded").await?;
    wait_ticks(server, 900).await?;
    feed.poll().await?;
    let left: Vec<_> = feed
        .of("defense_ammo_short")
        .iter()
        .map(|v| v["data"]["turrets_low"].clone())
        .collect();
    let far = say(
        server,
        "rcon.print(tostring(storage.far.get_inventory(defines.inventory.turret_ammo).is_empty()))",
    )
    .await?;
    check!(
        case,
        far == "true" && left == [json!(1)],
        "the turret by the worm stays empty, and is said once: empty {far}, said {left:?}"
    );

    // (Four by a worm, all nearer than the one with a safe way: the looks after the first go on to it, and all four are said.)
    park(server, -90, false).await?;
    feed.poll().await?;
    feed.events.clear();
    modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface \
        for _,y in ipairs{-5,0,6,11} do local t=s.create_entity{name='gun-turret',position={60,y},force=e.force} r.built[t.unit_number]=t end \
        s.create_entity{name='medium-worm-turret',position={72,3},force='enemy'}.disabled_by_script=true rcon.print(1)").await?;
    until(
        server,
        "it goes on to the fifth, past four it won't walk to",
        "loaded",
    )
    .await?;
    wait_ticks(server, 900).await?;
    feed.poll().await?;
    let left: Vec<_> = feed
        .of("defense_ammo_short")
        .iter()
        .map(|v| v["data"]["turrets_low"].clone())
        .collect();
    check!(
        case,
        left == [json!(4)],
        "the four by the worm are said once: {left:?}"
    );

    // (Beside the turret it parked at nothing is walked: the seat reaches it.)
    park(server, 3, true).await?;
    until(
        server,
        "the turret beside it is loaded from the seat",
        "in loaded",
    )
    .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    Ok(())
}

async fn until(server: &Server, what: &str, right: &str) -> R<()> {
    let begin = std::time::Instant::now();
    loop {
        let now = say(server, NOW).await?;
        if now.ends_with(right) {
            return Ok(());
        }
        check!(
            "defense/seatreload",
            begin.elapsed().as_secs() < 60,
            "{what}: {now}"
        );
        wait_ticks(server, 30).await?;
    }
}
