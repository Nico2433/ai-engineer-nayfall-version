use super::*;

pub(super) const PERF_WRAP: &str = include_str!("../perf_wrap.lua");

/// The mod's own cost while the engineer clears a group of nests: every function of its modules in a LuaProfiler (`perf_wrap.lua`),
/// then the top costs per tick. `CASE=perf`; `PERF_SPEED` (5), `PERF_NESTS` (5).
pub(super) async fn perf(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-perf"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(260, true)).await?;
    server
        .lua("local f=game.forces.player for _,n in ipairs({'gun-turret','military','military-2'}) do local t=f.technologies[n] for _,p in pairs(t.prerequisites) do p.researched=true end t.researched=true end rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let nests: i32 = std::env::var("PERF_NESTS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);
    let speed = std::env::var("PERF_SPEED").unwrap_or_else(|_| "5".into());
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             for _,i in ipairs({{{{'gun-turret',16}},{{'piercing-rounds-magazine',500}},{{'submachine-gun',1}},{{'firearm-magazine',100}},{{'coal',20}}}}) do e.insert{{name=i[1],count=i[2]}} end s.create_entity{{name='tank',position={{4,6}},force='player'}} \
             storage.nest={{}} for i=1,{nests} do local y=(i-1)*14-({nests}-1)*7 storage.nest[#storage.nest+1]=s.create_entity{{name='biter-spawner',position={{60+(i%2)*6,y}},force='enemy'}} \
             storage.nest[#storage.nest+1]=s.create_entity{{name='small-worm-turret',position={{52+(i%3)*4,y+5}},force='enemy'}} end \
             for i=1,24 do s.create_entity{{name=(i%3==0) and 'medium-biter' or 'small-biter',position={{56+(i%5)*3,(i%7)*6-18}},force='enemy'}} end rcon.print(#storage.nest)"
        ))
        .await?;
    let code: String = PERF_WRAP
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("--"))
        .collect::<Vec<_>>()
        .join(" ");
    println!("wrapped {} functions", server.mod_lua(&code).await?);
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let _ = feed.game.tool("observe", json!({})).await?;
    let _ = feed.game.tool("defense", json!({})).await?;
    let _ = feed.game.tool("defense", json!({"action": "arm"})).await?;
    let _ = feed.game.world(json!({})).await?;
    let started = tool(&feed, "clear", json!({"x": 60, "y": 0, "radius": 45})).await?;
    println!("clear: {started}");
    server
        .lua(&format!("game.speed={speed} rcon.print(1)"))
        .await?;
    let wall = std::time::Instant::now();
    // (While it fights, what the model would call: observe, defense, world.)
    let mut round = 0u32;
    loop {
        feed.poll().await?;
        if feed.count("job_done") > done || feed.count("job_failed") > failed {
            break;
        }
        if wall.elapsed().as_secs_f64() > 600.0 {
            return Err("the clear job didn't end".into());
        }
        round += 1;
        if round % 3 == 0 {
            let _ = feed.game.tool("observe", json!({})).await?;
            let _ = feed.game.tool("defense", json!({})).await?;
            let _ = feed.game.world(json!({})).await?;
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    let wall = wall.elapsed().as_secs_f64();
    server.lua("game.speed=1 rcon.print(1)").await?;
    println!(
        "clear ended: {}",
        feed.of("job_done")
            .last()
            .map(|e| e["data"].to_string())
            .unwrap_or_default()
    );
    let ticks = number(
        &server
            .mod_lua("rcon.print(package.loaded.__perf.ticks)")
            .await?,
    );
    println!("perf: {ticks} ticks in {wall:.1} s wall");
    // Per function: key|line|calls|total.
    let totals = server
        .mod_lua("local P=package.loaded.__perf for i,r in ipairs(P.keys) do if r.calls>0 then rcon.print({'','K|',i,'|',r.key,'|',r.line or '?','|',r.calls,'|',r.acc}) end end")
        .await?;
    let ms = |t: &str| -> f64 {
        let t = t.trim();
        let n: String = t
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let v = n.parse::<f64>().unwrap_or(0.0);
        if t.ends_with("ms") {
            v
        } else if t.ends_with('s') {
            match t.trim_end_matches('s').chars().last() {
                Some(c) if c.is_ascii_digit() => v * 1000.0,
                Some('n') => v / 1e6,
                _ => v / 1000.0,
            }
        } else {
            v
        }
    };
    let mut rows: Vec<(usize, String, String, f64, f64)> = vec![];
    for l in totals.lines().filter(|l| l.starts_with("K|")) {
        let f: Vec<&str> = l.split('|').collect();
        if f.len() < 6 {
            continue;
        }
        rows.push((
            f[1].parse().unwrap_or(0),
            f[2].to_string(),
            f[3].to_string(),
            number(f[4]),
            ms(f[5].split(':').next_back().unwrap_or(f[5])),
        ));
    }
    if rows.is_empty() {
        println!("raw totals: {}", &totals[..totals.len().min(600)]);
    }
    rows.sort_by(|a, b| b.4.total_cmp(&a.4));
    println!(
        "perf: top inclusive costs (ms per tick avg over {ticks} ticks, calls per tick, peak single call ms)"
    );
    for (i, key, line, calls, total) in rows
        .iter()
        .filter(|r| r.1.starts_with("handle:") || r.1.starts_with("bridge"))
        .chain(rows.iter().take(14).chain(rows.iter().filter(|r| {
            r.1.starts_with("world.") || r.1.starts_with("observe") || r.1.starts_with("tools.")
        })))
        .take(40)
    {
        let mut peak = 0.0f64;
        let mut from = 1;
        loop {
            let out = server
                .mod_lua(&format!("local r=package.loaded.__perf.keys[{i}] local j={from} local hi=math.min(#r.list,{from}+299) while j<=hi do local t={{''}} for k=j,math.min(j+8,hi) do t[#t+1]='|' t[#t+1]=r.list[k] end rcon.print(t) j=j+9 end rcon.print('N'..#r.list)"))
                .await?;
            let mut len = 0;
            for l in out.lines() {
                if let Some(n) = l.strip_prefix('N') {
                    len = number(n) as usize;
                } else {
                    for v in l.split('|').skip(1) {
                        peak = peak.max(ms(v.split(':').next_back().unwrap_or(v)));
                    }
                }
            }
            from += 300;
            if from > len {
                break;
            }
        }
        println!(
            "  {:7.4} ms/tick  {:7.3} calls/tick  total {:9.1} ms  peak {:7.3} ms  {} ({})",
            total / ticks.max(1.0),
            calls / ticks.max(1.0),
            total,
            peak,
            key,
            line
        );
    }
    Ok(())
}

/// The engine's cost of the engineer's charting: the whole server's ticks per second while the engineer is moved (teleported a step a
/// tick, like walking or driving) in a zigzag over ungenerated land, `chart.on` true and false. `CASE=perfchart`; `PC_TICKS` (4000),
/// `PC_SPEEDS` ("0.15,0.6": tiles a tick, walking and a car), `PC_VARIANTS` ("off;64:2:32": the chart module's RADIUS:GEN:MOVE, or off).
pub(super) async fn perfchart(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-perfchart"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let ticks: f64 = std::env::var("PC_TICKS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4000.0);
    let speeds: Vec<f64> = std::env::var("PC_SPEEDS")
        .unwrap_or_else(|_| "0.15,0.6".into())
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    let variants = std::env::var("PC_VARIANTS").unwrap_or_else(|_| "off;64:2:32".into());
    let setup = server
        .mod_lua(
            "local C = mod('chart') \
             C.real_on=C.real_on or C.on C.on=function() return storage.pcon end \
             local e=storage.engineers[0].entity e.destructible=false game.surfaces[1].peaceful_mode=true \
             script.on_nth_tick(1,function() local p=storage.pc if not p or not p.run then return end p.t=p.t+1 local d=p.s*p.t \
             local x,y=p.x0+d*0.8,p.y0+math.abs((d*0.6)%600-300) local e=storage.engineers[0].entity if not e.teleport({x,y}) then p.fail=p.fail+1 end end) rcon.print(1)",
        )
        .await?;
    println!("perfchart setup: {setup}");
    server.lua("game.speed=100 rcon.print(1)").await?;
    let mut n = 0.0;
    for speed in &speeds {
        for v in variants.split(';') {
            // "off", or "radius:gen:move" (the chart module's RADIUS, GEN and MOVE).
            let f: Vec<&str> = v.split(':').collect();
            let on = f[0] != "off";
            if on && f.len() == 3 {
                server
                    .mod_lua(&format!(
                        "local C = mod('chart') C.RADIUS={} C.GEN={} C.MOVE={} rcon.print(1)",
                        f[0], f[1], f[2]
                    ))
                    .await?;
            }
            n += 1.0;
            let x0 = 40000.0 * n;
            server
                .mod_lua(&format!(
                    "storage.pcon={on} storage.pc={{x0={x0},y0={y0},s={speed},t=0,fail=0,run=true}} rcon.print(1)",
                    y0 = -x0
                ))
                .await?;
            let start = number(&server.lua("rcon.print(game.tick)").await?);
            let t0 = std::time::Instant::now();
            let mut now = start;
            while now < start + ticks {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                now = number(&server.lua("rcon.print(game.tick)").await?);
            }
            let wall = t0.elapsed().as_secs_f64();
            let r = server
                .mod_lua("storage.pc.run=false local e=storage.engineers[0].entity rcon.print(storage.pc.fail..' '..math.floor(e.position.x)..' '..math.floor(e.position.y))")
                .await?;
            println!(
                "perfchart: speed {speed} tiles/tick, chart {v:>8}: {:.0} ticks in {wall:.1} s = {:.2} ms/tick ({:.0} ticks/s); failed teleports/end: {r}",
                now - start,
                wall * 1000.0 / (now - start),
                (now - start) / wall
            );
        }
    }
    Ok(())
}

/// The periodic jobs (events_ticks.SLOTS) keep their periods and never share a tick: the old `on_nth_tick` schedule put 30, 90, 120 and 150
/// together every 1800 ticks (4 jobs on one tick); with offsets no tick runs more than one. Counted through the real on_tick handler:
/// each slot's `run` is wrapped, then 3600 ticks run (`CASE=slots`).
pub(super) async fn slots(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    let mut feed = Feed::new(server.game("defense-slots"));
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let setup = server
        .mod_lua_json(
            "local T = mod('events_ticks') storage.slot_log = {per_tick = {}, runs = {}} local periods = {} \
             for i, slot in ipairs(T.SLOTS) do periods[#periods + 1] = slot.period storage.slot_log.runs[i] = 0 local run = slot.run \
             slot.run = function() local l = storage.slot_log l.runs[i] = l.runs[i] + 1 l.per_tick[game.tick] = (l.per_tick[game.tick] or 0) + 1 run() end end \
             storage.slot_log.start = game.tick rcon.print(helpers.table_to_json({periods = periods, start = game.tick}))",
        )
        .await?;
    println!("slots: {setup}");
    let start = number(&server.lua("rcon.print(game.tick)").await?);
    server.lua("game.speed=100 rcon.print(1)").await?;
    let mut now = start;
    while now < start + 3600.0 {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        now = number(&server.lua("rcon.print(game.tick)").await?);
    }
    let r = server
        .mod_lua_json(
            "local l = storage.slot_log local most = 0 for _, n in pairs(l.per_tick) do most = math.max(most, n) end \
             rcon.print(helpers.table_to_json({runs = l.runs, most_in_a_tick = most, ticks = game.tick - l.start, \
             old_most = (function() local m = 0 for t = 1, 3600 do local n = 0 for _, p in ipairs({30, 90, 120, 150}) do if t % p == 0 then n = n + 1 end end m = math.max(m, n) end return m end)()}))",
        )
        .await?;
    println!("slots: {r}");
    let ticks = r["ticks"].as_f64().unwrap_or(0.0);
    check!("defense/slots", ticks >= 3600.0, "{r}");
    check!("defense/slots", r["old_most"] == 4, "old schedule: {r}");
    check!("defense/slots", r["most_in_a_tick"] == 1, "{r}");
    // (Each job keeps its period: runs = ticks / period, give or take the run at the window's edge.)
    for (i, p) in setup["periods"].as_array().unwrap().iter().enumerate() {
        let p = p.as_f64().unwrap_or(1.0);
        let n = r["runs"][i].as_f64().unwrap_or(-1.0);
        check!(
            "defense/slots",
            (n - (ticks / p).floor()).abs() <= 1.0,
            "period {p}: {n} runs in {ticks} ticks: {r}"
        );
    }
    server.lua("game.speed=1 rcon.print(1)").await?;
    Ok(())
}

/// `take` with a count waits at a furnace smelting the ore (jobs_machines.keep_waiting): the take kind's tick timed in a LuaProfiler
/// while it waits, and how many ticks the job lasted. `CASE=keepwait`; `KW_ORE` (30).
pub(super) async fn keepwait(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-keepwait"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let ore = crate::suites::util::env_num("KW_ORE", 30.0) as i32;
    server
        .lua(&format!(
            "local s=game.surfaces[1] for dx=-3,3 do for dy=-3,3 do s.create_entity{{name='iron-ore',position={{12+dx,10+dy}},amount=500}} end end \
             local f=s.create_entity{{name='stone-furnace',position={{10,10}},force='player'}} f.insert{{name='iron-ore',count={ore}}} f.insert{{name='coal',count=20}} \
             local d=s.create_entity{{name='burner-mining-drill',position={{13,8}},direction=defines.direction.west,force='player'}} \
             storage.kwf=f rcon.print(1)"
        ))
        .await?;
    modl(
        server,
        "local K=mod('jobs').kinds.take local f=K.tick local acc=helpers.create_profiler(true) acc.reset() acc.stop() \
         storage.kw_calls=0 K.tick=function(...) local p=helpers.create_profiler() local a,b=f(...) p.stop() acc.add(p) storage.kw_calls=storage.kw_calls+1 return a,b end \
         K.kw_acc=acc rcon.print(1)",
    )
    .await?;
    let done = feed.count("job_done");
    let t0 = num(server, "rcon.print(game.tick)").await?;
    let started = tool(
        &feed,
        "take",
        json!({"item": "iron-plate", "count": ore, "x": 10, "y": 10}),
    )
    .await?;
    println!("take: {started}");
    server.lua("game.speed=20 rcon.print(1)").await?;
    let wall = std::time::Instant::now();
    loop {
        feed.poll().await?;
        if feed.count("job_done") > done {
            break;
        }
        if feed.count("job_failed") > 0 || wall.elapsed().as_secs_f64() > 300.0 {
            return Err(format!(
                "the take job didn't end: {:?}",
                feed.of("job_failed").last()
            ));
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    server.lua("game.speed=1 rcon.print(1)").await?;
    let t1 = num(server, "rcon.print(game.tick)").await?;
    let calls = num_mod(server, "rcon.print(storage.kw_calls)").await?;
    println!(
        "keepwait: job lasted {} ticks, take.tick called {calls} times",
        t1 - t0
    );
    modl(server, "rcon.print(mod('jobs').kinds.take.kw_acc)")
        .await
        .map(|t| println!("keepwait: take.tick total {t}"))?;
    println!(
        "keepwait: done {}",
        feed.of("job_done")
            .last()
            .map(|e| e["data"].to_string())
            .unwrap_or_default()
    );
    Ok(())
}
