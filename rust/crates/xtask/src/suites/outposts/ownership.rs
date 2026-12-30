use super::*;

/// The planner's turn queue is in storage: two searches queued survive a save and a load, and go on from there. Two servers one
/// after the other (the first stopped before the second loads its save), so this case drives the session itself.
pub(super) async fn turnqueue(session: &Session) -> R<String> {
    let c = "outposts/turnqueue";
    let dir = exclusive_dir(&std::env::temp_dir(), "aie-outposts")?;
    let _remove = RemoveDir(dir.clone());
    let saved = dir.join("save.zip");
    let mut queued = String::new();
    session
        .server(planets::options("nauvis", PORT)?, async |server: &Server| {
            let world = start_planet(server, "nauvis", None).await?;
            let w = &world;
            let (x, y) = block_with_kits(w).await?;
            let a = tool(
                w,
                json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
            )
            .await?;
            let b = tool(
                w,
                json!({"resource": "iron-ore", "drills": 3, "x": x, "y": y}),
            )
            .await?;
            check!(c, a.ok && b.ok, "{} {}", a.error, b.error);
            // (The engineer's own decisions held off and, below, the searches' steps between them, so the queue only changes by
            // what this test does.)
            in_mod(
                w,
                r#"storage.engineers[0].auto = storage.engineers[0].auto or {fails = {}, skip = {}, skipped = {}} storage.engineers[0].auto.pause_until = game.tick + 10000000 rcon.print(1)"#,
            )
            .await?;
            // (One tick: A is served, B asks and waits, A asks again and waits behind it.)
            queued = w
                .lua(&format!(
                    "{}{}",
                    lua_mod(r#"M.A = mod('autopilot') M.C = mod('cells') M.G = mod('goals')"#),
                    concat!(
                        r#"storage.outpost_turn = nil local rec = storage.engineers[0] local w = M.A.survey(rec) local list = M.G.runnable(rec, false) "#,
                        r#"M.C.decide(rec, w, list[1], M.A.H) M.C.decide(rec, w, list[2], M.A.H) M.C.decide(rec, w, list[1], M.A.H) list[1].planning, list[2].planning = nil, nil "#,
                        r#"local q = {} for _, x in ipairs(storage.outpost_turn.q) do q[#q + 1] = x[1] end rcon.print(#q .. " " .. table.concat(q, ","))"#,
                    )
                ))
                .await?;
            println!("  queue before the save: {queued}");
            check_match!(
                c,
                queued,
                "^2 0:g2,0:g1$",
                "two searches queued, the one that waited longer first"
            );
            server.keep_save(&saved).await
        })
        .await?;
    let mut options = StartOptions::port(RELOAD_PORT);
    options.save = Some(saved.clone());
    session
        .server(options, async |server: &Server| {
            let lua = async |code: &str| -> R<String> {
                Ok(server.lua(code).await?.trim().to_string())
            };
            lua("rcon.print(1)").await?;
            let after = lua(r#"__ai-engineer-nayfall__ local q = {} for _, x in ipairs(storage.outpost_turn.q) do q[#q + 1] = x[1] end rcon.print(#q .. " " .. table.concat(q, ","))"#).await?;
            println!("  queue after the load: {after}");
            check_eq!(c, after, "2 0:g2,0:g1", "the queue survived the save and load");
            lua("__ai-engineer-nayfall__ storage.engineers[0].auto.pause_until = nil game.speed = 20 rcon.print(1)").await?;
            server
                .until_every(
                    "both searches planned after the load",
                    240.0,
                    Duration::from_millis(500),
                    async || {
                        let n = lua(r#"__ai-engineer-nayfall__ local n = 0 for _, g in ipairs(storage.goals[0].list) do if g.outpost and g.outpost.places then n = n + 1 end end rcon.print(n)"#).await?;
                        Ok((n == "2").then_some(()))
                    },
                )
                .await
        })
        .await?;
    Ok(format!(
        "two searches queued ({queued}), the same queue after save and load, both planned afterwards"
    ))
}

pub(super) struct RemoveDir(std::path::PathBuf);

impl Drop for RemoveDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A COMPLETE burner outpost whose fuel chest someone replaced: nothing is put into the stranger's chest, at scheduling or at
/// execution.
pub(super) async fn foreignchest(w: &World<'_>) -> R<String> {
    let c = "outposts/foreignchest";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "{} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    // The fuel chest swapped for a same-name one of the player force that the engineer didn't build; the old one's unit is kept for a
    // step scheduled before the swap.
    let swapped = json_of(
        &in_goal(
            w,
            &id,
            concat!(
                r#"local at = O.fuel_chests[1] local old = s.find_entities_filtered{name = O.kit.chest, position = at, radius = 0.6}[1] local unit = old.unit_number "#,
                r#"old.destroy() local c = s.create_entity{name = O.kit.chest, position = at, force = "player"} rcon.print(helpers.table_to_json({unit = unit, x = at.x, y = at.y, ok = c ~= nil}))"#,
            ),
            &[],
        )
        .await?,
    )?;
    check!(c, swapped["ok"] == true, "the stranger's chest was put in");
    let started = in_goal(
        w,
        &id,
        concat!(
            r#"local J = mod('jobs') "#,
            r#"local e = rec.entity e.insert{name = "coal", count = 20} J.start(rec, "steps", {steps = {{action = "insert", item = "coal", count = 10, x = @x@, y = @y@, expect_unit = @unit@}}}) storage.t_step = rec.job rcon.print("started")"#,
        ),
        &[
            ("x", &show(&swapped["x"])),
            ("y", &show(&swapped["y"])),
            ("unit", &show(&swapped["unit"])),
        ],
    )
    .await?;
    check_eq!(c, started, "started", "the step was started");
    w.lua("game.speed=20").await?;
    // (Looked at once the step is over, whichever way it ended (a job still walking has put nothing in either), and the goal
    // has said what it found.)
    w.server
        .until(
            "the step to be over and the goal to report",
            90.0,
            async || {
                let over = in_goal(
                    w,
                    &id,
                    "rcon.print(tostring(rec.job ~= storage.t_step))",
                    &[],
                );
                let over = over.await? == "true";
                Ok((over && !text(&status(w, &id).await?["problem"]).is_empty()).then_some(()))
            },
        )
        .await?;
    w.lua("game.speed=1").await?;
    let chest = in_goal(
        w,
        &id,
        r#"local c = s.find_entities_filtered{name = O.kit.chest, position = O.fuel_chests[1], radius = 0.6}[1] rcon.print(c.get_item_count("coal"))"#,
        &[],
    )
    .await?;
    check_eq!(
        c,
        number(&chest),
        0.0,
        "nothing was put into the stranger's chest, by the goal or by the step bound to the old unit"
    );
    let after = status(w, &id).await?;
    println!("  problem: {}", show(&after["problem"]));
    check_match!(
        c,
        text(&after["problem"]),
        "PART_REPLACED",
        "the replacement is reported"
    );
    check!(
        c,
        after["status"] == "COMPLETE",
        "a COMPLETE goal only reports it"
    );
    Ok(format!(
        "a replaced fuel chest got no coal ({})",
        cut(text(&after["problem"]), 80)
    ))
}

/// A drill built beside the site while the engineer gathers: it would drop into the output chest, which no site selection saw.
pub(super) async fn conflict(w: &World<'_>) -> R<String> {
    let c = "outposts/conflict";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "drills": 2, "x": x, "y": y}),
    )
    .await?;
    w.lua("game.speed=1").await?;
    planned(w, "planned", &id).await?;
    goal_action(w, "pause", &id).await?;
    let made = in_goal(
        w,
        &id,
        concat!(
            r#"local c = O.chest local ok for dx = -4, 4 do for dy = -4, 4 do for _, d in ipairs({0, 4, 8, 12}) do if not ok then "#,
            r#"local pos = {x = math.floor(c.x + dx), y = math.floor(c.y + dy)} if s.can_place_entity{name = "burner-mining-drill", position = pos, direction = d, force = "player"} then "#,
            r#"local drill = s.create_entity{name = "burner-mining-drill", position = pos, direction = d, force = "player"} local dp = drill.drop_position "#,
            r#"if math.floor(dp.x) == math.floor(c.x) and math.floor(dp.y) == math.floor(c.y) then ok = pos else drill.destroy() end end end end end end rcon.print(ok and serpent.line(ok) or "none")"#,
        ),
        &[],
    )
    .await?;
    println!("  foreign drill: {made}");
    check!(
        c,
        made != "none",
        "a foreign drill dropping into the output chest was put up"
    );
    goal_action(w, "resume", &id).await?;
    let g = until(w, &id).await?;
    println!("  goal: {} {}", show(&g["status"]), show(&g["reason"]));
    check!(
        c,
        blocked(&g, "^LAYOUT_CONFLICT: .*would drop into its chest"),
        "LAYOUT_CONFLICT, got {} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    Ok(format!(
        "a foreign drill into the output chest stopped the build: {}",
        cut(text(&g["reason"]), 120)
    ))
}

/// Reservations in both directions: another owner's power plant room, planned areas and outpost boxes are kept out of by this
/// engineer's layouts (cells.keep_out, goals.areas_on, which the ore-line planners read too).
pub(super) async fn reserve(w: &World<'_>) -> R<String> {
    let c = "outposts/reserve";
    let out = w
        .lua(&format!(
            "{}{}",
            lua_mod(r#"M.A = mod('autopilot') M.C = mod('cells') M.G = mod('goals')"#),
            concat!(
                r#"local rec = storage.engineers[0] storage.goals = storage.goals or {} local function box(x) return {left_top = {x = x, y = 500}, right_bottom = {x = x + 3, y = 503}} end "#,
                r#"storage.engineers[7] = {id = 7, entity = rec.entity, owner = 7, auto = {ore_plan = {box = box(900), places = {}, done = true}, plant = {room = {left_top = {x = 910, y = 500}, right_bottom = {x = 913, y = 503}}}}} "#,
                r#"storage.goals[7] = {next = 2, list = {{id = "g1", status = "ACTIVE", surface = rec.entity.surface.name, outpost = {boxes = {box(920)}}}, "#,
                r#"{id = "g2", status = "ACTIVE", surface = "elsewhere", outpost = {boxes = {box(930)}}}}} "#,
                r#"local keep = M.C.keep_out(rec, M.A.H.state(rec), M.A.H) local have = {} for _, b in ipairs(keep) do have[math.floor(b.left_top.x)] = true end "#,
                r#"local on = M.G.areas_on(rec.entity.surface.name) local on_x = {} for _, b in ipairs(on) do on_x[math.floor(b.left_top.x)] = true end "#,
                r#"local mine = M.G.areas(0, nil, rec.entity.surface.name) storage.engineers[7] = nil storage.goals[7] = nil "#,
                r#"rcon.print(helpers.table_to_json({ore = have[900] or false, plant = have[910] or false, outpost = have[920] or false, other_surface = have[930] or false, on = on_x[920] or false, on_other = on_x[930] or false}))"#,
            )
        ))
        .await?;
    println!("  {out}");
    check!(c, out.starts_with('{'), "the check ran: {out}");
    check_eq!(
        c,
        json_of(&out)?,
        json!({"ore": true, "plant": true, "outpost": true, "other_surface": false, "on": true, "on_other": false}),
        "another owner's reservations on this surface are kept out of, other surfaces' aren't"
    );
    Ok("another owner's planned ore plan, plant room and outpost boxes are kept out of; another surface's aren't; goals.areas_on is what the ore-line planners read".into())
}

pub(super) const DRILL_COUNT: &str =
    r#"rcon.print(s.count_entities_filtered{name = O.drill.entity, force = "player"})"#;

/// The owner takes parts of a running outpost away: one drill of two stays out and the other goes on; both gone, the goal
/// pauses; a resume has them put back.
pub(super) async fn owner(w: &World<'_>) -> R<String> {
    let c = "outposts/owner";
    let (x, y) = block_with_kits(w).await?;
    let (id, _) = mine(
        c,
        w,
        json!({"resource": "iron-ore", "per_second": 0.5, "x": x, "y": y}),
    )
    .await?;
    let g = until(w, &id).await?;
    check!(
        c,
        g["status"] == "COMPLETE",
        "{} {}",
        show(&g["status"]),
        show(&g["reason"])
    );
    // A drill mined "by a player" (control.lua's mined handler calls parts.taken; the game can't raise that event from a
    // script), then taken out of the world as the mining does.
    let take = concat!(
        r#"local d = s.find_entities_filtered{name = O.drill.entity, force = "player", position = O.drills[@i@], radius = 0.6}[1] "#,
        r#"mod('parts').taken(d.unit_number) d.destroy() rcon.print(1)"#,
    );
    let drills = async || -> R<f64> { Ok(number(&in_goal(w, &id, DRILL_COUNT, &[]).await?)) };
    let pass = async || -> R<()> {
        w.lua("game.speed=20").await?;
        tokio::time::sleep(Duration::from_secs(8)).await;
        w.lua("game.speed=1").await?;
        Ok(())
    };
    let taken = in_goal(w, &id, take, &[("i", &"1")]).await?;
    check!(c, taken.trim() == "1", "drill 1 taken: {taken}");
    pass().await?;
    let n = drills().await?;
    let one = status(w, &id).await?;
    check!(c, n == 1.0, "the drill taken out stays out ({n} drills)");
    check!(
        c,
        one["status"] == "COMPLETE",
        "one drill goes on: {} {}",
        show(&one["status"]),
        show(&one["reason"])
    );
    let taken = in_goal(w, &id, take, &[("i", &"2")]).await?;
    check!(c, taken.trim() == "1", "drill 2 taken: {taken}");
    // (The goal hears of it at its next look, within a second.)
    wait_for(
        w,
        "the goal to hear that no drill is left",
        20.0,
        async || Ok((status(w, &id).await?["status"] != "COMPLETE").then_some(())),
    )
    .await?;
    let paused = status(w, &id).await?;
    check!(
        c,
        paused["status"] == "PAUSED_BY_OWNER",
        "no drill left: {} {}",
        show(&paused["status"]),
        show(&paused["reason"])
    );
    check_match!(
        c,
        text(&paused["reason"]),
        r"the burner-mining-drill at \(.*\) was taken out",
        "the part is named"
    );
    pass().await?;
    let n = drills().await?;
    check!(c, n == 0.0, "nothing rebuilt while paused ({n} drills)");
    goal_action(w, "resume", &id).await?;
    wait_for(
        w,
        "the drills put back after the explicit resume",
        240.0,
        async || Ok((drills().await? == 2.0).then_some(())),
    )
    .await?;
    let back = status(w, &id).await?;
    Ok(format!(
        "a drill taken out stayed out and the other went on; both taken paused the goal ({}), rebuilt after the resume ({})",
        cut(text(&paused["reason"]), 80),
        show(&back["status"])
    ))
}

pub(super) async fn scrap(w: &World<'_>) -> R<String> {
    let c = "outposts/scrap";
    let has = in_mod(
        w,
        r#"local e = storage.engineers[0].entity local s = e.surface rcon.print(s.count_entities_filtered{name = "scrap", position = e.position, radius = 200, limit = 1})"#,
    )
    .await?;
    if number(&has) == 0.0 {
        let why = "no scrap patch within 200 tiles of the spawn";
        crate::case::skip("scrap", why);
        return Ok(format!("skipped: {why}"));
    }
    // (The network a few tiles from the patch: cells.pole_line is the existing line-laying, and Fulgora's terrain breaks a 100-tile
    // straight run of poles; the patch is made near enough here.)
    let near = nums(
        &in_mod(
            w,
            concat!(
                r#"local e = storage.engineers[0].entity local s = e.surface local best, bd for _, r in pairs(s.find_entities_filtered{name = "scrap", position = e.position, radius = 200}) do "#,
                r#"local d = (r.position.x - e.position.x) ^ 2 + (r.position.y - e.position.y) ^ 2 if not bd or d < bd then best, bd = r.position, d end end "#,
                r#"local k = best.x < e.position.x and 1 or -1 rcon.print((best.x - e.position.x + k * 16) .. " " .. (best.y - e.position.y))"#,
            ),
        )
        .await?,
    );
    let [dx, dy] = near[..] else {
        return Err(format!("not an offset: {near:?}"));
    };
    println!("  {}", powered(w, dx, dy).await?);
    // (Lightning strikes only at night by default, and one destroying a pole before the state sample fails the case.)
    in_mod(
        w,
        "storage.engineers[0].entity.surface.always_day = true rcon.print(1)",
    )
    .await?;
    w.lua(r#"for _, r in pairs({"electric-mining-drill", "inserter", "transport-belt", "small-electric-pole", "wooden-chest", "iron-chest"}) do local x = game.forces.player.recipes[r] if x then x.enabled = true end end rcon.print(1)"#)
        .await?;
    give(w, json!({"electric-mining-drill": 6, "transport-belt": 80, "inserter": 6, "wooden-chest": 4, "small-electric-pole": 40})).await?;
    let (id, _) = mine(c, w, json!({"resource": "scrap", "per_second": 1})).await?;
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
    check_eq!(c, st["mode"], json!("electric"), "mode");
    check_eq!(c, st["powered"], st["drills"], "every drill powered");
    check!(
        c,
        measured_enough(&st),
        "{:.2}/s measured, wanted {}/s",
        num(&st["measured"]),
        show(&st["expect"])
    );
    Ok(format!(
        "Fulgora scrap: {} electric drills, {:.2}/s into the chest (chest {})",
        show(&st["drills"]),
        num(&st["measured"]),
        cut(&stringify(&st["chest"]), 80)
    ))
}

/// What each of the two engineers' outposts is: its parts' spots and boxes, and whose the things standing on them are.
const WHOSE: &str = r#"local s = storage.engineers[0].entity.surface local out = {} for _, pair in ipairs({{0, 21}, {21, 0}}) do local id, other = pair[1], pair[2] local O for _, g in pairs(storage.goals[id].list) do O = g.outpost or O end local r = {parts = {}, boxes = O.boxes or {}, standing = 0, own = 0, theirs = 0} for _, pl in ipairs(O.places) do r.parts[#r.parts + 1] = {x = pl[2].position.x, y = pl[2].position.y} local x = s.find_entities_filtered{name = prototypes.item[pl[1]].place_result.name, position = pl[2].position, radius = 0.4}[1] if x then r.standing = r.standing + 1 if (storage.engineers[id].built or {})[x.unit_number] then r.own = r.own + 1 end if (storage.engineers[other].built or {})[x.unit_number] then r.theirs = r.theirs + 1 end end end out[#out + 1] = r end rcon.print(helpers.table_to_json(out))"#;

/// Two players' engineers, each with its own body, after the same patch at once: both outposts get built, each by its own
/// engineer, with no spot shared and their boxes apart.
pub(super) async fn two(w: &World<'_>) -> R<String> {
    let c = "outposts/two";
    let (x, y) = block_with_kits(w).await?;
    let paired = w
        .server
        .raw("other", "test_pair", json!({"owner": 9}))
        .await?;
    check!(c, paired["ok"] == true, "the second player: {paired}");
    let other = w.server.game("other");
    other.test_engineer(9, 21, Some("Other"), None).await?;
    in_mod(
        w,
        &tpl(
            r#"local e = storage.engineers[21].entity for k, v in pairs(helpers.json_to_table('@items@')) do e.insert{name = k, count = v} end rcon.print(1)"#,
            &[("items", &stringify(&kits2()))],
        ),
    )
    .await?;
    let args = json!({"resource": "iron-ore", "per_second": 0.75, "x": x, "y": y});
    let (a, _) = mine(c, w, args.clone()).await?;
    let b = other.tool("mine_patch", args).await?;
    check!(c, b.ok, "the second one's mine_patch: {}", b.error);
    let b = show(&b.result["id"]);
    w.lua(&format!("game.speed={}", speed())).await?;
    let (ga, gb) = w
        .server
        .until_every(
            "both outposts",
            env_num("WALL", 900.0),
            Duration::from_millis(400),
            async || {
                let ga = status(w, &a).await?;
                let gb = other
                    .tool("goal", json!({"action": "status", "id": b}))
                    .await?
                    .result;
                Ok((ga["status"] != "ACTIVE" && gb["status"] != "ACTIVE").then_some((ga, gb)))
            },
        )
        .await?;
    check!(
        c,
        ga["status"] == "COMPLETE" && gb["status"] == "COMPLETE",
        "both outposts: {} {} and {} {}",
        show(&ga["status"]),
        show(&ga["reason"]),
        show(&gb["status"]),
        show(&gb["reason"])
    );
    let both = json_of(&in_mod(w, WHOSE).await?)?;
    for (who, r) in ["first", "second"].iter().zip([&both[0], &both[1]]) {
        let parts = list(&r["parts"]).len() as f64;
        check!(
            c,
            parts > 0.0
                && num(&r["standing"]) == parts
                && num(&r["own"]) == parts
                && num(&r["theirs"]) == 0.0,
            "the {who} engineer's outpost stands and is its own: {parts} parts, {} standing, {} built by it, {} by the other",
            show(&r["standing"]),
            show(&r["own"]),
            show(&r["theirs"])
        );
    }
    let seen: HashSet<String> = list(&both[0]["parts"]).iter().map(spot_key).collect();
    let same: Vec<Value> = list(&both[1]["parts"])
        .into_iter()
        .filter(|p| seen.contains(&spot_key(p)))
        .collect();
    check!(
        c,
        same.is_empty(),
        "no spot is in both engineers' outposts: {}",
        stringify(&json!(same))
    );
    boxes_apart(
        c,
        &both[0],
        &both[1],
        "the two engineers' boxes don't overlap",
    )?;
    Ok(format!(
        "two engineers on one patch at once: {} and {} parts, each its own engineer's, none shared, boxes apart",
        list(&both[0]["parts"]).len(),
        list(&both[1]["parts"]).len()
    ))
}
