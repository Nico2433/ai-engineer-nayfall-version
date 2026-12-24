//! The smelting area growing with demand: on flat grass with big iron, coal and
//! copper fields, the ore lines are planned and built at once (by script, not by the engineer), and everything reaching the end of
//! the bus's plate rows is taken away (loaders into infinity chests that delete it). The furnaces then run flat out, so grow_smelting
//! adds two furnaces to a column and makes its field longer to match; a copper drill whose ore is used up is picked up and replaced
//! further up its line. Those growth jobs are the engineer's own to carry out, by the mod's job engine.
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

/// Calls grow_smelting until it has nothing more to do, the engineer carrying out each job (walking, reach, items, the steps'
/// order: the mod's own job engine); returns what they were.
async fn grow(server: &Server) -> R<Vec<String>> {
    let mut done: Vec<String> = vec![];
    for _ in 0..40 {
        let text = m(
            server,
            &format!(
                "{MODS}{}",
                concat!(
                    "local job, why = ap.grow_smelting(rec, ap.survey(rec), false) ",
                    "if not job then rcon.print(helpers.table_to_json({why=why or \"\", growing=st.growing and st.growing.describe or \"\", blocked=st.grow_blocked, samples=st.grow_samples and st.grow_samples.samples or 0})) return end ",
                    "storage.events={} mod('jobs').start(rec, job.kind, job.args) rec.job.describe=job.describe rcon.print(helpers.table_to_json({describe=job.describe}))",
                )
            ),
        )
        .await?;
        let r: Value =
            serde_json::from_str(&text).map_err(|e| format!("not JSON ({e}): {text}"))?;
        let Some(describe) = r["describe"].as_str() else {
            println!("  grow_smelting: nothing more {r}");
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
                let t = m(server, "for _,ev in ipairs(storage.events) do if ev.kind=='job_done' or ev.kind=='job_failed' then rcon.print(ev.kind..' '..serpent.line(ev.data)) return end end").await?;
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
    println!("GROW TEST PASSED");
    Ok(())
}
