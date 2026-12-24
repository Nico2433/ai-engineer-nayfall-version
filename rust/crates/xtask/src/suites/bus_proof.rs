//! Keep-busy with and without its own goals hung from a standing bus (production/block_goal.lua), on a copy of a save with a
//! copy of its mods: technologies researched, packs made, minutes idle and at each kind of work, and the slowest tick over
//! PROOF_MINUTES (60) game minutes. PROOF_OFF=1 stubs the two hooks. PROOF_AS_IS=1 leaves keep-busy and the force's production as the
//! save has them. PROOF_WRAP=1 names who made each slow tick (slower itself: compare whole ticks without it). PROOF_LUA=<file> runs in
//! the mod before the game goes on, and what it writes to `proof_lua.txt` is printed. PROOF_MOD=<folder>
//! runs another copy of the mod, PROOF_KEEP=<folder> gets what the game wrote (a trace of PROOF_LUA's, to compare two copies). Skipped without OWNER_SAVE and OWNER_MODS.
use super::slow_ticks;
use super::util::{modj, modl};
use crate::R;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use std::path::PathBuf;
use std::time::Duration;

const T: &str = "bus-proof";

/// In front of the mod's tick: each tick timed to a file, and every second what each engineer is at.
const WATCH: &str = "local h = script.get_event_handler(defines.events.on_tick) storage.proof = {jobs = {}, paused = {}} \
    script.on_event(defines.events.on_tick, function(event) local N = package.loaded.__perf if N then N.at = -1 end \
    local prof = helpers.create_profiler() h(event) prof.stop() if N then N.flush(event.tick, prof) end \
    helpers.write_file('proof_ticks.txt', {'', prof, '\\n'}, true) \
    if event.tick % 60 == 0 then local P = storage.proof for _, id in ipairs(mod('util').engineer_order()) do local rec = storage.engineers[id] local j = rec.job \
    for _, g in ipairs(mod('goals').list(id)) do if g.superseded and g.status == 'PAUSED' then local k = g.id .. ' ' .. g.item P.paused[k] = (P.paused[k] or 0) + 1 end end \
    local what = j and (tostring(j.kind) .. ' | ' .. tostring(j.info and j.info.label or '') .. ' | ' .. tostring(j.describe or ''):gsub('%d+', '#'):gsub('%(.*', ''):sub(1, 50)) or 'idle' \
    P.jobs[what] = (P.jobs[what] or 0) + 1 end end end) rcon.print('{}')";

const COUNT: &str = "local f = game.forces.player local out = {tick = game.tick, techs = 0, packs = {}, used = {}, goals = {}, jobs = storage.proof and storage.proof.jobs, paused = storage.proof and storage.proof.paused} \
    for _, t in pairs(f.technologies) do if t.researched then out.techs = out.techs + 1 end end \
    local labs = {} for _, l in pairs(prototypes.get_entity_filtered{{filter = 'type', type = 'lab'}}) do for _, i in ipairs(l.lab_inputs) do labs[i] = true end end \
    for name in pairs(labs) do local n, u = 0, 0 for _, s in pairs(game.surfaces) do local st = f.get_item_production_statistics(s) n = n + st.get_input_count(name) u = u + st.get_output_count(name) end \
    if n > 0 then out.packs[name] = n end if u > 0 then out.used[name] = u end end \
    for id, rec in pairs(storage.engineers) do local a = rec.auto or {} \
    out.goals[#out.goals + 1] = '- keep-busy of ' .. id .. ' says ' .. tostring(a.status) .. ' (route ' .. tostring(a.route) .. ')' \
    for _, g in ipairs(mod('goals').list(id)) do out.goals[#out.goals + 1] = g.id .. ' ' .. tostring(g.item) .. ' ' .. tostring(g.origin) .. (g.hung and ' hung ' or ' ') .. g.status .. (g.superseded and ' (superseded)' or '') .. ': ' .. tostring(g.reason):sub(1, 200) end end \
    rcon.print(helpers.table_to_json(out))";

/// What the save has set, then what the run needs of it (nothing with PROOF_AS_IS).
fn ready_lua(as_is: bool) -> String {
    let set = if as_is {
        ""
    } else {
        "settings.global['ai-engineer-use-force-production'] = {value = true} for _, id in ipairs(ids) do mod('bridge_chat').set_busy(id, true) end"
    };
    format!(
        "local ids, was = {{}}, {{}} for _, id in ipairs(mod('util').engineer_order()) do local r = storage.engineers[id] local e = r.entity \
        if e and e.valid then ids[#ids + 1] = id was[#was + 1] = r.name .. ' (' .. id .. ') on ' .. e.surface.name .. ', keep-busy ' .. tostring(storage.keep_busy[id]) end end \
        if #ids == 0 then rcon.print('none') return end local on = mod('base_supply').on() {set} \
        rcon.print(#ids .. ' engineer(s): ' .. table.concat(was, '; ') .. '; use-force-production was ' .. tostring(on))"
    )
}

async fn survey(server: &Server, minutes: f64, off: bool) -> R<()> {
    let as_is = std::env::var_os("PROOF_AS_IS").is_some();
    let wrap = std::env::var_os("PROOF_WRAP").is_some();
    server.lua("rcon.print(1)").await?;
    let ready = modl(server, &ready_lua(as_is)).await?;
    println!("{}", ready.trim());
    if ready.trim() == "none" {
        server.game(T).test_spawn(None, None, None).await?;
        modj(server, "for _, id in ipairs(mod('util').engineer_order()) do mod('bridge_chat').set_busy(id, true) end rcon.print('{}')").await?;
    }
    if off {
        modj(server, "local B = mod('block_goal') B.auto = function() return nil end B.offer = function() end rcon.print('{}')").await?;
    }
    if let Some(file) = std::env::var_os("PROOF_LUA") {
        let code = std::fs::read_to_string(&file).map_err(|e| format!("{file:?}: {e}"))?;
        println!(
            "{}",
            modl(server, &slow_ticks::one_line(&code)).await?.trim()
        );
        println!("{}", server.script_output("proof_lua.txt").trim());
    }
    if wrap {
        slow_ticks::wrap(server).await?;
    }
    modj(server, WATCH).await?;
    let before = modj(server, COUNT).await?;
    modj(
        server,
        "game.tick_paused = false game.speed = 30 rcon.print('{}')",
    )
    .await?;
    let until = before["tick"].as_i64().unwrap_or(0) + (minutes * 3600.0) as i64;
    server
        .until_every(
            "the game to run on",
            3000.0,
            Duration::from_secs(5),
            async || {
                let t = modj(
                    server,
                    "rcon.print(helpers.table_to_json({tick = game.tick}))",
                )
                .await?;
                Ok((t["tick"].as_i64().unwrap_or(0) >= until).then_some(()))
            },
        )
        .await?;
    let after = modj(server, COUNT).await?;
    println!("technologies: {} -> {}", before["techs"], after["techs"]);
    for (name, n) in after["packs"].as_object().into_iter().flatten() {
        let made = n.as_f64().unwrap_or(0.0) - before["packs"][name].as_f64().unwrap_or(0.0);
        println!("packs made: {name} {made:.0}");
    }
    for (name, n) in after["used"].as_object().into_iter().flatten() {
        let used = n.as_f64().unwrap_or(0.0) - before["used"][name].as_f64().unwrap_or(0.0);
        println!("packs used (labs): {name} {used:.0}");
    }
    for (name, n) in after["paused"].as_object().into_iter().flatten() {
        println!(
            "hand-fed goal paused: {name} {:.1} min",
            n.as_f64().unwrap_or(0.0) / 60.0
        );
    }
    // (The count a refusal is decided on, timed once.)
    modj(server, "local e = storage.engineers[mod('util').engineer_order()[1]].entity local prof = helpers.create_profiler() \
        local n = e.surface.count_entities_filtered{force = e.force, type = {'transport-belt', 'underground-belt', 'splitter'}, position = e.force.get_spawn_position(e.surface), radius = 96} prof.stop() \
        helpers.write_file('proof_count.txt', {'', n, ' belts counted in ', prof}) rcon.print('{}')").await?;
    println!("{}", server.script_output("proof_count.txt").trim());
    let unexpected: Vec<String> = server
        .log()
        .lines()
        .filter(|l| l.contains("raised an unexpected error"))
        .map(str::to_string)
        .collect();
    println!("unexpected errors in the log: {}", unexpected.len());
    for l in unexpected.iter().take(5) {
        println!("  {l}");
    }
    let mut jobs: Vec<(&String, f64)> = after["jobs"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| (k, v.as_f64().unwrap_or(0.0) / 60.0))
        .collect();
    jobs.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (what, min) in jobs.iter().take(30) {
        println!("minutes {min:6.2}  {what}");
    }
    let log = server.script_output("proof_ticks.txt");
    let mut ticks: Vec<f64> = log
        .lines()
        .filter_map(|l| l.split_once("Duration: "))
        .filter_map(|x| x.1.trim().trim_end_matches("ms").parse().ok())
        .collect();
    ticks.sort_by(f64::total_cmp);
    if let Some(worst) = ticks.last() {
        println!(
            "ticks: {}, worst {worst:.2} ms, 99.9% under {:.2} ms, {} over 10 ms",
            ticks.len(),
            ticks[(ticks.len() - 1) * 999 / 1000],
            ticks.iter().filter(|x| **x > 10.0).count()
        );
    }
    if wrap {
        slow_ticks::print(server).await?;
    }
    if let Some(to) = std::env::var_os("PROOF_KEEP") {
        crate::server::copy_dir(&server.script_output_path(""), &PathBuf::from(to))?;
    }
    for g in after["goals"].as_array().into_iter().flatten() {
        println!("goal {}", g.as_str().unwrap_or(""));
    }
    Ok(())
}

pub async fn run() -> R<()> {
    let (Some(save), Some(mods)) = (
        std::env::var_os("OWNER_SAVE").map(PathBuf::from),
        std::env::var_os("OWNER_MODS").map(PathBuf::from),
    ) else {
        println!("OWNER_SAVE and OWNER_MODS aren't set: skipped.");
        return Ok(());
    };
    let minutes = std::env::var("PROOF_MINUTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60.0);
    let off = std::env::var_os("PROOF_OFF").is_some();
    with_session(T, async |s: &Session| {
        let mut o = StartOptions::port(ports::BUS_PROOF);
        o.save = Some(save.clone());
        o.mods_from = Some(mods.clone());
        o.mod_dir = std::env::var_os("PROOF_MOD").map(PathBuf::from);
        o.ready_timeout = Some(Duration::from_secs(600));
        s.server(o, async |server: &Server| {
            survey(server, minutes, off).await
        })
        .await
    })
    .await
}
