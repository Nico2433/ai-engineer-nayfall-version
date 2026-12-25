//! Containers that go round (filled from a fluid, emptied back into it) in a plan whose fluids are balanced: no step under zero, and a
//! solid is asked of the base only as far as the steps lack it (the rule `plan-all` holds every plan of a mod set to).
//! And a ring that gives none of what is asked isn't the answer where another recipe makes it.
use super::{Ctx, has_code};
use crate::suites::util::{list, num};
use crate::{R, check, check_eq};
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

fn has_step(plan: &Value, recipe: &str) -> bool {
    list(&plan["recipes"]).iter().any(|r| r["recipe"] == recipe)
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
        // (The emptying only fed the filling, and the filling only the emptying: both are out of the plan.)
        check!(
            C,
            wrong.is_empty() && !has_step(&plan, "empty-can") && !has_step(&plan, "fill-can"),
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
        wrong.is_empty() && !has_step(&plan, "empty-can") && !has_step(&plan, "fill-can"),
        "a take planned down: {wrong:?} {}",
        plan["trace"]
    );
    // A ring that goes round less often than one of its steps runs keeps the rest of that step: the soak takes juice beside a full
    // can, so more is emptied than filled.
    let soak = json!({"name": "soak", "ingredients": [["full-can", 1], ["juice", 100, "fluid"]], "products": [["soaked", 1]], "enabled": true});
    let plan = c.game.test_plan(cannery(soak), "soaked", json!({})).await?;
    let wrong = off(&plan, "soaked", 60.0);
    let emptied = list(&plan["recipes"])
        .iter()
        .find(|r| r["recipe"] == "empty-can")
        .map_or(0.0, |r| num(&r["crafts"]));
    check!(
        C,
        wrong.is_empty()
            && !has_step(&plan, "fill-can")
            && (emptied - 60.0).abs() < TOL
            && list(&plan["trace"]).contains(&json!("juice: 100 units/s made, 100 used")),
        "the part of a ring that gives: {wrong:?}, emptied {emptied} in {}",
        plan["trace"]
    );
    // Small amounts make no ring of one that gives: four knots tied round a thousandth at a time, the last giving a gem too.
    let knot = |name: &str, from: &str, to: &str| json!({"name": name, "ingredients": [[from, 0.001]], "products": [[to, 0.001]], "enabled": true});
    let gem = json!({"name": "tie-d", "ingredients": [["knot-c", 0.001]], "products": [["knot-d", 0.001], ["zgem", 0.001]], "enabled": true});
    let knots = json!({"recipes": [
        knot("tie-a", "knot-d", "knot-a"), knot("tie-b", "knot-a", "knot-b"), knot("tie-c", "knot-b", "knot-c"), gem,
    ]});
    let plan = c.game.test_plan(knots, "zgem", json!({})).await?;
    let wrong = off(&plan, "zgem", 60.0);
    check!(
        C,
        wrong.is_empty() && has_step(&plan, "tie-d"),
        "a ring of small amounts that gives: {wrong:?} {}",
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
    // The empty can asked for itself: emptying the full one gives back only what filling it took.
    let mut ring = cannery(
        json!({"name": "rack", "ingredients": [["full-can", 5]], "products": [["rack", 1]], "enabled": true}),
    );
    let plan = c.game.test_plan(ring.clone(), "can", json!({})).await?;
    check!(
        C,
        has_code(&plan, "NO_OUTLET") && plan["short"].is_null() && has_step(&plan, "empty-can"),
        "a ring alone gives none, not a part of what is asked: {}",
        plan["trace"]
    );
    // With a recipe that does make one, that is the answer, though more stands in its way than in the ring's.
    let recipes = ring["recipes"].as_array_mut().ok_or("no recipes")?;
    recipes.push(json!({"name": "press-can", "ingredients": [["tin", 1], ["seal", 1], ["lid", 1], ["rim", 1]], "products": [["can", 1]], "enabled": false}));
    // Not a ring of solids either, which only needing itself tells apart...
    recipes.push(json!({"name": "unpack-can", "ingredients": [["can-pack", 1]], "products": [["can", 1], ["nail", 1]], "enabled": true}));
    recipes.push(json!({"name": "pack-can", "ingredients": [["can", 1], ["nail", 1]], "products": [["can-pack", 1]], "enabled": true}));
    // ...nor one that hands the can back from a full one that takes a can to fill, though it can also be copied from a blank
    // that is read off it: the copy goes round too.
    recipes.push(json!({"name": "empty-oil", "ingredients": [["oil-can", 1]], "products": [["can", 1], ["oil", 100, "fluid"]], "enabled": true}));
    recipes.push(json!({"name": "fill-oil", "ingredients": [["can", 1], ["oil", 100, "fluid"], ["cap", 1], ["gum", 1], ["tar", 1]], "products": [["oil-can", 1]], "enabled": true}));
    recipes.push(json!({"name": "copy-oil", "ingredients": [["blank", 1], ["ink", 1], ["wax", 1]], "products": [["oil-can", 1]], "enabled": true}));
    recipes.push(json!({"name": "read-oil", "ingredients": [["oil-can", 1]], "products": [["blank", 1]], "enabled": true}));
    ring["fluids"] = json!(["juice", "oil"]);
    ring["technologies"] = json!([{"name": "canning", "unlocks": ["press-can"]}]);
    let plan = c.game.test_plan(ring.clone(), "can", json!({})).await?;
    check!(
        C,
        plan["recipe"] == "press-can"
            && list(&plan["research"]).contains(&json!("canning"))
            && !has_code(&plan, "NO_OUTLET"),
        "the recipe that makes a can, not a ring: {}",
        plan["trace"]
    );
    // Nor one through something that itself only goes round: glue out of a tube, and tubes and caps only out of each other.
    let glued = json!({
        "recipes": [
            {"name": "squeeze", "ingredients": [["tube", 1]], "products": [["glue", 1]], "enabled": true},
            {"name": "roll", "ingredients": [["cap", 1]], "products": [["tube", 1]], "enabled": true},
            {"name": "cut", "ingredients": [["tube", 1]], "products": [["cap", 1]], "enabled": true},
            {"name": "boil", "ingredients": [["bone", 1], ["hide", 1], ["sap", 1]], "products": [["glue", 1]], "enabled": true},
        ],
    });
    let plan = c.game.test_plan(glued, "glue", json!({})).await?;
    check!(
        C,
        plan["recipe"] == "boil",
        "a way through a ring of others: {}",
        plan["trace"]
    );
    // The same further down: the jar a jam is filled into is pressed, not got by emptying the jam, though pressing lacks more.
    // With the emptying, filling would count as going round itself, and lose to anything.
    let jam = json!({
        "recipes": [
            {"name": "fill-jam", "ingredients": [["jar", 1]], "products": [["jam", 1]], "enabled": true},
            {"name": "eat-jam", "ingredients": [["jam", 1]], "products": [["jar", 1]], "enabled": true},
            {"name": "press-jar", "ingredients": [["sand", 1], ["wire", 1], ["wax", 1]], "products": [["jar", 1]], "enabled": true},
            {"name": "wish-jam", "ingredients": [["star", 1], ["dew", 1], ["moss", 1], ["silk", 1]], "products": [["jam", 1]], "enabled": true},
        ],
    });
    let plan = c.game.test_plan(jam, "jam", json!({})).await?;
    check!(
        C,
        plan["recipe"] == "fill-jam" && has_step(&plan, "press-jar") && !has_step(&plan, "eat-jam"),
        "a ring one step down: {}",
        plan["trace"]
    );
    // Asked for the ring's recipe by name, it is the ring that is answered for.
    let plan = c
        .game
        .test_plan(ring, "can", json!({"recipe": "empty-can"}))
        .await?;
    check!(
        C,
        plan["recipe"] == "empty-can" && has_code(&plan, "NO_OUTLET"),
        "the recipe asked for: {}",
        plan["trace"]
    );
    // The game's own barrels, for a force with nothing researched and then with fluid handling: a barrel is pressed, never emptied
    // out of one that takes a barrel to fill, and a full one is filled. Both name the research, then need none.
    let barrels = c
        .server
        .mod_lua(
            "local G, s, out = mod('goals'), game.surfaces[1], {} local f = game.create_force('barrel-case') \
             local function research(t) for _, p in pairs(t.prerequisites) do research(p) end t.researched = true end \
             for _, done in ipairs({false, true}) do if done then research(f.technologies['fluid-handling']) end \
               for _, item in ipairs({'barrel', 'water-barrel'}) do local g = G.game_graph(f, s, {x = 0, y = 0}) \
                 local p = G.resolve(g, item, 10, {supplied = G.supplied_here(g, item)}) local named = false \
                 for _, t in ipairs(p.research) do named = named or t == 'fluid-handling' end \
                 out[#out + 1] = item .. ' by ' .. tostring(p.recipe) .. ', ' .. #p.blockers .. ' blockers, ' .. tostring(named) end end \
             game.merge_forces(f, 'neutral') rcon.print(table.concat(out, '|'))",
        )
        .await?;
    check_eq!(
        C,
        barrels.trim(),
        "barrel by barrel, 0 blockers, true|water-barrel by water-barrel, 0 blockers, true|\
         barrel by barrel, 0 blockers, false|water-barrel by water-barrel, 0 blockers, false",
        "barrels, then with fluid handling"
    );
    Ok(())
}
