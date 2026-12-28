//! Items beside the fluid, repairs, Fulgora end to end, rows of machines and the layout index.
use super::*;
use crate::check_match;
use crate::timing;

mod on_fulgora;
mod on_nauvis;
pub(super) use on_fulgora::{fulgora, fulgora_repair, row_fulgora};
pub(super) use on_nauvis::{inserter_rate, row_many, row_nauvis, row_reload};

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
    // An input chest and the machine upgraded by the owner (fast replaces): the line's own, still filled and still running.
    cx.lua(l::CONCRETE_UPGRADE).await?;
    let mut last = Value::Null;
    let upgraded = cx
        .wait("the upgraded line runs on", 240.0, 500, async || {
            cx.nudge().await;
            cx.speed(20).await?;
            last = cx.json(l::CONCRETE_UPGRADED).await?;
            let runs = num(&last["held"]) > 0.0 && num(&last["made"]) > 0.0;
            Ok((runs && last["code"].is_null()).then(|| last.clone()))
        })
        .await
        .map_err(|e| format!("{e}: {last}"))?;
    println!("  upgraded: {upgraded}");
    check!(
        &cx.id,
        upgraded["chest"] == "iron-chest" && upgraded["machine"] == "assembling-machine-3",
        "both upgrades are the line's own: {upgraded}"
    );
    // A pipe beside the upgraded machine destroyed: put back, the new machine being no one else's.
    let from = cx.number(l::CONCRETE_PIPE).await?;
    check!(
        &cx.id,
        from < 2.5,
        "the pipe is beside the machine ({from})"
    );
    cx.wait(
        "the pipe beside the upgraded machine put back",
        240.0,
        500,
        async || {
            cx.nudge().await;
            cx.speed(20).await?;
            Ok((cx.number(l::CONCRETE_PIPED).await? > 0.0).then_some(()))
        },
    )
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
    super::read::cases(cx).await?;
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
        r"input chest for stone-brick at \([\d.-]+,[\d.-]+\)",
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
    crate::suites::util::without_kits(cx.w.server, &cx.id).await?;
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
