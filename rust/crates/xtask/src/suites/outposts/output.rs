use super::*;

/// The chest's room: filled before verification, drained, filled again after COMPLETE; a part lost meanwhile is repaired.
pub(super) async fn output(w: &World<'_>) -> R<String> {
    let c = "outposts/output";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    let full = async |fill: bool| {
        let act = if fill {
            r#"while inv.can_insert{name = O.product, count = 1} do inv.insert{name = O.product, count = 50} end rcon.print("filled")"#
        } else {
            r#"c.clear_items_inside() rcon.print("drained")"#
        };
        in_goal(
            w,
            &id,
            concat!(
                r#"local c = s.find_entities_filtered{name = O.kit.chest, position = O.chest, radius = 0.6}[1] if not c then rcon.print("none") return end "#,
                r#"local inv = c.get_inventory(defines.inventory.chest) @act@"#,
            ),
            &[("act", &act)],
        )
        .await
    };
    let events = async |code: &str| -> R<f64> {
        Ok(number(
            &in_goal(
                w,
                &id,
                r#"local n = 0 for _, ev in ipairs(storage.events) do if ev.kind == "goal_blocked" and ev.data.goal == "@id@" and ev.data.result:find("^@code@") then n = n + 1 end end rcon.print(n)"#,
                &[("id", &id), ("code", &code)],
            )
            .await?,
        ))
    };
    wait_for(w, "the chest built", 240.0, async || {
        let there = in_goal(
            w,
            &id,
            r#"rcon.print(O.kit and O.chest and s.find_entities_filtered{name = O.kit.chest, position = O.chest, radius = 0.6}[1] and 1 or 0)"#,
            &[],
        )
        .await?;
        Ok((there == "1").then_some(()))
    })
    .await?;
    check_eq!(c, full(true).await?, "filled", "the chest filled");
    let output_full = Regex::new(r"^OUTPUT_FULL: the wooden-chest at \(-?\d+,-?\d+\)")
        .map_err(|e| e.to_string())?;
    let g1 = wait_for(w, "OUTPUT_FULL reported", 240.0, async || {
        let g = status(w, &id).await?;
        Ok(output_full.is_match(text(&g["problem"])).then_some(g))
    })
    .await?;
    println!("  problem: {}", show(&g1["problem"]));
    // (The fuel chests emptied too: a trip to fill them is due, so only the full chest keeps the engineer from it.)
    let emptied = in_goal(
        w,
        &id,
        r#"local n = 0 for _, p in ipairs(O.fuel_chests or {}) do s.find_entities_filtered{name = O.kit.chest, position = p, radius = 0.6}[1].clear_items_inside() n = n + 1 end rcon.print(n)"#,
        &[],
    )
    .await?;
    check!(
        c,
        number(&emptied) >= 1.0,
        "the outpost's fuel chests emptied ({emptied})"
    );
    let fuelled = async || -> R<usize> {
        let st = state(w, &id).await?;
        Ok(list(&st["fuel_chests"])
            .iter()
            .filter(|c| c.as_object().is_some_and(|c| !c.is_empty()))
            .count())
    };
    // Full: said once, no fuel trips, a part lost is put back (and the goal isn't complete: nothing was delivered).
    in_goal(
        w,
        &id,
        r#"local d = s.find_entities_filtered{name = "burner-inserter", position = O.chest, radius = 3}[1] if d then d.destroy() end rcon.print(1)"#,
        &[],
    )
    .await?;
    let mut trips = 0;
    w.lua("game.speed=20").await?;
    for _ in 0..25 {
        let job = in_mod(
            w,
            r#"local rec = storage.engineers[0] rcon.print(rec.job and rec.job.describe or "-")"#,
        )
        .await?;
        if job.contains("filling the iron-ore outpost's fuel chests") {
            trips += 1;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    w.lua("game.speed=1").await?;
    check_eq!(
        c,
        (trips, fuelled().await?),
        (0, 0),
        "no fuel trips while the chest is full"
    );
    check_eq!(
        c,
        events("OUTPUT_FULL").await?,
        1.0,
        "OUTPUT_FULL said once"
    );
    let back = in_goal(
        w,
        &id,
        r#"rcon.print(s.count_entities_filtered{name = "burner-inserter", position = O.chest, radius = 3})"#,
        &[],
    )
    .await?;
    check!(
        c,
        number(&back) >= 1.0,
        "the part lost was put back ({back} inserters by the chest)"
    );
    check!(
        c,
        status(w, &id).await?["status"] != "COMPLETE",
        "not complete while it delivers nothing"
    );
    check_eq!(c, full(false).await?, "drained", "the chest drained");
    let g2 = wait_for(w, "COMPLETE after the drain", 400.0, async || {
        let g = status(w, &id).await?;
        Ok((g["status"] == "COMPLETE").then_some(g))
    })
    .await?;
    check!(
        c,
        fuelled().await? > 0,
        "the fuel chests filled once the drills could go on"
    );
    // After COMPLETE: full again -> operating status says so, the goal stays COMPLETE (history), said again once.
    check_eq!(c, full(true).await?, "filled", "the chest filled again");
    let g3 = wait_for(
        w,
        "operating OUTPUT_FULL after COMPLETE",
        240.0,
        async || {
            let g = status(w, &id).await?;
            Ok((g["operating"] == "OUTPUT_FULL").then_some(g))
        },
    )
    .await?;
    check!(
        c,
        g3["status"] == "COMPLETE",
        "the goal stays COMPLETE: that is history"
    );
    check_match!(
        c,
        text(&g3["problem"]),
        "^OUTPUT_FULL: ",
        "the problem after COMPLETE"
    );
    check_eq!(
        c,
        events("OUTPUT_FULL").await?,
        2.0,
        "said again once for the second time it filled"
    );
    check_eq!(c, full(false).await?, "drained", "the chest drained again");
    let g4 = wait_for(w, "running again", 240.0, async || {
        let g = status(w, &id).await?;
        Ok((g.get("operating").is_none() || g["operating"] == "RUNNING").then_some(g))
    })
    .await?;
    Ok(format!(
        "full before verification: \"{}\" said once, no fuel trips, lost part put back, COMPLETE after the drain ({}); full after COMPLETE: operating OUTPUT_FULL with status {}, said twice in all, running again ({})",
        cut(text(&g1["problem"]), 60),
        show(&g2["status"]),
        show(&g3["status"]),
        or(&g4["operating"], "RUNNING")
    ))
}

pub(super) const LEAKS: &str = concat!(
    r#"local M = {} M.O = mod('outpost') local parts = {} "#,
    r#"for _, pl in ipairs(O.places) do local e = prototypes.item[pl[1]].place_result.name parts[#parts + 1] = {e, pl[2].position, pl[2].direction or 0} end rcon.print(tostring(M.O.leaks(s, parts, O.area)))"#,
);

/// Buildings beside a layout that would feed it or drain it: a live belt pointing into its first belt tile.
pub(super) async fn leak(w: &World<'_>) -> R<String> {
    let c = "outposts/leak";
    let (x, y) = block_with_kits(w).await?;
    let (first, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
    )
    .await?;
    w.lua("game.speed=1").await?;
    planned(w, "planned", &first).await?;
    goal_action(w, "pause", &first).await?;
    goal_action(w, "cancel", &first).await?;
    let old = places_of(w, &first).await?;
    // The engineer's builds taken down, then a live belt put behind the first belt tile, pointing into it.
    let made = in_goal(
        w,
        &first,
        concat!(
            r#"local cleared = 0 for _, ent in pairs(s.find_entities_filtered{force = "player"}) do if ent.type ~= "character" and ent.type ~= "resource" then ent.destroy() cleared = cleared + 1 end end "#,
            r#"local pl for _, p in ipairs(O.places) do if prototypes.item[p[1]].place_result.type == "transport-belt" then pl = p break end end "#,
            r#"local V = {[0] = {0, -1}, {1, 0}, {0, 1}, {-1, 0}} local d = pl[2].direction or 0 local v = V[d] local at = {x = pl[2].position.x - v[1], y = pl[2].position.y - v[2]} "#,
            r#"local f = s.create_entity{name = "transport-belt", position = at, direction = d * 4, force = "player"} rcon.print(cleared .. " cleared; foreign belt " .. tostring(f ~= nil) .. " at " .. serpent.line(at))"#,
        ),
        &[],
    )
    .await?;
    println!("  {made}");
    check_match!(c, made, "foreign belt true", "the foreign belt");
    let fed = in_goal(w, &first, LEAKS, &[]).await?;
    check_match!(
        c,
        fed,
        "^a transport-belt at .* feeds into it",
        "the old layout is seen to be fed by the live belt: {fed}"
    );
    let (second, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
    )
    .await?;
    planned(w, "replanned", &second).await?;
    goal_action(w, "pause", &second).await?;
    let fresh = in_goal(w, &second, LEAKS, &[]).await?;
    check_eq!(
        c,
        fresh,
        "nil",
        "the new layout isn't fed or drained by the live belt: {fresh}"
    );
    let new = places_of(w, &second).await?;
    let belts = |p: &Value| -> HashSet<String> {
        list(&p["parts"])
            .iter()
            .filter(|q| q["entity"] == "transport-belt")
            .map(spot_key)
            .collect()
    };
    let (ko, kn) = (belts(&old), belts(&new));
    check!(
        c,
        kn.iter().any(|k| !ko.contains(k)),
        "the new layout's belt isn't the old one"
    );
    Ok(format!(
        "the layout fed by a live belt is seen ({}); the replan avoids it (leaks: {fresh})",
        cut(&fed, 70)
    ))
}

/// Patch keys on both sides of |y| = 32768: planned only (the engineer isn't sent there).
pub(super) async fn far(w: &World<'_>) -> R<String> {
    let c = "outposts/far";
    give(w, kits2()).await?;
    let mut out: Vec<String> = vec![];
    for (cy, label) in [(32768i64, "south"), (-32768, "north")] {
        let made = in_mod(
            w,
            &tpl(
                concat!(
                    r#"local s = storage.engineers[0].entity.surface s.request_to_generate_chunks({0, @cy@}, 3) s.force_generate_chunk_requests() for _, x in pairs(s.find_entities_filtered{force = "enemy", position = {0, @cy@}, radius = 500}) do x.destroy() end local n = 0 for _, r in pairs(s.find_entities_filtered{type = "resource", area = {{-60, @lo60@}, {60, @hi60@}}}) do r.destroy() end "#,
                    r#"for x = -8, 8 do for y = @lo@, @hi@ do if s.count_entities_filtered{area = {{x, y}, {x + 1, y + 1}}, type = "resource"} == 0 and s.count_tiles_filtered{area = {{x, y}, {x + 1, y + 1}}, collision_mask = "water_tile"} == 0 then "#,
                    r#"s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 20000} n = n + 1 end end end rcon.print(n)"#,
                ),
                &[
                    ("cy", &cy),
                    ("lo60", &(cy - 60)),
                    ("hi60", &(cy + 60)),
                    ("lo", &(cy - 12)),
                    ("hi", &(cy + 12)),
                ],
            ),
        )
        .await?;
        check!(
            c,
            number(&made) > 100.0,
            "a patch made across y={cy} ({made} tiles)"
        );
        let (id, _) = mine(
            c,
            w,
            json!({"resource": "iron-ore", "drills": 4, "x": 0, "y": cy}),
        )
        .await?;
        let g = until_stop(w, &id, |st| {
            st["status"] != "ACTIVE" || text(&st["fed"]).starts_with("mined by its own")
        })
        .await?;
        check!(
            c,
            g["status"] == "ACTIVE",
            "planned: {} {}",
            show(&g["status"]),
            show(&g["reason"])
        );
        let on = in_goal(
            w,
            &id,
            concat!(
                r#"local n, ok = 0, 0 for _, p in ipairs(O.drills) do n = n + 1 if s.count_entities_filtered{name = "iron-ore", area = {{p.x - 1, p.y - 1}, {p.x + 1, p.y + 1}}} == 4 and math.abs(p.y - @cy@) < 14 then ok = ok + 1 end end "#,
                r#"rcon.print(n .. " " .. ok .. " " .. O.drills[1].y)"#,
            ),
            &[("cy", &cy)],
        )
        .await?;
        let got = nums(&on);
        check!(
            c,
            got.first() == Some(&4.0) && got.get(1) == Some(&4.0),
            "{label}: 4 drills, each fully on ore near y={cy}: {on}"
        );
        goal_action(w, "cancel", &id).await?;
        out.push(format!(
            "{label} (y {})",
            on.split(' ').nth(2).unwrap_or("undefined")
        ));
    }
    Ok(format!(
        "planned on both sides of |y|=32768: {}",
        out.join(", ")
    ))
}

/// Electric can't be routed (a wall ring round the patch with a gap on the far side): burner drills instead.
pub(super) async fn fallback(w: &World<'_>) -> R<String> {
    let c = "outposts/fallback";
    println!(
        "  {}",
        fixture(
            w,
            "a 12x12 block",
            "for x = 0, 11 do for y = 0, 11 do put(o.x + 40 + x, o.y - 30 + y) end end"
        )
        .await?
    );
    // (A ring of wall 10 thick round the block, 6 clear of it, with a gap on the west side for the engineer: a pole's wire spans 7.5,
    // so a thinner wall would be hopped.)
    in_mod(
        w,
        concat!(
            r#"local s = storage.engineers[0].entity.surface local o = storage.engineers[0].entity.position local x0, y0, x1, y1 = o.x + 40 - 16, o.y - 30 - 16, o.x + 52 + 16, o.y - 30 + 12 + 16 "#,
            r#"for x = math.floor(x0), math.floor(x1) do for y = math.floor(y0), math.floor(y1) do local edge = x < x0 + 10 or x >= x1 - 10 or y < y0 + 10 or y >= y1 - 10 local gap = x < x0 + 10 and y > (y0 + y1) / 2 - 3 and y < (y0 + y1) / 2 + 3 "#,
            r#"if edge and not gap then s.create_entity{name = "stone-wall", position = {x + 0.5, y + 0.5}, force = "neutral"} end end end rcon.print(1)"#,
        ),
    )
    .await?;
    println!("  {}", powered(w, 80.0, -24.0).await?);
    enable_fast_inserter(w).await?;
    give(
        w,
        crate::suites::util::with(
            kits2(),
            json!({"electric-mining-drill": 6, "fast-inserter": 4, "inserter": 4, "small-electric-pole": 40}),
        ),
    )
    .await?;
    let (x, y) = home_at(w, 46.0, -24.0).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    // (Obstructed poles: every electric layout's line is tried and fails, then the burner search runs: each call timed.)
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
    let full = status(w, &id).await?;
    check!(
        c,
        st["mode"] == "burner",
        "burner drills after the routing failed"
    );
    let tried = Regex::new("electric drills can't be powered .*trying burner drills")
        .map_err(|e| e.to_string())?;
    check!(
        c,
        list(&full["plan"]).iter().any(|t| tried.is_match(text(t))),
        "the plan says electric was tried: {}",
        stringify(&full["plan"])
    );
    Ok(format!(
        "electric routing failed (a wall ring), burner drills built: {:.2}/s into the chest",
        num(&st["measured"])
    ))
}

/// Two goals at once on a dense large patch, planning through the real decision path (cells.decide with the engineer's survey), tick
/// by tick with the game paused: the worst tick and the 95th percentile of the planning calls.
pub(super) async fn budget(w: &World<'_>) -> R<String> {
    let c = "outposts/budget";
    println!(
        "  {}",
        fixture(
            w,
            "an 80x80 block with walls on a lattice",
            concat!(
                "for x = 0, 79 do for y = 0, 79 do put(o.x + 30 + x, o.y - 100 + y) end end ",
                r#"for x = 3, 79, 7 do for y = 3, 79, 7 do s.create_entity{name = "stone-wall", position = {o.x + 30 + x + 0.5, o.y - 100 + y + 0.5}, force = "neutral"} end end"#,
            )
        )
        .await?
    );
    give(w, kits2()).await?;
    let (x, y) = home_at(w, 70.0, -60.0).await?;
    let a = tool(
        w,
        json!({"resource": "iron-ore", "drills": 5, "x": x, "y": y}),
    )
    .await?;
    let b = tool(
        w,
        json!({"resource": "iron-ore", "drills": 4, "x": x + 6.0, "y": y + 6.0}),
    )
    .await?;
    check!(c, a.ok && b.ok, "{} {}", a.error, b.error);
    let (a, b) = (show(&a.result["id"]), show(&b.result["id"]));
    // (The planner's own calls on the dense patch, apart from the decision pass's survey.)
    time_planner(c, w, &a).await?;
    w.lua("game.tick_paused = true rcon.print(1)").await?;
    let run = Box::pin(decision_passes(w)).await;
    let reset = in_mod(
        w,
        r#"M.dummy = 1 mod('outpost').clock = nil game.tick_paused = false rcon.print(1)"#,
    )
    .await;
    let (times, stages, done) = run?;
    reset?;
    let mut why: Vec<String> = vec![];
    for id in [&a, &b] {
        let g = status(w, id).await?;
        why.push(format!(
            "{} {} {}",
            show(&g["status"]),
            or(&g["reason"], ""),
            or(&g["fed"], "")
        ));
    }
    check!(
        c,
        times.len() > 20 && done == 2.0,
        "both goals planned ({done}) in {} passes: {}",
        times.len(),
        why.join(" | ")
    );
    let key = format!("{c} decision passes");
    let times = timing::best(&key, &times);
    let mut sorted = times.clone();
    sorted.sort_by(f64::total_cmp);
    let worst = sorted[sorted.len() - 1];
    let p95 = sorted[(sorted.len() as f64 * 0.95) as usize];
    let slow: Vec<String> = times
        .iter()
        .zip(&stages)
        .filter(|(t, _)| **t > 6.0)
        .map(|(t, st)| format!("{t:.1} ms in {st}"))
        .collect();
    println!(
        "  slow passes (over 6 ms): {}",
        if slow.is_empty() {
            "none".to_string()
        } else {
            slow.join("; ")
        }
    );
    println!(
        "  decision passes (two goals, dense patch): {}; worst {worst:.1} ms, p95 {p95:.1} ms, median {:.1} ms",
        times.len(),
        sorted[sorted.len() / 2]
    );
    timing::check(
        c,
        &key,
        worst < 15.0 && p95 < 6.0,
        format!(
            "two goals planning: the worst tick {worst:.1} ms (limit 15), the 95th percentile {p95:.1} ms (limit 6)"
        ),
    )?;
    let pa = places_of(w, &a).await?;
    let pb = places_of(w, &b).await?;
    boxes_apart(c, &pa, &pb, "the two layouts' boxes don't overlap")?;
    goal_action(w, "cancel", &a).await?;
    goal_action(w, "cancel", &b).await?;
    Ok(format!(
        "two goals on a dense 80x80 patch: {} passes, worst {worst:.1} ms, p95 {p95:.1} ms, boxes apart",
        times.len()
    ))
}

/// The paused game's planning passes: each one's time, the stages before it, and how many goals ended up planned.
pub(super) async fn decision_passes(w: &World<'_>) -> R<(Vec<f64>, Vec<String>, f64)> {
    let pass_line =
        Regex::new(r"(?s)pass (\d+): .*?Duration: ([\d.]+)ms").map_err(|e| e.to_string())?;
    let (mut times, mut stages, mut done) = (vec![], vec![], 0.0);
    let mut pass = 1;
    while pass <= 500 && done < 2.0 {
        let out = w
            .lua(&format!(
                "{}{}",
                lua_mod(r#"M.A = mod('autopilot') M.C = mod('cells') M.O = mod('outpost') M.G = mod('goals')"#),
                tpl(
                    concat!(
                        r#"M.O.clock = @clock@ local rec = storage.engineers[0] local w = M.A.survey(rec) local st = {} for _, g in ipairs(storage.goals[0].list) do local O = g.outpost if O then st[#st + 1] = (O.search and O.search.stage .. (O.search.phase or "") or (O.places and "done" or (O.mode and "mode" or (O.pre and "pre" or "seed")))) end end local p = helpers.create_profiler() "#,
                        r#"for _, goal in ipairs(M.G.runnable(rec, false)) do if goal.outpost and not goal.outpost.places then M.C.decide(rec, w, goal, M.A.H) end end p.stop() local n = 0 for _, g in ipairs(storage.goals[0].list) do if g.outpost and g.outpost.places then n = n + 1 end end "#,
                        r#"rcon.print({"", "pass ", n, ": ", p, " ", table.concat(st, "/")})"#,
                    ),
                    &[("clock", &(pass * 30))],
                )
            ))
            .await?;
        let m = pass_line
            .captures(&out)
            .ok_or_else(|| format!("a pass printed nothing: {}", cut(&out, 300)))?;
        done = number(&m[1]);
        times.push(number(&m[2]));
        stages.push(out.split(' ').next_back().unwrap_or("").to_string());
        pass += 1;
    }
    Ok((times, stages, done))
}
