//! Deliveries, recycling and busy machines.
use super::*;

// Step 5 in the game (Fulgora): keep-busy's request for an import, with the selector and executor stubbed so the case is
// deterministic: asked once (one chat line, one keep_busy_needs_owner event); jobs in between (as a finished goal's feeding) wake nothing
// more; the items delivered but still not enough to plan with: no "Got" line and nothing repeated over many delivery checks; once it
// goes on, one "Got what I asked for". The request also names a fluid, which the delivery check never looks up as an item.
pub(in super::super::super) async fn check_delivery(w: &World<'_>) -> R<String> {
    let case = "planets/delivery";
    let pre = r##"__ai-engineer-nayfall__ local A, MS, G, C = mod('autopilot'), mod('milestones'), mod('goals'), mod('cells') local rec = storage.engineers[0] local e = rec.entity "##;
    // (Feeding: a finished goal of keep-busy's being fed, through goal_work's cells.decide as in the game.)
    w.lua(&format!(
        r##"{pre}aie_rr = nil aie_test = aie_test or {{current = MS.current, carry = A.carry_out, runnable = G.runnable, decide = C.decide}} storage.test_mode = "blocked" local fed = {{id = "gT", item = "stone-brick", origin = "AUTONOMOUS", status = "COMPLETE", surface = e.surface.name}} G.runnable = function(r, kb) if storage.test_mode == "feed" then return {{fed}} end return aie_test.runnable(r, kb) end C.decide = function(r, w, goal, h) if goal == fed then storage.test_mode = "blocked" return {{kind = "walk", args = {{x = r.entity.position.x + 1, y = r.entity.position.y}}, describe = "feeding the stone-brick machines (test)"}} end return aie_test.decide(r, w, goal, h) end local intent = {{kind = "automate", key = "automate:test", pack = "stone-brick", tech = "test-tech", text = "automate stone-brick -> test-tech"}} MS.current = function(r) local c = storage.milestones and storage.milestones[0] local rr = MS.research_rev(r.entity.force) if aie_rr ~= rr then aie_rr = rr if c then c.skip = nil end end if c and c.skip and c.skip[intent.key] then return {{kind = "idle", key = "idle", text = "nothing left to do here"}} end return intent end A.carry_out = function(r) local m = storage.test_mode if m == "enough" then return nil, "test: enough here" end return nil, nil, "test: needs coal", "NEEDS_IMPORT", {{items = {{"coal"}}, fluids = {{"water"}}, count = 14, what = "stone-brick (test)"}} end e.remove_item{{name = "coal", count = 1000}} rec.auto = nil storage.milestones = nil rcon.print(1)"##
    ))
    .await?;
    let lines = std::cell::RefCell::new(Vec::<String>::new());
    let after = std::cell::Cell::new(0i64);
    let read = async || -> R<Value> {
        let p = w.game.poll_full(0, false, false, after.get()).await?;
        for l in list(&p["build_log"]) {
            after.set(after.get().max(l["n"].as_i64().unwrap_or(0)));
            lines
                .borrow_mut()
                .push(l["text"].as_str().unwrap_or("").to_string());
        }
        parse(&w.lua(&format!(
            r##"{pre}local r = MS.record_of(0, e.surface) or {{}} local n = 0 for _, x in ipairs(storage.events) do if x.owner == 0 and x.kind:find("^keep_busy") then n = n + 1 end end rcon.print(helpers.table_to_json({{state = r.state or "-", events = n, status = (rec.auto or {{}}).status or "-"}}))"##
        ))
        .await?)
    };
    let count = |pattern: &str| -> usize {
        re(pattern)
            .map(|r| lines.borrow().iter().filter(|l| r.is_match(l)).count())
            .unwrap_or(0)
    };
    let run = async |secs: u64| -> R<Value> {
        w.lua("game.speed = 20").await?;
        sleep(Duration::from_secs(secs)).await;
        w.lua("game.speed = 1").await?;
        read().await
    };
    let events0 = number(&w.lua(&format!(r##"{pre}local n = 0 for _, x in ipairs(storage.events) do if x.owner == 0 and x.kind:find("^keep_busy") then n = n + 1 end end rcon.print(n)"##)).await?);
    let all = || lines.borrow().join(" / ");
    let said = async {
        w.game.test_keep_busy(true).await?;
        let a = run(2).await?;
        check!(
            case,
            a["state"] == "needs_owner" && num(&a["events"]) - events0 == 1.0 && count(r"^I need something") == 1 && !a["status"].as_str().unwrap_or("").starts_with("error"),
            "asked once, woken once ({a}; {})",
            all()
        );
        for _ in 0..3 {
            w.lua(&format!(r##"{pre}storage.test_mode = "feed" rcon.print(1)"##)).await?;
            run(1).await?;
        }
        let b = read().await?;
        check!(case, num(&b["events"]) - events0 == 1.0 && count(r"feeding the stone-brick machines") >= 1, "a finished goal's feeding wakes nothing more ({b}; {})", all());
        w.lua(&format!(r##"{pre}e.insert{{name = "coal", count = 14}} rcon.print(1)"##)).await?;
        let c = run(4).await?; // (about 4,800 ticks: 16 delivery checks)
        check!(
            case,
            count(r"^Got what I asked for") == 0 && count(r"^I need something") == 1 && num(&c["events"]) - events0 == 1.0 && !c["status"].as_str().unwrap_or("").starts_with("error"),
            "delivered but still blocked: nothing said again ({c}; {})",
            all()
        );
        // Research changes (here by script): the request is looked at again, the coal still held counts as a delivery once more, and
        // this time it goes on (planning would now count it).
        w.lua(&format!(
            r##"{pre}storage.test_mode = "enough" local f = e.force local names = {{}} for n, t in pairs(f.technologies) do if t.enabled and not t.researched then names[#names + 1] = n end end table.sort(names) f.technologies[names[1]].researched = true rcon.print(1)"##
        ))
        .await?;
        run(2).await?;
        let d = run(3).await?;
        check!(
            case,
            count(r"^Got what I asked for") == 1 && count(r"^I need something") == 1 && d["state"] != "needs_owner",
            "after research, once it goes on: one \"Got what I asked for\", the request not told again ({d}; {})",
            all()
        );
        Ok::<String, String>(format!(
            "delivery: asked once and woken once; a finished goal's feeding woke nothing; delivered but still blocked: nothing said over 16 checks; after research one \"Got what I asked for\" ({} wake events in all)",
            num(&d["events"]) - events0
        ))
    }
    .await?;
    w.game.test_keep_busy(false).await?;
    w.lua(&format!(
        r##"{pre}MS.current = aie_test.current A.carry_out = aie_test.carry G.runnable = aie_test.runnable C.decide = aie_test.decide storage.test_mode = nil rec.auto = nil storage.milestones = nil if rec.job then rec.job = nil end e.remove_item{{name = "coal", count = 1000}} rcon.print(1)"##
    ))
    .await?;
    Ok(said)
}

// Fulgora past what hand-crafting reaches (every technology it does by hand marked done): green circuits, then iron and copper
// plates, only come out of a recycler's hidden recipes. The selector names that step instead of "nothing left to do here", and
// keep-busy asks for it. Run last: it researches.
pub(in super::super::super) async fn check_recycle_step(w: &World<'_>) -> R<String> {
    let case = "planets/recycle-step";
    let pre = r##"__ai-engineer-nayfall__ local MS, W = mod('milestones'), mod('world') local rec = storage.engineers[0] local e = rec.entity "##;
    // (Earlier checks researched things.)
    w.lua("game.forces.player.reset() rcon.print(1)").await?;
    let mut seen = Vec::new();
    for (research, want) in [
        (
            r#""recycling","steel-processing","advanced-circuit","low-density-structure","processing-unit","battery","concrete","holmium-processing","steel-axe""#,
            r"^recycle processing-unit for electronic-circuit -> electronics$",
        ),
        (
            r#""electronics""#,
            r"^recycle \S+ for \S+ -> automation-science-pack$",
        ),
        (
            r#""automation-science-pack","plastics""#,
            r"^recycle \S+ for (copper|iron)-plate -> automation$",
        ),
    ] {
        let raw = w
            .lua(&format!(
                r##"{pre}for _, n in ipairs({{{research}}}) do e.force.technologies[n].researched = true end local f = W.frontier_facts(e.force, e.surface, e.position) local i = MS.choose({{tick = game.tick, triggers = f.triggers, labs = f.labs}}) rcon.print(helpers.table_to_json({{text = i.text, step = i.recycle and MS.recycle_step(i.recycle) or ""}}))"##
            ))
            .await?;
        let got = parse(&raw)?;
        let (text, step) = (
            got["text"].as_str().unwrap_or(""),
            got["step"].as_str().unwrap_or(""),
        );
        check_match!(case, text, want, "after {research} ({raw})");
        check!(
            case,
            re(r"^build a recycler \(.*processing-unit.*\) powered by lightning-rod( and accumulator)? on \S+ and recycle ")?
                .is_match(step),
            "the step names the recycler and its power ({step})"
        );
        seen.push(text.to_string());
    }
    // (What it can't do by hand, a lab technology past salvage.HAND_UNITS, is asked of the owner: once what it can is done.)
    w.lua(r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] rec.entity.force.technologies.automation.researched = true for _, t in pairs(rec.entity.force.technologies) do if not t.prototype.research_trigger and t.research_unit_count <= 10 then t.researched = true end end rec.auto = nil storage.milestones = nil rcon.print(1)"##)
        .await?;
    w.game.test_keep_busy(true).await?;
    let mut doing = String::new();
    for _ in 0..40 {
        doing = w
            .lua(r##"__ai-engineer-nayfall__ local s = storage.engineers[0].auto or {} rcon.print(s.status or "")"##)
            .await?;
        if doing.contains("recycler") {
            break;
        }
        sleep(Duration::from_millis(500)).await;
    }
    w.game.test_keep_busy(false).await?;
    check_match!(
        case,
        doing.as_str(),
        r"^Autopilot here: waiting for you to build a recycler ",
        "keep-busy asks for the recycler"
    );
    Ok(format!("recycle steps: {}; {doing}", seen.join("; ")))
}

// A machine asked to take something while it still holds other work (an unpowered recycler with gears, or one starved of power
// mid-craft, whose input is empty and which says it isn't crafting) is no failed step; the engineer's own furnace gives back ore
// it can't work on; a goal of the owner's blocked by failing jobs is taken up again.
pub(in super::super::super) async fn check_busy_machines(w: &World<'_>) -> R<String> {
    let case = "planets/busy-machines";
    let pre = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface "##;
    let made = w
        .lua(&format!(
            r##"{pre}local function put(name) local p = s.find_non_colliding_position(name, e.position, 8, 0.5, true) local x = s.create_entity{{name = name, position = p, force = e.force}} rec.built = rec.built or {{}} rec.built[x.unit_number] = x return x end
e.force.technologies.recycling.researched = true local r, f = put("recycler"), put("stone-furnace") local pole = s.create_entity{{name = "medium-electric-pole", position = s.find_non_colliding_position("medium-electric-pole", r.position, 4, 0.5, true), force = e.force}} storage.t_r, storage.t_f = r, f e.insert{{name = "processing-unit", count = 4}} e.insert{{name = "iron-ore", count = 10}}
local held = r.insert{{name = "iron-gear-wheel", count = 3}} rcon.print(helpers.table_to_json({{r = r.position, f = f.position, energy = r.energy, held = held}}))"##
        ))
        .await?;
    let made = parse(&made)?;
    check!(
        case,
        made["energy"] == json!(0) && made["held"] == json!(3),
        "the recycler holds the gears without power ({made})"
    );
    // The insert's job to its end: its kind (job_done or job_failed) and what it said.
    let feed = async |item: &str, at: &Value| -> R<(String, Value)> {
        let seen = w.game.poll(0).await?["seq"].as_i64().unwrap_or(0);
        tool(
            w,
            "insert",
            json!({"item": item, "count": 2, "x": at["x"], "y": at["y"]}),
        )
        .await?;
        for _ in 0..120 {
            let poll = w.game.poll(seen).await?;
            if let Some(x) = list(&poll["items"])
                .iter()
                .find(|x| x["kind"] == "job_failed" || x["kind"] == "job_done")
            {
                return Ok((
                    x["kind"].as_str().unwrap_or("").to_string(),
                    x["data"].clone(),
                ));
            }
            sleep(Duration::from_millis(250)).await;
        }
        Err("the insert job didn't end".into())
    };
    let got = feed("processing-unit", &made["r"]).await?;
    check!(
        case,
        got.0 == "job_done" && got.1.to_string().contains("still holds iron-gear-wheel"),
        "an unpowered recycler holding gears: nothing put in, no failure ({got:?})"
    );
    // (A craft started with too little energy to progress: the state a lightning-fed recycler is left in.)
    w.lua(&format!(r##"{pre}storage.t_r.get_inventory(defines.inventory.crafter_input).clear() storage.t_r.insert{{name = "iron-gear-wheel", count = 1}} storage.t_r.energy = 3000 game.tick_paused = false rcon.print(1)"##)).await?;
    sleep(Duration::from_millis(1500)).await;
    let starved = w
        .lua(&format!(r##"{pre}local r = storage.t_r r.crafting_progress = 0 rcon.print(helpers.table_to_json({{empty = r.get_inventory(defines.inventory.crafter_input).is_empty(), crafting = r.is_crafting(), takes = r.can_insert{{name = "processing-unit"}}}}))"##))
        .await?;
    let starved = parse(&starved)?;
    check!(
        case,
        starved == json!({"empty": true, "crafting": false, "takes": false}),
        "starved mid-craft it looks idle and still takes nothing else ({starved})"
    );
    let got = feed("processing-unit", &made["r"]).await?;
    check!(
        case,
        got.0 == "job_done"
            && got
                .1
                .to_string()
                .contains("still finishing iron-gear-wheel-recycling"),
        "a recycler starved mid-craft: nothing put in, no failure ({got:?})"
    );
    // The wait ends: the same craft five minutes old is said as a failure, gears still in the input come back instead.
    let age = format!(
        r##"{pre}rec.machine_waits[storage.t_r.unit_number].at = game.tick - 18000 rcon.print(1)"##
    );
    w.lua(&age).await?;
    let got = feed("processing-unit", &made["r"]).await?;
    check!(
        case,
        got.0 == "job_failed" && got.1.to_string().contains("no progress for 5 minutes"),
        "a craft that made no progress for five minutes is said ({got:?})"
    );
    let had = w.lua(&format!(r##"{pre}storage.t_r.get_inventory(defines.inventory.crafter_input).insert{{name = "iron-gear-wheel", count = 2}} rcon.print(e.get_item_count("iron-gear-wheel"))"##)).await?;
    feed("processing-unit", &made["r"]).await?;
    let has = w
        .lua(&format!(
            r##"{pre}rcon.print(e.get_item_count("iron-gear-wheel"))"##
        ))
        .await?;
    check!(
        case,
        number(&has) - number(&had) == 2.0,
        "past the wait the gears come back ({had} -> {has})"
    );
    // Somebody else's furnace with other ore and no fuel: nothing will happen by itself, so it is said at once.
    w.lua(&format!(r##"{pre}storage.t_f.get_inventory(defines.inventory.crafter_input).clear() storage.t_f.insert{{name = "copper-ore", count = 3}} rec.built[storage.t_f.unit_number] = nil rcon.print(1)"##)).await?;
    let got = feed("iron-ore", &made["f"]).await?;
    check!(
        case,
        got.0 == "job_failed" && got.1.to_string().contains("has no fuel"),
        "a dry furnace is not waited for ({got:?})"
    );
    w.lua(&format!(r##"{pre}storage.t_f.get_inventory(defines.inventory.crafter_input).clear() rec.built[storage.t_f.unit_number] = storage.t_f rcon.print(1)"##)).await?;
    // The engineer's own furnace with no fuel and other ore, then another metal's plates in its output: both come back.
    for (prep, back) in [
        (
            r#"storage.t_f.insert{name = "copper-ore", count = 3}"#,
            "copper-ore",
        ),
        (
            r#"storage.t_f.get_inventory(defines.inventory.crafter_input).clear() storage.t_f.get_output_inventory().insert{name = "copper-plate", count = 3}"#,
            "copper-plate",
        ),
    ] {
        let had = w
            .lua(&format!(
                r##"{pre}{prep} rcon.print(e.get_item_count("{back}"))"##
            ))
            .await?;
        let got = feed("iron-ore", &made["f"]).await?;
        let has = w
            .lua(&format!(r##"{pre}rcon.print(e.get_item_count("{back}"))"##))
            .await?;
        check!(
            case,
            got.0 == "job_done" && number(&has) - number(&had) == 3.0,
            "the furnace's {back} comes back and the iron ore goes in ({had} -> {has}; {got:?})"
        );
    }
    // A goal of the owner's that failing jobs blocked long ago.
    w.lua(&format!(r##"{pre}local G = mod('goals') local r = G.add(rec, "iron-gear-wheel", 0.1, "player") local g = G.get(0, r.id) G.block(rec, g, "EXECUTOR_ERROR", "test") g.finished = game.tick - 36000 storage.goals[0].replan_at = 0 storage.t_goal = g.id rcon.print(1)"##)).await?;
    sleep(Duration::from_millis(2000)).await;
    let goal = w
        .lua(&format!(r##"{pre}local g = mod('goals').get(0, storage.t_goal) rcon.print(g.status .. " " .. tostring(g.retries))"##))
        .await?;
    check!(
        case,
        goal.ends_with(" 1"),
        "the blocked goal is tried again ({goal})"
    );
    Ok("busy machines: waited for without failing, stuck ore and plates taken back, a blocked goal retried".into())
}

// Keep-busy builds and runs the recycler (salvage.lua), on a fresh Fulgora server: the technologies hand-recycling reaches are
// marked done and the parts granted, then the engineer sets up recycler, lightning rod and pole, recycles blue circuits into
// green ones (electronics), makes the lab out of them (automation-science-pack) and feeds it red packs (automation).
pub(in super::super::super) async fn check_recycler_build(w: &World<'_>) -> R<String> {
    let case = "planets/recycler-build";
    w.lua(r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity for _, n in ipairs({"recycling","steel-processing","advanced-circuit","low-density-structure","processing-unit","battery","concrete","holmium-processing","steel-axe"}) do e.force.technologies[n].researched = true end for n, c in pairs({recycler = 1, ["lightning-rod"] = 1, ["medium-electric-pole"] = 1, ["processing-unit"] = 5, ["low-density-structure"] = 8, ["iron-gear-wheel"] = 80, ["transport-belt"] = 0, ["solid-fuel"] = 10, battery = 5}) do if c > 0 then e.insert{name = n, count = c} end end rcon.print(1)"##)
        .await?;
    // Red science before electronics and automation: the goal takes the research steps itself (the recycle steps) and then builds the
    // sorting cell. Asked for more than the lightning can give (best case, two accumulators) it is accepted at that cap, and says so.
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_second": 0.167}),
    )
    .await?;
    let goal = &r["result"];
    check!(
        case,
        goal["status"] == "ACTIVE"
            && (num(&goal["target_per_second"]) - 0.0425).abs() < 0.0005
            && re(r"^asked 0\.167/s; lightning power on Fulgora caps this at about 0\.0425/s, so I'm building for that")?
                .is_match(goal["rate_capped"].as_str().unwrap_or(""))
            && re(r"^Started, asked 0\.167/s; lightning power on Fulgora caps")?.is_match(goal["note"].as_str().unwrap_or("")),
        "a red science goal above what the lightning gives is accepted at the cap and says so ({r})"
    );
    // (Changing a rate isn't supported: said, not answered with the status.)
    let changed = tool(w, "goal", json!({"id": goal["id"], "per_second": 0.0425})).await?;
    check!(
        case,
        changed
            .to_string()
            .contains("A goal's rate can't be changed. Cancel"),
        "a rate given with only an id says how to change it ({changed})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": goal["id"]})).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 1}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE"
            && re(r"sorting cell")?.is_match(r["result"]["fed"].as_str().unwrap_or("")),
        "within it, a red science goal is active and runs the research steps first ({r})"
    );
    tool(
        w,
        "goal",
        json!({"action": "cancel", "id": r["result"]["id"]}),
    )
    .await?;
    // Electronic circuits only a recycler gives: a recycle goal (one a minute asks for 5 in its chest), done when the
    // recycler it builds and feeds by hand has put them there, in words that say so and with no rate measured.
    let r = tool(
        w,
        "goal",
        json!({"item": "electronic-circuit", "per_minute": 1}),
    )
    .await?;
    let (goal, id) = (&r["result"], r["result"]["id"].clone());
    check!(
        case,
        goal["status"] == "ACTIVE"
            && goal["target_count"] == json!(5)
            && re(r"hand-fed recycling")?.is_match(goal["fed"].as_str().unwrap_or("")),
        "an electronic-circuit goal is a hand-fed recycle goal ({r})"
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let mut got = goal.clone();
    for _ in 0..300 {
        if got["status"] != "ACTIVE" {
            break;
        }
        sleep(Duration::from_millis(1000)).await;
        w.game.poll(0).await?;
        got = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].clone();
    }
    let chest = w
        .lua(r##"__ai-engineer-nayfall__ local n = 0 local e = storage.engineers[0].entity for _, c in ipairs(e.surface.find_entities_filtered{type = "container"}) do n = n + c.get_item_count("electronic-circuit") end rcon.print(n)"##)
        .await?;
    let reason = got["reason"].as_str().unwrap_or("");
    check!(
        case,
        got["status"] == "COMPLETE"
            && num(&got["collected"]) >= 5.0
            && chest.trim().parse::<f64>().unwrap_or(0.0) >= 5.0
            && re(r"collected by hand-fed recycling")?.is_match(reason)
            && re(r"not an automated line")?.is_match(reason)
            && !reason.contains("is automated")
            && got["measured_per_second"].is_null()
            && got["verified"].is_null(),
        "the circuits reach the goal's chest and it says hand-fed recycling ({got}; {chest} in chests)"
    );
    // (More parts for keep-busy's own run below: the goal used some.)
    w.lua(r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity for n, c in pairs({["processing-unit"] = 5, ["iron-gear-wheel"] = 80, ["solid-fuel"] = 10}) do e.insert{name = n, count = c} end rcon.print(1)"##)
        .await?;
    w.game.test_keep_busy(true).await?;
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let read = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local o = {researched = {}, built = {}, doing = rec.auto and rec.auto.status or "", job = rec.job and rec.job.describe or "", tick = game.tick} for _, n in ipairs({"electronics","automation-science-pack","automation"}) do o.researched[n] = e.force.technologies[n].researched end for _, x in pairs(rec.built or {}) do if x.valid then o.built[x.name] = (o.built[x.name] or 0) + 1 if x.name == "recycler" then o.crafts = x.products_finished o.powered = x.is_connected_to_electric_network() end end end rcon.print(helpers.table_to_json(o))"##;
    let (mut last, mut said, mut got) = (String::new(), Vec::new(), Value::Null);
    let mut electronics = Value::Null;
    for _ in 0..600 {
        sleep(Duration::from_millis(500)).await;
        got = parse(&w.lua(read).await?)?;
        let now = format!(
            "{} | {}",
            got["doing"].as_str().unwrap_or(""),
            got["job"].as_str().unwrap_or("")
        );
        if now != last {
            said.push(format!("{}: {now}", got["tick"]));
            last = now;
        }
        if electronics.is_null() && got["researched"]["electronics"] == json!(true) {
            electronics = got.clone();
        }
        if got["researched"]["automation"] == json!(true) {
            break;
        }
    }
    w.game.test_keep_busy(false).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    if got["researched"]["automation"] != json!(true) {
        eprintln!(
            "recycler build: {}\n{}",
            got,
            said[said.len().saturating_sub(60)..].join("\n")
        );
    }
    check!(
        case,
        !electronics.is_null()
            && electronics["built"]["recycler"] == json!(1)
            && electronics["built"]["lightning-rod"] == json!(1)
            && electronics["built"]["medium-electric-pole"] == json!(1)
            && electronics["powered"] == json!(true)
            && num(&electronics["crafts"]) >= 1.0,
        "electronics from a powered recycler of its own ({electronics})"
    );
    check!(
        case,
        got["researched"]["automation-science-pack"] == json!(true)
            && got["researched"]["automation"] == json!(true)
            && got["built"]["lab"] == json!(1)
            && got["built"]["accumulator"] == json!(1)
            && got["built"]["recycler"] == json!(1),
        "then the lab and automation ({got})"
    );
    Ok(format!(
        "recycler build: electronics at tick {}, automation at tick {}, {} recycler crafts; built {}",
        electronics["tick"], got["tick"], got["crafts"], got["built"]
    ))
}
