//! Queued inserts, stock and hand-overs, and what build_block takes from chests.
use super::*;

/// An order that waits for drills is ended wherever it had got to, and how far that was depends on the host: what it took
/// from the base, crafted and put up, and whether the mod had taken the buildings round it as its own (`adopt`: it does so the
/// first time the build order runs for an engineer). All of it is set back here, after such orders and before the scenes that
/// count: what they count is what this sets.
async fn reset(c: &Ctx<'_>) -> R<()> {
    c.server.command(&[BASE, r###"J.cancel(rec) rec.starter = nil mod("crafts").cancel(rec, "all") "###,
        // (What it put up: drills, their chests and furnaces, the coal loop.)
        r###"for _, x in pairs(s.find_entities_filtered{force = e.force}) do if x.type ~= "character" and x.unit_number and not T.fixture[x.unit_number] then B.forget(x) rec.built[x.unit_number] = nil x.destroy() end end "###,
        // (The fixture: nobody's own, its stock as base.rs leaves it: CA eight over its floor, CB at its floor, within reach.)
        r###"rec.adopted = true for _, x in pairs(s.find_entities_filtered{force = e.force, area = {{180, -70}, {330, 70}}}) do if x.unit_number then mod("built").remove(rec, x.unit_number) end end "###,
        r###"for k, n in pairs({CA = 13, CB = 5, D1 = 100, D2 = 100, R = 100, CL = 100, CG = 100, CT = 0, CB2 = 0}) do local x = T[k] x.get_inventory(defines.inventory.chest).clear() if n > 0 then x.insert{name = "iron-plate", count = n} end B.forget(x) end "###,
        r###"for _, x in pairs(s.find_entities_filtered{type = "furnace", area = {{180, -70}, {330, 70}}}) do x.clear_items_inside() B.forget(x) end T.machine.clear_items_inside() T.machine.get_output_inventory().insert{name = "iron-gear-wheel", count = 10} B.forget(T.machine) "###,
        r###"for _, l in ipairs({T.belt.get_transport_line(1), T.belt.get_transport_line(2), s.find_entity("transport-belt", {240.5, -23.5}).get_transport_line(1)}) do l.clear() for _, p in ipairs({0.25, 0.75}) do l.insert_at(p, {name = "iron-plate", count = 1}) end end B.forget(T.belt) "###,
        r###"for _, name in ipairs({"stone", "iron-plate", "iron-gear-wheel"}) do e.remove_item{name = name, count = 100000} end e.teleport({240.5, 0.5}) rec.own_view = nil storage.base_supply.res, storage.base_supply.taken = nil, nil rcon.print(1)"###].concat()).await?;
    warm(
        c,
        r###"rcon.print(B.sources(rec) and 1 or "scanning")"###,
        100,
    )
    .await?;
    Ok(())
}

pub(super) async fn handling(c: &Ctx<'_>, home: &str) -> R<()> {
    let cmd = async |code: &str| c.server.command(&format!("{BASE}{code}")).await;
    // A second queued insert, this time with no test-side restart or inventory changes once queued.
    let owner = c
        .server
        .raw("test-app", "test_player", json!({"index":0,"name":"Owner"}))
        .await?;
    check!("game/base", owner["ok"] == true, "register owner: {owner}");
    reset(c).await?;
    let before = parse(&cmd(r#"T.stock = s.create_entity{name = "wooden-chest", position = {236.5, -8.5}, force = e.force} T.stock.insert{name = "copper-plate", count = 9} e.remove_item{name = "stone", count = 100000} e.insert{name = "stone", count = 3} rcon.print(helpers.table_to_json({held = e.get_item_count("stone"), isolated = (B.classify(T.stock) or {}).loose == true, dest = T.D2.get_item_count("stone"), drills = s.count_entities_filtered{type = "mining-drill", force = e.force}}))"#).await?)?;
    check!(
        "game/base",
        before["held"] == 3 && before["isolated"] == true,
        "stock fixture: {before}"
    );
    let title = "stone from the owner's stock";
    let order = c.tool("queue", json!({"tool":"insert","args":{"x":230.5,"y":-10.5,"item":"stone","count":23},"title":title})).await?;
    let id = order["queued"]["id"]
        .as_i64()
        .ok_or("missing queued stock task id")?;
    let started = c.wait(&["task_started", "task_failed"]).await?;
    check!(
        "game/base",
        started["kind"] == "task_started" && started["data"]["id"] == id,
        "stock task: {started}"
    );
    let mut armed = false;
    for _ in 0..80 {
        armed = cmd(&format!(
            "rcon.print(tostring(rec.starter ~= nil and rec.starter.task == {id}))"
        ))
        .await?
        .trim()
            == "true";
        if armed {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    check!(
        "game/base",
        armed,
        "stock task {id} never reached the drill handoff"
    );
    // (Put there only now: with it standing the order would ask for it instead of building drills.)
    cmd(r#"T.stock.insert{name = "stone", count = 45} rcon.print(1)"#).await?;
    let say = c
        .server
        .raw(
            "test-app",
            "test_say",
            json!({"as":0,"text":"supply [gps=236.5,-8.5]"}),
        )
        .await?;
    check!(
        "game/base",
        say["ok"] == true && say["error"].is_null(),
        "owner's supply command: {say}"
    );
    let done = c.wait_for(&["task_done", "task_failed"], 240000).await?;
    check!(
        "game/base",
        done["kind"] == "task_done"
            && done["data"]["id"] == id
            && done["data"]["result"]["inserted"] == 23,
        "stock task completion: {done}"
    );
    let after_done = c.after.get();
    let end = c.wait(&["task_done", "task_failed", "queue_done"]).await?;
    check!(
        "game/base",
        end["kind"] == "queue_done" && end["data"]["last"] == title,
        "stock queue end: {end}"
    );
    let after = parse(&cmd(r#"rcon.print(helpers.table_to_json({stone = T.stock.get_item_count("stone"), copper = T.stock.get_item_count("copper-plate"), dest = T.D2.get_item_count("stone"), held = e.get_item_count("stone"), drills = s.count_entities_filtered{type = "mining-drill", force = e.force}, waiting = rec.starter ~= nil}))"#).await?)?;
    check!(
        "game/base",
        after
            == json!({"stone":25,"copper":9,"dest":before["dest"].as_i64().ok_or("missing initial destination count")? + 23,"held":0,"drills":before["drills"],"waiting":false}),
        "stock delivery: before {before}, after {after}"
    );
    let feed = c.game.poll(after_done).await?;
    check!(
        "game/base",
        !array(&feed["items"])?.iter().any(|i| i["data"]["id"] == id
            && matches!(
                i["kind"].as_str(),
                Some("task_done" | "task_started" | "task_failed")
            )),
        "duplicate stock task event: {feed}"
    );
    cmd("T.stock.destroy() T.stock = nil rcon.print(1)").await?;

    for how in ["cancel", "stop"] {
        c.game.tool("queue", json!({"action":"resume"})).await?;
        c.game.tool("queue",json!({"tool":"insert","args":{"x":230.5,"y":-10.5,"item":"stone","count":60},"title":format!("stone, then {how}")})).await?;
        let mut id = -1.;
        for _ in 0..80 {
            sleep(Duration::from_millis(250)).await;
            id=crate::case::number(&cmd("rcon.print(rec.starter and rec.starter.task or -1) if rec.starter then T.st = rec.starter end").await?);
            if id >= 0. {
                break;
            }
        }
        check!(
            "game/base",
            id >= 0.,
            "{how}: the task waits with its order for the drills"
        );
        if how == "cancel" {
            check!(
                "game/base",
                c.game
                    .tool("queue", json!({"action":"cancel","id":id as i64}))
                    .await?
                    .ok,
                "cancel"
            );
        } else {
            c.tool("stop", json!({})).await?;
        }
        check!(
            "game/base",
            cmd("rcon.print(tostring(rec.starter == nil))")
                .await?
                .trim()
                == "true",
            "{how}: no starter left"
        );
        let status=cmd(&format!("for _, t in ipairs(storage.tasks[rec.id].list) do if t.id == {id} then rcon.print(t.status .. \" \" .. tostring(storage.tasks[rec.id].paused == true)) end end")).await?;
        check!(
            "game/base",
            status.trim()
                == if how == "cancel" {
                    "cancelled false"
                } else {
                    "queued true"
                },
            "{how}: the task's state"
        );
        cmd("J.cancel(rec) A.start_order(rec, T.st) rcon.print(tostring(rec.job == nil))").await?;
        check!(
            "game/base",
            cmd("rcon.print(tostring(rec.job == nil))").await?.trim() == "true",
            "{how}: the order isn't started again"
        );
    }
    c.game.tool("queue", json!({"action":"clear"})).await?;
    c.game.tool("queue", json!({"action":"resume"})).await?;
    reset(c).await?;
    cmd(r###"s.create_entity{name = "stone-furnace", position = {246, 12}, force = "player"} for _, d in ipairs({0, 4, 8, 12}) do local x = s.create_entity{name = "inserter", position = {245.5, 13.5}, direction = d, force = "player"} if math.floor(x.drop_position.y) == 14 and math.floor(x.drop_position.x) == 245 then break end x.destroy() end T.own = s.create_entity{name = "wooden-chest", position = {245.5, 14.5}, force = "player"} T.own.insert{name = "iron-gear-wheel", count = 10} rec.built[T.own.unit_number] = T.own rec.own_view = nil e.remove_item{name = "iron-gear-wheel", count = 100000} B.forget(T.own) rcon.print(1)"###).await?;
    let once = warm(c,&[STEPS, r###"local st, w = J.make_steps(rec, "iron-gear-wheel", 24) rcon.print(helpers.table_to_json(st or {why = w}))"###].concat(),50).await?;
    check!(
        "game/base",
        once[0] == json!({"action":"collect","item":"iron-gear-wheel","count":19}),
        "own and shared counted once: {once}"
    );
    let copies = parse(&cmd(r###"rec.own_view = nil local W = mod("supply").machines_with local a = W(rec, "iron-gear-wheel") local n1 = #a while #a > 0 do table.remove(a) end rcon.print(helpers.table_to_json({first = n1, second = #W(rec, "iron-gear-wheel")}))"###).await?)?;
    check!(
        "game/base",
        (num(&copies["first"]) > 0.) && (copies["second"] == copies["first"]),
        "{}",
        format!(
            "a second order sees the same own sources ({})",
            copies.to_string()
        )
    );
    cmd(&[home, r###"J.start(rec, "steps", {steps = {{action = "collect", item = "iron-gear-wheel", count = 5}}}) T.own.force = "rival" rcon.print(1)"###].concat()).await?;
    let recheck = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    println!("own source given away: {}", recheck["data"]);
    check!(
        "game/base",
        recheck["data"]["result"]["results"][0]["collected"] == 5,
        "{}",
        recheck["data"].to_string()
    );
    check!(
        "game/base",
        crate::case::number(
            &cmd(r###"rcon.print(T.own.get_item_count("iron-gear-wheel"))"###).await?
        ) == 10.,
        "{}",
        "the chest given away kept its gears"
    );
    cmd(r###"local a = s.create_entity{name = "assembling-machine-1", position = {236.5, 18.5}, force = "player"} a.set_recipe("iron-gear-wheel") a.get_output_inventory().insert{name = "iron-gear-wheel", count = 8} rec.built[a.unit_number] = a T.asm = a rec.own_view = nil e.remove_item{name = "iron-gear-wheel", count = 100000} rcon.print(1)"###).await?;
    cmd(&[home, r###"J.start(rec, "steps", {steps = {{action = "collect", item = "iron-gear-wheel", count = 4}}}) "###, r###"storage.goals[44] = {next = 2, list = {{id = 1, status = "ACTIVE", surface = "nauvis", item = "iron-gear-wheel", block = {area = {left_top = {x = 233, y = 15}, right_bottom = {x = 240, y = 22}}}}}} "###, "storage.base_supply.res = nil rcon.print(1)"].concat()).await?;
    let reserved_own = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    println!("own assembler reserved: {}", reserved_own["data"]);
    check!(
        "game/base",
        reserved_own["data"]["result"]["results"][0]["collected"] == 4,
        "{}",
        reserved_own["data"].to_string()
    );
    check!(
        "game/base",
        crate::case::number(
            &cmd(
                r###"rcon.print(T.asm.get_output_inventory().get_item_count("iron-gear-wheel"))"###
            )
            .await?
        ) == 8.,
        "{}",
        "the reserved assembler kept its gears"
    );
    cmd("storage.goals[44] = nil rec.built[T.asm.unit_number] = nil T.asm.destroy() rec.own_view = nil storage.base_supply.res = nil rcon.print(1)").await?;
    cmd(r###"storage.goals[43] = {next = 2, list = {{id = 1, status = "ACTIVE", surface = "nauvis", item = "iron-plate", block = {area = {left_top = {x = 241, y = -21}, right_bottom = {x = 242, y = -20}}}}}} storage.base_supply.res = nil rcon.print(1)"###).await?;
    let reserved_belt = warm(c,r###"local l = B.sources(rec) if not l then rcon.print("scanning") return end local n = 0 for _, x in ipairs(l) do if x.kind == "belt" then n = n + 1 end end rcon.print(n)"###,50).await?;
    check!(
        "game/base",
        reserved_belt == 0,
        "the belt feeding a reserved chest is no source: {}",
        reserved_belt
    );
    cmd("storage.goals[43] = nil storage.base_supply.res = nil rcon.print(1)").await?;
    cmd(&[home, "rec.auto = rec.auto or {} rec.auto.saving_plates = {goal = 999, till = game.tick + 100000} ", r###"J.start(rec, "supply", {item = "iron-plate", count = 2, plates = {["iron-plate"] = true}}) rcon.print(1)"###].concat()).await?;
    let saving = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    cmd("rec.auto.saving_plates = nil rcon.print(1)").await?;
    check!(
        "game/base",
        saving["data"]["result"]["taken"] == 0,
        "{}",
        saving["data"].to_string()
    );
    check_match!(
        "game/base",
        saving["data"]["result"]["changed"]
            .as_str()
            .ok_or("expected text")?,
        "saved",
        "it says the plates are being saved: {}",
        saving["data"]
    );
    cmd(&[home, r###"T.ghost = s.create_entity{name = "entity-ghost", inner_name = "wooden-chest", position = {238.5, 8.5}, force = "player"} "###, r###"J.start(rec, "supply", {item = "iron-plate", count = 2, ghost = T.ghost}) rcon.print(1)"###].concat()).await?;
    sleep(Duration::from_millis(200)).await;
    cmd("if T.ghost.valid then T.ghost.destroy() end rcon.print(1)").await?;
    let ghost_gone = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    check!(
        "game/base",
        ghost_gone["data"]["result"]["taken"] == 0,
        "{}",
        ghost_gone["data"].to_string()
    );
    check_match!(
        "game/base",
        ghost_gone["data"]["result"]["changed"]
            .as_str()
            .ok_or("expected text")?,
        "ghost",
        "it says the ghost is gone: {}",
        ghost_gone["data"]
    );
    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        false
    ))
    .await?;
    check!(
        "game/base",
        cmd("rcon.print(tostring(storage.base_supply == nil))")
            .await?
            .trim()
            == "true",
        "{}",
        "off drops the cache"
    );
    cmd(r###"e.teleport({180.5, 0.5}) J.start(rec, "steps", {steps = {{action = "collect", item = "iron-plate", count = 5}}}) rcon.print(1)"###).await?;
    sleep(Duration::from_millis(300)).await;
    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        true
    ))
    .await?;
    let legacy = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    println!("legacy collect: {}", legacy["data"]);
    check!(
        "game/base",
        legacy["data"]["result"]["results"][0]["collected"] == 0,
        "{}",
        legacy["data"].to_string()
    );
    let legacy_counts = parse(&cmd(COUNTS).await?)?;
    check!(
        "game/base",
        json!([legacy_counts["D1"], legacy_counts["D2"]]) == json!([100, 100]),
        "{}",
        "nothing taken from others' chests once on"
    );
    cmd(&[r###"local dir for _, d in ipairs({0, 4, 8, 12}) do local i = s.create_entity{name = "inserter", position = {256.5, 33.5}, direction = d, force = "player"} local ok = math.floor(i.drop_position.y) == 34 i.destroy() if ok then dir = d break end end for r = 0, 9 do local y = 32 + 3 * r for x = 256, 287 do s.create_entity{name = "transport-belt", position = {x + 0.5, y + 0.5}, direction = 4, force = "player"} s.create_entity{name = "inserter", position = {x + 0.5, y + 1.5}, direction = dir, force = "player"} local c = s.create_entity{name = "wooden-chest", position = {x + 0.5, y + 2.5}, force = "player"} c.insert{name = "copper-plate", count = 10} end end "###, home, "rcon.print(1)"].concat()).await?;
    let re = regex::Regex::new(r"Duration: ([\d.]+)ms").unwrap();
    timing::retrying(async || {
        cmd("B.orig = B.orig or B.tick B.prof = {} B.tick = function() local p = helpers.create_profiler() B.orig() p.stop() B.prof[#B.prof + 1] = p end storage.base_supply = nil local function ask(s, f, at) storage.base_supply = storage.base_supply or {cells = {}, scans = {}} local d, key = storage.base_supply, s.index .. \"|\" .. f.index d.cells[key] = d.cells[key] or {} for cx = math.floor(at.x / 8) - 8, math.floor(at.x / 8) + 8 do for cy = math.floor(at.y / 8) - 8, math.floor(at.y / 8) + 8 do B.enqueue(d, key, {surface = s.index, force = f.index}, {x = cx, y = cy, k = cx * 1048576 + cy}) end end end ask(e.surface, e.force, e.position) rcon.print(1)").await?;
        let dense_sources = warm(c,r###"local l = B.sources(rec) if not l then rcon.print("scanning") return end local n = 0 for _, x in ipairs(l) do if x.y > 32 and x.kind == "chest" then n = n + 1 end end rcon.print(n)"###,600).await?;
        let prof = cmd(
            r###"B.tick = B.orig for _, p in ipairs(B.prof) do rcon.print({"", p}) end B.prof = nil"###,
        )
        .await?;
        let ticks = re
            .captures_iter(&prof)
            .map(|m| m[1].parse::<f64>().map_err(|e| e.to_string()))
            .collect::<R<Vec<_>>>()?;

        check!(
            "game/base-timing",
            num(&dense_sources) > 100.,
            "dense chests: {dense_sources}"
        );
        check!(
            "game/base-timing",
            ticks.len() > 10,
            "base_supply.tick timed: {}",
            ticks.len()
        );
        profile("base_supply.tick", &ticks, 1., Some(3.))
    })
    .await?;
    let decision = r###"local p = helpers.create_profiler() local l = B.around(rec) if not l then p.stop() rcon.print("scanning") return end B.find(rec, "copper-plate", "normal", 10) B.available(rec, "iron-plate") B.available(rec, "iron-gear-wheel") B.find(rec, "iron-plate", "normal", 3) p.stop() rcon.print({"", p})"###;
    warm(c,r###"B.VIEW_TTL = 1000000000 local l = B.sources(rec) rcon.print(l and #l or "scanning")"###,600).await?;
    timing::retrying(async || {
        let decisions = measure(c, decision, &re).await?;
        check!("game/base-timing", decisions.len() >= 55, "decisions timed");
        profile("a decision on the dense chunk", &decisions, 1., None)
    })
    .await?;

    cmd(&format!(
        "{}{}",
        home, "J.cancel(rec) rec.starter = nil rec.own_view = nil rcon.print(1)"
    ))
    .await?;
    sleep(Duration::from_millis(1500)).await;
    println!("order decision state: {}",cmd("local n = 0 for _ in pairs(rec.built) do n = n + 1 end rcon.print(helpers.table_to_json({built = n, near = #(rec.own_view and rec.own_view.list or {}), job = rec.job and rec.job.describe or false, x = e.position.x, y = e.position.y}))").await?.trim());
    let decide = |item: &str, n: i64| {
        format!(
            r#"{}J.make_steps(rec, "{item}", e.get_item_count("{item}") + {n}) p.stop() rcon.print({{"", p}})"#,
            // (The module is looked up before the clock starts: the lookup costs as much as the decision.)
            r###"local O = mod("obtain") local p = helpers.create_profiler() if not B.around(rec) then p.stop() rcon.print("scanning") return end O.start(rec, {}, {item = "copper-plate", need = 20}) "###
        )
    };

    for (label, item, limit) in [
        ("a stocked give/insert decision", "copper-plate", 1.),
        ("a planned give/insert decision", "iron-gear-wheel", 3.),
    ] {
        timing::retrying(async || {
            let times = measure(c, &decide(item, 5), &re).await?;
            check!(
                "game/base-timing",
                times.len() >= 55,
                "the give/insert decisions were timed"
            );
            profile(label, &times, limit, None)
        })
        .await?;
    }
    println!(
        "own buildings: {}",
        cmd("local n = 0 for _ in pairs(rec.built) do n = n + 1 end rcon.print(n)").await?
    );

    cmd("B.VIEW_TTL = 60 rcon.print(1)").await?;
    let surplus_ms = cmd(
        r#"local p = helpers.create_profiler() B.surplus(rec, 8) p.stop() rcon.print({"", p})"#,
    )
    .await?;
    println!("surplus: {surplus_ms}");

    let engine = cmd(r###"local w = {{e.position.x - 64, e.position.y - 64}, {e.position.x + 64, e.position.y + 64}} local t = {} for _, it in ipairs({"copper-plate", "iron-plate"}) do local p = helpers.create_profiler() local l = s.find_entities_filtered{area = w, force = e.force, type = {"container", "furnace", "assembling-machine"}, has_item_inside = {name = it, quality = "normal"}} p.stop() rcon.print({"", it, " ", #l, " ", p}) end"###).await?;
    println!(
        "has_item_inside on the dense chunk: {}",
        engine.split_whitespace().collect::<Vec<_>>().join(" ")
    );

    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        false
    ))
    .await?;
    cmd("storage.goals[42] = nil rec.built[T.drill and T.drill.valid and T.drill.unit_number or 0] = nil rec.built[T.own and T.own.valid and T.own.unit_number or 0] = nil e.teleport(T.home) storage.test_bs = nil rcon.print(1)").await?;
    let cmd = async |code: &str| {
        c.server.command(&["/sc __ai-engineer-nayfall__ local rec for _,r in pairs(storage.engineers) do rec=r end local s=game.surfaces[1] local e=rec.entity local inv=e.get_main_inventory() ", code].concat()).await
    };

    let ground = r###"local n = 0 for _, x in ipairs(s.find_entities_filtered{type = "item-entity", position = {203.5, 50.5}, radius = 3}) do if x.stack.valid_for_read and x.stack.name == "iron-gear-wheel" then n = n + x.stack.count end end "###;
    check!("game/items-state", cmd(r###"storage.test_ik = {x = e.position.x, y = e.position.y} e.teleport({200.5, 50.5}) e.remove_item{name = "iron-gear-wheel", count = 100000} e.remove_item{name = "wood", count = 100000} e.insert{name = "wood", count = 10} e.insert{name = "wooden-chest", count = 1} e.insert{name = "iron-gear-wheel", count = 70} inv.insert{name = "stone-brick", count = inv.count_empty_stacks() * 100} s.create_entity{name = "tree-01", position = {203.5, 50.5}} s.create_entity{name = "item-on-ground", position = {203.5, 50.5}, stack = {name = "iron-gear-wheel", count = 100}} rcon.print(inv.count_empty_stacks() .. " " .. inv.get_insertable_count("iron-gear-wheel"))"###).await?.trim() == "0 30", "{}", "the room left");
    c.tool("place", json!({"item":"wooden-chest","x":203.5,"y":50.5}))
        .await?;
    let placed = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    let after = parse(&cmd(&[ground, r###"rcon.print(helpers.table_to_json({held = e.get_item_count("iron-gear-wheel"), ground = n}))"###].concat()).await?)?;
    println!("ground stack: {} {}", placed["data"], after);
    check!(
        "game/items-state",
        after == json!({"held":100,"ground":70}),
        "{}",
        "30 picked up, the other 70 left on the ground"
    );
    // (A normal chest left in the pack by the lines before is what build_site builds from first - held_stack prefers a normal stack, by design - so the pack is emptied of those too.)
    // The shared build_site: the held stack's quality goes into the entity and comes out of the inventory (a quality mod's `uncommon`
    // when the world has it, else normal), and the build hooks of a player's build (rec.built, jobs.on_placed) run.
    let built = parse(&cmd(r###"local q = prototypes.quality["uncommon"] and "uncommon" or "normal" e.teleport({200.5, 60.5}) e.remove_item{name = "wooden-chest", count = 100000, quality = q} e.remove_item{name = "wooden-chest", count = 100000} e.insert{name = "wooden-chest", count = 2, quality = q} local F = mod("jobs") local was, hit = F.on_placed, 0 F.on_placed = function() hit = hit + 1 end local b = mod("build_site") local p = b.place(rec, {name = "wooden-chest", position = {203.5, 60.5}}) F.on_placed = was local left = e.get_item_count({name = "wooden-chest", quality = q}) rcon.print(helpers.table_to_json({q = q, placed = p and p.quality.name, left = left, built = p and rec.built[p.unit_number] == p, hook = hit})) if p then p.destroy() end e.remove_item{name = "wooden-chest", count = 100000, quality = q}"###).await?)?;
    println!("build_site: {built}");
    check!(
        "game/items-state",
        built["placed"] == built["q"]
            && built["left"] == 1
            && built["built"] == true
            && built["hook"] == 1,
        "{}",
        "a placement keeps the held quality, uses one of it up, and runs the build hooks"
    );
    cmd(&[r###"e.remove_item{name = "stone-brick", count = 100000} e.remove_item{name = "iron-gear-wheel", count = 100000} e.remove_item{name = "repair-pack", count = 100000} "###, &format!(r###"{} for _, x in ipairs(s.find_entities_filtered{{type = "item-entity", position = {{203.5, 50.5}}, radius = 3}}) do x.destroy() end "###,ground), r###"local c = s.create_entity{name = "wooden-chest", position = {206.5, 50.5}, force = "player"} c.insert{name = "repair-pack", count = 5} "###, r###"c.get_inventory(defines.inventory.chest)[1].durability = 123 s.create_entity{name = "wooden-chest", position = {209.5, 50.5}, force = "player"} rcon.print(1)"###].concat()).await?;
    c.tool(
        "take",
        json!({"x":206.5,"y":50.5,"item":"repair-pack","count":5}),
    )
    .await?;
    let took = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    check!(
        "game/items-state",
        took["kind"] == "job_done",
        "{}",
        took["data"].to_string()
    );
    let held_dur = crate::case::number(&cmd(r###"local st = inv.find_item_stack("repair-pack") rcon.print(st and st.count == 5 and st.durability or -1)"###).await?);
    c.tool(
        "insert",
        json!({"x":209.5,"y":50.5,"item":"repair-pack","count":5}),
    )
    .await?;
    let put = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    check!(
        "game/items-state",
        put["kind"] == "job_done",
        "{}",
        put["data"].to_string()
    );
    let chest_dur = crate::case::number(&cmd(r###"local c = s.find_entity("wooden-chest", {209.5, 50.5}) local st = c.get_inventory(defines.inventory.chest)[1] rcon.print(st.valid_for_read and st.count == 5 and st.durability or -1)"###).await?);
    println!(
        "repair pack durability: held {}, in the chest {}",
        held_dur, chest_dur
    );
    check!(
        "game/items-state",
        held_dur == 123. && chest_dur == 123.,
        "durability survives take and insert"
    );
    let rounds = r###"local function rounds(inv) local n = 0 for i = 1, #inv do local st = inv[i] if st.valid_for_read and st.name == "firearm-magazine" then n = n + (st.count - 1) * 10 + st.ammo end end return n end "###;
    let before = crate::case::number(&cmd(&[rounds, r###"e.remove_item{name = "repair-pack", count = 100000} "###, r###"for i = 1, #inv do if inv[i].valid_for_read and inv[i].name == "firearm-magazine" then inv[i].clear() end end "###, r###"inv.insert{name = "firearm-magazine", count = 197} inv.insert{name = "stone-brick", count = inv.count_empty_stacks() * 100} "###, r###"local c = s.create_entity{name = "wooden-chest", position = {212.5, 50.5}, force = "player"} c.insert{name = "firearm-magazine", count = 10} "###, "c.get_inventory(defines.inventory.chest)[1].ammo = 4 storage.test_mag = c ", "rcon.print(rounds(inv) + rounds(c.get_inventory(defines.inventory.chest)))"].concat()).await?);
    c.tool(
        "take",
        json!({"x":212.5,"y":50.5,"item":"firearm-magazine","count":5}),
    )
    .await?;
    let mags = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    let after_rounds = parse(&cmd(&[rounds, "local c = storage.test_mag.get_inventory(defines.inventory.chest) ", r###"rcon.print(helpers.table_to_json({total = rounds(inv) + rounds(c), held = inv.get_item_count("firearm-magazine"), left = c.get_item_count("firearm-magazine")}))"###].concat()).await?)?;
    println!("magazines: {} {} {}", mags["data"], before, after_rounds);
    check!(
        "game/items-state",
        num(&after_rounds["total"]) == before
            && after_rounds == json!({"total":after_rounds["total"],"held":200,"left":7}),
        "3 moved, every round kept: {after_rounds}"
    );
    cmd(r###"e.remove_item{name = "stone-brick", count = 100000} e.remove_item{name = "firearm-magazine", count = 100000} storage.test_mag = nil rcon.print(1)"###).await?;
    cmd("e.teleport(storage.test_ik) storage.test_ik = nil rcon.print(1)").await?;
    Ok(())
}
