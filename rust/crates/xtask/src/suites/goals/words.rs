//! What the tools say of how a thing is had (goal, find, plan): never "can't" where another tool or recipe does it, and never a
//! promise or "explore" where this planet can't. The planets' cases need `TEST_SPACE_AGE`.
use super::super::util::{space_age, tool};
use crate::case::skip;
use crate::server::Server;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

const C: &str = "goals/words";
const REC: &str = "local rec = storage.engineers[0] local e = rec.entity ";

async fn lua(server: &Server, code: &str) -> R<String> {
    Ok(server.mod_lua(code).await?.trim().to_string())
}

/// Lua: a square of `ore`, its corner `dx`, `dy` from the engineer.
fn patch(ore: &str, dx: i32, dy: i32) -> String {
    format!(
        "for x = 0, 4 do for y = 0, 4 do e.surface.create_entity{{name = '{ore}', position = {{math.floor(e.position.x) + {dx} + x + 0.5, math.floor(e.position.y) + {dy} + y + 0.5}}, amount = 1000}} end end "
    )
}

pub(super) async fn words(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    game.test_spawn(None, None, None).await?;
    lua(
        server,
        &format!(
            "{REC}e.force.research_all_technologies() e.force.chart(e.surface, {{{{-512, -512}}, {{512, 512}}}}) \
             for _, o in pairs(e.surface.find_entities_filtered{{name = {{'coal', 'iron-ore'}}}}) do o.destroy() end {}{}{}rcon.print(1)",
            patch("coal", 10, 10),
            patch("iron-ore", 20, -20),
            patch("iron-ore", -30, 20),
        ),
    )
    .await?;

    // Ore with a patch here: the refusal names mine_patch, which makes that goal.
    let coal = tool(&game, "goal", json!({"item": "coal"})).await?;
    let said = coal.to_string();
    check!(
        C,
        said.contains("Call mine_patch with resource coal") && !said.contains("tell your owner"),
        "an ore goal: {said}"
    );
    let mine = tool(&game, "mine_patch", json!({"resource": "coal"})).await?;
    check!(C, mine["status"] == "ACTIVE", "the way it names: {mine}");

    // A building is made once from its recipe: said, not "the machines below" over an empty list.
    let silo = tool(&game, "plan", json!({"goal": "rocket-silo"})).await?;
    let next = silo["next"].as_str().unwrap_or("");
    check!(
        C,
        next.contains("make rocket-silo once from its recipe") && !next.contains("below"),
        "a building's plan: {silo}"
    );

    // Each patch once, not ten tiles of the nearer one.
    let found = tool(&game, "find", json!({"name": "iron-ore", "limit": 10})).await?;
    check!(
        C,
        found["found"].as_array().is_some_and(|f| f.len() == 2),
        "two patches: {found}"
    );

    // Asked at a rate, a building is made by a line: its machines are listed.
    let belts = tool(
        &game,
        "plan",
        json!({"goal": "transport-belt", "per_minute": 60}),
    )
    .await?;
    check!(
        C,
        !belts.to_string().contains("once from")
            && belts["build"].as_array().is_some_and(|b| !b.is_empty()),
        "a building at a rate: {belts}"
    );

    // Finding ore costs no more on a big patch than on a small one (it was flooded tile by tile: 900 ms for this one).
    lua(
        server,
        &format!(
            "{REC}for x = 0, 99 do for y = 0, 99 do e.surface.create_entity{{name = 'iron-ore', position = {{e.position.x + 60 + x, e.position.y + 60 + y}}, amount = 100}} end end \
             rcon.print(1)"
        ),
    )
    .await?;
    // (The best of three: a busy machine stretches any one of them.)
    let mut ms = f64::MAX;
    for _ in 0..3 {
        let spent = lua(
            server,
            &format!(
                "{REC}local p = helpers.create_profiler() mod('tools').run(0, 'find', {{name = 'iron-ore', limit = 10}}) p.stop() rcon.print(p)"
            ),
        )
        .await?;
        ms = ms.min(
            spent
                .split_whitespace()
                .nth(1)
                .and_then(|w| w.trim_end_matches("ms").parse().ok())
                .ok_or_else(|| format!("no time in `{spent}`"))?,
        );
    }
    check!(C, ms < 100.0, "find on a patch of 100 by 100: {ms} ms");

    // Asked again with another place, a standing goal stays where it is.
    let add = |x: i32, y: i32| json!({"item": "iron-gear-wheel", "x": x, "y": y});
    tool(&game, "goal", add(30, 30)).await?;
    let again = tool(&game, "goal", add(40, -40)).await?;
    let site = lua(
        server,
        "for _, g in ipairs(mod('goals').list(0)) do if g.item == 'iron-gear-wheel' then rcon.print(g.site.x .. ',' .. g.site.y) end end",
    )
    .await?;
    check!(
        C,
        site == "30,30" && again.to_string().contains("not at the x, y given"),
        "the site of a goal that stands: {site}, {again}"
    );

    // What a starter chest holds is named, not crafted or gone exploring for.
    lua(
        server,
        &format!(
            "{REC}local at = e.surface.find_non_colliding_position('wooden-chest', {{e.position.x + 3, e.position.y + 3}}, 20, 1) \
             storage.starter = e.surface.create_entity{{name = 'wooden-chest', position = at, force = 'neutral'}} storage.starter.insert{{name = 'iron-stick', count = 7}} rcon.print(1)"
        ),
    )
    .await?;
    let r = game.tool("find", json!({"name": "iron-stick"})).await?;
    check!(
        C,
        !r.ok && r.error.contains("the starter chest at") && r.error.contains("holds 7"),
        "in the starter chest: {} {}",
        r.result,
        r.error
    );
    lua(server, "storage.starter.destroy() rcon.print(1)").await?;

    // Research a mod keeps shut is "not open yet", not "nothing unlocks it".
    lua(
        server,
        &format!(
            "{REC}local t = e.force.technologies['automation-2'] t.researched = false t.enabled = false rcon.print(1)"
        ),
    )
    .await?;
    let goal = tool(&game, "goal", json!({"item": "assembling-machine-2"}))
        .await?
        .to_string();
    check!(
        C,
        goal.contains("isn't open yet"),
        "a goal behind shut research: {goal}"
    );
    let plan = tool(&game, "plan", json!({"goal": "automation-2"})).await?;
    check!(
        C,
        plan["next"]
            .as_str()
            .is_some_and(|n| n.contains("isn't open yet")),
        "a plan behind shut research: {plan}"
    );
    lua(
        server,
        &format!(
            "{REC}local t = e.force.technologies['automation-2'] t.enabled = true t.researched = true rcon.print(1)"
        ),
    )
    .await?;
    // The recipe named after a thing stands for it, not a foundry's casting that sorts before it.
    if space_age() {
        let how = lua(
            server,
            &format!("{REC}local how = mod('ways').recipe(e, 'iron-stick', mod('plan')) rcon.print(how.name)"),
        )
        .await?;
        check!(C, how == "iron-stick", "iron-stick's recipe: {how}");
    }

    bus(server).await?;
    // A hung goal asked again with the recipe of one of its steps is that goal.
    let ask = json!({"item": "electronic-circuit", "x": 0, "y": 71, "recipe": "copper-cable"});
    tool(&game, "goal", ask.clone()).await?;
    lua(server, "game.speed = 30").await?;
    // (Who makes the lines' plates: furnaces backed up with their own, beside the bus. One that is an assembling machine, as in
    // Krastorio 2 or with `RECIPE_FURNACES=1`, takes no ore and makes nothing until its recipe is set.)
    lua(
        server,
        &format!(
            "{REC}for x = 0, 7 do for y, ore in pairs({{[62] = 'iron', [65] = 'copper'}}) do \
             local f = e.surface.create_entity{{name = 'stone-furnace', position = {{x * 3, y}}, force = e.force}} \
             if f.type == 'assembling-machine' then f.set_recipe(ore .. '-plate') end \
             f.insert{{name = 'coal', count = 20}} f.insert{{name = ore .. '-ore', count = 50}} f.get_output_inventory().insert{{name = ore .. '-plate', count = 100}} end end \
             for _, n in ipairs({{'substation', 'electric-energy-interface'}}) do e.surface.create_entity{{name = n, position = {{n == 'substation' and -8 or -12, 56}}, force = e.force}} end rcon.print(1)"
        ),
    )
    .await?;
    let planned = "local r = '' for _, g in ipairs(mod('goals').list(0)) do if g.item == 'electronic-circuit' and g.hung then \
        local b = mod('block_build').get(g.hung.block) r = tostring(b and b.product_recipe) .. ' ' .. tostring(g.status) .. ' ' .. tostring(g.reason) end end rcon.print(r)";
    server
        .until("the block planned", 300.0, async || {
            Ok(lua(server, planned)
                .await?
                .starts_with("electronic-circuit")
                .then_some(()))
        })
        .await?;
    lua(server, "game.speed = 1").await?;
    let again = game.tool("goal", ask).await?;
    check!(C, again.ok, "a step's recipe asked again: {}", again.error);

    if !space_age() {
        skip("goals/words: the planets", "needs TEST_SPACE_AGE=1");
        return Ok(());
    }

    // A building whose recipe wants another planet: said, not an empty list of machines.
    let foundry = tool(&game, "plan", json!({"goal": "foundry"})).await?;
    check!(
        C,
        foundry["next"]
            .as_str()
            .is_some_and(|n| n.contains("can't be made on nauvis")),
        "a building of another planet's: {foundry}"
    );

    // A pack whose recipe doesn't work here isn't promised.
    let space = tool(&game, "plan", json!({"goal": "space-science-pack"}))
        .await?
        .to_string();
    check!(
        C,
        space.contains("can't be made on nauvis") && !space.contains("call goal with item space"),
        "another planet's pack: {space}"
    );

    // Gleba: an egg takes an egg, and what needs one says it too.
    land(server, "gleba").await?;
    for item in ["pentapod-egg", "agricultural-science-pack"] {
        let said = tool(&game, "goal", json!({"item": item}))
            .await?
            .to_string();
        check!(
            C,
            said.contains("pentapod-egg is needed to make itself")
                && said.contains("bring 1 pentapod-egg"),
            "{item}: {said}"
        );
    }

    // Of two plants that give it, the farm is the one whose seed is in the starter chest, told by its own route.
    let plant = lua(
        server,
        &format!(
            "{REC}local chest = e.surface.create_entity{{name = 'wooden-chest', position = e.surface.find_non_colliding_position('wooden-chest', {{e.position.x + 3, e.position.y}}, 20, 1), force = 'neutral'}} \
             chest.insert{{name = 'yumako-seed', count = 2}} local reach = mod('reach') \
             local hint = reach.plant_hint(reach.context(e.force, e.surface, e.position), 'spoilage') chest.destroy() \
             rcon.print(hint and (hint.plant .. ' ' .. table.concat(hint.via, ',')) or 'none')"
        ),
    )
    .await?;
    check!(
        C,
        plant == "yumako-tree yumako",
        "spoilage's plant: {plant}"
    );

    // Vulcanus: carbon lies about in rocks and has a recipe a machine runs: the recipe is planned.
    land(server, "vulcanus").await?;
    let carbon = tool(&game, "goal", json!({"item": "carbon"})).await?;
    let said = carbon.to_string();
    check!(
        C,
        !said.contains("NOT_MADE") && !said.contains("by hand from"),
        "carbon: {said}"
    );

    // Wood is only another planet's: the goal asks for wood, as find does, not for an ingredient of some other way.
    let wood = tool(&game, "goal", json!({"item": "wood"}))
        .await?
        .to_string();
    check!(
        C,
        wood.contains("wood can't be made on vulcanus; ask your owner to bring it"),
        "wood on Vulcanus: {wood}"
    );

    // Picked up here, and the recipes for it can't be run to their end: the pick-up and its words stay.
    for item in ["stone", "sulfur"] {
        let said = tool(&game, "goal", json!({"item": item}))
            .await?
            .to_string();
        check!(
            C,
            said.contains("collected by hand"),
            "{item} on Vulcanus: {said}"
        );
    }

    // Aquilo: steel is found where it is made, not only where ruins drop some.
    land(server, "aquilo").await?;

    // Eggs come only from a spawner, which stands on Nauvis: nothing made of them is made here. Coal is asked for.
    // (The planner itself: a coal goal of Nauvis's still stands, and `goal` would answer with that.)
    let coal = lua(
        server,
        &format!(
            "{REC}local G = mod('goals') local p = G.resolve(G.game_graph(game.forces.player, e.surface, e.position), 'coal', 1, {{supplied = {{}}}}) \
             local out = {{}} for _, b in ipairs(p.blockers) do out[#out + 1] = b.code .. ': ' .. b.text end local a = p.ask_owner if a then out[#out + 1] = 'ask ' .. a.item .. ' ' .. a.count end rcon.print(table.concat(out, '; '))"
        ),
    )
    .await?;
    check!(
        C,
        coal.contains("coal can't be made on aquilo; ask your owner to bring it"),
        "coal on Aquilo: {coal}"
    );
    check!(
        C,
        coal.contains("; ask coal "),
        "no ask_owner for coal: {coal}"
    );
    // (Some is in the pack: that comes first, and the rest is a note of the reply. Put there: what the engineer happened to
    // have fetched by now varied from run to run, and with none the reply is the note alone.)
    lua(
        server,
        "storage.engineers[0].entity.insert{name = 'coal', count = 5} rcon.print(1)",
    )
    .await?;
    let r = game.tool("find", json!({"name": "coal"})).await?;
    check!(
        C,
        r.result["held"]
            .as_str()
            .is_some_and(|h| h.contains("coal in your pack"))
            && r.result["note"].as_str().is_some_and(
                |n| n.contains("coal can't be made on aquilo; ask your owner to bring it")
            ),
        "find coal on Aquilo: {} {}",
        r.result,
        r.error
    );

    // What is put together asks for its parts, though ruins of another planet drop it: brought, those get it built here.
    for item in ["iron-gear-wheel", "arithmetic-combinator", "jelly"] {
        let why = lua(
            server,
            &format!(
                "{REC}local G, s = mod('goals'), e.surface \
                 local p = G.resolve(G.game_graph(game.forces.player, s, {{x = 0, y = 0}}), '{item}', 1, {{supplied = {{}}}}) \
                 local out = {{}} for _, b in ipairs(p.blockers) do out[#out + 1] = b.code .. ': ' .. b.text end rcon.print(table.concat(out, '; '))"
            ),
        )
        .await?;
        check!(
            C,
            why.contains("NEEDS_IMPORT: needs ") && !why.contains(&format!("{item} can't be made")),
            "{item} on Aquilo: {why}"
        );
    }

    let r = game.tool("find", json!({"name": "steel-plate"})).await?;
    check!(
        C,
        !r.ok && r.error.contains("found on") && r.error.contains("nauvis"),
        "steel from Aquilo: {} {}",
        r.result,
        r.error
    );

    let ice = tool(&game, "goal", json!({"item": "ice"}))
        .await?
        .to_string();
    check!(C, ice.contains("collected by hand"), "ice on Aquilo: {ice}");

    // Fulgora: gears come out of recycling scrap, and there is no coal to explore for.
    land(server, "fulgora").await?;
    let gears = tool(&game, "goal", json!({"item": "iron-gear-wheel"}))
        .await?
        .to_string();
    check!(
        C,
        !gears.contains("collected by hand") && !gears.contains("nothing here makes it"),
        "gears on Fulgora: {gears}"
    );
    // No crusher works here: its recipes don't "make it here".
    for name in ["iron-ore", "coal"] {
        let r = game.tool("find", json!({"name": name})).await?;
        check!(
            C,
            !r.result.to_string().contains("asteroid") && !r.error.contains("asteroid"),
            "{name} on Fulgora: {} {}",
            r.result,
            r.error
        );
    }
    // What scrap gives and no ground has says so; what nothing here makes is asked for.
    let r = game.tool("find", json!({"name": "iron-ore"})).await?;
    check!(
        C,
        !r.ok
            && r.error.contains("no iron-ore in its ground")
            && !r.error.contains("explore further"),
        "iron-ore on Fulgora: {} {}",
        r.result,
        r.error
    );
    let r = game.tool("find", json!({"name": "coal"})).await?;
    check!(
        C,
        r.result["note"].as_str().is_some_and(|n| n
            .contains("coal can't be made on fulgora; ask your owner to bring it")
            && !n.contains("explore further")),
        "coal on Fulgora: {} {}",
        r.result,
        r.error
    );
    Ok(())
}

/// The engineer on `planet`, charted round.
async fn land(server: &Server, planet: &str) -> R<()> {
    lua(
        server,
        &format!(
            "{REC}local s = game.planets['{planet}'].surface or game.planets['{planet}'].create_surface() s.request_to_generate_chunks({{0, 0}}, 6) \
             s.force_generate_chunk_requests() mod('goals').list(0) e.teleport(s.find_non_colliding_position('character', {{0, 0}}, 200, 1), s) \
             e.force.chart(s, {{{{-200, -200}}, {{200, 200}}}}) rcon.print(1)"
        ),
    )
    .await?;
    Ok(())
}

/// A goal with a recipe at a bus hangs from it (it was built off the bus, and said goals can't use belts).
async fn bus(server: &Server) -> R<()> {
    lua(
        server,
        &format!(
            "{REC}local s, f = e.surface, e.force settings.global['ai-engineer-use-force-production'] = {{value = true}} \
             local function make(n, x, y, more) local t = {{name = n, position = {{x, y}}, force = f}} for k, v in pairs(more or {{}}) do t[k] = v end return assert(s.create_entity(t), n) end \
             for _, o in pairs(s.find_entities_filtered{{area = {{{{-45, 58}}, {{45, 90}}}}}}) do if o.type ~= 'character' then o.destroy() end end \
             local tiles = {{}} for x = -45, 45 do for y = 58, 90 do tiles[#tiles + 1] = {{name = 'grass-1', position = {{x, y}}}} end end s.set_tiles(tiles) \
             for y, item in pairs({{[70] = 'iron-plate', [72] = 'copper-plate'}}) do \
               local c = make('infinity-chest', -40.5, y + 0.5) c.set_infinity_container_filter(1, {{name = item, count = 100, mode = 'at-least', index = 1}}) \
               make('loader-1x1', -39.5, y + 0.5, {{direction = defines.direction.east, type = 'output'}}) \
               for x = -39, 39 do make('transport-belt', x + 0.5, y + 0.5, {{direction = defines.direction.east}}) end end rcon.print(1)"
        ),
    )
    .await?;
    tokio::time::sleep(Duration::from_secs(20)).await;
    let game = server.game("test-app");
    let pipe: Value = tool(
        &game,
        "goal",
        json!({"item": "pipe", "x": 0, "y": 71, "recipe": "pipe"}),
    )
    .await?;
    let said = pipe.to_string();
    check!(
        C,
        said.contains("from the bus's lines") && !said.contains("from a belt"),
        "a recipe at a bus: {said}"
    );
    Ok(())
}
