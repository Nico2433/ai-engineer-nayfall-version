//! Building at the hand: scenes of what goes wrong there, one a case, each ending in one word about what happened, printed as
//! `cell<TAB>case<TAB>word`. `building.txt` keeps today's faults (case, word): a case whose word is wrong must have its line there, one
//! that comes out right must not, so a mend shows as "right now: take its line out". A scene that can't be made says so and fails.
//! `ONLY=a,b` runs some; `quality`, `coldpaste` and `coldmany` need TEST_SPACE_AGE=1.
mod big;
mod farm;
mod goal;
mod hand;
mod mend;
mod mine;
mod ring;
mod site;

use super::audit::{HEAD, RUN};
use crate::case::{Selection, select, skip};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::{flat, modl, space_age, wait_ticks};
use crate::{R, check};
use serde_json::Value;

/// The cases, the word that is right for each, and whether it needs Space Age.
pub(super) const CASES: [(&str, &str, bool); 61] = [
    ("groundrows", "ok", false),
    ("givenback", "ok", false),
    ("stagerows", "ok", false),
    ("lostrows", "ok", false),
    ("betterstands", "no job, 0 lost", false),
    (
        "heldlong",
        "works waits rounds waits; column waits rounds waits; block waits rounds waits; guard waits rounds waits",
        false,
    ),
    ("lastone", "others up", false),
    ("linetaken", "NO_PLACEMENT at once", false),
    ("lineback", "built", false),
    ("linestood", "shown, back", false),
    ("harvestgone", "held, then let go", false),
    ("takennest", "taken: ground; no room: nest", false),
    ("minetaken", "beside it", false),
    ("farmspot", "refused, goal named", true),
    ("farmtaken", "names it, goes on", true),
    ("farmworm", "inserts 0, said 1, after 1", true),
    ("farmarm", "coal 5, take coal+coal 5, wood 5, none", true),
    ("farmfull", "take spoilage+put spoilage, none, none", true),
    ("blocktaken", "stays taken", false),
    ("lostblock", "forgotten", false),
    ("quality", "uncommon", true),
    ("settings", "filter", false),
    ("turned", "said", false),
    ("carinway", "goes on", false),
    ("goalspot", "refused, goal named", false),
    ("longpair", "old one gone, new ones 1, poles 28", false),
    ("ownsmelt", "smelts beside it", false),
    ("drillchest", "neither goes in", false),
    ("ownspot", "placed", false),
    ("goalchest", "left", false),
    ("turnedback", "failed once", false),
    ("linesmay", "own alone", false),
    ("minechest", "built", false),
    ("goalpole", "no job fails", false),
    ("wallsin", "outside", false),
    ("aside", "placed", false),
    ("lake", "built", false),
    ("standghost", "named", false),
    ("beltrow", "never", false),
    ("edge", "spot", false),
    ("boxedin", "placed", false),
    ("heldtree", "placed", false),
    ("heldstep", "placed", false),
    ("wallbox", "outside", false),
    ("lakenever", "waits, then says", false),
    ("lakeothers", "others built", false),
    ("bigways", "built", false),
    ("bigreach", "built", false),
    ("oddtree", "built", false),
    ("ringplace", "out", false),
    ("ringghost", "out", false),
    ("ringwide", "out", false),
    ("ringothers", "said, with where", false),
    ("ringopened", "out", false),
    ("ringcar", "out", false),
    ("ringbiters", "waits, says why", false),
    ("ringtoowide", "no path", false),
    ("nestghost", "refused", false),
    ("wallghost", "named", false),
    ("coldpaste", "built, says cold", true),
    ("coldmany", "20 a tick", true),
];

/// Lua after the audit's `HEAD` and `RUN`: a clean scene (`clean_scene`), and how the engineer's orders ended (`ends`).
const PRE: &str = r#" local J = mod('jobs')
  local function clean_scene() if s.index ~= 1 then e.teleport({0, 0}, game.surfaces[1]) s = e.surface end fresh(100)
    local t = {} for x = -100, 99 do for y = -100, 99 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t)
    rec.defense = {kit_on = false} storage.events = {} storage.layout_index = nil f.create_ghost_on_entity_death = false e.teleport({0, 0}) end
  local function ends() local out = {} for _, x in ipairs(storage.events) do if x.kind == 'job_done' or x.kind == 'job_failed' then
    out[#out + 1] = x.kind .. ' ' .. helpers.table_to_json(x.data) end end return table.concat(out, ' || ') end "#;

/// The scene's Lua, after `HEAD`, `RUN` and `PRE`.
async fn lua(server: &Server, code: &str) -> R<String> {
    Ok(modl(server, &format!("{HEAD}{RUN}{PRE}{code}"))
        .await?
        .trim()
        .to_string())
}

async fn json(server: &Server, code: &str) -> R<Value> {
    let out = lua(server, code).await?;
    serde_json::from_str(&out).map_err(|e| format!("not JSON ({e}): {out}"))
}

/// Waits, asking every 60 ticks and at most `ticks`, until `code` prints something but nothing: that, or why it gave up.
async fn until(server: &Server, what: &str, ticks: i64, code: &str) -> R<String> {
    let mut waited = 0;
    loop {
        let out = lua(server, code).await?;
        if !out.is_empty() {
            return Ok(out);
        }
        if waited >= ticks {
            return Err(format!("{what}: not within {ticks} ticks"));
        }
        wait_ticks(server, 60).await?;
        waited += 60;
    }
}

/// Waits for the order on hand to end and says how the orders ended.
async fn order_over(server: &Server) -> R<String> {
    until(
        server,
        "the order",
        18000,
        "if (rec.job and not rec.job.auto) or rec.held_order then rcon.print('') else rcon.print('over ' .. ends()) end",
    )
    .await
}

/// The faults kept: case, word.
fn kept() -> Vec<(&'static str, &'static str)> {
    include_str!("building.txt")
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.split_once('\t').unwrap_or((l, "")))
        .collect()
}

/// What is wrong with what came out (`case`, word or why the scene couldn't be made) against what is kept.
fn wrong(said: &[(&str, R<String>)]) -> Vec<String> {
    let kept = kept();
    let mut out: Vec<String> = kept
        .iter()
        .filter(|k| {
            !CASES.iter().any(|c| c.0 == k.0) || kept.iter().filter(|o| o.0 == k.0).count() != 1
        })
        .map(|k| format!("{}: a line of building.txt for no case, or twice", k.0))
        .collect();
    for (case, word) in said {
        let right = CASES.iter().find(|c| c.0 == *case).map_or("", |c| c.1);
        let was = kept.iter().find(|k| k.0 == *case).map(|k| k.1);
        match word {
            Err(why) => out.push(format!("{case}: the scene couldn't be made: {why}")),
            Ok(w) if w == right => {
                if was.is_some() {
                    out.push(format!(
                        "{case}: `{w}`, right now: take its line out of building.txt"
                    ));
                }
            }
            Ok(w) if was == Some(w.as_str()) => {}
            Ok(w) => out.push(match was {
                Some(was) => format!("{case}: `{w}`, the kept fault is `{was}`"),
                None => format!("{case}: `{w}`, a fault that isn't in building.txt: it got worse"),
            }),
        }
    }
    out
}

pub async fn run() -> R<()> {
    let names: Vec<&str> = CASES.iter().map(|c| c.0).collect();
    let only = select("ONLY", &names)?;
    let options = StartOptions {
        space_age: space_age(),
        fixture_mods: vec![big::boxes()],
        ..StartOptions::port(ports::BUILDING)
    };
    with_server("building", options, async |server: &Server| {
        body(server, &only).await
    })
    .await
}

async fn ready(server: &Server) -> R<()> {
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server.lua(&flat(100, false)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.forces.player.chart(game.surfaces[1],{{-128,-128},{128,128}}) rcon.print(\"ok\")")
        .await?;
    server
        .game("test-app")
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;
    Ok(())
}

async fn body(server: &Server, only: &Selection) -> R<()> {
    ready(server).await?;
    let mut said: Vec<(&str, R<String>)> = vec![];
    let mut line = None;
    for &(case, _, needs_space_age) in &CASES {
        if !only.take(case) {
            continue;
        }
        if needs_space_age && !space_age() {
            skip(case, "needs TEST_SPACE_AGE=1");
            continue;
        }
        server.lua("game.speed=1").await?;
        let word = match case {
            // (One scene, read twice.)
            "lastone" | "linetaken" => {
                if line.is_none() {
                    line = Some(goal::taken_line(server).await);
                }
                match line.as_ref() {
                    Some(Ok((last, trips, _))) => {
                        Ok(if case == "lastone" { last } else { trips }.clone())
                    }
                    Some(Err(e)) => Err(e.clone()),
                    None => Err("the line wasn't played".to_string()),
                }
            }
            "minetaken" => lua(server, include_str!("building/minetaken.lua")).await,
            "takennest" => lua(server, include_str!("building/takennest.lua")).await,
            "lineback" => goal::line_back(server).await,
            "linestood" => goal::line_stood(server).await,
            "harvestgone" => lua(server, include_str!("building/harvestgone.lua")).await,
            "longpair" => mine::long_pair(server).await,
            "groundrows" => lua(server, include_str!("building/ground.lua")).await,
            "givenback" => lua(server, include_str!("building/back.lua")).await,
            "stagerows" => lua(server, include_str!("building/stage.lua")).await,
            "lostrows" => lua(server, include_str!("building/lost.lua")).await,
            "betterstands" => lua(server, include_str!("building/betterstands.lua")).await,
            "heldlong" => lua(server, include_str!("building/heldlong.lua")).await,
            "lostblock" => goal::lost_block(server).await,
            "quality" => goal::quality(server).await,
            "settings" => goal::settings(server).await,
            "turned" => goal::turned(server).await,
            "carinway" => site::car_in_way(server).await,
            "goalspot" => site::goal_spot(server).await,
            "farmspot" => farm::farm_spot(server).await,
            "farmtaken" => farm::farm_taken(server).await,
            "farmworm" => farm::farm_worm(server).await,
            "farmarm" => farm::farm_arm(server).await,
            "farmfull" => farm::farm_full(server).await,
            "blocktaken" => mend::block_taken(server).await,
            "ownsmelt" => site::own_smelt(server).await,
            "drillchest" => site::drill_chest(server).await,
            "ownspot" => site::own_spot(server).await,
            "goalchest" => site::goal_chest(server).await,
            "turnedback" => site::turned_back(server).await,
            "linesmay" => lua(server, include_str!("building/lines.lua")).await,
            "minechest" => mine::mine_chest(server).await,
            "goalpole" => mine::goal_pole(server).await,
            "coldmany" => site::cold_many(server).await,
            "coldpaste" => site::cold_paste(server).await,
            "nestghost" => site::nest_ghost(server).await,
            "wallghost" => site::walled_ghost(server).await,
            "wallsin" => hand::walls_in(server).await,
            "aside" => hand::aside(server).await,
            "standghost" => hand::stand_ghost(server).await,
            "beltrow" => hand::belt_row(server).await,
            "edge" => hand::edge(server).await,
            "boxedin" => hand::boxed_in(server).await,
            "heldtree" => hand::held_tree(server).await,
            "heldstep" => hand::held_step(server).await,
            "wallbox" => hand::wall_box(server).await,
            "bigways" => big::big_ways(server).await,
            "bigreach" => big::big_reach(server).await,
            "oddtree" => big::odd_tree(server).await,
            "ringplace" => ring::closed_by(server, false).await,
            "ringghost" => ring::closed_by(server, true).await,
            "ringwide" => ring::wide(server).await,
            "ringothers" => ring::others(server, false).await,
            "ringopened" => ring::others(server, true).await,
            "ringcar" => ring::with_car(server).await,
            "ringbiters" => ring::with_biters(server).await,
            "ringtoowide" => ring::too_wide(server).await,
            "lakenever" => hand::lake_never(server).await,
            "lakeothers" => hand::lake_others(server).await,
            _ => hand::lake(server).await,
        };
        match &word {
            Ok(w) => println!("cell\t{case}\t{w}"),
            Err(e) => println!("cell\t{case}\tnot staged: {e}"),
        }
        said.push((case, word));
    }
    let wrong = wrong(&said);
    check!(
        "building/table",
        wrong.is_empty(),
        "{} of {} cases aren't as kept: {wrong:#?}",
        wrong.len(),
        said.len()
    );
    Ok(())
}
