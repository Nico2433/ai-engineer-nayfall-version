//! An ore with two smelting recipes, which only a mod gives: what a furnace fed with it is counted as making is what it is set to.
use super::*;
use serde_json::json;

pub(super) const MODDED: [&str; 2] = ["two_recipes", "goal_furnace"];

/// A furnace that is set by recipe (as Krastorio 2's), and a second recipe for iron ore whose name sorts before the plate's.
pub(super) fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-smelting";
    let info = json!({"name": name, "version": "1.0.0", "title": name, "author": "test", "factorio_version": "2.1", "dependencies": ["base"]});
    let data = r#"local kiln, item = table.deepcopy(data.raw.furnace["stone-furnace"]), table.deepcopy(data.raw.item["stone-furnace"])
kiln.type, kiln.name, kiln.minable.result, item.name, item.place_result = "assembling-machine", "aie-test-kiln", "aie-test-kiln", "aie-test-kiln", "aie-test-kiln"
data:extend{kiln, item, {type = "recipe", name = "aaa-iron-gravel", categories = {"smelting"}, enabled = true, energy_required = 1,
  ingredients = {{type = "item", name = "iron-ore", amount = 1}}, results = {{type = "item", name = "stone", amount = 1}}}}
"#;
    (
        name.into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), data.into()),
        ],
    )
}

pub(super) async fn modded(server: &Server) -> R<()> {
    // Feeding a furnace set by recipe doesn't turn a goal's from what it makes, the engineer's own too.
    case(
        server,
        "goal_furnace",
        r#"mod('jobs').stop(rec) local kiln = put("aie-test-kiln", 30, 30) mod('built').add(rec, kiln)
        local goal = {id = 'g7', item = 'stone', status = 'ACTIVE', surface = s.name, tasks = {}, trace = {}, made = 0, block = {outputs = {}}}
        storage.goals = {[rec.id] = {next = 8, list = {goal}}} mod('parts').bind(rec.id, goal, kiln)
        local first = mod('feed').ready(rec, kiln, "iron-ore", "iron-plate")
        local set = kiln.get_recipe().name
        kiln.set_recipe("aaa-iron-gravel")
        local why = mod('feed').ready(rec, kiln, "iron-ore", "iron-plate")
        local now = kiln.get_recipe().name
        storage.goals, storage.parts = {}, nil kiln.destroy()
        assert(now == "aaa-iron-gravel" and why and why:find("for the goal of stone"), "a goal's furnace was set to " .. now .. ", said " .. tostring(why))
        assert(first == nil and set == "iron-plate", "with no recipe yet: " .. set .. ", said " .. tostring(first))"#,
    )
    .await?;
    case(
        server,
        "two_recipes",
        r#"local J, S, find = mod('jobs_machines'), mod('core.smelter'), mod('jobs_find')
        assert(find.smelts_into(f, "iron-ore") == "iron-plate", "by the force: " .. tostring(find.smelts_into(f, "iron-ore")))
        for x = -2, 1 do for y = -2, 1 do s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 100} end end
        local drill = put("burner-mining-drill", 0, 0)
        local at = drill.drop_position
        local kiln = put("aie-test-kiln", math.floor(at.x + 0.5), math.floor(at.y - 0.5))
        rec.built = rec.built or {} rec.built[kiln.unit_number] = kiln
        assert(S.by_recipe(kiln) and not kiln.get_recipe(), "the scene")
        assert(J.fed_by_drill(kiln, "iron-plate") and not J.fed_by_drill(kiln, "stone"), "unset, it is counted as making what it will be set to")
        assert(S.fed_with(kiln, "iron-ore") == "iron-plate" and kiln.get_recipe().name == "iron-plate", "set to the plate")
        kiln.set_recipe("aaa-iron-gravel")
        assert(J.fed_by_drill(kiln, "stone") and not J.fed_by_drill(kiln, "iron-plate"), "set otherwise, it is counted as what it is set to")
        kiln.destroy() drill.destroy()"#,
    )
    .await
}
