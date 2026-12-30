//! Keep-busy left alone for hours on a fresh map with its enemies, as fast as the server goes, with a record of what it did
//! (`long_run.lua`): RUN_HOURS (3), ENGINEERS (1; each its own owner), TEST_SPACE_AGE=1, MAP_SEED, RUN_SAVE=<copy of a run's save to go on from>, RUN_OUT=<folder> gets `rec.txt` (what
//! happened), `slow.txt` (ticks over SLOW ms with what ran), `hist.txt`, the game's log and a save each half hour.
//! RUN_MODS=<copy of a mods folder> for a save that has others. RUN_PAUSED=<file> only pauses RUN_SAVE and saves it there: runs from that one all begin on the same tick, so their records can be compared.
//! At the end every run is asked what none may show (`health.rs`), and the science done is held against a floor for the runs that have one (`floor.rs`). RUN_RECORD=<folder of a run> only judges its
//! record, without a game (with the ENGINEERS, MAP_SEED.. it was played with).
mod floor;
mod health;

use super::slow_ticks::one_line;
use super::util::{modl, space_age};
use crate::R;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SLOW: f64 = 10.0;
const HALF: u64 = 108_000;
/// The tick a fresh map's engineers come at, well past what a loaded host lets by before the server is reached.
const FIRST: u64 = 600;

pub async fn run() -> R<()> {
    if let Some(of) = std::env::var_os("RUN_RECORD") {
        crate::case::ran("record");
        // (A record judged again isn't a run.)
        crate::case::narrow();
        return floor::judge(Path::new(&of));
    }
    let o = StartOptions {
        space_age: space_age(),
        save: crate::case::selector("RUN_SAVE").map(PathBuf::from),
        mods_from: crate::case::selector("RUN_MODS").map(PathBuf::from),
        ..StartOptions::default()
    };
    with_server("long-run", o, body).await
}

fn number(name: &str, or: f64) -> f64 {
    crate::case::selector(name)
        .and_then(|v| v.parse().ok())
        .unwrap_or(or)
}

#[derive(Default)]
struct Half {
    ticks: u64,
    sum: f64,
    over: [u64; 5],
    worst: f64,
}

struct Times {
    names: Vec<String>,
    slow: std::fs::File,
    halves: BTreeMap<u64, Half>,
    tick: u64,
    whole: f64,
    parts: Vec<(usize, usize, u64, f64)>,
}

fn ms(text: &str) -> f64 {
    let t = text.rsplit(' ').next().unwrap_or("");
    t.trim_end_matches("ms").parse().unwrap_or(0.0)
}

impl Times {
    fn name(&self, i: usize) -> &str {
        match i {
            0 => "on_tick",
            9999 => "(event)",
            _ => self.names.get(i - 1).map_or("?", |s| s.as_str()),
        }
    }

    fn close(&mut self) -> R<()> {
        let parts = std::mem::take(&mut self.parts);
        if self.tick == 0 {
            return Ok(());
        }
        let outside: f64 = parts.iter().filter(|p| p.0 == 9999).map(|p| p.3).sum();
        let time = self.whole + outside;
        let h = self.halves.entry(self.tick / HALF).or_default();
        h.ticks += 1;
        h.sum += time;
        h.worst = h.worst.max(time);
        for (i, limit) in [4.0, 10.0, 16.0, 50.0, 200.0].iter().enumerate() {
            h.over[i] += u64::from(time > *limit);
        }
        if time > SLOW {
            let mut own: BTreeMap<usize, f64> = BTreeMap::new();
            for (from, what, _, t) in &parts {
                *own.entry(*what).or_default() += t;
                *own.entry(*from).or_default() -= t;
            }
            let mut said: Vec<_> = parts.iter().filter(|p| p.3 > 2.0).collect();
            said.sort_by(|a, b| b.3.total_cmp(&a.3));
            let said: Vec<String> = said
                .iter()
                .take(14)
                .map(|(from, what, n, t)| {
                    format!(
                        "{}>{} {t:.1} [{:.1}] x{n}",
                        self.name(*from),
                        self.name(*what),
                        own[what]
                    )
                })
                .collect();
            writeln!(self.slow, "{}\t{time:.1}\t{}", self.tick, said.join(", "))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Reads what the game has written of its ticks since the last time, and takes the file away.
    fn read(&mut self, file: &Path) -> R<()> {
        let taken = file.with_extension("taken");
        if std::fs::rename(file, &taken).is_err() {
            return Ok(());
        }
        let f = std::fs::File::open(&taken).map_err(|e| e.to_string())?;
        for line in std::io::BufReader::new(f).lines() {
            let line = line.map_err(|e| e.to_string())?;
            if let Some(head) = line.strip_prefix("T ") {
                self.close()?;
                self.tick = head
                    .split(' ')
                    .next()
                    .and_then(|t| t.parse().ok())
                    .unwrap_or(0);
                self.whole = ms(head);
            } else {
                let mut f = line.split(' ');
                let mut int = || f.next().and_then(|v| v.parse::<usize>().ok());
                if let (Some(from), Some(what), Some(n)) = (int(), int(), int()) {
                    self.parts.push((from, what, n as u64, ms(&line)));
                }
            }
        }
        std::fs::remove_file(&taken).map_err(|e| e.to_string())
    }
}

async fn body(server: &Server) -> R<()> {
    let out = PathBuf::from(std::env::var("RUN_OUT").map_err(|_| "RUN_OUT names the folder")?);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let made = |name: &str| std::fs::File::create(out.join(name)).map_err(|e| e.to_string());
    let hours = number("RUN_HOURS", 3.0);
    let end = (hours * 216_000.0) as u64;
    let game = server.game("long-run");
    server.lua("rcon.print(1)").await?;
    // (Runs that are to be compared must all begin on one tick: they go on from a save made paused.)
    if let Some(to) = crate::case::selector("RUN_PAUSED") {
        server.lua("game.tick_paused = true rcon.print(1)").await?;
        return server
            .keep_save_within(
                Path::new(&to),
                Duration::from_secs(180),
                Duration::from_secs(5),
            )
            .await;
    }
    // (One tick on every host: a first order given whenever the server was reached made two plays of one version two games.)
    if crate::case::selector("RUN_SAVE").is_none() {
        server
            .lua(&format!("game.tick_paused = true if game.tick < {FIRST} then game.ticks_to_run = {FIRST} - game.tick end rcon.print(1)"))
            .await?;
        let since = Instant::now();
        loop {
            let tick = server.lua("rcon.print(game.tick)").await?;
            let tick: u64 = tick.trim().parse().map_err(|_| "the tick isn't a number")?;
            if tick >= FIRST {
                if tick > FIRST {
                    println!(
                        "the server was reached at tick {tick}: this run can't be compared with another"
                    );
                }
                break;
            }
            if since.elapsed() > Duration::from_secs(120) {
                return Err(format!(
                    "the game didn't run on to tick {FIRST}: it stands at {tick}"
                ));
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    let first = server
        .lua("local s = game.surfaces[1] local p = game.forces.player.get_spawn_position(s) game.forces.player.chart(s, {{p.x - 200, p.y - 200}, {p.x + 200, p.y + 200}}) rcon.print(s.name .. ' seed ' .. s.map_gen_settings.seed .. ' peaceful ' .. tostring(s.peaceful_mode) .. ' enemies ' .. s.count_entities_filtered{force = 'enemy'} .. ' expansion ' .. tostring(game.map_settings.enemy_expansion.enabled))")
        .await?;
    println!("map: {}", first.trim());
    // (A save's engineers are there, with autopilot as it was.)
    let engineers = if crate::case::selector("RUN_SAVE").is_some() {
        0
    } else {
        number("ENGINEERS", 1.0) as i64
    };
    for i in 1..=engineers {
        game.call(
            "test_player",
            serde_json::json!({"index": i, "name": format!("Owner{i}")}),
        )
        .await?;
        game.test_engineer(i, i, None, None).await?;
    }
    let log_path = server
        .script_output_path("x")
        .parent()
        .and_then(Path::parent)
        .map(|p| p.join("factorio-current.log"))
        .ok_or("the server's folder")?;
    let names = modl(server, &one_line(include_str!("long_run.lua"))).await?;
    println!("wrapped {} functions", names.lines().count());
    let mut times = Times {
        names: names.lines().map(|l| l.trim().to_string()).collect(),
        slow: made("slow.txt")?,
        halves: BTreeMap::new(),
        tick: 0,
        whole: 0.0,
        parts: vec![],
    };
    // (In the level's own state: what enemies or accidents destroy.)
    server
        .lua("script.on_event(defines.events.on_entity_died, function(ev) local e, c = ev.entity, ev.cause if e.force.name == 'player' then helpers.write_file('rec.txt', game.tick .. '\\tlost\\t0\\t' .. e.name .. ' ' .. math.floor(e.position.x) .. ',' .. math.floor(e.position.y) .. ' by ' .. tostring(c and c.valid and c.name) .. '\\n', true) end end) rcon.print(1)")
        .await?;
    for i in 1..=engineers {
        modl(
            server,
            &format!("mod('net.bridge_chat').set_busy({i}, true) rcon.print(1)"),
        )
        .await?;
    }
    if number("RESPECT_POLLUTION", 1.0) == 0.0 {
        modl(
            server,
            "settings.global['ai-engineer-respect-pollution'] = {value = false} rcon.print(1)",
        )
        .await?;
    }
    server
        .lua("game.speed = 60 game.tick_paused = false rcon.print(1)")
        .await?;
    let start = Instant::now();
    let (mut last, mut moved, mut half) = (0u64, Instant::now(), 0u64);
    let mut rec = made("rec.txt")?;
    let mut read = 0u64;
    let why = loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let tick: u64 = match server.lua("rcon.print(game.tick)").await {
            Ok(t) => t.trim().parse().unwrap_or(last),
            Err(e) => break format!("the server stopped answering after tick {last}: {e}"),
        };
        times.read(&server.script_output_path("ticks.txt"))?;
        // (What it recorded, copied as it comes: nothing is lost if the server ends.)
        if let Ok(mut f) = std::fs::File::open(server.script_output_path("rec.txt")) {
            use std::io::{Read, Seek, SeekFrom};
            let mut new = vec![];
            f.seek(SeekFrom::Start(read)).map_err(|e| e.to_string())?;
            f.read_to_end(&mut new).map_err(|e| e.to_string())?;
            read += new.len() as u64;
            rec.write_all(&new).map_err(|e| e.to_string())?;
        }
        let _ = std::fs::copy(&log_path, out.join("game.log"));
        if tick != last {
            (last, moved) = (tick, Instant::now());
        } else if moved.elapsed() > Duration::from_secs(240) {
            break format!("no tick for four minutes at {tick}");
        }
        if tick / HALF > half {
            half = tick / HALF;
            println!(
                "half hour {half}: tick {tick}, {:.0} s of the clock",
                start.elapsed().as_secs_f64()
            );
            let to = out.join(format!("half-{half}.zip"));
            if let Err(e) = server
                .keep_save_within(&to, Duration::from_secs(180), Duration::from_secs(5))
                .await
            {
                println!("no save at {tick}: {e}");
            }
            let mut hist = made("hist.txt")?;
            for (h, x) in &times.halves {
                writeln!(
                    hist,
                    "half {h}: {} ticks, mean {:.2} ms, worst {:.1}; over 4/10/16/50/200 ms: {:?}",
                    x.ticks,
                    x.sum / x.ticks.max(1) as f64,
                    x.worst,
                    x.over
                )
                .map_err(|e| e.to_string())?;
            }
        }
        if tick >= end {
            break "done".to_string();
        }
    };
    println!(
        "ended: {why}; tick {last}, {:.0} s",
        start.elapsed().as_secs_f64()
    );
    let _ = std::fs::copy(&log_path, out.join("game.log"));
    // (A run the server didn't live through isn't a pass.)
    if why != "done" {
        return Err(why);
    }
    drop(rec);
    floor::judge(&out)
}
