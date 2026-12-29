//! Bitten with no rounds after a Stop: it says once that it stays away from its chests, and the model is told what is held.
use super::read::{ask, fresh, read};
use super::*;

/// A bite on the engineer by a biter that is gone again.
const BITE: &str = "local u=s.create_entity{name='small-biter',position={e.position.x+1,e.position.y},force='enemy'} u.disabled_by_script=true e.damage(1,game.forces.enemy,'physical',u) u.destroy() ";

pub(super) async fn stop_bitten(server: &Server) -> R<()> {
    let case = "stopbitten";
    let _feed = kitnext::world(server).await?;
    fresh(server, "").await?;
    ask(server, "rec.defense={kit_on=true} local c=put('steel-chest',-19.5,0.5) c.insert{name='firearm-magazine',count=200} mod('memory').designate(rec,c,'storage') rcon.print('{}')").await?;
    let said = "local n=0 for _,x in ipairs(storage.chat_log[rec.id] or {}) do if type(x.text)=='table' and x.text[1]=='ai-engineer-chat.kit-held' then n=n+1 end end rcon.print(n)";
    ask(server, &format!("say('stop') {BITE}rcon.print('{{}}')")).await?;
    wait_ticks(server, 300).await?;
    ask(server, &format!("{BITE}rcon.print('{{}}')")).await?;
    let once = ask(server, said).await?;
    ask(server, &format!("say('stop') {BITE}rcon.print('{{}}')")).await?;
    let twice = ask(server, said).await?;
    let told = ask(server, "local r=mod('tools').run(rec.id,'stop',{}) rcon.print(helpers.table_to_json({held=r.held or ''}))").await?;
    read(
        case,
        "lines after two bites, after a second stop, the stop's answer",
        &serde_json::json!([once, twice, told]),
    );
    check!(
        "defense/stopbitten",
        once == 1
            && twice == 2
            && told["held"]
                .as_str()
                .is_some_and(|h| h.contains("ammo and the rest of your kit")),
        "it says once a Stop that it stays, and the answer names the kit: {once} {twice} {told}"
    );
    // Working out what the kit lacks takes most of a tick under Space Age: `stop` doesn't do it for its answer, and `observe`,
    // which does for its `kit` line, doesn't do it over.
    let looks = ask(server, "local K,T=mod('kit'),mod('tools') local n,was=0,K.summary K.summary=function(...) n=n+1 return was(...) end \
        T.run(rec.id,'stop',{}) local stop=n n=0 local o=T.run(rec.id,'observe',{}) local observe=n n=0 local m=T.run(rec.id,'memory',{}) K.summary=was \
        rcon.print(helpers.table_to_json({stop=stop,observe=observe,memory=n,seen=o.engineer.held or '',listed=m.held or ''}))").await?;
    read(case, "looks over the loadout per answer", &looks);
    check!(
        "defense/stopbitten",
        looks["stop"] == 0
            && looks["observe"] == 1
            && looks["memory"] == 0
            && ["seen", "listed"].iter().all(|k| looks[*k]
                .as_str()
                .is_some_and(|h| h.contains("ammo and the rest of your kit"))),
        "what is held is said without a second look over the loadout: {looks}"
    );
    Ok(())
}
