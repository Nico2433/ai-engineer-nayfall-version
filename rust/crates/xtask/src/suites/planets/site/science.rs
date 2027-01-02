use super::*;

// The eval's milestone without the model: a red-science goal at 0.167/s from the kit only (welcome researched), 70 game minutes, the goal's
// state, the job and the build-order log noted whenever they change (the first run of this showed the coal stall of check_no_coal). Asserts the
// ice foundries make packs.
pub(crate) async fn check_soak(w: &World<'_>) -> R<String> {
    let case = "planets/soak";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    // (The eval's start: nothing researched, no rate given.)
    let r = tool(w, "goal", json!({"item": "automation-science-pack"})).await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local o = {{}} for _, x in ipairs(storage.goals[0].list) do o[#o + 1] = x.id .. ":" .. x.item .. ":" .. x.status .. ":" .. (x.waiting and mod('words.init').say(x.waiting.text) or x.reason or ""):sub(1, 110) end local made = 0 for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-ice-foundry"}}) do local r = m.get_recipe() if r and r.name == "automation-science-pack" then made = made + m.products_finished end end local log = rec.auto and rec.auto.log or {{}} rcon.print(helpers.table_to_json({{min = math.floor(game.tick / 3600), made = made, goals = table.concat(o, " | "), job = rec.job and rec.job.describe or "-", news = log[#log] and log[#log].text or "", coal = e.get_item_count("coal"), wood_trees = #e.surface.find_entities_filtered{{name = "wood-rock-tree"}}, burners = (function() local t = {{}} for _, m in pairs(rec.built or {{}}) do if m.valid then local fi = m.get_fuel_inventory() if fi then local ci = m.get_inventory(defines.inventory.crafter_input) local co = m.get_output_inventory() local function c(i) local r = {{}} if i then for _, v in pairs(i.get_contents()) do r[#r + 1] = v.name .. "x" .. v.count end end return table.concat(r, "+") end t[#t + 1] = m.name .. "=" .. fi.get_item_count() .. " [in " .. c(ci) .. " out " .. c(co) .. " " .. (m.status and tostring(m.status) or "?") .. " " .. string.format("%.0f,%.0f", m.position.x, m.position.y) .. "]" end end end return table.concat(t, ",") end)(), streak = rec.auto and rec.auto.streak or 0, pause = rec.auto and rec.auto.pause_until or 0, tick = game.tick, held = (function() local c = {{}} for k, v in pairs(e.get_main_inventory().get_contents()) do c[#c + 1] = v.name .. "=" .. v.count end table.sort(c) return table.concat(c, ",") end)(), cubes = e.get_item_count("obsidiax-obsidian-cube"), crafting = e.crafting_queue_size}}))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let mut slowest = 0;
    let start = Instant::now();
    let mut last = String::new();
    let mut now = parse(&w.lua(&state).await?)?;
    while num(&now["min"]) < 40.0 && num(&now["made"]) < 20.0 && start.elapsed().as_secs() < 1500 {
        sleep(Duration::from_millis(500)).await;
        let t = Instant::now();
        now = parse(&w.lua(&state).await?)?;
        let ms = t.elapsed().as_millis();
        slowest = slowest.max(ms);
        let key = format!(
            "{} {} {} {}",
            now["goals"], now["job"], now["news"], now["made"]
        );
        if key != last {
            println!(
                "  SOAK {}",
                &now.to_string()[..now.to_string().len().min(400)]
            );
            last = key;
        }
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let full = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"]["tasks"]
        .to_string();
    println!("  TASKS {full}");
    // (A search that ran all in one tick held the game for minutes: the call above timed out, or took this long.)
    crate::timing::limit(
        case,
        slowest < 5000,
        format!("no call was held up by a tick ({slowest} ms)"),
    )?;
    check!(
        case,
        num(&now["made"]) >= 1.0,
        "the ice foundries made packs in {} game minutes ({now})",
        now["min"]
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!("soak (slowest call {slowest} ms): {now}"))
}

// The last of the coal (it comes off wood-rock-trees, which don't grow back) is gone while a burner of the engineer's runs low: refuelling
// (Everything that burns is taken from the pack too: wood carried goes into the burner, and nothing is short until it is burnt.)
// doesn't send it mining coal that isn't there. Before, that mine job failed at once, was tried again after each pause and went first every
// time, so the goals' machines were never fed again (a 40-minute silence in the eval). Said once instead, and the goal goes on.
pub(crate) async fn check_no_coal(w: &World<'_>) -> R<String> {
    let case = "planets/no-coal";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    w.lua(&format!(r##"{ai}f.technologies["obsidiax-welcome"].researched = true storage.fuel_for = {{}} for _, t in pairs(e.surface.find_entities_filtered{{name = "wood-rock-tree"}}) do t.destroy() end for _, x in pairs(e.get_main_inventory().get_contents()) do if prototypes.item[x.name].fuel_value > 0 then e.remove_item{{name = x.name, quality = x.quality, count = x.count}} end end local p = e.surface.find_non_colliding_position("burner-inserter", {{e.position.x + 3, e.position.y + 3}}, 10, 1) local b = e.surface.create_entity{{name = "burner-inserter", position = p, force = f}} rec.built = rec.built or {{}} rec.built[b.unit_number] = b b.get_fuel_inventory().clear() rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_second": 0.167}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let log = format!(
        r##"{ai}local t = {{}} for _, l in ipairs(rec.auto and rec.auto.log or {{}}) do t[#t + 1] = l.text end rcon.print(table.concat(t, "\n"))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 5).await?;
    let mut text = String::new();
    while budget.left(w).await? {
        sleep(Duration::from_millis(500)).await;
        text = w.lua(&log).await?;
        if text.contains("No coal is left") {
            break;
        }
    }
    budget.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    check!(
        case,
        text.contains("No coal is left within reach"),
        "the missing coal is said once ({text})"
    );
    let n = text.matches("mining coal").count();
    check!(
        case,
        n <= 1,
        "no repeated mine job for coal that is not there (the goal's own furnace may ask once) ({n} in {text})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok("no coal: said once, no mining of it".into())
}

// Obsidiax has no water for steam: with the assembling machines researched too, a red-science goal takes the burner ice foundry
// (it crafts and burns obsidian cubes), plans no power, and builds its column where the lava keeps it warm, until it makes packs.
// Run last: it researches.
// check_brief_stable took every rock plant away: four of each kind stand by the engineer again, grown.
async fn replant(w: &World<'_>, case: &str) -> R<()> {
    let planted = w
        .lua(r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity local n = 0 for _, name in ipairs({"iron-rock-tree", "copper-rock-tree", "wood-rock-tree"}) do for i = 1, 4 do local p = e.surface.find_non_colliding_position(name, {e.position.x + 12, e.position.y + 6 * i}, 30, 1) local t = p and e.surface.create_entity{name = name, position = p} if t then t.tick_grown = game.tick n = n + 1 end end end storage.sources_seen = {} rcon.print(n)"##)
        .await?;
    check_eq!(case, planted.trim(), "12", "the rock plants stand again");
    Ok(())
}

/// Qwen3.5-9B added a goal before obsidiax-welcome was researched; it stayed BLOCKED for the whole run. A blocked goal is planned
/// again when research finishes: the same goal goes ACTIVE (keeping its id) within a few seconds.
pub(crate) async fn check_replan(w: &World<'_>) -> R<String> {
    let case = "planets/replan";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    begin(w, case).await?;
    w.lua(&format!(r##"{ai}f.technologies["obsidiax-welcome"].researched = false storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    // No rock plant stands and none is remembered, so there's no ore to plan with. (With one standing the engineer unlocks
    // obsidiax-welcome itself by mining it, and nothing is blocked.)
    w.lua(&format!(r##"{ai}for _, p in pairs(e.surface.find_entities_filtered{{type = "plant"}}) do p.destroy() end storage.sources_seen = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(case, r["ok"] == json!(true), "the goal is added ({r})");
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end rcon.print(helpers.table_to_json({{status = g.status, reason = g.reason or ""}}))"##
    );
    let before = parse(&w.lua(&state).await?)?;
    check_eq!(
        case,
        before["status"],
        json!("BLOCKED"),
        "blocked before obsidiax-welcome ({before})"
    );
    // (What is missing here, and no trip to space: the only plan with one makes the iron out of asteroid chunks that are made of
    // each other, in crushers that don't run here. It gives nothing, so it isn't a way to name.)
    let reason = before["reason"].as_str().unwrap_or("");
    check!(
        case,
        reason.contains("NEEDS_IMPORT")
            && reason.contains("no copper-ore on obsidiax")
            && reason.contains("no iron-ore on obsidiax")
            && !reason.contains("NEEDS_SPACE_TRAVEL")
            && !reason.contains("CYCLE"),
        "the coal and both ores it lacks block it, not a ring of asteroid chunks ({before})"
    );
    // A save from before the reasons were kept as a list: read off the words once. (It had the trip among them, and is planned again
    // all the same below: only a trip alone is final.)
    let migrated = w
        .lua(&format!(
            r##"{ai}local goals = mod("goals") for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then x.reason = x.reason .. "; NEEDS_SPACE_TRAVEL: its research path goes through space-platform" x.blockers = nil goals.migrate("0.2.80") rcon.print((goals.blocked_by(x, "NO_SOURCE") and goals.blocked_by(x, "NEEDS_SPACE_TRAVEL")) and "both" or serpent.line(x.blockers)) end end"##
        ))
        .await?;
    check_eq!(case, migrated.trim(), "both", "an old save's reasons");
    replant(w, case).await?;
    w.lua(&format!(
        r##"{ai}f.technologies["obsidiax-welcome"].researched = true rcon.print(1)"##
    ))
    .await?;
    // (Under the periodic re-plan's five minutes: the research is what plans it again. At the game's own speed: active, it mines
    // the four copper plants at once, and then it is blocked for want of copper, rightly.)
    let budget = GameWait::start(w, 1).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    while now["status"] == "BLOCKED" && budget.left(w).await? {
        sleep(Duration::from_millis(166)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    let took = budget.done(w, case).await?;
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    check!(
        case,
        now["status"] == "ACTIVE",
        "planned again once obsidiax-welcome is researched ({now}; it was {before})"
    );
    // Only a space route stands in a heating tower's way: a finished research leaves it refused (planned again it would take a new number).
    let far = tool(w, "goal", json!({"item": "heating-tower"})).await?["result"]["id"].clone();
    let refused = format!(
        r##"{ai}local b = storage.goals[0] for _, x in ipairs(b.list) do if x.id == {far} then local kinds = {{}} for _, r in ipairs(x.blockers or {{}}) do kinds[#kinds + 1] = r.code end rcon.print(x.status .. " " .. table.concat(kinds, ",") .. " next " .. b.next) end end"##
    );
    let was = w.lua(&refused).await?;
    check!(
        case,
        was.trim().starts_with("BLOCKED NEEDS_SPACE_TRAVEL next "),
        "a heating tower is blocked by the trip alone ({was})"
    );
    w.lua(&format!(
        r##"{ai}f.technologies["automation"].researched = true game.speed = 30 rcon.print(1)"##
    ))
    .await?;
    sleep(Duration::from_millis(666)).await;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    check_eq!(case, w.lua(&refused).await?, was, "it stays refused");
    tool(w, "goal", json!({"action": "cancel", "id": far})).await?;
    Ok(format!(
        "replan: BLOCKED before welcome ({}), ACTIVE within {:.0} game s of it",
        before["reason"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(60)
            .collect::<String>(),
        took * 60.0
    ))
}

// The seed goal's research asks for a pump of iron plates that can't be had with the rock plants gone: blocked once, not unblocked and
// blocked again at every re-planning, until there are plates.
pub(crate) async fn check_no_flip(w: &World<'_>) -> R<String> {
    let case = "planets/no-flip";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    begin(w, case).await?;
    w.lua(&format!(r##"{ai}f.technologies["obsidiax-welcome"].researched = true f.technologies["rocks-iron-copper"].researched = false for _, n in ipairs({{"iron-plate", "iron-rock-bacteria"}}) do e.remove_item{{name = n, count = 100000}} for _, c in pairs(e.surface.find_entities_filtered{{type = {{"container", "furnace", "assembling-machine"}}}}) do c.remove_item{{name = n, count = 100000}} end end e.insert{{name = "iron-rock-bacteria", count = 5}} for _, p in pairs(e.surface.find_entities_filtered{{type = "plant"}}) do p.destroy() end storage.sources_seen = {{}} storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    // (The foundry's first fuel: five cubes in the starter chest and none in the pack, whatever the cases before took of them.)
    let cubes = w
        .lua(&format!(
            r##"{ai}local cube = {{name = "obsidiax-obsidian-cube", count = 100000}} e.remove_item(cube) local chests = mod("core.containers").starters(e.surface, mod("core.where").home(rec)) for _, c in ipairs(chests) do c.remove_item(cube) end cube.count = 5 if chests[1] then chests[1].insert(cube) end local n = 0 for _, c in ipairs(chests) do n = n + c.get_item_count(cube.name) end rcon.print(n .. " in the chest, " .. e.get_item_count(cube.name) .. " held")"##
        ))
        .await?;
    check_eq!(
        case,
        cubes.trim(),
        "5 in the chest, 0 held",
        "the foundry's first fuel"
    );
    // The pack keeps a few bacteria: a few plates' worth, not the pump's. A tower's trees near home are its own crop, never mined by hand: they are neither a source of the plate nor worth waiting
    // for. (An earlier case leaves a tower that plants its last seeds as soon as the plants are gone, or not, by how long that
    // case ran: here one stands with a tree for sure.)
    let tower = w
        .lua(&format!(
            r##"{ai}local s = e.surface local p = s.find_non_colliding_position("obsidiax-agricultural-tower", {{e.position.x, e.position.y - 30}}, 60, 1) local t = s.create_entity{{name = "obsidiax-agricultural-tower", position = p, force = f}} local q = p and s.find_non_colliding_position("iron-rock-tree", p, 7, 0.5) local tree = q and s.create_entity{{name = "iron-rock-tree", position = q}} if tree then tree.tick_grown = game.tick + 36000 end storage.test_tower = {{t, tree}} storage.sources_seen = {{}} rcon.print(t and tree and "stands" or ("tower " .. tostring(t ~= nil) .. ", tree " .. tostring(tree ~= nil)))"##
        ))
        .await?;
    check_eq!(
        case,
        tower.trim(),
        "stands",
        "a tower and a tree of its crop"
    );
    let id = tool(w, "goal", json!({"item": "copper-rock-seed"})).await?["result"]["id"].clone();
    let state = format!(
        r##"{ai}local said = 0 for _, ev in ipairs(storage.events or {{}}) do if ev.kind == "goal_blocked" and ev.data.goal == {id} then said = said + 1 end end for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then rcon.print(helpers.table_to_json({{status = x.status, reason = x.reason or "", said = said}})) end end"##
    );
    let again = format!(r##"{ai}mod("goals").research_changed(f) rcon.print(1)"##);
    // What the goal waits for and counts on, said every half game minute it isn't blocked yet.
    let why = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end local home = rec.auto and rec.auto.home or e.position local R = mod("sources").REACH local growing, grown = 0, 0 for _, t in pairs(e.surface.find_entities_filtered{{type = "plant", position = home, radius = R}}) do if t.tick_grown > game.tick then growing = growing + 1 else grown = grown + 1 end end local towers = {{}} for _, t in pairs(e.surface.find_entities_filtered{{type = "agricultural-tower", position = home, radius = R}}) do towers[#towers + 1] = t.get_inventory(defines.inventory.agricultural_tower_input).get_item_count("iron-rock-seed") .. " seeds, " .. t.get_inventory(defines.inventory.agricultural_tower_output).get_item_count("iron-rock-bacteria") .. " harvested" end rcon.print(math.floor(game.tick / 60) .. " s: " .. g.status .. " | " .. tostring(g.reason or (g.waiting and mod('words.init').say(g.waiting.text))) .. " | plate source: " .. tostring(mod("autopilot").minable_near(rec, "iron-rock-bacteria")) .. ", " .. e.get_item_count("iron-rock-bacteria") .. " bacteria in the pack | trees " .. grown .. " grown, " .. growing .. " growing | towers: " .. table.concat(towers, "; "))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    // (It says what it lacks at its first decision; a goal that waits for the rest of a few bacteria's plates does so for minutes.)
    let budget = GameWait::start(w, 2).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    let mut polls = 0;
    while now["status"] != "BLOCKED" && budget.left(w).await? {
        if polls % 6 == 0 {
            println!("    no-flip {}", w.lua(&why).await?);
        }
        polls += 1;
        sleep(Duration::from_millis(500)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    budget.done(w, case).await?;
    check!(
        case,
        now["status"] == "BLOCKED"
            && now["reason"]
                .as_str()
                .is_some_and(|r| r.contains("iron-plate")),
        "blocked for want of the plate ({now})"
    );
    for _ in 0..3 {
        w.lua(&again).await?;
        sleep(Duration::from_secs(3)).await;
    }
    let later = parse(&w.lua(&state).await?)?;
    check!(
        case,
        later["status"] == "BLOCKED" && later["said"] == 1,
        "re-planning leaves it blocked, said once ({later})"
    );
    w.lua(&format!(r##"{ai}for _, x in pairs(storage.test_tower) do if x.valid then x.destroy() end end storage.test_tower, storage.sources_seen = nil, {{}} rcon.print(1)"##)).await?;
    w.lua(&format!(
        r##"{ai}e.insert{{name = "iron-plate", count = 200}} rcon.print(1)"##
    ))
    .await?;
    w.lua(&again).await?;
    sleep(Duration::from_secs(2)).await;
    let back = parse(&w.lua(&state).await?)?;
    check!(
        case,
        back["status"] != "BLOCKED",
        "with plates there it is planned again ({back})"
    );
    w.lua("game.speed = 1 rcon.print(1)").await?;
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!("no flip: {}", now["reason"]))
}

// Steam power asks for iron plates themselves (a craft trigger on a smelted item): with a few ores' worth of them left and no
// patch, the goal that needs it says so. (Last on its server: it takes every iron patch away.)
pub(crate) async fn check_plate_trigger(w: &World<'_>) -> R<String> {
    let case = "planets/plate-trigger";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    begin(w, case).await?;
    w.lua(&format!(r##"{ai}f.technologies["electronics"].researched = true f.technologies["steam-power"].researched = false for _, r in pairs(e.surface.find_entities_filtered{{name = "iron-ore"}}) do r.destroy() end for _, n in ipairs({{"iron-ore", "iron-plate"}}) do e.remove_item{{name = n, count = 100000}} for _, c in pairs(e.surface.find_entities_filtered{{type = {{"container", "furnace", "assembling-machine", "mining-drill"}}}}) do c.remove_item{{name = n, count = 100000}} end end e.insert{{name = "iron-ore", count = 5}} storage.sources_seen = {{}} storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let id = tool(w, "goal", json!({"item": "boiler"})).await?["result"]["id"].clone();
    let state = format!(
        r##"{ai}local said = 0 for _, ev in ipairs(storage.events or {{}}) do if ev.kind == "goal_blocked" and ev.data.goal == {id} then said = said + 1 end end for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then rcon.print(helpers.table_to_json({{status = x.status, reason = x.reason or "", waiting = x.waiting and mod('words.init').say(x.waiting.text) or "", job = rec.job and rec.job.describe or "", ore = e.get_item_count("iron-ore"), plates = e.get_item_count("iron-plate"), said = said}})) end end"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let budget = GameWait::start(w, 2).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    let mut polls = 0;
    while now["status"] != "BLOCKED" && budget.left(w).await? {
        if polls % 6 == 0 {
            println!("    plate-trigger {now}");
        }
        polls += 1;
        sleep(Duration::from_millis(500)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    budget.done(w, case).await?;
    check!(
        case,
        now["status"] == "BLOCKED"
            && now["reason"]
                .as_str()
                .is_some_and(|r| r.contains("iron-plate")),
        "blocked for want of the plates ({now})"
    );
    for _ in 0..3 {
        w.lua(&format!(
            r##"{ai}mod("goals").research_changed(f) rcon.print(1)"##
        ))
        .await?;
        sleep(Duration::from_secs(3)).await;
    }
    let later = parse(&w.lua(&state).await?)?;
    check!(
        case,
        later["status"] == "BLOCKED" && later["said"] == 1,
        "re-planning leaves it blocked, said once ({later})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    w.lua(&format!(
        r##"{ai}f.technologies["steam-power"].researched = true rcon.print(1)"##
    ))
    .await?;
    let parts = check_parts_wait(w).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    Ok(format!("plate trigger: {}; {parts}", now["reason"]))
}

// The same for a build's parts (the steam plant's): blocked with what they lack, it stays blocked while nothing arrives, and it
// goes on by itself once any level of them is there: plates, the parts themselves, or ore to dig.
async fn check_parts_wait(w: &World<'_>) -> R<String> {
    let case = "planets/parts-wait";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    // (What a case before left behind: nothing of iron but a few ores, the rest the plant is made of. And no plant or lab: how far the
    // help before got it decided what the next goal lacked, the plant's parts or a lab's.)
    let reset = format!(
        r##"{ai}e.get_main_inventory().clear() for _, c in pairs(e.surface.find_entities_filtered{{type = {{"container", "furnace", "assembling-machine", "mining-drill"}}}}) do c.clear_items_inside() end if storage.test_chest and storage.test_chest.valid then storage.test_chest.destroy() end for _, x in pairs(e.surface.find_entities_filtered{{force = f, type = {{"boiler", "offshore-pump", "generator", "pipe", "pipe-to-ground", "electric-pole", "lab"}}}}) do x.destroy() end for _, r in pairs(e.surface.find_entities_filtered{{name = "iron-ore"}}) do r.destroy() end for n, k in pairs({{coal = 30, stone = 40, wood = 20, ["copper-plate"] = 100, ["iron-ore"] = 5}}) do e.insert{{name = n, count = k}} end storage.sources_seen = {{}} rcon.print(1)"##
    );
    let helps = [
        (
            "plates in the pack",
            format!(r##"{ai}e.insert{{name = "iron-plate", count = 200}} rcon.print(1)"##),
        ),
        (
            "the parts in a given chest",
            format!(
                r##"{ai}local c = e.surface.create_entity{{name = "steel-chest", position = e.surface.find_non_colliding_position("steel-chest", {{e.position.x + 4, e.position.y}}, 30, 1), force = f}} storage.test_chest = c mod("memory").designate(rec, c, "storage") for _, g in ipairs(storage.goals[0].list) do if g.status == "BLOCKED" then for n, k in pairs(g.blockers[1].bill) do c.insert{{name = n, count = k}} storage.test_given = (storage.test_given or 0) + k end end end rcon.print(1)"##
            ),
        ),
        (
            "an ore patch",
            format!(
                r##"{ai}for dx = 6, 13 do for dy = 6, 13 do e.surface.create_entity{{name = "iron-ore", position = {{e.position.x + dx, e.position.y + dy}}, amount = 2000}} end end rcon.print(1)"##
            ),
        ),
    ];
    let again = format!(r##"{ai}mod("goals").research_changed(f) rcon.print(1)"##);
    let mut said = String::new();
    for (what, help) in helps {
        begin(w, case).await?;
        w.lua(&reset).await?;
        let id = tool(
            w,
            "goal",
            json!({"item": "iron-gear-wheel", "per_minute": 10}),
        )
        .await?["result"]["id"]
            .clone();
        let state = format!(
            r##"{ai}local said = 0 for _, ev in ipairs(storage.events or {{}}) do if ev.kind == "goal_blocked" and ev.data.goal == {id} then said = said + 1 end end for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then rcon.print(helpers.table_to_json({{status = x.status, reason = x.reason or "", waiting = x.waiting and mod('words.init').say(x.waiting.text) or "", said = said}})) end end"##
        );
        w.lua("game.speed = 10 rcon.print(1)").await?;
        let budget = GameWait::start(w, 3).await?;
        let mut now = parse(&w.lua(&state).await?)?;
        while now["status"] != "BLOCKED" && budget.left(w).await? {
            sleep(Duration::from_millis(500)).await;
            now = parse(&w.lua(&state).await?)?;
        }
        budget.done(w, case).await?;
        check!(
            case,
            now["status"] == "BLOCKED"
                && now["reason"]
                    .as_str()
                    .is_some_and(|r| r.contains("iron-ore") && r.contains("parts themselves")),
            "{what}: blocked for want of the parts ({now})"
        );
        said = now["reason"].as_str().unwrap_or("").to_string();
        for _ in 0..3 {
            w.lua(&again).await?;
            sleep(Duration::from_secs(2)).await;
        }
        let later = parse(&w.lua(&state).await?)?;
        check!(
            case,
            later["status"] == "BLOCKED" && later["said"] == 1,
            "{what}: with nothing arriving it stays blocked, said once ({later})"
        );
        w.lua(&help).await?;
        let budget = GameWait::start(w, 3).await?;
        let mut now = later;
        // (Said a second time: it went on, used what came and lacks the next thing, all between two looks.)
        let went_on = |now: &Value| now["status"] == "ACTIVE" || now["said"].as_i64() > Some(1);
        while !went_on(&now) && budget.left(w).await? {
            w.lua(&again).await?;
            sleep(Duration::from_secs(2)).await;
            now = parse(&w.lua(&state).await?)?;
        }
        check!(case, went_on(&now), "{what}: it goes on ({now})");
        sleep(Duration::from_secs(5)).await;
        let on = parse(&w.lua(&state).await?)?;
        // (The chest holds one batch of what is lacked: it takes it, and may then say it lacks the next.)
        if what == "the parts in a given chest" {
            let left = w.lua(&format!(r##"{ai}local n = 0 for _, x in pairs(storage.test_chest.get_inventory(defines.inventory.chest).get_contents()) do n = n + x.count end rcon.print(n .. " of " .. storage.test_given)"##)).await?;
            let (left, given) = left.trim().split_once(" of ").unwrap_or(("0", "0"));
            check!(
                case,
                number(left) < number(given),
                "{what}: taken from it ({left} of {given} left, {on})"
            );
        } else {
            check!(
                case,
                on["status"] == "ACTIVE",
                "{what}: and stays so ({on})"
            );
        }
    }
    tool(w, "stop", json!({})).await?;
    Ok(format!("parts: {said}"))
}

pub(crate) async fn check_burner_science(w: &World<'_>) -> R<String> {
    let case = "planets/burner-science";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    begin(w, case).await?;
    w.lua(&format!(r##"{ai}for _, t in ipairs({{"obsidiax-welcome", "rocks-iron-copper", "iron-bacteria-basic", "copper-bacteria-basic", "electronics", "steam-power", "automation-science-pack", "automation"}}) do f.technologies[t].researched = true end storage.fuel_for = {{}} for n, k in pairs({{["obsidiax-ice-foundry"] = 4, ["burner-inserter"] = 20, ["wooden-chest"] = 6, ["transport-belt"] = 60, ["obsidiax-obsidian-cube"] = 100, coal = 100, ["iron-plate"] = 200, ["copper-plate"] = 100}}) do e.insert{{name = n, count = k}} end rcon.print(1)"##)).await?;
    // (The cubes' recipes need their bacteria again.)
    replant(w, case).await?;
    // Before any recipe gives cubes: still the ice foundry (blocked on its fuel), never an electric assembler nothing can power.
    let cubes = |on: bool| {
        format!(
            r##"{ai}for n, p in pairs(prototypes.recipe) do for _, x in pairs(p.products) do if x.name == "obsidiax-obsidian-cube" and f.recipes[n].enabled == {} then f.recipes[n].enabled = {on} storage.test_cubes = storage.test_cubes or {{}} storage.test_cubes[n] = true end end end storage.fuel_for = {{}} rcon.print(1)"##,
            !on
        )
    };
    w.lua(&cubes(false)).await?;
    let early = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 5}),
    )
    .await?["result"]
        .clone();
    let early_full =
        tool(w, "goal", json!({"action": "status", "id": early["id"]})).await?["result"]
            .to_string();
    check!(
        case,
        early_full.contains("obsidiax-ice-foundry needs obsidian-cube fuel")
            && !early_full.contains("assembling-machine")
            && !early_full.contains("electric network"),
        "without cubes, the ice foundry blocked on fuel ({early_full})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": early["id"]})).await?;
    w.lua(&format!(r##"{ai}for n in pairs(storage.test_cubes or {{}}) do f.recipes[n].enabled = true end storage.test_cubes = nil storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(case, r["ok"] == json!(true), "the goal is added ({r})");
    let id = r["result"]["id"].clone();
    let full = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].to_string();
    check!(
        case,
        full.contains("obsidiax-ice-foundry")
            && !full.contains("assembling-machine")
            && !full.contains("electric network"),
        "planned in the burner ice foundry, with no power ({full})"
    );
    let state = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end local o = {{status = g.status, reason = g.reason or "", foundries = 0, frozen = 0, made = 0, job = rec.job and rec.job.describe or ""}} local b = g.block for _, m in ipairs(b and e.surface.find_entities_filtered{{name = "obsidiax-ice-foundry", area = b.area}} or {{}}) do o.foundries = o.foundries + 1 if m.frozen then o.frozen = o.frozen + 1 end local rc = m.get_recipe() if rc and rc.name == "automation-science-pack" then o.made = o.made + m.products_finished end end rcon.print(helpers.table_to_json(o))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 5).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    while num(&now["made"]) < 1.0 && now["status"] != "BLOCKED" && budget.left(w).await? {
        sleep(Duration::from_millis(166)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    budget.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    check!(
        case,
        num(&now["made"]) >= 1.0 && num(&now["foundries"]) >= 2.0 && now["frozen"] == json!(0),
        "warm ice foundries make packs ({now})"
    );
    Ok(format!("burner science: {now}"))
}
