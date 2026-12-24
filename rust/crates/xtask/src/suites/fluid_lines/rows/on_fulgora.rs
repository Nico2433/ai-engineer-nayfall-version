//! Lines and rows on Fulgora.
use super::*;

pub(in super::super::super) async fn fulgora_repair(cx: &Cx<'_>) -> R<String> {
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
    } else {
        crate::case::skip(
            "fluid-lines/fulgora-repair: a pipe beside another network's",
            "no tile for it here",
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
pub(super) async fn fulgora_setup(cx: &Cx<'_>) -> R<()> {
    let surface = json!(cx.w.surface).to_string();
    cx.w.lua(&tpl(l::FULGORA_SETUP_1, &[("e1", &surface)]))
        .await?;
    Ok(())
}

pub(in super::super::super) async fn fulgora(cx: &Cx<'_>) -> R<String> {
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

pub(in super::super::super) async fn row_fulgora(cx: &Cx<'_>) -> R<String> {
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
