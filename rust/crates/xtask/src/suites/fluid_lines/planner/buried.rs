//! Pipes underground and combined layouts.
use super::*;

pub(in super::super::super) async fn underground(cx: &Cx<'_>) -> R<String> {
    let lake = lake(
        "math.floor(o.x) + 40",
        "math.floor(o.y)",
        "\"water\"",
        "\"grass-1\"",
    );
    let setup = tpl(l::UNDERGROUND_1, &[("e2", &lake)]);
    // Without the pipe-to-ground recipe, no jumps: the surface has no route.
    cx.lua(&tpl(l::UNDERGROUND_2, &[("setup", &setup)])).await?;
    let flat = cx.plan(HOLDER, "surface only", 200, "nil").await?;
    check_match!(
        &cx.id,
        flat.end,
        "^END NO_PIPE_ROUTE",
        "no recipe for pipe-to-ground, no route: {}",
        flat.end
    );
    cx.lua(l::UNDERGROUND_4).await?;
    let jumps = cx.plan(HOLDER, "with pipe-to-ground", 300, "nil").await?;
    check_match!(
        &cx.id,
        jumps.end,
        "^END done",
        "a route with a pair: {}",
        jumps.end
    );
    let layout = cx.json(l::UNDERGROUND_6).await?;
    println!("  layout: {}", cut(&layout.to_string(), 400));
    let grounds = list(&layout["grounds"]);
    check!(
        &cx.id,
        !grounds.is_empty() && truthy(&layout["under_belt"]),
        "a pair crosses under the belt column (and the water)"
    );
    check!(
        &cx.id,
        grounds
            .iter()
            .all(|gr| num(&gr["hi"]) - num(&gr["lo"]) <= num(&layout["reach"])),
        "every pair is within the prototype's reach"
    );
    check_eq!(
        &cx.id,
        layout["claimed"],
        json!(false),
        "the surface over the lane (the belt tile) isn't claimed by the layout's boxes"
    );
    // Built by script: mates, water arrives, belt untouched.
    let built = cx.json(l::UNDERGROUND_7).await?;
    println!("  built: {built}");
    check!(
        &cx.id,
        truthy(&built["paired"]),
        "the entrance is paired with its own exit"
    );
    check!(
        &cx.id,
        ![
            "WRONG_MATE",
            "DISCONNECTED",
            "WRONG_PORT",
            "MISSING_PART",
            "FOREIGN_PART"
        ]
        .iter()
        .any(|c| built["code"] == *c),
        "no structural code: {} {}",
        d(&built["code"]),
        d(&built["why"])
    );
    cx.wait(
        "water reaches the machine through the pair",
        60.0,
        400,
        async || Ok((number(&cx.lua(l::UNDERGROUND_8).await?) > 0.0).then_some(())),
    )
    .await?;
    let live = cx.json(l::UNDERGROUND_9).await?;
    check_eq!(
        &cx.id,
        live["state"],
        json!("ok"),
        "the planned port is fed through the pair: {live}"
    );
    // A foreign endpoint in the lane (a water tile there made land): it takes a mate.
    let stolen = cx.json(l::UNDERGROUND_10).await?;
    println!("  stolen mate: {stolen}");
    check!(
        &cx.id,
        truthy(&stolen["placed"]) && stolen["code"] == "WRONG_MATE",
        "a foreign endpoint in the lane is a wrong mate: {stolen}"
    );
    // A destroyed end with the foreign endpoint still there is not put back (LANE_BLOCKED); without it, MISSING_PART.
    let blocked = cx.json(l::UNDERGROUND_11).await?;
    println!("  destroyed end: {blocked}");
    check_eq!(
        &cx.id,
        blocked["with_foreign"],
        json!("LANE_BLOCKED"),
        "not rebuilt while a foreign endpoint stands in the lane: {blocked}"
    );
    check_eq!(
        &cx.id,
        blocked["without"],
        json!("MISSING_PART"),
        "put back once the lane is clear"
    );
    // The owner mines the other end: OWNER_REMOVED, said, never rebuilt.
    let owner = cx.json(l::UNDERGROUND_12).await?;
    println!("  owner removed: {owner}");
    check_eq!(
        &cx.id,
        owner["code"],
        json!("OWNER_REMOVED"),
        "an end the owner mined is OWNER_REMOVED: {owner}"
    );
    // Planning again with foreign endpoints on every row of the bank within reach of the lane: no lane is clear.
    cx.lua(l::UNDERGROUND_13).await?;
    let ruled = cx
        .plan(HOLDER, "endpoints round the lane", 400, "nil")
        .await?;
    check_match!(
        &cx.id,
        ruled.end,
        "^END NO_PIPE_ROUTE",
        "every lane within reach of a foreign endpoint is ruled out: {}",
        ruled.end
    );
    Ok(format!(
        "a pair under a belt column and water ({} pair, lane not claimed), paired mates, water through it; a foreign endpoint: WRONG_MATE, LANE_BLOCKED then MISSING_PART, OWNER_REMOVED; no lane near foreign endpoints (worst planner tick {:.2} ms)",
        grounds.len(),
        max(&[flat.worst, jumps.worst, ruled.worst])
    ))
}

pub(in super::super::super) async fn fulgora_underground(cx: &Cx<'_>) -> R<String> {
    let geom = cx.json(&format!("@FL@{}", channel_fixture())).await?;
    println!("  fixture: {geom}");
    let r = cx
        .start_goal(
            json!({"item": "solid-fuel", "recipe": "solid-fuel-from-heavy-oil", "per_second": 0.2}),
        )
        .await?;
    cx.set_goal(l::FULGORA_UNDERGROUND_1);
    let g = cx
        .until_or(&r["id"], "state at the failure", l::FULGORA_UNDERGROUND_2)
        .await?;
    cx.complete(&g)?;
    let st = cx.json(l::FULGORA_UNDERGROUND_3).await?;
    println!("  line: {}", cut(&st.to_string(), 500));
    check_eq!(
        &cx.id,
        st["state"],
        json!("ok"),
        "the port is fed through the pair"
    );
    check!(
        &cx.id,
        num(&st["grounds"]) >= 1.0 && truthy(&st["pairs_ok"]),
        "the engineer built {} underground pair(s), each paired with its own mate",
        d(&st["grounds"])
    );
    check_eq!(
        &cx.id,
        st["bound"],
        st["parts"],
        "every part (pairs included) is bound to its entity ({} of {})",
        d(&st["bound"]),
        d(&st["parts"])
    );
    let diagnose = async || cx.json(l::FULGORA_UNDERGROUND_4).await;
    // A foreign endpoint in the lane: its tile made land first (oil there).
    cx.lua(l::FULGORA_UNDERGROUND_5).await?;
    let stolen = cx
        .wait("the stolen mate is said", 90.0, 400, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            let v = diagnose().await?;
            Ok((v["code"] == "WRONG_MATE").then_some(v))
        })
        .await?;
    cx.speed(1).await?;
    println!("  stolen mate: {}", cut(&stolen.to_string(), 300));
    cx.lua(l::FULGORA_UNDERGROUND_8).await?;
    cx.wait("the line is whole again", 90.0, 400, async || {
        cx.nudge().await;
        cx.speed(20).await?;
        Ok((diagnose().await?["code"] != "WRONG_MATE").then_some(()))
    })
    .await?;
    // A destroyed end: put back (its lane is clear), paired again.
    let before = cx.number(l::FULGORA_UNDERGROUND_10).await?;
    cx.lua(l::FULGORA_UNDERGROUND_11).await?;
    cx.wait("the destroyed end is put back", 240.0, 600, async || {
        cx.nudge().await;
        cx.speed(20).await?;
        let n = cx.number(l::FULGORA_UNDERGROUND_13).await?;
        let v = diagnose().await?;
        Ok((n == before && v["code"] != "MISSING_PART" && v["code"] != "WRONG_MATE").then_some(()))
    })
    .await?;
    cx.speed(1).await?;
    // An end the owner mined: OWNER_REMOVED, not put back.
    cx.lua(l::FULGORA_UNDERGROUND_15).await?;
    let removed = cx
        .wait("OWNER_REMOVED is said", 90.0, 400, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            let v = diagnose().await?;
            Ok((v["code"] == "OWNER_REMOVED").then_some(v))
        })
        .await?;
    cx.speed(20).await?;
    let _ = cx
        .wait("30 more game seconds", 60.0, 1000, async || {
            Ok((cx.tick().await? > 0.0).then_some(()))
        })
        .await;
    tokio::time::sleep(Duration::from_millis(4000)).await;
    cx.speed(1).await?;
    let gone = cx.number(l::FULGORA_UNDERGROUND_20).await?;
    check_eq!(&cx.id, gone, 0.0, "the end the owner mined is not put back");
    Ok(format!(
        "solid fuel across a heavy-oil channel and a belt: {} pair(s) built and paired, port ok; a foreign endpoint: WRONG_MATE then whole; a destroyed end put back; an owner-mined one {}, left",
        d(&st["grounds"]),
        d(&removed["code"])
    ))
}
