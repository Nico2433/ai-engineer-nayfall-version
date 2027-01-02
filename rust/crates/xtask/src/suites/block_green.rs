//! Green science as the owner's modpack has it, made repeatable by a mod of the test's own with those recipes: five packs
//! from gears, circuits and blank tech cards, the circuit from iron and cable (its item's own recipe takes wood). Planned
//! from a bus of iron and copper (S2: three made parts), drawn, built, fed and measured; and the same plan whether it is
//! made in one call or a step a tick with the search held in the save's storage.
use super::block_world::{FIRST_MACHINE, asked, built, drawing, shaped, shaped_at, spec_lua};
use super::util::{modj, modl};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::timing;
use crate::{R, check, check_eq};
use serde_json::json;

const T: &str = "block-green";

/// What the other stepped planners are held to.
const WORST_MS: f64 = 3.0;

const DATA: &str = r#"
local function recipe(name, energy, ins, out, n)
  local list = {}
  for _, i in ipairs(ins) do list[#list + 1] = {type = "item", name = i[1], amount = i[2]} end
  local r = data.raw.recipe[name] or {type = "recipe", name = name}
  r.enabled, r.energy_required, r.category, r.categories = true, energy, nil, nil
  r.ingredients, r.results = list, {{type = "item", name = out, amount = n}}
  if not data.raw.recipe[name] then data:extend{r} end
end
local card = table.deepcopy(data.raw.item["iron-plate"])
card.name = "kr-blank-tech-card"
data:extend{card}
recipe("kr-blank-tech-card", 2, {{"iron-plate", 2}, {"copper-cable", 2}}, "kr-blank-tech-card", 5)
recipe("logistic-science-pack", 20, {{"iron-gear-wheel", 5}, {"electronic-circuit", 5}, {"kr-blank-tech-card", 5}}, "logistic-science-pack", 5)
recipe("electronic-circuit", 0.5, {{"wood", 1}, {"iron-plate", 1}, {"copper-cable", 4}}, "electronic-circuit", 2)
recipe("electronic-circuit-iron", 0.5, {{"iron-plate", 2}, {"copper-cable", 6}}, "electronic-circuit", 1)
data.raw.recipe["electronic-circuit-iron"].main_product = "electronic-circuit"
recipe("iron-gear-wheel", 0.5, {{"iron-plate", 1}}, "iron-gear-wheel", 1)
recipe("copper-cable", 0.5, {{"copper-plate", 1}}, "copper-cable", 2)
"#;

fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-green";
    let info = json!({"name": name, "version": "0.0.1", "title": name, "author": "t", "factorio_version": "2.1", "dependencies": ["base"]});
    (
        name.into(),
        vec![
            ("info.json".into(), info.to_string()),
            ("data-updates.lua".into(), DATA.into()),
        ],
    )
}

/// The inserters a game has before and after the fast one is unlocked.
const PLAIN: &str = "function(n) return n == 'inserter' or n == 'long-handed-inserter' end";
const FAST: &str =
    "function(n) return n == 'inserter' or n == 'long-handed-inserter' or n == 'fast-inserter' end";

/// The search of `spec` (Lua that makes it) stepped once a tick from storage, against the whole plan: same block; and what
/// a step costs at most.
async fn sliced(server: &Server, spec: &str) -> R<()> {
    modj(
        server,
        &format!(
            "{spec} storage.whole = Sh.plan(spec) storage.search = Sh.start(spec) storage.steps, storage.costs = 0, {{}} rcon.print('{{}}')"
        ),
    )
    .await?;
    // (About what one step takes on a quiet host: the yardstick each step is set against, in the same command.)
    const STICK: f64 = 3.0;
    let step = timing::yard(STICK)
        + "local s, of = storage.search, '' while s.wings do local on for _, x in ipairs(s.wings) do if not x.done then on = x end end if not on then break end s, of = on, 'wing ' end \
           local w = s.work local stage = of .. (not w and 'draw' or w.poles and ('poles' .. w.poles.counted) or ('check' .. w.check.stage)) local prof = helpers.create_profiler() local done = mod('block_shape').step(storage.search) prof.stop() storage.steps = storage.steps + 1 rcon.print({'', 'SLICE ', stage, ' ', prof}) rcon.print(helpers.table_to_json({done = done}))";
    let (mut done, mut stages, mut samples) = (false, vec![], vec![]);
    for _ in 0..12000 {
        // (One command a step: the search lives in storage between ticks.)
        let out = modl(server, &step).await?;
        // (The step's time comes back with it: a line of the server's log didn't always make it.)
        let stage = out
            .lines()
            .find_map(|l| l.strip_prefix("SLICE ")?.split_once(" Duration: "))
            .map(|x| x.0.to_string());
        let timed = timing::sections(&out, "SLICE ").concat();
        let (Some(stage), [sample]) = (stage, timed.as_slice()) else {
            return Err(format!("{T}: the step was not timed: {out}"));
        };
        stages.push(stage);
        samples.push(*sample);
        let got: serde_json::Value = serde_json::from_str(out.lines().last().unwrap_or(""))
            .map_err(|e| format!("{e}: {out}"))?;
        if got["done"] == json!(true) {
            done = true;
            break;
        }
    }
    check!(T, done, "the stepped search ends");
    let got = modj(server, "local a, b = storage.whole, storage.search.block local function text(x) local out = {} for _, e in ipairs(x.entities) do out[#out + 1] = e.kind .. ',' .. e.x .. ',' .. e.y .. ',' .. (e.dir or '') .. ',' .. (e.fact and e.fact.name or e.item or '') end return table.concat(out, ';') end rcon.print(helpers.table_to_json({steps = storage.steps, same = text(a) == text(b), rate = b.rate}))").await?;
    let parts = modl(server, "local C = mod('block_check') local b = storage.whole local prof = helpers.create_profiler() for _ = 1, 10 do C.check(b) end prof.stop() prof.divide(10) rcon.print({'', 'check ', prof, '; ', tostring(#b.entities), ' entities'})").await?;
    println!("{}", parts.trim());
    // (Each step's least over the runs: a busy host's share goes, the step's own cost stays.)
    let costs = timing::paced(T, STICK, &samples);
    let slices: Vec<(&str, f64)> = stages
        .iter()
        .zip(&costs)
        .map(|(stage, ms)| (stage.as_str(), *ms))
        .collect();
    let worst = costs.iter().copied().fold(0.0, f64::max);
    // (Each with the stage the search was in and which step it was.)
    let mut by_cost: Vec<(usize, &(&str, f64))> = slices.iter().enumerate().collect();
    by_cost.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    println!(
        "the worst steps: {}",
        by_cost
            .iter()
            .take(5)
            .map(|(n, (stage, ms))| format!("step {} ({stage}) {ms:.1} ms", n + 1))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "stepped: {got}; {} steps timed, worst {worst:.1} ms",
        costs.len()
    );
    check!(T, !costs.is_empty(), "the planner's steps were timed");
    timing::check(
        T,
        T,
        worst <= WORST_MS,
        format!("the worst planner step is {worst:.2} ms (limit {WORST_MS})"),
    )?;
    check_eq!(
        T,
        got["same"],
        json!(true),
        "the same block either way: {got}"
    );
    Ok(())
}

/// Final machines that take three and four items straight off the bus, with no part made here and beside one (pipes made
/// from the bus's iron); and a lane too thin.
async fn many(server: &Server) -> R<()> {
    modj(
        server,
        "game.forces.player.research_all_technologies() rcon.print('{}')",
    )
    .await?;
    modj(server, FIRST_MACHINE).await?;
    let three = ["steel-plate", "iron-gear-wheel", "pipe"];
    let four = [
        "steel-plate",
        "iron-gear-wheel",
        "electronic-circuit",
        "pipe",
    ];
    let beside = ["steel-plate", "iron-gear-wheel", "iron-plate"];
    let beside_four = [
        "steel-plate",
        "iron-gear-wheel",
        "electronic-circuit",
        "iron-plate",
    ];
    for (goal, bus, rate) in [
        ("engine-unit", &three[..], 0.2),
        ("pumpjack", &four[..], 0.4),
        ("engine-unit", &beside[..], 0.2),
        ("pumpjack", &beside_four[..], 0.2),
    ] {
        let (planned, measured, block) = shaped_at(server, goal, bus, FAST, Some(rate)).await?;
        let branches = block["branches"].as_array().map_or(0, Vec::len);
        check_eq!(T, branches, bus.len(), "{goal}: a branch for each item");
        check!(
            T,
            measured >= planned * 0.9,
            "{goal}: built {measured:.3}/s of {planned:.3} planned"
        );
    }
    // (A lane is 7.5 a second and a pumpjack's maker takes one gear a second: seven machines.)
    let thin = modj(
        server,
        &format!(
            "{} {}local block, why = Sh.plan(spec) rcon.print(helpers.table_to_json({{why = (why or unfit) and mod('words.init').say(why or unfit)}}))",
            spec_lua("pumpjack", &four, FAST),
            asked(Some(2.0))
        ),
    )
    .await?;
    println!("a lane too thin: {thin}");
    let why = thin["why"].as_str().unwrap_or("");
    check!(
        T,
        why.starts_with("one lane of ") && why.ends_with("0.70/s at most"),
        "the rate it could give: {thin}"
    );
    Ok(())
}

/// Lua that makes the spec of military science from `bus` with `aside` made in wings, as the block's choice would set it.
fn winged(bus: &[&str], aside: &[&str], then: &str) -> String {
    let aside: Vec<String> = aside.iter().map(|a| format!("{{item = '{a}'}}")).collect();
    format!(
        "{} if spec then spec.plan.aside = {{{}}} {then} end ",
        spec_lua("military-science-pack", bus, FAST),
        aside.join(", ")
    )
}

/// The drawing with wings, their items set by the scene: one wing with a bus item beside it on belt d, and two; drawn the
/// same in one call and a step a tick, checked by `block_check`, and what they make once built. Machines of other sizes are
/// drawn and checked only: the game has none of them.
async fn wings(server: &Server) -> R<()> {
    const MAG: &str = "piercing-rounds-magazine";
    let plates = ["iron-plate", "copper-plate", "steel-plate", "coal"];
    let one = [&plates[..], &["stone-wall"]].concat();
    let two = [&plates[..], &["stone-brick"]].concat();
    let cases: [(&str, &[&str], &[&str]); 2] = [
        ("one wing, the walls beside it on belt d", &one, &[MAG]),
        ("two wings", &two, &[MAG, "grenade"]),
    ];
    let planned = |setup: String| {
        format!(
            "{setup}local block, why = nil, unfit if spec then block, why = Sh.plan(spec) end storage.block = block \
             local got = block and mod('block_check').check(block) \
             rcon.print(helpers.table_to_json({{why = not block and why and mod('words.init').say(why) or nil, errors = got and got.errors and #got.errors or 0, \
               rate = block and block.rate, wings = block and #block.wings, block = block}}))"
        )
    };
    for (label, bus, aside) in cases {
        println!("\n== {label}");
        let setup = winged(bus, aside, "spec.rate = 0.2");
        let got = modj(server, &planned(setup.clone())).await?;
        check!(T, got["why"].is_null(), "{label}: {}", got["why"]);
        print!("{}", drawing(&got["block"]));
        check!(
            T,
            got["errors"] == json!(0) && got["wings"] == json!(aside.len()),
            "{label}: checked, with its wings: {} {}",
            got["errors"],
            got["wings"]
        );
        let rate = got["rate"].as_f64().unwrap_or(0.0);
        let measured = built(server).await?;
        println!("{label}: built {measured:.3}/s of {rate:.3} planned");
        check!(
            T,
            measured >= rate * 0.9,
            "{label}: built {measured:.3}/s of {rate:.3} planned"
        );
        sliced(server, &setup).await?;
    }
    for size in [2, 4] {
        let setup = winged(
            &two,
            &[MAG, "grenade"],
            &format!(
                "spec.rate = 0.1 for _, m in pairs(spec.machines) do m.w, m.h = {size}, {size} end"
            ),
        );
        let got = modj(server, &planned(setup)).await?;
        println!("\n== machines of {size}x{size}: {}", got["why"]);
        check!(
            T,
            got["why"].is_null(),
            "machines of {size}: {}",
            got["why"]
        );
        print!("{}", drawing(&got["block"]));
        check!(
            T,
            got["errors"] == json!(0),
            "machines of {size}: {}",
            got["errors"]
        );
    }
    Ok(())
}

pub async fn run() -> R<()> {
    with_session(T, async |s: &Session| {
        // (Over the step's limit, the whole run again on a fresh server.)
        timing::retrying(async || {
        let mut o = StartOptions::port(ports::BLOCK_GREEN);
        o.fixture_mods = vec![fixture()];
        s.server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            modj(server, "local s = game.surfaces[1] s.peaceful_mode = true s.request_to_generate_chunks({0, 0}, 4) s.force_generate_chunk_requests() \
                 for _, t in ipairs({'automation', 'logistic-science-pack', 'fast-inserter'}) do if game.forces.player.technologies[t] then game.forces.player.technologies[t].researched = true end end rcon.print('{}')").await?;
            let bus = ["iron-plate", "copper-plate"];
            for (label, can) in [("basic and long-handed inserters only", PLAIN), ("with fast inserters", FAST)] {
                println!("\n== {label}");
                let (planned, measured) = shaped(server, "logistic-science-pack", &bus, can).await?;
                check!(T, measured >= planned * 0.95, "{label}: built {measured:.3}/s of {planned:.3} planned");
            }
            let green = format!("{} ", spec_lua("logistic-science-pack", &["iron-plate", "copper-plate"], FAST));
            sliced(server, &green).await?;
            many(server).await?;
            wings(server).await?;
            println!("Block green test passed.");
            Ok(())
        })
        .await
        })
        .await
    })
    .await
}
