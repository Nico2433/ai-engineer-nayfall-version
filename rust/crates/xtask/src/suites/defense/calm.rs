//! Whether enemies are near enough to matter (combat/calm): each enemy counts by its own reach, a mod's too.
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("calmworm") {
        session.server(options(), big).await?;
    }
    if wanted("calmsmall") {
        session.server(options(), small).await?;
    }
    if wanted("calmmodded") {
        let mut o = options();
        o.fixture_mods = vec![long_reach_mod()];
        session.server(o, modded).await?;
    }
    Ok(())
}

/// A unit that shoots 43 tiles, as a mod may have one.
fn long_reach_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name": "long-reach-fixture", "version": "1.0.0", "title": "Long reach", "author": "test", "factorio_version": "2.1", "dependencies": ["base"]}"#;
    let data = "local u = table.deepcopy(data.raw.unit['small-biter']) u.name = 'long-reach-biter' u.attack_parameters.range = 43 data:extend{u}";
    (
        "long-reach-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

async fn big(server: &Server) -> R<()> {
    under_fire(server, "defense/calmworm", "big-worm-turret").await
}

async fn modded(server: &Server) -> R<()> {
    under_fire(server, "defense/calmmodded", "long-reach-biter").await
}

/// A turret nearly dry with `foe` 40 tiles from it, the engineer beside it at other work: it is under fire, and is handed rounds.
async fn under_fire(server: &Server, case: &str, foe: &str) -> R<()> {
    let _feed = kitnext::world(server).await?;
    holds::field(server, "{'firearm-magazine',100}").await?;
    let got = modl(server, &format!(
        "local r=storage.engineers[0] local e=r.entity local s=e.surface \
         local t=s.create_entity{{name='gun-turret',position={{3,0}},force=e.force}} mod('core.built').add(r,t) \
         local i=t.get_inventory(defines.inventory.turret_ammo) i.insert{{name='firearm-magazine',count=2}} \
         local x=s.create_entity{{name='{foe}',position={{43,0}},force='enemy'}} x.destructible=false \
         r.job={{kind='steps',steps={{}}}} mod('defense').tick() r.job=nil rcon.print(i.get_item_count())"
    ))
    .await?;
    let n: u32 = got.trim().parse().unwrap_or(0);
    check!(case, n > 2, "loaded at once, {foe} 40 tiles off: {got}");
    Ok(())
}

/// A small worm 40 tiles from the engineer doesn't reach it: better rounds are still put into its turret.
async fn small(server: &Server) -> R<()> {
    let case = "defense/calmsmall";
    let _feed = kitnext::world(server).await?;
    holds::field(server, "{'piercing-rounds-magazine',100}").await?;
    let got = modl(server,
        "local r=storage.engineers[0] local e=r.entity local s=e.surface \
         local t=s.create_entity{name='gun-turret',position={-4,0},force=e.force} mod('core.built').add(r,t) \
         t.get_inventory(defines.inventory.turret_ammo).insert{name='firearm-magazine',count=20} \
         local x=s.create_entity{name='small-worm-turret',position={40,0},force='enemy'} x.destructible=false \
         mod('defense').tick() local j=r.job rcon.print(j and j.describe or 'nothing') r.job=nil",
    )
    .await?;
    check!(
        case,
        got.trim() != "nothing",
        "it sets about the turret: {got}"
    );
    Ok(())
}
