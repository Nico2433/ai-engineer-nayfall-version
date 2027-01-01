//! Defense: the `defense`, `fortify` and `drive` tools on flat Nauvis ground. `arm` equips and fills an armor's grid with what it
//! really fits; `fortify` puts turrets exactly on the asked ring, loaded, with walls outside, and a wave of biters dies on it; the
//! ammo upkeep reloads a drained turret (and says so when it can't get ammo); artillery switches mode and a manual flare makes it fire;
//! a car and a spidertron take the engineer 60+ tiles around a lake and it gets out when asked. `CASE=arm,fortify,biters,upkeep,
//! artillery,vehicle,loadout,audit` runs some (the later ones need the earlier fortify).
use super::util::lua_num as num;
use super::util::{Feed, each, flat, list, modj, modl, tick, wait_ticks};
use crate::case::{Selection, filter, number, select, skip};
use crate::harness::{Session, with_session};
use crate::planets;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::sync::OnceLock;

mod acid;
mod arm;
mod armlevels;
mod arms;
pub(super) mod artygun;
mod artyhold;
mod asked;
mod attacks;
mod audit;
mod audits;
mod bites;
mod byname;
mod bystanders;
mod c79;
mod calm;
mod capsules;
mod clear;
mod clear_ends;
mod clear_read;
mod combatfix;
mod corpse_read;
mod crossfire;
mod fights;
mod flee;
mod fortify;
mod ground;
mod guard;
mod helping;
mod holds;
mod hunt;
mod keepout;
mod kit;
mod kitammo;
mod kitchests;
mod kitnext;
mod layout;
mod meets;
mod mends;
mod natives;
mod older;
mod overrun;
mod ownblast;
mod pellets;
mod perf;
mod powered;
mod reach;
mod reading;
mod reloads;
mod remote;
mod repairlist;
mod sally;
mod scorched;
mod searches;
mod seat;
mod siege;
mod siege_acid;
mod siege_far;
mod siege_follow;
mod siege_guns;
mod siege_mends;
mod siege_muster;
mod siege_stand;
mod siege_supplies;
mod siege_support;
mod storm_under;
mod targets;
mod trip_ways;
mod turrets;
mod upgrades;
pub(super) mod vehammo;
mod vehicle;
mod whofires;
mod worlds;

use acid::*;
use arm::*;
use arms::*;
use artygun::*;
use artyhold::*;
use asked::*;
use attacks::*;
use audit::*;
use audits::*;
use bites::*;
use byname::{byname, renamed_recipes_mod};
use bystanders::bystanders;
use c79::*;
use capsules::*;
use clear::*;
use combatfix::*;
use fights::*;
use fortify::*;
use ground::*;
use hunt::hunt;
use kit::*;
use kitammo::{
    bomb_held, clear_sizing, fast_rounds, fly_past, trip_loads, upgrade_holds, worm_walk,
};
use kitchests::*;
use kitnext::*;
use layout::*;
use mends::*;
use natives::*;
use perf::*;
use powered::*;
use reach::*;
use reading::{posts, reading};
use reloads::*;
use remote::*;
use repairlist::repair_list;
use sally::*;
use scorched::scorched;
use searches::searches;
use siege::*;
use siege_support::*;
use storm_under::storm_under;
use targets::*;
use turrets::*;
use upgrades::*;
use vehammo::*;
use vehicle::*;

/// A case that needs the owner's mods, left out without them: the run is then only `part` of the suite.
fn no_mods(case: &str) {
    crate::case::narrow();
    skip(case, "set FACTORIO_MODS");
}

pub async fn run() -> R<()> {
    let _ = ASKED.set(select("CASE", CASES)?);
    with_session("defense", async |session: &Session| {
        if crate::case::selector("CASE").is_none_or(|v| !matches!(v.trim(), "perf" | "perfchart")) {
            // (A measurement against another release of the mod: `KITE_REF=v0.2.76 CASE=kitetrace`.)
            let o = older::options(ports::DEFENSE_BODY)?;
            session.server(o, body).await?;
        }
        // (Remote driving: the engine's facts, the tool with a fixture mod, the owner's modded vehicles.)
        if wanted("remote-engine") {
            session
                .server(StartOptions::port(ports::DEFENSE_REMOTE), remote_engine)
                .await?;
        }
        if wanted("remote") {
            let mut o = StartOptions::port(ports::DEFENSE_REMOTE + 2);
            o.fixture_mods = vec![remote_fixture_mod()];
            session.server(o, remote).await?;
        }
        if wanted("remote-mods") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", ports::DEFENSE_REMOTE + 4)?;
                session.server(o, remote_mods).await?;
            } else {
                no_mods("remote-mods");
            }
        }
        // (Grid, vehicle, memory, roster and travel fixes; with qualities.)
        if wanted("audit") {
            let mut o = StartOptions::port(ports::DEFENSE_AUDIT);
            o.space_age = true;
            session.server(o, audit).await?;
        }
        if wanted("loadout") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, loadout).await?;
        }
        // (The kit's own worlds, with Space Age for its seeds and equipment.)
        if wanted("gridoffer") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, grid_offer).await?;
        }
        if wanted("kitfuel") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, kit_fuel).await?;
        }
        if wanted("slotamount") {
            session
                .server(StartOptions::port(ports::DEFENSE_LOADOUT), slot_amount)
                .await?;
        }
        if wanted("blast") {
            session
                .server(
                    StartOptions::port(ports::DEFENSE_LOADOUT),
                    ownblast::own_blast,
                )
                .await?;
        }
        if wanted("vehfuel") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, vehicle_fuel).await?;
        }
        if wanted("turretammo") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, turret_ammo).await?;
        }
        if wanted("upgradewaits") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, upgrade_waits).await?;
        }
        if wanted("overrun") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, overrun::overrun).await?;
        }
        if wanted("upgradeahead") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, upgrade_ahead).await?;
        }
        if wanted("reading") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, reading).await?;
        }
        if wanted("gunpart") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, gun_part).await?;
        }
        for (name, ahead) in [("upgradeholds", true), ("clearsizing", false)] {
            if wanted(name) {
                let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
                o.space_age = true;
                if ahead {
                    session.server(o, upgrade_holds).await?;
                } else {
                    session.server(o, clear_sizing).await?;
                }
            }
        }
        if wanted("wormwalk") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, worm_walk).await?;
        }
        repairlist::cases(session).await?;
        if wanted("triploads") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, trip_loads).await?;
        }
        if wanted("bombheld") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, bomb_held).await?;
        }
        if wanted("nopacks") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, no_packs).await?;
        }
        if wanted("craftsources") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, craft_sources).await?;
        }
        if wanted("craftslots") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, craft_slots).await?;
        }
        if wanted("kitrole") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, kit_role).await?;
        }
        if wanted("reloadquiet") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, reload_quiet).await?;
        }
        if wanted("reloadfire") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, reload_fire).await?;
        }
        if wanted("reloadbetter") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, reload_better).await?;
        }
        audit_cases(session).await?;
        if wanted("kitunread") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, kit_unread).await?;
        }
        siege_far::run(session).await?;
        if wanted("armfar") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, arm_far).await?;
        }
        if wanted("gunvalue") {
            let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
            o.space_age = true;
            session.server(o, gun_overkill).await?;
        }
        if wanted("threat") {
            let mut o = StartOptions::port(ports::DEFENSE_THREAT);
            o.space_age = true;
            session.server(o, damage_reading).await?;
        }
        if wanted("turrets") {
            let mut o = StartOptions::port(ports::DEFENSE_THREAT);
            o.space_age = true;
            session.server(o, turrets).await?;
        }
        if wanted("posts") {
            session
                .server(StartOptions::port(ports::DEFENSE_THREAT), posts)
                .await?;
        }
        if wanted("bites") {
            session
                .server(StartOptions::port(ports::DEFENSE_THREAT), bites)
                .await?;
        }
        // (The owner's combat mods, read-only from FACTORIO_MODS; skipped without it.)
        if wanted("combat") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", ports::DEFENSE_COMBAT)?;
                session.server(o, families).await?;
            } else {
                no_mods("combat");
            }
        }
        if wanted("capsules") {
            session
                .server(StartOptions::port(ports::DEFENSE_CAPSULES), capsules)
                .await?;
        }
        // A gun that shells nests is held, and a whole group is fired at. `VA`: volley or gun alone, or the measurements scene, cost and probe.
        if wanted("artyhold") {
            // (`KITE_REF=<commit>` runs the scene against another commit's mod, for the before-and-after table.)
            let o = older::options(ports::DEFENSE_CLEAR)?;
            // (An unknown `VA` is refused unless it is one of vehammo's, asked for in the same run.)
            if !ASKED.get().is_some_and(|a| a.names("vehammo")) {
                filter("VA", &VA)?;
            }
            match crate::case::selector("VA").as_deref() {
                Some("scene") => session.server(o, scene).await?,
                Some("volley") => session.server(o, volley).await?,
                Some("gun") => session.server(o, guns).await?,
                Some("cost") => session.server(o, cost).await?,
                Some("probe") => session.server(o, probe).await?,
                _ => {
                    session.server(o, artyhold).await?;
                    let o = StartOptions::port(ports::DEFENSE_CLEAR);
                    session.server(o, volley).await?;
                    let o = StartOptions::port(ports::DEFENSE_CLEAR);
                    session.server(o, guns).await?;
                }
            }
        }
        // (Opt-in: the vehicle's several ammos, `CASE=vehammo`.)
        if opt_in("vehammo") {
            // (`KITE_REF=<commit>` runs the same case against the mod of another commit, for before-and-after numbers.)
            let o = older::options(ports::DEFENSE_CLEAR)?;
            session.server(o, vehammo).await?;
        }
        if wanted("clear") {
            session
                .server(StartOptions::port(ports::DEFENSE_CLEAR), clear)
                .await?;
        }
        if opt_in("perf") {
            // (Not part of the default run: a measurement. FACTORIO_MODS makes it the owner's modpack.)
            let o = if std::env::var_os("FACTORIO_MODS").is_some() {
                super::combat_dump::combat_options("nauvis", ports::DEFENSE_PERF)?
            } else {
                StartOptions::port(ports::DEFENSE_PERF)
            };
            session.server(o, perf).await?;
        }
        // (events_combat's damage scope: an impact on something that is no engineer's force's does no defense work.)
        if wanted("damagescope") {
            session
                .server(StartOptions::port(ports::DEFENSE_DAMAGESCOPE), damage_scope)
                .await?;
        }
        // (Who sees to an attack and with how many turrets: no fight is played.)
        if wanted("guard") {
            // (`KITE_REF=<commit>` asks the same of another commit's mod: what the cases find wrong there.)
            let o = older::options(ports::DEFENSE_GUARD)?;
            session.server(o, guard::guard_cases).await?;
        }
        // (events_ticks' slots: cheap, a few hundred ticks of game time.)
        if wanted("slots") {
            session
                .server(StartOptions::port(ports::DEFENSE_SLOTS), slots)
                .await?;
        }
        if opt_in("perfchart") {
            let o = if std::env::var_os("FACTORIO_MODS").is_some() {
                super::combat_dump::combat_options("nauvis", ports::DEFENSE_PERFCHART)?
            } else {
                StartOptions::port(ports::DEFENSE_PERFCHART)
            };
            session.server(o, perfchart).await?;
        }
        if wanted("mixed") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", ports::DEFENSE_MIXED)?;
                session.server(o, mixed).await?;
            } else {
                no_mods("mixed");
            }
        }
        if wanted("aim") {
            session
                .server(StartOptions::port(ports::DEFENSE_AIM), aim)
                .await?;
        }
        if wanted("grenades") {
            session
                .server(StartOptions::port(ports::DEFENSE_GRENADES), grenades)
                .await?;
        }
        if wanted("spacing") {
            session
                .server(StartOptions::port(ports::DEFENSE_SPACING), spacing)
                .await?;
        }
        // (The game's own targeting, placed by the test itself: a measurement, not a test of the mod.)
        if opt_in("layers-gun") {
            session
                .server(StartOptions::port(ports::DEFENSE_LAYERS_GUN), layers_gun)
                .await?;
        }
        if wanted("reload") {
            session
                .server(StartOptions::port(ports::DEFENSE_RELOAD), reload)
                .await?;
        }
        if wanted("gridkeep") {
            session
                .server(StartOptions::port(ports::DEFENSE_GRIDKEEP), gridkeep)
                .await?;
        }
        if wanted("flypast") {
            session.server(fast_rounds(), fly_past).await?;
        }
        if wanted("choice") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", ports::DEFENSE_CHOICE)?;
                session.server(o, choice).await?;
            } else {
                no_mods("choice");
            }
        }
        if wanted("atomic") {
            session
                .server(StartOptions::port(ports::DEFENSE_ATOMIC), atomic)
                .await?;
        }
        if wanted("rocketwalled") {
            session
                .server(StartOptions::port(ports::DEFENSE_ATOMIC), rocket_walled)
                .await?;
        }
        if wanted("siege") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", ports::DEFENSE_SIEGE)?;
                session.server(o, siege).await?;
            } else {
                no_mods("siege");
            }
        }
        if wanted("siegesupport") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", ports::DEFENSE_SIEGE)?;
                session.server(o, siege_support).await?;
            } else {
                no_mods("siegesupport");
            }
        }
        if wanted("siegeshort") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", ports::DEFENSE_SIEGE)?;
                session.server(o, siege_short).await?;
            } else {
                no_mods("siegeshort");
            }
        }
        if wanted("turretsized") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", ports::DEFENSE_SIEGE)?;
                session.server(o, turrets_sized).await?;
            } else {
                no_mods("turretsized");
            }
        }
        if opt_in("layers") {
            if std::env::var_os("FACTORIO_MODS").is_some() {
                let o = super::combat_dump::combat_options("nauvis", ports::DEFENSE_LAYERS)?;
                session.server(o, layers).await?;
            } else {
                no_mods("layers");
            }
        }
        if wanted("target") {
            session
                .server(StartOptions::port(ports::DEFENSE_TARGET), target)
                .await?;
        }
        if wanted("basedrive") {
            session
                .server(StartOptions::port(ports::DEFENSE_BASEDRIVE), basedrive)
                .await?;
        }
        if wanted("outmatched") {
            session
                .server(StartOptions::port(ports::DEFENSE_OUTMATCHED), outmatched)
                .await?;
        }
        if wanted("research") {
            session
                .server(StartOptions::port(ports::DEFENSE_RESEARCH), research)
                .await?;
        }
        if wanted("priority") {
            session
                .server(StartOptions::port(ports::DEFENSE_PRIORITY), priority)
                .await?;
        }
        if wanted("roamers") {
            session
                .server(StartOptions::port(ports::DEFENSE_ROAMERS), roamers)
                .await?;
        }
        if wanted("byname") {
            let mut o = StartOptions::port(ports::DEFENSE_BYNAME);
            o.fixture_mods = vec![renamed_recipes_mod()];
            session.server(o, byname).await?;
        }
        if wanted("combatfix") {
            let mut o = StartOptions::port(ports::DEFENSE_COMBATFIX);
            o.fixture_mods = vec![narrow_turret_mod()];
            session.server(o, combatfix).await?;
        }
        if [
            "c79",
            "c79-robots",
            "c79-blast",
            "c79-set",
            "c79-layout",
            "c79-ammo",
            "c79-grid",
            "c79-vehicle",
            "c79-drive",
            "c79-ride",
            "c79-hoard",
            "c79-hunt",
            "c79-taken",
            "c79-audit",
            "c79-guns",
            "c79-pickup",
            "c79-tune",
            "c79-trunk",
            "c79-refusal",
            "c79-line",
        ]
        .iter()
        .any(|c| wanted(c))
        {
            let mut o = StartOptions::port(ports::DEFENSE_C79);
            o.fixture_mods = vec![c79_fixture_mod()];
            session.server(o, c79).await?;
        }
        if mends::NAMES.iter().any(|c| wanted(c)) {
            let mut o = StartOptions::port(ports::DEFENSE_MENDS);
            o.space_age = true;
            session.server(o, mends).await?;
        }
        siege_guns::cases(session).await?;
        seat::cases(session).await?;
        whofires::cases(session).await?;
        clear_ends::cases(session).await?;
        pellets::cases(session).await?;
        meets::cases(session).await?;
        clear_read::cases(session).await?;
        corpse_read::cases(session).await?;
        siege_supplies::cases(session).await?;
        siege_muster::cases(session).await?;
        keepout::cases(session).await?;
        holds::cases(session).await?;
        flee::cases(session).await?;
        armlevels::cases(session).await?;
        calm::cases(session).await?;
        trip_ways::cases(session).await?;
        helping::cases(session).await?;
        if wanted("bystanders") {
            session
                .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), bystanders)
                .await?;
        }
        if wanted("arms") {
            session
                .server(StartOptions::port(ports::DEFENSE_SLOTS), arms)
                .await?;
        }
        if wanted("armchests") {
            session
                .server(StartOptions::port(ports::DEFENSE_ARMCHESTS), armchests)
                .await?;
        }
        if wanted("discharge") {
            session
                .server(StartOptions::port(ports::DEFENSE_DISCHARGE), discharge)
                .await?;
        }
        // (A measurement, not part of the default run: what a job waiting at a furnace costs a tick.)
        if opt_in("keepwait") {
            session
                .server(StartOptions::port(ports::DEFENSE_KEEPWAIT), keepwait)
                .await?;
        }
        if wanted("fights") {
            session
                .server(StartOptions::port(ports::DEFENSE_FIGHTS), fights)
                .await?;
        }
        worlds::run(session).await?;
        Ok(())
    })
    .await
}

/// What `VA` takes beside vehammo's own.
pub(super) const VA: [&str; 5] = ["scene", "volley", "gun", "cost", "probe"];

/// Every case's name, in the order they run: what `CASE` takes.
#[rustfmt::skip]
pub(super) const CASES: &[&str] = &[
    "remote-engine", "remote", "remote-mods", "audit", "loadout", "threat", "bites", "combat", "capsules", "artyhold",
    "mendpack", "vehammo", "clear", "perf", "damagescope", "guard", "slots", "perfchart", "mixed", "aim", "grenades", "spacing", "layers-gun",
    "reload", "gridkeep", "choice", "atomic", "rocketwalled", "siege", "siegesupport", "siegeshort", "turretsized", "layers", "target", "basedrive",
    "outmatched", "research", "priority", "roamers", "byname", "combatfix", "c79", "c79-robots", "c79-blast", "c79-set",
    "c79-layout", "c79-ammo", "c79-grid", "c79-vehicle", "c79-drive", "c79-ride", "c79-hoard", "c79-hunt", "c79-taken",
    "c79-audit", "c79-guns", "c79-pickup", "c79-tune", "c79-trunk", "c79-refusal", "c79-line", "unread", "holdgun", "lateblast", "friendly", "lateflare", "flownshell", "fleetaside", "rival", "routecost", "losthunt", "meets", "meetshunt", "fewrounds", "farnests", "gunloop", "deadgun", "gungoal", "gpast", "gorder", "gauto", "gdone", "gcodes", "gunseen", "gring", "gleft", "arms", "armchests", "armshort", "armslots", "armkeep", "armcut", "armoff",
    "discharge", "keepwait", "fights", "gleba", "storm", "stormwork", "stormunder", "lignumis",
    // (The cases of the default server's body.)
    "arm", "fortify", "biters", "upkeep", "counters", "artillery", "vehicle", "attacked", "scripted", "attacknote",
    "fighttold", "comesthrough", "spiderleft", "sally", "sallytwo", "sallytime", "reach", "loadedonce", "kit", "kitchests", "gearback", "heal",
    "acid", "acidstand", "kiting", "kitetrace", "vweapons", "shotgun", "crossfire", "handrefused", "crafted", "carried", "capprobe",
    "gridoffer", "kitfuel", "blast", "vehfuel", "slotamount", "turretammo", "upgradewaits", "upgradeahead", "reading", "overrun", "gunpart", "gunsiege", "siegerounds", "siegeout", "siegeover", "siegeclose", "siegeshut", "siegeunder", "siegeacid", "guardacid", "acidwide", "siegewalk", "siegespot", "siegepocket", "siegesecond", "seatreload", "whofires", "clearfled", "clearbitten", "clearkeeps", "clearfallback", "clearmeasure", "clearleft", "clearmaking", "clearresists", "clearfleet", "clearsettled", "clearchain", "clearlake", "clearcut", "clearbug", "clearaway", "cleartank", "clearlate", "clearwormfirst", "clearguns", "clearearly", "clearwalls", "aimparked", "aimgone", "turretgone", "pellets", "siegedepth", "noround", "fallturrets", "fallstay", "huntsaid", "wayout", "again", "threeways", "huntfar", "judges", "gunsupplies", "gunground", "gundry", "guntrees", "gunbehind", "guncreep", "gunswap", "gunagain", "gunmany", "siegemet", "siegequiet", "siegeworm", "gunfollow", "keepout", "keepcopy", "keepitem", "holdammo", "holdturret", "holdcloud", "holdrunout", "holdblast", "holdback", "upgradeholds", "clearsizing", "mendheld", "ammoback", "ownpack", "owedleft", "askonly", "bittensilo", "stopmend", "robotsask", "mendorder", "triploads", "bombheld", "flypast", "wormwalk", "nopacks", "craftsources", "craftslots", "kitrole", "kitunread", "fortifyrounds", "lentback", "reloadends", "kitguns", "reloadquiet", "reloadfire", "reloadbetter", "armfar", "gunvalue", "hunt", "powered", "ridehit", "ground", "turrets", "calmworm", "calmsmall", "calmmodded", "calmown", "calmpeace", "calmaway", "calmunread", "calmkept", "calmghost", "calmcloser", "calmarm", "calmbehind", "calmbeside", "calmgate", "calmcomes", "calmfetch", "calmend", "calmgrab", "calmagain", "calmwarn", "calmlast", "calmacross", "calmpast", "calmback", "calmahead", "calmfew", "calmround", "calmpack", "calmdefence", "calmerrand", "wayback", "tripguns", "tripshore", "armrounds", "armturrets", "armroom", "armmain", "armkind", "armsupport", "armwaits", "armurgent", "armheld", "armfull", "armrole", "armpays", "armorder", "armsecond", "armfluid", "kitmade", "armmade", "armtwo", "armalone", "armholds", "armbomb", "stoptable", "stopnext", "stopclear", "stopgoal", "stopcraft", "stopbitten", "stoprounds", "stopkit", "stoporders", "armwaiting", "armstand", "armbrings", "armtwice", "armagain", "armclaimed", "armsome", "armslow", "armready", "armworn", "armbetter", "armwithout", "withoutfight", "siegewithout", "vehbreaks", "armfed", "armfarchest", "siegeunread", "clearunread", "turretdry", "armmortar", "armparts", "armstray", "siegemove", "siegeleap", "siegefirst",
    "posts",
    "bystanders", "struck", "helping", "helpevade", "helpfar", "helphurt", "helpnoturrets", "helplate", "helpafter", "helpcreep", "helpstand", "helplapse", "helpedge", "helpinside", "helpfew", "helpwalks", "helpturn", "helpflee", "evadeworm", "evadethrough",
    "flee",
    "fleeways", "runheld", "fleeworm", "wayedge", "waybehind", "waycrowd", "waylost", "wayorder", "wayblock", "waytake", "wayinsert", "waycut", "waylake", "wayagain", "wayarmor", "waybuilt", "waystep", "waybeside", "wayone", "wayleg", "waygoal", "fleewater", "fleehome",
];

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

    if start(server, "arm").await? {
        arm(server, &mut feed).await?;
    }
    if start(server, "fortify").await?
        || start(server, "biters").await?
        || start(server, "upkeep").await?
    {
        fortify(server, &mut feed).await?;
    }
    if start(server, "counters").await? {
        counters(server, &mut feed).await?;
    }
    if start(server, "artillery").await? {
        artillery(server, &mut feed).await?;
        artillery_plan(server, &mut feed).await?;
        artillery_chests(server, &mut feed).await?;
    }
    if start(server, "vehicle").await? {
        vehicle(server, &mut feed).await?;
    }
    if start(server, "attacked").await? {
        attacked(server, &mut feed).await?;
        one_sided(server).await?;
    }
    if start(server, "scripted").await? {
        scripted_damage(server, &mut feed).await?;
    }
    if start(server, "attacknote").await? {
        attack_note(server, &mut feed).await?;
    }
    if start(server, "fighttold").await? {
        fight_told(server, &mut feed).await?;
    }
    if start(server, "comesthrough").await? {
        comes_through(server).await?;
    }
    if start(server, "spiderleft").await? {
        spider_left(server).await?;
    }
    if start(server, "sally").await? {
        sally(server, &mut feed).await?;
    }
    if start(server, "sallytwo").await? {
        sally_two(server, &mut feed).await?;
    }
    if start(server, "sallytime").await? {
        sally_time(server).await?;
    }
    if start(server, "ground").await? {
        ground(server, &mut feed).await?;
    }
    if start(server, "ridehit").await? {
        ride_hit(server, &mut feed).await?;
    }
    if start(server, "vehbreaks").await? {
        vehicle_breaks(server, &mut feed).await?;
    }
    if start(server, "powered").await? {
        powered(server, &mut feed).await?;
    }
    if start(server, "hunt").await? {
        hunt(server).await?;
    }
    if start(server, "reach").await? {
        reach(server, &mut feed).await?;
    }
    if start(server, "loadedonce").await? {
        loaded_once(server).await?;
    }
    if start(server, "kit").await? {
        kit(server, &mut feed).await?;
    }
    if start(server, "kitchests").await? {
        kit_chests(server, &mut feed).await?;
    }
    if start(server, "gearback").await? {
        gear_back(server, &mut feed).await?;
    }
    if start(server, "heal").await? {
        heal(server, &mut feed).await?;
    }
    if start(server, "acid").await? {
        acid(server).await?;
    }
    if start(server, "acidstand").await? {
        scorched(server, &mut feed).await?;
    }
    if start(server, "kiting").await? {
        kiting(server).await?;
        chased(server).await?;
    }
    if opt_in("kitetrace") {
        kite_trace(server).await?;
    }
    if start(server, "vweapons").await? {
        vehicle_weapons(server, &mut feed).await?;
    }
    if start(server, "shotgun").await? {
        shotgun(server).await?;
    }
    crossfire::cases(server).await?;
    if start(server, "crafted").await? {
        crafted(server, &mut feed).await?;
    }
    if start(server, "carried").await? {
        carried(server, &mut feed).await?;
    }
    if start(server, "capprobe").await? {
        capsule_probe(server).await?;
    }
    Ok(())
}
