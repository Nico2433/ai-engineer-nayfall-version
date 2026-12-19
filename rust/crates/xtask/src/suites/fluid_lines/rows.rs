//! Items beside the fluid, repairs, Fulgora end to end, rows of machines and the layout index.
use super::*;
use crate::check_match;
use crate::timing;

const IDLE: &str = "idle";

pub(super) async fn concrete(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::CONCRETE_1).await?;
    // Another owner's chests prove nothing for this owner: with only theirs in the ledger the goal is blocked.
    let other = cx
        .tool(json!({"item": "concrete", "per_minute": 6}))
        .await?;
    check!(
        &cx.id,
        other.ok
            && other.result["status"] == "BLOCKED"
            && matches(
                "no proven supply|UNKNOWN_CAPABILITY",
                other.result["reason"].as_str().unwrap_or("")
            ),
        "another owner's suppliers don't count: {}",
        cut(&other.result.to_string(), 300)
    );
    cx.tool(json!({"action": "cancel", "id": other.result["id"]}))
        .await?;
    cx.lua(l::CONCRETE_2).await?;
    let r = cx
        .start_goal(json!({"item": "concrete", "per_minute": 6}))
        .await?;
    println!("  goal: {}", cut(&r.to_string(), 360));
    check!(
        &cx.id,
        r["fed"].as_str().unwrap_or("").contains("pump"),
        "fed by its own pump: {}",
        wire::display(r.get("fed"))
    );
    let g = cx
        .until_or(&r["id"], "at the failure", l::CONCRETE_3)
        .await?;
    cx.complete(&g)?;
    cx.set_goal(l::CONCRETE_4);
    let st = cx.json(l::CONCRETE_5).await?;
    println!("  line: {st}");
    check!(
        &cx.id,
        list(&st["inputs"]).len() == 2 && num(&st["made"]) > 0.0 && num(&st["concrete"]) > 0.0,
        "concrete made from both items and water: {st}"
    );
    // The supply removed (the chests, the input chests and what the machine holds): said after the grace, then restored.
    cx.lua(l::CONCRETE_6).await?;
    cx.lua(l::CONCRETE_7).await?;
    let starved = cx
        .wait("the shortage is said", 240.0, 500, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            let v = cx.json(l::CONCRETE_9).await?;
            Ok((v["code"] == "ITEM_STARVED").then_some(v))
        })
        .await?;
    println!("  short: {}", cut(&starved.to_string(), 300));
    check_match!(
        &cx.id,
        d(&starved["problem"]),
        "iron-ore|stone-brick",
        "the missing item is named"
    );
    // (Not a supplier search for each low-stock decision: the chosen chests are kept on the goal, an empty search retried every
    // 600 ticks.)
    let calls = cx.json(l::CONCRETE_10).await?;
    println!("  supplier searches while short: {calls}");
    check!(
        &cx.id,
        truthy(&calls["kept"])
            && num(&calls["calls"]) <= (num(&calls["ticks"]) / 600.0).ceil() + 2.0,
        "supplier lookups are kept and paced ({calls})"
    );
    let before = cx.number(l::CONCRETE_11).await?;
    cx.lua(l::CONCRETE_12).await?;
    let after = cx
        .wait("concrete again", 300.0, 500, async || {
            cx.nudge().await;
            let n = cx.number(l::CONCRETE_13).await?;
            Ok((n > before).then_some(n))
        })
        .await?;
    // A transfer planned for one chest does nothing to another entity put there since (its unit number is checked when it runs).
    let identity = cx.json(l::CONCRETE_14).await?;
    cx.wait("the wrong-unit take ends", 60.0, 400, async || {
        Ok((cx.last(l::CONCRETE_15).await? == IDLE).then_some(()))
    })
    .await?;
    let after_take = cx.number(l::CONCRETE_16).await?;
    check_eq!(
        &cx.id,
        after_take,
        number(&d(&identity)),
        "a take planned for another unit takes nothing"
    );
    // A burner input inserter: out of fuel it is named; given coal the engineer fuels it.
    cx.lua(l::CONCRETE_17).await?;
    let fuel = cx
        .wait(
            "the input inserter's fuel is named",
            60.0,
            300,
            async || {
                cx.nudge().await;
                let c = cx.last(l::CONCRETE_18).await?;
                Ok(c.starts_with("NO_FUEL").then_some(c))
            },
        )
        .await?;
    cx.lua(l::CONCRETE_19).await?;
    println!("  burner input inserter: {}", cut(&fuel, 200));
    check_match!(
        &cx.id,
        fuel,
        r"^NO_FUEL \| the input burner-inserter",
        "an input inserter out of fuel is named"
    );
    cx.wait("the input inserter is fuelled", 120.0, 500, async || {
        cx.nudge().await;
        cx.speed(20).await?;
        Ok((cx.number(l::CONCRETE_21).await? > 0.0).then_some(()))
    })
    .await?;
    // A chest full of something else can't take the item: INPUT_BLOCKED with its coordinates, and nothing is taken for it.
    cx.lua(l::CONCRETE_22).await?;
    let blocked = cx
        .wait("INPUT_BLOCKED is said", 240.0, 500, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            let v = cx.json(l::CONCRETE_24).await?;
            Ok((v["code"] == "INPUT_BLOCKED").then_some(v))
        })
        .await?;
    println!("  blocked: {}", cut(&blocked.to_string(), 240));
    check_match!(
        &cx.id,
        d(&blocked["problem"]),
        r"input chest for stone-brick at \{x = [\d.-]+, y = [\d.-]+\}",
        "the chest's coordinates are said"
    );
    let brick = number(last_line(
        cx.lua(l::CONCRETE_25)
            .await?
            .split('|')
            .next()
            .unwrap_or(""),
    ));
    check!(
        &cx.id,
        brick >= cx.number(l::CONCRETE_26).await?,
        "nothing is taken for the blocked chest"
    );
    cx.lua(l::CONCRETE_27).await?;
    Ok(format!(
        "concrete from water, iron ore and stone bricks carried from other goals' chests ({} crafts, {} in the chest); ITEM_STARVED named the missing item with the supply removed; production went on once restored ({before} -> {after})",
        d(&st["made"]),
        d(&st["concrete"])
    ))
}

pub(super) async fn rate(cx: &Cx<'_>) -> R<String> {
    let r = cx
        .tool(json!({"item": "iron-gear-wheel", "per_second": 0.02}))
        .await?;
    check!(&cx.id, r.ok, "{}", shown(&r));
    check_eq!(
        &cx.id,
        r.result["per_second"],
        json!(0.02),
        "reported as asked, 0.02 a second: {}",
        cut(&r.result.to_string(), 200)
    );
    check!(
        &cx.id,
        r.result.get("per_minute").is_none() && !matches(r"/min\b", &r.result.to_string()),
        "nothing per minute in the answer: {}",
        cut(&r.result.to_string(), 300)
    );
    let st = cx
        .tool(json!({"action": "status", "id": r.result["id"]}))
        .await?;
    check_eq!(
        &cx.id,
        st.result["per_second"],
        json!(0.02),
        "the status says it the same"
    );
    let both = cx
        .tool(json!({"item": "iron-gear-wheel", "per_second": 0.5, "per_minute": 30}))
        .await?;
    check!(&cx.id, !both.ok, "both rates are refused");
    cx.tool(json!({"action": "cancel", "id": r.result["id"]}))
        .await?;
    Ok(
        "per_second 0.02 is 1.2/min and 0.02/s in the answer and the status; both rates refused"
            .into(),
    )
}

pub(super) async fn fulgora_repair(cx: &Cx<'_>) -> R<String> {
    // (Always day: Fulgora's lightning, at night, destroys pipes of the line, and where the night falls depends on how long the
    // test took to get here.)
    cx.lua("@FL@s.always_day = true rcon.print(1)").await?;
    cx.lua(&format!("@FL@{}", channel_fixture())).await?;
    let r = cx
        .start_goal(
            json!({"item": "solid-fuel", "recipe": "solid-fuel-from-heavy-oil", "per_second": 0.2}),
        )
        .await?;
    let g = cx.until(&r["id"]).await?;
    cx.complete(&g)?;
    cx.set_goal(l::FULGORA_REPAIR_1);
    let adv = async |ticks: u32| -> R<()> {
        let t0 = cx.tick().await?;
        cx.speed(20).await?;
        let waited: R<()> = async {
            while cx.tick().await? < t0 + f64::from(ticks) {
                cx.nudge().await;
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            Ok(())
        }
        .await;
        cx.speed(1).await?;
        waited
    };
    // (a) A player mined a pipe; the verdict still in the goal says MISSING_PART: nothing is put back.
    cx.lua(l::FULGORA_REPAIR_7).await?;
    // (The engineer looks at the line again when the helper polls, a wall-clock cadence: slices until the verdict changes.)
    let mut a = Value::Null;
    for round in 0..6 {
        adv(if round == 0 { 1200 } else { 600 }).await?;
        a = cx.json(l::FULGORA_REPAIR_6).await?;
        if a["code"] == "OWNER_REMOVED" {
            break;
        }
    }
    println!("  after a player's removal: {a}");
    check!(
        &cx.id,
        num(&a["pipes"]) == num(&a["total"]) - 1.0 && a["code"] == "OWNER_REMOVED",
        "the mined pipe stays out and is said ({a})"
    );
    // The pipe back by hand (bound to the goal), the line whole again.
    cx.lua(l::FULGORA_REPAIR_8).await?;
    adv(600).await?;
    // (b) A pipe and the pair's end destroyed, a foreign endpoint in the lane: the pipe comes back, the end doesn't.
    cx.lua(l::FULGORA_REPAIR_9).await?;
    // (The engineer repairs when the helper polls, a wall-clock cadence: the wait is for the pipe, in slices, not for a fixed
    // number of ticks.)
    let mut b = Value::Null;
    for round in 0..6 {
        adv(if round == 0 { 1800 } else { 600 }).await?;
        b = cx.json(l::FULGORA_REPAIR_10).await?;
        if truthy(&b["pipe"]) {
            break;
        }
    }
    println!("  two parts missing, foreign endpoint in the lane: {b}");
    check!(
        &cx.id,
        truthy(&b["pipe"]) && !truthy(&b["end_back"]),
        "the pipe is put back and the end is not ({b})"
    );
    cx.lua(l::FULGORA_REPAIR_11).await?;
    adv(1800).await?;
    let b2 = cx.json(l::FULGORA_REPAIR_12).await?;
    check!(
        &cx.id,
        truthy(&b2["end_back"]),
        "the end is put back once the lane is clear"
    );
    // (c) A pipe destroyed with another network's pipe beside its tile: not put back.
    let c = cx.json(l::FULGORA_REPAIR_13).await?;
    if !truthy(&c["none"]) {
        adv(1200).await?;
        let still = cx.json(l::FULGORA_REPAIR_14).await?;
        check_eq!(
            &cx.id,
            still["back"],
            json!(false),
            "a pipe isn't put back beside another network's pipe"
        );
        cx.lua(l::FULGORA_REPAIR_15).await?;
        adv(1800).await?;
        let after = cx.json(l::FULGORA_REPAIR_16).await?;
        check!(
            &cx.id,
            truthy(&after["back"]),
            "put back once the foreign pipe is gone"
        );
    }
    // (d) The check made right before the entity is created: the engineer's own decisions held off, a place job for the pair's
    // missing end queued (it passed the check then), a foreign endpoint added in the lane before the job runs: not built.
    cx.lua(l::FULGORA_REPAIR_17).await?;
    let queue = async || cx.last(l::FULGORA_REPAIR_18).await;
    let idle = async || {
        cx.wait("the place job ends", 120.0, 400, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            Ok((cx.last(l::FULGORA_REPAIR_20).await? == IDLE).then_some(()))
        })
        .await
    };
    let end_at = async || {
        cx.number(&tpl(l::FULGORA_REPAIR_21, &[("ground", &"F.grounds[1].b")]))
            .await
    };
    cx.lua(l::FULGORA_REPAIR_22).await?;
    // (Ticks held while the job is queued and the foreign endpoint added: with the host busy the two RCON calls can be many
    // ticks apart, and the job would build the end between them: the guard is only tested when the endpoint is there before it
    // runs.)
    cx.lua(l::FULGORA_REPAIR_23).await?;
    check_eq!(
        &cx.id,
        queue().await?,
        "queued",
        "the end's place step passes the check when queued"
    );
    cx.lua(l::FULGORA_REPAIR_24).await?;
    idle().await?;
    check_eq!(
        &cx.id,
        end_at().await?,
        0.0,
        "a foreign endpoint added before the job runs: the end is not built"
    );
    cx.lua(l::FULGORA_REPAIR_25).await?;
    check_eq!(&cx.id, queue().await?, "queued", "queued again");
    idle().await?;
    check_eq!(
        &cx.id,
        end_at().await?,
        1.0,
        "and built once the lane is clear"
    );
    // (e) Another entity of a pipe's name standing at a planned spot beside a missing pipe is not ours: no pipe put there.
    let adj = cx.json(l::FULGORA_REPAIR_26).await?;
    println!("  foreign pipe at a planned spot: {adj}");
    check!(
        &cx.id,
        adj["safe"] == false && adj["ours"] == false,
        "an unbound same-name pipe is not ours and keeps the next pipe from going up: {adj}"
    );
    cx.lua(l::FULGORA_REPAIR_27).await?;
    Ok("a stale MISSING_PART after a player's removal rebuilds nothing; a missing pipe is repaired while the pair's end with a foreign endpoint in its lane isn't; a pipe isn't put back beside another network's pipe; a foreign endpoint added while the end was queued stops it being built; a same-name pipe at a planned spot isn't ours".into())
}

/// Fulgora: solid fuel from heavy oil, the way test:planet-goals sets it up (recipes, parts and a powered pole given).
async fn fulgora_setup(cx: &Cx<'_>) -> R<()> {
    let surface = json!(cx.w.surface).to_string();
    cx.w.lua(&tpl(l::FULGORA_SETUP_1, &[("e1", &surface)]))
        .await?;
    Ok(())
}

pub(super) async fn fulgora(cx: &Cx<'_>) -> R<String> {
    fulgora_setup(cx).await?;
    let r = cx
        .start_goal(
            json!({"item": "solid-fuel", "recipe": "solid-fuel-from-heavy-oil", "per_second": 0.2}),
        )
        .await?;
    println!("  goal: {}", cut(&r.to_string(), 400));
    check_eq!(
        &cx.id,
        r["target_per_second"],
        json!(0.2),
        "0.2 items a second, said as asked"
    );
    let fluid = &r["fluid"];
    check_eq!(
        &cx.id,
        json!([fluid["name"], fluid["unit"], fluid["requested_per_second"]]),
        json!(["heavy-oil", "units/s", 4]),
        "the fluid rate in units/s: {fluid}"
    );
    let g = cx.until(&r["id"]).await?;
    cx.complete(&g)?;
    let st = cx.json(l::FULGORA_1).await?;
    println!("  line: {st}");
    check_eq!(&cx.id, st["state"], json!("ok"), "the live port is fed");
    check!(
        &cx.id,
        st["bound"] == st["parts"] && st["with_unit"] == st["bound"],
        "every part is bound to its entity ({} of {}, {} with a unit number)",
        d(&st["bound"]),
        d(&st["parts"]),
        d(&st["with_unit"])
    );
    check!(
        &cx.id,
        num(&st["boxes"]) >= 6.0 && num(&st["areas"]) >= num(&st["boxes"]) && truthy(&st["search"]),
        "a box per part kept ({}) and joined to the reserved areas ({})",
        d(&st["boxes"]),
        d(&st["areas"])
    );
    check!(
        &cx.id,
        num(&st["sweeps"]) > 0.0,
        "the parts were looked at in sweeps"
    );
    Ok(format!(
        "solid fuel from heavy oil on Fulgora: {}; port ok, {} parts bound, {} boxes reserved",
        cut(&d(&g["reason"]), 80),
        d(&st["bound"]),
        d(&st["boxes"])
    ))
}

pub(super) async fn row_fulgora(cx: &Cx<'_>) -> R<String> {
    fulgora_setup(cx).await?;
    cx.lua(l::ROW_FULGORA_1).await?;
    let ask = |rate: f64| json!({"item": "solid-fuel", "recipe": "solid-fuel-from-heavy-oil", "per_second": wire::num(rate)});
    let big = cx.tool(ask(10.0)).await?;
    let reason = big.result["reason"].as_str().unwrap_or("");
    check!(
        &cx.id,
        big.ok
            && big.result["status"] == "BLOCKED"
            && reason.contains("RATE_LIMIT")
            && reason.contains("ask for at most"),
        "a rate beyond a row is refused first: {}",
        cut(&big.result.to_string(), 300)
    );
    cx.tool(json!({"action": "cancel", "id": big.result["id"]}))
        .await?;
    let surface = json!(cx.w.surface).to_string();
    check_eq!(
        &cx.id,
        cx.number(&tpl(l::ROW_FULGORA_2, &[("e1", &surface)]))
            .await?,
        0.0,
        "nothing was built for it"
    );
    let r = cx.start_goal(ask(1.6)).await?;
    println!("  goal: {}", cut(&r.to_string(), 400));
    check_eq!(
        &cx.id,
        r["fluid"]["machines"],
        json!(2),
        "two chemical plants: {}",
        r["fluid"]
    );
    let g = cx
        .until_or(&r["id"], "at the failure", l::ROW_FULGORA_3)
        .await?;
    cx.complete(&g)?;
    let measured = re(r"output verified: ([\d.]+)/s")
        .captures(g["reason"].as_str().unwrap_or(""))
        .map_or(f64::NAN, |c| number(&c[1]));
    check!(
        &cx.id,
        measured >= 1.28,
        "both plants' output measured over a minute: {}",
        d(&g["reason"])
    );
    let st = cx.json(l::ROW_FULGORA_4).await?;
    println!("  row: {st}");
    check_eq!(
        &cx.id,
        json!([
            st["machines"],
            st["rows"],
            st["cells"],
            st["outputs"],
            st["shared"],
            st["pumps"]
        ]),
        json!([2, 1, 2, 2, true, 1]),
        "two machines on one header and one pump: {st}"
    );
    let made: Vec<String> = list(&st["made"]).iter().map(d).collect();
    check!(
        &cx.id,
        list(&st["made"]).iter().all(|n| num(n) > 0.0),
        "both plants produced ({})",
        made.join(", ")
    );
    check_eq!(
        &cx.id,
        st["states"],
        json!(["ok", "ok"]),
        "each machine's input is fed from the pump"
    );
    let (s1, s2) = (&st["sweeps"][0], &st["sweeps"][1]);
    check!(
        &cx.id,
        num(s1) > 0.0 && num(s2) > 0.0,
        "both slots were swept ({} and {} parts looked at)",
        d(s1),
        d(s2)
    );
    check_eq!(
        &cx.id,
        st["code"],
        json!("none"),
        "nothing is wrong with the row"
    );
    check!(
        &cx.id,
        num(&st["areas"]) >= num(&st["boxes"]),
        "every slot's boxes are among the reserved areas"
    );
    Ok(format!(
        "solid fuel 1.6/s from heavy oil: two chemical plants on one header, {} crafts each, {measured}/s measured; 10/s refused as RATE_LIMIT before building",
        made.join(" and ")
    ))
}

pub(super) async fn row_owners(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::ROW_OWNERS_1).await?;
    cx.plan(HOLDER, "row of two", 60, "nil").await?;
    let one = cx.json(l::ROW_OWNERS_3).await?;
    println!("  one row: {one}");
    check!(
        &cx.id,
        one["rows"] == 1 && one["cells"] == 2 && num(&one["pipes2"]) >= 1.0,
        "a row of two planned ({one})"
    );
    // The two owners' plans alternate, a step each, both searching at once on one pond (the first to finish is committed and
    // the other's whole row is checked against it before it is: a clash plans that row again); never one after the other.
    let two = cx.json(l::ROW_OWNERS_4).await?;
    println!("  two owners' rows: {two}");
    check!(
        &cx.id,
        num(&two["both"]) > 5.0,
        "both searches ran at once ({} steps with both going)",
        d(&two["both"])
    );
    check!(
        &cx.id,
        truthy(&two["a"]) && truthy(&two["b"]) && two["rows_a"] == 1 && two["rows_b"] == 1,
        "both owners' rows planned ({two})"
    );
    check!(
        &cx.id,
        two["close"] == 0 && two["same"] == 0 && truthy(&two["pumps_apart"]),
        "each header is its own: no tile of one on or beside the other's, two pumps ({two})"
    );
    // A branch with underground pairs of its own when the first slot has none: it keeps its own ground item and entity, so the
    // places, the sweep and the verdict of the row read them (they used to read slot 1's, nil).
    let ug = cx.json(l::ROW_OWNERS_5).await?;
    println!("  branch with its own pairs: {ug}");
    check!(
        &cx.id,
        ug["entity"] == "pipe-to-ground" && truthy(&ug["first"]) && truthy(&ug["ok"]),
        "a branch keeps its own ground item and the row reads it ({ug})"
    );
    // A missing end isn't put back with a foreign pipe on its surface side (the pipe would join it the moment it stands); with
    // that gone it is.
    let surface = cx.json(l::ROW_OWNERS_6).await?;
    // A foreign pipe on the spot of an end isn't replaced by the end (a pipe and a pipe-to-ground replace each other).
    let onspot = cx.json(l::ROW_OWNERS_7).await?;
    check!(
        &cx.id,
        onspot["ok"] == false && d(&onspot["why"]).contains("stands at its spot"),
        "an end isn't put over a foreign pipe ({onspot})"
    );
    check!(
        &cx.id,
        surface["ok1"] == true
            && surface["ok2"] == false
            && d(&surface["why"]).contains("surface connection")
            && surface["ok3"] == true,
        "a foreign pipe on an end's surface side blocks its repair ({surface})"
    );
    // An end the owner builds back is taken only when the other end of its pair is the line's own, bound: an unbound entity at
    // the mate's spot is foreign, whatever its name and place; bound, it is the mate and the end is taken.
    let mine = cx.json(l::ROW_OWNERS_8).await?;
    check!(
        &cx.id,
        mine["r1"] == false
            && mine["unbound_a"] == false
            && mine["r2"] == true
            && mine["bound_a"] == true,
        "an end is taken only beside a bound mate ({mine})"
    );
    // An end put back needs its mate to be the line's own: with a foreign endpoint in the mate's spot it is refused.
    let mate = cx.json(l::ROW_OWNERS_9).await?;
    check!(
        &cx.id,
        mate["before"] == true && mate["after"] == false,
        "an end isn't put back beside a foreign endpoint in its mate's spot ({mate})"
    );
    Ok("a row of two planned under the worst-tick limit; two owners' rows each with their own pump and header, none of one's tiles on or beside the other's".into())
}

pub(super) async fn row_nauvis(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::ROW_NAUVIS_1).await?;
    let r = cx
        .start_goal(json!({"item": "concrete", "per_second": 1.4}))
        .await?;
    println!("  goal: {}", cut(&r.to_string(), 360));
    check_eq!(
        &cx.id,
        r["fluid"]["machines"],
        json!(2),
        "two assemblers: {}",
        r["fluid"]
    );
    let g = cx.until(&r["id"]).await?;
    cx.complete(&g)?;
    let revs = cx.json(l::ROW_NAUVIS_2).await?;
    check!(
        &cx.id,
        num(&revs["rev"]) >= 2.0 && truthy(&revs["same"]) && num(&revs["n"]) > 5.0,
        "the surface's stored revision moved with the goal and its layout, and the chunk index gives what a full scan does ({revs})"
    );
    cx.set_goal(l::ROW_NAUVIS_3);
    let both = cx.json(l::ROW_NAUVIS_4).await?;
    println!("  both producing: {both}");
    check!(
        &cx.id,
        both["slots"] == 2
            && list(&both["made"]).len() == 2
            && list(&both["made"]).iter().all(|n| num(n) > 0.0),
        "both assemblers produced ({both})"
    );
    // The engineer's own decisions held off while the cut is looked at.
    cx.lua(l::ROW_NAUVIS_5).await?;
    // (1) A branch pipe destroyed: its machine is named; put back by the engineer.
    let cut_pipe = cx.json(l::ROW_NAUVIS_6).await?;
    println!(
        "  destroyed branch pipe: {}",
        cut(&cut_pipe.to_string(), 300)
    );
    let machine_two = "^machine 2 of 2, the assembling-machine-2 at ";
    check!(
        &cx.id,
        cut_pipe["code"] == "MISSING_PART" && matches(machine_two, &d(&cut_pipe["why"])),
        "the destroyed branch pipe names its machine: {cut_pipe}"
    );
    cx.lua(l::ROW_NAUVIS_7).await?;
    cx.wait("the branch pipe is put back", 240.0, 500, async || {
        cx.nudge().await;
        cx.speed(20).await?;
        Ok((cx.number(l::ROW_NAUVIS_9).await? == 1.0).then_some(()))
    })
    .await?;
    // (2) The owner mines it: named, never put back; the first machine goes on.
    cx.lua(l::ROW_NAUVIS_10).await?;
    let mined = cx.json(l::ROW_NAUVIS_11).await?;
    println!("  mined branch pipe: {}", cut(&mined.to_string(), 300));
    check!(
        &cx.id,
        mined["code"] == "OWNER_REMOVED" && matches(machine_two, &d(&mined["why"])),
        "the mined pipe is named with its machine: {mined}"
    );
    cx.lua(l::ROW_NAUVIS_12).await?;
    // (The cut machine's fluid box was emptied with the cut, as a long cut would: it finishes the craft in hand, then makes
    // nothing. The first goes on.)
    let progress = async |more: f64| {
        cx.wait("the first machine goes on", 240.0, 500, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            let now = cx.json(l::ROW_NAUVIS_14).await?;
            check_eq!(
                &cx.id,
                now["back"],
                json!(false),
                "an owner's removal is not put back"
            );
            Ok((num(&now["made"][0]) >= num(&mined["before"][0]) + more).then_some(now))
        })
        .await
    };
    let early = progress(3.0).await?;
    let late = progress(6.0).await?;
    check!(
        &cx.id,
        num(&early["made"][1]) <= num(&mined["before"][1]) + 2.0
            && late["made"][1] == early["made"][1],
        "the cut machine makes nothing meanwhile ({} then {}, before {})",
        early["made"],
        late["made"],
        mined["before"]
    );
    // While the second machine's branch is down the first one's upkeep goes on: its ore chest, emptied, is filled again.
    cx.lua(l::ROW_NAUVIS_15).await?;
    let fed = cx
        .wait(
            "the healthy machine is kept stocked while the other is cut",
            240.0,
            500,
            async || {
                cx.nudge().await;
                cx.speed(20).await?;
                let v = cx.json(l::ROW_NAUVIS_17).await?;
                Ok((num(&v["n"]) > 0.0).then_some(v))
            },
        )
        .await?;
    check!(
        &cx.id,
        fed["code"] == "OWNER_REMOVED" && fed["slot"] == 2,
        "the fault is the second machine's and the first goes on being fed ({fed})"
    );
    // The owner builds the pipes back with the real build event, with a foreign pipe beside the first one: that one isn't taken
    // back (it would join the other network); with the foreign pipe gone, it is, its removal cleared, and both machines go on.
    let setup = cx.json(l::ROW_NAUVIS_18).await?;
    let pipes = list(&setup["pipes"]);
    let idx = num(&setup["idx"]);
    check!(
        &cx.id,
        idx >= 1.0 && idx as usize <= pipes.len(),
        "a spot for the foreign pipe: {setup}"
    );
    let idx = idx as usize;
    // The owner builds the pipes one at a time from the header outward; the engine's on_built_entity can't be raised by a
    // script, so the test op calls what control.lua's handler calls, for player 0. A neighbour must be the line's own, bound:
    // after the foreign pipe's neighbour is refused, so are the ones built next to it.
    let build = async |i: usize| -> R<()> {
        let p = &pipes[i - 1];
        cx.lua(&tpl(
            l::ROW_NAUVIS_19,
            &[("e2", &d(&p["x"])), ("e3", &d(&p["y"]))],
        ))
        .await?;
        cx.w.game
            .call(
                "test_built",
                json!({"name": "pipe", "position": p, "as": 0}),
            )
            .await?;
        Ok(())
    };
    for i in 1..=pipes.len() {
        build(i).await?;
    }
    let back1 = cx
        .json(&tpl(
            l::ROW_NAUVIS_20,
            &[
                ("e2", &d(&setup["spot"]["x"])),
                ("e3", &d(&setup["spot"]["y"])),
            ],
        ))
        .await?;
    // (The foreign pipe gone: the owner builds the refused ones again, from the first that was.)
    cx.lua(&tpl(l::ROW_NAUVIS_21, &[("e2", &idx)])).await?;
    for i in idx..=pipes.len() {
        build(i).await?;
    }
    let back2 = cx.json(l::ROW_NAUVIS_22).await?;
    let bound = list(&back1["bound"]);
    let back = json!({
        "bound1": bound.get(idx - 1), "code1": back1["code1"], "bound2": back2["all"],
        "code2": back2["code2"], "why2": back2["why2"], "before": back1["bound"],
    });
    println!("  owner builds the pipes back: {back}");
    check!(
        &cx.id,
        back["bound1"] == false
            && bound.iter().take(idx - 1).all(truthy)
            && back["bound2"] == true
            && back["code2"] == "none",
        "restored one bound part at a time and only when safe, through the build event: {back}"
    );
    cx.wait("the cut machine works again", 300.0, 500, async || {
        cx.nudge().await;
        cx.speed(20).await?;
        let v = cx.json(l::ROW_NAUVIS_24).await?;
        Ok((num(&v["made"][1]) > num(&late["made"][1])).then_some(()))
    })
    .await?;
    // Repairs that would join another network: a machine put back with a foreign pipe on one of its connections, the pump with
    // a foreign pipe where its output opens, are refused; with the foreign pipe gone they're allowed.
    let ports = cx.json(l::ROW_NAUVIS_25).await?;
    println!("  repairs against foreign pipes: {ports}");
    check_eq!(
        &cx.id,
        ports,
        json!({"m_ok": false, "m_ok2": true, "p_ok": false, "p_ok2": true}),
        "a machine or pump isn't put back onto another network's pipe"
    );
    cx.lua(l::ROW_NAUVIS_26).await?;
    let before = cx.number(l::ROW_NAUVIS_27).await?;
    cx.tool(json!({"action": "cancel", "id": r["id"]})).await?;
    let after = cx.number(l::ROW_NAUVIS_28).await?;
    check!(
        &cx.id,
        after > before,
        "cancelling a goal moves the revision ({before} to {after})"
    );
    Ok(format!(
        "concrete 1.4/s in two assemblers on one header ({}); a destroyed branch pipe named \"machine 2 of 2\" and put back; the branch mined by the owner named, not put back, the first machine kept stocked and going meanwhile; rebuilt by the owner through the build event only when safe (a foreign pipe beside the first pipe stopped it), the second worked again; a machine or pump isn't put back onto a foreign pipe",
        cut(&d(&g["reason"]), 90)
    ))
}

pub(super) async fn inserter_rate(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::INSERTER_RATE_1).await?;
    let rates = cx.json(l::INSERTER_RATE_2).await?;
    // (Counted from one reading to another: what moved before the first one isn't part of it.)
    let first = cx.json(l::INSERTER_RATE_3).await?;
    let t0 = num(&first["tick"]);
    cx.speed(20).await?;
    let waited: R<()> = async {
        while cx.tick().await? < t0 + 7200.0 {
            cx.nudge().await;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        Ok(())
    }
    .await;
    cx.lua(l::INSERTER_RATE_6).await?;
    waited?;
    let got = cx.json(l::INSERTER_RATE_7).await?;
    let moved_basic = num(&got["basic"]) - num(&first["basic"]);
    let moved_fast = num(&got["fast"]) - num(&first["fast"]);
    let seconds = (num(&got["tick"]) - t0) / 60.0;
    println!(
        "  rates: {rates} moved: {} in {seconds:.1} s",
        json!({"basic": wire::num(moved_basic), "fast": wire::num(moved_fast), "tick": got["tick"]})
    );
    let (rb, rf) = (num(&rates["basic"]), num(&rates["fast"]));
    check!(
        &cx.id,
        (rb - 60.0 / 72.0).abs() < 1e-6 && (rf - 60.0 / 26.0).abs() < 1e-6,
        "whole-tick half turns: {rates}"
    );
    // (The engine isn't slower than the whole-tick model, so sizing with it never counts on more than an inserter moves: it
    // moves a little more -- it drops before the arm has stopped -- about 2% for the basic one and 8% for the fast one in this
    // measure.)
    let (basic, fast) = (moved_basic / seconds, moved_fast / seconds);
    check!(
        &cx.id,
        basic >= rb - 0.01 && basic <= rb * 1.06 && fast >= rf - 0.02 && fast <= rf * 1.12,
        "the game moves what the whole-tick formula says or a little more ({moved_basic} and {moved_fast} items in {seconds:.1} s: {basic:.3} and {fast:.3}/s against {rb:.3} and {rf:.3})"
    );
    Ok(format!(
        "a basic inserter moved {moved_basic} items in {seconds:.0} s ({basic:.3}/s, whole-tick formula {rb:.3}: a round trip of {:.1} ticks against 72), a fast one {moved_fast} ({fast:.2}/s, formula {rf:.2}: {:.1} ticks against 26)",
        seconds * 60.0 / moved_basic,
        seconds * 60.0 / moved_fast
    ))
}

pub(super) async fn row_many(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::ROW_MANY_1).await?;
    let near = cx.json(l::ROW_MANY_2).await?;
    check!(
        &cx.id,
        num(&near["here"]) > 20.0
            && near["far"] == 0
            && num(&near["chunks"]) > 3.0
            && num(&near["all"]) > num(&near["here"]),
        "claims asked near a place come from the chunk index ({near})"
    );
    // A revision change on a surface with thirty goals reserved: the goal that changed is updated in the chunk index, the rest
    // isn't walked; each change and the questions after it (claims, boxes, lanes near a place) are timed, and what they say is
    // checked.
    let maint = cx.lua(l::ROW_MANY_3).await?;
    let maint_key = format!("{} index kept", cx.id);
    let times = timing::best(
        &maint_key,
        &numbers(r"MAINT \d+ Duration: ([\d.]+)ms", &maint),
    );
    let verdict = parse(last_line(&maint))?;
    println!(
        "  index kept in place: {} changes, worst {:.2} ms; {verdict}",
        times.len(),
        max(&times)
    );
    check!(
        &cx.id,
        times.len() == 24 && truthy(&verdict["ok"]) && verdict["rev"] == 24,
        "a revision change updates the index of one goal ({verdict})"
    );
    timing::check(
        &cx.id,
        &maint_key,
        max(&times) <= WORST_MS,
        format!(
            "a revision change updates the index of one goal within the limit (worst {} ms)",
            max(&times)
        ),
    )?;
    // The index of a save from before it (0.2.24's shape, no version, no boxes or by_goal) is dropped and made again, a few
    // goals a call; each call is timed and what the finished index says is what a walk of the goals says.
    let rebuilt = cx.lua(l::ROW_MANY_4).await?;
    let build_key = format!("{} index made again", cx.id);
    let build_times = timing::best(
        &build_key,
        &numbers(r"BUILD Duration: ([\d.]+)ms", &rebuilt),
    );
    let built = parse(last_line(&rebuilt))?;
    println!(
        "  index made again: {} calls, worst {:.2} ms; {built}",
        build_times.len(),
        max(&build_times)
    );
    check!(
        &cx.id,
        truthy(&built["dropped"])
            && truthy(&built["dropped2"])
            && truthy(&built["done"])
            && num(&built["calls"]) > 1.0
            && built["claims"] == built["full"]
            && built["boxes"] == built["scan"]
            && num(&built["calls"]) >= 5.0,
        "an index of an old shape is made again in steps with the same answers ({built})"
    );
    timing::check(
        &cx.id,
        &build_key,
        max(&build_times) <= 1.5,
        format!(
            "no call making the index again takes over 1.5 ms (worst {} ms)",
            max(&build_times)
        ),
    )?;
    // A burst of events during a rebuild: all callers together read at most six goals a tick (the rest of the events only move
    // the surface's epoch), so a robot build burst can't make the ledger in one tick.
    let cap = cx.json(l::ROW_MANY_5).await?;
    println!("  300 events in one tick during a rebuild: {cap}");
    check!(
        &cx.id,
        num(&cap["goals"]) >= 30.0
            && num(&cap["read"]) <= 6.0
            && cap["epoch"] == 300
            && cap["pending"] == true,
        "at most the cap is read in a tick: {cap}"
    );
    // A tower built by a script (or a revive, or a robot: the same handler) moves the revision of its surface.
    let towers = cx.lua(l::ROW_MANY_6).await?;
    if towers.trim() == "none" {
        println!("  (no agricultural tower in this mod set: the handler is not exercised here)");
    } else {
        let tv = parse(last_line(&towers))?;
        println!("  tower built (raise_built): {tv}");
        check!(
            &cx.id,
            !truthy(&tv["made"]) || truthy(&tv["moved"]),
            "a tower raised built moves the surface's revision"
        );
    }
    let r = cx
        .plan(
            HOLDER,
            "row of three among thirty goals",
            80,
            "function() return G.areas_on(s.name) end",
        )
        .await?;
    let row = cx.json(l::ROW_MANY_8).await?;
    check!(
        &cx.id,
        r.end.contains("done") && row["rows"] == 2 && row["cells"] == 3,
        "a row of three planned among thirty goals ({}; {row})",
        r.end
    );
    Ok(format!(
        "a row of three planned with thirty goals reserved: {} calls, worst {:.2} ms",
        r.calls, r.worst
    ))
}

pub(super) async fn row_reload(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::ROW_RELOAD_1).await?;
    let out = cx.json(l::ROW_RELOAD_2).await?;
    println!("  reload / plan change mid-validation: {out}");
    check!(
        &cx.id,
        truthy(&out["a"]) && truthy(&out["b"]) && out["reloaded"] == true && truthy(&out["same"]),
        "the row committed after a reload in the middle of its check is the one without it ({out})"
    );
    // A build-order plan changed (autopilot.plan_changed bumps the revision) while slot 2 was next: the check starts again from
    // slot 1 (one step later it is at 2, not 3: a line of one machine's slot is checked in one call; a graph's slot is several)
    // and the row still commits.
    check!(
        &cx.id,
        truthy(&out["c"]) && out["bumped"] == true && out["restarted_at"] == 2,
        "a plan change mid-validation restarts the check ({out})"
    );
    Ok("a search copied (a new table, no runtime state) as its final check began commits the same row as one that went on; a plan change mid-check restarts it".into())
}
