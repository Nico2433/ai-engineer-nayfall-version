//! What the engineer does with its hands, and what it says of it: stop and the queue, a second order behind the arming, a craft that
//! can't come out, a big insert, things somebody else took, marked things with something in them, ghosts that went, a person who died.
//! Every scene runs and every one that fails is reported.
use super::*;
use crate::suites::util::tick;
use std::cell::RefCell;

const HERE: &str = "local rec = storage.engineers[0] local e, s, f = rec.entity, game.surfaces[1], game.forces.player \
    local function put(n, x, y) local m = s.create_entity{name = n, position = {x, y}, force = f} assert(m, n) return m end ";

/// Nothing to do, nothing queued, nothing held and an empty field.
const CLEAN: &str = "local run, CR = mod('tools').run, mod('job.crafts') pcall(run, 0, 'queue', {action = 'clear'}) \
    pcall(run, 0, 'stop', {crafting = true}) CR.resume(rec) CR.reset(rec) rec.starter, rec.held_order, rec.job, rec.defense = nil, nil, nil, nil \
    pcall(run, 0, 'queue', {action = 'resume'}) rec.memory, rec.own_view = nil, nil game.speed = 1 \
    settings.global['ai-engineer-use-force-production'] = {value = false} \
    settings.global['ai-engineer-teleport-when-stuck'] = {value = true} e.character_crafting_speed_modifier = 0 \
    for _, x in pairs(s.find_entities_filtered{area = {{-70, -70}, {70, 70}}}) do if x.valid and x.type ~= 'character' then x.destroy() end end \
    local tiles = {} for _, t in pairs(s.find_tiles_filtered{area = {{-70, -70}, {70, 70}}, name = 'deepwater'}) do tiles[#tiles + 1] = {name = 'grass-1', position = t.position} end s.set_tiles(tiles) \
    e.teleport({0, 0}) e.health = e.max_health for _, i in ipairs({'character_main', 'character_guns', 'character_ammo', 'character_armor'}) do \
    e.get_inventory(defines.inventory[i]).clear() end";

async fn run(server: &Server, code: &str) -> R<String> {
    Ok(server
        .mod_lua(&format!("{HERE} {code}"))
        .await?
        .trim()
        .to_string())
}

async fn scene(server: &Server, setup: &str) -> R<()> {
    let said = run(server, &format!("{CLEAN} {setup} rcon.print('ok')")).await?;
    check_eq!("tasks/hands-setup", said, "ok", "{setup}");
    Ok(())
}

async fn call(feed: &Feed, tool: &str, args: Value) -> R<Value> {
    let r = feed.game.tool(tool, args.clone()).await?;
    check!("tasks/hands-tool", r.ok, "{tool} {args}: {}", r.error);
    Ok(r.result)
}

/// The first job_done or job_failed after event number `from` whose data `of` takes.
async fn ended(
    server: &Server,
    feed: &mut Feed,
    from: usize,
    what: &str,
    of: impl Fn(&Value) -> bool,
) -> R<Value> {
    let found = |f: &Feed| {
        f.events[from..]
            .iter()
            .find(|e| (e["kind"] == "job_done" || e["kind"] == "job_failed") && of(e))
            .cloned()
    };
    feed.until(server, what, 45.0, |f| found(f).is_some())
        .await?;
    Ok(found(feed).unwrap_or(Value::Null))
}

async fn next(server: &Server, feed: &mut Feed, from: usize, what: &str) -> R<Value> {
    ended(server, feed, from, what, |_| true).await
}

async fn mark(feed: &mut Feed) -> R<usize> {
    feed.poll().await?;
    Ok(feed.events.len())
}

async fn stop_pauses(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "tasks/stop-direct-pauses";
    scene(
        server,
        "f.research_all_technologies() e.insert{name = 'iron-plate', count = 400} e.insert{name = 'copper-plate', count = 100}",
    )
    .await?;
    call(
        feed,
        "steps",
        json!({"steps": [{"action": "place", "item": "iron-chest", "x": 8.5, "y": 0.5},
            {"action": "place", "item": "assembling-machine-1", "x": 12.5, "y": 0.5}]}),
    )
    .await?;
    let from = mark(feed).await?;
    queue(
        feed,
        json!({"tool": "walk_to", "args": {"x": 5, "y": 5}, "title": "waiting"}),
    )
    .await?;
    call(feed, "stop", json!({})).await?;
    wait_ticks(server, 120).await?;
    feed.poll().await?;
    let q = queue(feed, json!({"action": "list"})).await?;
    check!(
        case,
        q["paused"] == json!(true)
            && status_of(&q, "waiting")? == json!("queued")
            && !feed.events[from..]
                .iter()
                .any(|e| e["kind"] == "task_started"),
        "a direct job stopped, a task waiting: the queue is paused and nothing of it starts: {q}"
    );
    // A newer order replacing an older one is no stop.
    queue(feed, json!({"action": "clear"})).await?;
    queue(feed, json!({"action": "resume"})).await?;
    call(feed, "walk_to", json!({"x": 40, "y": 0})).await?;
    queue(
        feed,
        json!({"tool": "walk_to", "args": {"x": 5, "y": 5}, "title": "after"}),
    )
    .await?;
    call(feed, "walk_to", json!({"x": -40, "y": 0})).await?;
    let q = queue(feed, json!({"action": "list"})).await?;
    check!(
        "tasks/replaced-doesnt-pause",
        q["paused"] != json!(true),
        "a cancel by a newer order leaves the queue running: {q}"
    );
    Ok(())
}

async fn full_pack_place(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        "e.insert{name = 'iron-plate', count = 100} local inv = e.get_main_inventory() \
         for i = 1, #inv do if not inv[i].valid_for_read then inv[i].set_stack{name = 'wooden-chest', count = 1} end end game.speed = 30",
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "place",
        json!({"item": "iron-chest", "x": 5.5, "y": 5.5}),
    )
    .await?;
    let r = next(server, feed, from, "the place to give up on its craft").await?;
    check!(
        "tasks/place-full-pack",
        r["kind"] == "job_failed"
            && r["data"]["reason"]
                .as_str()
                .unwrap_or("")
                .contains("no room in my inventory for iron-chest"),
        "a craft that can't come out ends the job, saying why: {r}"
    );
    let said = run(
        server,
        "rcon.print(mod('core.handcraft').about(-0.0001) .. ' / ' .. mod('core.handcraft').about(0))",
    )
    .await?;
    check!(
        "tasks/no-minus-zero",
        !said.contains("-0") && !said.contains(" 0 s"),
        "no time left is never '-0 s': {said}"
    );
    Ok(())
}

async fn insert_batches(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        "local a = put('steel-chest', -8.5, 0.5) a.insert{name = 'iron-plate', count = 1000} mod('core.built').add(rec, a) put('steel-chest', 8.5, 0.5)",
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "insert",
        json!({"x": 8.5, "y": 0.5, "item": "iron-plate", "count": 500}),
    )
    .await?;
    let r = next(server, feed, from, "the insert of 500").await?;
    let res = &r["data"]["result"];
    check!(
        "tasks/insert-all-of-it",
        res["inserted"] == json!(500) && res["from_base"]["taken"] == json!(500),
        "500 asked of its chest's 1000: all go in, and are counted as from the base: {r}"
    );
    scene(
        server,
        "local a = put('steel-chest', -8.5, 0.5) a.insert{name = 'iron-plate', count = 300} mod('core.built').add(rec, a) put('steel-chest', 8.5, 0.5)",
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "insert",
        json!({"x": 8.5, "y": 0.5, "item": "iron-plate", "count": 500}),
    )
    .await?;
    let r = next(server, feed, from, "the insert that runs short").await?;
    let res = &r["data"]["result"];
    let note = res["note"].as_str().unwrap_or("");
    check!(
        "tasks/insert-says-why",
        res["inserted"] == json!(300)
            && note.contains("Only 300 of the 500")
            && note.contains("can't make it here"),
        "what there is goes in and the reason it stopped is the true one: {r}"
    );
    Ok(())
}

async fn arm_follow_come(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        "local c = put('steel-chest', -30.5, 0.5) c.insert{name = 'submachine-gun', count = 1} c.insert{name = 'piercing-rounds-magazine', count = 100} \
         mod('tools').run(0, 'memory', {action = 'chest', x = -30.5, y = 0.5, role = 'kit'}) game.speed = 5",
    )
    .await?;
    let from = mark(feed).await?;
    call(feed, "defense", json!({"action": "arm"})).await?;
    call(feed, "follow_me", json!({"engineer": "Zed"})).await?;
    let came = call(feed, "come_to_me", json!({"engineer": "Zed"})).await?;
    check!(
        "tasks/arming-kept",
        came["after"].is_string() && came["replaced"].as_str().unwrap_or("").contains("follow"),
        "the newer order takes the waiting one's place behind the arming: {came}"
    );
    let r = ended(server, feed, from, "to come once armed", |e| {
        e["data"]["result"]["came_to"] == "Zed"
    })
    .await?;
    let guns = run(
        server,
        "rcon.print(e.get_inventory(defines.inventory.character_guns).get_item_count('submachine-gun'))",
    )
    .await?;
    check_eq!("tasks/armed-then-came", guns, "1", "{r}");
    Ok(())
}

async fn taken_by_others(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        "local P = mod('production.parts') local was = P.taken storage.t_taken = 0 P.taken = function(...) storage.t_taken = storage.t_taken + 1 return was(...) end \
         put('iron-chest', 10.5, 0.5)",
    )
    .await?;
    let from = mark(feed).await?;
    call(feed, "pick_up", json!({"x": 10.5, "y": 0.5, "force": true})).await?;
    let r = next(server, feed, from, "the chest to be picked up").await?;
    check!(
        "tasks/picked-up",
        r["data"]["result"]["picked_up"] == "iron-chest",
        "what it mined is picked up: {r}"
    );

    scene(server, "storage.t_taken = 0 put('iron-chest', 40.5, 0.5)").await?;
    let from = mark(feed).await?;
    call(feed, "pick_up", json!({"x": 40.5, "y": 0.5, "force": true})).await?;
    wait_ticks(server, 40).await?;
    run(
        server,
        "s.find_entity('iron-chest', {40.5, 0.5}).destroy() rcon.print('ok')",
    )
    .await?;
    let r = next(server, feed, from, "the pickup of a chest that went").await?;
    check!(
        "tasks/pickup-gone",
        r["kind"] == "job_failed"
            && r["data"]["reason"]
                .as_str()
                .unwrap_or("")
                .contains("gone before"),
        "what somebody else took isn't told as picked up: {r}"
    );

    scene(
        server,
        "put('iron-chest', 40.5, 0.5).order_deconstruction(f)",
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "deconstruct",
        json!({"action": "clear", "x": 40, "y": 0, "radius": 5}),
    )
    .await?;
    wait_ticks(server, 40).await?;
    run(
        server,
        "s.find_entity('iron-chest', {40.5, 0.5}).destroy() rcon.print('ok')",
    )
    .await?;
    let r = next(server, feed, from, "the clearing of a chest that went").await?;
    let res = &r["data"]["result"];
    check!(
        "tasks/clear-gone",
        res["total"] == json!(0) && res["skipped"].to_string().contains("gone before"),
        "nor counted as taken down: {r}"
    );
    check_eq!(
        "tasks/gone-isnt-taken-out",
        run(server, "rcon.print(storage.t_taken)").await?,
        "0",
        "a part that was destroyed isn't noted as taken out on order"
    );
    Ok(())
}

async fn marked_with_things(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        "local a = put('iron-chest', 5.5, 0.5) a.insert{name = 'iron-plate', count = 10} put('iron-chest', 7.5, 0.5) \
         local m = put('stone-furnace', 10, 0) m.get_fuel_inventory().insert{name = 'coal', count = 5} \
         for _, x in ipairs({a, s.find_entity('iron-chest', {7.5, 0.5}), m}) do x.order_deconstruction(f) end \
         s.create_entity{name = 'tree-01', position = {5.5, 5.5}}.order_deconstruction(f)",
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "deconstruct",
        json!({"action": "clear", "x": 8, "y": 3, "radius": 8}),
    )
    .await?;
    let r = next(server, feed, from, "the marked things to be taken down").await?;
    let res = &r["data"]["result"];
    let held = run(
        server,
        "rcon.print(e.get_item_count('iron-plate') .. ' ' .. e.get_item_count('coal'))",
    )
    .await?;
    check!(
        "tasks/clear-filled",
        res["total"] == json!(4)
            && res["left"].is_null()
            && res["skipped"].is_null()
            && held == "10 5",
        "an order to clear takes the marked things with what is in them: {r}, holding {held}"
    );
    Ok(())
}

async fn ghosts_that_went(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        "e.insert{name = 'iron-chest', count = 10} for i = 0, 3 do s.create_entity{name = 'entity-ghost', inner_name = 'iron-chest', position = {30.5, i * 2 + 0.5}, force = f} end",
    )
    .await?;
    let from = mark(feed).await?;
    call(feed, "build_ghosts", json!({"x": 30, "y": 3, "radius": 10})).await?;
    wait_ticks(server, 30).await?;
    run(
        server,
        "local function ghost(y) return s.find_entities_filtered{ghost_name = 'iron-chest', position = {30.5, y}, radius = 0.4}[1] end \
         ghost(0.5).destroy() ghost(2.5).revive() rcon.print('ok')",
    )
    .await?;
    let r = next(server, feed, from, "the ghosts to be built").await?;
    let res = &r["data"]["result"];
    let one = json!([{"name": "iron-chest", "count": 1}]);
    check!(
        "tasks/ghosts-others",
        res["built"] == json!([{"name": "iron-chest", "count": 2}])
            && res["built_by_others"] == one
            && res["removed_before"] == one
            && res["built_by_robots"].is_null(),
        "somebody else built one, another was taken away, and no robot did a thing: {r}"
    );
    // Robots that do build one while it walks are told as robots.
    scene(
        server,
        "e.insert{name = 'iron-chest', count = 4} put('roboport', 50, 20).insert{name = 'construction-robot', count = 5} \
         put('electric-energy-interface', 47, 20) put('substation', 47, 17) put('storage-chest', 53.5, 20.5).insert{name = 'iron-chest', count = 5} \
         for i = 0, 1 do s.create_entity{name = 'entity-ghost', inner_name = 'iron-chest', position = {50.5, i * 2 + 30.5}, force = f} end \
         e.teleport({-60, -60}) game.speed = 3",
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "build_ghosts",
        json!({"x": 51, "y": 31, "radius": 8, "by_hand": true}),
    )
    .await?;
    let r = next(server, feed, from, "the robots to build them first").await?;
    check!(
        "tasks/ghosts-robots",
        r["data"]["result"]["built_by_robots"] == json!([{"name": "iron-chest", "count": 2}])
            && r["data"]["result"]["built_by_others"].is_null(),
        "what a robot built is the robots': {r}"
    );
    Ok(())
}

async fn give_to_the_dead(server: &Server, feed: &mut Feed) -> R<()> {
    scene(
        server,
        "for i = 0, 5 do s.create_entity{name = 'tree-01', position = {20.5 + i * 3, 0.5}} end",
    )
    .await?;
    let from = mark(feed).await?;
    call(
        feed,
        "give",
        json!({"engineer": "Zed", "item": "wood", "count": 20}),
    )
    .await?;
    wait_ticks(server, 30).await?;
    run(server, "storage.engineers[2].entity.die() rcon.print('ok')").await?;
    let r = next(server, feed, from, "the give to somebody who died").await?;
    check!(
        "tasks/give-dead",
        r["kind"] == "job_failed"
            && r["data"]["reason"]
                .as_str()
                .unwrap_or("")
                .contains("is dead"),
        "the reason is that they died, not that they left: {r}"
    );
    Ok(())
}

/// Ore, coal and stone near, drills and furnaces in the pack: what an order for more plates than are mined by hand starts on.
const PATCHES: &str = "for x = 20, 30 do for y = 20, 30 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 5000} \
    s.create_entity{name = 'coal', position = {x + 14.5, y + 0.5}, amount = 5000} s.create_entity{name = 'stone', position = {x + 0.5, y - 20.5}, amount = 5000} end end \
    e.insert{name = 'burner-mining-drill', count = 5} e.insert{name = 'stone-furnace', count = 5} e.insert{name = 'coal', count = 50} e.insert{name = 'wood', count = 40} game.speed = 5";

async fn drills_while_following(server: &Server, feed: &mut Feed) -> R<()> {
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

async fn long_mine_step(server: &Server, feed: &mut Feed) -> R<()> {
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

async fn out_of_reach(server: &Server, feed: &mut Feed) -> R<()> {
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

async fn chat_stop(server: &Server, feed: &mut Feed) -> R<()> {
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

async fn killed_in_an_escape(server: &Server, feed: &mut Feed) -> R<()> {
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

async fn killed_with_a_task_waiting(server: &Server, feed: &mut Feed) -> R<()> {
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

async fn held_for_another_planet(server: &Server, feed: &mut Feed) -> R<()> {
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

async fn moved_to_another_surface(server: &Server, feed: &mut Feed) -> R<()> {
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
         local CR = mod('job.crafts') assert(CR.order(rec, {{recipe = 'firearm-magazine', count = 5, by = 'kit', quiet = true}}), 'no kit craft')"
    )
}

const MAGAZINES: &str = "local q = e.crafting_queue_size > 0 and e.crafting_queue[1] \
    rcon.print((q and q.recipe or '-') .. ' ' .. (q and q.count or 0))";

async fn kit_gives_way(server: &Server, feed: &mut Feed) -> R<()> {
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

pub(super) async fn hands(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("tasks-test"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.game
        .test_engineer(5, 2, Some("Zed"), Some((6.0, 6.0)))
        .await?;
    // (Engineers of one owner may give to each other.)
    run(
        server,
        "storage.engineers[2].owner = rec.owner rcon.print('ok')",
    )
    .await?;
    let failed = RefCell::new(vec![]);
    macro_rules! scenes {
        ($($f:ident),*) => {$(
            if let Err(why) = $f(server, &mut feed).await {
                println!("  RED {why}");
                failed.borrow_mut().push(why);
            }
        )*};
    }
    scenes!(
        stop_pauses,
        full_pack_place,
        insert_batches,
        arm_follow_come,
        taken_by_others,
        marked_with_things,
        ghosts_that_went,
        drills_while_following,
        long_mine_step,
        out_of_reach,
        chat_stop,
        give_to_the_dead,
        killed_in_an_escape,
        killed_with_a_task_waiting,
        held_for_another_planet,
        moved_to_another_surface,
        kit_gives_way
    );
    let failed = failed.into_inner();
    check!(
        "tasks/hands",
        failed.is_empty(),
        "{} scene(s) failed: {}",
        failed.len(),
        failed.join("\n")
    );
    Ok(())
}
