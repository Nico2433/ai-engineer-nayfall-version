//! Who makes a slow tick: every function of the mod's modules timed (`perf_wrap.lua`), each tick's times written with who called
//! whom, and read back once the run is over (Lua can't compare a profiler's times).
use super::util::modl;
use crate::R;
use crate::server::Server;
use std::collections::{BTreeMap, HashMap};
use std::io::BufRead;

const WRAP: &str = include_str!("perf_wrap.lua");
const FILE: &str = "slow_ticks.txt";
/// Ticks over SLOW ms are named, with the functions over PART ms in them.
const SLOW: f64 = 10.0;
const PART: f64 = 2.0;
const SHOWN: usize = 40;

/// After a tick: its time, then a line for each caller and function: their numbers, the calls, the time (what it called included).
const FLUSH: &str = "local N = package.loaded.__perf N.now = {} N.flush = function(tick, whole) \
    local sums, order = {}, {} for _, c in ipairs(N.now) do local k = c[2] .. ' ' .. c[1] local s = sums[k] \
    if s then s.p.add(c[3]) s.n = s.n + 1 else sums[k] = {n = 1, p = c[3]} order[#order + 1] = k end end N.now, N.at = {}, 0 \
    local text = {'', 'T ', tick, ' ', whole, '\\n'} \
    for _, k in ipairs(order) do if #text > 18 then helpers.write_file('slow_ticks.txt', text, true) text = {''} end \
    text[#text + 1] = {'', k, ' ', sums[k].n, ' ', sums[k].p, '\\n'} end \
    helpers.write_file('slow_ticks.txt', text, true) end rcon.print('{}')";

/// Lua of several lines as the console takes it (comments only on lines of their own).
pub fn one_line(code: &str) -> String {
    code.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("--"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub async fn wrap(server: &Server) -> R<()> {
    let n = server.mod_lua(&one_line(WRAP)).await?;
    println!("wrapped {} functions", n.trim());
    modl(server, FLUSH).await?;
    Ok(())
}

fn ms(text: &str) -> f64 {
    let text = text.rsplit(' ').next().unwrap_or("");
    text.trim_end_matches("ms").parse().unwrap_or(0.0)
}

/// In a tick or over a run: a function's calls, its whole time and what is its own.
#[derive(Clone, Copy, Default)]
struct Part {
    calls: u64,
    whole: f64,
    own: f64,
}

#[derive(Default)]
struct Tick {
    tick: u64,
    time: f64,
    parts: BTreeMap<i64, Part>,
}

impl Tick {
    /// `caller function calls Duration: 1.2ms`: the time is the function's, and no longer its caller's own.
    fn add(&mut self, line: &str) {
        let mut f = line.split(' ');
        let mut int = || f.next().and_then(|v| v.parse::<i64>().ok());
        let (Some(from), Some(what), Some(calls)) = (int(), int(), int()) else {
            return;
        };
        let time = ms(line);
        let p = self.parts.entry(what).or_default();
        p.calls += calls as u64;
        p.whole += time;
        p.own += time;
        self.parts.entry(from).or_default().own -= time;
    }

    /// (`-1` is the tick's handler itself, `0` what ran outside it: events and requests.)
    fn close(&mut self) {
        let time = self.time;
        let p = self.parts.entry(-1).or_default();
        p.whole = time;
        p.own += time;
    }
}

struct Sum {
    all: Part,
    worst: Part,
    slow: u32,
}

pub async fn print(server: &Server) -> R<()> {
    let names = server
        .mod_lua(
            "for i, r in ipairs(package.loaded.__perf.keys) do rcon.print(i .. ' ' .. r.key) end",
        )
        .await?;
    let mut names: HashMap<i64, &str> = names
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter_map(|(i, n)| Some((i.parse().ok()?, n)))
        .collect();
    names.insert(-1, "on_tick");
    names.insert(0, "(events)");
    let name = |i: &i64| names.get(i).copied().unwrap_or("?");
    let file = std::fs::File::open(server.script_output_path(FILE)).map_err(|e| e.to_string())?;
    let (mut slow, mut sums, mut now) = (Vec::new(), BTreeMap::<i64, Sum>::new(), Tick::default());
    let mut end = |mut t: Tick| {
        t.close();
        for (i, p) in &t.parts {
            let s = sums.entry(*i).or_insert(Sum {
                all: Part::default(),
                worst: Part::default(),
                slow: 0,
            });
            s.all.calls += p.calls;
            s.all.whole += p.whole;
            s.all.own += p.own;
            s.worst.whole = s.worst.whole.max(p.whole);
            s.worst.own = s.worst.own.max(p.own);
            s.slow += u32::from(t.time > SLOW && p.own > PART);
        }
        if t.time > SLOW {
            slow.push(t);
        }
    };
    for line in std::io::BufReader::new(file).lines() {
        let line = line.map_err(|e| e.to_string())?;
        if let Some(head) = line.strip_prefix("T ") {
            if now.tick > 0 {
                end(std::mem::take(&mut now));
            }
            now.tick = head
                .split(' ')
                .next()
                .and_then(|t| t.parse().ok())
                .unwrap_or(0);
            now.time = ms(head);
        } else {
            now.add(&line);
        }
    }
    if now.tick > 0 {
        end(now);
    }
    slow.sort_by(|a, b| b.time.total_cmp(&a.time));
    println!(
        "{} ticks over {SLOW} ms; the worst, with who took over {PART} ms (its own time in brackets):",
        slow.len()
    );
    for t in slow.iter().take(SHOWN) {
        let mut parts: Vec<_> = t
            .parts
            .iter()
            .filter(|(i, p)| **i != -1 && p.whole > PART)
            .collect();
        parts.sort_by(|a, b| b.1.whole.total_cmp(&a.1.whole));
        let said: Vec<String> = parts
            .iter()
            .map(|(i, p)| format!("{} {:.1} [{:.1}] x{}", name(i), p.whole, p.own, p.calls))
            .collect();
        println!("tick {} {:7.2} ms: {}", t.tick, t.time, said.join(", "));
    }
    let mut sums: Vec<_> = sums.into_iter().collect();
    for (title, key) in [
        (
            "most time of their own over the run",
            (|s: &Sum| s.all.own) as fn(&Sum) -> f64,
        ),
        ("worst single tick of their own", |s| s.worst.own),
        ("worst single tick with what they call", |s| s.worst.whole),
    ] {
        println!(
            "{title} (own ms, whole ms, calls | worst own, worst whole | slow ticks it took part in):"
        );
        sums.sort_by(|a, b| key(&b.1).total_cmp(&key(&a.1)));
        for (i, s) in sums.iter().take(SHOWN) {
            println!(
                "  {:9.1} {:9.1} {:8} | {:7.2} {:7.2} | {:4}  {}",
                s.all.own,
                s.all.whole,
                s.all.calls,
                s.worst.own,
                s.worst.whole,
                s.slow,
                name(i)
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_callers_own_time_leaves_out_what_it_called() {
        let mut t = Tick {
            tick: 1,
            time: 12.0,
            ..Tick::default()
        };
        for l in [
            "7 9 3 Duration: 6.000000ms",
            "-1 7 1 Duration: 10.000000ms",
            "0 9 1 Duration: 1.000000ms",
        ] {
            t.add(l);
        }
        t.close();
        assert_eq!((t.parts[&9].whole, t.parts[&9].calls), (7.0, 4));
        assert_eq!((t.parts[&7].whole, t.parts[&7].own), (10.0, 4.0));
        assert_eq!((t.parts[&-1].whole, t.parts[&-1].own), (12.0, 2.0));
    }
}
