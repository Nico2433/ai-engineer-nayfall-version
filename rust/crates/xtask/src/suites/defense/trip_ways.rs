//! The way of a trip to a corpse as it is walked: under another force's guns, and round a lake.
//! `CASE=tripguns,tripshore`.

use super::clear_ends::say;
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("tripguns") {
        session.server(options(), guns).await?;
    }
    if wanted("tripshore") {
        session.server(options(), shore).await?;
    }
    Ok(())
}

/// Nothing about but the engineer at the middle, whole and bare, with no job and no corpse, all the ground about it seen.
async fn clean(server: &Server) -> R<()> {
    modl(server,
        "local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil r.corpses={} r.corpse_forgotten=nil mod('stopped').let_go(r) r.defense={kit_on=false} \
         local e=r.entity local s=e.surface for _,o in pairs(s.find_entities_filtered{}) do if o~=e and o.valid then o.destroy() end end \
         e.clear_items_inside() e.teleport({0,0}) e.health=e.max_health storage.events={} \
         e.force.chart(s,{{-100,-160},{130,100}}) rcon.print(1)",
    )
    .await?;
    Ok(())
}

/// A corpse of its own with things in it at (60, 0); `own`: due for the trip it starts by itself, else not to be gone for unasked.
async fn corpse(server: &Server, own: bool) -> R<()> {
    let next = if own { "0" } else { "game.tick+1000000000" };
    modl(server, &format!(
        "local r=storage.engineers[0] local s=r.entity.surface local c=s.create_entity{{name='character-corpse',position={{60,0}},inventory_size=20}} \
         c.get_inventory(defines.inventory.character_corpse).insert{{name='iron-plate',count=400}} \
         mod('deaths').add_corpse(r,c).next_check={next} rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// Watches the trip to its end: the event it ends with, or the first hurt (the body is bare and whole).
async fn end_of(server: &Server, feed: &mut Feed, case: &str) -> R<Value> {
    let ended = server
        .until("the trip ends", 120.0, async || {
            let lost = say(server, "local e=storage.engineers[0].entity rcon.print(e and e.valid and math.ceil(e.max_health-e.health) or -1)").await?;
            if lost != "0" {
                return Ok(Some(json!({"kind": "hurt", "lost": lost})));
            }
            feed.poll().await?;
            let end = ["job_done", "job_failed", "corpse_recovered", "corpse_failed", "engineer_died"]
                .iter()
                .find_map(|k| feed.of(k).first().map(|e| json!({"kind": k, "data": e["data"]})));
            Ok(end)
        })
        .await?;
    println!("{case}: {ended}");
    Ok(ended)
}

/// An order to the corpse past two loaded enemy gun turrets beside the way isn't walked under them: it ends saying whose gun.
async fn guns(server: &Server) -> R<()> {
    let case = "defense/tripguns";
    let mut feed = kitnext::world(server).await?;
    clean(server).await?;
    modl(server,
        "local s=game.surfaces[1] for _,p in ipairs{{30,8},{30,-8}} do local t=s.create_entity{name='gun-turret',position=p,force='enemy'} t.insert{name='firearm-magazine',count=10} end rcon.print(1)",
    )
    .await?;
    corpse(server, false).await?;
    feed.poll().await?;
    feed.events.clear();
    tool(&feed, "recover_corpse", json!({})).await?;
    let ended = end_of(server, &mut feed, case).await?;
    let why = ended["data"]["reason"].as_str().unwrap_or("");
    check!(
        case,
        ended["kind"] == "job_failed" && why.contains("gun-turret at ("),
        "it fails, naming the gun: {ended}"
    );
    Ok(())
}

/// The corpse is due for a look now: whether it sets out for it (a trip that is over by the time it is looked at counts).
async fn due_again(server: &Server, feed: &mut Feed) -> R<bool> {
    modl(server, "local r=storage.engineers[0] mod('jobs').cancel(r) r.job=nil r.entity.teleport({0,0}) r.corpses[1].next_check=0 rcon.print(1)").await?;
    feed.poll().await?;
    let ended = feed.count("corpse_failed");
    wait_ticks(server, 90).await?;
    feed.poll().await?;
    let job = say(
        server,
        "local j=storage.engineers[0].job rcon.print(j and j.kind or 'none')",
    )
    .await?;
    Ok(job == "recover" || feed.count("corpse_failed") > ended)
}

/// Its own trip round a lake with a worm on the shore it walks: the straight line is out of the worm's reach, the path isn't, so it
/// turns back before the worm has it. A medium worm, a small one it finds no way round, and a big one.
/// While that worm stands it doesn't set out again.
async fn shore(server: &Server) -> R<()> {
    let case = "defense/tripshore";
    let mut feed = kitnext::world(server).await?;
    // (A stuck walk that teleported would hide where the path goes.)
    modl(
        server,
        "settings.global['ai-engineer-teleport-when-stuck']={value=false} rcon.print(1)",
    )
    .await?;
    let mut wrong = Vec::new();
    for (worm, y) in [
        ("medium-worm-turret", 58),
        ("small-worm-turret", 52),
        ("big-worm-turret", 66),
    ] {
        clean(server).await?;
        modl(server, &format!(
            "local s=game.surfaces[1] local t={{}} for x=20,40 do for y=-150,32 do t[#t+1]={{name='water',position={{x,y}}}} end end s.set_tiles(t) \
             s.create_entity{{name='{worm}',position={{30,{y}}},force='enemy'}} rcon.print(1)"
        ))
        .await?;
        wait_ticks(server, 300).await?;
        feed.poll().await?;
        feed.events.clear();
        corpse(server, true).await?;
        let ended = end_of(server, &mut feed, case).await?;
        if ended["kind"] == "hurt" || ended["kind"] == "engineer_died" {
            wrong.push(format!("{worm}: {ended}"));
            continue;
        }
        // Past the next look: not again while that worm stands, and at once when it is gone.
        if due_again(server, &mut feed).await? {
            wrong.push(format!("{worm}: it sets out again with the worm standing"));
        }
        modl(server, "for _,t in pairs(game.surfaces[1].find_entities_filtered{type='turret'}) do t.destroy() end rcon.print(1)").await?;
        if !due_again(server, &mut feed).await? {
            wrong.push(format!("{worm}: it doesn't go once the worm is gone"));
        }
    }
    check!(case, wrong.is_empty(), "{}", wrong.join("; "));
    Ok(())
}
