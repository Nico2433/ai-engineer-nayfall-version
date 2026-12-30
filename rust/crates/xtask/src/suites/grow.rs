//! The smelting area growing with demand: on flat grass with big iron, coal and
//! copper fields, the ore lines are planned and built at once (by script, not by the engineer), and everything reaching the end of
//! the bus's plate rows is taken away (loaders into infinity chests that delete it). The furnaces then run flat out, so grow_smelting
//! adds two furnaces to a column and makes its field longer to match; a copper drill whose ore is used up is picked up and replaced
//! further up its line. Those growth jobs are the engineer's own to carry out, by the mod's job engine. Then parts of the lines are
//! destroyed and put back (auto/autopilot_rebuild.lua), but for one a player took out; nothing is planned on ground that waits for a part.
//! Last, the same base as a save from before the works were kept: what of its gaps comes back and what stays out.
use super::util::list;
use crate::case::number;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

pub async fn run() -> R<()> {
    with_server("grow", StartOptions::port(ports::GROW), body).await
}

const MODS: &str = concat!(
    "local ap, bus = mod('autopilot'), mod('bus') ",
    "local rec=storage.engineers[0] local s=rec.entity.surface local st=rec.auto ",
);

// The ore lines' furnaces and drills, by ore.
const COUNT: &str = concat!(
    "local plan=st.ore_plan local c={furnaces={},drills={},working=0} ",
    "for _,e in pairs(rec.built) do if e.valid and plan.parts[math.floor(e.position.x)..\",\"..math.floor(e.position.y)]==e.name then ",
    "if e.name:find(\"furnace\") then local fx=bus.where(plan.frame,e.position) local ore=(fx<plan.frame.hook)==(not plan.layout.flip) and \"iron\" or \"copper\" c.furnaces[ore]=(c.furnaces[ore] or 0)+1 if e.status==defines.entity_status.working then c.working=c.working+1 end ",
    "elseif e.type==\"mining-drill\" then local r=next(e.surface.find_entities_filtered{type=\"resource\",position=e.position,radius=1.4}) local ore=e.mining_target and e.mining_target.name or \"?\" c.drills[ore]=(c.drills[ore] or 0)+1 end end end ",
);

async fn m(server: &Server, code: &str) -> R<String> {
    server.mod_lua(code).await
}

fn count(v: &Value, group: &str, ore: &str) -> f64 {
    v[group][ore].as_f64().unwrap_or(f64::NAN)
}

async fn counts(server: &Server) -> R<Value> {
    let t = m(
        server,
        &format!("{MODS}{COUNT}rcon.print(helpers.table_to_json(c))"),
    )
    .await?;
    serde_json::from_str(&t).map_err(|e| format!("not JSON ({e}): {t}"))
}

/// Calls grow_smelting until it has nothing more to do; returns what its jobs were.
async fn grow(server: &Server) -> R<Vec<String>> {
    // (Looking for a side belt's row takes a turn each, and what is next after a job is the next turn's.)
    work(server, "(function() local y for _ = 1, 40 do local j, why = ap.grow_smelting(rec, ap.survey(rec), false) if j then return j end y = why end return nil, y end)()").await
}

/// Calls `next` until it has nothing more to do, the engineer carrying out each job (walking, reach, items, the steps' order: the
/// mod's own job engine); returns what they were.
async fn work(server: &Server, next: &str) -> R<Vec<String>> {
    let mut done: Vec<String> = vec![];
    for _ in 0..40 {
        let text = m(
            server,
            &format!(
                "{MODS}local job, why = {next} {}",
                concat!(
                    "if not job then rcon.print(helpers.table_to_json({why=why or \"\", growing=st.growing and st.growing.describe or \"\", blocked=st.grow_blocked, samples=st.grow_samples and st.grow_samples.samples or 0})) return end ",
                    "storage.events={} mod('jobs').start(rec, job.kind, job.args, job.info) rec.job.describe=job.describe rec.auto.status=nil storage.grow_auto=job.info and rec.job or nil rcon.print(helpers.table_to_json({describe=job.describe}))",
                )
            ),
        )
        .await?;
        let r: Value =
            serde_json::from_str(&text).map_err(|e| format!("not JSON ({e}): {text}"))?;
        let Some(describe) = r["describe"].as_str() else {
            println!("  nothing more {r}");
            if r["growing"].as_str().is_some_and(|g| !g.is_empty()) {
                return Err(format!(
                    "growing stopped with {} under way: {}",
                    r["growing"], r["why"]
                ));
            }
            break;
        };
        let end = server
            .until(&format!("'{describe}' to end"), 300.0, async || {
                let t = m(server, "local rec = storage.engineers[0] if rec.job == storage.grow_auto and rec.job then return end if storage.grow_auto then rcon.print((rec.auto.status or ''):find('failed', 1, true) and 'job_failed ' .. rec.auto.status or 'job_done') return end for _,ev in ipairs(storage.events) do if ev.kind=='job_done' or ev.kind=='job_failed' then rcon.print(ev.kind..' '..serpent.line(ev.data)) return end end").await?;
                Ok((!t.trim().is_empty()).then_some(t))
            })
            .await?;
        check!(
            "grow/jobs",
            end.starts_with("job_done"),
            "'{describe}' carried out: {end}"
        );
        if !done.iter().any(|d| d == describe) {
            done.push(describe.to_string());
        }
    }
    Ok(done)
}

/// Runs the game for `seconds` at speed 20 (1200 ticks each, however long the PC takes over them: counted in real seconds, a busy PC
/// gave the lines a fifth of the time they need), sampling the furnaces as keep-busy does.
async fn run_for(server: &Server, seconds: u32) -> R<()> {
    let tick = async || -> R<f64> { Ok(number(&server.lua("rcon.print(game.tick)").await?)) };
    let from = tick().await?;
    for n in 1..=seconds {
        server
            .until("the game going on", 120.0, async || {
                Ok((tick().await? >= from + f64::from(n) * 1200.0).then_some(()))
            })
            .await?;
        m(server, &format!("{MODS}ap.smelting_sample(rec) rcon.print(st.grow_samples and st.grow_samples.samples or 0)")).await?;
    }
    Ok(())
}

async fn body(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-250,-250},{250,250}}}) do e.destroy() end ",
            "local t={} for x=-250,250 do for y=-250,250 do t[#t+1]={name=\"grass-1\",position={x,y}} end end s.set_tiles(t) ",
            "for _,f in pairs({{\"iron-ore\",-60},{\"coal\",-14},{\"copper-ore\",32}}) do for x=-110,-71 do for y=f[2],f[2]+39 do ",
            "s.create_entity{name=f[1],position={x+0.5,y+0.5},amount=20000} end end end ",
            "local eei=s.create_entity{name=\"electric-energy-interface\",position={-45,-70},force=\"player\"} eei.power_production=50000000/60 eei.electric_buffer_size=500000000 ",
            // (Growing waits for spare engine power: an idle engine, unconnected, reads as plenty.)
            "s.create_entity{name=\"steam-engine\",position={-40,80},force=\"player\"} ",
            "s.create_entity{name=\"small-electric-pole\",position={-42.5,-70.5},force=\"player\"} ",
            "game.forces.player.research_all_technologies() rcon.print(\"ok\")",
        ))
        .await?;
    // Mining productivity is taken off, so that the field has to grow with its column. The 6 iron furnaces become 8 and use 8 / 3.2 =
    // 2.5 ore/s; the field's 4 electric drills mine 4 * 0.5 = 2.0, so it wants 5 (6 in pairs). With everything researched the drills
    // mine a part more, `4 * 0.5 * (1 + bonus)`, and 4 are enough from a bonus of 0.25 up: the field is then rightly left as it is.
    println!(
        "mining productivity researched, taken off: {}",
        server
            .lua("local f=game.forces.player rcon.print(f.mining_drill_productivity_bonus) f.mining_drill_productivity_bonus=0")
            .await?
            .trim()
    );
    game.test_spawn(Some((-60.0, 90.0)), None, None).await?;

    // Plan the ore lines a step at a time.
    let started = m(
        server,
        &format!(
            "{MODS}{}",
            concat!(
                "rec.auto=rec.auto or {fails={},skip={},skipped={}} st=rec.auto st.home={x=-60,y=15} rec.pollution=nil ",
                "st.lines_work=ap.lines_plan(rec, ap.survey(rec)) rcon.print(st.lines_work.done and (\"done early: \"..tostring(st.lines_work.why)) or \"ok\")",
            )
        ),
    )
    .await?;
    check_eq!("grow/plan", started.trim(), "ok", "{started}");
    for _ in 0..2000 {
        let r = m(server, &format!("{MODS}local w=st.lines_work for i=1,10 do if w.done then break end ap.lines_step(rec) end rcon.print(w.done and \"done\" or w.stage)")).await?;
        if r.trim() == "done" {
            break;
        }
    }
    // Built at once, and the plates taken off the end of the bus as fast as they come.
    let text = m(
        server,
        &format!(
            "{MODS}{}",
            concat!(
                "local w=st.lines_work st.lines_work=nil if not w.plan then rcon.print(helpers.table_to_json({why=w.why})) return end ",
                "local plan=w.plan st.ore_plan=plan rec.built=rec.built or {} local failed={} ",
                "for _,pl in ipairs(plan.places) do local name=prototypes.item[pl[1]].place_result.name local at=pl[2] ",
                "local e=s.create_entity{name=name,position=at.position,direction=at.direction and at.direction*4 or nil,type=at.belt_type,force=\"player\",raise_built=false} if e and at.recipe then e.set_recipe(at.recipe) end ",
                "if e then rec.built[e.unit_number]=e else failed[#failed+1]=name..\"@\"..serpent.line(at.position) end end ",
                "plan.done=true local g=plan.frame ",
                "for _,row in ipairs({5,7}) do local p=bus.tile(g,g.X+1,row) local l=s.create_entity{name=\"loader-1x1\",position=p,direction=bus.dir(g,1)*4,type=\"input\",force=\"player\"} ",
                "local q=bus.tile(g,g.X+2,row) local c=s.create_entity{name=\"infinity-chest\",position=q,force=\"player\"} c.remove_unfiltered_items=true end ",
                "for _,item in ipairs({\"stone-furnace\",\"inserter\",\"long-handed-inserter\",\"transport-belt\",\"small-electric-pole\",\"electric-mining-drill\",\"wooden-chest\",\"splitter\",\"underground-belt\"}) do rec.entity.insert{name=item,count=200} end ",
                "game.speed=20 rcon.print(helpers.table_to_json({failed=failed, layout=plan.layout, fields=plan.fields}))",
            )
        ),
    )
    .await?;
    let built: Value =
        serde_json::from_str(&text).map_err(|e| format!("not JSON ({e}): {text}"))?;
    check!(
        "grow/build",
        !built["layout"].is_null(),
        "the ore lines were planned, with their layout kept: {}",
        built["why"]
    );
    check_eq!(
        "grow/build",
        list(&built["failed"]),
        Vec::<Value>::new(),
        "every part of the ore lines placed"
    );
    let before = counts(server).await?;
    println!("built: {before}");

    // Once ore and coal reach every furnace, flat out for 5 game minutes: the iron and copper columns get longer, their fields too.
    run_for(server, 12).await?;
    m(
        server,
        &format!("{MODS}st.grow_samples=nil rcon.print('ok')"),
    )
    .await?;
    run_for(server, 40).await?;
    println!(
        "samples: {} game tick {}",
        m(
            server,
            &format!("{MODS}rcon.print(helpers.table_to_json(st.grow_samples or {{}}))")
        )
        .await?,
        server.lua("rcon.print(game.tick)").await?
    );
    let grown = grow(server).await?;
    println!("grew: {}", json!(grown));
    let after = counts(server).await?;
    println!("after: {after}");
    check!(
        "grow/grew",
        count(&after, "furnaces", "iron") > count(&before, "furnaces", "iron"),
        "the iron column got longer"
    );
    check!(
        "grow/grew",
        count(&after, "drills", "iron-ore") > count(&before, "drills", "iron-ore"),
        "the iron field got more drills to match"
    );
    // The new furnaces get ore and coal and work.
    run_for(server, 15).await?;
    let running = counts(server).await?;
    println!("running: {running}");
    let total: f64 = running["furnaces"]
        .as_object()
        .ok_or("[grow/running] expected furnace counts")?
        .values()
        .map(|n| n.as_f64().unwrap_or(f64::NAN))
        .sum();
    let working = running["working"].as_f64().unwrap_or(f64::NAN);
    check!(
        "grow/running",
        working >= total - 2.0,
        "nearly every furnace works ({working} of {total})"
    );

    // (Counted while the drill that is about to run dry still has its ore.)
    let copper_count = |v: &Value| {
        if v["drills"]["copper-ore"].is_null() {
            0.0
        } else {
            count(v, "drills", "copper-ore")
        }
    };
    let copper = copper_count(&counts(server).await?);
    // A copper drill runs out: it's picked up, and the copper line gets one further up.
    let dried = m(
        server,
        &format!(
            "{MODS}{}",
            concat!(
                "local plan=st.ore_plan for _,e in pairs(rec.built) do if e.valid and e.name==\"electric-mining-drill\" and e.mining_target and e.mining_target.name==\"copper-ore\" then ",
                "for _,r in pairs(s.find_entities_filtered{type=\"resource\",area={{e.position.x-2.5,e.position.y-2.5},{e.position.x+2.5,e.position.y+2.5}}}) do r.destroy() end ",
                "rcon.print(e.position.x..\",\"..e.position.y) return end end rcon.print(\"none\")",
            )
        ),
    )
    .await?;
    let dried = dried.trim().to_string();
    check!(
        "grow/dry-drill",
        dried != "none",
        "found a copper drill to run dry"
    );
    run_for(server, 3).await?;
    let replaced = grow(server).await?;
    println!("after the copper ran out: {}", json!(replaced));
    check!(
        "grow/dry-drill",
        replaced.iter().any(|d| d.contains("ran out")),
        "the dry drill was picked up"
    );
    check!(
        "grow/dry-drill",
        replaced
            .iter()
            .any(|d| d.contains("copper-ore line longer")),
        "the copper line got longer to make up for it"
    );
    let last = counts(server).await?;
    println!("last: {last}");
    check!(
        "grow/dry-drill",
        copper_count(&last) >= copper,
        "the copper line has as many drills as before"
    );
    let gone = m(server, &format!("{MODS}rcon.print(s.count_entities_filtered{{name=\"electric-mining-drill\",position={{{dried}}},radius=0.5}})")).await?;
    check_eq!("grow/dry-drill", gone.trim(), "0", "the dry drill is gone");
    side_belt(server).await?;
    rebuilt(server).await?;
    in_the_way(server).await?;
    old_save(server).await?;
    println!("GROW TEST PASSED");
    Ok(())
}

/// The iron under the line and beside its belt is mined out while the field goes on to its side: a side belt with drills runs into the
/// line, and gets longer like it, until the column has the drills it needs. Its ore reaches the line.
async fn side_belt(server: &Server) -> R<()> {
    const C: &str = "grow/side-belt";
    // (The ore within 7 tiles of the line's belt goes, all the way to the smelting area; a wish for more drills from the thin edge is left over.)
    let left = m(server, &format!("{MODS}{}", concat!(
        "for _, b in ipairs(mod('autopilot_ore_growth').line_belts(rec, st.ore_plan, 'iron-ore')) do local p = b.position ",
        "for _, r in ipairs(s.find_entities_filtered{name = 'iron-ore', area = {{p.x - 7, p.y - 7}, {p.x + 7, p.y + 7}}}) do r.destroy() end end ",
        "st.want_drills, st.field_retry_at, st.grow_blocked, st.growing, st.grow_samples = {['iron-ore'] = 9}, {}, {['iron-ore'] = true}, nil, nil ",
        "for _, i in ipairs({'transport-belt', 'small-electric-pole', 'electric-mining-drill'}) do rec.entity.insert{name = i, count = 100} end ",
        "rcon.print(s.count_entities_filtered{name = 'iron-ore'})"))).await?;
    check!(
        C,
        number(&left) > 300.0,
        "the field goes on beside the line: {left}"
    );
    run_for(server, 3).await?;
    let jobs = grow(server).await?;
    println!("beside the mined-out line: {}", json!(jobs));
    let now = counts(server).await?;
    println!("side belt: {now}");
    check!(
        C,
        jobs.iter().any(|j| j.contains("side belt"))
            && jobs.iter().any(|j| j.contains("iron-ore line longer")),
        "a side belt, then made longer: {jobs:?}"
    );
    // 2 furnaces of a side make 0.625 plates a second, a drill 0.5 ore.
    let needed = (count(&now, "furnaces", "iron") / 3.2 / 0.5).ceil();
    let drills = count(&now, "drills", "iron-ore");
    check!(
        C,
        drills >= needed && drills <= needed + 1.0,
        "the {needed} drills its column needs, not the nine more asked for before: {drills}"
    );
    run_for(server, 6).await?;
    let flow = m(server, &format!("{MODS}local n, on = 0, 0 for _, d in pairs(rec.built) do if d.valid and d.name == 'electric-mining-drill' and d.mining_target and d.mining_target.name == 'iron-ore' then n = n + 1 if d.status == defines.entity_status.working or d.status == defines.entity_status.waiting_for_space_in_destination then on = on + 1 end end end rcon.print(n - on .. ' ' .. tostring(st.grow_blocked['iron-ore']))")).await?;
    check_eq!(
        C,
        flow.trim(),
        "0 nil",
        "every drill mines, and the column may grow again"
    );
    let running = counts(server).await?;
    println!("on the side belt: {running}");
    check!(
        C,
        running["working"].as_f64() >= now["furnaces"]["iron"].as_f64(),
        "the furnaces work on its ore: {running}"
    );
    Ok(())
}

const REBUILD: &str = "mod('autopilot_rebuild').rebuild(rec, ap.survey(rec))";

/// What died of the ore lines is put back, poles first; what a player took out isn't, and is said once.
async fn rebuilt(server: &Server) -> R<()> {
    const C: &str = "grow/rebuild";
    // (A first look makes the works' holder: everything stands, but what the copper drill's ore took with it.)
    work(server, REBUILD).await?;
    let known = m(server, &format!("{MODS}local n, on = 0, 0 for _, p in pairs(st.works.parts) do n = n + 1 if p.unit then on = on + 1 end end rcon.print(n .. ' ' .. on)")).await?;
    println!("works: {}", known.trim());
    // One of each kind dies, each by its event, but one belt a player takes; a radar of the engineer's goes where one more pole was.
    let hit = m(
        server,
        &format!(
            "{MODS}{}",
            concat!(
                "local parts = mod('parts') local seen, keys = {}, {} storage.t = {died = {}} ",
                "for key, p in pairs(st.works.parts) do keys[#keys+1] = key end table.sort(keys) ",
                "for _, key in ipairs(keys) do local p = st.works.parts[key] local x = p.unit and rec.built[p.unit] ",
                "if x and p.type == 'transport-belt' and seen[p.type] and not storage.t.taken then storage.t.taken = {name = p.name, x = p.x, y = p.y} parts.taken(p.unit) x.destroy() ",
                "elseif x and not seen[p.type] then seen[p.type] = true storage.t.died[#storage.t.died+1] = {name = p.name, type = p.type, x = p.x, y = p.y, dir = p.dir, belt = p.belt_type} x.die('enemy') end end ",
                "storage.t.lost = #parts.lost(st.works) rcon.print(helpers.table_to_json(storage.t))",
            )
        ),
    )
    .await?;
    println!("hit: {}", hit.trim());
    let v: Value = serde_json::from_str(&hit).map_err(|e| format!("not JSON ({e}): {hit}"))?;
    let died = list(&v["died"]);
    check!(C, died.len() >= 6, "one of each kind died: {hit}");
    for kind in ["underground-belt", "splitter", "electric-pole"] {
        check!(
            C,
            died.iter().any(|d| d["type"] == kind),
            "a {kind} among them: {hit}"
        );
    }
    check_eq!(
        C,
        number(&v["lost"].to_string()) as usize,
        died.len(),
        "all that died is known, the taken belt isn't of it"
    );
    let clash = m(server, &format!("{MODS}local n = 0 for _, d in ipairs(storage.t.died) do if not mod('claims').free(mod('claims').keep_out(rec), mod('geometry').box_around(d, 0.4)) then n = n + 1 end end rcon.print(n)")).await?;
    check_eq!(
        C,
        clash.trim(),
        died.len().to_string(),
        "their ground stays theirs meanwhile"
    );
    let first = m(server, &format!("{MODS}local job = {REBUILD} local out = {{}} for _, x in ipairs(job.args.steps) do out[#out+1] = tostring(x.item) end rcon.print(table.concat(out, ' '))")).await?;
    check!(
        C,
        first.contains("small-electric-pole") && !first.contains("furnace"),
        "power and fuel first: {first}"
    );
    work(server, REBUILD).await?;
    let back = m(server, &format!("{MODS}local bad = {{}} for _, d in ipairs(storage.t.died) do local x = s.find_entities_filtered{{name = d.name, position = d, radius = 0.4}}[1] \
        if not x or (d.type ~= 'electric-pole' and x.type ~= 'furnace' and x.direction ~= d.dir) or (d.belt and x.belt_to_ground_type ~= d.belt) then bad[#bad+1] = d.name end end \
        local t = storage.t.taken rcon.print(table.concat(bad, ' ') .. '|' .. s.count_entities_filtered{{name = t.name, position = t, radius = 0.4}})")).await?;
    check_eq!(
        C,
        back.trim(),
        "|0",
        "each back as it was, the taken belt still out"
    );
    m(server, "game.speed = 1 rcon.print(1)").await?;
    let said = m(server, &format!("{MODS}st.works.parts_news.tick = 0 local a, b = mod('parts').works_news(st.works), mod('parts').works_news(st.works) rcon.print(tostring(a) .. '|' .. tostring(b))")).await?;
    println!("said: {}", said.trim());
    check!(
        C,
        said.contains("1 transport-belt") && said.trim().ends_with("|nil"),
        "said once: {said}"
    );
    m(
        server,
        &format!("{MODS}mod('parts').restore(st.works) game.speed = 20 rcon.print(1)"),
    )
    .await?;
    work(server, REBUILD).await?;
    let there = m(server, &format!("{MODS}local t = storage.t.taken rcon.print(s.count_entities_filtered{{name = t.name, position = t, radius = 0.4}})")).await?;
    check_eq!(C, there.trim(), "1", "back once asked for");

    // A pole's spot taken by something of the engineer's that stays: a pole beside it, not three failures.
    let spot = m(server, &format!("{MODS}for _, p in pairs(st.works.parts) do local x = p.type == 'electric-pole' and p.unit and rec.built[p.unit] \
        if x and s.count_entities_filtered{{area = {{{{p.x - 2.4, p.y - 2.4}}, {{p.x + 2.4, p.y + 2.4}}}}, force = 'player'}} == 1 then x.die('enemy') \
        local lab = s.create_entity{{name = 'radar', position = {{p.x, p.y}}, force = 'player'}} rec.built[lab.unit_number] = lab storage.t.pole = {{x = p.x, y = p.y}} rcon.print('ok') return end end rcon.print('none')")).await?;
    if spot.trim() == "ok" {
        work(server, REBUILD).await?;
        let by = m(server, &format!("{MODS}rcon.print(s.count_entities_filtered{{type = 'electric-pole', position = storage.t.pole, radius = 3}} .. ' ' .. #mod('parts').lost(st.works))")).await?;
        check_eq!(C, by.trim(), "1 0", "a pole beside what took its spot");
    } else {
        println!("  no pole standing free: the taken spot is not tried");
    }

    // Turrets keep off a coal belt that is planned and not built yet.
    let turret = m(server, &format!("{MODS}{}", concat!(
        "local places = {} for x = -20, 20 do for _, y in ipairs({89, 91}) do places[#places+1] = {'transport-belt', {position = {x = x + 0.5, y = y + 0.5}, direction = 1}} end end ",
        "st.coal_line = {places = places, surface = s.name} storage.guard = nil storage.keep_busy = storage.keep_busy or {} storage.keep_busy[rec.id] = true st.attacks = {{position = {x = 0, y = 91}, tick = game.tick}} mod('guard_places').take_in(rec) rec.entity.insert{name = 'gun-turret', count = 4} rec.entity.insert{name = 'firearm-magazine', count = 60} ",
        "local job = mod('autopilot_defend').defend(rec, ap.survey(rec)) local n, on = 0, 0 for _, x in ipairs(job and job.args.steps or {}) do if x.action == 'place' then n = n + 1 ",
        "for _, pl in ipairs(places) do local q = pl[2].position if math.abs(q.x - x.x) < 1.5 and math.abs(q.y - x.y) < 1.5 then on = on + 1 end end end end st.coal_line, storage.guard, storage.keep_busy[rec.id] = nil, nil, nil rcon.print(n .. ' ' .. on)"))).await?;
    check_eq!(
        C,
        turret.trim(),
        "2 0",
        "two turrets, none on the planned belt"
    );

    // Nor on a goal's part that was destroyed right there. (Keep-busy is on only inside each row's own command: left on
    // between them, a decision's tick there gave the engineer a job, and then nobody was free for the turrets.)
    let bitten = m(server, &format!("{MODS}{}", concat!(
        "local goal = {id = 'g999', status = 'COMPLETE', surface = s.name, item = 'x', origin = 'AUTONOMOUS'} storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {list = {}} table.insert(storage.goals[0].list, goal) ",
        "local belt = s.create_entity{name = 'transport-belt', position = {0.5, 100.5}, force = 'player'} mod('parts').bind(0, goal, belt) belt.die('enemy') storage.guard = nil storage.keep_busy[rec.id] = true st.attacks = {{position = {x = 0.5, y = 100.5}, tick = game.tick}} mod('guard_places').take_in(rec) ",
        "local job = mod('autopilot_defend').defend(rec, ap.survey(rec)) local n, on = 0, 0 for _, x in ipairs(job and job.args.steps or {}) do if x.action == 'place' then n = n + 1 ",
        "if math.abs(0.5 - x.x) < 1.5 and math.abs(100.5 - x.y) < 1.5 then on = on + 1 end end end storage.guard, storage.keep_busy[rec.id] = nil, nil goal.status = 'CANCELLED' rcon.print(n .. ' ' .. on .. ' ' .. tostring(goal.lost))"))).await?;
    check_eq!(
        C,
        bitten.trim(),
        "2 0 true",
        "two turrets, none where the goal's belt goes back"
    );

    // The lab's planned pole where an engine stands now: planned again at once.
    let lab = m(server, &format!("{MODS}{}", concat!(
        "local engine = s.find_entities_filtered{name = 'steam-engine'}[1] rec.built[engine.unit_number] = engine local p = engine.position ",
        "local old = {poles = {{x = p.x + 0.5, y = p.y + 0.5}}, lab = {x = p.x + 6.5, y = p.y + 0.5}} st.lab_spot = old rec.entity.insert{name = 'lab', count = 1} ",
        "local sci = mod('autopilot_science') local w = ap.survey(rec) w.engine = engine local a, why = sci.powered_lab(rec, w) local b = sci.powered_lab(rec, w) ",
        "rcon.print(tostring(a) .. ' | ' .. tostring(why and mod('words.init').say(why)) .. ' | ' .. tostring(b and b.describe) .. ' | ' .. tostring(st.lab_spot ~= old))"))).await?;
    println!("lab: {}", lab.trim());
    check!(
        C,
        lab.starts_with("nil | lab: planned again")
            && lab.contains("| building a lab")
            && lab.trim().ends_with("true"),
        "planned anew: {lab}"
    );
    Ok(())
}

/// A turret of the engineer's on a dead part's spot is moved with a spare one made first; one that has turned doesn't make its spot free;
/// a part that keeps failing is left while the others go up.
async fn in_the_way(server: &Server) -> R<()> {
    const C: &str = "grow/in-the-way";
    // The kit is off here: the case takes the engineer's turrets away, and a free engineer's kit then crafts spares, behind which
    // "waiting for crafting" ends `work`. (That is right in a game. The kit stayed away only while the ammo upgrade held the engineer,
    // which it no longer does while something destroyed is to be put back.)
    m(server, &format!("{MODS}rec.defense = rec.defense or {{}} rec.defense.kit_on = false local e = rec.entity while e.crafting_queue_size > 0 do e.cancel_crafting{{index = 1, count = 1000}} end rec.crafts = nil rcon.print(1)")).await?;
    let turned = m(server, &format!("{MODS}local util, out = mod('util'), {{}} for _, dir in ipairs({{0, 4, 8, 12}}) do \
        local t = s.create_entity{{name = 'gun-turret', position = {{0, 100}}, direction = dir, force = 'player'}} \
        out[#out+1] = tostring(util.can_build(s, rec.entity.force, 'gun-turret', {{x = 0, y = 100}}, 0)) .. '/' .. tostring(util.can_build(s, rec.entity.force, 'gun-turret', {{x = 0, y = 100}}, 0, {{[t.unit_number] = true}})) t.destroy() end \
        out[#out+1] = tostring(util.can_build(s, rec.entity.force, 'gun-turret', {{x = 0, y = 100}}, 0)) rcon.print(table.concat(out, ' '))")).await?;
    check_eq!(
        C,
        turned.trim(),
        "false/true false/true false/true false/true true",
        "a turret's spot is taken whichever way it looks, unless the turret goes first"
    );
    let spot = m(server, &format!("{MODS}local e = rec.entity e.remove_item{{name = 'gun-turret', count = 1000}} e.insert{{name = 'iron-plate', count = 100}} e.insert{{name = 'copper-plate', count = 50}} \
        for _, p in pairs(st.works.parts) do local x = p.type == 'electric-pole' and p.unit and rec.built[p.unit] \
        if x and s.count_entities_filtered{{area = {{{{p.x - 2.4, p.y - 2.4}}, {{p.x + 2.4, p.y + 2.4}}}}, force = 'player'}} == 1 then x.die('enemy') \
        for _, g in ipairs(s.find_entities_filtered{{type = 'entity-ghost', position = p, radius = 1}}) do g.destroy() end \
        local t = s.create_entity{{name = 'gun-turret', position = {{p.x + 0.5, p.y + 0.5}}, direction = 4, force = 'player'}} rec.built[t.unit_number] = t storage.t.way = {{x = p.x, y = p.y}} rcon.print('ok') return end end rcon.print('none')")).await?;
    check_eq!(C, spot.trim(), "ok", "a pole standing free");
    work(server, REBUILD).await?;
    let moved = m(server, &format!("{MODS}local p = storage.t.way rcon.print(s.count_entities_filtered{{type = 'electric-pole', position = p, radius = 0.4}} .. ' ' .. s.count_entities_filtered{{name = 'gun-turret', position = p, radius = 12}} .. ' ' .. #mod('parts').lost(st.works))")).await?;
    check_eq!(
        C,
        moved.trim(),
        "1 1 0",
        "the pole is back, the turret beside it"
    );

    // A lab's first build the same way: the turret stands where its pole goes.
    let first = m(server, &format!("{MODS}{}", concat!(
        "local t = s.create_entity{name = 'gun-turret', position = {18, 101}, direction = 4, force = 'player'} rec.built[t.unit_number] = t ",
        "st.lab_spot = {poles = {{x = 17.5, y = 100.5}}, lab = {x = 20.5, y = 100.5}} storage.t.lab = st.lab_spot local e = rec.entity ",
        "e.remove_item{name = 'gun-turret', count = 1000} e.insert{name = 'lab', count = 1} for _, i in ipairs({'iron-plate', 'copper-plate', 'iron-gear-wheel'}) do e.remove_item{name = i, count = 1000} end ",
        "local w = ap.survey(rec) w.engine = s.find_entities_filtered{name = 'steam-engine'}[1] local a, why = mod('autopilot_science').powered_lab(rec, w) ",
        "e.insert{name = 'iron-plate', count = 100} e.insert{name = 'copper-plate', count = 50} rcon.print(tostring(a and a.describe) .. ' | ' .. tostring(why and mod('words.init').say(why)))"))).await?;
    check!(
        C,
        first.contains("lab on steam power: ") && !first.contains("power: building"), // (from "its chests and buildings" is getting them)
        "with no plates for a spare turret those come first: {first}"
    );
    work(server, "(function() local spot = storage.t.lab if s.count_entities_filtered{name = 'lab', position = spot.lab, radius = 0.4} > 0 then return end \
        local w = ap.survey(rec) w.engine = s.find_entities_filtered{name = 'steam-engine'}[1] return mod('autopilot_science').powered_lab(rec, w) end)()").await?;
    let lab = m(server, &format!("{MODS}local p = storage.t.lab.poles[1] rcon.print(s.count_entities_filtered{{type = 'electric-pole', position = p, radius = 0.4}} .. ' ' .. s.count_entities_filtered{{name = 'gun-turret', position = p, radius = 12}} .. ' ' .. tostring(st.lab_spot == storage.t.lab)) st.lab_spot = nil")).await?;
    check_eq!(
        C,
        lab.trim(),
        "1 1 true",
        "the pole where it was planned, the turret beside it"
    );

    // Two belts die; one's trip fails three times.
    let fails = m(server, &format!("{MODS}{}", concat!(
        "local A, C, R = mod('autopilot'), mod('autopilot_core'), mod('autopilot_rebuild') local keys = {} ",
        "for key, p in pairs(st.works.parts) do if p.type == 'transport-belt' and p.unit and rec.built[p.unit] then keys[#keys+1] = key end end table.sort(keys) ",
        "local function kill(i) local p = st.works.parts[keys[i]] rec.built[p.unit].die('enemy') return p end local bad, good = kill(1), kill(40) st.tries, st.aside = nil, nil ",
        "local step = {action = 'place', item = 'transport-belt', x = bad.x, y = bad.y} local out = {} ",
        "for i = 1, 3 do A.finished(rec, {auto = {works = true, essential = true}, describe = 'putting back what was destroyed', index = 1, steps = {step}}, false, 'Step 1 of 1 failed: no way there') ",
        "local job = C.open(rec, R.rebuild(rec, ap.survey(rec))) out[#out+1] = #(job and job.args.steps or {}) .. (job and job.args.steps[1].x == good.x and job.args.steps[1].y == good.y and 'good' or 'bad') end ",
        "st.pause_until = nil storage.t.bad = 'part:' .. keys[1] rcon.print(table.concat(out, ' '))"))).await?;
    check_eq!(
        C,
        fails.trim(),
        "2good 2good 1good",
        "what failed goes last, then is left, and the other is put back all the same"
    );
    work(server, REBUILD).await?;
    m(
        server,
        &format!("{MODS}st.fails[storage.t.bad] = nil rcon.print(1)"),
    )
    .await?;
    work(server, REBUILD).await?;
    let lost = m(
        server,
        &format!("{MODS}rcon.print(#mod('parts').lost(st.works))"),
    )
    .await?;
    check_eq!(C, lost.trim(), "0", "both back once it is taken up again");
    Ok(())
}

/// A save from before the works were kept, looked at for the first time: only gaps with remains are put back, or with a building of
/// the engineer's own on them (building there cleared what lay).
async fn old_save(server: &Server) -> R<()> {
    const C: &str = "grow/old-save";
    const OLD: &str = "mod('parts').forget(st.works) st.works, st.plant, st.lab_spot, st.done_told = nil, nil, nil, true ";
    // How many of the parts in storage.t[list] stand.
    let up = async |list: &str| {
        m(server, &format!("{MODS}local n = 0 for _, d in ipairs(storage.t.{list}) do if s.count_entities_filtered{{name = d.name, position = d, radius = 0.4}} > 0 then n = n + 1 end end rcon.print(n)")).await
    };
    let news = async || {
        m(server, &format!("{MODS}local w = st.works if w.parts_news then w.parts_news.tick = 0 end rcon.print(tostring(mod('parts').works_news(w)) .. '|' .. tostring(mod('parts').works_news(w)))")).await
    };
    m(server, &format!("{MODS}{OLD}{}", concat!(
        "storage.t = {took = {}, bitten = {}, never = {}, covered = {}} for _, x in ipairs(s.find_entities_filtered{type = 'corpse'}) do x.destroy() end ",
        "local want = {['stone-furnace'] = 2, inserter = 2, ['small-electric-pole'] = 1, ['electric-mining-drill'] = 1, ['transport-belt'] = 5} local bite = 5 local skip = 20 ",
        "for _, pl in ipairs(st.ore_plan.places) do local x = mod('util').standing(s, 'player', pl[1], pl[2].position) local name = pl[1] ",
        "if x and name == 'transport-belt' and skip > 0 then skip = skip - 1 ",
        "elseif x and (want[name] or 0) > 0 then want[name] = want[name] - 1 table.insert(storage.t.took, {name = name, x = x.position.x, y = x.position.y}) x.destroy() ",
        "elseif x and name == 'transport-belt' and bite > 0 then bite = bite - 1 table.insert(storage.t.bitten, {name = name, x = x.position.x, y = x.position.y}) x.die('enemy') ",
        "elseif x and name == 'transport-belt' and not storage.t.covered[1] and storage.t.bitten[1] and mod('util').distance(x.position, storage.t.bitten[#storage.t.bitten]) > 4 then local p = {x = math.floor(x.position.x), y = math.floor(x.position.y) + 1} ",
        "for _, b in ipairs(s.find_entities_filtered{type = 'transport-belt', area = {{p.x - 0.9, p.y - 0.9}, {p.x + 0.9, p.y + 0.9}}}) do table.insert(storage.t.covered, {name = b.name, x = b.position.x, y = b.position.y}) b.destroy() end ",
        "local t = s.create_entity{name = 'gun-turret', position = p, force = 'player'} rec.built[t.unit_number] = t end end ",
        "local places = {} for x = -20, 19 do places[#places+1] = {'transport-belt', {position = {x = x + 0.5, y = 110.5}, direction = 1}} table.insert(storage.t.never, {name = 'transport-belt', x = x + 0.5, y = 110.5}) end ",
        "st.coal_line = {places = places, surface = s.name} for _, i in ipairs({'transport-belt', 'stone-furnace', 'inserter', 'small-electric-pole', 'electric-mining-drill', 'gun-turret'}) do rec.entity.insert{name = i, count = 50} end rcon.print(1)"))).await?;
    work(server, REBUILD).await?;
    check_eq!(
        C,
        format!(
            "{} {} {}",
            up("bitten").await?.trim(),
            up("took").await?.trim(),
            up("never").await?.trim()
        ),
        "5 0 0",
        "the bitten belts are back; what a player took and the coal belt that never stood aren't"
    );
    let covered = m(server, &format!("{MODS}rcon.print(#storage.t.covered)")).await?;
    check!(C, covered.trim() != "0", "a turret stands over a gap");
    check_eq!(
        C,
        up("covered").await?.trim(),
        covered.trim(),
        "the belt under the engineer's own turret is back"
    );
    let said = news().await?;
    println!("said: {}", said.trim());
    check!(
        C,
        said.contains("1 electric-mining-drill, 2 inserter, 1 small-electric-pole, 2 stone-furnace, 5 transport-belt")
            && said.trim().ends_with("|nil"),
        "what stays out is said once: {said}"
    );
    m(
        server,
        &format!("{MODS}mod('parts').restore(st.works) rcon.print(1)"),
    )
    .await?;
    work(server, REBUILD).await?;
    check_eq!(
        C,
        format!("{} {}", up("took").await?.trim(), up("never").await?.trim()),
        "11 0",
        "turned off and on, the single gaps come back"
    );
    // One line taken down but for its last two parts, then everything.
    let take = async |what: &str, from: &str| -> R<()> {
        m(server, &format!("{MODS}{OLD}local places, last, from = st.ore_plan.places, nil, 1 for i, pl in ipairs(places) do if pl[1] == 'electric-mining-drill' and last ~= pl[1] then from = i end last = pl[1] end \
            for i = {from} do local x = mod('util').standing(s, 'player', places[i][1], places[i][2].position) if x then x.destroy() end end rcon.print(1)")).await?;
        let jobs = work(server, REBUILD).await?;
        check_eq!(
            C,
            jobs,
            Vec::<String>::new(),
            "{what} taken down: nothing goes up"
        );
        let word = news().await?;
        check_eq!(C, word.trim(), "nil|nil", "{what}: nothing said");
        m(
            server,
            &format!("{MODS}mod('parts').restore(st.works) rcon.print(1)"),
        )
        .await?;
        let jobs = work(server, REBUILD).await?;
        check_eq!(
            C,
            jobs,
            Vec::<String>::new(),
            "{what}: nor turned off and on"
        );
        Ok(())
    };
    take("a line", "from, #places - 2").await?;
    take("the whole base", "1, #places").await?;
    Ok(())
}
