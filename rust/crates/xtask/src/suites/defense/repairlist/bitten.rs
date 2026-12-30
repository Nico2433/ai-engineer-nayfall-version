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

/// Its own gun empty under a Stop, rounds in a given chest near by: bitten, it goes for them once, and stays stopped. A new Stop, or
/// an order, given on the way wins.
pub(super) async fn stop_rounds(server: &Server) -> R<()> {
    let case = "stoprounds";
    let _feed = kitnext::world(server).await?;
    fresh(server, "").await?;
    // The gun in hand, no rounds, at the middle; 200 in the chest.
    let bare = "rec.job=nil mod('engineer').halt(rec) e.clear_items_inside() e.teleport({0,0}) rec.defense={kit_on=true} e.insert{name='submachine-gun'} storage.t_chest.clear_items_inside() storage.t_chest.insert{name='firearm-magazine',count=200} ";
    ask(server, "local c=put('steel-chest',-19.5,0.5) storage.t_chest=c mod('memory').designate(rec,c,'storage') rcon.print('{}')").await?;
    let now = "local function lines(k) local n=0 for _,x in ipairs(storage.chat_log[rec.id] or {}) do if type(x.text)=='table' and x.text[1]=='ai-engineer-chat.'..k then n=n+1 end end return n end \
        local ammo=e.get_inventory(defines.inventory.character_ammo) \
        rcon.print(helpers.table_to_json({left=storage.t_chest.get_item_count('firearm-magazine'),loaded=not ammo.is_empty(),once=lines('kit-once'),held=lines('kit-held'), \
        kit=mod('stopped').holds(rec,'kit'),goals=mod('stopped').holds(rec,'goals'),idle=rec.job==nil,x=math.floor(e.position.x+0.5)}))";

    ask(
        server,
        &format!("{bare} say('stop') {BITE}rcon.print('{{}}')"),
    )
    .await?;
    wait_ticks(server, 1800).await?;
    let first = ask(server, now).await?;
    read(case, "30 s after the bite", &first);
    check!(
        "defense/stoprounds",
        first["loaded"] == true
            && first["once"] == 1
            && first["held"] == 0
            && first["kit"] == true
            && first["goals"] == true
            && first["idle"] == true,
        "it fetches its rounds, says so once and stays stopped: {first}"
    );

    // Empty again, the same Stop: no second trip.
    ask(server, &format!("{bare} {BITE}rcon.print('{{}}')")).await?;
    wait_ticks(server, 1800).await?;
    let second = ask(server, now).await?;
    read(case, "bitten again under the same stop", &second);
    check!(
        "defense/stoprounds",
        second["left"] == 200 && second["once"] == 1 && second["held"] == 1 && second["x"] == 0,
        "once a Stop: {second}"
    );

    // A new Stop has its own trip; a Stop again on the way calls it back, and the next bite doesn't send it off.
    // (Slowly: at the suite's speed the trip is over before the next word arrives.)
    let on = "local on=rec.job~=nil and rec.job.rounds_trip==true ";
    server.lua("game.speed=1 rcon.print(1)").await?;
    ask(
        server,
        &format!("{bare} say('stop') {BITE}rcon.print('{{}}')"),
    )
    .await?;
    wait_ticks(server, 20).await?;
    let way = ask(
        server,
        &format!("{on}say('stop') {BITE}rcon.print(helpers.table_to_json({{on=on}}))"),
    )
    .await?;
    check!(
        "defense/stoprounds",
        way["on"] == true,
        "the scene: on the way: {way}"
    );
    wait_ticks(server, 600).await?;
    let called = ask(server, now).await?;
    read(case, "stopped again on the way", &called);
    check!(
        "defense/stoprounds",
        called["left"] == 200 && called["once"] == 2 && called["idle"] == true,
        "a Stop on the way wins: {called}"
    );

    // An order on the way wins too.
    ask(server, "say('carry on') rcon.print('{}')").await?;
    ask(
        server,
        &format!("{bare} say('stop') {BITE}rcon.print('{{}}')"),
    )
    .await?;
    wait_ticks(server, 20).await?;
    let way = ask(server, &format!("{on}mod('tools').run(rec.id,'walk_to',{{x=20,y=0}}) rcon.print(helpers.table_to_json({{on=on}}))")).await?;
    check!(
        "defense/stoprounds",
        way["on"] == true,
        "the scene: on the way: {way}"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    wait_ticks(server, 1800).await?;
    let ordered = ask(server, now).await?;
    read(case, "ordered elsewhere on the way", &ordered);
    check!(
        "defense/stoprounds",
        ordered["left"] == 200 && ordered["x"].as_i64().is_some_and(|x| x >= 17),
        "an order on the way wins: {ordered}"
    );

    // Nothing to go for: twenty bites in a second ask for one plan, and rounds put there afterwards are found.
    ask(server, "say('carry on') rcon.print('{}')").await?;
    let dry = format!(
        "{bare} storage.t_chest.clear_items_inside() say('stop') local K=mod('kit') local n,was=0,K.fetch_plan K.fetch_plan=function(...) n=n+1 return was(...) end for i=1,20 do {BITE} end K.fetch_plan=was rcon.print(helpers.table_to_json({{plans=n}}))"
    );
    let asked = ask(server, &dry).await?;
    read(case, "twenty bites with no rounds near", &asked);
    check!(
        "defense/stoprounds",
        asked["plans"] == 1,
        "one look for twenty bites: {asked}"
    );
    let before = ask(server, now).await?;
    ask(
        server,
        "storage.t_chest.insert{name='firearm-magazine',count=200} rcon.print('{}')",
    )
    .await?;
    wait_ticks(server, 600).await?;
    ask(server, &format!("{BITE}rcon.print('{{}}')")).await?;
    wait_ticks(server, 1800).await?;
    let later = ask(server, now).await?;
    read(case, "rounds put there afterwards", &later);
    check!(
        "defense/stoprounds",
        later["loaded"] == true && later["once"].as_i64() == before["once"].as_i64().map(|n| n + 1),
        "what is put there afterwards is found: {before} {later}"
    );

    // A chest past worms that are sure death: it doesn't go, under a new Stop neither. With them gone the same Stop sends it.
    let worms = "for i=-2,2 do s.create_entity{name='behemoth-worm-turret',position={-56,i*4},force='enemy'} end ";
    let none = "for _,w in ipairs(s.find_entities_filtered{name='behemoth-worm-turret'}) do w.destroy() end ";
    let before = ask(server, now).await?;
    ask(
        server,
        &format!("{worms}{bare} say('stop') {BITE}rcon.print('{{}}')"),
    )
    .await?;
    wait_ticks(server, 600).await?;
    // (Asked alone first: `ask` needs a body, and a dead engineer would end the case in a Lua error.)
    let body = modj(server, "local e=storage.engineers[0].entity rcon.print(helpers.table_to_json({died=not (e and e.valid)}))").await?;
    check!(
        "defense/stoprounds",
        body["died"] == false,
        "no trip to a sure death: it went and died on the way: {body}"
    );
    let deadly = ask(server, now).await?;
    read(case, "bitten with sure death round the chest", &deadly);
    check!(
        "defense/stoprounds",
        deadly["left"] == 200
            && deadly["x"] == 0
            && deadly["idle"] == true
            && deadly["once"] == before["once"],
        "no trip to a sure death: {before} {deadly}"
    );
    ask(server, &format!("{none}{BITE}rcon.print('{{}}')")).await?;
    wait_ticks(server, 1800).await?;
    let safe = ask(server, now).await?;
    read(case, "bitten again with the worms gone", &safe);
    check!(
        "defense/stoprounds",
        safe["loaded"] == true && safe["once"].as_i64() == before["once"].as_i64().map(|n| n + 1),
        "the scene: with them gone it goes: {before} {safe}"
    );
    Ok(())
}
