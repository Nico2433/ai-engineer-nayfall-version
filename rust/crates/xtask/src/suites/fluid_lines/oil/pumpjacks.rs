//! An oil field: pumpjacks, their reach and poles.
use super::*;

/// A fluid-field fixture: a flat grass field, power, recipes, parts for the engineer; `extra` runs before the parts are given.
/// (The TS can also put a well in it; no case asks for one.)
pub(super) fn field_setup(extra: &str) -> String {
    tpl(l::FIELD_SETUP_1, &[("e2", &""), ("extra", &extra)])
}

pub(in super::super::super) async fn field(cx: &Cx<'_>) -> R<String> {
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

pub(in super::super::super) async fn field_reach(cx: &Cx<'_>) -> R<String> {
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

pub(in super::super::super) async fn field_rings(cx: &Cx<'_>) -> R<String> {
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

/// A well far from the grid with big poles unlocked and in the pack: the way there takes them, and they are the line's.
pub(in super::super::super) async fn field_poles(cx: &Cx<'_>) -> R<String> {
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
