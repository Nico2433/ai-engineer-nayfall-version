//! The engineer travelling by rocket as a player does (Space Age; docs/research/space-travel.md), on a flat Nauvis with a powered rocket silo and a
//! space platform above it. Part one: nothing remembered asks which ship; a full pack with no chest is refused and nothing is lost; with a
//! chest it empties the pack (only the armor, its grid and the guns stay), rides up to the hub and stays in it; tools that need the
//! ground say where it is; the memory text and observe work aboard. The world is saved there. Part two (loaded): still in the hub;
//! busy hatches wait; an enemy at the spawn is said first; down to the spawn with nothing but what it wears; up again and down to a cargo
//! landing pad; a platform deleted with it aboard is a death said as it is.
use super::util::modj;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

mod aboard;
mod graves;
mod landing;
use aboard::part_one;
use landing::part_two;

const T: &str = "travel";
const REC: &str = "storage.engineers[mod('util').first_engineer(0)]";

pub async fn run() -> R<()> {
    with_session("travel", async |s: &Session| {
        let save = root().join(".local").join("travel-save.zip");
        std::fs::create_dir_all(save.parent().expect("a parent")).map_err(|e| e.to_string())?;
        let _remove = RemoveOnDrop(save.clone());
        let mut first = StartOptions::port(ports::TRAVEL);
        first.space_age = true;
        s.server(first, async |server: &Server| part_one(server, &save).await)
            .await?;
        let mut again = StartOptions::port(ports::TRAVEL_2);
        again.space_age = true;
        again.save = Some(save.clone());
        s.server(again, async |server: &Server| {
            part_two(server).await?;
            graves::graves(server).await
        })
        .await?;
        super::travel_lignumis::run(s).await?;
        println!("Travel test passed.");
        Ok(())
    })
    .await
}

struct RemoveOnDrop(std::path::PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The mod's Lua with `mod` in scope, as JSON.
async fn m(server: &Server, code: &str) -> R<Value> {
    modj(server, code).await
}

async fn tool(server: &Server, name: &str, args: Value) -> R<(bool, Value, String)> {
    let r = server.game("travel").tool(name, args).await?;
    Ok((r.ok, r.result, r.error))
}

async fn tool_ok(server: &Server, name: &str, args: Value) -> R<Value> {
    let (ok, result, error) = tool(server, name, args.clone()).await?;
    check!(T, ok, "{name} {args} failed: {error}");
    Ok(result)
}

async fn refused(server: &Server, name: &str, args: Value, why: &str) -> R<String> {
    let (ok, _, error) = tool(server, name, args.clone()).await?;
    check!(
        T,
        !ok && error.contains(why),
        "{name} {args} fails with '{why}': {error}"
    );
    Ok(error)
}

/// How many `kind` events the engineer has been sent.
async fn events(server: &Server, kind: &str) -> R<Vec<Value>> {
    let v = m(
        server,
        &format!("local o = {{}} for _, e in ipairs(storage.events) do if e.kind == '{kind}' then o[#o + 1] = e.data or {{}} end end rcon.print(helpers.table_to_json({{list = o}}))"),
    )
    .await?;
    Ok(v["list"].as_array().cloned().unwrap_or_default())
}

/// A job's ends since `before` (`count_ends` earlier): the new `job_done` and `job_failed` events.
async fn job_ends(server: &Server, what: &str, before: (usize, usize)) -> R<Value> {
    server
        .until(what, 400.0, async || {
            let (d, f) = count_ends(server).await?;
            Ok((d + f > before.0 + before.1).then_some(()))
        })
        .await?;
    let done = events(server, "job_done").await?;
    let failed = events(server, "job_failed").await?;
    Ok(json!({"done": done[before.0..].to_vec(), "failed": failed[before.1..].to_vec()}))
}

async fn count_ends(server: &Server) -> R<(usize, usize)> {
    Ok((
        events(server, "job_done").await?.len(),
        events(server, "job_failed").await?.len(),
    ))
}

async fn state(server: &Server) -> R<Value> {
    m(
        server,
        &format!(
            "local r = {REC} local e = r.entity local armor = e.get_inventory(defines.inventory.character_armor)[1] \
             rcon.print(helpers.table_to_json({{valid = e.valid, surface = e.surface.name, hub = e.hub ~= nil, pod = e.cargo_pod ~= nil, x = e.position.x, y = e.position.y, \
             stage = r.travel and r.travel.stage, plates = e.get_item_count('iron-plate'), main_empty = e.get_main_inventory().is_empty(), \
             ammo_empty = e.get_inventory(defines.inventory.character_ammo).is_empty(), armor = armor.valid_for_read and armor.name or '', \
             grid = armor.valid_for_read and armor.grid and #armor.grid.equipment or 0, guns = e.get_inventory(defines.inventory.character_guns).get_item_count(), \
             job = r.job and r.job.describe, kit_given = r.kit_given}}))"
        ),
    )
    .await
}

fn setup() -> String {
    concat!(
        "local s=game.surfaces[1] s.peaceful_mode=true local f=game.forces.player f.research_all_technologies() game.speed=5 ",
        "for _,e in pairs(s.find_entities_filtered{area={{-80,-80},{80,80}}}) do e.destroy() end ",
        "local t={} for x=-80,80 do for y=-80,80 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
        "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end ",
        "local eei=s.create_entity{name='electric-energy-interface',position={20,5},force=f} eei.power_production=100000000/60 eei.electric_buffer_size=1000000000 ",
        "s.create_entity{name='substation',position={20,0},force=f} s.create_entity{name='substation',position={24,-10},force=f} ",
        "s.create_entity{name='rocket-silo',position={32,0},force=f} ",
        "local p=f.create_space_platform{name='Probe Ship', planet='nauvis', starter_pack='space-platform-starter-pack'} p.apply_starter_pack() ",
        "rcon.print(p.hub and p.hub.valid and 'ok' or 'no hub')",
    )
    .to_string()
}

/// A rocket ready in the silo (its parts set, then the game builds the rocket).
const READY_SILO: &str = "local silo=game.surfaces[1].find_entities_filtered{type='rocket-silo'}[1] silo.rocket_parts=silo.prototype.rocket_parts_required rcon.print(1)";

async fn silo_ready(server: &Server) -> R<()> {
    server.lua(READY_SILO).await?;
    server
        .until("the silo to have a rocket ready", 120.0, async || {
            let v = server
                .lua("local s=game.surfaces[1].find_entities_filtered{type='rocket-silo'}[1] for k,v in pairs(defines.entity_status) do if v==s.status then rcon.print(k) return end end")
                .await?;
            Ok((v.trim() == "waiting_to_launch_rocket").then_some(()))
        })
        .await
}
