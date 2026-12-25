//! Tanks, wells and refinery chains.
use super::*;
use crate::check_match;
use crate::timing;

mod advanced;
mod pumpjacks;
pub(super) use advanced::{advanced_oil, advanced_oil_row};
pub(super) use pumpjacks::{field, field_poles, field_reach, field_rings};

const PLASTIC_HOLDER: &str = r#"(function() for _, x in pairs(storage.goals[0].list) do if x.fluid and x.item == "plastic-bar" then return x end end end)()"#;

pub(super) async fn acid(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::ACID_1).await?;
    let r = cx
        .start_goal(json!({"item": "sulfuric-acid", "per_second": 5}))
        .await?;
    println!("  goal: {}", cut(&r.to_string(), 360));
    let g = cx
        .until_or(&r["id"], "layout at the failure", l::ACID_2)
        .await?;
    cx.complete(&g)?;
    cx.set_goal(l::ACID_3);
    let st = cx.json(l::ACID_4).await?;
    println!("  outlet: {st}");
    check!(
        &cx.id,
        st["tank"] == "storage-tank"
            && num(&st["acid"]) > 0.0
            && st["state"] == "ok"
            && st["others"] == 0
            && truthy(&st["units"])
            && st["targets"] == 3
            && st["fluid"] == "sulfuric-acid",
        "the acid is in a tank alone on the plant's output port, bound to the line: {st}"
    );
    check!(
        &cx.id,
        num(&st["made"]) > 0.0 && num(&st["measured"]) > 0.0,
        "the output is counted at the tank: {}",
        json!({"made": st["made"], "measured": st["measured"]})
    );
    // Another network's pipe on one of the tank's other connections: said, and nothing is counted while it stands.
    cx.lua(l::ACID_5).await?;
    let shared = cx.json(l::ACID_6).await?;
    println!("  a pipe at the outlet: {}", cut(&shared.to_string(), 300));
    check!(
        &cx.id,
        shared["code"] == "OUTLET_SHARED" && shared["gain"] == "nil",
        "a shared outlet is named and not counted: {shared}"
    );
    cx.lua(l::ACID_7).await?;
    // The machine destroyed and put back: the tank keeps what it held (nothing ever empties it).
    let n1 = cx.number(l::ACID_8).await?;
    cx.wait("the machine is back", 240.0, 500, async || {
        cx.nudge().await;
        cx.speed(20).await?;
        Ok((cx.last(l::ACID_10).await? == "back").then_some(()))
    })
    .await?;
    let n2 = cx.number(l::ACID_11).await?;
    println!("  tank before the machine was destroyed {n1}, after it was put back {n2}");
    check!(
        &cx.id,
        n2 >= n1,
        "the tank wasn't emptied by the repair ({n1} -> {n2})"
    );
    // A full tank: the line stops with OUTPUT_FULL naming the tank; the engineer doesn't empty it; the owner drawing some off
    // lets it go on.
    cx.lua(l::ACID_12).await?;
    let full = cx
        .wait("the full tank is said", 240.0, 500, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            let v = cx.json(l::ACID_14).await?;
            Ok((v["code"] == "OUTPUT_FULL").then_some(v))
        })
        .await?;
    println!("  full: {}", cut(&full.to_string(), 300));
    check_match!(
        &cx.id,
        d(&full["problem"]),
        "storage-tank.*is full of sulfuric-acid.*never flushed",
        "the full tank is named"
    );
    let kept = cx.number(l::ACID_15).await?;
    cx.speed(1).await?;
    check!(&cx.id, kept > 20000.0, "a full tank stays full ({kept})");
    cx.lua(l::ACID_17).await?;
    cx.wait("it goes on", 240.0, 500, async || {
        cx.nudge().await;
        cx.speed(20).await?;
        Ok((cx.last(l::ACID_19).await? != "OUTPUT_FULL").then_some(()))
    })
    .await?;
    // The product asked for decides what is measured: tanks count only for the fluid they hold.
    let asked = cx.json(l::ACID_20).await?;
    check!(
        &cx.id,
        asked["acid"] == true && asked["plate"] == false,
        "a tank counts for its own fluid only: {asked}"
    );
    // A pipe connected to fill the tank and taken away between two samples earns nothing (the events drop the baseline); fluid
    // that arrives after counts again. (Built and destroyed by script with their events raised, as a player's or a robot's.)
    cx.nudge().await;
    cx.speed(1).await?;
    let gains = cx.json(l::ACID_22).await?;
    println!("  gains after a pipe came and went: {gains}");
    check!(
        &cx.id,
        num(&gains["first"]) >= 0.0
            && num(&gains["first"]) < 1000.0
            && num(&gains["second"]) >= 1000.0,
        "no credit for what a pipe may have put in; credit after: {gains}"
    );
    // A sample the tick's budget can't finish is kept and goes on in a later call; nothing is published meanwhile.
    let held = cx.json(l::ACID_23).await?;
    check!(
        &cx.id,
        held["pending"] == true && held["kept"] == true && held["gain"] == "nil",
        "a starved budget defers the sample: {held}"
    );
    cx.nudge().await;
    cx.speed(20).await?;
    cx.wait("the held sample finishes", 120.0, 500, async || {
        cx.nudge().await;
        let v = cx.json(l::ACID_25).await?;
        Ok((!truthy(&v["kept"])).then_some(()))
    })
    .await?;
    cx.speed(1).await?;
    // A 0.2.29 save: the baseline is a number, the layout index has the old version. Neither crashes: the baseline is dropped,
    // a sample takes a new one (no credit for what arrived meanwhile), and the index is made again, a few goals a call, with
    // the outlets in it.
    let legacy = cx.json(l::ACID_27).await?;
    println!("  a 0.2.29 save: {legacy}");
    check!(
        &cx.id,
        legacy["gain"] == 0 && num(&legacy["entries"]) >= 1.0 && truthy(&legacy["last_is_table"]),
        "legacy baseline and index are migrated: {legacy}"
    );
    // Something whose body covers a connection tile of the tank (its center a tile away) drops the baseline, whatever turns or
    // is removed there later (the event handler is the one the rotate/flip events call).
    let covered = cx.json(l::ACID_28).await?;
    println!("  a tank's tile covered: {covered}");
    check!(
        &cx.id,
        covered["placed"] == true && truthy(&covered["center_off"]) && truthy(&covered["flagged"]),
        "an entity over a connection tile drops the baseline by its body: {covered}"
    );
    // A burst of builds with thirty goals reserved: each event looks at the outlets in its own chunks; far ones cost next to
    // nothing and drop nothing, a near one does.
    // (`STICK` ms: about what one of the two bursts takes on a quiet host.)
    const STICK: f64 = 2.0;
    let code = tpl(l::ACID_29, &[("YARD", &timing::yard(STICK))]);
    let raw = cx.lua(&code).await?;
    let burst = parse(last_line(&raw))?;
    let (yard, rest) = timing::yards(&raw);
    let yard = yard.first().copied().unwrap_or(0.0);
    let samples: Vec<_> = numbers(r"Duration: ([\d.]+)ms", &rest)
        .into_iter()
        .map(|t| (t, yard))
        .collect();
    let burst_key = format!("{} burst", cx.id);
    let ms = timing::paced(&burst_key, STICK, &samples);
    check!(&cx.id, ms.len() >= 2, "both bursts were timed: {rest}");
    let at = |i: usize| ms[i];
    println!(
        "  burst: 300 far events {} ms, 300 near {} ms, {burst}",
        at(0),
        at(1)
    );
    check!(
        &cx.id,
        burst["after_far"] == false && burst["after_near"] == true,
        "a far build drops nothing, a near one does: {burst}"
    );
    timing::check(
        &cx.id,
        &burst_key,
        at(0) < 15.0 && at(1) < 20.0,
        format!("300 events with thirty goals stay cheap ({ms:?})"),
    )?;
    // The free-port guard asks for the connection's tile, not for entity centers: a foreign tank whose body covers a free
    // connection tile of the machine (its center a tile away) stops the machine being put back there.
    let guard = cx.json(l::ACID_30).await?;
    println!("  guard: {}", cut(&guard.to_string(), 300));
    check!(
        &cx.id,
        guard["placed"] == true
            && guard["ok"] == false
            && d(&guard["why"]).contains("another network stands at its connection"),
        "a foreign tank on a connection tile blocks the machine: {guard}"
    );
    Ok(format!(
        "sulfuric acid: water + sulfur + iron plates in a chemical plant, kept in a tank alone on its port ({} units counted there), shared outlet named, repair kept the tank, full tank named and not emptied",
        d(&st["acid"])
    ))
}

pub(super) async fn plastic(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::PLASTIC_1).await?;
    cx.lua(l::HOLD_SEARCH).await?;
    let r = cx
        .start_goal(json!({"item": "plastic-bar", "per_second": 0.2}))
        .await?;
    println!("  goal: {}", cut(&r.to_string(), 400));
    // The chain planned call by call (the same stepped search the engineer runs, each call timed): the wells, the pumpjack's
    // pole, the refinery, the link, the plant, the final check of every stage.
    cx.lua(l::PLASTIC_2).await?;
    let planned = cx
        .plan(
            PLASTIC_HOLDER,
            "chain: pumpjack, refinery, plant",
            200,
            "nil",
        )
        .await?;
    cx.lua(l::PLASTIC_4).await?;
    println!(
        "  chain planned: {} calls, worst {:.2} ms",
        planned.calls, planned.worst
    );
    let g = cx
        .until_or(&r["id"], "at the failure", l::PLASTIC_5)
        .await?;
    cx.complete(&g)?;
    cx.set_goal(l::PLASTIC_6);
    let st = cx.json(l::PLASTIC_7).await?;
    println!("  chain: {st}");
    check!(
        &cx.id,
        st["stages"] == 2
            && st["jack"] == "pumpjack"
            && st["on_well"] == "crude-oil"
            && st["refinery"] == "oil-refinery"
            && st["ref_recipe"] == "basic-oil-processing"
            && num(&st["ref_made"]) > 0.0
            && st["plant"] == "chemical-plant"
            && st["plant_recipe"] == "plastic-bar"
            && num(&st["plant_made"]) > 0.0
            && num(&st["plastic"]) > 0.0
            && st["tanks"] == 0
            && truthy(&st["feed"]),
        "pumpjack -> refinery -> chemical plant, plastic made, no tank: {st}"
    );
    check!(
        &cx.id,
        num(&st["made"]) > 0.0 && num(&st["measured"]) > 0.0 && st["shared"] == "ok",
        "measured at the plant, the link alone: {}",
        json!({"made": st["made"], "measured": st["measured"], "shared": st["shared"]})
    );
    // Only the last stage's machines are the product's: what the refinery crafts is no plastic, whatever its own count says.
    let finals = cx.json(l::PLASTIC_8).await?;
    check!(
        &cx.id,
        truthy(&finals["f1"])
            && truthy(&finals["f2"])
            && finals["machines"] == 1
            && finals["name"] == "chemical-plant",
        "only the last stage is counted: {finals}"
    );
    // A pipe of someone else's joining the link midway: said by the sweep of its real connections (not by comparing the ends).
    cx.lua(l::PLASTIC_9).await?;
    // (A tick or two for the game to join the new pipe to its neighbours.)
    cx.speed(20).await?;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    cx.speed(1).await?;
    // The ordinary budgeted sweeps (each call a tick of its own, `FL.clock`) find it; the pipe is mined before the verdict is
    // made: the verdict is still made, from what the sweep kept (plain data, not the entity).
    let tap = cx.json(l::PLASTIC_12).await?;
    println!("  a pipe on the link: {}", cut(&tap.to_string(), 300));
    check!(
        &cx.id,
        truthy(&tap["made"]) && truthy(&tap["mined"]) && tap["code"] == "EDGE_SHARED",
        "a foreign pipe on the link's net is named, though mined before the verdict: {tap}"
    );
    // The well declines (5% yield): said after a few verdicts, whether or not the machines have run dry.
    cx.lua(l::PLASTIC_13).await?;
    let low = cx
        .wait("the decline is said", 300.0, 500, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            let v = cx.json(l::PLASTIC_15).await?;
            Ok((truthy(&v["low"]) && d(&v["problem"]).contains("LOW_YIELD")).then_some(v))
        })
        .await?;
    println!("  declined: {}", cut(&low.to_string(), 300));
    check!(
        &cx.id,
        num(&low["n"]) >= 3.0,
        "a sustained low yield is said: {low}"
    );
    cx.speed(1).await?;
    Ok(format!(
        "plastic from crude oil by one goal: a pumpjack on a well, a refinery, a chemical plant on a link of its own ({} plastic bars in the chest, measured {}/min)",
        d(&st["plastic"]),
        d(&st["measured"])
    ))
}

pub(super) async fn sulfur_far(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::SULFUR_FAR_1).await?;
    let r = cx
        .start_goal(json!({"item": "sulfur", "per_second": 0.1}))
        .await?;
    let g = cx
        .until_or(&r["id"], "at the failure", l::SULFUR_FAR_2)
        .await?;
    cx.complete(&g)?;
    let st = cx.json(l::SULFUR_FAR_3).await?;
    println!("  far water: {st}");
    check!(
        &cx.id,
        num(&st["pipes"]) >= 25.0 && !truthy(&st["structural"]) && num(&st["measured"]) > 0.0,
        "a long water line, whole, sulfur made: {st}"
    );
    let pairs = if truthy(&st["grounds"]) {
        format!(" and {} pair(s)", d(&st["grounds"]))
    } else {
        String::new()
    };
    Ok(format!(
        "sulfur with the shore forty tiles away: a water line of {} pipes{pairs}, measured {}/min",
        d(&st["pipes"]),
        d(&st["measured"])
    ))
}

pub(super) async fn sulfur(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::SULFUR_1).await?;
    let r = cx
        .start_goal(json!({"item": "sulfur", "per_second": 0.1}))
        .await?;
    let g = cx.until_or(&r["id"], "at the failure", l::SULFUR_2).await?;
    cx.complete(&g)?;
    let st = cx.json(l::SULFUR_3).await?;
    println!("  sulfur: {st}");
    check!(
        &cx.id,
        st["nets"] == 1
            && st["machines"] == 2
            && num(&st["made"]) > 0.0
            && !truthy(&st["structural"])
            && num(&st["measured"]) > 0.0,
        "a water net beside the petroleum link, sulfur made: {st}"
    );
    Ok(format!(
        "sulfur: refinery -> plant with water on a net of its own ({} crafts, measured {}/min)",
        d(&st["made"]),
        d(&st["measured"])
    ))
}
