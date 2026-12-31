//! Remnants a character can mine, which only a mod gives (Krastorio 2 makes every spawner's corpse minable, for biomass, and gone
//! after five minutes): seen, found, mined and picked up, and never a source of anything planned.
use super::*;
use serde_json::{Value, json};
use std::time::Duration;

/// Krastorio 2's settings on the spawners' corpses, with an item of the fixture's own.
fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-remnants";
    let info = json!({"name": name, "version": "1.0.0", "title": name, "author": "test", "factorio_version": "2.1", "dependencies": ["base"]});
    let data = r#"data:extend{{type = "item", name = "aie-test-biomass", icon = "__base__/graphics/icons/wood.png", subgroup = "raw-resource", order = "z", stack_size = 100}}
local bush = table.deepcopy(data.raw.tree["tree-01"])
bush.name, bush.autoplace, bush.variations, bush.minable = "aie-test-biomass-tree", nil, nil, {mining_time = 0.5, results = {{type = "item", name = "aie-test-biomass", amount = 4}}}
bush.pictures = {{filename = "__base__/graphics/icons/wood.png", size = 64}}
bush.colors, bush.variation_weights = nil, nil
local farm = table.deepcopy(bush)
farm.name, farm.minable = "aie-test-biomass-farm", {mining_time = 0.5, results = {{type = "item", name = "aie-test-biomass", amount = 1, independent_probability = 0.01}}}
data:extend{bush, farm}
for _, spawner in pairs(data.raw["unit-spawner"]) do
  local corpse = spawner.corpse and data.raw.corpse[spawner.corpse]
  if corpse then
    corpse.minable = {mining_time = 1, results = {{type = "item", name = "aie-test-biomass", amount_min = 3, amount_max = 7}}}
    corpse.selectable_in_game = true
    corpse.time_before_removed = 5 * 60 * 60
    corpse.selection_priority = 45
  end
end
"#;
    (
        name.into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data.lua".into(), data.into()),
        ],
    )
}

/// Clean ground, the engineer at the middle with nothing on it, and the corpses asked for.
async fn lay(server: &Server, corpses: &[(&str, f64, f64)]) -> R<()> {
    let list: Vec<String> = corpses
        .iter()
        .map(|(n, x, y)| format!("{{'{n}', {x}, {y}}}"))
        .collect();
    let code = format!(
        "{HEAD} mod('jobs').stop(rec) e.teleport({{0, 0}}) e.clear_items_inside() for _, c in pairs(s.find_entities_filtered{{type = 'corpse'}}) do c.destroy() end \
         for _, c in ipairs({{{}}}) do assert(s.create_entity{{name = c[1], position = {{c[2], c[3]}}}}, c[1]) end rcon.print('ok')",
        list.join(", ")
    );
    let out = modl(server, &code).await?;
    check!("audit", out.trim() == "ok", "remnants: laying: {out}");
    Ok(())
}

async fn state(server: &Server) -> R<Value> {
    let out = modl(
        server,
        "local rec = storage.engineers[0] local last = rec.last_end or {} rcon.print(helpers.table_to_json({job = rec.job and rec.job.kind, \
         ok = last.ok, why = last.why, biomass = rec.entity.get_item_count('aie-test-biomass'), left = #game.surfaces[1].find_entities_filtered{type = 'corpse'}}))",
    )
    .await?;
    serde_json::from_str(out.trim()).map_err(|e| format!("{e}: {out}"))
}

async fn idle(server: &Server, what: &str) -> R<Value> {
    server
        .until_every(what, 60.0, Duration::from_millis(250), async || {
            let s = state(server).await?;
            Ok(s.get("job").is_none().then_some(s))
        })
        .await
}

/// Minable remnants are only there with a mod: a world of its own.
pub(super) async fn own_world(space_age: bool) -> R<()> {
    if !wanted("remnants") {
        return Ok(());
    }
    let options = StartOptions {
        space_age,
        fixture_mods: vec![fixture()],
        ..StartOptions::port(ports::AUDIT)
    };
    with_server("audit", options, async |server: &Server| {
        ready(server).await?;
        modded(server).await
    })
    .await
}

async fn modded(server: &Server) -> R<()> {
    let game = server.game("test-app");
    let biter = "biter-spawner-corpse";

    // The game first: a character mines one, as our mining does.
    lay(server, &[(biter, 2.5, 0.5)]).await?;
    modl(server, "local e = storage.engineers[0].entity storage.remnant = e.surface.find_entities_filtered{type = 'corpse'}[1] mod('engineer').mine(e, storage.remnant) rcon.print(1)").await?;
    let got = server
        .until_every(
            "remnant mined by the game",
            20.0,
            Duration::from_millis(250),
            async || {
                let s = state(server).await?;
                Ok((s["left"] == 0).then_some(s))
            },
        )
        .await?;
    check!(
        "audit",
        got["biomass"].as_i64() >= Some(3),
        "remnants: mined by the game: {got}"
    );
    modl(
        server,
        "mod('engineer').mine(storage.engineers[0].entity) storage.remnant = nil rcon.print(1)",
    )
    .await?;

    // Nothing minable near (a building's remnants aren't): no row.
    lay(server, &[("stone-furnace-remnants", 6.0, 0.0)]).await?;
    let seen = game.tool("observe", json!({"radius": 32})).await?;
    check!(
        "audit",
        seen.ok && seen.result.get("remnants").is_none(),
        "remnants: a row with none minable: {}",
        seen.result
    );

    let four = [
        (biter, 6.5, 0.5),
        (biter, 10.5, 0.5),
        (biter, 14.5, 0.5),
        ("spitter-spawner-corpse", -20.5, 0.5),
    ];
    lay(server, &four).await?;
    let seen = game.tool("observe", json!({"radius": 32})).await?;
    let rows = &seen.result["remnants"];
    check!(
        "audit",
        seen.ok
            && rows[0]["name"] == biter
            && rows[0]["count"] == 3
            && rows[0]["nearest"]["x"] == json!(6.5)
            && rows[0]["gives"] == json!(["aie-test-biomass"])
            && rows[1]["count"] == 1
            && rows.as_array().is_some_and(|r| r.len() == 2),
        "remnants: observe: {rows} {}",
        seen.error
    );

    for (asked, kinds) in [
        ("aie-test-biomass", 2),
        ("spawner corpse", 2),
        ("Spawner corpses", 2),
        (biter, 1),
        ("biter spawner corpse", 1),
    ] {
        let found = game
            .tool("find", json!({"name": asked, "limit": 5}))
            .await?;
        let list = found.result["found"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let names: std::collections::BTreeSet<&str> =
            list.iter().filter_map(|f| f["name"].as_str()).collect();
        check!(
            "audit",
            found.ok
                && names.len() == kinds
                && list[0]["position"]["x"] == json!(6.5)
                && list[0].get("threat").is_none(),
            "remnants: find {asked}: {} {}",
            found.result,
            found.error
        );
    }

    // No source of anything planned.
    let none = modl(server, "local S, out = mod('sources'), '' for _, s in ipairs(S.of('aie-test-biomass')) do out = out .. s.name .. ' ' end rcon.print(out)").await?;
    check!(
        "audit",
        none.trim() == "aie-test-biomass-farm aie-test-biomass-tree",
        "remnants: a planning source: {none}"
    );

    // One after another, to the count.
    let asked = game
        .tool("mine", json!({"name": "spawner corpse", "count": 8}))
        .await?;
    check!("audit", asked.ok, "remnants: mine: {}", asked.error);
    let done = idle(server, "remnants to the count").await?;
    check!(
        "audit",
        done["ok"] == json!(true)
            && done["biomass"].as_i64() >= Some(8)
            && done["left"].as_i64() >= Some(1),
        "remnants: to the count: {done}"
    );

    // Until none is left, by what they give; the others gone by their time meanwhile is said.
    lay(server, &four).await?;
    let asked = game
        .tool("mine", json!({"name": "aie-test-biomass", "count": 1000}))
        .await?;
    check!("audit", asked.ok, "remnants: mine by item: {}", asked.error);
    server
        .until_every(
            "first remnant",
            40.0,
            Duration::from_millis(100),
            async || {
                let s = state(server).await?;
                Ok((s["biomass"].as_i64() >= Some(3)).then_some(s))
            },
        )
        .await?;
    modl(server, "for _, c in pairs(game.surfaces[1].find_entities_filtered{type = 'corpse'}) do c.destroy() end rcon.print(1)").await?;
    let done = idle(server, "remnants gone").await?;
    check!(
        "audit",
        done["ok"] == json!(true),
        "remnants: gone meanwhile: {done}"
    );
    let told = modl(server, "local out = '' for _, ev in ipairs(storage.events) do if ev.kind == 'job_done' then out = helpers.table_to_json(ev.data) end end rcon.print(out)").await?;
    check!(
        "audit",
        told.contains("gone after 5 minutes"),
        "remnants: the note: {told}"
    );

    // One lying by a live nest is left, as any source there is, and said.
    lay(server, &[(biter, 8.5, 0.5), (biter, -44.5, 0.5)]).await?;
    modl(server, "storage.nest = game.surfaces[1].create_entity{name = 'biter-spawner', position = {-58, 0}, force = 'enemy'} rcon.print(1)").await?;
    let asked = game.tool("mine", json!({"name": "spawner corpse"})).await?;
    check!("audit", asked.ok, "remnants: by a nest: {}", asked.error);
    let done = idle(server, "remnant by a nest").await?;
    let told = modl(server, "local out = '' for _, ev in ipairs(storage.events) do if ev.kind == 'job_done' then out = helpers.table_to_json(ev.data) end end rcon.print(out)").await?;
    modl(
        server,
        "storage.nest.destroy() storage.nest = nil rcon.print(1)",
    )
    .await?;
    check!(
        "audit",
        done["ok"] == json!(true)
            && done["left"] == json!(1)
            && told.contains("1 more lies where I don't go"),
        "remnants: by a nest: {done} {told}"
    );

    // None at all.
    lay(server, &[]).await?;
    let asked = game.tool("mine", json!({"name": "spawner corpse"})).await?;
    let done = idle(server, "no remnants").await?;
    let said = format!("{} {}", asked.error, done["why"]);
    check!(
        "audit",
        said.contains("gone after 5 minutes") && said.contains("some destroyed nests and worms"),
        "remnants: none: {said}"
    );

    // One by its place.
    lay(server, &[(biter, 8.5, 0.5), (biter, 12.5, 0.5)]).await?;
    let asked = game.tool("pick_up", json!({"x": 12.5, "y": 0.5})).await?;
    check!("audit", asked.ok, "remnants: pick_up: {}", asked.error);
    let done = idle(server, "picked up").await?;
    check!(
        "audit",
        done["ok"] == json!(true)
            && done["biomass"].as_i64() >= Some(3)
            && done["left"] == json!(1),
        "remnants: pick_up: {done}"
    );
    // "Go gather biomass", given from home, the nests' remnants far past mine's reach and no count: all of them.
    let out = modl(
        server,
        "local s = game.surfaces[1] for x = 0, 11 do s.request_to_generate_chunks({x * 32, 0}, 1) end s.force_generate_chunk_requests() \
         for _, c in pairs(s.find_entities_filtered{area = {{-8, -8}, {352, 8}}}) do if c.type ~= 'character' then c.destroy() end end \
         local t = {} for x = -8, 351 do for y = -8, 7 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) rcon.print('ok')",
    )
    .await?;
    check!("audit", out.trim() == "ok", "remnants: far ground: {out}");
    lay(server, &[(biter, 330.5, 0.5), (biter, 340.5, 0.5)]).await?;
    server.lua("game.speed = 8 rcon.print(1)").await?;
    let asked = game
        .tool("mine", json!({"name": "aie-test-biomass"}))
        .await?;
    check!("audit", asked.ok, "remnants: far: {}", asked.error);
    let done = idle(server, "remnants far off").await?;
    server.lua("game.speed = 1 rcon.print(1)").await?;
    let told = modl(server, "local out = '' for _, ev in ipairs(storage.events) do if ev.kind == 'job_done' then out = helpers.table_to_json(ev.data) end end rcon.print(out)").await?;
    check!(
        "audit",
        done["ok"] == json!(true)
            && done["left"] == json!(0)
            && done["biomass"].as_i64() >= Some(6)
            && told.contains("\"remnants\":2"),
        "remnants: far off: {done} {told}"
    );
    // The item has other sources: a tree that gives it for sure, a farm's plant one time in a hundred. Remnants that lie about
    // come first: they are gone in minutes, the others stay.
    const BUSH: &str = "aie-test-biomass-tree";
    const FARM: &str = "aie-test-biomass-farm";
    let told = async || -> R<String> {
        modl(server, "local out = '' for _, ev in ipairs(storage.events) do if ev.kind == 'job_done' then out = helpers.table_to_json(ev.data) end end rcon.print(out)").await
    };
    let standing = async || -> R<String> {
        let out = modl(server, "local s = game.surfaces[1] rcon.print(#s.find_entities_filtered{name = 'aie-test-biomass-tree'} .. ' ' .. #s.find_entities_filtered{name = 'aie-test-biomass-farm'})").await?;
        Ok(out.trim().to_string())
    };
    let plant = async |at: &[(&str, i32, i32)]| -> R<()> {
        modl(server, "for _, t in pairs(game.surfaces[1].find_entities_filtered{name = {'aie-test-biomass-tree', 'aie-test-biomass-farm'}}) do t.destroy() end rcon.print(1)").await?;
        for (name, x, y) in at {
            modl(server, &format!("game.surfaces[1].create_entity{{name = '{name}', position = {{{x}, {y}}}}} rcon.print(1)")).await?;
        }
        Ok(())
    };
    let two = [(biter, 8.5, 0.5), (biter, 12.5, 0.5)];
    let farm = [(FARM, 3, 0), (FARM, 3, 4), (FARM, 3, -4)];
    let both = [
        (BUSH, 3, 8),
        (BUSH, 3, -8),
        (BUSH, 6, 8),
        (FARM, 3, 0),
        (FARM, 3, 4),
        (FARM, 3, -4),
    ];
    let gather = async |args: Value, what: &str| -> R<(Value, String)> {
        let asked = game.tool("mine", args).await?;
        let done = idle(server, what).await?;
        Ok((done, asked.error))
    };
    // A farm's plants nearer than the remnants, no count: the remnants, all, and done (the owner's case).
    lay(server, &two).await?;
    plant(&farm).await?;
    let found = game
        .tool("find", json!({"name": "aie-test-biomass", "limit": 5}))
        .await?;
    let names: std::collections::BTreeSet<&str> = found.result["found"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["name"].as_str())
        .collect();
    check!(
        "audit",
        found.ok && names == [FARM, biter].into(),
        "remnants: find both: {} {}",
        found.result,
        found.error
    );
    let (done, err) = gather(
        json!({"name": "aie-test-biomass"}),
        "remnants before the farm",
    )
    .await?;
    let left = standing().await?;
    check!(
        "audit",
        done["ok"] == json!(true) && done["left"] == json!(0) && left == "0 3",
        "remnants: first, then done: {done} {left} {err}"
    );
    // Spitters' remnants give it as well, and none of theirs was taken: the end names what left the ones that were.
    let said = told().await?;
    check!(
        "audit",
        said.contains("destroyed biter-spawner") && !said.contains("spitter-spawner"),
        "remnants: named what wasn't mined: {said}"
    );
    // A count they don't reach, and only now-and-then sources: it ends with what it got.
    lay(server, &two).await?;
    plant(&farm).await?;
    let (done, err) = gather(
        json!({"name": "aie-test-biomass", "count": 18}),
        "remnants, then no farm felled",
    )
    .await?;
    let (left, said) = (standing().await?, told().await?);
    check!(
        "audit",
        done["ok"] == json!(true)
            && done["left"] == json!(0)
            && done["biomass"].as_i64() < Some(18)
            && left == "0 3"
            && said.contains("that was all of them"),
        "remnants: no farm felled: {done} {left} {said} {err}"
    );
    // A sure source beside them: the remnants first, then it, and not the farm.
    lay(server, &two).await?;
    plant(&both).await?;
    let (done, err) = gather(
        json!({"name": "aie-test-biomass", "count": 18}),
        "remnants then trees",
    )
    .await?;
    let (left, said) = (standing().await?, told().await?);
    // (`left` counts the felled trees' stumps too: not looked at here.)
    check!(
        "audit",
        done["ok"] == json!(true)
            && done["biomass"].as_i64() >= Some(18)
            && left.ends_with(" 3")
            && left != "3 3"
            && said.contains("\"remnants\":2"),
        "remnants: then the sure source: {done} {left} {said} {err}"
    );
    // None lie about: as with any source, ten by default, the sure one first.
    lay(server, &[]).await?;
    plant(&[
        (BUSH, 3, 0),
        (BUSH, 3, 4),
        (BUSH, 3, -4),
        (BUSH, 6, 0),
        (FARM, 2, 2),
    ])
    .await?;
    let (done, err) = gather(json!({"name": "aie-test-biomass"}), "trees alone").await?;
    check!(
        "audit",
        done["ok"] == json!(true) && done["biomass"] == json!(12) && standing().await? == "1 1",
        "remnants: trees alone: {done} {err}"
    );
    // Nothing had: both are named.
    lay(server, &[]).await?;
    plant(&[]).await?;
    let (done, err) = gather(json!({"name": "aie-test-biomass"}), "nothing of either").await?;
    let why = format!("{err} {}", done["why"]);
    check!(
        "audit",
        why.contains("None found within") && why.contains("some destroyed nests and worms"),
        "remnants: nothing of either: {why}"
    );
    let found = game
        .tool("find", json!({"name": "aie-test-biomass"}))
        .await?;
    check!(
        "audit",
        !found.ok && found.error.contains("some destroyed nests and worms"),
        "remnants: find nothing of either: {} {}",
        found.result,
        found.error
    );
    println!("ok remnants");
    Ok(())
}
