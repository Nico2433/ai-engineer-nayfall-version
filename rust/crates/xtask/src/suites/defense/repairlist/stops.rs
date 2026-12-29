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
