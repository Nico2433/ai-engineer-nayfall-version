//! The owner's ask on a copy of their save and mods. Their map ping, then `goal add` as the model calls it, and
//! what gets built, measured and said. ASK_KEEP=1 instead adds a hand-fed goal of keep-busy's for ASK_ITEM and turns
//! keep-busy on. ASK_ITEM=a,b asks for b once a has ended. ASK_AT="x,y" is the ping (default 10,70); "none" pings nothing. ASK_MINUTES (30) game minutes at most.
//! ASK_LUA=<file> prepares the copy first (run in the mod; what it writes to `ask_lua.txt` is printed), ASK_WARM game minutes
//! run before the ask, ASK_RATE is the rate asked for, a minute, ASK_SIDE=a,b the side for each item; ASK_SETTLE=<n> runs n game minutes on once it has ended, ASK_AFTER=<file>
//! runs at the end (`ask_after.txt` is printed).
use super::slow_ticks;
use super::util::{modj, modl};
use crate::R;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use std::path::PathBuf;
use std::time::Duration;

const T: &str = "bus-ask";

async fn ask(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    let item = crate::case::selector("ASK_ITEM").unwrap_or_else(|| "logistic-science-pack".into());
    let keep = crate::case::selector("ASK_KEEP").is_some();
    let at = crate::case::selector("ASK_AT").unwrap_or_else(|| "10,70".into());
    let minutes: f64 = crate::case::selector("ASK_MINUTES")
        .and_then(|v| v.parse().ok())
        .unwrap_or(30.0);
    println!("{}", modl(server, "for _, id in ipairs(mod('util').engineer_order()) do local r = storage.engineers[id] if r.entity and r.entity.valid then storage.who = id break end end \
        local rec = storage.engineers[storage.who] local e = rec.entity local B = mod('base_supply') \
        local out = {'engineer at ' .. math.floor(e.position.x) .. ',' .. math.floor(e.position.y) .. ', owner ' .. rec.owner .. ', use-force-production ' .. tostring(B.on()) .. ', keep-busy ' .. tostring((storage.keep_busy or {})[storage.who])} \
        out[#out + 1] = 'a bus possible near home: ' .. tostring(mod('bus_find').possible(e.surface, e.force, mod('where').home(rec))) \
        for _, g in ipairs(mod('goals').list(storage.who)) do if g.status ~= 'CANCELLED' then out[#out + 1] = 'standing: ' .. g.id .. ' ' .. tostring(g.item) .. ' ' .. tostring(g.origin) .. ' ' .. g.status end end \
        rcon.print(table.concat(out, '\\n'))").await?.trim());
    modj(server, "storage.ticks = 0 local h = script.get_event_handler(defines.events.on_tick) \
        script.on_event(defines.events.on_tick, function(event) local prof = helpers.create_profiler() h(event) prof.stop() helpers.write_file('ask_ticks.txt', {'', event.tick, ' ', prof, '\\n'}, true) end) rcon.print('{}')").await?;
    if let Some(file) = crate::case::selector("ASK_LUA") {
        let code = std::fs::read_to_string(&file).map_err(|e| format!("{file:?}: {e}"))?;
        modl(server, &slow_ticks::one_line(&code)).await?;
        println!("{}", server.script_output("ask_lua.txt").trim());
    }
    if let Some(warm) = crate::case::selector("ASK_WARM").and_then(|v| v.parse::<f64>().ok()) {
        let now = "rcon.print(helpers.table_to_json({tick = game.tick}))";
        let until = modj(server, now).await?["tick"].as_i64().unwrap_or(0) + (warm * 3600.0) as i64;
        modj(
            server,
            "game.tick_paused = false game.speed = 30 rcon.print('{}')",
        )
        .await?;
        server
            .until_every(
                "the lines to fill",
                900.0,
                Duration::from_secs(2),
                async || {
                    Ok(
                        (modj(server, now).await?["tick"].as_i64().unwrap_or(0) >= until)
                            .then_some(()),
                    )
                },
            )
            .await?;
    }
    // What it says from here on: the chat's lines, its own log and the events the app would get.
    modj(server, "storage.chat_log[storage.who] = {} local rec = storage.engineers[storage.who] storage.said_from = rec.auto and rec.auto.log_n or 0 \
        local u = mod('util') local emit = u.emit u.emit = function(id, kind, data) helpers.write_file('ask_events.txt', {'', game.tick, ' ', kind, ' ', helpers.table_to_json(data or {}), '\\n'}, true) return emit(id, kind, data) end rcon.print('{}')").await?;
    let lines = format!(
        "local e = storage.engineers[storage.who].entity local br = mod('bus_read') local at = '{at}' \
        local x, y = at:match('([^,]+),([^,]+)') local bus = br.read(e.surface, e.force, x and {{x = tonumber(x), y = tonumber(y)}} or {{x = 10, y = 70}}) \
        if not bus then rcon.print('no bus read there') return end local out = {{br.describe(bus)}} \
        for _, l in ipairs(bus.lines) do local a, b = br.center(bus, l.from, l.y), br.center(bus, l.to, l.y) local n = {{}} \
          for _, t in ipairs(e.surface.find_entities_filtered{{area = {{{{math.min(a.x, b.x), math.min(a.y, b.y)}}, {{math.max(a.x, b.x), math.max(a.y, b.y)}}}}, type = {{'transport-belt', 'underground-belt', 'splitter'}}}}) do \
            for i = 1, t.get_max_transport_line_index() do for _, c in ipairs(t.get_transport_line(i).get_contents()) do n[c.name] = (n[c.name] or 0) + c.count end end end \
          out[#out + 1] = 'line y=' .. a.y .. ' x ' .. a.x .. '..' .. b.x .. ': ' .. serpent.line(n) end rcon.print(table.concat(out, '\\n'))"
    );
    println!(
        "the bus at the start:\n{}",
        modl(server, &lines).await?.trim()
    );
    if keep {
        println!("{}", modl(server, &format!("local rec = storage.engineers[storage.who] \
            for _, g in ipairs(mod('goals').list(storage.who)) do if g.item == '{item}' and g.status ~= 'CANCELLED' then g.status = 'CANCELLED' rcon.print('cancelled in the copy: ' .. g.id .. ' of ' .. g.origin) end end \
            local g = mod('goals').add(rec, '{item}', 60, 'AUTONOMOUS') \
            mod('bridge_chat').set_busy(storage.who, true) rcon.print('keep-busy on, hand-fed goal ' .. g.id)")).await?.trim());
    }
    // Several items (comma between them) are asked for one after the other, each once the one before has ended.
    let mut jobs: std::collections::BTreeMap<String, usize> = Default::default();
    let mut began = 0;
    for (n, item) in item.split(',').enumerate() {
        if at != "none" {
            modj(server, &format!("local rec = storage.engineers[storage.who] local p = rec.owner > 0 and game.get_player(rec.owner) \
            mod('marks').record(p or {{index = rec.owner, name = 'owner', force = rec.entity.force, surface = rec.entity.surface}}, '[gps={at},nauvis]', storage.who) rcon.print('{{}}')")).await?;
            println!("pinged ({at})");
            println!("{}", modl(server, "local rec = storage.engineers[storage.who] local who, state = mod('util').asking(rec) local k = (storage.pings or {})[storage.who] or {} \
            rcon.print('asking: ' .. state .. ', speaker ' .. serpent.line(rec.speaker) .. ', kept ' .. serpent.line(k) .. ', recalled ' .. #mod('marks').recalled(rec) .. ', tick ' .. game.tick)").await?.trim());
        }
        if !keep && crate::case::selector("ASK_NOASK").is_none() {
            let rate = crate::case::selector("ASK_RATE")
                .map_or_else(String::new, |r| format!(", per_minute = {r}"));
            let side = crate::case::selector("ASK_SIDE")
                .and_then(|v| v.split(',').nth(n).map(|s| format!(", side = '{s}'")))
                .unwrap_or_default();
            let said = modj(server, &format!("rcon.print(helpers.table_to_json(mod('tools').run(storage.who, 'goal', {{action = 'add', item = '{item}'{rate}{side}}})))")).await?;
            println!("goal add answered: {said}");
        }
        modj(
            server,
            "game.tick_paused = false game.speed = 30 rcon.print('{}')",
        )
        .await?;

        const STATE: &str = "local rec = storage.engineers[storage.who] local goal for _, g in ipairs(mod('goals').list(storage.who)) do if g.hung then goal = g end end \
        local b = goal and mod('block_build').get(goal.hung.block) local j = rec.job \
        rcon.print(helpers.table_to_json({tick = game.tick, id = goal and goal.id, status = goal and goal.status, reason = goal and goal.reason, doing = goal and goal.hung.doing, \
        phase = b and b.phase, why = b and b.why, waiting = b and b.waiting, news = rec.auto and rec.auto.news, \
        job = j and (tostring(j.kind) .. ' ' .. tostring(j.info and j.info.label or j.describe or '')) or nil}))";
        let start = modj(
            server,
            "rcon.print(helpers.table_to_json({tick = game.tick}))",
        )
        .await?["tick"]
            .as_i64()
            .unwrap_or(0);
        let mut last = String::new();
        let mut resumes = 0;
        began = if began == 0 { start } else { began };
        server
        .until_every("the block", 3000.0, Duration::from_secs(2), async || {
            let s = modj(server, STATE).await?;
            let gm = (s["tick"].as_i64().unwrap_or(0) - start) as f64 / 3600.0;
            *jobs
                .entry(
                    s["job"]
                        .as_str()
                        .unwrap_or("idle")
                        .chars()
                        .take(60)
                        .collect(),
                )
                .or_default() += 1;
            let line = format!(
                "{} {} {} {} | {} {} | news: {}",
                s["id"], s["status"], s["phase"], s["doing"], s["why"], s["reason"], s["news"]
            );
            if line != last {
                println!("  {gm:5.1} min: {line} (waiting {})", s["waiting"]);
                last = line;
            }
            // (The owner's resume: what a blocked build needs to go on.)
            if s["status"] == serde_json::json!("BLOCKED") && resumes < 3 && s["why"].as_str().is_some_and(|w| w.contains("ghosts")) {
                resumes += 1;
                println!("  {gm:5.1} min: goal resume ({resumes})");
                modj(server, &format!("rcon.print(helpers.table_to_json(mod('tools').run(storage.who, 'goal', {{action = 'resume', id = {}}})))", s["id"])).await?;
                return Ok(None);
            }
            let ended = ["done", "blocked", "cancelled"]
                .iter()
                .any(|p| s["phase"] == serde_json::json!(p));
            Ok((ended || gm >= minutes).then_some(()))
        })
        .await?;
    }
    println!("{}", modl(server, "local rec = storage.engineers[storage.who] local out = {} \
        for _, g in ipairs(mod('goals').list(storage.who)) do if g.status ~= 'CANCELLED' or g.hung then out[#out + 1] = 'goal ' .. g.id .. ' ' .. tostring(g.item) .. ' ' .. g.origin .. (g.hung and ' hung ' or ' ') .. g.status .. ': ' .. tostring(g.reason) \
            if g.hung then for _, x in ipairs(g.trace or {}) do out[#out + 1] = '  trace: ' .. tostring(x) end local b = mod('block_build').get(g.hung.block) \
              if b and b.todo then local n = {} for _, t in ipairs(b.todo) do n[t.name] = (n[t.name] or 0) + 1 end out[#out + 1] = '  block ' .. tostring(b.phase) .. ': ' .. serpent.line(n) \
                out[#out + 1] = '  machines ' .. tostring(b.machines) .. ', planned ' .. tostring(b.block and b.block.rate) .. '/s, measured ' .. tostring(g.tasks[#g.tasks].measured) .. '/min, lacks ' .. serpent.line(b.to_craft or {}) end end end end \
        for _, l in ipairs(rec.auto and rec.auto.log or {}) do if (l.n or 0) > storage.said_from then out[#out + 1] = 'log: ' .. l.text end end \
        for _, l in ipairs(storage.chat_log[storage.who] or {}) do out[#out + 1] = 'chat: ' .. tostring(l.who) .. ': ' .. serpent.line(l.text) end \
        rcon.print(table.concat(out, '\\n'))").await?.trim());
    for l in server.script_output("ask_events.txt").lines() {
        println!("event: {}", l.chars().take(400).collect::<String>());
    }
    // ASK_SETTLE game minutes more, the lines and what the block says printed after each.
    let settle = crate::case::selector("ASK_SETTLE")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    for minute in 1..=settle {
        let now = "rcon.print(helpers.table_to_json({tick = game.tick}))";
        let until = modj(server, now).await?["tick"].as_i64().unwrap_or(0) + 3600;
        server
            .until_every("a minute more", 900.0, Duration::from_secs(1), async || {
                Ok((modj(server, now).await?["tick"].as_i64().unwrap_or(0) >= until).then_some(()))
            })
            .await?;
        println!(
            "after {minute} more min:\n{}",
            modl(server, &lines).await?.trim()
        );
        println!("{}", modl(server, "local out = {} for _, g in ipairs(mod('goals').list(storage.who)) do if g.hung then local b = mod('block_build').get(g.hung.block) \
            if b and b.todo then local rec = storage.engineers[storage.who] local made = mod('block_watch').look(b, rec) out[#out + 1] = 'made ' .. made .. ' at ' .. game.tick .. ', short: ' .. tostring(g.hung.short) end end end \
            for _, l in ipairs(storage.chat_log[storage.who] or {}) do out[#out + 1] = 'chat: ' .. serpent.line(l.text) end rcon.print(table.concat(out, '\\n'))").await?.trim());
    }
    println!(
        "the bus at the end:\n{}",
        modl(server, &lines).await?.trim()
    );
    if let Some(file) = crate::case::selector("ASK_AFTER") {
        let code = std::fs::read_to_string(&file).map_err(|e| format!("{file:?}: {e}"))?;
        modl(server, &slow_ticks::one_line(&code)).await?;
        println!("{}", server.script_output("ask_after.txt").trim());
    }
    let mut slow: Vec<(f64, String)> = server
        .script_output("ask_ticks.txt")
        .lines()
        .filter_map(|l| l.split_once(" Duration: "))
        .filter_map(|(t, d)| Some((d.trim().trim_end_matches("ms").parse().ok()?, t.to_string())))
        .collect();
    slow.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!(
        "slowest ticks (ms, game tick; the run began at {began}): {:?}",
        &slow[..slow.len().min(4)]
    );
    let mut jobs: Vec<_> = jobs.into_iter().collect();
    jobs.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (what, n) in jobs.iter().take(12) {
        println!("  seen at {n:4} looks: {what}");
    }
    let mut ticks: Vec<f64> = server
        .script_output("ask_ticks.txt")
        .lines()
        .filter_map(|l| l.split_once("Duration: "))
        .filter_map(|x| x.1.trim().trim_end_matches("ms").parse().ok())
        .collect();
    ticks.sort_by(f64::total_cmp);
    if let Some(worst) = ticks.last() {
        println!(
            "ticks: {}, worst {worst:.2} ms, {} over 10 ms",
            ticks.len(),
            ticks.iter().filter(|x| **x > 10.0).count()
        );
    }
    Ok(())
}

pub async fn run() -> R<()> {
    let (Some(save), Some(mods)) = (
        std::env::var_os("OWNER_SAVE").map(PathBuf::from),
        std::env::var_os("OWNER_MODS").map(PathBuf::from),
    ) else {
        crate::case::skip("bus-ask", "OWNER_SAVE and OWNER_MODS aren't set");
        return Ok(());
    };
    with_session(T, async |s: &Session| {
        let mut o = StartOptions::port(ports::BUS_PROOF);
        o.save = Some(save.clone());
        o.mods_from = Some(mods.clone());
        o.ready_timeout = Some(Duration::from_secs(600));
        s.server(o, async |server: &Server| ask(server).await).await
    })
    .await
}
