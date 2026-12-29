//! Seed loops, the next science pack and the gold farm.
use super::*;

// The seed loop on a standing burner tower: a farm goal of tree-seed builds the assembler, the filtered arms and the peat feeders,
// and is COMPLETE only once a seed made from the tower's own wood has gone back into it. Growth is hurried by script; nothing else is
// put into the machines by the test, except for the restock check: the engineer's peat taken away, the fuel drill stopped with 100
// peat in its chest and the loop's chests emptied, which must then fill from that chest. `late`: the farm is sited while the seed recipe is disabled (a plain farm), then the recipe is
// enabled and the loop is added around the standing harvest arm and chest; ends once it's built.
// Ticks the hurried trees take to grow. A seed takes 480 and the farm has 17 cells: under 8160 the harvest empties cells faster than
// seeds fill them, which held the export back for the whole wait.
pub(super) const GROWN_IN: u32 = 9000;

pub(in super::super::super) async fn check_seed_loop(w: &World<'_>, late: bool) -> R<String> {
    let case = if late {
        "planets/seed-loop-late"
    } else {
        "planets/seed-loop"
    };
    begin(w, case).await?;
    let t = "burner-agricultural-tower";
    let ai = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface "##;
    let given = [
        ("burner-assembling-machine", 1),
        ("burner-inserter", 12),
        ("burner-mining-drill", 1),
        ("wooden-chest", 8),
        ("peat", 200),
        ("tree-seed", 2),
    ];
    let give = given
        .iter()
        .map(|(n, c)| format!(r#"["{n}"] = {c}"#))
        .collect::<Vec<_>>()
        .join(", ");
    let start = parse(
        &w.lua(&format!(
            r##"{ai}local c = {{x = math.floor(e.position.x) + 0.5, y = math.floor(e.position.y) + 40.5}} for _, x in pairs(s.find_entities_filtered{{area = {{{{c.x - 12, c.y - 12}}, {{c.x + 12, c.y + 12}}}}}}) do if x.type ~= "character" then x.destroy() end end local t = {{}} for x = c.x - 12, c.x + 12 do for y = c.y - 12, c.y + 12 do t[#t + 1] = {{name = "grass-1", position = {{x, y}}}} end end s.set_tiles(t) for _, r in ipairs({{"tree-seed", "burner-inserter", "wooden-chest", "burner-assembling-machine"}}) do e.force.recipes[r].enabled = true end local had = {{}} for n, k in pairs({{{give}}}) do had[n] = e.get_item_count(n) e.insert{{name = n, count = k}} end e.force.recipes["tree-seed"].enabled = {enabled} local drill = e.force.recipes["burner-mining-drill"] local drill_was = drill.enabled drill.enabled = true local tower = s.create_entity{{name = "{t}", position = c, force = e.force}} rcon.print(helpers.table_to_json({{tower = tower.position, unit = tower.unit_number, drill_was = drill_was, had = had}}))"##,
            enabled = !late
        ))
        .await?,
    )?;
    let (tx, ty) = (&start["tower"]["x"], &start["tower"]["y"]);
    let goal = tool(w, "goal", json!({"item": "tree-seed", "x": tx, "y": ty})).await?;
    check!(
        case,
        goal["ok"] == json!(true)
            && goal["result"]["status"] == "ACTIVE"
            && goal["result"]["item"] == "wood",
        "a wood farm on the standing tower ({goal})"
    );
    let gid = goal["result"]["id"].as_str().unwrap_or("").to_string();
    if !late {
        // Building by hand on the tower the goal runs (what a small model kept trying) is refused saying whose it is.
        // (Its ground is the goal's from when the site is chosen, a moment after it is added.)
        for _ in 0..120 {
            let sited = w
                .lua(&format!(
                    r##"{ai}local out = "no" for _, x in ipairs(storage.goals[0].list) do if x.id == "{gid}" and x.farm and x.farm.area then out = "yes" end end rcon.print(out)"##
                ))
                .await?;
            if sited.trim() == "yes" {
                break;
            }
            sleep(Duration::from_millis(250)).await;
        }
        let seen = w.game.poll(0).await?["seq"].as_i64().unwrap_or(0);
        tool(
            w,
            "place",
            json!({"item": "burner-inserter", "x": tx, "y": ty}),
        )
        .await?;
        let mut said = String::new();
        for _ in 0..120 {
            let poll = w.game.poll(seen).await?;
            if let Some(e) = list(&poll["items"])
                .iter()
                .find(|e| e["kind"] == "job_failed" || e["kind"] == "job_done")
            {
                said = e["data"].to_string();
                break;
            }
            sleep(Duration::from_millis(250)).await;
        }
        check!(
            case,
            said.contains(&format!("reserved by your goal {gid}")),
            "a hand-placed inserter on the goal's tower is told whose it is ({said})"
        );
    }
    let status = async || -> R<Value> {
        Ok(tool(w, "goal", json!({"action": "status", "id": gid})).await?["result"].clone())
    };
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let wait = async |what: &str, done: &dyn Fn(&Value) -> bool, hurry: bool| -> R<Value> {
        let mut st = Value::Null;
        for _ in 0..240 {
            if hurry {
                // (From two seeds the farm takes several growths to fill: fast until a farm's worth of seeds is back.)
                let filled = st["seed_loop"]["seed_returned"].as_u64().unwrap_or(0) >= 16;
                let grown_in = if filled { GROWN_IN } else { 60 };
                w.lua(&format!(
                    r##"{ai}for _, p in pairs(s.find_entities_filtered{{name = "tree-plant", position = {{{tx}, {ty}}}, radius = 11}}) do if p.tick_grown > game.tick + {grown_in} then p.tick_grown = game.tick + {grown_in} end end rcon.print(1)"##
                ))
                .await?;
            }
            st = status().await?;
            if done(&st) {
                return Ok(st);
            }
            sleep(Duration::from_millis(250)).await;
        }
        Err(format!("[{case}] {what} ({st})"))
    };
    let g = format!(
        r##"local g for _, x in ipairs(storage.goals[0].list) do if x.id == "{gid}" then g = x end end local F = g.farm "##
    );
    if late {
        let mut plain = false;
        for _ in 0..240 {
            if plain {
                break;
            }
            sleep(Duration::from_millis(250)).await;
            plain = w
                .lua(&format!(
                    r##"{ai}{g}local S = F.site rcon.print(tostring(S ~= nil and s.count_entities_filtered{{name = "burner-inserter", position = S.inserter, radius = 0.5}} == 1 and s.count_entities_filtered{{name = "wooden-chest", position = S.chest, radius = 0.5}} == 1))"##
                ))
                .await?
                == "true";
        }
        let st = status().await?;
        check!(
            case,
            plain && falsy(&st["seed_loop"]),
            "a plain farm without the seed recipe ({st})"
        );
        // (As a farm that had completed before the recipe came.)
        w.lua(&format!(
            r##"{ai}{g}g.status = "COMPLETE" e.force.recipes["tree-seed"].enabled = true mod('farm').research_changed(e.force) rcon.print(1)"##
        ))
        .await?;
    }
    let mut st = wait(
        "the seed loop is built",
        &|s| s["seed_loop"]["built"] == json!(true),
        false,
    )
    .await?;
    check!(
        case,
        !falsy(&st["seed_loop"]["planned"])
            && st["seed_loop"]["seed_returned"] == json!(0)
            && st["status"] == "ACTIVE",
        "built is not complete ({st})"
    );
    // The owner's AI is turned away from the loop's assembler and from taking out of its fuel chests (a live run took the seeds out by
    // hand: 40 crafted, none returned); fuel into a fuel chest is allowed.
    let parts = parse(
        &w.lua(&format!(
            r##"{ai}{g}local o = {{}} for _, p in ipairs(F.loop.parts) do if p.role == "assembler" or p.fuel then o[#o + 1] = {{role = p.role or "fuel", x = p.position.x, y = p.position.y}} end end rcon.print(helpers.table_to_json(o))"##
        ))
        .await?,
    )?;
    let members = list(&parts);
    check!(
        case,
        members.len() >= 2,
        "the loop's assembler and fuel chests are found ({parts})"
    );
    for p in &members {
        let take = w
            .game
            .tool(
                "take",
                json!({"x": p["x"], "y": p["y"], "item": "peat", "count": 1}),
            )
            .await?;
        check!(
            case,
            !take.ok && take.error.contains("seed loop"),
            "take from the loop's {} is refused ({take:?})",
            p["role"]
        );
        if p["role"] == "assembler" {
            let put = w
                .game
                .tool(
                    "insert",
                    json!({"x": p["x"], "y": p["y"], "item": "wood", "count": 1}),
                )
                .await?;
            check!(
                case,
                !put.ok && put.error.contains("seed loop"),
                "insert into the loop's assembler is refused ({put:?})"
            );
            let step = w
                .game
                .tool(
                    "steps",
                    json!({"steps": [{"action": "insert", "x": p["x"], "y": p["y"], "item": "wood", "count": 1}]}),
                )
                .await?;
            check!(
                case,
                !step.ok && step.error.contains("seed loop"),
                "an insert step into the loop's assembler is refused ({step:?})"
            );
        }
    }
    // Every arm picks up from and drops into what it should, filtered. (A harvest arm already standing keeps its own filter: none.)
    let harvest_filter = if late { "nil" } else { r#""wood""# };
    let wired = parse(
        &w.lua(&format!(
            r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == "{gid}" then g = x end end local F = g.farm local E = {{tower = s.find_entities_filtered{{name = "{t}", position = F.site.tower, radius = 0.5}}[1]}} for _, p in ipairs(F.loop.parts) do E[p.role] = s.find_entities_filtered{{name = prototypes.item[p.item].place_result.name, position = p.position, radius = 0.5}}[1] end E.harvest = E.harvest or s.find_entities_filtered{{name = "burner-inserter", position = F.site.inserter, radius = 0.5}}[1] E["harvest-chest"] = E["harvest-chest"] or s.find_entities_filtered{{name = "wooden-chest", position = F.site.chest, radius = 0.5}}[1] local function on(q, x) local b = x.bounding_box return q.x >= b.left_top.x - 0.2 and q.x <= b.right_bottom.x + 0.2 and q.y >= b.left_top.y - 0.2 and q.y <= b.right_bottom.y + 0.2 end local links = {{harvest = {{"tower", "harvest-chest", {harvest_filter}}}, wood = {{"tower", "assembler", "wood"}}, seed = {{"assembler", "tower", "tree-seed"}}}} for _, n in ipairs({{"tower", "assembler", "wood", "seed", "harvest"}}) do links["fuel-" .. n] = {{"fuel-" .. n .. "-chest", n, "peat"}} end local bad, n = {{}}, 0 for role, l in pairs(links) do local a = E[role] n = n + 1 local f = a and a.get_filter(1) local name = f and (type(f) == "string" and f or f.name) if not (a and on(a.pickup_position, E[l[1]]) and on(a.drop_position, E[l[2]]) and name == l[3]) then bad[#bad + 1] = role .. " " .. tostring(name) end end rcon.print(helpers.table_to_json({{n = n, bad = bad, recipe = E.assembler.get_recipe().name}}))"##
        ))
        .await?,
    )?;
    // (`bad` is `{}` when empty, a list otherwise.)
    let none_bad = wired["bad"].as_object().is_some_and(|o| o.is_empty())
        || wired["bad"].as_array().is_some_and(|a| a.is_empty());
    check!(
        case,
        wired["n"] == json!(8) && none_bad && wired["recipe"] == "tree-seed",
        "the circuit's arms ({wired})"
    );
    if !late {
        st = wait(
            "the loop's fuel comes from a drill's chest",
            &|s| {
                s["seed_loop"]["fuel"]
                    .as_str()
                    .is_some_and(|f| f.starts_with("drill:"))
            },
            false,
        )
        .await?;
        let at = st["seed_loop"]["fuel"]
            .as_str()
            .and_then(|f| f.strip_prefix("drill:"))
            .unwrap_or("")
            .to_string();
        // (The drill stopped, so its chest only goes down; nothing else of the engineer's holds peat for the loop.)
        let source = format!(
            r##"local d = s.find_entities_filtered{{type = "mining-drill", position = {{{at}}}, radius = 0.5}}[1] local box = s.find_entities_filtered{{type = "container", position = d.drop_position, radius = 0.3}}[1] "##
        );
        let taken = w
            .lua(&format!(
                r##"{ai}{g}{source}d.disabled_by_script = true local n = e.get_item_count("peat") if n > 0 then e.remove_item{{name = "peat", count = n}} end box.get_inventory(defines.inventory.chest).clear() box.insert{{name = "peat", count = 100}} for _, p in ipairs(F.loop.parts) do if p.fuel then s.find_entities_filtered{{name = "wooden-chest", position = p.position, radius = 0.5}}[1].get_inventory(defines.inventory.chest).clear() end end rcon.print(n)"##
            ))
            .await?;
        let mut now = Value::Null;
        let mut filled = false;
        for _ in 0..240 {
            sleep(Duration::from_millis(250)).await;
            now = parse(
                &w.lua(&format!(
                    r##"{ai}{g}{source}local n, low, sum = 0, 0, 0 for _, p in ipairs(F.loop.parts) do if p.fuel then local k = s.find_entities_filtered{{name = "wooden-chest", position = p.position, radius = 0.5}}[1].get_item_count("peat") n = n + 1 sum = sum + k if k < 5 then low = low + 1 end end end rcon.print(helpers.table_to_json({{n = n, low = low, sum = sum, left = box.get_item_count("peat")}}))"##
                ))
                .await?,
            )?;
            filled = now["n"] == json!(5) && now["low"] == json!(0);
            if filled {
                break;
            }
        }
        check!(
            case,
            filled
                && 100 - now["left"].as_i64().unwrap_or(100) >= now["sum"].as_i64().unwrap_or(101),
            "the loop's chests are stocked from the drill's chest ({now})"
        );
        w.lua(&format!(
            r##"{ai}{source}d.disabled_by_script = false e.insert{{name = "peat", count = {taken}}} rcon.print(1)"##
        ))
        .await?;
        st = wait(
            "a crafted seed returns to the tower and wood is exported",
            &|s| s["status"] == "COMPLETE",
            true,
        )
        .await?;
        let positive = |k: &str| st["seed_loop"][k].as_f64().is_some_and(|n| n > 0.0);
        check!(
            case,
            positive("harvested")
                && positive("seed_crafted")
                && positive("seed_returned")
                && positive("wood_exported"),
            "staged evidence ({st})"
        );
        // Cells beyond what the seeds cover, as where cells x 480 ticks passes the growth time (every tree taken out, no seed
        // on the way), with more than a stack in the tower: the export works all the same.
        w.lua(&format!(
            r##"{ai}{g}local T = s.find_entities_filtered{{name = "{t}", position = F.site.tower, radius = 0.5}}[1] for _, p in pairs(s.find_entities_filtered{{name = F.plant, area = F.area}}) do p.destroy() end T.get_inventory(defines.inventory.agricultural_tower_input).remove{{name = F.seed, count = 1000}} for _, p in ipairs(F.loop.parts) do if p.role == "assembler" then local a = s.find_entities_filtered{{name = prototypes.item[p.item].place_result.name, position = p.position, radius = 0.5}}[1] a.get_inventory(defines.inventory.crafter_input).clear() a.get_output_inventory().clear() end end T.get_inventory(defines.inventory.agricultural_tower_output).insert{{name = F.loop.input, count = 150}} s.find_entities_filtered{{name = "wooden-chest", position = F.site.chest, radius = 0.5}}[1].get_inventory(defines.inventory.chest).clear() rcon.print(1)"##
        ))
        .await?;
        let tick = async || -> R<u64> {
            w.lua("rcon.print(game.tick)")
                .await?
                .parse()
                .map_err(|_| format!("[{case}] no tick"))
        };
        // (Two game minutes: before seeds could cover 16 cells.)
        let end = tick().await? + 7200;
        loop {
            let moved = w
                .lua(&format!(
                    r##"{ai}{g}rcon.print(s.find_entities_filtered{{name = "wooden-chest", position = F.site.chest, radius = 0.5}}[1].get_item_count(F.loop.input))"##
                ))
                .await?;
            if moved.parse::<u32>().is_ok_and(|n| n >= 20) {
                break;
            }
            check!(
                case,
                tick().await? < end,
                "a stack in the tower is exported with cells uncovered ({moved} in the chest)"
            );
            sleep(Duration::from_millis(250)).await;
        }
    }
    tool(w, "goal", json!({"action": "cancel", "id": gid})).await?;
    tool(w, "stop", json!({})).await?;
    let had = given
        .iter()
        .map(|(n, _)| format!(r#"["{n}"] = {}"#, start["had"][*n]))
        .collect::<Vec<_>>()
        .join(", ");
    w.lua(&format!(
        r##"{ai}game.speed = 1 for _, x in pairs(s.find_entities_filtered{{position = {{{tx}, {ty}}}, radius = 12}}) do if x.type ~= "character" then x.destroy() end end for _, x in pairs(rec.built or {{}}) do if x.valid and x.unit_number > {unit} and (x.type == "mining-drill" or x.type == "container") then x.destroy() end end e.force.recipes["burner-mining-drill"].enabled = {drill_was} for n, k in pairs({{{had}}}) do local extra = e.get_item_count(n) - k if extra > 0 then e.remove_item{{name = n, count = extra}} end end rcon.print(1)"##,
        unit = start["unit"],
        drill_was = start["drill_was"]
    ))
    .await?;
    if late {
        return Ok("seed loop added to a plain farm once its recipe was enabled".into());
    }
    Ok(format!(
        "seed loop: fuel chests stocked from a peat drill's chest, {} crafted seed(s) back in the tower, {} wood exported",
        st["seed_loop"]["seed_returned"], st["seed_loop"]["wood_exported"]
    ))
}

// "The next science pack" once the first is automated (a live Qwen run re-added wood-science-pack and never asked for the steam
// pack): research's first_pack_goal names the first lab input with no COMPLETE goal here, and plan and goal's refusal of a technology
// end the same way. While the first pack's goal still runs it has no note (the goal exists); the goal is cancelled again after.
pub(in super::super::super) async fn check_next_pack(w: &World<'_>) -> R<String> {
    let case = "planets/next-pack";
    let note = async |pack: &str| -> R<()> {
        let r = tool(w, "research", json!({})).await?;
        check_match!(
            case,
            r["result"]["first_pack_goal"].as_str().unwrap_or(""),
            &format!("^To automate {pack}, call goal with item {pack}: "),
            "research names the next pack"
        );
        Ok(())
    };
    note("wood-science-pack").await?;
    let added = tool(
        w,
        "goal",
        json!({"item": "wood-science-pack", "per_minute": 1}),
    )
    .await?;
    let id = added["result"]["id"].clone();
    check!(
        case,
        !falsy(&id),
        "the first pack's goal was added ({added})"
    );
    let r = tool(w, "research", json!({})).await?;
    check!(
        case,
        falsy(&r["result"]["first_pack_goal"]),
        "no note while that goal runs ({r})"
    );
    let set = async |id: &Value, status: &str| -> R<()> {
        let out = w
            .lua(&tpl(
                "__ai-engineer-nayfall__ local n = 0 for _, g in pairs(storage.goals[0].list) do if g.id == @ID@ then g.status = @S@ n = n + 1 end end rcon.print(n)",
                &[("ID", &id.to_string()), ("S", &json!(status).to_string())],
            ))
            .await?;
        check!(case, out == "1", "the goal's status set ({out})");
        Ok(())
    };
    set(&id, "COMPLETE").await?;
    note("steam-science-pack").await?;
    let r = tool(w, "plan", json!({"goal": "steam-science-pack"})).await?;
    check!(
        case,
        re(r"^To automate steam-science-pack, call goal with item steam-science-pack: ")?
            .is_match(r["result"]["automate_with"].as_str().unwrap_or("")),
        "plan ends with the next pack's goal ({r})"
    );
    let r = tool(w, "goal", json!({"item": "wood-liquefaction"})).await?;
    check!(
        case,
        r.to_string()
            .contains("To automate steam-science-pack, call goal with item steam-science-pack"),
        "goal's refusal of a technology names the next pack ({r})"
    );
    // (Asked for again, the COMPLETE pack is "more of it" and the answer names the next one.)
    let again = tool(
        w,
        "goal",
        json!({"item": "wood-science-pack", "per_minute": 2}),
    )
    .await?;
    check!(
        case,
        re(r"is already automated \(g\d+ COMPLETE\).*For the next pack: To automate steam-science-pack, call goal with item steam-science-pack")?
            .is_match(again["result"]["already_automated"].as_str().unwrap_or("")),
        "asking again for the finished pack names the next one ({again})"
    );
    set(&again["result"]["id"], "CANCELLED").await?;
    set(&id, "CANCELLED").await?;
    Ok("next pack: wood-science-pack first, nothing while its goal runs, steam-science-pack once it is COMPLETE (research, plan, goal's refusal)".into())
}

// Lignumis's gold-ore is hand-mined three times (stromatolites) and the "recurring by hand" drill and chest then looked at the deep
// gold patch and failed "Unknown entity name: gold-ore" every ten seconds, so feeding a goal never went on (a live wood-lab goal sat
// 35 minutes). A patch the starter's drill can't mine gets no outlet planned and no error.
pub(in super::super::super) async fn check_gold_outlet(w: &World<'_>) -> R<String> {
    let case = "planets/gold-outlet";
    let out = w
        .lua(r##"__ai-engineer-nayfall__ local A = mod('autopilot') local rec = storage.engineers[0] rec.auto = rec.auto or {fails = {}, skip = {}, skipped = {}} local s = rec.auto s.hand_mined = s.hand_mined or {} local was = s.hand_mined["gold-ore"] s.hand_mined["gold-ore"] = 3 local ok, r = pcall(A.recurring_outlet, rec, {count = {}}, "gold-ore", 5) s.hand_mined["gold-ore"] = was rcon.print(helpers.table_to_json({ok = ok, r = tostring(r), patch = A.ore_patch_near(rec, "gold-ore") and true or false, starter = mod('jobs').from_patch("gold-ore", rec) and true or false}))"##)
        .await?;
    let got = parse(&out)?;
    check!(
        case,
        got["ok"] == json!(true)
            && got["r"] == json!("nil")
            && got["patch"] == json!(true)
            && got["starter"] == json!(false),
        "no outlet and no error for gold-ore ({out})"
    );
    Ok("gold outlet: the deep gold patch gets no by-hand drill and chest, and no error".into())
}

// Gold from a farm (docs: the stromatolite plant gives gold-bacteria, which spoil into gold-ore in a minute, and gives its seed back).
// Wild stromatolites removed and gold soil put by script near home, the tower, kit and two seeds given: a goal for gold-plate adds a
// farm goal for gold-bacteria (counted as the gold-ore source, said "farm automated, carried by hand"), the farm plants past the two
// seeds it started with (the seeds the plant gives back are carried to the tower), and gold-plate comes out of the furnace.
pub(in super::super::super) async fn check_gold_farm(w: &World<'_>) -> R<String> {
    let case = "planets/gold-farm";
    begin(w, case).await?;
    let ai = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface "##;
    let given = [
        ("burner-agricultural-tower", 1),
        ("burner-inserter", 8),
        ("wooden-chest", 8),
        ("burner-mining-drill", 1),
        ("stone-furnace", 2),
        ("peat", 200),
        ("gold-stromatolite-seed", 2),
    ];
    let give = given
        .iter()
        .map(|(n, c)| format!(r#"["{n}"] = {c}"#))
        .collect::<Vec<_>>()
        .join(", ");
    let start = parse(
        &w.lua(&format!(
            r##"{ai}local gone = 0 for _, x in pairs(s.find_entities_filtered{{name = {{"gold-stromatolite", "gold-stromatolite-plant"}}}}) do x.destroy() gone = gone + 1 end for _, x in pairs(s.find_entities_filtered{{type = "agricultural-tower"}}) do x.destroy() end storage.sources_seen = nil storage.sources_counts = nil local c = {{x = math.floor(e.position.x) + 0.5, y = math.floor(e.position.y) + 18.5}} for _, x in pairs(s.find_entities_filtered{{area = {{{{c.x - 14, c.y - 14}}, {{c.x + 14, c.y + 14}}}}}}) do if x.type ~= "character" then x.destroy() end end local t = {{}} for x = c.x - 14, c.x + 14 do for y = c.y - 14, c.y + 14 do t[#t + 1] = {{name = (math.abs(x - c.x) <= 6 and math.abs(y - c.y) <= 6) and "natural-gold-soil" or "grass-1", position = {{x, y}}}} end end s.set_tiles(t) for _, r in ipairs({{"burner-agricultural-tower", "burner-inserter", "wooden-chest", "stone-furnace", "burner-mining-drill"}}) do if e.force.recipes[r] then e.force.recipes[r].enabled = true end end local had = {{}} for n, k in pairs({{{give}}}) do had[n] = e.get_item_count(n) e.insert{{name = n, count = k}} end rcon.print(helpers.table_to_json({{gone = gone, at = c, had = had}}))"##
        ))
        .await?,
    )?;
    let goal = tool(w, "goal", json!({"item": "gold-plate", "per_minute": 2})).await?;
    let gid = goal["result"]["id"].as_str().unwrap_or("").to_string();
    check!(
        case,
        !gid.is_empty(),
        "the gold-plate goal was added ({goal})"
    );
    // The farm goal added with it, for what spoils into the ore.
    let farms = parse(
        &w.lua(&format!(
            r##"{ai}local o = {{}} for _, x in ipairs(storage.goals[0].list) do if x.farm then o[#o + 1] = {{id = x.id, item = x.item, seed = x.farm.seed, product = x.farm.product, self_seeding = x.farm.self_seeding, status = x.status}} end end rcon.print(helpers.table_to_json(o))"##
        ))
        .await?,
    )?;
    let farm = list(&farms)
        .into_iter()
        .find(|f| f["product"] == "gold-bacteria" && f["status"] != "CANCELLED")
        .unwrap_or(Value::Null);
    check!(
        case,
        farm["product"] == "gold-bacteria" && farm["self_seeding"] == json!(true),
        "a gold farm goal (gold-bacteria, self-seeding) came with the gold-plate goal ({farms}; {goal})"
    );
    let fid = farm["id"].as_str().unwrap_or("").to_string();
    let first = tool(w, "goal", json!({"action": "status", "id": gid})).await?;
    check!(
        case,
        re(r"gold-ore is farmed by goal g\d+ \(it grows gold-bacteria, which spoils into gold-ore in the harvest chest\) \(the farm is automated; the engineer carries")?
            .is_match(first["result"]["fed"].as_str().unwrap_or("")),
        "the goal says the farm is automated and the carrying is by hand ({first})"
    );
    w.lua("game.speed = 20 rcon.print(1)").await?;
    let mut last_farm = Value::Null;
    let mut max_plants = 0.0;
    let mut state = Value::Null;
    let mut plates = 0.0;
    for _ in 0..600 {
        w.lua(&format!(
            r##"{ai}for _, p in pairs(s.find_entities_filtered{{name = "gold-stromatolite-plant"}}) do if p.tick_grown > game.tick + 60 then p.tick_grown = game.tick + 60 end end rcon.print(1)"##
        ))
        .await?;
        state = parse(
            &w.lua(&format!(
                r##"{ai}local plants = s.count_entities_filtered{{name = "gold-stromatolite-plant"}} local gid = "{gid}" local fid = "{fid}" local o = {{plants = plants, plates = 0, held = e.get_item_count("gold-plate")}} for _, x in ipairs(storage.goals[0].list) do if x.id == gid then o.status = x.status o.reason = x.reason local b = x.block for _, out in ipairs(b and b.outputs or {{}}) do if out.chest then local c = s.find_entities_filtered{{type = "container", force = "player", position = out.chest, radius = 0.5}}[1] if c then o.plates = o.plates + c.get_item_count("gold-plate") end end end elseif x.id == fid then o.farm = x.status o.harvested = x.farm.harvested o.kept = 0 for _, k in pairs(s.find_entities_filtered{{type = "container", force = "player"}}) do local S = x.farm.site and x.farm.site.chest if not (S and math.abs(k.position.x - S.x) < 0.6 and math.abs(k.position.y - S.y) < 0.6) then o.kept = o.kept + k.get_item_count("moist-stromatolite-remnant") end end local c = x.farm.site and s.find_entities_filtered{{type = "container", force = "player", position = x.farm.site.chest, radius = 0.5}}[1] if c then local ci = c.get_inventory(defines.inventory.chest) ci.set_bar(13) local more = c.get_item_count("gold-ore") - 60 if more > 0 then ci.remove{{name = "gold-ore", count = more}} storage.test_ore = (storage.test_ore or 0) + more end o.ore_taken = storage.test_ore o.chest = {{ore = c.get_item_count("gold-ore"), bacteria = c.get_item_count("gold-bacteria"), seeds = c.get_item_count("gold-stromatolite-seed"), remnant = c.get_item_count("moist-stromatolite-remnant")}} end end end o.farms = {{}} for _, x in ipairs(storage.goals[0].list) do if x.farm and x.status ~= "CANCELLED" then o.farms[#o.farms + 1] = x.id .. ":" .. tostring(x.farm.product) .. ":" .. x.status end end o.upkeep = storage.goals[0].upkeep_at o.tick = game.tick o.job = rec.job and rec.job.describe or "" o.auto = rec.auto and rec.auto.status or "" rcon.print(helpers.table_to_json(o))"##
            ))
            .await?,
        )?;
        if state["farm"] != last_farm {
            eprintln!(
                "gold farm: farm goal {} -> {}; {state}",
                last_farm, state["farm"]
            );
            last_farm = state["farm"].clone();
        }
        let p = state["plants"].as_f64().unwrap_or(0.0);
        if p > max_plants {
            max_plants = p;
        }
        plates = state["plates"].as_f64().unwrap_or(0.0) + state["held"].as_f64().unwrap_or(0.0);
        if max_plants > 2.0 && plates > 0.0 && state["kept"].as_f64().unwrap_or(0.0) > 0.0 {
            break;
        }
        sleep(Duration::from_millis(1000)).await;
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let kept = state["kept"].as_f64().unwrap_or(0.0);
    if !(max_plants > 2.0 && plates > 0.0 && kept > 0.0) {
        eprintln!("gold farm: max plants {max_plants}, plates {plates}: {state}");
    }
    check!(
        case,
        max_plants > 2.0,
        "the farm planted past its two starting seeds: seeds the plants gave back went to the tower (most plants at once {max_plants}; {state})"
    );
    check!(
        case,
        plates > 0.0,
        "gold-plate was made from the farm's gold (plates {plates}; {state})"
    );
    // The chest had 12 slots (a bar): as it neared full the engineer carried the remnants (25 a plant) past a stack to a storage
    // chest, and the gold kept coming. Nothing is thrown away.
    check!(
        case,
        kept > 0.0,
        "the harvest chest's surplus remnants were carried to storage so the harvest kept going ({state})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": gid})).await?;
    tool(w, "goal", json!({"action": "cancel", "id": fid})).await?;
    tool(w, "stop", json!({})).await?;
    Ok(format!(
        "gold farm (12-slot chest, {kept} remnants carried to storage, gold kept coming): {} wild stromatolites removed, a goal for gold-plate added farm {fid} (gold-bacteria, self-seeding), up to {max_plants} plants from 2 seeds, {plates} gold-plate made (farm chest {})",
        start["gone"], state["chest"]
    ))
}
