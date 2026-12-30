//! What a step gives beside its own item: taken off what is asked for, or said when it holds the goal back.
use super::*;

pub(super) async fn beside(c: &Ctx<'_>) -> R<()> {
    let game = &c.game;
    let near = |v: &Value, want: f64, tol: f64| v.as_f64().is_some_and(|x| (x - want).abs() < tol);
    // A fluid made beside a solid that nothing takes all of (Krastorio's lithium and its chlorine): the plan says how little it gives, and
    // what piles up meanwhile.
    let held = game
        .test_plan(
            oily(json!({"recipes": [
                {"name": "elec", "ingredients": [["water", 40, "fluid"]], "products": [["chlorine", 20, "fluid"], ["hydrogen", 30, "fluid"]], "category": "chem", "energy": 1, "enabled": true},
                {"name": "acid", "ingredients": [["chlorine", 50, "fluid"], ["hydrogen", 50, "fluid"]], "products": [["acid", 50, "fluid"]], "category": "chem", "energy": 1, "enabled": true},
                {"name": "salt", "ingredients": [["coal", 5], ["acid", 10, "fluid"]], "products": [["salt", 5]], "category": "chem", "energy": 1, "enabled": true},
                {"name": "lith", "ingredients": [["salt", 5]], "products": [["lith", 5], ["chlorine", 10, "fluid"]], "category": "chem", "energy": 1, "enabled": true},
            ]}), true),
            "lith",
            json!({"rate": 60, "supplied": ["coal"]}),
        )
        .await?;
    check!(
        "game/oil",
        codes(&held).is_empty()
            && near(&held["short"]["rate"], 20.0, 0.01)
            && held["short"]["text"]
                .as_str()
                .is_some_and(|t| t.contains("0.333/s of the 1/s asked")
                    && t.contains("all the chlorine")
                    && t.contains("room for more salt")),
        "a solid held back by the fluid beside it says so ({}, {})",
        held["short"],
        held["blockers"]
    );
    // And when it does stop, that is the reason, not a bare "output is full"; a full chest, water missing or no power stay what they are.
    let stops = c
        .server
        .mod_lua(
            "local G, g, out = mod('goals'), {held_back = 'nothing takes the chlorine'}, {} \
             for i, x in ipairs({{'OUTPUT_FULL', {held_up = true}}, {'FLUID_STARVED', {feed = {}}}, {'OUTPUT_FULL', {held_up = false}}, {'FLUID_STARVED', {}}, {'NO_POWER', {held_up = true, feed = {}}}}) do \
               out[i] = mod('words.init').say(G.stopped_by(g, x[1], 'it stands', x[2])) end \
             out[6] = mod('words.init').say(G.stopped_by({}, 'OUTPUT_FULL', 'it stands', {held_up = true})) rcon.print(table.concat(out, '|'))",
        )
        .await?;
    check_eq!(
        "game/oil",
        stops.trim(),
        "nothing takes the chlorine (it stands)|nothing takes the chlorine (it stands)|it stands|it stands|it stands|it stands",
        "why a goal held back by its by-product stands still"
    );
    // A step that gives some of the crude the refinery takes, beside its own item: the wells are asked for the rest.
    let beside = game.test_plan(
        oily(json!({"recipes": [
            {"name": "basic", "ingredients": [["crude", 100, "fluid"]], "products": [["gas", 40, "fluid"]], "category": "oilc", "energy": 5, "enabled": true},
            {"name": "plast", "ingredients": [["gas", 20, "fluid"], ["coal", 1]], "products": [["plastic", 2]], "category": "chem", "energy": 1, "enabled": true},
            {"name": "chip", "ingredients": [["coal", 1]], "products": [["chip", 1], ["crude", 10, "fluid"]], "category": "chem", "energy": 1, "enabled": true},
            {"name": "kit", "ingredients": [["plastic", 2], ["chip", 1]], "products": [["kit", 1]], "category": "chem", "energy": 1, "enabled": true},
        ], "tiles": [], "sources": ["coal"]}), true),
        "kit",
        json!({"rate": 60, "supplied": ["coal"]}),
    )
    .await?;
    let crude = list(&beside["raw"])
        .into_iter()
        .find(|r| r["item"] == "crude")
        .unwrap_or(Value::Null);
    check!(
        "game/oil",
        near(&crude["rate"], 60.0 * (50.0 - 10.0), 1.0),
        "crude a step gives beside its item isn't asked for ({crude}, {})",
        beside["blockers"]
    );
    Ok(())
}
