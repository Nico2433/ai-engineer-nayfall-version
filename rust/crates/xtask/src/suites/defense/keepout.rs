//! Where a mod takes away what is built near an enemy (the stand-in guard of `guncreep`, 29 tiles): nothing is built there, and what
//! a mod takes elsewhere leaves no copy behind.
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = |fixtures| {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o.fixture_mods = fixtures;
        o
    };
    if wanted("keepout") {
        let o = options(vec![siege_supplies::creep_fixture()]);
        session.server(o, keep_out).await?;
    }
    if wanted("keepcopy") {
        let mut f = siege_supplies::creep_fixture();
        f.0 = "aie-stranger".into();
        f.1[0].1 = f.1[0]
            .1
            .replace("aai-programmable-vehicles", "aie-stranger");
        session.server(options(vec![f]), taken_by_stranger).await?;
    }
    if wanted("keepitem") {
        session.server(options(vec![]), item_under).await?;
    }
    Ok(())
}

/// An empty field, an engineer at x = `at` with turrets and rounds, a spawner at (56, 0).
async fn scene(server: &Server, at: i32, nest: bool) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface mod('jobs').cancel(r) r.job=nil r.engage=nil r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{{at},0}}) e.health=e.max_health e.destructible=false \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} \
         e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='piercing-rounds-magazine',count=50}} \
         for n,c in pairs({{['gun-turret']=8,['piercing-rounds-magazine']=100,['small-electric-pole']=5}}) do e.insert{{name=n,count=c}} end \
         if {nest} then local x=s.create_entity{{name='biter-spawner',position={{56,0}},force='enemy'}} x.disabled_by_script=true end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

async fn count(server: &Server, code: &str) -> R<String> {
    Ok(modl(
        server,
        &format!("local e={E} local s=e.surface rcon.print({code})"),
    )
    .await?
    .trim()
    .to_string())
}

const LYING: &str = "s.count_entities_filtered{type='item-entity'}";
const TURRETS: &str = "s.count_entities_filtered{name='gun-turret'}";

/// The guard known by its pack: nothing is built where it would take it.
pub(super) async fn keep_out(server: &Server) -> R<()> {
    let case = "defense/keepout";
    let mut feed = kitnext::world(server).await?;
    const TAKEN: &str = "remote.call('aie-creep','taken')";

    // Its enemy side inside the guard altogether: refused with the reason.
    scene(server, 24, true).await?;
    let asked = feed
        .game
        .tool("fortify", json!({"x": 24, "y": 0, "urgent": true}))
        .await?;
    check!(
        case,
        !asked.ok && asked.error.contains("remove what I build within 29 tiles"),
        "fortify inside: {} {}",
        asked.ok,
        asked.error
    );
    // Partly inside: built outside it.
    scene(server, 18, true).await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let asked = feed
        .game
        .tool("fortify", json!({"x": 18, "y": 0, "urgent": true}))
        .await?;
    check!(case, asked.ok, "fortify: {}", asked.error);
    server.lua("game.speed=10 rcon.print(1)").await?;
    feed.until(server, "fortify", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let (taken, up) = (count(server, TAKEN).await?, count(server, TURRETS).await?);
    check!(
        case,
        taken == "0" && up != "0",
        "fortify by a nest builds only outside the guard: {taken} taken, {up} up, {}",
        asked.result
    );

    // The reflex, chased there: no turret can go down, so it doesn't go to put them down.
    server.lua("game.speed=1 rcon.print(1)").await?;
    scene(server, 36, true).await?;
    let before = count(server, TAKEN).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local u=e.surface.create_entity{{name='behemoth-biter',position={{36,12}},force='enemy'}} u.commandable.set_command{{type=defines.command.attack,target=e}} \
         mod('jobs').over(r,'evade',{{kind='evade',defense='evade',started=game.tick,last_seen=game.tick}}) rcon.print(1)"
    ))
    .await?;
    wait_ticks(server, 60).await?;
    let stance = count(
        server,
        "tostring(storage.engineers[0].job and storage.engineers[0].job.stance)",
    )
    .await?;
    let taken = count(server, TAKEN).await?;
    check!(
        case,
        taken == before && stance != "to turrets",
        "chased inside the guard: {stance}, {taken} taken (was {before})"
    );

    // A pole asked for inside: refused in words, nothing built.
    scene(server, 36, true).await?;
    let asked = feed
        .game
        .tool(
            "place",
            json!({"item": "small-electric-pole", "x": 40.5, "y": 0.5}),
        )
        .await?;
    wait_ticks(server, 300).await?;
    let taken_now = count(server, TAKEN).await?;
    check!(
        case,
        !asked.ok
            && asked.error.contains("remove what I build within 29 tiles")
            && taken_now == taken,
        "a pole inside: {} {} ({taken_now} taken, was {taken})",
        asked.ok,
        asked.error
    );
    Ok(())
}

/// A guard no pack knows: what it takes is still in the pack, and the copy it drops isn't left there.
pub(super) async fn taken_by_stranger(server: &Server) -> R<()> {
    let case = "defense/keepcopy";
    let _feed = kitnext::world(server).await?;
    scene(server, 36, true).await?;
    modl(
        server,
        "local r=storage.engineers[0] mod('defense').h.drop_turrets(r,{x=56,y=0}) rcon.print(1)",
    )
    .await?;
    let held = count(server, "e.get_item_count('gun-turret')").await?;
    let lying = count(server, LYING).await?;
    let taken = count(server, "remote.call('aie-creep','taken')").await?;
    check!(
        case,
        taken != "0" && held == "8" && lying == "0",
        "taken {taken}: {held} turrets held, {lying} left lying"
    );
    // (Turrets that lay there before are somebody's: they stay, and only the copy goes.)
    modl(server, "local e=storage.engineers[0].entity for x=-2,2 do e.surface.create_entity{name='item-on-ground',position={e.position.x+x*2,2},stack={name='gun-turret',count=1}} end rcon.print(1)").await?;
    let before = count(server, LYING).await?;
    modl(
        server,
        "local r=storage.engineers[0] mod('defense').h.drop_turrets(r,{x=56,y=0}) rcon.print(1)",
    )
    .await?;
    let lying = count(server, LYING).await?;
    let more = count(server, "remote.call('aie-creep','taken')").await?;
    println!("keepcopy: {before} lay there, {lying} after {more} taken (was {taken})");
    check!(
        case,
        more != taken && lying == before,
        "{before} turrets lay there, {lying} after {more} taken (was {taken})"
    );
    Ok(())
}

/// An item lying on a turret's spot, no guard: the build goes up and the item is in the pack, as a player's build leaves it.
pub(super) async fn item_under(server: &Server) -> R<()> {
    let case = "defense/keepitem";
    let _feed = kitnext::world(server).await?;
    scene(server, 0, false).await?;
    modl(server, "local r=storage.engineers[0] local s=r.entity.surface s.create_entity{name='item-on-ground',position={6,0},stack={name='coal',count=1}} rcon.print(1)").await?;
    let said = modl(server, "local r=storage.engineers[0] local ok,why=pcall(mod('tool/tools').run,0,'place',{item='gun-turret',x=6,y=0}) rcon.print(tostring(ok)..' '..serpent.line(why))").await?;
    wait_ticks(server, 300).await?;
    let (up, coal, lying) = (
        count(server, TURRETS).await?,
        count(server, "e.get_item_count('coal')").await?,
        count(server, LYING).await?,
    );
    check!(
        case,
        up == "1" && coal == "1" && lying == "0",
        "built over the item: {up} up, {coal} coal held, {lying} lying, {said}"
    );
    Ok(())
}
