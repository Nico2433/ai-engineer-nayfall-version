//! What a Stop holds beside hand crafting, played.
use super::read::{ask, fresh, read};
use super::*;
use std::time::Duration;

/// `crafts.held` holds crafts and nothing else: under Autopilot with hand crafting stopped it still goes for what is bitten and takes its
/// left pack back. A Stop (the model's passed on, the chat's) keeps it where it is.
pub(super) async fn stop_craft(server: &Server) -> R<()> {
    let case = "stopcraft";
    let _feed = kitnext::world(server).await?;
    let mut wrong = Vec::new();
    for (name, stop, goes) in [
        (
            "Autopilot, stop crafting",
            "storage.keep_busy={[rec.id]=true} mod('tools').run(rec.id,'stop',{crafting=true})",
            true,
        ),
        (
            "the model's stop",
            "mod('tools').run(rec.id,'stop',{})",
            false,
        ),
        ("the chat's stop", "say('stop')", false),
    ] {
        fresh(server, "").await?;
        ask(server, &format!("rec.defense={{kit_on=true}} for _,i in ipairs({{{{'heavy-armor',1}},{{'submachine-gun',1}},{{'firearm-magazine',100}}}}) do e.insert{{name=i[1],count=i[2]}} end \
            {stop} local c=made('wooden-chest',40.5,0.5) local first for i=1,3 do local u=s.create_entity{{name='small-biter',position={{42+i*0.6,0.5}},force='enemy'}} u.disabled_by_script=true first=first or u end \
            c.damage(1,game.forces.enemy,'physical',first) rcon.print('{{}}')")).await?;
        let now = "rcon.print(helpers.table_to_json({sally=rec.job~=nil and rec.job.sally~=nil,x=math.floor(e.position.x+0.5),job=rec.job and rec.job.describe}))";
        let went = server
            .until_every(
                "defense/stopcraft",
                15.0,
                Duration::from_millis(200),
                async || Ok((ask(server, now).await?["sally"] == true).then_some(())),
            )
            .await
            .is_ok();
        read(case, name, &ask(server, now).await?);
        if went != goes {
            wrong.push(format!("{name}: it went: {went}"));
        }
    }
    fresh(server, "").await?;
    ask(server, "rec.defense={kit_on=true} local c=put('steel-chest',-19.5,0.5) storage.t_chest=c mod('memory').designate(rec,c,'kit') c.insert{name='repair-pack',count=40} \
        mod('left_pack').add(rec,c,'repair-pack',40) storage.keep_busy={[rec.id]=true} mod('tools').run(rec.id,'stop',{crafting=true}) rcon.print('{}')").await?;
    let took = server
        .until_every(
            "defense/stopcraft",
            60.0,
            Duration::from_millis(500),
            async || {
                Ok((ask(
                    server,
                    "rcon.print(storage.t_chest.get_item_count('repair-pack'))",
                )
                .await?
                    != 40)
                    .then_some(()))
            },
        )
        .await
        .is_ok();
    if !took {
        wrong.push("Autopilot, stop crafting: its left pack stays in the chest".into());
    }
    check!(
        "defense/stopcraft",
        wrong.is_empty(),
        "stopped crafting holds crafts alone: {wrong:?}"
    );
    Ok(())
}

/// A new chat is about the talk: with a corpse lying and the way safe, it goes back for its things. A player's Stop from before the
/// new chat still holds.
pub(super) async fn stop_clear(server: &Server) -> R<()> {
    let case = "stopclear";
    let _feed = kitnext::world(server).await?;
    let mut wrong = Vec::new();
    for (name, stop, goes) in [
        ("a new chat", "", true),
        ("the chat's stop, then a new chat", "say('stop')", false),
    ] {
        fresh(server, "").await?;
        ask(server, &format!("local c=s.create_entity{{name='character-corpse',position={{30.5,0.5}},inventory_size=5}} c.get_inventory(defines.inventory.character_corpse).insert{{name='iron-plate',count=20}} \
            {stop} mod('deaths').add_corpse(rec,c) mod('bridge_chat').clear({{index=0,print=function() end}},rec.id) rcon.print('{{}}')")).await?;
        let now = "rcon.print(helpers.table_to_json({plates=e.get_item_count('iron-plate'),x=math.floor(e.position.x+0.5),job=rec.job and rec.job.describe}))";
        let went = server
            .until_every(
                "defense/stopclear",
                30.0,
                Duration::from_millis(500),
                async || Ok((ask(server, now).await?["plates"] == 20).then_some(())),
            )
            .await
            .is_ok();
        read(case, name, &ask(server, now).await?);
        if went != goes {
            wrong.push(format!("{name}: it went: {went}"));
        }
    }
    check!(
        "defense/stopclear",
        wrong.is_empty(),
        "a new chat holds nothing: {wrong:?}"
    );
    Ok(())
}

/// The player's goal is under way: "stop" said to the model keeps it from going on, its own status untouched, until the next message or the
/// next thing. A goal resumed in the window after the chat's Stop runs.
pub(super) async fn stop_goal(server: &Server) -> R<()> {
    let case = "stopgoal";
    let _feed = kitnext::world(server).await?;
    ask(server, "for _,n in ipairs({'iron-ore','coal','stone'}) do local x0=({['iron-ore']=30,coal=30,stone=50})[n] local y0=({['iron-ore']=30,coal=-30,stone=30})[n] for x=x0,x0+11 do for y=y0,y0+11 do s.create_entity{name=n,position={x,y},amount=5000} end end end rcon.print('{}')").await?;
    wait_ticks(server, 600).await?;
    // (At work: a job of the goal's own, or one more ghost or machine than a moment ago.)
    let now = "local l=mod('production.goals').list(rec.id) local g=l[#l] rcon.print(helpers.table_to_json({status=g and g.status,job=rec.job and rec.job.describe,x=math.floor(e.position.x+0.5),y=math.floor(e.position.y+0.5)}))";
    let works = async |what: &str| {
        let got = server
            .until_every(
                "defense/stopgoal",
                30.0,
                Duration::from_millis(200),
                async || Ok(ask(server, now).await?["job"].is_string().then_some(())),
            )
            .await;
        let at = ask(server, now).await?;
        read(case, what, &at);
        R::Ok(got.is_ok())
    };
    let mut wrong = Vec::new();
    for (name, stop, then) in [
        (
            "a message",
            "mod('tools').run(rec.id,'stop',{})",
            "say('carry on')",
        ),
        (
            "the next thing",
            "mod('tools').run(rec.id,'stop',{})",
            "mod('tools').run(rec.id,'goal',{item='iron-gear-wheel'})",
        ),
        (
            "resumed in the window",
            "say('stop')",
            "mod('crafts').resume(rec) mod('tools').run(rec.id,'goal',{action='resume',id=mod('production.goals').list(rec.id)[#mod('production.goals').list(rec.id)].id})",
        ),
    ] {
        fresh(server, "storage.sources_seen=nil for _,g in ipairs(mod('production.goals').list(rec.id)) do pcall(mod('tools').run,rec.id,'goal',{action='cancel',id=g.id}) end \
            for _,i in ipairs({{'wood',40},{'stone',100},{'coal',100},{'iron-plate',100},{'burner-mining-drill',4},{'stone-furnace',4}}) do e.insert{name=i[1],count=i[2]} end \
            mod('tools').run(rec.id,'goal',{item='iron-plate'})").await?;
        if !works(&format!("{name}: before the stop")).await? {
            wrong.push(format!("{name}: the goal never set out"));
        }
        ask(server, &format!("{stop} rcon.print('{{}}')")).await?;
        // (And the model is told so, to tell its player.)
        if stop.starts_with("mod") {
            let told = ask(server, "local r=mod('tools').run(rec.id,'stop',{}) rcon.print(helpers.table_to_json({held=r.held or ''}))").await?;
            if !told["held"]
                .as_str()
                .is_some_and(|h| h.contains("work on your goals"))
            {
                wrong.push(format!("{name}: the stop doesn't name the goals: {told}"));
            }
        }
        let from = ask(server, now).await?;
        let mut went = false;
        for _ in 0..30 {
            wait_ticks(server, 60).await?;
            went |= ask(server, now).await?["job"].is_string();
        }
        let held = ask(server, now).await?;
        read(case, &format!("{name}: 30 s after the stop"), &held);
        if went || (stop.starts_with("mod") && held["status"] != from["status"]) {
            wrong.push(format!("{name}: it goes on while stopped: {from} {held}"));
        }
        ask(server, &format!("{then} rcon.print('{{}}')")).await?;
        if !works(&format!("{name}: after it")).await? {
            wrong.push(format!("{name}: it doesn't go on"));
        }
    }
    check!(
        "defense/stopgoal",
        wrong.is_empty(),
        "a stop holds the goals: {wrong:?}"
    );
    Ok(())
}
