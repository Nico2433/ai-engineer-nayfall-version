//! Plans and lines across a save and load.
use super::*;

/// What the game loaded from the kept save is compared with.
pub(in super::super::super) enum Reload {
    SaveLoad { reference: Value },
    Desync { straight: Value },
    Offsets { straight: Value, mid: String },
}

pub(in super::super::super) async fn saveload(cx: &Cx<'_>) -> R<Done> {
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

pub(in super::super::super) async fn desync(cx: &Cx<'_>) -> R<Done> {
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

pub(in super::super::super) async fn offsets_desync(cx: &Cx<'_>) -> R<Done> {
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
    // (Paused before the goal is there: autopilot planning it between would go on doing so in the loaded game, where the
    // clock set here to starve it is gone.)
    cx.lua(l::OFFSETS_DESYNC_3).await?;
    cx.start_goal(json!({"item": "plastic-bar", "per_second": 0.2}))
        .await?;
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

pub(super) fn offsets_trace() -> String {
    tpl(
        l::OFFSETS_DESYNC_8,
        &[
            ("PROG", &l::OFFSETS_DESYNC_5),
            ("TRACE", &l::OFFSETS_DESYNC_7),
        ],
    )
}

/// The second half of a save/load case, on the server loaded from the save (no Lua error check, as the TS `lua2`).
pub(in super::super::super) async fn reloaded(
    server: &Server,
    id: &str,
    then: Reload,
) -> R<String> {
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

pub(in super::super::super) async fn legacy(cx: &Cx<'_>) -> R<String> {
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
