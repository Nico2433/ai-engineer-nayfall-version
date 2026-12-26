//! What cuts an order short or stands in its way: a follow, a step that takes long, a tree out of reach, a stop from the chat, a death,
//! another planet or surface, and the engineer's own craft holding what the order lacks.
use super::*;
use crate::suites::util::tick;

/// Ore, coal and stone near, drills and furnaces in the pack: what an order for more plates than are mined by hand starts on.
const PATCHES: &str = "for x = 20, 30 do for y = 20, 30 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} \
    s.create_entity{name = 'coal', position = {x + 14.5, y + 0.5}, amount = 5000} s.create_entity{name = 'stone', position = {x + 0.5, y - 20.5}, amount = 5000} end end \
    e.insert{name = 'burner-mining-drill', count = 5} e.insert{name = 'stone-furnace', count = 5} e.insert{name = 'coal', count = 50} e.insert{name = 'wood', count = 40} game.speed = 5";

pub(super) async fn drills_while_following(server: &Server, feed: &mut Feed) -> R<()> {
    for arming in [false, true] {
        scene(server, PATCHES).await?;
        if arming {
            run(server, "local c = put('steel-chest', -40.5, 0.5) c.insert{name = 'submachine-gun', count = 1} \
                mod('tools').run(0, 'memory', {action = 'chest', x = -40.5, y = 0.5, role = 'kit'}) rcon.print('ok')")
            .await?;
            call(feed, "defense", json!({"action": "arm"})).await?;
        }
        call(feed, "follow_me", json!({"engineer": "Zed"})).await?;
        wait_ticks(server, 30).await?;
        let r = feed
            .game
            .tool(
                "give",
                json!({"engineer": "Zed", "item": "iron-plate", "count": 100}),
            )
            .await?;
        check!(
            "tasks/drills-say-follow-ends",
            !r.ok
                && r.error.contains("building the drills")
                && r.error.contains("stop following Zed"),
            "arming {arming}: the order says it stops following: {}",
            r.error
        );
        server
            .until(
                &format!("a drill to be built (arming {arming})"),
                45.0,
                async || {
                    let n = run(
                        server,
                        "rcon.print(s.count_entities_filtered{name = 'burner-mining-drill'})",
                    )
                    .await?;
                    Ok((n != "0").then_some(()))
                },
            )
            .await?;
    }
    Ok(())
}

pub(super) async fn long_mine_step(server: &Server, feed: &mut Feed) -> R<()> {
    // (A slow pickaxe: the wood asked for takes over three minutes.)
    scene(
        server,
        "f.manual_mining_speed_modifier = 0 e.character_mining_speed_modifier = -0.8 \
         for i = 0, 59 do s.create_entity{name = 'tree-01', position = {3.5 + (i % 10) * 2, -6.5 + math.floor(i / 10) * 2}} end game.speed = 60",
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "steps",
        json!({"steps": [{"action": "mine", "name": "wood", "count": 160}]}),
    )
    .await?;
    let began = tick(server).await?;
    let r = next(server, feed, from, "a mine step of over three minutes").await?;
    let took = tick(server).await? - began;
    check!(
        "tasks/long-step",
        r["kind"] == "job_done" && took > 3 * 60 * 60,
        "a step that gets on is not cut at three minutes: {took} ticks, {r}"
    );
    run(
        server,
        "e.character_mining_speed_modifier = 0 rcon.print('ok')",
    )
    .await?;
    Ok(())
}

/// A tree on an islet (the nearest), three on open ground, teleporting off.
const ISLAND: &str = "local tiles = {} for x = -3, 3 do for y = -3, 3 do if math.max(math.abs(x), math.abs(y)) >= 2 then \
    tiles[#tiles + 1] = {name = 'deepwater', position = {12 + x, y}} end end end s.set_tiles(tiles) \
    local trees = {} for _, p in ipairs({{12.5, 0.5}, {0.5, 16.5}, {4.5, 19.5}, {-4.5, 19.5}}) do trees[#trees + 1] = s.create_entity{name = 'tree-01', position = p} end \
    settings.global['ai-engineer-teleport-when-stuck'] = {value = false} game.speed = 5";

pub(super) async fn out_of_reach(server: &Server, feed: &mut Feed) -> R<()> {
    scene(server, ISLAND).await?;
    let from = mark(feed).await?;
    call(feed, "mine", json!({"name": "tree-01", "count": 8})).await?;
    let r = next(server, feed, from, "the wood round the islet").await?;
    check!(
        "tasks/mine-passes-over",
        r["kind"] == "job_done"
            && r["data"]["result"]["note"]
                .to_string()
                .contains("out of reach"),
        "one tree out of reach is passed over, saying why: {r}"
    );
    scene(
        server,
        &format!("{ISLAND} for _, t in ipairs(trees) do t.order_deconstruction(f) end"),
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "deconstruct",
        json!({"action": "clear", "x": 2, "y": 8, "radius": 18}),
    )
    .await?;
    let r = next(server, feed, from, "the clearing round the islet").await?;
    let res = &r["data"]["result"];
    check!(
        "tasks/clear-passes-over",
        r["kind"] == "job_done"
            && res["total"] == json!(3)
            && res["left"] == json!(1)
            && res["skipped"].to_string().contains("walk"),
        "clear takes the rest and says why one stands: {r}"
    );
    Ok(())
}

pub(super) async fn chat_stop(server: &Server, feed: &mut Feed) -> R<()> {
    scene(server, "").await?;
    call(feed, "walk_to", json!({"x": 50, "y": 0})).await?;
    queue(
        feed,
        json!({"tool": "walk_to", "args": {"x": 5, "y": 5}, "title": "after the chat"}),
    )
    .await?;
    let said = run(
        server,
        "mod('bridge_chat').player_says({index = 0, name = 'Owner', force = f, surface = s, valid = true, connected = true, print = function() end}, 'stop') \
         rcon.print(tostring(rec.job == nil))",
    )
    .await?;
    let q = queue(feed, json!({"action": "list"})).await?;
    check!(
        "tasks/chat-stop-pauses",
        said == "true"
            && q["paused"] == json!(true)
            && status_of(&q, "after the chat")? == json!("queued"),
        "the chat's stop with a task waiting: {said} {q}"
    );
    Ok(())
}

/// A new body after a death: a test engineer has no player to bring it back (the corpse suite does the same).
async fn respawned(feed: &Feed) -> R<()> {
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    Ok(())
}

pub(super) async fn killed_in_an_escape(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        "for x = -3, 3 do for y = -3, 3 do if math.max(math.abs(x), math.abs(y)) == 3 then mod('core.built').add(rec, put('stone-wall', x + 0.5, y + 0.5)) end end end",
    )
    .await?;
    let from = mark(feed).await?;
    call(feed, "walk_to", json!({"x": 30, "y": 0})).await?;
    server
        .until("a wall to come down", 45.0, async || {
            let n = run(
                server,
                "rcon.print(s.count_entities_filtered{name = 'stone-wall'})",
            )
            .await?;
            Ok((n != "24").then_some(()))
        })
        .await?;
    run(server, "game.speed = 10 e.die() rcon.print('ok')").await?;
    let r = next(server, feed, from, "the walk to end with the death").await?;
    let spots = run(
        server,
        "rcon.print(s.count_entities_filtered{name = 'stone-wall'} + s.count_entities_filtered{ghost_name = 'stone-wall'})",
    )
    .await?;
    respawned(feed).await?;
    check!(
        "tasks/escape-death",
        spots == "24"
            && r["data"]["reason"]
                .as_str()
                .unwrap_or("")
                .contains("stone-wall"),
        "the wall it had down goes back or stays marked, and is named: {spots} {r}"
    );
    Ok(())
}

pub(super) async fn killed_with_a_task_waiting(server: &Server, feed: &mut Feed) -> R<()> {
    scene(server, "").await?;
    let from = mark(feed).await?;
    call(feed, "walk_to", json!({"x": 60, "y": 0})).await?;
    queue(
        feed,
        json!({"tool": "walk_to", "args": {"x": 5, "y": 5}, "title": "after the death"}),
    )
    .await?;
    run(server, "game.speed = 10 e.die() rcon.print('ok')").await?;
    next(server, feed, from, "the walk to end with the death").await?;
    respawned(feed).await?;
    wait_ticks(server, 120).await?;
    feed.poll().await?;
    let q = queue(feed, json!({"action": "list"})).await?;
    check!(
        "tasks/death-pauses",
        q["paused"] == json!(true)
            && status_of(&q, "after the death")? == json!("queued")
            && feed.events[from..].iter().any(|e| e["kind"] == "job_failed"
                && e["data"]["reason"]
                    .as_str()
                    .unwrap_or("")
                    .contains("queue is paused")),
        "a task waiting when it dies waits on, and is said to: {q}"
    );
    Ok(())
}

pub(super) async fn held_for_another_planet(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        "if not game.surfaces.other then game.create_surface('other') end",
    )
    .await?;
    queue(feed, json!({"action": "pause"})).await?;
    queue(
        feed,
        json!({"tool": "walk_to", "args": {"x": 5, "y": 5}, "title": "on nauvis"}),
    )
    .await?;
    let from = mark(feed).await?;
    // (A character can't be teleported across surfaces: a new body there, as a respawn gives.)
    feed.game
        .test_spawn(Some((0.0, 0.0)), Some("other"), None)
        .await?;
    queue(feed, json!({"action": "resume"})).await?;
    wait_ticks(server, 150).await?;
    feed.poll().await?;
    let q = queue(feed, json!({"action": "list"})).await?;
    // (Back again for the scenes after it, before anything can fail.)
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let said: Vec<&Value> = feed.events[from..]
        .iter()
        .filter(|e| e["kind"] == "queue_waiting")
        .collect();
    check!(
        "tasks/held-is-said",
        said.len() == 1
            && said[0]["data"]["note"]
                .as_str()
                .unwrap_or("")
                .contains("waits until I'm on nauvis"),
        "a task held for another planet is said, once: {said:?}"
    );
    check!(
        "tasks/held-status",
        tasks_of(&q)?
            .iter()
            .any(|t| t["title"] == "on nauvis" && t["on"] == "nauvis" && t["status"] == "queued"),
        "and the queue shows what it waits for: {q}"
    );
    Ok(())
}

/// Moved to another surface in the middle of a job (another mod's portal does it so).
const AWAY: &str = "local other = game.surfaces.other rcon.print(tostring(e.teleport({0, 0}, other) and e.surface == other))";

pub(super) async fn moved_to_another_surface(server: &Server, feed: &mut Feed) -> R<()> {
    let count = "rcon.print(game.surfaces[1].count_entities_filtered{name = 'stone-furnace'})";
    scene(
        server,
        "if not game.surfaces.other then game.create_surface('other') end \
         for i = 0, 11 do s.create_entity{name = 'entity-ghost', inner_name = 'stone-furnace', position = {4 + 3 * i, 0}, force = f} end \
         e.insert{name = 'stone-furnace', count = 12} game.speed = 1",
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "build_ghosts",
        json!({"x": 20, "y": 0, "radius": 32, "by_hand": true}),
    )
    .await?;
    server
        .until("two furnaces to be built", 45.0, async || {
            let n = run(server, count).await?;
            Ok((n != "0" && n != "1").then_some(()))
        })
        .await?;
    let moved = run(server, AWAY).await?;
    check!(
        "tasks/moved",
        moved == "true",
        "the scene moves it: {moved}"
    );
    let built = run(server, count).await?;
    let r = next(server, feed, from, "the ghost job to end elsewhere").await?;
    let after = run(server, count).await?;
    // Back again for the scenes after it.
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    check!(
        "tasks/surface-ends",
        r["kind"] == "job_failed"
            && r["data"]["reason"]
                .as_str()
                .unwrap_or("")
                .contains("on other")
            && built == after,
        "a job doesn't go on from another surface: {built} then {after} furnaces, {r}"
    );
    Ok(())
}

/// The kit's own magazines started on purpose, taking 20 of `plates`.
fn kit_crafting(plates: u32) -> String {
    format!(
        "local c = put('wooden-chest', 6.5, 0.5) e.get_inventory(defines.inventory.character_armor).insert{{name = 'heavy-armor'}} \
         e.insert{{name = 'iron-plate', count = {plates}}} game.speed = 1 \
         local CR = mod('crew.crafts') assert(CR.order(rec, {{recipe = 'firearm-magazine', count = 5, by = 'kit', quiet = true}}), 'no kit craft')"
    )
}

const MAGAZINES: &str = "local q = e.crafting_queue_size > 0 and e.crafting_queue[1] \
    rcon.print((q and q.recipe or '-') .. ' ' .. (q and q.count or 0))";

/// The standing kit's own pass, asked as it asks: ten magazines of the plates for the pistol.
const KIT_ARMS: &str = "e.get_inventory(defines.inventory.character_armor).insert{name = 'heavy-armor'} \
    e.get_inventory(defines.inventory.character_guns).insert{name = 'pistol'} e.insert{name = 'iron-plate', count = 70} game.speed = 1 \
    mod('combat.defense').arm(rec, {surplus = true, quiet = true, unread = true})";

pub(super) async fn kit_magazines(server: &Server, feed: &mut Feed) -> R<()> {
    scene(server, KIT_ARMS).await?;
    let running = run(server, MAGAZINES).await?;
    let r = feed
        .game
        .tool("craft", json!({"recipe": "iron-gear-wheel", "count": 30}))
        .await?;
    check!(
        "tasks/kit-arm-gives-way",
        running == "firearm-magazine 10" && r.ok && r.result["crafting"] == json!(30),
        "the kit's own magazines give way to an order: {running}, {} {}",
        r.result,
        r.error
    );
    // With a biter about they are survival, and stay.
    scene(
        server,
        &format!("s.create_entity{{name = 'small-biter', position = {{30, 0}}, force = 'enemy'}}.disabled_by_script = true {KIT_ARMS}"),
    )
    .await?;
    let r = feed
        .game
        .tool("craft", json!({"recipe": "iron-gear-wheel", "count": 30}))
        .await?;
    let running = run(server, MAGAZINES).await?;
    check!(
        "tasks/kit-arm-under-attack",
        running == "firearm-magazine 10" && r.result["crafting"] != json!(30),
        "under attack they stay: {running}, {} {}",
        r.result,
        r.error
    );
    Ok(())
}

pub(super) async fn kit_gives_way(server: &Server, feed: &mut Feed) -> R<()> {
    scene(server, &kit_crafting(70)).await?;
    let from = mark(feed).await?;
    call(
        feed,
        "insert",
        json!({"x": 6, "y": 0, "item": "iron-gear-wheel", "count": 30}),
    )
    .await?;
    let r = next(server, feed, from, "the gears the kit's plates make").await?;
    let in_chest = run(
        server,
        "rcon.print(s.find_entity('wooden-chest', {6.5, 0.5}).get_item_count('iron-gear-wheel'))",
    )
    .await?;
    check!(
        "tasks/kit-gives-way",
        r["kind"] == "job_done" && in_chest == "30",
        "the plates the kit's craft holds go to the order: {in_chest} {r}"
    );
    server
        .until(
            "the kit's magazines to be made after it",
            30.0,
            async || {
                let n = run(server, "rcon.print(e.get_item_count('firearm-magazine'))").await?;
                Ok((n != "0").then_some(()))
            },
        )
        .await?;

    // Giving way wouldn't be enough: refused as before, the kit's craft left alone.
    scene(server, &kit_crafting(50)).await?;
    let r = feed
        .game
        .tool(
            "insert",
            json!({"x": 6, "y": 0, "item": "iron-gear-wheel", "count": 30}),
        )
        .await?;
    let running = run(server, MAGAZINES).await?;
    check!(
        "tasks/kit-stays",
        !r.ok && r.error.contains("iron-plate") && running == "firearm-magazine 5",
        "still short, the kit's craft goes on: {running} {}",
        r.error
    );
    // The craft tool has it too.
    scene(server, &kit_crafting(70)).await?;
    let r = call(
        feed,
        "craft",
        json!({"recipe": "iron-gear-wheel", "count": 30}),
    )
    .await?;
    check!(
        "tasks/kit-gives-way-craft",
        r["crafting"] == json!(30),
        "craft gets all 30: {r}"
    );
    // And the two that build: a chest of 8 plates, all 20 held by the kit's craft.
    // (The base is looked through first: a slow hand, so the kit's craft is still at it then.)
    let ghost = "e.character_crafting_speed_modifier = -0.9 s.create_entity{name = 'entity-ghost', inner_name = 'iron-chest', position = {3.5, 3.5}, force = f}";
    for (tool, args, more) in [
        (
            "place",
            json!({"item": "iron-chest", "x": 3.5, "y": 3.5}),
            "",
        ),
        (
            "build_ghosts",
            json!({"x": 3, "y": 3, "radius": 8, "by_hand": true}),
            ghost,
        ),
    ] {
        scene(server, &format!("{} {more}", kit_crafting(20))).await?;
        let from = mark(feed).await?;
        call(feed, tool, args).await?;
        let r = next(server, feed, from, "the chest built of the kit's plates").await?;
        let built = run(
            server,
            "rcon.print(s.count_entities_filtered{name = 'iron-chest'})",
        )
        .await?;
        check!(
            "tasks/kit-gives-way-build",
            r["kind"] == "job_done" && built == "1",
            "{tool} gets the plates: {built} {r}"
        );
    }
    Ok(())
}

/// A second surface with flat ground round the middle.
const OTHER: &str = "local o = game.surfaces.other or game.create_surface('other') o.request_to_generate_chunks({0, 0}, 3) o.force_generate_chunk_requests() \
    for _, x in pairs(o.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x.valid and x.type ~= 'character' then x.destroy() end end \
    local tiles = {} for x = -40, 40 do for y = -40, 40 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end o.set_tiles(tiles) \
    local z = storage.engineers[3].entity";

pub(super) async fn taken_along(server: &Server, feed: &mut Feed) -> R<()> {
    let at = "rcon.print((rec.job and rec.job.kind or '-') .. ' ' .. e.surface.name)";
    let both = format!("{OTHER} e.teleport({{0, 0}}, o) z.teleport({{30, 0}}, o) rcon.print('ok')");
    // (A third engineer: the second died in an earlier scene.)
    feed.game
        .test_engineer(5, 3, Some("Yan"), Some((6.0, 6.0)))
        .await?;
    scene(
        server,
        "storage.engineers[3].owner = rec.owner storage.engineers[3].entity.teleport({30, 0}, s)",
    )
    .await?;
    call(feed, "follow_me", json!({"engineer": "Yan"})).await?;
    run(server, &both).await?;
    wait_ticks(server, 120).await?;
    let both_go = run(server, at).await?;
    check!(
        "tasks/follow-along",
        both_go == "follow other",
        "it goes on when both are moved: {both_go}"
    );
    // The engineer first, the one it follows two seconds later: and the same for coming.
    let ahead = format!("{OTHER} e.teleport({{0, 0}}, o) rcon.print('ok')");
    let after = format!("{OTHER} z.teleport({{30, 0}}, o) rcon.print('ok')");
    let back = "storage.engineers[3].entity.teleport({30, 0}, s)";
    for tool in ["follow_me", "come_to_me"] {
        feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
        scene(server, back).await?;
        let from = mark(feed).await?;
        call(feed, tool, json!({"engineer": "Yan"})).await?;
        run(server, &ahead).await?;
        wait_ticks(server, 120).await?;
        let waits = run(server, at).await?;
        run(server, &after).await?;
        if tool == "come_to_me" {
            let r = next(
                server,
                feed,
                from,
                "the engineer to come on the other surface",
            )
            .await?;
            check!(
                "tasks/come-first",
                waits == "come other" && r["kind"] == "job_done",
                "it waits for the one it comes to: {waits} {r}"
            );
        } else {
            wait_ticks(server, 120).await?;
            let goes = run(server, at).await?;
            check!(
                "tasks/follow-first",
                waits == "follow other" && goes == "follow other",
                "it waits for the one it follows: {waits} then {goes}"
            );
        }
    }
    // Nobody comes after it: said, and at the limit ended with the reason.
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    scene(server, back).await?;
    let from = mark(feed).await?;
    call(feed, "come_to_me", json!({"engineer": "Yan"})).await?;
    run(server, &format!("{ahead} game.speed = 10")).await?;
    wait_ticks(server, 700).await?;
    feed.poll().await?;
    let said = feed.events[from..]
        .iter()
        .filter(|e| e["kind"] == "follow_waiting")
        .count();
    run(server, "rec.job.away = game.tick - 36000 rcon.print('ok')").await?;
    let r = next(server, feed, from, "the wait to end").await?;
    // (Back again for the scenes after it, before anything can fail.)
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    run(
        server,
        "storage.engineers[3].entity.teleport({6, 6}, s) rcon.print('ok')",
    )
    .await?;
    check!(
        "tasks/wait-ends",
        said == 1
            && r["kind"] == "job_failed"
            && r["data"]["reason"]
                .as_str()
                .unwrap_or("")
                .contains("is on nauvis"),
        "said once, then ended: {said} {r}"
    );
    Ok(())
}

pub(super) async fn killed_at_its_own_work(server: &Server, feed: &mut Feed) -> R<()> {
    scene(server, "").await?;
    let from = mark(feed).await?;
    // (In one command, so that the task is still waiting when it dies.)
    run(
        server,
        "mod('job.jobs').over(rec, 'evade', {kind = 'evade', defense = 'evade', started = game.tick, last_seen = game.tick, describe = 'backing off'}) \
         mod('tools').run(0, 'queue', {tool = 'walk_to', args = {x = 5, y = 5}, title = 'after its own work'}) game.speed = 5 e.die() rcon.print('ok')",
    )
    .await?;
    respawned(feed).await?;
    wait_ticks(server, 300).await?;
    feed.poll().await?;
    let q = queue(feed, json!({"action": "list"})).await?;
    check!(
        "tasks/own-work-death",
        q["paused"] != json!(true)
            && status_of(&q, "after its own work")? == json!("done")
            && !feed.events[from..]
                .iter()
                .any(|e| e.to_string().contains("queue is paused")),
        "nothing of the player's was cut: the queue goes on: {q}"
    );
    Ok(())
}

/// Teleporting off, and nobody standing round.
const NO_WAY: &str = "for _, x in pairs(s.find_entities_filtered{type = 'character'}) do if x ~= e then x.destroy() end end \
    settings.global['ai-engineer-teleport-when-stuck'] = {value = false} game.speed = 10";

/// Thirty trees on an islet, and others behind it that can be walked to.
pub(super) async fn trees_past_water(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        &format!("{NO_WAY} local tiles = {{}} for x = -6, 6 do for y = -6, 6 do if math.max(math.abs(x), math.abs(y)) >= 4 then \
         tiles[#tiles + 1] = {{name = 'deepwater', position = {{20 + x, y}}}} end end end s.set_tiles(tiles) \
         for x = 18, 23 do for y = -2, 2 do s.create_entity{{name = 'tree-01', position = {{x + 0.5, y + 0.5}}}} end end \
         for i = 0, 4 do s.create_entity{{name = 'tree-01', position = {{40.5, i * 2 + 0.5}}}} end"),
    )
    .await?;
    let from = mark(feed).await?;
    call(feed, "mine", json!({"name": "tree-01", "count": 3})).await?;
    let r = next(
        server,
        feed,
        from,
        "the trees behind the islet to be felled",
    )
    .await?;
    let left = run(
        server,
        "rcon.print(s.count_entities_filtered{name = 'tree-01', area = {{36, -4}, {44, 12}}})",
    )
    .await?;
    check!(
        "tasks/mine-past",
        r["kind"] == "job_done"
            && left == "4"
            && r["data"]["result"]["note"]
                .as_str()
                .unwrap_or("")
                .contains("Passed over 1 "),
        "one walk for the islet, then what can be walked to: {left} {r}"
    );
    Ok(())
}

/// An ore patch of a hundred tiles behind a moat.
pub(super) async fn ore_across_water(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        &format!("{NO_WAY} local tiles = {{}} for x = 11, 28 do for y = -9, 8 do if x < 15 or x >= 25 or y < -5 or y >= 5 then \
         tiles[#tiles + 1] = {{name = 'deepwater', position = {{x, y}}}} end end end s.set_tiles(tiles) \
         for x = 15, 24 do for y = -5, 4 do s.create_entity{{name = 'iron-ore', position = {{x + 0.5, y + 0.5}}, amount = 500}} end end"),
    )
    .await?;
    let from = mark(feed).await?;
    call(feed, "mine", json!({"name": "iron-ore", "count": 10})).await?;
    let r = next(
        server,
        feed,
        from,
        "the patch across the water to be given up",
    )
    .await?;
    let why = r["data"]["reason"].as_str().unwrap_or("");
    check!(
        "tasks/mine-gives-up",
        r["kind"] == "job_failed" && why.contains("by the 1 spot(s)"),
        "two walks, not tile after tile: {r}"
    );
    Ok(())
}
