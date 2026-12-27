//! Advanced oil processing.
use super::*;
use crate::suites::util::wait_ticks;

pub(in super::super::super) async fn advanced_oil(cx: &Cx<'_>) -> R<String> {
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
    // (A full output is no fault by itself, the plant's on its inserter or a stage's while the next takes less than it makes:
    // whether the chain is in balance is the five minutes' to say, below.)
    check!(
        &cx.id,
        !truthy(&st["structural"])
            && (st["code"] == "none"
                || st["code"] == "FLUID_STARVED"
                || st["code"] == "OUTPUT_FULL"),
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
        num(&st["measured"]) >= 12.0 * 0.8,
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
    // A pipe laid while a sweep is under way, beside a part it has passed, is seen by the next sweep: the one that missed it
    // isn't the last word.
    let idx = slot_of(true).await?;
    let swept = cx
        .json(&tpl(
            &[l::ADVANCED_OIL_14, l::ADVANCED_OIL_14_SWEPT].concat(),
            &[("idx", &idx)],
        ))
        .await?;
    check!(
        &cx.id,
        truthy(&swept["made"])
            && swept["under_way"] != "EDGE_SHARED"
            && swept["after"] == "EDGE_SHARED",
        "the sweep under way misses the pipe, the next one names it: {swept}"
    );
    for join in [false, true] {
        let what = if join { "merge" } else { "pumped net" };
        let idx = slot_of(join).await?;
        check!(&cx.id, idx > 4.0, "a {what} slot exists ({idx})");
        // (Laid with a sweep under way: what is asked for is a fresh answer, not the end of that one.)
        let laid = [l::ADVANCED_OIL_14, l::ADVANCED_OIL_14_LAID].concat();
        cx.lua(&tpl(&laid, &[("idx", &idx)])).await?;
        let probe = cx
            .wait("a fresh answer about the line", 120.0, 200, async || {
                let v = cx.json(l::ADVANCED_OIL_17).await?;
                Ok((!truthy(&v["pending"])).then_some(v))
            })
            .await?;
        println!(
            "  a pipe beside the {what}: {}",
            cut(&probe.to_string(), 300)
        );
        check!(
            &cx.id,
            truthy(&probe["made"]) && probe["code"] == "EDGE_SHARED",
            "a foreign pipe on a {what} is named: {probe}"
        );
        // (By the mod's own next look, not by the clock: a busy host plays few ticks in a second and a half.)
        settle().await?;
        cx.speed(20).await?;
        let mut after = Value::Null;
        for _ in 0..120 {
            after = cx.json(l::ADVANCED_OIL_20).await?;
            if !truthy(&after["structural"]) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        cx.speed(1).await?;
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
    // Heavy and light balance over five game minutes, the coal supplier's chest standing in for the base: the plant keeps its
    // rate and isn't left short of petroleum gas, and no stage stops for good.
    // (A full output of the refinery or a cracker is no fault by itself: they make more than the plant's output inserter lets it
    // take, so once the petroleum gas net is full they wait, more or less often by how full it was when the window began.)
    cx.lua(l::ADVANCED_OIL_27).await?;
    cx.speed(30).await?;
    const WINDOW_TICKS: f64 = 5.0 * 3600.0;
    let bal = cx
        // (A look every tenth of a second: at two a second some twenty looks were a coin's toss over a quarter, at the same rate.)
        .wait("five game minutes of the chain", 400.0, 100, async || {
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
    // (Out of balance, heavy or light oil fills up, the refinery stops and the plant runs dry.)
    check!(
        &cx.id,
        num(&bal["hungry"]) <= samples * 0.25,
        "the plant wasn't left short of petroleum gas: {} of {samples} samples (backed up, per stage: {})",
        d(&bal["hungry"]),
        bal["full"]
    );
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
    for (stage, half) in entries(&bal["half"]) {
        let now = made.iter().find(|(k, _)| *k == stage).map(|(_, v)| *v);
        check!(
            &cx.id,
            now.map_or(0.0, num) > num(half),
            "stage {stage} still crafted in the second half of the window: {} -> {}",
            d(half),
            wire::display(now)
        );
    }
    check!(
        &cx.id,
        entries(&bal["half"]).len() == 4,
        "all four stages were read half way: {}",
        bal["half"]
    );
    let chest = num(&bal["chest"]);
    check!(
        &cx.id,
        crafts > 0.0 && chest >= crafts * 2.0 * 0.8,
        "the plant's chest grew with what it made: +{chest} bars for {crafts} crafts (at least 80% of {})",
        crafts * 2.0
    );
    // A supplier not looked up yet, on a tick with no planning budget left, isn't "no supplier": the coal is taken from its
    // chest, not mined by hand (two minutes of mining for forty coal, the plant dry meanwhile).
    let job = cx.json(l::ADVANCED_OIL_SUPPLY).await?;
    check!(
        &cx.id,
        d(&job["steps"]).contains("take coal"),
        "the plant's coal comes from the supplier's chest on a tick with no budget left: {job}"
    );
    // A choked chain names what chokes it: the plant's chest full, the refinery backs up behind it, and the line says the
    // plant's chest, not the refinery's output.
    cx.speed(20).await?;
    cx.wait(
        "the refinery backs up behind the plant's full chest",
        240.0,
        500,
        async || {
            cx.nudge().await;
            Ok((cx.last(l::ADVANCED_OIL_CHOKE).await? == "true").then_some(()))
        },
    )
    .await?;
    let choked = cx.json(l::ADVANCED_OIL_CHOKED).await?;
    cx.speed(1).await?;
    println!("  choked: {choked}");
    check!(
        &cx.id,
        choked["code"] == "OUTPUT_FULL"
            && d(&choked["why"]).contains("chemical-plant")
            && d(&choked["why"]).contains("chest"),
        "the chain backed up behind the plant's full chest names it: {choked}"
    );
    cx.lua(l::ADVANCED_OIL_UNCHOKE).await?;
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
    // (80 game seconds: time for a repair to put it back.)
    wait_ticks(cx.w.server, 4800).await?;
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

pub(in super::super::super) async fn advanced_oil_row(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::ADVANCED_OIL_ROW_1).await?;
    cx.lua(l::HOLD_SEARCH).await?;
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
