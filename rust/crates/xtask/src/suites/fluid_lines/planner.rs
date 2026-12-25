//! The stepper, ports, pairs, save/load determinism and the whole-tick cases.
use super::*;
use crate::check_match;
use crate::suites::ports;
use crate::timing;

mod buried;
mod reload;
pub(super) use buried::{fulgora_underground, underground};
pub(super) use reload::{Reload, desync, legacy, offsets_desync, reloaded, saveload};

pub(super) async fn planner(cx: &Cx<'_>) -> R<String> {
    // (First without the force being able to make pipe-to-ground: surface pipes only, no pair in the layout.)
    cx.lua(l::PLANNER_1).await?;
    let open = cx.plan(HOLDER, "open pond", 60, "nil").await?;
    cx.lua(l::PLANNER_3).await?;
    check_match!(&cx.id, open.end, "^END done", "a layout by the open pond");
    let info = cx.json(l::PLANNER_4).await?;
    println!("  open pond layout: {info}");
    check_eq!(
        &cx.id,
        info["grounds"],
        json!(0),
        "no pair without the recipe"
    );
    check_eq!(
        &cx.id,
        info["box"],
        json!(1),
        "water goes to box 1 of sulfur's recipe (its first ingredient, the first free input)"
    );
    check!(
        &cx.id,
        num(&info["boxes"]) >= 5.0 && truthy(&info["search"]),
        "a box per part, the search state gone once the block is kept"
    );
    // Dense: a wall on every fifth tile both ways over the land round the pond.
    let walls = |cond: &str| {
        tpl(
            l::WALLS_1,
            &[
                ("x0", &20),
                ("y0", &-30),
                ("x1", &70),
                ("y1", &30),
                ("cond", &cond),
            ],
        )
    };
    cx.lua(&tpl(
        l::PLANNER_5,
        &[("e2", &walls("(x % 5 == 0 and y % 5 == 0)"))],
    ))
    .await?;
    let dense = cx.plan(HOLDER, "dense lattice", 60, "nil").await?;
    check_match!(&cx.id, dense.end, "^END done", "a layout among the lattice");
    // Solid walls over every free tile round the pond: the shore it uses is another lake's, far off.
    cx.lua(&tpl(l::PLANNER_7, &[("e2", &walls("true"))]))
        .await?;
    let solid = cx.plan(HOLDER, "walled solid", 400, "nil").await?;
    check_match!(&cx.id, solid.end, "^END done", "ended: {}", solid.end);
    // Impossible: everything within 400 tiles is reserved by someone else: every ring is read, and it says why.
    cx.lua(l::PLANNER_9).await?;
    let none = cx
        .plan(
            HOLDER,
            "everything reserved",
            600,
            "function() return {{left_top = {x = o.x - 400, y = o.y - 400}, right_bottom = {x = o.x + 400, y = o.y + 400}}} end",
        )
        .await?;
    check_match!(
        &cx.id,
        none.end,
        "^END NO_FLUID_SITE",
        "blocked, said with a code: {}",
        none.end
    );
    Ok(format!(
        "open pond, dense lattice, walled solid and an all-reserved map planned a tick at a time (worst {:.2} ms over {} calls)",
        max(&[open.worst, dense.worst, solid.worst, none.worst]),
        open.calls + dense.calls + solid.calls + none.calls
    ))
}

/// A player upgrades a built line's output inserter and chest (a fast replace: the old one mined, the new one built at its spot):
/// the line takes the new ones for its own, says nothing is wrong and stays running.
pub(super) async fn upgraded(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::WRONGBOX_1).await?;
    cx.plan(HOLDER, "layout", 60, "nil").await?;
    let built = cx.json(l::UPGRADED_1).await?;
    // (No power here: a verdict that only comes once nothing is wrong with the line's parts.)
    check_eq!(
        &cx.id,
        built["code"],
        json!("NO_POWER"),
        "the built line is whole: {built}"
    );
    let after = cx.json(l::UPGRADED_2).await?;
    println!("  upgraded: {after}");
    check!(
        &cx.id,
        after["code"] == built["code"] && after["status"] == "ACTIVE",
        "an upgraded inserter and chest are the line's own: {after}"
    );
    check_eq!(
        &cx.id,
        after["news"],
        json!(false),
        "nothing is said as taken out"
    );
    Ok(
        "an output inserter and chest upgraded on a built line: the line's own, nothing wrong"
            .into(),
    )
}

/// A player's pipe corner to corner with the route joins nothing: the plan goes past it, and the guard before placing and
/// the check of a part a player puts back go by the same test. One side by side still joins, and both refuse it.
pub(super) async fn corner(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::CORNER_1).await?;
    cx.plan(HOLDER, "layout", 60, "nil").await?;
    let got = cx.json(l::CORNER_2).await?;
    println!("  {got}");
    check!(
        &cx.id,
        got["refused"] == 0 && truthy(&got["restored"]),
        "a pipe at a corner of the route stops nothing: {got}"
    );
    check!(
        &cx.id,
        !truthy(&got["beside_safe"]) && !truthy(&got["beside_restored"]),
        "a pipe beside the route still does: {got}"
    );
    Ok("a player's pipe at a corner of the route refuses no pipe of the plan".into())
}

pub(super) async fn wrongbox(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::WRONGBOX_1).await?;
    cx.plan(HOLDER, "layout", 60, "nil").await?;
    // The machine, pump, chest and inserter by script, and pipes from the pump to the port of box 2 (box 1's port tile empty).
    let no_pipes = l::BUILD_LINE_1
        .strip_suffix(
            r#"for _, p in ipairs(F.pipes) do s.create_entity{name = "pipe", position = p, force = f} end "#,
        )
        .ok_or("BUILD_LINE doesn't end with its pipes")?;
    let built = cx.json(&tpl(l::WRONGBOX_3, &[("e2", &no_pipes)])).await?;
    check!(&cx.id, !truthy(&built["error"]), "{}", d(&built["error"]));
    let diag = async || cx.json(l::WRONGBOX_4).await;
    let empty = diag().await?;
    println!("  wrong port, empty: {empty}");
    check_eq!(
        &cx.id,
        empty["code"],
        json!("WRONG_PORT"),
        "a pipe to the wrong box fails: {empty}"
    );
    check_eq!(&cx.id, empty["state"], json!("wrong"), "the port's state");
    cx.wait("the pipes fill with water", 60.0, 400, async || {
        Ok((number(&cx.lua(l::WRONGBOX_5).await?) > 0.0).then_some(()))
    })
    .await?;
    let filled = diag().await?;
    println!("  wrong port, filled: {filled}");
    check_eq!(
        &cx.id,
        filled["code"],
        json!("WRONG_PORT"),
        "still the wrong port once the pipes hold water"
    );
    check_eq!(
        &cx.id,
        filled["water1"],
        json!(0),
        "the machine's box 1 is still empty"
    );
    check!(
        &cx.id,
        num(&filled["seg_pump"]) >= 0.0
            && filled["seg_pump"] != filled["seg1"]
            && filled["seg_pump"] == filled["seg2"],
        "by segment ids: box 1 apart from the pump's, box 2 in it ({filled})"
    );
    // The right pipes: the planned route to box 1's port.
    let fixed = cx.last(l::WRONGBOX_6).await?;
    check!(&cx.id, number(&fixed) > 0.0, "the right route: {fixed}");
    let right = diag().await?;
    println!("  right port: {right}");
    check_eq!(
        &cx.id,
        right["state"],
        json!("ok"),
        "the planned port is fed: {right}"
    );
    check!(
        &cx.id,
        right["code"] != "WRONG_PORT" && right["code"] != "DISCONNECTED",
        "no port code: {}",
        d(&right["code"])
    );
    Ok(
        "a pipe to box 2 of the chemical plant: WRONG_PORT empty and filled; the pipe to box 1: ok"
            .into(),
    )
}

pub(super) async fn reach(cx: &Cx<'_>) -> R<String> {
    let real = cx.json(l::REACH_1).await?;
    println!("  real pairs: {real}");
    check_eq!(
        &cx.id,
        real["reach"],
        json!(10),
        "the vanilla pipe-to-ground reaches 10 tiles"
    );
    check_eq!(
        &cx.id,
        list(&real["pairs"])
            .iter()
            .map(|p| p["paired"].clone())
            .collect::<Vec<_>>(),
        vec![json!(true), json!(false)],
        "paired at its reach, not one tile further"
    );
    let units = cx.json(l::REACH_2).await?;
    println!("  router, rivers: {units}");
    for r in list(&units) {
        let river = num(&r["river"]);
        if river <= 9.0 {
            check!(
                &cx.id,
                truthy(&r["found"])
                    && r["jumps"] == 1
                    && num(&r["span"]) <= 10.0
                    && num(&r["span"]) == river + 1.0,
                "a river of {river} is crossed by one pair {} apart ({r})",
                river + 1.0
            );
        } else {
            check!(
                &cx.id,
                !truthy(&r["found"]),
                "a river of {river} is one tile too far ({r})"
            );
        }
    }
    Ok("pairs connect up to 10 tiles apart and not 11; the router crosses a river of 9 tiles and not of 10".into())
}

pub(super) async fn slices(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::SLICES_1).await?;
    cx.plan(HOLDER, "layout", 60, "nil").await?;
    let r = cx.json(l::SLICES_3).await?;
    println!("  slices: {r}");
    check!(
        &cx.id,
        num(&r["parts"]) > 16.0 && num(&r["cursor_after_slice"]) > 1.0,
        "the sweep spans slices ({} parts, cursor {})",
        d(&r["parts"]),
        d(&r["cursor_after_slice"])
    );
    check!(
        &cx.id,
        !d(&r["after"]).starts_with("ERROR"),
        "no crash when the pump is gone at the sweep's end: {}",
        d(&r["after"])
    );
    check_eq!(&cx.id, r["after"], r["first"], "the last verdict stands");
    let later = list(&r["later"]);
    check!(
        &cx.id,
        !later.contains(&json!("ERROR")) && later.contains(&json!("MISSING_PART")),
        "the next sweep says what is missing: {}",
        r["later"]
    );
    // The sweeps build completion and a rebuild ask for are budgeted too: with the tick's budget gone `built` waits (nil), and
    // with a little each tick it answers once a sweep of its own is through.
    let waits = cx.json(l::SLICES_4).await?;
    println!("  budgeted build check: {waits}");
    check!(
        &cx.id,
        truthy(&waits["starved"]) && truthy(&waits["pending"]),
        "with no budget left a build check waits"
    );
    check!(
        &cx.id,
        num(&waits["ticks"]) > 1.0 && waits["answer"] == "false",
        "a fresh sweep takes some ticks and finds the pump missing ({waits})"
    );
    Ok("a pump mined after its slice: no crash, the last verdict kept, the next sweep says MISSING_PART; build checks wait for a budgeted sweep".into())
}

pub(super) async fn boxes(cx: &Cx<'_>) -> R<String> {
    let unit = cx.json(l::BOXES_2).await?;
    println!("  interleaved boxes: {unit}");
    check_eq!(
        &cx.id,
        unit,
        json!({"a": 4, "b": 2, "x": 3, "y": 1}),
        "ordinals count input and output boxes apart; the rest take what is free"
    );
    let live = cx.json(l::BOXES_3).await?;
    println!("  live machines: {live}");
    check!(
        &cx.id,
        num(&live["checked"]) >= 8.0 && num(&live["explicit"]) > 0.0,
        "real recipes with explicit boxes were checked (live filters) ({}, {} explicit)",
        d(&live["checked"]),
        d(&live["explicit"])
    );
    check!(
        &cx.id,
        entries(&live["bad"]).is_empty(),
        "every fluid of every recipe is where the live order puts it (get_fluid_filter): {}",
        live["bad"]
    );
    cx.lua(l::BOXES_4).await?;
    cx.plan(HOLDER, "layout", 60, "nil").await?;
    let mirrored = cx.json(l::BOXES_6).await?;
    println!("  mirrored machine: {mirrored}");
    check_eq!(&cx.id, mirrored["before"], json!("ok"), "before mirroring");
    check!(
        &cx.id,
        truthy(&mirrored["mirrored"]) && mirrored["after"] != "ok",
        "a mirrored machine has no planned port feeding: {mirrored}"
    );
    Ok(format!(
        "ordinals by kind (interleaved fixture), {} fluids of real refinery and plant recipes land in their bound boxes, a mirrored plant is not \"ok\" ({})",
        d(&live["checked"]),
        d(&mirrored["after"])
    ))
}

pub(super) async fn neighbours(cx: &Cx<'_>) -> R<String> {
    let cats = cx.json(l::NEIGHBOURS_1).await?;
    check_eq!(
        &cx.id,
        cats,
        json!({"yes": true, "no": false, "none": false}),
        "categories pair when they share any"
    );
    let lake = lake(
        "math.floor(o.x) + 40",
        "math.floor(o.y)",
        "\"water\"",
        "\"grass-1\"",
    );
    cx.lua(&tpl(l::NEIGHBOURS_2, &[("e2", &lake)])).await?;
    let keys = cx.json(l::NEIGHBOURS_3).await?;
    println!("  endpoint list keys: {}", cut(&keys.to_string(), 200));
    let key = re(r"^[hv]-?\d+:-?\d+,-?\d+,-?\d+,-?\d+$");
    check!(
        &cx.id,
        !list(&keys["keys"]).is_empty() && list(&keys["keys"]).iter().all(|k| key.is_match(&d(k))),
        "an endpoint list is kept per line and window"
    );
    // Two owners on one pond: the second keeps its fluid tiles apart from the first's reserved ones.
    cx.lua(l::NEIGHBOURS_4).await?;
    let two = cx.json(l::NEIGHBOURS_5).await?;
    println!("  two owners: {two}");
    check!(
        &cx.id,
        truthy(&two["a"]) && truthy(&two["b"]) && two["close"] == 0,
        "the second layout keeps off the first's fluid tiles and from beside them ({two})"
    );
    // What stands on the map when the search publishes: the first line built after the second search's pump frame was made.
    cx.lua(l::NEIGHBOURS_6).await?;
    cx.plan(HOLDER, "first line", 60, "nil").await?;
    let live = cx.json(l::NEIGHBOURS_8).await?;
    println!("  published over live entities: {live}");
    check!(
        &cx.id,
        truthy(&live["planned"]) && live["near"] == 0,
        "a layout made after the first was built stands apart from it: {live}"
    );
    Ok("categories pair by sharing one, endpoint lists per line and window, a second owner's layout apart from the first's reserved tiles and from live entities".into())
}

pub(super) async fn combined(cx: &Cx<'_>) -> R<String> {
    cx.lua(l::COMBINED_2).await?;
    // Two built lines, owners 0 and 8 (paused goals in the books: their areas and claims count, nobody works on them).
    let avoid = "function() return G.areas_on(s.name) end";
    for (n, owner) in [("l1", 0), ("l2", 8)] {
        cx.lua(&tpl(l::COMBINED_3, &[("n", &n)])).await?;
        cx.plan(HOLDER, &format!("line {n}"), 80, avoid).await?;
        cx.lua(&tpl(l::COMBINED_5, &[("owner", &owner)])).await?;
    }
    // An outpost to plan: a patch of iron far enough off, the engineer's kit for it.
    cx.lua(l::COMBINED_6).await?;
    let at: Vec<f64> = cx
        .last(l::COMBINED_7)
        .await?
        .split(' ')
        .map(number)
        .collect();
    check!(&cx.id, at.len() == 2, "where the patch is: {at:?}");
    let mp = cx
        .w
        .game
        .tool(
            "mine_patch",
            json!({"resource": "iron-ore", "drills": 2, "x": wire::num(at[0]), "y": wire::num(at[1])}),
        )
        .await?;
    check!(&cx.id, mp.ok, "mine_patch: {}", shown(&mp));
    let outpost = d(&mp.result["id"]);
    // Everything paused: the engineer does nothing between our calls.
    cx.lua(l::COMBINED_8).await?;
    let mut samples = vec![];
    let mut parts: Vec<(f64, String)> = vec![];
    let mut state = String::new();
    let tick = re(
        r"tick (\d+): .*?Duration: ([\d.]+)ms.*?fluid .*?Duration: ([\d.]+)ms.*?outpost .*?Duration: ([\d.]+)ms.*?diag .*?Duration: ([\d.]+)ms",
    );
    let said = re("all planned|waiting");
    // (About what one of these ticks takes on a quiet host.)
    const STICK: f64 = 2.0;
    for _ in 0..80 {
        if state.contains("all planned") {
            break;
        }
        let out = cx
            .lua(&tpl(
                l::COMBINED_9,
                &[("outpost", &outpost), ("YARD", &timing::yard(STICK))],
            ))
            .await?;
        let stick = timing::yards(&out).0.first().copied().unwrap_or(STICK);
        for m in tick.captures_iter(&out) {
            samples.push((number(&m[2]), stick));
            parts.push((
                number(&m[2]),
                format!(
                    "#{} {} ms (fluid {}, outpost {}, diag {})",
                    &m[1], &m[2], &m[3], &m[4], &m[5]
                ),
            ));
        }
        state = out
            .split('\n')
            .rfind(|line| said.is_match(line))
            .unwrap_or("")
            .to_string();
    }
    cx.lua(l::COMBINED_10).await?;
    parts.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!(
        "  slowest ticks: {}",
        parts
            .iter()
            .take(4)
            .map(|x| x.1.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    );
    let key = format!("{} whole tick", cx.id);
    let ordered = sorted(&timing::paced(&key, STICK, &samples));
    check!(
        &cx.id,
        ordered.len() >= 2,
        "the ticks were timed ({})",
        ordered.len()
    );
    let (worst, second) = (ordered[ordered.len() - 1], ordered[ordered.len() - 2]);
    let p95 = ordered[(ordered.len() as f64 * 0.95).floor() as usize];
    let res = cx
        .json(&tpl(l::COMBINED_11, &[("outpost", &outpost)]))
        .await?;
    println!(
        "  {} ticks; worst {worst:.2} ms, second {second:.2}, p95 {p95:.2}; {res}",
        samples.len()
    );
    check!(
        &cx.id,
        samples.len() >= 100,
        "the ticks were timed ({})",
        samples.len()
    );
    check!(
        &cx.id,
        num(&res["planned"]) >= 2.0 && num(&res["sweeps"]) > 0.0,
        "the lines were planned and the others diagnosed: {res}"
    );
    timing::check(
        &cx.id,
        &key,
        second <= WORST_MS && worst <= 2.0 * WORST_MS,
        format!(
            "the whole tick: worst {worst:.2} and second {second:.2} ms (limits {} and {WORST_MS})",
            2.0 * WORST_MS
        ),
    )?;
    Ok(format!(
        "{} ticks of three planning lines, two diagnosed lines and an outpost together: worst {worst:.2} ms, second {second:.2}, p95 {p95:.2} (outpost {}, {} lines planned)",
        samples.len(),
        d(&res["outpost"]),
        d(&res["planned"])
    ))
}

/// A pole whose wire is shorter than the small pole's, as some mods have.
pub(super) fn short_pole_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"aie-short-pole","version":"0.0.1","title":"short pole fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local pole = table.deepcopy(data.raw["electric-pole"]["small-electric-pole"])
pole.name, pole.minable.result, pole.maximum_wire_distance = "aie-short-pole", "aie-short-pole", 4
local item = table.deepcopy(data.raw.item["small-electric-pole"])
item.name, item.place_result = "aie-short-pole", "aie-short-pole"
data:extend{pole, item}
"#;
    (
        "aie-short-pole".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// The power line of a water line is spaced by the wire of the pole the goal lays, not the small pole's.
pub(super) async fn short_pole(cx: &Cx<'_>) -> R<String> {
    cx.lua(
        r#"@FL@@POND@local q = s.find_non_colliding_position("electric-energy-interface", {math.floor(o.x) + 14, math.floor(o.y) + 24}, 10, 1, true) local eei = s.create_entity{name = "electric-energy-interface", position = q, force = "player"} eei.power_production = 10000000 / 60 eei.electric_buffer_size = 100000000 s.create_entity{name = "small-electric-pole", position = s.find_non_colliding_position("small-electric-pole", {q.x + 2, q.y}, 10, 1, true), force = "player"} rec.entity.insert{name = "aie-short-pole", count = 100} storage.test_goals = {fake(1, "water", "sulfur")} storage.test_goals[1].kit.pole = "aie-short-pole" rcon.print(1)"#,
    )
    .await?;
    cx.plan(HOLDER, "water line", 80, "function() return {} end")
        .await?;
    // Every pole of the line is wired to the network by hops the short pole reaches.
    let read = cx
        .last(
            r#"@FL@local F = storage.test_goals[1].block.fluid local todo = {} for _, p in ipairs(F.line or {}) do todo[#todo + 1] = p end todo[#todo + 1] = F.pole local at, n, grew = {F.line.from}, #todo, true while grew do grew = false for i = #todo, 1, -1 do for _, a in ipairs(at) do if (todo[i].x - a.x) ^ 2 + (todo[i].y - a.y) ^ 2 <= 16.01 then at[#at + 1] = table.remove(todo, i) grew = true break end end end end rcon.print(#todo .. " of " .. n)"#,
        )
        .await?;
    check!(
        &cx.id,
        read.starts_with("0 of ") && read != "0 of 1",
        "poles of the line that its own wire doesn't reach: {read}"
    );
    Ok(format!("poles out of reach: {read}"))
}
