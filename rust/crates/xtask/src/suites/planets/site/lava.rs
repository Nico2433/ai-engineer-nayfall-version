use super::*;

// Obsidiax (its compat pack): a foundry our engineer places within 4 tiles of lava gets Obsidiax's hidden heater (as a player's build
// would) and doesn't freeze; one it places far from lava gets none and freezes; picking up the warm one takes its heater away.
pub(crate) async fn check_lava_heat(w: &World<'_>) -> R<String> {
    let case = "planets/lava-heat";
    let f = "obsidiax-foundry";
    let h = "obsidiax-heat-pipe";
    let ai = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface local U = mod('util') local function lava4(p) local px, py = math.floor(p.x), math.floor(p.y) for dx = -4, 4 do for dy = -4, 4 do if s.get_tile(px + dx, py + dy).name == "lava" then return true end end end return false end local function heat(p, r) return #s.find_entities_filtered{type = {"heat-pipe", "heat-interface", "reactor"}, position = p, radius = r} end "##;
    let at = |p: &Value| format!("{{{}, {}}}", p["x"], p["y"]);
    let state = async |p: &Value| -> R<Value> {
        parse(
            &w.lua(&format!(
                r##"{ai}local f = s.find_entities_filtered{{name = "{f}", position = {a}, radius = 1}}[1] rcon.print(helpers.table_to_json({{placed = f ~= nil, frozen = f and f.frozen or false, heaters = #s.find_entities_filtered{{name = "{h}", position = {a}, radius = 1}}, ours = f and storage.compat_obsidiax and storage.compat_obsidiax.entries[f.unit_number] ~= nil or false}}))"##,
                a = at(p)
            ))
            .await?,
        )
    };
    // Has the engineer place a foundry at p (walking there from beside it) and waits for it to stand.
    let place = async |p: &Value| -> R<()> {
        tool(w, "stop", json!({})).await?;
        w.lua(&format!(r##"{ai}e.insert{{name = "{f}", count = 1}} e.teleport(s.find_non_colliding_position("character", {{{}, {} + 5}}, 10, 0.5)) rcon.print(1)"##, p["x"], p["y"])).await?;
        let r = tool(w, "place", json!({"item": f, "x": p["x"], "y": p["y"]})).await?;
        check!(
            case,
            r["ok"] == json!(true),
            "placing a foundry at {p} starts ({})",
            txt(&r)
        );
        for _ in 0..80 {
            if state(p).await?["placed"] == json!(true) {
                return Ok(());
            }
            sleep(Duration::from_millis(250)).await;
        }
        Err(format!("The engineer didn't place the foundry at {p}"))
    };
    let spots = parse(
        &w.lua(&format!(
            r##"{ai}local near, far local why = {{lava = 0, spot = 0, lava4 = 0, heat = 0, build = 0}} local function ok(q, w) if not q then why.spot = why.spot + 1 return false end if lava4(q) ~= w then why.lava4 = why.lava4 + 1 return false end if heat(q, 12) > 0 then why.heat = why.heat + 1 return false end if not s.can_place_entity{{name = "{f}", position = q, force = e.force}} then why.build = why.build + 1 return false end return true end local shore = {{}} for _, t in ipairs(s.find_tiles_filtered{{name = "lava", position = e.position, radius = 150}}) do local x, y = t.position.x, t.position.y for _, d in ipairs({{{{1, 0}}, {{-1, 0}}, {{0, 1}}, {{0, -1}}}}) do if s.get_tile(x + d[1], y + d[2]).name ~= "lava" then shore[#shore + 1] = {{x = x + 0.5, y = y + 0.5, d = (x - e.position.x) ^ 2 + (y - e.position.y) ^ 2}} break end end end table.sort(shore, function(a, b) return a.d < b.d end) for i = 1, math.min(#shore, 300) do local t = shore[i] why.lava = why.lava + 1 local q = s.find_non_colliding_position("{f}", t, 6, 1) if ok(q, true) then near = q break end end for r = 16, 160, 16 do for _, d in ipairs({{{{0, -1}}, {{1, 0}}, {{0, 1}}, {{-1, 0}}, {{1, -1}}, {{1, 1}}, {{-1, 1}}, {{-1, -1}}}}) do local q = s.find_non_colliding_position("{f}", {{e.position.x + r * d[1], e.position.y + r * d[2]}}, 6, 1) if not far and ok(q, false) then far = q end end end rcon.print(helpers.table_to_json({{near = near or false, far = far or false, why = why}}))"##
        ))
        .await?,
    )?;
    check!(
        case,
        !falsy(&spots["near"]) && !falsy(&spots["far"]),
        "foundry spots by lava and away from it ({spots})"
    );
    // Far first: how long it takes to freeze is how long the near one must stay warm.
    place(&spots["far"]).await?;
    let start = Instant::now();
    let mut far = state(&spots["far"]).await?;
    while far["frozen"] != json!(true) && start.elapsed() < Duration::from_millis(30000) {
        sleep(Duration::from_millis(250)).await;
        far = state(&spots["far"]).await?;
    }
    let took = start.elapsed().as_millis() as u64;
    check!(
        case,
        far["frozen"] == json!(true) && far["heaters"] == json!(0) && falsy(&far["ours"]),
        "a foundry far from lava gets no heater and freezes ({far})"
    );
    place(&spots["near"]).await?;
    sleep(Duration::from_millis(took.max(3000) + 2000)).await;
    let near = state(&spots["near"]).await?;
    check!(
        case,
        near["placed"] == json!(true)
            && falsy(&near["frozen"])
            && near["heaters"] == json!(1)
            && !falsy(&near["ours"]),
        "a foundry within 4 tiles of lava gets Obsidiax's heater and stays warm ({near} at {})",
        spots["near"]
    );
    // Observe doesn't list the hidden heater as a building.
    let seen = tool(w, "observe", json!({"radius": 12})).await?;
    check!(
        case,
        seen["ok"] == json!(true) && !seen["result"].to_string().contains(h),
        "observe leaves out {h} ({})",
        txt(&seen)
    );
    // Gone without an event (destroyed by script): the heater left behind goes to the building rebuilt there. Died (on_entity_died):
    // its heater goes at once, and the rebuilt one gets a new one. Each checked after a full round of the pack's tick (one entry a tick).
    let kill = async |how: &str| -> R<Value> {
        parse(
            &w.lua(&format!(
                r##"{ai}local f = s.find_entities_filtered{{name = "{f}", position = {a}, radius = 1}}[1] f.{how}() rcon.print(helpers.table_to_json({{heaters = #s.find_entities_filtered{{name = "{h}", position = {a}, radius = 1}}}}))"##,
                a = at(&spots["near"])
            ))
            .await?,
        )
    };
    let rounds = async || -> R<()> {
        let n = number(&w.lua(&format!(r##"{ai}rcon.print(storage.compat_obsidiax and #storage.compat_obsidiax.keys or 0)"##)).await?);
        sleep(Duration::from_millis(
            (2000.0_f64).max((n + 1.0) / 60.0 * 1000.0 * 2.0) as u64,
        ))
        .await;
        Ok(())
    };
    let destroyed = kill("destroy").await?;
    check_eq!(
        case,
        destroyed["heaters"],
        json!(1),
        "a foundry destroyed by script leaves its heater until something happens"
    );
    place(&spots["near"]).await?;
    rounds().await?;
    let rebuilt = state(&spots["near"]).await?;
    check!(
        case,
        rebuilt["placed"] == json!(true)
            && falsy(&rebuilt["frozen"])
            && rebuilt["heaters"] == json!(1)
            && !falsy(&rebuilt["ours"]),
        "a foundry rebuilt where one was destroyed by script is heated ({rebuilt})"
    );
    let died = kill("die").await?;
    check_eq!(
        case,
        died["heaters"],
        json!(0),
        "a foundry that dies takes its heater with it (on_entity_died)"
    );
    place(&spots["near"]).await?;
    rounds().await?;
    let again = state(&spots["near"]).await?;
    check!(
        case,
        again["placed"] == json!(true)
            && falsy(&again["frozen"])
            && again["heaters"] == json!(1)
            && !falsy(&again["ours"]),
        "a foundry rebuilt where one died is heated ({again})"
    );
    tool(w, "stop", json!({})).await?;
    let up = tool(
        w,
        "pick_up",
        json!({"x": spots["near"]["x"], "y": spots["near"]["y"]}),
    )
    .await?;
    check!(
        case,
        up["ok"] == json!(true),
        "picking the warm foundry up starts ({})",
        txt(&up)
    );
    let mut gone = near.clone();
    for _ in 0..80 {
        if gone["placed"] != json!(true) {
            break;
        }
        sleep(Duration::from_millis(250)).await;
        gone = state(&spots["near"]).await?;
    }
    check!(
        case,
        gone["placed"] != json!(true) && gone["heaters"] == json!(0),
        "its heater goes with it ({gone})"
    );
    tool(w, "stop", json!({})).await?;
    Ok(format!(
        "lava heat: far foundry at ({},{}) froze in {:.1} s with no heater; near one at ({},{}) warm with its heater, still after being destroyed or dying and rebuilt; not in observe; heater removed on pickup",
        spots["far"]["x"],
        spots["far"]["y"],
        took as f64 / 1000.0,
        spots["near"]["x"],
        spots["near"]["y"]
    ))
}

// Obsidiax from a start with nothing granted (the eval milestone's: the starter chest's, the kit, nothing inserted), after the first by-action
// research (the milestone fixture's walk gets that far): a red-science goal makes the ice foundries' cubes by machine, where the wild plants
// give them and the plates, and runs to measured packs. A new server: the goal builds. Asserts the foundry that smelts the bacteria by hand
// stays warm and works, cubes reach the engineer, the ice foundries burn fuel, packs come out; then the starved-wait text (goals.note_waiting).
pub(crate) async fn check_cube_fuel(w: &World<'_>) -> R<String> {
    let case = "planets/cube-fuel";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    let held = w.lua(&format!(r##"{ai}local c = {{}} for k, v in pairs(e.get_main_inventory().get_contents()) do c[#c + 1] = v.name .. "=" .. v.count end table.sort(c) rcon.print(table.concat(c, ","))"##)).await?;
    check!(
        case,
        held == "stone-furnace=1,wood=1",
        "nothing granted: the kit only ({held})"
    );
    w.lua(&format!(r##"{ai}f.technologies["obsidiax-welcome"].researched = true storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(
        case,
        r["ok"] == json!(true) && r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE, not blocked on the cubes ({r})"
    );
    let id = r["result"]["id"].clone();
    let full = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].to_string();
    check!(
        case,
        full.contains("research copper-bacteria-basic")
            && full.contains(
                "obsidiax-ice-foundry burns obsidiax-obsidian-cube: made by copper-bacteria-basic"
            ),
        "the plan researches the cube recipes and says what burns them ({full})"
    );
    let state = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end local o = {{status = g.status, reason = g.reason or "", waiting = g.waiting and mod('words.init').say(g.waiting.text) or "", cubes_held = e.get_item_count("obsidiax-obsidian-cube"), hand = 0, hand_cubes = 0, ice = 0, ice_fuelled = 0, frozen = 0, made = 0}} for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = {{"obsidiax-foundry", "obsidiax-ice-foundry"}}}}) do local rc = m.get_recipe() if m.name == "obsidiax-foundry" then o.hand = o.hand + 1 if rc and rc.name:find("bacteria%-basic") then o.hand_cubes = o.hand_cubes + m.products_finished end else o.ice = o.ice + 1 if not m.get_fuel_inventory().is_empty() or m.burner.remaining_burning_fuel > 0 then o.ice_fuelled = o.ice_fuelled + 1 end if rc and rc.name == "automation-science-pack" then o.made = o.made + m.products_finished end end if m.frozen then o.frozen = o.frozen + 1 end end rcon.print(helpers.table_to_json(o))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 23).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    let mut waited = String::new();
    let mut max_hand = 0.0f64;
    while now["status"] != "COMPLETE" && now["status"] != "BLOCKED" && budget.left(w).await? {
        sleep(Duration::from_millis(333)).await;
        now = parse(&w.lua(&state).await?)?;
        max_hand = max_hand.max(num(&now["hand_cubes"]));
        if waited.is_empty() && now["waiting"].as_str().is_some_and(|t| !t.is_empty()) {
            waited = now["waiting"].as_str().unwrap_or("").to_string();
        }
    }
    budget.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let finished =
        tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].to_string();
    check!(
        case,
        now["status"] != "BLOCKED" && num(&now["made"]) >= 1.0,
        "the goal makes its packs in the ice foundry and isn't blocked ({now}; first wait: {waited}; {finished})"
    );
    check!(
        case,
        num(&now["hand"]) >= 1.0 && max_hand >= 1.0 && num(&now["cubes_held"]) >= 1.0,
        "cubes are made by a foundry smelting the bacteria (warm) and reach the engineer ({now})"
    );
    check!(
        case,
        num(&now["ice"]) >= 2.0 && num(&now["ice_fuelled"]) >= 2.0 && num(&now["frozen"]) == 0.0,
        "the ice foundries are fuelled and warm ({now})"
    );
    if now["status"] == "COMPLETE" {
        check!(
            case,
            num(&now["made"]) >= 1.0,
            "packs made by the ice foundries ({now})"
        );
    }
    // Starved wait: an ACTIVE goal with no job and a material nothing gives says so (its status), and turns BLOCKED after ten minutes.
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    let starved = w.lua(&format!(
        r##"{ai}local G = mod('goals') local g = {{id = "gx", item = "iron-plate", surface = e.surface.name, status = "ACTIVE", origin = "PLAYER", rate = 6, tasks = {{}}, trace = {{}}}} G.note_waiting(rec, g, nil, "needs iron-rock-bacteria to smelt iron-plate, and there's none within 256 tiles") local first = G.describe(g).waiting g.waiting.since = game.tick - G.WAIT_BLOCK_TICKS - 1 G.note_waiting(rec, g, nil, "needs iron-rock-bacteria to smelt iron-plate, and there's none within 256 tiles") rcon.print(helpers.table_to_json({{first = first, status = g.status, reason = g.reason}}))"##
    )).await?;
    let sv = parse(&starved)?;
    check!(
        case,
        sv["first"]
            .as_str()
            .is_some_and(|t| t.starts_with("waiting: needs iron-rock-bacteria to smelt iron-plate"))
            && sv["status"] == "BLOCKED"
            && sv["reason"]
                .as_str()
                .is_some_and(|t| t.starts_with("NO_MATERIAL")),
        "an active goal starved of a material shows 'waiting: …', then BLOCKED NO_MATERIAL ({starved})"
    );
    Ok(format!(
        "cube fuel (no gifts): {now}; first wait seen: {}; starved goal: {}",
        if waited.is_empty() { "none" } else { &waited },
        sv["first"]
    ))
}

// The same start with the starter chest's cubes taken out (what a model that spent them leaves): the foundry burns only cubes and cubes come
// out of smelting in it, a cycle no fuel breaks. The goal must not nest to "can't work out how to get it" and sit silent: its plates come
// from the stone furnace's recipe meanwhile, and its status says the cycle and the one thing that starts it (cubes, once, from the
// chest or the owner), turning BLOCKED when nothing changes. Prints the fuels the foundry takes (from the prototypes).
pub(crate) async fn check_cube_cycle(w: &World<'_>, keep: u32, in_tower: bool) -> R<String> {
    let case = "planets/cube-cycle";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    let fuels = w.lua(&format!(r##"{ai}local R = mod('reach') local o = {{}} local b = R.burner(prototypes.entity["obsidiax-foundry"]) for _, x in ipairs(R.fuels()) do if R.burns(b, x.name) then o[#o + 1] = x.name end end table.sort(o) rcon.print(table.concat(o, ","))"##)).await?;
    check!(
        case,
        fuels == "obsidiax-obsidian-cube",
        "the foundry takes only cubes ({fuels})"
    );
    let taken = w.lua(&format!(r##"{ai}local n = 0 for _, c in pairs(e.surface.find_entities_filtered{{type = "container", force = "neutral"}}) do n = n + c.remove_item{{name = "obsidiax-obsidian-cube", count = 1000}} end rcon.print(n .. " " .. e.get_item_count("obsidiax-obsidian-cube"))"##)).await?;
    check!(
        case,
        taken.ends_with(" 0") && !taken.starts_with("0 "),
        "the chest's cubes taken out, none held ({taken})"
    );
    // (`in_tower`: what a model does with them, the engineer's own agricultural tower fuelled by hand with all ten: the goal takes 2 back out of it.)
    if in_tower {
        let put = w.lua(&format!(r##"{ai}local t = e.surface.create_entity{{name = "obsidiax-agricultural-tower", position = e.surface.find_non_colliding_position("obsidiax-agricultural-tower", e.position, 30, 1), force = f}} t.insert{{name = "obsidiax-obsidian-cube", count = 10}} rec.built = rec.built or {{}} rec.built[t.unit_number] = t rcon.print(t.get_fuel_inventory().get_item_count("obsidiax-obsidian-cube") .. " " .. e.get_item_count("obsidiax-obsidian-cube"))"##)).await?;
        check!(
            case,
            put == "10 0",
            "ten cubes in the tower's fuel slot, none held or in a chest ({put})"
        );
    }
    // (With `keep`, that few put back: enough to start the foundry once, the bootstrap that needs no other fuel.)
    if keep > 0 {
        w.lua(&format!(r##"{ai}for _, c in pairs(e.surface.find_entities_filtered{{type = "container", force = "neutral"}}) do if c.get_inventory(defines.inventory.chest).can_insert{{name = "obsidiax-obsidian-cube", count = {keep}}} and c.get_item_count("lucky-coin") > 0 then c.insert{{name = "obsidiax-obsidian-cube", count = {keep}}} break end end rcon.print(1)"##)).await?;
    }
    w.lua(&format!(r##"{ai}f.technologies["obsidiax-welcome"].researched = true storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end rcon.print(helpers.table_to_json({{status = g.status, reason = g.reason or "", waiting = g.waiting and mod('words.init').say(g.waiting.text) or "", cubes = e.get_item_count("obsidiax-obsidian-cube"), plates = e.get_item_count("iron-plate"), job = rec.job and rec.job.describe or ""}}))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 28).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    let mut seen: Vec<String> = vec![];
    while now["status"] != "BLOCKED" && now["status"] != "COMPLETE" && budget.left(w).await? {
        sleep(Duration::from_millis(333)).await;
        now = parse(&w.lua(&state).await?)?;
        for k in ["waiting", "job"] {
            if let Some(t) = now[k].as_str().filter(|t| !t.is_empty())
                && !seen.iter().any(|x| x == t)
            {
                seen.push(t.to_string());
            }
        }
    }
    budget.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    if keep > 0 || in_tower {
        let made = w.lua(&format!(r##"{ai}local n = 0 for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-foundry"}}) do n = n + m.products_finished end rcon.print(n .. " " .. e.get_item_count("obsidiax-obsidian-cube"))"##)).await?;
        tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
        check!(
            case,
            now["status"] == "COMPLETE" && !made.starts_with("0 "),
            "{keep} chest cubes are enough to start the foundry: the goal completes ({now}, foundry crafts and cubes held: {made})"
        );
        return Ok(format!(
            "cube bootstrap from {keep} chest cubes: {now}; foundry crafts and cubes held {made}"
        ));
    }
    let all = seen.join(" | ");
    let reason = now["reason"].as_str().unwrap_or("").to_string();
    check!(
        case,
        !all.contains("can't work out how to get it")
            && !reason.contains("can't work out how to get it"),
        "no silent nesting ({all} {reason})"
    );
    let said = format!("{all} {reason}");
    check!(
        case,
        said.contains("(cycle)") && said.contains("starter chest or your owner"),
        "the cycle is named with the one-time thing needed ({said})"
    );
    check!(
        case,
        now["status"] == "BLOCKED" || now["status"] == "ACTIVE",
        "ends BLOCKED or still saying so ({now})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!(
        "cube cycle (foundry fuels: {fuels}): {now}; said: {}",
        seen.last().cloned().unwrap_or_default()
    ))
}

// Obsidiax with home moved far from the lava (the generated land point farthest from the lava, 40 tiles or more): the burner column of a red-science goal
// is still placed where every part stays warm (the shore is searched at sampled lava tiles round home, not only the nearest one), or, if it
// can't be, the goal says how far the nearest lava is. Run until the column is placed or the goal blocks.
pub(crate) async fn check_far_lava(w: &World<'_>) -> R<String> {
    let case = "planets/far-lava";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    let moved = w.lua(&format!(r##"{ai}local s = e.surface local R = mod('power') local c = f.get_spawn_position(s) local best, bd = nil, 0 for r = 30, 150, 20 do for a = 0, 340, 20 do local p = {{x = math.floor(c.x + r * math.cos(math.rad(a))) + 0.5, y = math.floor(c.y + r * math.sin(math.rad(a))) + 0.5}} if s.is_chunk_generated({{math.floor(p.x / 32), math.floor(p.y / 32)}}) and not s.get_tile(p.x, p.y).collides_with("water_tile") and s.can_place_entity{{name = "obsidiax-foundry", position = p}} then local _, d = R.nearest_water(s, p, 256, "lava") if d and d > bd then best, bd = p, d end end end end if not best then rcon.print("none") return end e.teleport(best) rec.auto = rec.auto or {{fails = {{}}, skip = {{}}, skipped = {{}}}} rec.auto.home = best local lava = R.tiles_of("lava") local t = {{}} for _, tl in ipairs(s.find_tiles_filtered{{name = lava, position = best, radius = 170}}) do t[#t + 1] = {{name = "obsidiax-tile", position = tl.position}} end s.set_tiles(t) local pond = nil for _, d in ipairs({{{{60, 0}}, {{-60, 0}}, {{0, 60}}, {{0, -60}}, {{45, 45}}, {{-45, -45}}}}) do local q = {{x = math.floor(best.x + d[1]), y = math.floor(best.y + d[2])}} local ok = true for dx = -4, 9 do for dy = -4, 9 do local tl = s.get_tile(q.x + dx, q.y + dy) if not tl.valid or tl.collides_with("water_tile") then ok = false end end end if ok and not pond and s.is_chunk_generated({{math.floor(q.x / 32), math.floor(q.y / 32)}}) then pond = q end end if pond then local pt = {{}} for dx = 0, 4 do for dy = 0, 4 do pt[#pt + 1] = {{name = lava[1], position = {{pond.x + dx, pond.y + dy}}}} end end s.set_tiles(pt) end local _, d2 = R.nearest_water(s, best, 256, "lava") rcon.print(math.floor(best.x) .. "," .. math.floor(best.y) .. " lava " .. math.floor(d2 or -1) .. " (was " .. math.floor(bd) .. ", " .. #t .. " tiles removed, a 5x5 pond at " .. tostring(pond and pond.x) .. "," .. tostring(pond and pond.y) .. ")")"##)).await?;
    check!(
        case,
        moved != "none",
        "a spot 55+ tiles from the lava ({moved})"
    );
    w.lua(&format!(r##"{ai}f.technologies["obsidiax-welcome"].researched = true storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end local o = {{status = g.status, reason = g.reason or "", placed = g.block ~= nil, frozen = 0, ice = 0}} for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-ice-foundry"}}) do o.ice = o.ice + 1 if m.frozen then o.frozen = o.frozen + 1 end end rcon.print(helpers.table_to_json(o))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 20).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    while now["status"] != "BLOCKED" && now["placed"] != json!(true) && budget.left(w).await? {
        sleep(Duration::from_millis(333)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    budget.done(w, case).await?;
    // (A little longer once placed: the machines go up warm.)
    let settle = GameWait::start(w, 3).await?;
    while settle.left(w).await? {
        if now["status"] == "BLOCKED" || num(&now["ice"]) >= 2.0 {
            break;
        }
        sleep(Duration::from_millis(333)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let reason = now["reason"].as_str().unwrap_or("").to_string();
    check!(
        case,
        now["placed"] == json!(true)
            || (reason.contains("NO_PLACEMENT") && reason.contains("the nearest lava is")),
        "the column is placed warm, or the block names the nearest lava ({moved}: {now})"
    );
    check!(
        case,
        num(&now["frozen"]) == 0.0 && (num(&now["ice"]) >= 1.0 || now["placed"] != json!(true)),
        "nothing built froze, and where the column is placed something is built ({now})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!("far lava ({moved}): {now}"))
}
