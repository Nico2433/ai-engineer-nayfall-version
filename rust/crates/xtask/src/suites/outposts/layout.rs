use super::*;
use crate::suites::util::OwnSave;

/// The planner's calls timed one by one on a copy of the goal (no search state shared with the real one).
pub(super) async fn time_planner(case: &str, w: &World<'_>, id: &str) -> R<()> {
    // (A copy of the goal in storage, stepped in batches of calls: an rcon answer holds about 4 KB.)
    in_mod(
        w,
        &tpl(
            concat!(
                r#"local goal for _, x in pairs(storage.goals[0].list) do if x.id == "@id@" then goal = x end end local O = goal.outpost local c = {} "#,
                r#"for _, k in ipairs({"resource", "product", "at", "rate_s", "drills_asked", "whole", "home", "seed_from", "seed"}) do c[k] = O[k] end storage.test_copy = {outpost = c, tasks = {{}}, trace = {}} storage.test_calls, storage.test_saved = 0, nil rcon.print(1)"#,
            ),
            &[("id", &id)],
        ),
    )
    .await?;
    let call =
        Regex::new(r"call (\d+) (\S+): .*?Duration: ([\d.]+)ms").map_err(|e| e.to_string())?;
    let end = Regex::new(r"END .*").map_err(|e| e.to_string())?;
    let mut times: Vec<f64> = vec![];
    let mut slow: Vec<String> = vec![];
    let mut result = String::new();
    let mut batch = 0;
    let saves = case == "outposts/electric";
    let mut saved = false;
    while batch < 20 && result.is_empty() {
        let out = w
            .lua(&format!(
                "{}{}",
                lua_mod(r#"M.O = mod('outpost') M.C = mod('cells')"#),
                &tpl(concat!(
                    r#"local rec = storage.engineers[0] local copy = storage.test_copy local done, code, why, n = false, nil, nil, 0 "#,
                    r#"while not done and not code and n < 40 and storage.test_calls < 600 do n = n + 1 storage.test_calls = storage.test_calls + 1 local Oc = copy.outpost local st = Oc.search and (Oc.search.stage .. tostring(Oc.search.phase or "")) or (Oc.mode and "mode" or (Oc.pre and (Oc.pre.mode and (Oc.kit_belt and "kit-final" or Oc.kit_tmp and "kit-belt" or Oc.kit_ins and "kit-tmp" or Oc.kit_names and "kit-ins" or Oc.kit_b and "kit-ins0" or "kit-cell") or "drill") or (Oc.seed and "pick" or "seed"))) "#,
                    r#"local p = helpers.create_profiler() done, code, why = M.O.step(rec, copy, {}, M.C) p.stop() rcon.print({"", "call ", storage.test_calls, " ", st, ": ", p}) "#,
                    r#"if Oc.search and Oc.search.chk and not storage.test_saved and @save@ then storage.test_saved = true rcon.print("SAVE") break end end "#,
                    r#"if done or code or storage.test_calls >= 600 then rcon.print("END done " .. tostring(done) .. " code " .. tostring(code) .. " calls " .. storage.test_calls .. " " .. tostring(why)) end"#,
                ), &[("save", &saves)])
            ))
            .await?;
        // (A save while the search holds a candidate between its calls, as an autosave may: a function kept there stops the game.)
        if out.lines().any(|l| l.trim() == "SAVE") {
            let save = OwnSave::new("outposts-mid-search")?;
            w.server.keep_save(&save).await?;
            saved = true;
        }
        for m in call.captures_iter(&out) {
            let ms = number(&m[3]);
            times.push(ms);
            if ms > 2.5 {
                slow.push(format!("{}#{} {}", &m[2], &m[1], &m[3]));
            }
        }
        result = end
            .find(&out)
            .map(|m| m.as_str().to_string())
            .unwrap_or_default();
        batch += 1;
    }
    if !slow.is_empty() {
        println!("  slow calls: {}", slow.join(", "));
    }
    check_match!(
        case,
        result,
        "^END done true",
        "the planner copy reached a layout: {result}"
    );
    check!(case, !times.is_empty(), "the planner's calls were timed");
    check!(case, saved == saves, "saved in the middle of the search");
    let key = format!("{case} planner {id}");
    let mut sorted = timing::best(&key, &times);
    sorted.sort_by(f64::total_cmp);
    let most = sorted[sorted.len() - 1];
    println!(
        "  planner: {} calls, the longest {most:.1} ms, p95 {:.1} ms, all {:.1} ms; {result}",
        times.len(),
        sorted[(sorted.len() as f64 * 0.95) as usize],
        times.iter().sum::<f64>()
    );
    // (Each call is one slice of the tick's shared budget, as fluid_line's: the second longest under 3 ms and the longest under 6, a
    // single sample over 3 ms in some hundreds being the host's jitter.)
    let second = if sorted.len() > 1 {
        sorted[sorted.len() - 2]
    } else {
        most
    };
    timing::check(
        case,
        &key,
        second <= 3.0 && most <= 6.0,
        format!(
            "no call of the planner takes long: the longest {most:.1} ms, the second {second:.1} (limits 6 and 3)"
        ),
    )?;
    Ok(())
}

/// A diagonal, one tile wide: no row of burner drills on one side of a belt has two drills on it, so two shifted rows (one each side
/// of the belt) share one outlet chest. A second patch of iron (unselected) stands 3 tiles off the diagonal's side; its ore must
/// stay as it was.
pub(super) async fn diagonal(w: &World<'_>) -> R<String> {
    let c = "outposts/diagonal";
    let shape = "for t = 0, 17 do put(o.x + 40 + t, o.y + -30 + t) end for x = 0, 3 do for y = 0, 3 do put(o.x + 49 + x, o.y + -30 - 1 + y - 6) end end";
    println!(
        "  {}",
        fixture(w, "a diagonal with an unselected block beside it", shape).await?
    );
    give(w, burner_kit()).await?;
    let (x, y) = home_at(w, 40.0, -30.0).await?;
    let sum_block = async || {
        in_mod(
            w,
            &tpl(
                concat!(
                    r#"local s = storage.engineers[0].entity.surface local t, n = 0, 0 "#,
                    r#"for _, r in pairs(s.find_entities_filtered{name = "iron-ore", area = {{@x0@, @y0@}, {@x1@, @y1@}}}) do t = t + r.amount n = n + 1 end rcon.print(n .. " " .. t)"#,
                ),
                &[
                    ("x0", &(x + 9.0)),
                    ("y0", &(y - 7.0)),
                    ("x1", &(x + 13.0)),
                    ("y1", &(y - 3.0)),
                ],
            ),
        )
        .await
    };
    let before = sum_block().await?;
    let (id, result) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    println!("  goal {id}: {}", cut(&stringify(&result), 300));
    check!(
        c,
        result["per_second"].as_f64() == Some(0.5),
        "shows items/s: {}",
        show(&result["per_second"])
    );
    time_planner(c, w, &id).await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "COMPLETE, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    let st = state(w, &id).await?;
    println!("  state: {}", stringify(&st));
    check_eq!(c, st["mode"], json!("burner"), "mode");
    check_eq!(c, num(&st["rows"]), 2.0, "two shifted rows");
    check_eq!(
        c,
        num(&st["drills"]),
        2.0,
        "two drills (0.5/s at 0.25/s each)"
    );
    check_eq!(c, num(&st["onto"]), 2.0, "every drill drops onto the belt");
    check_eq!(c, num(&st["fed"]), 2.0, "every burner drill has fuel");
    check_eq!(
        c,
        keys(&st["chest"]),
        vec!["iron-ore".to_string()],
        "only ore in the chest: {}",
        stringify(&st["chest"])
    );
    let fuel = list(&st["fuel_chests"]);
    check!(
        c,
        fuel.len() == 2 && fuel.iter().all(|f| keys(f).iter().all(|k| k == "coal")),
        "fuel chests hold only coal: {}",
        stringify(&st["fuel_chests"])
    );
    check!(
        c,
        measured_enough(&st),
        "{:.2}/s measured over a game minute, wanted {}/s",
        num(&st["measured"]),
        show(&st["expect"])
    );
    check_match!(
        c,
        text(&g["reason"]),
        r"measured [\d.]+ iron-ore/s",
        "completion names the measure: {}",
        show(&g["reason"])
    );
    let after = sum_block().await?;
    check_eq!(
        c,
        after,
        before,
        "the unselected block untouched ({before} -> {after})"
    );
    let lane = in_goal(
        w,
        &id,
        concat!(
            r#"local n = 0 for _, i in pairs(s.find_entities_filtered{type = "inserter", force = "player"}) do local t = i.drop_target "#,
            r#"if t and t.type == "mining-drill" then n = n + 1 end end rcon.print(n)"#,
        ),
        &[],
    )
    .await?;
    check_eq!(
        c,
        number(&lane),
        2.0,
        "an inserter from the fuel lane into each drill"
    );
    Ok(format!(
        "two shifted rows into one chest: {:.2}/s measured (asked 0.5), the block beside it unchanged ({after})",
        num(&st["measured"])
    ))
}

pub(super) async fn half(w: &World<'_>) -> R<String> {
    let c = "outposts/half";
    println!("  {}", fixture(w, "a 30x24 block", BLOCK).await?);
    give(w, burner_kit()).await?;
    let (x, y) = home_at(w, 44.0, -28.0).await?;
    let (full, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 1, "x": x, "y": y}),
    )
    .await?;
    time_planner(c, w, &full).await?;
    let gf = until(w, &full).await?;
    check!(
        c,
        gf["status"] == "COMPLETE",
        "full: {} {}",
        show(&gf["status"]),
        show(&gf["reason"])
    );
    let a = state(w, &full).await?;
    let (half, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    let gh = until(w, &half).await?;
    check!(
        c,
        gh["status"] == "COMPLETE",
        "half: {} {}",
        show(&gh["status"]),
        show(&gh["reason"])
    );
    let b = state(w, &half).await?;
    println!(
        "  1/s: {} drills, {} rows, outlet {}, {:.2}/s; 0.5/s: {} drills, {} rows, {:.2}/s",
        show(&a["drills"]),
        show(&a["rows"]),
        show(&a["outlet"]),
        num(&a["measured"]),
        show(&b["drills"]),
        show(&b["rows"]),
        num(&b["measured"])
    );
    check_eq!(c, num(&a["drills"]), 4.0, "1/s is four burner drills");
    check_eq!(
        c,
        num(&b["drills"]),
        2.0,
        "half the rate is half the drills"
    );
    check!(
        c,
        measured_enough(&a) && measured_enough(&b),
        "both deliver what they mine"
    );
    // The whole patch asked: as many drills as one belt takes (the outlet's limit), planned only (checked, then cancelled).
    let (whole, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "whole": true, "x": x, "y": y}),
    )
    .await?;
    let g = until_stop(w, &whole, |g| {
        g["status"] != "ACTIVE" || text(&g["fed"]).starts_with("mined by its own")
    })
    .await?;
    let n = state(w, &whole).await?;
    println!(
        "  whole: {} drills planned ({})",
        show(&n["n"]),
        show(&g["status"])
    );
    check!(
        c,
        num(&n["n"]) >= 4.0,
        "whole asks for the most one belt and outlet take ({})",
        show(&n["n"])
    );
    // The patch is left free: drills only where asked (4 + 2 + the whole's), never more than planned in all.
    Ok(format!(
        "1/s: {} drills, 0.5/s: {} drills ({:.2}/s measured), whole plans {}",
        show(&a["drills"]),
        show(&b["drills"]),
        num(&b["measured"]),
        show(&n["n"])
    ))
}

pub(super) async fn enable_fast_inserter(w: &World<'_>) -> R<()> {
    w.lua(r#"game.forces.player.recipes["fast-inserter"].enabled = true rcon.print(1)"#)
        .await?;
    Ok(())
}

pub(super) async fn electric(w: &World<'_>) -> R<String> {
    electric_run(w, "outposts/electric", false).await
}

/// The same far from the grid, with medium and big poles unlocked and in the pack: big ones for the way, and medium
/// at the drills where the field takes fewer of them.
pub(super) async fn bigpoles(w: &World<'_>) -> R<String> {
    electric_run(w, "outposts/bigpoles", true).await
}

async fn electric_run(w: &World<'_>, c: &str, big: bool) -> R<String> {
    // (Eight drills with the bigger poles, the most one outlet takes: a row long enough that medium poles take fewer than small ones.)
    let drills: u32 = if big { 8 } else { 6 };
    println!("  {}", fixture(w, "a 30x24 block", BLOCK).await?);
    // (Copper just outside the block's west and north edges: within an edge drill's 5x5 mining area, outside its 3x3 body.)
    in_mod(
        w,
        concat!(
            r#"local s = storage.engineers[0].entity.surface local o = storage.engineers[0].entity.position local n = 0 for i = 0, 29 do "#,
            r#"s.create_entity{name = "copper-ore", position = {o.x + 29.5, o.y - 40 + i + 0.5}, amount = 20000} s.create_entity{name = "copper-ore", position = {o.x + 30 + i + 0.5, o.y - 40.5}, amount = 20000} end rcon.print(1)"#,
        ),
    )
    .await?;
    println!(
        "  {}",
        powered(w, if big { -40.0 } else { 22.0 }, -22.0).await?
    );
    enable_fast_inserter(w).await?;
    give(w, json!({"electric-mining-drill": 2 * drills, "transport-belt": 160, "fast-inserter": 6, "inserter": 6, "wooden-chest": 4, "small-electric-pole": 40})).await?;
    if big {
        in_mod(
            w,
            r#"local f = storage.engineers[0].entity.force f.recipes["medium-electric-pole"].enabled = true f.recipes["big-electric-pole"].enabled = true rcon.print(1)"#,
        )
        .await?;
        give(
            w,
            json!({"medium-electric-pole": 20, "big-electric-pole": 20}),
        )
        .await?;
    }
    let (x, y) = home_at(w, 44.0, -28.0).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": drills, "x": x, "y": y}),
    )
    .await?;
    time_planner(c, w, &id).await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "COMPLETE, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    crate::suites::util::without_kits(w.server, c).await?;
    let st = state(w, &id).await?;
    println!("  state: {}", stringify(&st));
    check_eq!(c, st["mode"], json!("electric"), "mode");
    check_eq!(c, num(&st["drills"]), f64::from(drills), "drills");
    check_eq!(
        c,
        num(&st["powered"]),
        f64::from(drills),
        "every electric drill on the network"
    );
    check!(
        c,
        num(&st["field_poles"]) < num(&st["drills"]),
        "fewer poles than drills where they share ({} field poles, {} more to the network, for {} drills)",
        show(&st["field_poles"]),
        show(&st["line_poles"]),
        show(&st["drills"])
    );
    check_eq!(
        c,
        keys(&st["chest"]),
        vec!["iron-ore".to_string()],
        "only ore in the chest: {}",
        stringify(&st["chest"])
    );
    check!(
        c,
        measured_enough(&st),
        "{:.2}/s measured, wanted {}/s",
        num(&st["measured"]),
        show(&st["expect"])
    );
    let mixed = in_goal(
        w,
        &id,
        concat!(
            r#"local bad = 0 local r = prototypes.entity[O.drill.entity].mining_drill_radius for _, p in ipairs(O.drills) do "#,
            r#"bad = bad + s.count_entities_filtered{name = "copper-ore", area = {{p.x - r, p.y - r}, {p.x + r, p.y + r}}} end rcon.print(bad)"#,
        ),
        &[],
    )
    .await?;
    check_eq!(
        c,
        number(&mixed),
        0.0,
        "no drill's mining area reaches the copper just outside the block's edge"
    );
    if big {
        let used = in_goal(
            w,
            &id,
            r#"local n = {} for _, pl in ipairs(O.places) do n[pl[1]] = (n[pl[1]] or 0) + 1 end rcon.print((n["medium-electric-pole"] or 0) .. " " .. (n["big-electric-pole"] or 0) .. " " .. (n["small-electric-pole"] or 0))"#,
            &[],
        )
        .await?;
        let n: Vec<u32> = used
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        check!(
            c,
            n.len() == 3 && n[1] > 0 && n[0] > 0 && f64::from(n[0]) == num(&st["field_poles"]),
            "medium at the drills and big for the way (medium big small: {used}, {} at the drills)",
            show(&st["field_poles"])
        );
    }
    Ok(format!(
        "{drills} electric drills powered by {} poles (+{} to the network), {:.2}/s into one chest",
        show(&st["field_poles"]),
        show(&st["line_poles"]),
        num(&st["measured"])
    ))
}

pub(super) async fn blockers(w: &World<'_>) -> R<String> {
    let c = "outposts/blockers";
    // NO_PATCH: nothing within 16 tiles of a spot with no ore (the call answers at once).
    let np = tool(
        w,
        json!({"resource": "iron-ore", "per_second": 1, "x": 3000, "y": 3000}),
    )
    .await?;
    check!(
        c,
        blocked_at_once(&np, "NO_PATCH"),
        "NO_PATCH: {}",
        answer(&np)
    );
    // UNSUPPORTED: a fluid resource and one needing a fluid to mine (an ore-only chest takes neither).
    for res in ["crude-oil", "uranium-ore"] {
        let un = tool(w, json!({"resource": res, "per_second": 1})).await?;
        check!(
            c,
            blocked_at_once(&un, "UNSUPPORTED"),
            "UNSUPPORTED {res}: {}",
            answer(&un)
        );
    }
    // NO_ROOM: a patch of a single tile, 4 drills asked.
    fixture(w, "a single tile", "put(o.x + 40, o.y - 30)").await?;
    give(w, burner_kit()).await?;
    let (x, y) = home_at(w, 40.0, -30.0).await?;
    let (room, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 4, "x": x, "y": y}),
    )
    .await?;
    let gr = until(w, &room).await?;
    check!(
        c,
        blocked(&gr, r"^NO_ROOM: only \d of the 4 "),
        "NO_ROOM, got {} {}",
        show(&gr["status"]),
        show(&gr["reason"])
    );
    // RATE_LIMIT: more than the outlet takes.
    let (lim, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 5, "x": x, "y": y}),
    )
    .await?;
    let gl = until(w, &lim).await?;
    check!(
        c,
        blocked(&gl, r"^RATE_LIMIT: .*ask for at most [\d.]+/s"),
        "RATE_LIMIT, got {} {}",
        show(&gl["status"]),
        show(&gl["reason"])
    );
    // NO_POWER_OR_FUEL: no powered network and no burner drill to be had.
    in_mod(
        w,
        concat!(
            r#"local e = storage.engineers[0].entity e.remove_item{name = "burner-mining-drill", count = 100} "#,
            r#"game.forces.player.recipes["burner-mining-drill"].enabled = false rcon.print(1)"#,
        ),
    )
    .await?;
    let (pf, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 1, "x": x, "y": y}),
    )
    .await?;
    let gp = until(w, &pf).await?;
    check!(
        c,
        blocked(&gp, "^NO_POWER_OR_FUEL"),
        "NO_POWER_OR_FUEL, got {} {}",
        show(&gp["status"]),
        show(&gp["reason"])
    );
    let built = w
        .lua(r#"rcon.print(game.surfaces.nauvis.count_entities_filtered{force = "player", name = {"burner-mining-drill", "transport-belt"}})"#)
        .await?;
    check_eq!(c, number(&built), 0.0, "nothing built before a blocker");
    Ok(format!(
        "NO_PATCH at once; NO_ROOM \"{}\"; RATE_LIMIT \"{}\"; NO_POWER_OR_FUEL; nothing built",
        cut(text(&gr["reason"]), 90),
        cut(text(&gl["reason"]), 90)
    ))
}

/// Two goals at once on one patch (claims): each searches while the other's layout isn't published yet, so the first to publish must
/// keep the second off (every owner's reservations, poles included, read again at publishing).
pub(super) async fn claims(w: &World<'_>) -> R<String> {
    let c = "outposts/claims";
    let (x, y) = block_with_kits(w).await?;
    let a = tool(
        w,
        json!({"resource": "iron-ore", "per_second": 1, "x": x, "y": y}),
    )
    .await?;
    let b = tool(
        w,
        json!({"resource": "iron-ore", "per_second": 0.75, "x": x, "y": y}),
    )
    .await?;
    check!(c, a.ok && b.ok, "{} {}", a.error, b.error);
    let (a, b) = (show(&a.result["id"]), show(&b.result["id"]));
    let ga = until(w, &a).await?;
    let gb = until(w, &b).await?;
    check!(
        c,
        ga["status"] == "COMPLETE",
        "first: {} {}",
        show(&ga["status"]),
        show(&ga["reason"])
    );
    check!(
        c,
        gb["status"] == "COMPLETE",
        "second: {} {}",
        show(&gb["status"]),
        show(&gb["reason"])
    );
    let pa = places_of(w, &a).await?;
    let pb = places_of(w, &b).await?;
    let (parts_a, parts_b) = (list(&pa["parts"]), list(&pb["parts"]));
    let seen: HashSet<String> = parts_a.iter().map(spot_key).collect();
    let same: Vec<Value> = parts_b
        .iter()
        .filter(|p| seen.contains(&spot_key(p)))
        .cloned()
        .collect();
    check!(
        c,
        same.is_empty(),
        "no spot is in both outposts: {}",
        stringify(&json!(same))
    );
    boxes_apart(c, &pa, &pb, "the outposts' reserved boxes don't overlap")?;
    let sa = state(w, &a).await?;
    let sb = state(w, &b).await?;
    check_eq!(
        c,
        format!("{},{}", show(&sa["drills"]), show(&sb["drills"])),
        "4,3",
        "4 and 3 burner drills"
    );
    Ok(format!(
        "two goals at once on one patch: {} + {} parts, none shared, boxes apart, {:.2}/s and {:.2}/s",
        parts_a.len(),
        parts_b.len(),
        num(&sa["measured"]),
        num(&sb["measured"])
    ))
}

/// A part of the outpost's replaced by someone else's entity of the same name mid-build: never taken for ours.
pub(super) async fn replaced(w: &World<'_>) -> R<String> {
    let c = "outposts/replaced";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 1, "x": x, "y": y}),
    )
    .await?;
    w.lua("game.speed=1").await?;
    planned(w, "the layout planned", &id).await?;
    goal_action(w, "pause", &id).await?;
    // (The last inserter that isn't there yet: a same-name entity of the player force the engineer didn't build.)
    let spot = json_of(
        &in_goal(
            w,
            &id,
            concat!(
                r#"local at for i = #O.places, 1, -1 do local pl = O.places[i] local name = prototypes.item[pl[1]].place_result.name "#,
                r#"if name == "burner-inserter" and not s.find_entities_filtered{name = name, position = pl[2].position, radius = 0.6}[1] then at = {i = i, x = pl[2].position.x, y = pl[2].position.y, d = pl[2].direction or 0} break end end "#,
                r#"if at then s.create_entity{name = "burner-inserter", position = at, direction = at.d * 4, force = "player"} end rcon.print(helpers.table_to_json(at or {}))"#,
            ),
            &[],
        )
        .await?,
    )?;
    check!(
        c,
        spot.get("x").is_some(),
        "an inserter still to build was found to replace"
    );
    goal_action(w, "resume", &id).await?;
    let g = until(w, &id).await?;
    println!("  goal: {} {}", show(&g["status"]), show(&g["reason"]));
    check!(
        c,
        blocked(
            &g,
            "^PART_REPLACED: a burner-inserter the engineer didn't build stands at"
        ),
        "PART_REPLACED, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    let p = places_of(w, &id).await?;
    // (Lua's integer keys come out as an array or as an object, and JavaScript indexes both with the same expression.)
    let bound = match &p["units"] {
        Value::Array(a) => spot["i"].as_u64().and_then(|i| a.get(i as usize)),
        units => units.get(show(&spot["i"])),
    };
    check!(
        c,
        bound.is_none(),
        "the same-name replacement isn't bound to the outpost's part"
    );
    Ok(format!(
        "a same-name burner inserter put at an unbuilt spot is not adopted: {}",
        cut(text(&g["reason"]), 110)
    ))
}
