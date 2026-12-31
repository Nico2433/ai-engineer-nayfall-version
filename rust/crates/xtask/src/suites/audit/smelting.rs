//! An ore with two smelting recipes, which only a mod gives: what a furnace fed with it is counted as making is what it is set to.
use super::*;
use serde_json::json;

pub(super) const MODDED: [&str; 6] = [
    "two_recipes",
    "goal_furnace",
    "smelt_pick",
    "recipe_product",
    "burner_fed",
    "turret_item",
];

/// A furnace that is set by recipe (as Krastorio 2's), and a second recipe for iron ore whose name sorts before the plate's.
pub(super) fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-smelting";
    let info = json!({"name": name, "version": "1.0.0", "title": name, "author": "test", "factorio_version": "2.1", "dependencies": ["base"]});
    let data = r#"local kiln, item = table.deepcopy(data.raw.furnace["stone-furnace"]), table.deepcopy(data.raw.item["stone-furnace"])
kiln.type, kiln.name, kiln.minable.result, item.name, item.place_result = "assembling-machine", "aie-test-kiln", "aie-test-kiln", "aie-test-kiln", "aie-test-kiln"
data:extend{kiln, item, {type = "recipe", name = "aaa-iron-gravel", categories = {"smelting"}, enabled = true, energy_required = 1,
  ingredients = {{type = "item", name = "iron-ore", amount = 1}}, results = {{type = "item", name = "stone", amount = 1}}}}
-- (A second way to the plate, from an ore the furnace takes for something else; and a recipe named after its second product.)
data:extend{{type = "recipe", name = "aaa-stone-plate", categories = {"smelting"}, enabled = true, energy_required = 1,
  ingredients = {{type = "item", name = "stone", amount = 1}}, results = {{type = "item", name = "iron-plate", amount = 1}}},
  {type = "recipe", name = "aie-test-kiln", enabled = true, icon = "__base__/graphics/icons/stone.png", subgroup = "raw-material", ingredients = {{type = "item", name = "stone", amount = 1}},
  results = {{type = "item", name = "stone", amount = 1}, {type = "item", name = "aie-test-kiln", amount = 1}}}}
-- (A burner drill of another name, and a turret whose item isn't called as it is.)
local drill, drill_item = table.deepcopy(data.raw["mining-drill"]["burner-mining-drill"]), table.deepcopy(data.raw.item["burner-mining-drill"])
drill.name, drill.minable.result, drill_item.name, drill_item.place_result = "aie-test-burner", "aie-test-burner", "aie-test-burner", "aie-test-burner"
local turret, turret_item = table.deepcopy(data.raw["ammo-turret"]["gun-turret"]), table.deepcopy(data.raw.item["gun-turret"])
turret.name, turret.minable.result, turret_item.name, turret_item.place_result = "aie-test-turret", "aie-test-turret-item", "aie-test-turret-item", "aie-test-turret"
data:extend{drill, drill_item, turret, turret_item}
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
    // Hand smelting is planned by the recipe the furnace takes that ore for: what is planned is what comes out.
    case(
        server,
        "smelt_pick",
        r#"mod('jobs').stop(rec) e.clear_items_inside() e.insert{name = "stone", count = 10} e.insert{name = "iron-ore", count = 10}
        local r = mod('jobs_making').smelted_from(rec, "iron-plate")
        e.clear_items_inside()
        assert(r and mod('core.smelter').recipe_for(f, nil, r.ingredients[1].name) == r.name,
          "planned by " .. tostring(r and r.name) .. ", which the furnace doesn't take that ore for")"#,
    )
    .await?;
    // What a machine makes is asked of the one that says what a recipe is for.
    case(
        server,
        "recipe_product",
        r#"local m = put("assembling-machine-1", 24, 24) m.set_recipe("aie-test-kiln")
        local says, is = mod('core.group').product(m), mod('core.handcraft').product(prototypes.recipe["aie-test-kiln"])
        m.destroy()
        assert(says == is, "the machine makes " .. tostring(says) .. ", its recipe is for " .. tostring(is))"#,
    )
    .await?;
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
