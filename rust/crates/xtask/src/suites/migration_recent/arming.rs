//! Two saves in the middle of arming, made by a release that arms in stages (0.2.80 on): a sally that has armed its first gun
//! and stands in `sally_fill`, and a kit pass past its `arm` stage. Both go on under the mod under test. `CASE=arming` runs only
//! these.
use super::{CASE, lua, no_errors};
use crate::harness::Session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check, check_eq};
use std::path::PathBuf;

/// Flat ground, no enemies, the engineer with armor, two guns and their rounds, not yet armed.
const GROUND: &str = concat!(
    "local s=game.surfaces[1] s.peaceful_mode=true for _,x in pairs(s.find_entities_filtered{area={{-60,-60},{70,60}}}) do if x.type~='character' then x.destroy() end end ",
    "local t={} for x=-60,69 do for y=-60,59 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "local rec=storage.engineers[0] local e=rec.entity e.clear_items_inside() e.teleport({0,0}) rec.defense=rec.defense or {} ",
    "for _,i in ipairs({{'heavy-armor',1},{'submachine-gun',1},{'firearm-magazine',100},{'shotgun',1},{'shotgun-shell',100}}) do e.insert{name=i[1],count=i[2]} end ",
);

/// A belt of its own with biters by it that bite it once: somebody goes.
const BITTEN: &str = concat!(
    "rec.defense.kit_on=true local b=s.create_entity{name='transport-belt',position={40.5,0.5},force=e.force} local first ",
    "for i=1,3 do local u=s.create_entity{name='small-biter',position={42+i*0.6,0.5},force='enemy'} u.disabled_by_script=true first=first or u end ",
    "game.tick_paused=true b.damage(1,game.forces.enemy,'physical',first) rcon.print('ok')",
);

const IN_FILL: &str = "local j=storage.engineers[0].job if j and j.stage=='sally_fill' then game.ticks_to_run=0 rcon.print('yes') \
    else game.ticks_to_run=1 rcon.print(tostring(j and (j.stage or j.kind))) end";
const PAST_ARM: &str = "local r=storage.engineers[0].defense.kit_run if r and r.stage==5 then game.ticks_to_run=0 rcon.print('yes') \
    else game.ticks_to_run=1 rcon.print(tostring(r and r.stage)) end";

/// The job's kind and stage, the biters left, and what is in the first two gun slots.
const STAND: &str = "local rec=storage.engineers[0] local e=rec.entity local j=rec.job \
    local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) local o={} \
    for i=1,2 do o[i]=(g[i].valid_for_read and g[i].name or '-')..'/'..(a[i].valid_for_read and a[i].name or '-') end \
    local run=rec.defense and rec.defense.kit_run \
    rcon.print(tostring(j and (j.stage or j.kind))..' '..game.surfaces[1].count_entities_filtered{force='enemy',type='unit',area={{20,-20},{70,20}}}..' '..tostring(run and run.stage)..' '..table.concat(o,' '))";

/// The old release sets the scene and is saved, paused, at the tick `there` says yes.
async fn save(
    session: &Session,
    old_mod: PathBuf,
    to: &OwnSave,
    scene: String,
    there: &str,
) -> R<()> {
    let mut o = StartOptions::port(ports::MIGRATION);
    o.mod_dir = Some(old_mod);
    session
        .server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            server
                .game("mig-a")
                .test_spawn(Some((0.0, 0.0)), None, Some(0))
                .await?;
            check_eq!(CASE, lua(server, &scene).await?, "ok", "the scene");
            server
                .until("the arming to be half done", 120.0, async || {
                    Ok((lua(server, there).await? == "yes").then_some(()))
                })
                .await?;
            no_errors(server)?;
            server.keep_save(to).await
        })
        .await
}

pub(super) async fn run(session: &Session, old_mod: PathBuf) -> R<()> {
    // A sally that stands in `sally_fill`: the stage is still known, and it goes on to the biters.
    let sally = OwnSave::new("migration-save-sally")?;
    let scene = format!("{GROUND} {BITTEN}");
    save(session, old_mod.clone(), &sally, scene, IN_FILL).await?;
    let mut o = StartOptions::port(ports::MIGRATION_2);
    o.save = Some(sally.to_path_buf());
    o.mod_version = Some("0.2.99".into());
    session
        .server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            let loaded = lua(server, STAND).await?;
            check!(
                CASE,
                loaded.starts_with("sally_fill 3 "),
                "loaded in `sally_fill`: {loaded}"
            );
            server
                .lua("game.tick_paused=false game.speed=4 rcon.print(1)")
                .await?;
            server
                .until("the sally to end with the biters dead", 90.0, async || {
                    no_errors(server)?;
                    let got = lua(server, STAND).await?;
                    Ok(got.starts_with("nil 0 ").then_some(()))
                })
                .await?;
            no_errors(server)
        })
        .await?;
    // A kit pass past `arm`: a change of version drops it (kit_stock.forget_missing) and the next one arms every slot.
    let kit = OwnSave::new("migration-save-kitpass")?;
    let scene = format!("{GROUND} rec.defense.kit_on=true game.tick_paused=true rcon.print('ok')");
    save(session, old_mod, &kit, scene, PAST_ARM).await?;
    let mut o = StartOptions::port(ports::MIGRATION_2);
    o.save = Some(kit.to_path_buf());
    o.mod_version = Some("0.2.99".into());
    session
        .server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            let loaded = lua(server, STAND).await?;
            check!(
                CASE,
                loaded.split(' ').nth(2) == Some("nil"),
                "the pass under way was dropped at load: {loaded}"
            );
            server
                .lua("game.tick_paused=false game.speed=4 rcon.print(1)")
                .await?;
            server
                .until("both guns to be in and loaded", 90.0, async || {
                    no_errors(server)?;
                    let got = lua(server, STAND).await?;
                    Ok((got.contains("submachine-gun/firearm-magazine")
                        && got.contains("shotgun/shotgun-shell"))
                    .then_some(()))
                })
                .await?;
            no_errors(server)
        })
        .await
}
