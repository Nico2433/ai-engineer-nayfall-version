//! Rows of machines on Nauvis.
use super::*;

pub(in super::super::super) async fn row_nauvis(cx: &Cx<'_>) -> R<String> {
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

pub(in super::super::super) async fn inserter_rate(cx: &Cx<'_>) -> R<String> {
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

pub(in super::super::super) async fn row_many(cx: &Cx<'_>) -> R<String> {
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
    // (`STICK` ms: about what one of these calls takes on a quiet host.)
    const STICK: f64 = 1.3;
    let code = tpl(l::ROW_MANY_3, &[("YARD", &timing::yard(STICK))]);
    let maint = cx.lua(&code).await?;
    let maint_key = format!("{} index kept", cx.id);
    let samples = timing::repeats(&timing::sections(&maint, "MAINT "));
    let times = timing::paced(&maint_key, STICK, &samples);
    let verdict = parse(last_line(&maint))?;
    println!(
        "  index kept in place: {} changes, worst {:.2} ms; {verdict}",
        times.len(),
        max(&times)
    );
    check!(
        &cx.id,
        times.len() == 24 && truthy(&verdict["ok"]) && verdict["rev"] == 5 * 24,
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
    let code = tpl(l::ROW_MANY_4, &[("YARD", &timing::yard(STICK))]);
    let rebuilt = cx.lua(&code).await?;
    let build_key = format!("{} index made again", cx.id);
    let samples = timing::repeats(&timing::sections(&rebuilt, "BUILD "));
    let build_times = timing::paced(&build_key, STICK, &samples);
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

pub(in super::super::super) async fn row_reload(cx: &Cx<'_>) -> R<String> {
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
