//! The stepper, ports, pairs, save/load determinism and the whole-tick cases.
use super::*;
use crate::check_match;
use crate::suites::ports;
use crate::timing;

/// What the game loaded from the kept save is compared with.
pub(super) enum Reload {
    SaveLoad { reference: Value },
    Desync { straight: Value },
    Offsets { straight: Value, mid: String },
}

pub(super) async fn planner(cx: &Cx<'_>) -> R<String> {
    // (First without the force being able to make pipe-to-ground: surface pipes only, no pair in the layout.)
    cx.lua(l::PLANNER_1).await?;
    let open = cx.plan(HOLDER, "open pond", 60, "nil").await?;
    cx.lua(l::PLANNER_3).await?;
    check_match!(&cx.id, open.end, "^END done", "a layout by the open pond");
    let info = cx.json(l::PLANNER_4).await?;
    println!("  open pond layout: {info}");
    check_eq!(
        &cx.id,
        info["grounds"],
        json!(0),
        "no pair without the recipe"
    );
    check_eq!(
        &cx.id,
        info["box"],
        json!(1),
        "water goes to box 1 of sulfur's recipe (its first ingredient, the first free input)"
    );
    check!(
        &cx.id,
        num(&info["boxes"]) >= 5.0 && truthy(&info["search"]),
        "a box per part, the search state gone once the block is kept"
    );
    // Dense: a wall on every fifth tile both ways over the land round the pond.
    let walls = |cond: &str| {
        tpl(
            l::WALLS_1,
            &[
                ("x0", &20),
                ("y0", &-30),
                ("x1", &70),
                ("y1", &30),
                ("cond", &cond),
            ],
        )
    };
    cx.lua(&tpl(
        l::PLANNER_5,
        &[("e2", &walls("(x % 5 == 0 and y % 5 == 0)"))],
    ))
    .await?;
    let dense = cx.plan(HOLDER, "dense lattice", 60, "nil").await?;
    check_match!(&cx.id, dense.end, "^END done", "a layout among the lattice");
    // Solid walls over every free tile round the pond: the shore it uses is another lake's, far off.
    cx.lua(&tpl(l::PLANNER_7, &[("e2", &walls("true"))]))
        .await?;
    let solid = cx.plan(HOLDER, "walled solid", 400, "nil").await?;
    check_match!(
        &cx.id,
        solid.end,
        r"^END (done|NO_)",
        "ended: {}",
        solid.end
    );
    // Impossible: everything within 400 tiles is reserved by someone else: every ring is read, and it says why.
    cx.lua(l::PLANNER_9).await?;
    let none = cx
        .plan(
            HOLDER,
            "everything reserved",
            600,
            "function() return {{left_top = {x = o.x - 400, y = o.y - 400}, right_bottom = {x = o.x + 400, y = o.y + 400}}} end",
        )
        .await?;
    check_match!(
        &cx.id,
        none.end,
        "^END NO_FLUID_SITE",
        "blocked, said with a code: {}",
        none.end
    );
    Ok(format!(
        "open pond, dense lattice, walled solid and an all-reserved map planned a tick at a time (worst {:.2} ms over {} calls)",
        max(&[open.worst, dense.worst, solid.worst, none.worst]),
        open.calls + dense.calls + solid.calls + none.calls
    ))
}

pub(super) async fn wrongbox(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::WRONGBOX_1).await?;
    cx.plan(HOLDER, "layout", 60, "nil").await?;
    // The machine, pump, chest and inserter by script, and pipes from the pump to the port of box 2 (box 1's port tile empty).
    let no_pipes = l::BUILD_LINE_1
        .strip_suffix(
            r#"for _, p in ipairs(F.pipes) do s.create_entity{name = "pipe", position = p, force = f} end "#,
        )
        .ok_or("BUILD_LINE doesn't end with its pipes")?;
    let built = cx.json(&tpl(l::WRONGBOX_3, &[("e2", &no_pipes)])).await?;
    check!(&cx.id, !truthy(&built["error"]), "{}", d(&built["error"]));
    let diag = async || cx.json(l::WRONGBOX_4).await;
    let empty = diag().await?;
    println!("  wrong port, empty: {empty}");
    check_eq!(
        &cx.id,
        empty["code"],
        json!("WRONG_PORT"),
        "a pipe to the wrong box fails: {empty}"
    );
    check_eq!(&cx.id, empty["state"], json!("wrong"), "the port's state");
    cx.wait("the pipes fill with water", 60.0, 400, async || {
        Ok((number(&cx.lua(l::WRONGBOX_5).await?) > 0.0).then_some(()))
    })
    .await?;
    let filled = diag().await?;
    println!("  wrong port, filled: {filled}");
    check_eq!(
        &cx.id,
        filled["code"],
        json!("WRONG_PORT"),
        "still the wrong port once the pipes hold water"
    );
    check_eq!(
        &cx.id,
        filled["water1"],
        json!(0),
        "the machine's box 1 is still empty"
    );
    check!(
        &cx.id,
        num(&filled["seg_pump"]) >= 0.0
            && filled["seg_pump"] != filled["seg1"]
            && filled["seg_pump"] == filled["seg2"],
        "by segment ids: box 1 apart from the pump's, box 2 in it ({filled})"
    );
    // The right pipes: the planned route to box 1's port.
    let fixed = cx.last(l::WRONGBOX_6).await?;
    check!(&cx.id, number(&fixed) > 0.0, "the right route: {fixed}");
    let right = diag().await?;
    println!("  right port: {right}");
    check_eq!(
        &cx.id,
        right["state"],
        json!("ok"),
        "the planned port is fed: {right}"
    );
    check!(
        &cx.id,
        right["code"] != "WRONG_PORT" && right["code"] != "DISCONNECTED",
        "no port code: {}",
        d(&right["code"])
    );
    Ok(
        "a pipe to box 2 of the chemical plant: WRONG_PORT empty and filled; the pipe to box 1: ok"
            .into(),
    )
}

pub(super) async fn saveload(cx: &Cx<'_>) -> R<Done> {
    cx.lua(l::SAVELOAD_1).await?;
    let reference = cx.json(l::SAVELOAD_2).await?;
    let mid = cx.lua(l::SAVELOAD_3).await?;
    println!("  after 8 steps, stage: {}", last_line(&mid));
    check!(
        &cx.id,
        matches("^(shore|pumps|sites)$", last_line(&mid)),
        "still planning: {mid}"
    );
    let q = cx.last(l::SAVELOAD_4).await?;
    println!("  queue before the save: {q}");
    check_match!(&cx.id, q, "^2 0:c1,0:a1$", "the one that waited is next");
    let dir = TempDir::new("aie-fluids")?;
    cx.w.server.keep_save(&dir.save()).await?;
    Ok(Done::Reload {
        dir,
        port: ports::PLANNER,
        then: Reload::SaveLoad { reference },
    })
}

pub(super) async fn desync(cx: &Cx<'_>) -> R<Done> {
    let lake = lake(
        "math.floor(o.x) + 40",
        "math.floor(o.y)",
        "\"water\"",
        "\"grass-1\"",
    );
    cx.lua(&tpl(l::DESYNC_1, &[("e2", &lake)])).await?;
    let mid = cx.last(l::DESYNC_3).await?;
    println!("  paused mid-route at {mid}");
    check_match!(&cx.id, mid, "^sites,2,", "a phase-2 route is under way");
    let dir = TempDir::new("aie-fluids")?;
    cx.w.server.keep_save(&dir.save()).await?;
    let straight = cx
        .json(&tpl(l::DESYNC_4, &[("TRACE", &l::DESYNC_2)]))
        .await?;
    Ok(Done::Reload {
        dir,
        port: ports::PLANNER_2,
        then: Reload::Desync { straight },
    })
}

pub(super) async fn offsets_desync(cx: &Cx<'_>) -> R<Done> {
    let tot = cx.json(l::OFFSETS_DESYNC_1).await?;
    for x in list(&tot) {
        check_eq!(
            &cx.id,
            x["t"],
            x["n"],
            "the calls a list of spots takes from nothing: {x}"
        );
    }
    println!(
        "  calls a list takes: {}",
        list(&tot)
            .iter()
            .map(|x| format!("{}|{}={}", d(&x["m"]), d(&x["d"]), d(&x["n"])))
            .collect::<Vec<_>>()
            .join(" ")
    );
    cx.lua(l::OFFSETS_DESYNC_2).await?;
    cx.start_goal(json!({"item": "plastic-bar", "per_second": 0.2}))
        .await?;
    cx.lua(l::OFFSETS_DESYNC_3).await?;
    cx.set_goal(l::OFFSETS_DESYNC_4);
    let mid = cx
        .last(&tpl(l::OFFSETS_DESYNC_6, &[("PROG", &l::OFFSETS_DESYNC_5)]))
        .await?;
    println!("  paused mid-list: {mid}");
    check!(
        &cx.id,
        mid != "none",
        "a list of machine spots was being made"
    );
    let dir = TempDir::new("aie-offsets")?;
    cx.w.server.keep_save(&dir.save()).await?;
    let straight = cx.json(&offsets_trace()).await?;
    Ok(Done::Reload {
        dir,
        port: ports::PLANNER_3,
        then: Reload::Offsets { straight, mid },
    })
}

fn offsets_trace() -> String {
    tpl(
        l::OFFSETS_DESYNC_8,
        &[
            ("PROG", &l::OFFSETS_DESYNC_5),
            ("TRACE", &l::OFFSETS_DESYNC_7),
        ],
    )
}

/// The second half of a save/load case, on the server loaded from the save (no Lua error check, as the TS `lua2`).
pub(super) async fn reloaded(server: &Server, id: &str, then: Reload) -> R<String> {
    let lua = async |code: &str| -> R<String> { Ok(server.lua(code).await?.trim().to_string()) };
    lua("rcon.print(1)").await?;
    match then {
        Reload::SaveLoad { reference } => {
            let after = lua(l::SAVELOAD_6).await?;
            println!("  queue after the load: {after}");
            check_eq!(id, after, "2 0:c1,0:a1", "the queue survived");
            let done = parse(last_line(&lua(&fill(l::SAVELOAD_7, "")).await?))?;
            check!(id, !truthy(&done["none"]), "planned after the load");
            let layout = |v: &Value| json!([v["pump"], v["machine"], v["dir"], v["pipes"]]);
            check_eq!(
                id,
                layout(&done),
                layout(&reference),
                "the same layout as a straight run"
            );
            Ok(format!(
                "planning went on after a save and load to the same layout as a straight run ({} steps), the turn queue survived",
                d(&reference["n"])
            ))
        }
        Reload::Desync { straight } => {
            let code = fill(&tpl(l::DESYNC_4, &[("TRACE", &l::DESYNC_2)]), "");
            let loaded = parse(last_line(&lua(&code).await?))?;
            let steps = list(&straight);
            println!(
                "  {} steps; first {}, last {}",
                steps.len(),
                wire::display(steps.first()),
                wire::display(steps.last())
            );
            check!(id, steps.len() >= 20, "enough steps to compare");
            check_eq!(
                id,
                loaded,
                straight,
                "the same state after every step, from the save and from the running game"
            );
            Ok(format!(
                "{} steps after a save mid-route: stage, cursors, counters, work and memo sizes the same on the running game and the loaded one",
                steps.len()
            ))
        }
        Reload::Offsets { straight, mid } => {
            let code = fill(&offsets_trace(), &fill(l::OFFSETS_DESYNC_4, ""));
            let loaded = parse(last_line(&lua(&code).await?))?;
            let steps = list(&straight);
            println!(
                "  {} steps; first {}; last {}",
                steps.len(),
                wire::display(steps.first()),
                wire::display(steps.last())
            );
            check!(id, steps.len() >= 30, "enough steps to compare");
            check_eq!(
                id,
                loaded,
                straight,
                "the same calls after a load in the middle of the list as on the running game"
            );
            Ok(format!(
                "{} calls after a save in the middle of a list of spots ({mid}): the same state on the running game and the loaded one",
                steps.len()
            ))
        }
    }
}

pub(super) async fn legacy(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::LEGACY_1).await?;
    cx.plan(HOLDER, "layout", 60, "nil").await?;
    let out = cx.json(l::LEGACY_3).await?;
    println!("  legacy block: {out}");
    check_eq!(&cx.id, out["state"], json!("ok"), "the live port is fine");
    check!(
        &cx.id,
        out["code"] != "FOREIGN_PART" && out["code"] != "MISSING_PART",
        "nothing foreign or missing: {} {}",
        d(&out["code"]),
        d(&out["why"])
    );
    check_eq!(&cx.id, out["area"], json!(1), "the one box still reserved");
    Ok("a legacy block (no units, boxes or sweep) is read as before".into())
}

pub(super) async fn reach(cx: &Cx<'_>) -> R<String> {
    let real = cx.json(l::REACH_1).await?;
    println!("  real pairs: {real}");
    check_eq!(
        &cx.id,
        real["reach"],
        json!(10),
        "the vanilla pipe-to-ground reaches 10 tiles"
    );
    check_eq!(
        &cx.id,
        list(&real["pairs"])
            .iter()
            .map(|p| p["paired"].clone())
            .collect::<Vec<_>>(),
        vec![json!(true), json!(false)],
        "paired at its reach, not one tile further"
    );
    let units = cx.json(l::REACH_2).await?;
    println!("  router, rivers: {units}");
    for r in list(&units) {
        let river = num(&r["river"]);
        if river <= 9.0 {
            check!(
                &cx.id,
                truthy(&r["found"])
                    && r["jumps"] == 1
                    && num(&r["span"]) <= 10.0
                    && num(&r["span"]) == river + 1.0,
                "a river of {river} is crossed by one pair {} apart ({r})",
                river + 1.0
            );
        } else {
            check!(
                &cx.id,
                !truthy(&r["found"]),
                "a river of {river} is one tile too far ({r})"
            );
        }
    }
    Ok("pairs connect up to 10 tiles apart and not 11; the router crosses a river of 9 tiles and not of 10".into())
}

pub(super) async fn underground(cx: &Cx<'_>) -> R<String> {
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

pub(super) async fn fulgora_underground(cx: &Cx<'_>) -> R<String> {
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

pub(super) async fn gc_mode(cx: &Cx<'_>) -> R<String> {
    let r = cx.json(l::GC_MODE_1).await?;
    println!("  collector: {r}");
    check!(
        &cx.id,
        r["ok"] == true && r["result"] == 0,
        "collectgarbage(\"generational\") was taken by the mod's runtime: {r}"
    );
    Ok(format!(
        "the mod's runtime took the generational mode ({r})"
    ))
}

pub(super) async fn slices(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::SLICES_1).await?;
    cx.plan(HOLDER, "layout", 60, "nil").await?;
    let r = cx.json(l::SLICES_3).await?;
    println!("  slices: {r}");
    check!(
        &cx.id,
        num(&r["parts"]) > 16.0 && num(&r["cursor_after_slice"]) > 1.0,
        "the sweep spans slices ({} parts, cursor {})",
        d(&r["parts"]),
        d(&r["cursor_after_slice"])
    );
    check!(
        &cx.id,
        !d(&r["after"]).starts_with("ERROR"),
        "no crash when the pump is gone at the sweep's end: {}",
        d(&r["after"])
    );
    check_eq!(&cx.id, r["after"], r["first"], "the last verdict stands");
    let later = list(&r["later"]);
    check!(
        &cx.id,
        !later.contains(&json!("ERROR")) && later.contains(&json!("MISSING_PART")),
        "the next sweep says what is missing: {}",
        r["later"]
    );
    // The sweeps build completion and a rebuild ask for are budgeted too: with the tick's budget gone `built` waits (nil), and
    // with a little each tick it answers once a sweep of its own is through.
    let waits = cx.json(l::SLICES_4).await?;
    println!("  budgeted build check: {waits}");
    check!(
        &cx.id,
        truthy(&waits["starved"]) && truthy(&waits["pending"]),
        "with no budget left a build check waits"
    );
    check!(
        &cx.id,
        num(&waits["ticks"]) > 1.0 && waits["answer"] == "false",
        "a fresh sweep takes some ticks and finds the pump missing ({waits})"
    );
    Ok("a pump mined after its slice: no crash, the last verdict kept, the next sweep says MISSING_PART; build checks wait for a budgeted sweep".into())
}

pub(super) async fn boxes(cx: &Cx<'_>) -> R<String> {
    let unit = cx.json(l::BOXES_2).await?;
    println!("  interleaved boxes: {unit}");
    check_eq!(
        &cx.id,
        unit,
        json!({"a": 4, "b": 2, "x": 3, "y": 1}),
        "ordinals count input and output boxes apart; the rest take what is free"
    );
    let live = cx.json(l::BOXES_3).await?;
    println!("  live machines: {live}");
    check!(
        &cx.id,
        num(&live["checked"]) >= 8.0 && num(&live["explicit"]) > 0.0,
        "real recipes with explicit boxes were checked (live filters) ({}, {} explicit)",
        d(&live["checked"]),
        d(&live["explicit"])
    );
    check!(
        &cx.id,
        entries(&live["bad"]).is_empty(),
        "every fluid of every recipe is where the live order puts it (get_fluid_filter): {}",
        live["bad"]
    );
    cx.lua(l::BOXES_4).await?;
    cx.plan(HOLDER, "layout", 60, "nil").await?;
    let mirrored = cx.json(l::BOXES_6).await?;
    println!("  mirrored machine: {mirrored}");
    check_eq!(&cx.id, mirrored["before"], json!("ok"), "before mirroring");
    check!(
        &cx.id,
        truthy(&mirrored["mirrored"]) && mirrored["after"] != "ok",
        "a mirrored machine has no planned port feeding: {mirrored}"
    );
    Ok(format!(
        "ordinals by kind (interleaved fixture), {} fluids of real refinery and plant recipes land in their bound boxes, a mirrored plant is not \"ok\" ({})",
        d(&live["checked"]),
        d(&mirrored["after"])
    ))
}

pub(super) async fn neighbours(cx: &Cx<'_>) -> R<String> {
    let cats = cx.json(l::NEIGHBOURS_1).await?;
    check_eq!(
        &cx.id,
        cats,
        json!({"yes": true, "no": false, "none": false}),
        "categories pair when they share any"
    );
    let lake = lake(
        "math.floor(o.x) + 40",
        "math.floor(o.y)",
        "\"water\"",
        "\"grass-1\"",
    );
    cx.lua(&tpl(l::NEIGHBOURS_2, &[("e2", &lake)])).await?;
    let keys = cx.json(l::NEIGHBOURS_3).await?;
    println!("  endpoint list keys: {}", cut(&keys.to_string(), 200));
    let key = re(r"^[hv]-?\d+:-?\d+,-?\d+,-?\d+,-?\d+$");
    check!(
        &cx.id,
        !list(&keys["keys"]).is_empty() && list(&keys["keys"]).iter().all(|k| key.is_match(&d(k))),
        "an endpoint list is kept per line and window"
    );
    // Two owners on one pond: the second keeps its fluid tiles apart from the first's reserved ones.
    cx.lua(l::NEIGHBOURS_4).await?;
    let two = cx.json(l::NEIGHBOURS_5).await?;
    println!("  two owners: {two}");
    check!(
        &cx.id,
        truthy(&two["a"]) && truthy(&two["b"]) && two["close"] == 0,
        "the second layout keeps off the first's fluid tiles and from beside them ({two})"
    );
    // What stands on the map when the search publishes: the first line built after the second search's pump frame was made.
    cx.lua(l::NEIGHBOURS_6).await?;
    cx.plan(HOLDER, "first line", 60, "nil").await?;
    let live = cx.json(l::NEIGHBOURS_8).await?;
    println!("  published over live entities: {live}");
    check!(
        &cx.id,
        truthy(&live["planned"]) && live["near"] == 0,
        "a layout made after the first was built stands apart from it: {live}"
    );
    Ok("categories pair by sharing one, endpoint lists per line and window, a second owner's layout apart from the first's reserved tiles and from live entities".into())
}

pub(super) async fn combined(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::COMBINED_2).await?;
    // Two built lines, owners 0 and 8 (paused goals in the books: their areas and claims count, nobody works on them).
    let avoid = "function() return G.areas_on(s.name) end";
    for (n, owner) in [("l1", 0), ("l2", 8)] {
        cx.lua(&tpl(l::COMBINED_3, &[("n", &n)])).await?;
        cx.plan(HOLDER, &format!("line {n}"), 80, avoid).await?;
        cx.lua(&tpl(l::COMBINED_5, &[("owner", &owner)])).await?;
    }
    // An outpost to plan: a patch of iron far enough off, the engineer's kit for it.
    cx.lua(l::COMBINED_6).await?;
    let at: Vec<f64> = cx
        .last(l::COMBINED_7)
        .await?
        .split(' ')
        .map(number)
        .collect();
    check!(&cx.id, at.len() == 2, "where the patch is: {at:?}");
    let mp = cx
        .w
        .game
        .tool(
            "mine_patch",
            json!({"resource": "iron-ore", "drills": 2, "x": wire::num(at[0]), "y": wire::num(at[1])}),
        )
        .await?;
    check!(&cx.id, mp.ok, "mine_patch: {}", shown(&mp));
    let outpost = d(&mp.result["id"]);
    // Everything paused: the engineer does nothing between our calls.
    cx.lua(l::COMBINED_8).await?;
    let mut times = vec![];
    let mut parts: Vec<(f64, String)> = vec![];
    let mut state = String::new();
    let tick = re(
        r"tick (\d+): .*?Duration: ([\d.]+)ms.*?fluid .*?Duration: ([\d.]+)ms.*?outpost .*?Duration: ([\d.]+)ms.*?diag .*?Duration: ([\d.]+)ms",
    );
    let said = re("all planned|waiting");
    for _ in 0..80 {
        if state.contains("all planned") {
            break;
        }
        let out = cx
            .lua(&tpl(l::COMBINED_9, &[("outpost", &outpost)]))
            .await?;
        for m in tick.captures_iter(&out) {
            times.push(number(&m[2]));
            parts.push((
                number(&m[2]),
                format!(
                    "#{} {} ms (fluid {}, outpost {}, diag {})",
                    &m[1], &m[2], &m[3], &m[4], &m[5]
                ),
            ));
        }
        state = out
            .split('\n')
            .filter(|line| said.is_match(line))
            .last()
            .unwrap_or("")
            .to_string();
    }
    cx.lua(l::COMBINED_10).await?;
    parts.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!(
        "  slowest ticks: {}",
        parts
            .iter()
            .take(4)
            .map(|x| x.1.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    );
    let key = format!("{} whole tick", cx.id);
    let ordered = sorted(&timing::best(&key, &times));
    check!(
        &cx.id,
        ordered.len() >= 2,
        "the ticks were timed ({})",
        ordered.len()
    );
    let (worst, second) = (ordered[ordered.len() - 1], ordered[ordered.len() - 2]);
    let p95 = ordered[(ordered.len() as f64 * 0.95).floor() as usize];
    let res = cx
        .json(&tpl(l::COMBINED_11, &[("outpost", &outpost)]))
        .await?;
    println!(
        "  {} ticks; worst {worst:.2} ms, second {second:.2}, p95 {p95:.2}; {res}",
        times.len()
    );
    check!(
        &cx.id,
        times.len() >= 100,
        "the ticks were timed ({})",
        times.len()
    );
    check!(
        &cx.id,
        num(&res["planned"]) >= 2.0 && num(&res["sweeps"]) > 0.0,
        "the lines were planned and the others diagnosed: {res}"
    );
    timing::check(
        &cx.id,
        &key,
        second <= WORST_MS && worst <= 2.0 * WORST_MS,
        format!(
            "the whole tick: worst {worst:.2} and second {second:.2} ms (limits {} and {WORST_MS})",
            2.0 * WORST_MS
        ),
    )?;
    Ok(format!(
        "{} ticks of three planning lines, two diagnosed lines and an outpost together: worst {worst:.2} ms, second {second:.2}, p95 {p95:.2} (outpost {}, {} lines planned)",
        times.len(),
        d(&res["outpost"]),
        d(&res["planned"])
    ))
}
