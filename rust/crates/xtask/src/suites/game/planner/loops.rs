//! Containers that go round (filled from a fluid, emptied back into it) in a plan whose fluids are balanced: no step under zero, and a
//! solid is asked of the base only as far as the steps lack it (the rule `plan-all` holds every plan of a mod set to).
use super::{Ctx, has_code};
use crate::suites::util::{list, num};
use crate::{R, check};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const C: &str = "game/planner";
const TOL: f64 = 1e-6;

/// What is wrong with the amounts of `plan`, `rate` a minute of `goal`.
fn off(plan: &Value, goal: &str, rate: f64) -> Vec<String> {
    let (mut made, mut used) = (BTreeMap::new(), BTreeMap::new());
    let mut out = vec![];
    *used.entry(goal.to_string()).or_insert(0.0) += rate;
    for r in list(&plan["recipes"]) {
        let crafts = num(&r["crafts"]);
        if crafts < -TOL {
            out.push(format!("{} is run {crafts} times", r["recipe"]));
        }
        for (side, sum) in [("ins", &mut used), ("outs", &mut made)] {
            for x in list(&r[side]) {
                let name = x["name"].as_str().unwrap_or_default().to_string();
                *sum.entry(name).or_insert(0.0) += num(&x["amount"]) * crafts;
            }
        }
    }
    let asked: BTreeMap<String, f64> = list(&plan["raw"])
        .iter()
        .map(|x| {
            (
                x["item"].as_str().unwrap_or_default().to_string(),
                num(&x["rate"]),
            )
        })
        .collect();
    // (A step and its reverse both run: what one makes only goes into the other.)
    let sides = |r: &Value, side: &str| {
        list(&r[side])
            .iter()
            .map(|x| x["name"].to_string())
            .collect::<BTreeSet<_>>()
    };
    let recipes = list(&plan["recipes"]);
    let running: Vec<&Value> = recipes.iter().filter(|r| num(&r["crafts"]) > TOL).collect();
    for (i, a) in running.iter().enumerate() {
        for b in &running[i + 1..] {
            if sides(a, "ins") == sides(b, "outs") && sides(a, "outs") == sides(b, "ins") {
                out.push(format!(
                    "{} and {} run for nothing",
                    a["recipe"], b["recipe"]
                ));
            }
        }
    }
    let of = |sum: &BTreeMap<String, f64>, k: &str| sum.get(k).copied().unwrap_or(0.0);
    for k in used.keys().chain(asked.keys()) {
        let (u, m, a) = (of(&used, k), of(&made, k), of(&asked, k));
        // (A raw some step also gives beside its own item may be asked for whole: `spare` in plan-all.)
        let lacking = (u - m).max(0.0);
        if a < -TOL || a < lacking - TOL || a > lacking + TOL && !(m > 0.0 && a <= u + TOL) {
            out.push(format!("{k} asked for {a}, used {u}, made {m}"));
        }
    }
    out
}

/// A can filled with juice and emptied back into it, and one consumer of the full can.
fn cannery(consumer: Value) -> Value {
    json!({
        "recipes": [
            {"name": "empty-can", "ingredients": [["full-can", 1]], "products": [["can", 1], ["juice", 100, "fluid"]], "enabled": true},
            {"name": "fill-can", "ingredients": [["can", 1], ["juice", 100, "fluid"]], "products": [["full-can", 1]], "enabled": true},
            consumer,
        ],
        "fluids": ["juice"],
        "machines": {"crafting": {"name": "assembler", "inputs": ["*"], "outputs": ["*"]}},
    })
}

pub(super) async fn loops(c: &Ctx<'_>) -> R<()> {
    for (what, consumer, goal) in [
        (
            "the consumer keeps the can",
            json!({"name": "rack", "ingredients": [["full-can", 5]], "products": [["rack", 1]], "enabled": true}),
            "rack",
        ),
        (
            "the consumer gives the can back",
            json!({"name": "pour", "ingredients": [["full-can", 1]], "products": [["cake", 1], ["can", 1]], "enabled": true}),
            "cake",
        ),
    ] {
        let plan = c.game.test_plan(cannery(consumer), goal, json!({})).await?;
        let wrong = off(&plan, goal, 60.0);
        check!(
            C,
            wrong.is_empty(),
            "{what}: {wrong:?} in {}",
            plan["trace"]
        );
    }
    // Where planning the smaller take down the recipes comes out clean, the ring is left not running: a step takes empty cans, the
    // base is asked for them, and none is filled only to be emptied again.
    let label = json!({"name": "label", "ingredients": [["can", 1]], "products": [["label", 1]], "enabled": true});
    let plan = c.game.test_plan(cannery(label), "label", json!({})).await?;
    let wrong = off(&plan, "label", 60.0);
    check!(
        C,
        wrong.is_empty(),
        "a take planned down: {wrong:?} {}",
        plan["trace"]
    );
    // The goal is the fluid in the can itself, and the empty can comes from emptying a can of something else.
    let two = json!({
        "recipes": [
            {"name": "empty-ade", "ingredients": [["ade-can", 1]], "products": [["can", 1], ["ade", 60, "fluid"]], "enabled": true},
            {"name": "fill-ade", "ingredients": [["can", 1], ["ade", 60, "fluid"]], "products": [["ade-can", 1]], "enabled": true},
            {"name": "empty-can", "ingredients": [["full-can", 1]], "products": [["can", 1], ["juice", 100, "fluid"]], "enabled": true},
            {"name": "fill-can", "ingredients": [["can", 1], ["juice", 100, "fluid"]], "products": [["full-can", 1]], "enabled": true},
        ],
        "fluids": ["ade", "juice"],
        "machines": {"crafting": {"name": "assembler", "inputs": ["*"], "outputs": ["*"]}},
    });
    let plan = c.game.test_plan(two, "juice", json!({})).await?;
    let wrong = off(&plan, "juice", 60.0);
    // (Refused as a loop it wouldn't be sized at all, and `plan-all` would pass it over.)
    check!(
        C,
        wrong.is_empty() && !has_code(&plan, "UNSUPPORTED_LOOP"),
        "the goal's own can goes round: {wrong:?}, {:?} in {}",
        plan["blockers"],
        plan["trace"]
    );
    Ok(())
}
