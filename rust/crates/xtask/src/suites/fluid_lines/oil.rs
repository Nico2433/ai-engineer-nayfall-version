//! Tanks, wells and refinery chains.
use super::*;
use crate::check_match;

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
    let raw = cx.lua(l::ACID_29).await?;
    let burst = parse(last_line(&raw))?;
    let ms = numbers(r"Duration: ([\d.]+)ms", &raw);
    let at = |i: usize| ms.get(i).copied().unwrap_or(f64::NAN);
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
    check!(
        &cx.id,
        at(0) < 15.0 && at(1) < 20.0,
        "300 events with thirty goals stay cheap ({ms:?})"
    );
    // The free-port guard asks for the connection's tile, not for entity centers: a foreign tank whose body covers a free
    // connection tile of the machine (its center a tile away) stops the machine being put back there.
    let guard = cx.json(l::ACID_30).await?;
    println!("  guard: {}", cut(&guard.to_string(), 300));
    check!(
        &cx.id,
        guard["placed"] == false
            || (guard["ok"] == false && d(&guard["why"]).contains("connection")),
        "a foreign tank on a connection tile blocks the machine: {guard}"
    );
    Ok(format!(
        "sulfuric acid: water + sulfur + iron plates in a chemical plant, kept in a tank alone on its port ({} units counted there), shared outlet named, repair kept the tank, full tank named and not emptied",
        d(&st["acid"])
    ))
}

/// A fluid-field fixture: a flat grass field, power, recipes, parts for the engineer; `extra` runs before the parts are given.
/// (The TS can also put a well in it; no case asks for one.)
fn field_setup(extra: &str) -> String {
    tpl(l::FIELD_SETUP_1, &[("e2", &""), ("extra", &extra)])
}

pub(super) async fn field(cx: &Cx<'_>) -> R<String> {
    let blocked = async |setup: String, per_second: u32| -> R<Value> {
        cx.lua(&setup).await?;
        let r = cx
            .tool(json!({"item": "petroleum-gas", "per_second": per_second}))
            .await?;
        check!(&cx.id, r.ok, "goal: {}", cut(&shown(&r), 300));
        let g = cx.until(&r.result["id"]).await?;
        if g["status"] == "BLOCKED" {
            println!("  trace: {}", cx.lua(l::FIELD_2).await?);
        }
        cx.tool(json!({"action": "cancel", "id": r.result["id"]}))
            .await?;
        Ok(g)
    };
    let with_fl = |code: &str| format!("@FL@{code}");
    let said = |g: &Value, n: usize| cut(&d(&g["reason"]), n);
    // No well within reach.
    let none = blocked(field_setup(""), 4).await?;
    println!("  no well: {} {}", d(&none["status"]), said(&none, 200));
    check!(
        &cx.id,
        none["status"] == "BLOCKED" && d(&none["reason"]).contains("NO_WELL"),
        "no well is named: {} {}",
        d(&none["status"]),
        d(&none["reason"])
    );
    // A well that gives too little (13%: 1.3 units a second against about 9 needed).
    let low = blocked(with_fl(l::FIELD_3), 4).await?;
    println!("  low yield: {} {}", d(&low["status"]), said(&low, 260));
    check!(
        &cx.id,
        low["status"] == "BLOCKED"
            && d(&low["reason"]).contains("LOW_YIELD")
            && d(&low["reason"]).contains("needs"),
        "a poor well is named with what it gives: {}",
        d(&low["reason"])
    );
    // A rate that takes two refineries from a well: refused before building (a row's branches would each look for a well; one
    // pumpjack feeds one machine).
    let rows = blocked(with_fl(l::FIELD_4), 14).await?;
    println!("  field row: {} {}", d(&rows["status"]), said(&rows, 260));
    check!(
        &cx.id,
        rows["status"] == "BLOCKED"
            && d(&rows["reason"]).contains("RATE_LIMIT")
            && d(&rows["reason"]).contains("a pumpjack feeds one machine"),
        "a field-fed row is refused: {}",
        d(&rows["reason"])
    );
    // The only well taken by someone's drill, then by another owner's goal.
    let taken = blocked(with_fl(l::FIELD_5), 4).await?;
    println!("  taken: {} {}", d(&taken["status"]), said(&taken, 200));
    check!(
        &cx.id,
        taken["status"] == "BLOCKED" && d(&taken["reason"]).contains("FOREIGN_WELL"),
        "a taken well is named: {}",
        d(&taken["reason"])
    );
    let reserved = blocked(with_fl(l::FIELD_6), 4).await?;
    println!(
        "  reserved: {} {}",
        d(&reserved["status"]),
        said(&reserved, 200)
    );
    check!(
        &cx.id,
        reserved["status"] == "BLOCKED" && d(&reserved["reason"]).contains("FOREIGN_WELL"),
        "ground another owner's goal holds is named: {}",
        d(&reserved["reason"])
    );
    // A good well: built and measured, the petroleum gas in the tank.
    cx.lua(l::FIELD_7).await?;
    cx.lua(l::FIELD_8).await?;
    let r = cx
        .start_goal(json!({"item": "petroleum-gas", "per_second": 4}))
        .await?;
    let g = cx.until(&r["id"]).await?;
    cx.complete(&g)?;
    cx.set_goal(l::FIELD_9);
    let st = cx.json(l::FIELD_10).await?;
    println!("  field line: {st}");
    check!(
        &cx.id,
        st["pump"] == "pumpjack"
            && st["on_well"] == "crude-oil"
            && truthy(&st["powered"])
            && st["recipe"] == "basic-oil-processing"
            && num(&st["gas"]) > 0.0
            && truthy(&st["pole"]),
        "crude oil from a well to petroleum gas in a tank: {st}"
    );
    check!(
        &cx.id,
        num(&st["made"]) > 0.0 && num(&st["measured"]) > 0.0,
        "counted at the tank: {st}"
    );
    // The well declines (its amount drops: 13% yield): the line goes on at what it gives and says so.
    cx.lua(l::FIELD_11).await?;
    let declined = cx
        .wait("the decline is said", 300.0, 500, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            let v = cx.json(l::FIELD_13).await?;
            Ok(truthy(&v["low"]).then_some(v))
        })
        .await?;
    println!("  declined: {declined}");
    check!(
        &cx.id,
        truthy(&declined["low"]) && num(&declined["rate"]) < 2.0,
        "a declining well is seen: {declined}"
    );
    Ok(format!(
        "crude oil: no well, taken, reserved and poor wells named before building; a good well mined by a pumpjack (own pole and line) into a refinery, petroleum gas counted at its tank ({} units), the decline seen",
        d(&st["gas"])
    ))
}

pub(super) async fn field_reach(cx: &Cx<'_>) -> R<String> {
    cx.lua(&field_setup(l::FIELD_REACH_1)).await?;
    let far = cx.last(l::FIELD_REACH_2).await?;
    let r = cx
        .start_goal(json!({"item": "petroleum-gas", "per_second": 4}))
        .await?;
    let g = cx.until(&r["id"]).await?;
    println!(
        "  past the reach: {far} {} {}",
        d(&g["status"]),
        cut(&d(&g["reason"]), 200)
    );
    check!(
        &cx.id,
        far == "true" && g["status"] == "BLOCKED" && d(&g["reason"]).contains("NO_WELL"),
        "a well beyond 256 tiles (about 300 away, inside the square of areas) is no well: {} {}",
        d(&g["status"]),
        d(&g["reason"])
    );
    cx.tool(json!({"action": "cancel", "id": r["id"]})).await?;
    // Four hundred weak wells in the home's own area, then the search driven call by call.
    cx.lua(l::FIELD_REACH_3).await?;
    cx.start_goal(json!({"item": "petroleum-gas", "per_second": 4}))
        .await?;
    let planned = cx
        .plan(l::FIELD_REACH_4, "400 weak wells", 600, "nil")
        .await?;
    check_match!(
        &cx.id,
        planned.end,
        "LOW_YIELD",
        "the best of 400 weak wells is named: {}",
        planned.end
    );
    Ok("a well past 256 tiles is no well; 400 weak wells searched in small calls, LOW_YIELD with what the best gives".into())
}

pub(super) async fn field_rings(cx: &Cx<'_>) -> R<String> {
    cx.lua(&field_setup(l::FIELD_RINGS_1)).await?;
    let wells = cx.number(l::FIELD_RINGS_2).await?;
    check!(
        &cx.id,
        wells >= 65.0,
        "the fixture has more wells than a search page ({wells})"
    );
    let r = cx
        .start_goal(json!({"item": "petroleum-gas", "per_second": 4}))
        .await?;
    let g = cx.until(&r["id"]).await?;
    cx.complete(&g)?;
    let at = cx.json(l::FIELD_RINGS_3).await?;
    println!("  chosen well: {at}");
    check!(
        &cx.id,
        (num(&at["x"]) - (num(&at["ox"]) + 62.5)).abs() < 0.1
            && (num(&at["y"]) - (num(&at["oy"]) + 14.5)).abs() < 0.1,
        "the one good well, beyond the taken and the weak, is the field: {at}"
    );
    Ok(format!(
        "{wells} wells: the taken ones and the weak one passed over, the good well further out chosen and mined"
    ))
}

pub(super) async fn plastic(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::PLASTIC_1).await?;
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

pub(super) async fn advanced_oil(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::ADVANCED_OIL_1).await?;
    let r = cx
        .start_goal(json!({"item": "plastic-bar", "per_second": 0.2}))
        .await?;
    println!("  goal: {}", cut(&r.to_string(), 400));
    cx.set_goal(l::ADVANCED_OIL_2);
    // The planned topology: four machines (refinery, heavy cracker, light cracker, plant) and five nets (the water of each of
    // the first three, the two merges).
    let shape = cx.json(l::ADVANCED_OIL_3).await?;
    println!("  graph: {shape}");
    check_eq!(
        &cx.id,
        shape["stages"],
        json!([
            "advanced-oil-processing",
            "heavy-oil-cracking",
            "light-oil-cracking",
            "plastic-bar"
        ]),
        "four machines in dependency order: {shape}"
    );
    let ordered = |v: &Value| {
        let mut s: Vec<String> = list(v).iter().map(d).collect();
        s.sort();
        s
    };
    check_eq!(
        &cx.id,
        ordered(&shape["kinds"]),
        [
            "join:light-oil",
            "join:petroleum-gas",
            "pump:water",
            "pump:water",
            "pump:water"
        ]
        .map(String::from)
        .to_vec(),
        "three pumped water nets and two merges: {}",
        shape["kinds"]
    );
    check!(
        &cx.id,
        truthy(&shape["graph"])
            && ordered(&shape["outs"]).join(",") == "heavy-oil,light-oil,petroleum-gas",
        "the refinery pipes three fluids on: {}",
        shape["outs"]
    );
    cx.lua(l::ADVANCED_OIL_4).await?;
    let planned = cx
        .plan(
            PLASTIC_HOLDER,
            "graph: refinery, crackers, plant, nets",
            600,
            "nil",
        )
        .await?;
    cx.lua(l::ADVANCED_OIL_6).await?;
    println!(
        "  graph planned: {} calls, worst {:.2} ms",
        planned.calls, planned.worst
    );
    println!("  graph log: {}", cx.last(l::ADVANCED_OIL_7).await?);
    let g = cx
        .until_or(&r["id"], "at the failure", l::ADVANCED_OIL_8)
        .await?;
    cx.complete(&g)?;
    let st = cx.json(l::ADVANCED_OIL_9).await?;
    println!("  graph: {st}");
    check!(
        &cx.id,
        st["slots"] == 9 && st["machines"] == 4 && st["nets"] == 5,
        "four machines and five nets: {st}"
    );
    check!(
        &cx.id,
        entries(&st["made"]).iter().all(|(_, n)| num(n) > 0.0),
        "every machine of the chain crafted: {}",
        st["made"]
    );
    // (Right after the line completes, only the start-up's own words are allowed: a machine still filling its fluid. Over the
    // five minutes below, starvation is counted.)
    // (OUTPUT_FULL only as the last stage's: the plant waiting on its output inserter; a refinery or cracker with a full output
    // is the chain out of balance.)
    check!(
        &cx.id,
        !truthy(&st["structural"])
            && (st["code"] == "none"
                || st["code"] == "FLUID_STARVED"
                || (st["code"] == "OUTPUT_FULL" && truthy(&st["dfinal"]))),
        "the whole graph is whole and its nets reach their ports ({}: {})",
        d(&st["code"]),
        d(&st["why"])
    );
    check!(
        &cx.id,
        st["final"] == 1 && st["tanks"] == 0,
        "only the plant is the product's, no tank: {st}"
    );
    check!(
        &cx.id,
        num(&st["measured"]) >= 12.0 * 0.9,
        "measured at the plant's chest, within the goal's own tolerance of the 12 a minute asked (the verify minute includes the start-up): {}",
        d(&st["measured"])
    );
    // Pumps of the line: counted by force and by the area the line was built in, not by name over the whole surface.
    // (The plan's own area: the box round every part of the layout and the pumps' tiles, two tiles of margin; the test world
    // has a lake of its own with no pump on it.)
    let pumps = cx.number(l::ADVANCED_OIL_10).await?;
    let at = cx.last(l::ADVANCED_OIL_11).await?;
    check_eq!(
        &cx.id,
        pumps,
        3.0,
        "three offshore pumps of the engineer's, one per water net (pumps at {at})"
    );
    // One net per fluid edge: the seven nets (crude, three waters, heavy, light, petroleum gas) have seven distinct fluid
    // segments; a merge is in the segment of the net it joins.
    let segs = cx.json(l::ADVANCED_OIL_12).await?;
    println!("  segments: {segs}");
    let slots = list(&segs["slots"]);
    check!(
        &cx.id,
        slots.iter().all(|x| x["id"] != -1),
        "every slot's pipes have a segment: {segs}"
    );
    check_eq!(
        &cx.id,
        segs["distinct"],
        json!(7),
        "seven isolated nets (a merge shares the net it joins): {segs}"
    );
    for j in slots.iter().filter(|x| truthy(&x["join"])) {
        let target = slots
            .iter()
            .find(|x| !truthy(&x["join"]) && x["stage"] == j["stage"] && x["fluid"] == j["fluid"]);
        check!(
            &cx.id,
            target.is_some_and(|t| t["id"] == j["id"]),
            "the {} merge is on the net of stage {}: {}",
            d(&j["fluid"]),
            d(&j["stage"]),
            json!([j, target])
        );
    }
    // A foreign pipe beside a pumped net and beside a merge: EDGE_SHARED, naming that slot (and gone again afterwards: whole).
    let slot_of = async |join: bool| {
        cx.number(&tpl(l::ADVANCED_OIL_13, &[("join", &join)]))
            .await
    };
    let settle = async || -> R<()> {
        cx.speed(20).await?;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        cx.speed(1).await
    };
    for join in [false, true] {
        let what = if join { "merge" } else { "pumped net" };
        let idx = slot_of(join).await?;
        check!(&cx.id, idx > 4.0, "a {what} slot exists ({idx})");
        cx.lua(&tpl(l::ADVANCED_OIL_14, &[("idx", &idx)])).await?;
        settle().await?;
        let probe = cx.json(l::ADVANCED_OIL_17).await?;
        println!(
            "  a pipe beside the {what}: {}",
            cut(&probe.to_string(), 300)
        );
        check!(
            &cx.id,
            truthy(&probe["made"]) && probe["code"] == "EDGE_SHARED",
            "a foreign pipe on a {what} is named: {probe}"
        );
        settle().await?;
        let after = cx.json(l::ADVANCED_OIL_20).await?;
        check!(
            &cx.id,
            !truthy(&after["structural"]),
            "the line is whole again once the pipe is gone (no structural verdict; starvation while it refills isn't one): {after}"
        );
    }
    // A destroyed pipe of a net is put back (the engineer repairs it) and the line is whole again.
    let repair = slot_of(false).await?;
    let before = cx.number(l::ADVANCED_OIL_21).await?;
    cx.lua(&tpl(l::ADVANCED_OIL_22, &[("repairIdx", &repair)]))
        .await?;
    cx.wait(
        "the destroyed net pipe is put back",
        240.0,
        600,
        async || {
            cx.nudge().await;
            cx.speed(20).await?;
            let n = cx.number(l::ADVANCED_OIL_24).await?;
            let v = cx.json(l::ADVANCED_OIL_25).await?;
            Ok((n == before && !truthy(&v["structural"])).then_some(()))
        },
    )
    .await?;
    cx.speed(1).await?;
    // Heavy and light balance: over game minutes the refinery is never backed up for long (a full heavy or light output stops
    // it and every product with it) and the plant keeps its rate, with the coal supplier's chest standing in for the base.
    cx.lua(l::ADVANCED_OIL_27).await?;
    cx.speed(30).await?;
    const WINDOW_TICKS: f64 = 5.0 * 3600.0;
    let bal = cx
        .wait("five game minutes of the chain", 400.0, 500, async || {
            cx.nudge().await;
            let v = cx.json(l::ADVANCED_OIL_29).await?;
            Ok((num(&v["dt"]) >= WINDOW_TICKS).then_some(v))
        })
        .await?;
    cx.speed(1).await?;
    println!("  balance: {bal}");
    let (dt, crafts, samples) = (num(&bal["dt"]), num(&bal["crafts"]), num(&bal["samples"]));
    let bars = (crafts * 2.0) / (dt / 3600.0);
    check!(
        &cx.id,
        bars >= 12.0 * 0.9,
        "the plant kept its rate over {} game minutes: {bars:.1} bars a minute",
        dt / 3600.0
    );
    // (Every machine of the chain, the refinery and both crackers included: a full heavy or light output stops it and everything
    // after.)
    // (The plant, the last stage, waits for its output inserter by the plastic it makes: its chest filling is checked below, the
    // heavy and light balance is the other three's.)
    // (Backed up, a share of the samples, over 33 runs of this test: the refinery median 0.09, p90 0.21, 32 of 33 under 0.40
    // (one run, the chain out of balance, 0.86); the heavy cracker never; the light cracker 0.04 at most but in that same run
    // (0.41). So the refinery may be backed up for under 40% of the samples, a cracker for under 25%.)
    for (stage, n) in entries(&bal["full"])
        .into_iter()
        .filter(|(k, _)| number(k) < 4.0)
    {
        let limit = if number(&stage) == 1.0 { 0.4 } else { 0.25 };
        check!(
            &cx.id,
            num(n) <= samples * limit,
            "stage {stage} wasn't backed up for long (heavy and light balanced; it crafts in the window, below): {} of {samples} samples, limit {limit}",
            d(n)
        );
    }
    // (A machine waiting for its fluid is the chain running at what the well gives: the refinery and both crackers wait on crude
    // oil and on each other most of the time, the plant on its inserter. What mustn't happen is an item, fuel or power shortage
    // in more than a quarter of the samples, or a machine that never crafts.)
    let short = re("item_ingredient_shortage|no_ingredients|no_fuel|no_power|low_power");
    for (k, n) in entries(&bal["names"]) {
        if short.is_match(&k) {
            check!(
                &cx.id,
                num(n) <= samples * 0.25,
                "{k} in {} of {samples} samples",
                d(n)
            );
        }
    }
    let made = entries(&bal["made"]);
    for (stage, m0) in entries(&bal["m0"]) {
        let now = made.iter().find(|(k, _)| *k == stage).map(|(_, v)| *v);
        check!(
            &cx.id,
            now.map_or(0.0, num) > num(m0),
            "stage {stage} crafted in the window: {} -> {}",
            d(m0),
            wire::display(now)
        );
    }
    let chest = num(&bal["chest"]);
    check!(
        &cx.id,
        crafts > 0.0 && chest >= crafts * 2.0 * 0.8,
        "the plant's chest grew with what it made: +{chest} bars for {crafts} crafts (at least 80% of {})",
        crafts * 2.0
    );
    // An owner mines a pipe of a net: said (OWNER_REMOVED), never put back.
    let owner = slot_of(false).await?;
    cx.lua(&tpl(l::ADVANCED_OIL_31, &[("ownerIdx", &owner)]))
        .await?;
    cx.speed(20).await?;
    let mined = cx
        .wait(
            "OWNER_REMOVED is said for the net's pipe",
            90.0,
            400,
            async || {
                cx.nudge().await;
                let v = cx.json(l::ADVANCED_OIL_33).await?;
                Ok((v["code"] == "OWNER_REMOVED").then_some(v))
            },
        )
        .await?;
    tokio::time::sleep(Duration::from_millis(4000)).await;
    cx.speed(1).await?;
    let back = cx.number(l::ADVANCED_OIL_35).await?;
    check_eq!(
        &cx.id,
        back,
        0.0,
        "the pipe the owner mined is not put back ({})",
        d(&mined["code"])
    );
    Ok(format!(
        "advanced oil -> cracking -> plastic by one goal: 4 machines, 5 nets, measured {}/min, {bars:.1} bars a minute over {:.1} game minutes, the line repaired and isolated",
        d(&st["measured"]),
        dt / 3600.0
    ))
}

pub(super) async fn advanced_oil_row(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::ADVANCED_OIL_ROW_1).await?;
    let r = cx
        .start_goal(json!({"item": "plastic-bar", "per_second": 2}))
        .await?;
    println!("  goal: {}", cut(&r.to_string(), 300));
    cx.set_goal(l::ADVANCED_OIL_ROW_2);
    let shape = cx.json(l::ADVANCED_OIL_ROW_3).await?;
    println!("  graph: {shape}");
    let stages = |recipe: &str| {
        list(&shape["stages"])
            .iter()
            .filter(|x| **x == recipe)
            .count()
    };
    check_eq!(
        &cx.id,
        stages("advanced-oil-processing"),
        2,
        "the refinery stage is two machines: {}",
        shape["stages"]
    );
    check!(
        &cx.id,
        stages("plastic-bar") >= 2,
        "the plant stage is a row: {}",
        shape["stages"]
    );
    cx.lua(l::ADVANCED_OIL_ROW_4).await?;
    let planned = cx
        .plan(
            PLASTIC_HOLDER,
            "graph row: refineries, crackers, plants, nets",
            5000,
            "nil",
        )
        .await?;
    cx.lua(l::ADVANCED_OIL_ROW_6).await?;
    println!(
        "  graph row planned: {} calls, worst {:.2} ms",
        planned.calls, planned.worst
    );
    println!("  graph log: {}", cx.last(l::ADVANCED_OIL_ROW_7).await?);
    let g = cx
        .until_or(&r["id"], "at the failure", l::ADVANCED_OIL_ROW_8)
        .await?;
    cx.complete(&g)?;
    let st = cx.json(l::ADVANCED_OIL_ROW_9).await?;
    println!("  graph row: {st}");
    check!(
        &cx.id,
        num(&st["machines"]) >= 7.0 && num(&st["nets"]) >= 9.0,
        "seven machines and nets for each: {st}"
    );
    check!(
        &cx.id,
        list(&st["made"]).iter().all(|n| num(n) > 0.0),
        "every machine of the rows crafted: {}",
        st["made"]
    );
    check!(
        &cx.id,
        !truthy(&st["structural"]),
        "whole: {} {}",
        d(&st["code"]),
        d(&st["why"])
    );
    check!(
        &cx.id,
        num(&st["distinct"]) >= 8.0,
        "the nets are apart: crude, a water each, heavy, light and petroleum gas ({} fluid segments)",
        d(&st["distinct"])
    );
    check!(
        &cx.id,
        num(&st["finals"]) >= 2.0 && num(&st["measured"]) >= 120.0 * 0.8,
        "measured at the plants' chests at least 80% of the 120 a minute asked: {}",
        d(&st["measured"])
    );
    Ok(format!(
        "advanced oil at 2 bars a second: {} machines in rows ({} plants), {} nets, {} fluid segments, measured {}/min",
        d(&st["machines"]),
        d(&st["finals"]),
        d(&st["nets"]),
        d(&st["distinct"]),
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

/// A well far from the grid with big poles unlocked and in the pack: the way there takes them, and they are the line's.
pub(super) async fn field_poles(cx: &Cx<'_>) -> R<String> {
    cx.lua(&field_setup("")).await?;
    cx.lua(r#"@FL@local stale = s.find_entities_filtered{name = "crude-oil"} for _, x in ipairs(stale) do x.destroy() end s.create_entity{name = "crude-oil", position = {math.floor(o.x) + 60.5, math.floor(o.y) + 14.5}, amount = 900000, force = "neutral"} rec.entity.force.recipes["big-electric-pole"].enabled = true rec.entity.insert{name = "big-electric-pole", count = 20} rcon.print(1)"#)
        .await?;
    let r = cx
        .start_goal(json!({"item": "petroleum-gas", "per_second": 4}))
        .await?;
    let g = cx.until(&r["id"]).await?;
    cx.complete(&g)?;
    cx.set_goal(l::FIELD_9);
    let st = cx
        .json(r#"@GOAL@local big, small = 0, 0 for _, list in ipairs({F.pump_line or {}, F.line or {}}) do for _, p in ipairs(list) do if p.item == "big-electric-pole" then if s.find_entity("big-electric-pole", p) then big = big + 1 end else small = small + 1 end end end local pump = FL.find(s, F.pump.entity, F.pump.position, f, F) rcon.print(helpers.table_to_json({big = big, small = small, powered = pump.is_connected_to_electric_network()}))"#)
        .await?;
    println!("  poles: {st}");
    check!(
        &cx.id,
        num(&st["big"]) > 0.0 && truthy(&st["powered"]),
        "the way to the well stands on big poles: {st}"
    );
    Ok(format!(
        "a well 60 tiles out powered over {} big poles ({} small)",
        d(&st["big"]),
        d(&st["small"])
    ))
}
