//! Defense: the `defense`, `fortify` and `drive` tools on flat Nauvis ground. `arm` equips and fills an armor's grid with what it
//! really fits; `fortify` puts turrets exactly on the asked ring, loaded, with walls outside, and a wave of biters dies on it; the
//! ammo upkeep reloads a drained turret (and says so when it can't get ammo); artillery switches mode and a manual flare makes it fire;
//! a car and a spidertron take the engineer 60+ tiles around a lake and it gets out when asked. `CASE=arm,fortify,biters,upkeep,
//! artillery,vehicle,loadout` runs some (the later ones need the earlier fortify).
use super::util::{Feed, flat, modj, modl};
use crate::case::number;
use crate::harness::{Session, with_session};
use crate::planets;
use crate::server::{Server, StartOptions};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};

mod acid;
mod arm;
mod arms;
mod attacks;
mod capsules;
mod clear;
mod combatfix;
mod fights;
mod fortify;
mod kit;
mod layout;
mod natives;
mod perf;
mod siege;
mod targets;
mod vehicle;

use acid::*;
use arm::*;
use arms::*;
use attacks::*;
use capsules::*;
use clear::*;
use combatfix::*;
use fights::*;
use fortify::*;
use kit::*;
use layout::*;
use natives::*;
use perf::*;
use siege::*;
use targets::*;
use vehicle::*;

pub async fn run() -> R<()> {
    with_session("defense", async |session: &Session| {
        if std::env::var("CASE").map_or(true, |v| !matches!(v.trim(), "perf" | "perfchart")) {
            session.server(StartOptions::port(34442), body).await?;
        }
        if wanted("loadout") {
            let mut o = StartOptions::port(34446);
            o.space_age = true;
            session.server(o, loadout).await?;
        }
        if wanted("threat") {
            let mut o = StartOptions::port(34450);
            o.space_age = true;
            session.server(o, damage_reading).await?;
        }
        // (The owner's combat mods, read-only from FACTORIO_MODS; skipped without it.)
        if wanted("combat") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34451)?;
                session.server(o, families).await?;
            } else {
                println!("defense/combat skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("capsules") {
            session.server(StartOptions::port(34452), capsules).await?;
        }
        if wanted("clear") {
            session.server(StartOptions::port(34448), clear).await?;
        }
        if std::env::var("CASE").is_ok_and(|v| v.split(',').any(|c| c.trim() == "perf")) {
            // (Not part of the default run: a measurement. FACTORIO_MODS makes it the owner's modpack.)
            let o = if std::env::var_os("FACTORIO_MODS").is_some() {
                super::combat_dump::combat_options("nauvis", 34475)?
            } else {
                StartOptions::port(34475)
            };
            session.server(o, perf).await?;
        }
        // (events_combat's damage scope: an impact on something that is no engineer's force's does no defense work.)
        if wanted("damagescope") {
            session
                .server(StartOptions::port(34478), damage_scope)
                .await?;
        }
        // (events_ticks' slots: cheap, a few hundred ticks of game time.)
        if wanted("slots") {
            session.server(StartOptions::port(34477), slots).await?;
        }
        if std::env::var("CASE").is_ok_and(|v| v.split(',').any(|c| c.trim() == "perfchart")) {
            let o = if std::env::var_os("FACTORIO_MODS").is_some() {
                super::combat_dump::combat_options("nauvis", 34476)?
            } else {
                StartOptions::port(34476)
            };
            session.server(o, perfchart).await?;
        }
        if wanted("mixed") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34454)?;
                session.server(o, mixed).await?;
            } else {
                println!("defense/mixed skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("aim") {
            session.server(StartOptions::port(34455), aim).await?;
        }
        if wanted("grenades") {
            session.server(StartOptions::port(34456), grenades).await?;
        }
        if wanted("spacing") {
            session.server(StartOptions::port(34472), spacing).await?;
        }
        if wanted("layers-gun") {
            session
                .server(StartOptions::port(34471), layers_gun)
                .await?;
        }
        if wanted("reload") {
            session.server(StartOptions::port(34470), reload).await?;
        }
        if wanted("gridkeep") {
            session.server(StartOptions::port(34469), gridkeep).await?;
        }
        if wanted("choice") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34467)?;
                session.server(o, choice).await?;
            } else {
                println!("defense/choice skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("atomic") {
            session.server(StartOptions::port(34468), atomic).await?;
        }
        if wanted("siege") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34466)?;
                session.server(o, siege).await?;
            } else {
                println!("defense/siege skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("layers") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", 34465)?;
                session.server(o, layers).await?;
            } else {
                println!("defense/layers skipped: set FACTORIO_MODS to run it");
            }
        }
        if wanted("target") {
            session.server(StartOptions::port(34464), target).await?;
        }
        if wanted("basedrive") {
            session.server(StartOptions::port(34463), basedrive).await?;
        }
        if wanted("outmatched") {
            session
                .server(StartOptions::port(34462), outmatched)
                .await?;
        }
        if wanted("research") {
            session.server(StartOptions::port(34461), research).await?;
        }
        if wanted("priority") {
            session.server(StartOptions::port(34460), priority).await?;
        }
        if wanted("roamers") {
            session.server(StartOptions::port(34459), roamers).await?;
        }
        if wanted("combatfix") {
            let mut o = StartOptions::port(34473);
            o.fixture_mods = vec![narrow_turret_mod()];
            session.server(o, combatfix).await?;
        }
        if wanted("arms") {
            session.server(StartOptions::port(34477), arms).await?;
        }
        if wanted("armchests") {
            session.server(StartOptions::port(34458), armchests).await?;
        }
        if wanted("discharge") {
            session.server(StartOptions::port(34457), discharge).await?;
        }
        if wanted("fights") {
            session.server(StartOptions::port(34453), fights).await?;
        }
        if wanted("gleba") {
            session
                .server(planets::options("gleba", 34449)?, gleba_nest)
                .await?;
        }
        if wanted("storm") {
            session
                .server(planets::options("fulgora", 34446)?, storm)
                .await?;
        }
        if wanted("lignumis") {
            session
                .server(planets::options("lignumis", 34444)?, lignumis)
                .await?;
        }
        Ok(())
    })
    .await
}

pub(super) const E: &str = "game.surfaces[1].find_entities_filtered{type=\"character\"}[1]";

pub(super) fn wanted(case: &str) -> bool {
    match std::env::var("CASE") {
        Ok(v) if !v.is_empty() => v.split(',').any(|c| c.trim() == case),
        _ => true,
    }
}

/// The owner pings a spot (this request): the chests within a few tiles of it are the engineer's to take from (jobs.allowed_chests).
pub(super) async fn ping_at(server: &Server, x: f64, y: f64) -> R<()> {
    server
        .mod_lua(&format!("storage.pings=storage.pings or {{}} storage.pings[0]={{{{x={x},y={y},surface=game.surfaces[1].name,tick=game.tick+1,by='owner',index=1}}}} rcon.print(1)"))
        .await?;
    Ok(())
}

pub(super) async fn num(server: &Server, code: &str) -> R<f64> {
    Ok(number(&server.lua(code).await?))
}

pub(super) async fn tool(feed: &Feed, name: &str, args: Value) -> R<Value> {
    let r = feed.game.tool(name, args).await?;
    if !r.ok {
        return Err(format!("{name} failed: {}", r.error));
    }
    Ok(r.result)
}

async fn body(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-test"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.speed=5 rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    // The standing kit is off while the older cases run (they count the engineer's plates and items); the kit cases turn it on.
    set_kit(server, false).await?;

    if wanted("arm") {
        arm(server, &mut feed).await?;
    }
    if wanted("fortify") || wanted("biters") || wanted("upkeep") {
        fortify(server, &mut feed).await?;
    }
    if wanted("counters") {
        counters(server, &mut feed).await?;
    }
    if wanted("artillery") {
        artillery(server, &mut feed).await?;
    }
    if wanted("vehicle") {
        vehicle(server, &mut feed).await?;
    }
    if wanted("attacked") {
        attacked(server, &mut feed).await?;
    }
    if wanted("scripted") {
        scripted_damage(server, &mut feed).await?;
    }
    if wanted("kit") {
        kit(server, &mut feed).await?;
    }
    if wanted("heal") {
        heal(server, &mut feed).await?;
    }
    if wanted("acid") {
        acid(server).await?;
    }
    if wanted("kiting") {
        kiting(server).await?;
        chased(server).await?;
    }
    if wanted("vweapons") {
        vehicle_weapons(server, &mut feed).await?;
    }
    if wanted("shotgun") {
        shotgun(server).await?;
    }
    if wanted("crafted") {
        crafted(server, &mut feed).await?;
    }
    if wanted("carried") {
        carried(server, &mut feed).await?;
    }
    if wanted("capprobe") {
        capsule_probe(server).await?;
    }
    Ok(())
}
