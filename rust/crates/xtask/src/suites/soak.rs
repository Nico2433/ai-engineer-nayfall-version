//! Soak test of the memory collector mode: the engineer runs keep-busy's
//! build order (goals, planners, sweeps) on a normal map for SOAK_MINUTES real minutes, sped up, and the Lua heap
//! (collectgarbage("count")) and the entity count are logged every minute. It fails when the heap keeps growing after the first third
//! of the run faster than the world does (a leak shows as heap growth with the entities standing still), or when a minute's log is
//! missing. `SOAK_MINUTES` (30), `SPEED` (30). Long.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::{R, check};
use std::time::{Duration, Instant};

pub async fn run() -> R<()> {
    with_server("soak", StartOptions::default(), body).await
}

struct Sample {
    kb: f64,
    entities: f64,
}

fn mean(xs: &[Sample], f: impl Fn(&Sample) -> f64) -> f64 {
    xs.iter().map(&f).sum::<f64>() / xs.len() as f64
}

async fn body(server: &Server) -> R<()> {
    let speed: f64 = std::env::var("SPEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30.0);
    let soak_minutes: f64 = std::env::var("SOAK_MINUTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30.0);
    let game = server.game("test-app");
    let mut samples: Vec<Sample> = vec![];
    server.lua("rcon.print(\"ok\")").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{force=\"enemy\"}) do e.destroy() end ",
            "game.forces.player.chart(s,{{-200,-200},{200,200}}) rcon.print(\"ready\")",
        ))
        .await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let mut after = game.poll(0).await?["seq"].as_i64().unwrap_or(0);
    server.lua(&format!("game.speed={speed}")).await?;
    game.test_keep_busy(true).await?;
    let t0 = Instant::now();
    let mut next_log = 0.0;
    while t0.elapsed() < Duration::from_secs_f64(soak_minutes * 60.0) {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let poll = game.poll(after).await?;
        after = poll["seq"].as_i64().unwrap_or(after);
        let wall = t0.elapsed().as_secs_f64() / 60.0;
        if wall >= next_log {
            next_log += 1.0;
            // (`__ai-engineer-nayfall__`: the mod's own Lua state, where its collector mode is set and its heap is; a plain /sc is another
            // state with a heap of 447 kb.)
            let raw = server
                .mod_lua("rcon.print(game.tick .. \" \" .. collectgarbage(\"count\") .. \" \" .. game.surfaces[1].count_entities_filtered{force=\"player\"})")
                .await?;
            let n: Vec<f64> = raw.split_whitespace().map(crate::case::number).collect();
            let [tick, kb0, entities] = n[..] else {
                return Err(format!("unexpected sample: {raw}"));
            };
            let kb = kb0.floor();
            samples.push(Sample { kb, entities });
            // (How far it got, and on which route: what a change to keep-busy is compared by.)
            let done = server
                .mod_lua("local n=0 for _,t in pairs(game.forces.player.technologies) do if t.researched then n=n+1 end end local r=storage.engineers[next(storage.engineers)] local a=r.auto or {} rcon.print(n..\" technologies, route \"..tostring(a.route)..\", \"..tostring(a.status or (r.job and r.job.describe) or \"-\"):sub(1,110))")
                .await?;
            println!(
                "  soak {wall:.1} min: game minute {:.1}, heap {kb} kb, {entities} entities of the player's; {}",
                tick / 3600.0,
                done.trim()
            );
        }
    }
    check!(
        "soak/samples",
        samples.len() as f64 >= (soak_minutes * 0.9).floor(),
        "a sample a minute ({})",
        samples.len()
    );
    // (An idle engineer keeps its heap too: it has to have built something.)
    let (first, last) = (samples[0].entities, samples[samples.len() - 1].entities);
    check!(
        "soak/work",
        last - first >= 50.0,
        "keep-busy built: {first} entities of the player's at the start, {last} at the end"
    );
    let third = samples.len() / 3;
    let (mid, end) = (&samples[third..2 * third], &samples[2 * third..]);
    let (kb_mid, kb_end) = (mean(mid, |s| s.kb), mean(end, |s| s.kb));
    let (ent_mid, ent_end) = (mean(mid, |s| s.entities), mean(end, |s| s.entities));
    let max = samples.iter().map(|s| s.kb).fold(0.0, f64::max);
    println!(
        "  heap: middle third {kb_mid:.0} kb, last third {kb_end:.0} kb (max {max}); entities {ent_mid:.0} -> {ent_end:.0}"
    );
    // (The heap may grow with the world: 10 kb an entity is far more than any data kept for one; the rest of the growth is what a leak
    // would be.)
    let allowed = kb_mid * 0.25 + (ent_end - ent_mid).max(0.0) * 10.0;
    check!(
        "soak/leak",
        kb_end - kb_mid <= allowed,
        "the heap grew {:.0} kb from the middle to the last third, {allowed:.0} allowed with {:.0} more entities",
        kb_end - kb_mid,
        ent_end - ent_mid
    );
    println!(
        "passed: {soak_minutes} minutes of keep-busy, heap {} -> {} kb",
        samples[0].kb,
        samples[samples.len() - 1].kb
    );
    Ok(())
}
