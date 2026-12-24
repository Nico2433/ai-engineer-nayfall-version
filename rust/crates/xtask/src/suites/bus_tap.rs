//! Reading a standing main bus and taking belts off it (production/bus_read.lua, bus_meter.lua, bus_taps.lua): buses built by
//! script (touching lines, two free tiles, groups of four), facing each of the four ways, fed by loaders from infinity chests
//! and emptied by loaders into steel chests. Each tap is planned, applied, measured in items a second out of the branch and
//! through the main lines, and undone to what stood there. Also: what isn't a bus, the meter, the engineer's own bus, the
//! owner's blueprint, and what a read costs.
use super::util::{modj, modl};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const T: &str = "bus-tap";
const BLUEPRINT: &str =
    ".local/runs/references/owner-designs/2026-12-22-main-bus/bus-and-science.bp";
const ITEMS: [&str; 8] = [
    "iron-plate",
    "copper-plate",
    "steel-plate",
    "iron-gear-wheel",
    "electronic-circuit",
    "stone-brick",
    "plastic-bar",
    "iron-stick",
];

/// Lua helpers, put before the code that uses them. `W(dir, i, j)` is the map center of tile (i, j) of a test bus at the origin.
const LIB: &str = r#"local s = game.surfaces[1] local f = game.forces.player local frame = mod('frame')
local function W(dir, i, j) return frame.at(frame.make(dir), {x = 0, y = 0}, i + 0.5, j + 0.5) end
local function clear() for _, e in pairs(s.find_entities_filtered{area = {{-200, -200}, {200, 200}}}) do if e.type ~= 'character' then e.destroy() end end end
local function make(name, p, dir, extra) local t = {name = name, position = p, direction = dir * 4, force = f} for k, v in pairs(extra or {}) do t[k] = v end return assert(s.create_entity(t), 'not placed: ' .. name .. ' at ' .. serpent.line(p)) end
local function source(dir, i, j, item) local c = make('infinity-chest', W(dir, i - 1, j), 0) c.set_infinity_container_filter(1, {name = item, count = 100, mode = 'at-least', index = 1}) make('loader-1x1', W(dir, i, j), dir, {type = 'output'}) end
local function sink(dir, i, j) make('loader-1x1', W(dir, i, j), dir, {type = 'input'}) make('steel-chest', W(dir, i + 1, j), 0) end
local function run(dir, j, i0, i1) for i = i0, i1 do make('transport-belt', W(dir, i, j), dir) end end
local function bus(dir, rows, i0, i1) clear() for _, r in ipairs(rows) do source(dir, i0, r[1], r[2]) run(dir, r[1], i0 + 1, i1 - 1) sink(dir, i1, r[1]) end end
local function apply(x) if x.op ~= 'place' then local old = x.op == 'remove' and x or x.old local p = old.position or x.position
  local e = s.find_entities_filtered{name = old.name, position = p, radius = 0.1}[1] assert(e, 'nothing to take up: ' .. old.name .. ' ' .. serpent.line(p)) e.destroy() end
  if x.op ~= 'remove' then local m = make(x.name, x.position, x.dir, x.type and {type = x.type}) if x.priority then m.splitter_output_priority = x.priority end end end
"#;

async fn lua(server: &Server, code: &str) -> R<Value> {
    modj(server, &format!("{LIB}{code}")).await
}

async fn tick(server: &Server) -> R<i64> {
    Ok(server
        .lua("rcon.print(game.tick)")
        .await?
        .trim()
        .parse()
        .unwrap_or(0))
}

async fn wait_ticks(server: &Server, n: i64) -> R<()> {
    let until = tick(server).await? + n;
    server
        .until("the game to run on", 120.0, async || {
            Ok((tick(server).await? >= until).then_some(()))
        })
        .await
}

/// What the steel chests hold, by "x,y" of the chest: {item: count}, and the tick.
async fn chests(server: &Server) -> R<Value> {
    lua(server, "local out = {} for _, c in ipairs(s.find_entities_filtered{name = 'steel-chest'}) do local t = {} for _, x in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do t[x.name] = x.count end out[c.position.x .. ',' .. c.position.y] = t end rcon.print(helpers.table_to_json({tick = game.tick, chests = out}))").await
}

/// Items a second into each chest over `ticks`, and what each chest got: {"x,y": {rate, items}}.
async fn rates(server: &Server, ticks: i64) -> R<Value> {
    let before = chests(server).await?;
    wait_ticks(server, ticks).await?;
    let after = chests(server).await?;
    let dt = (after["tick"].as_i64().unwrap_or(0) - before["tick"].as_i64().unwrap_or(0)) as f64;
    let mut out = serde_json::Map::new();
    for (at, held) in after["chests"].as_object().into_iter().flatten() {
        let mut n = 0.0;
        let mut items = vec![];
        for (item, count) in held.as_object().into_iter().flatten() {
            n += count.as_f64().unwrap_or(0.0) - before["chests"][at][item].as_f64().unwrap_or(0.0);
            items.push(item.clone());
        }
        out.insert(
            at.clone(),
            json!({"rate": (n * 60.0 / dt * 10.0).round() / 10.0, "items": items}),
        );
    }
    Ok(Value::Object(out))
}

fn rows(offsets: &[i64]) -> String {
    let list: Vec<String> = offsets
        .iter()
        .enumerate()
        .map(|(k, j)| format!("{{{j}, '{}'}}", ITEMS[k]))
        .collect();
    format!("{{{}}}", list.join(", "))
}

struct Case {
    name: &'static str,
    offsets: &'static [i64],
    side: &'static str,
    /// The lines taken, as indices into `offsets`.
    take: &'static [usize],
}

const CASES: [Case; 7] = [
    Case {
        name: "one line of two touching, clear side",
        offsets: &[0, 1],
        side: "right",
        take: &[1],
    },
    Case {
        name: "one line of two touching, behind the other",
        offsets: &[0, 1],
        side: "right",
        take: &[0],
    },
    Case {
        name: "three touching, the far one to the left side",
        offsets: &[0, 1, 2],
        side: "left",
        take: &[2],
    },
    Case {
        name: "two free tiles, past two lines",
        offsets: &[0, 3, 6],
        side: "right",
        take: &[0],
    },
    Case {
        name: "two free tiles, the middle one left",
        offsets: &[0, 3, 6],
        side: "left",
        take: &[1],
    },
    Case {
        name: "two of a group of four, past a group",
        offsets: &[0, 1, 2, 3, 6, 7, 8, 9],
        side: "right",
        take: &[3, 2],
    },
    Case {
        name: "an inner belt of a group of four, past a group",
        offsets: &[0, 1, 2, 3, 6, 7, 8, 9],
        side: "left",
        take: &[5],
    },
];

/// One case facing `dir`: built, read, planned, applied, measured, undone.
async fn tap(server: &Server, c: &Case, dir: u8) -> R<()> {
    let n = c.offsets.len();
    let what = format!("{} (facing {dir})", c.name);
    // (The read is by the first line, so its offsets are the built rows.)
    let taken: Vec<String> = c.take.iter().map(|&k| c.offsets[k].to_string()).collect();
    lua(
        server,
        &format!(
            "bus({dir}, {}, -20, 24) game.speed = 20 rcon.print(1)",
            rows(c.offsets)
        ),
    )
    .await?;
    wait_ticks(server, 1800).await?;
    let made = lua(
        server,
        &format!(
            "local b = assert(mod('bus_read').read(s, f, W({dir}, 0, 0))) \
             local plan, why = mod('bus_taps').plan(b, {{lines = {{{take}}}, side = '{side}', at = -4}}, mod('bus_read').world(s, f, b)) \
             storage.bus_test = plan \
             local lines = {{}} for _, l in ipairs(b.lines) do lines[#lines + 1] = {{l.y, l.lanes.left, l.lanes.right}} end \
             rcon.print(helpers.table_to_json({{dir = b.dir, lines = lines, groups = #b.groups, why = why, plan = plan and {{steps = #plan.steps, branches = plan.branches, items = plan.items}}}}))",
            take = taken.join(", "),
            side = c.side,
        ),
    )
    .await?;
    check_eq!(T, made["dir"], json!(dir), "{what}: read: {made}");
    let want: Vec<Value> = c
        .offsets
        .iter()
        .enumerate()
        .map(|(k, j)| json!([j, ITEMS[k], ITEMS[k]]))
        .collect();
    check_eq!(T, made["lines"], json!(want), "{what}: lines");
    check!(T, made["why"].is_null(), "{what}: {}", made["why"]);
    let branches = super::util::list(&made["plan"]["branches"]);
    check_eq!(T, branches.len(), c.take.len(), "{what}: {made}");

    let standing = "local out = {} for _, e in ipairs(s.find_entities_filtered{type = {'transport-belt', 'underground-belt', 'splitter'}}) do out[#out + 1] = e.name .. ' ' .. e.position.x .. ',' .. e.position.y .. ' ' .. e.direction end table.sort(out) rcon.print(helpers.table_to_json(out))";
    let before = lua(server, standing).await?;
    // A step that fails leaves a part done: whatever part, its inverses newest first put back what stood.
    let count = made["plan"]["steps"].as_i64().unwrap_or(0);
    for done in [1, count / 2, count - 1] {
        lua(server, &format!("local t = mod('bus_taps') local x = storage.bus_test.steps for i = 1, {done} do apply(x[i]) end for i = {done}, 1, -1 do apply(t.inverse(x[i])) end rcon.print(1)")).await?;
        check_eq!(
            T,
            lua(server, standing).await?,
            before,
            "{what}: undone after {done} steps"
        );
    }
    // Applied in the plan's order, each branch then drained by a sink past its end.
    let mut code = String::from("for _, x in ipairs(storage.bus_test.steps) do apply(x) end ");
    code.push_str(&format!(
        "for _, b in ipairs(storage.bus_test.branches) do local dx, dy = frame.vec(frame.make(b.dir), 1, 0) \
         make('loader-1x1', {{x = b.at.x + dx, y = b.at.y + dy}}, b.dir, {{type = 'input'}}) make('steel-chest', {{x = b.at.x + 2 * dx, y = b.at.y + 2 * dy}}, 0) end \
         game.speed = 20 local out = {{}} for _, b in ipairs(storage.bus_test.branches) do local dx, dy = frame.vec(frame.make(b.dir), 1, 0) out[#out + 1] = (b.at.x + 2 * dx) .. ',' .. (b.at.y + 2 * dy) end \
         local main = {{}} for _, r in ipairs({rows}) do local p = W({dir}, 25, r[1]) main[#main + 1] = p.x .. ',' .. p.y end \
         rcon.print(helpers.table_to_json({{branch = out, main = main}}))",
        rows = rows(c.offsets)
    ));
    let at = lua(server, &code).await?;
    // The tapped bus reads as the same lines, with the plan's splitters and dives standing on them.
    let again = lua(
        server,
        &format!(
            "local b = assert(mod('bus_read').read(s, f, W({dir}, 0, 0))) local lines = {{}} for _, l in ipairs(b.lines) do lines[#lines + 1] = {{l.y, l.lanes.left, l.lanes.right}} end \
             local got = {{splitter = 0, dive = 0}} for _, t in ipairs(b.taps) do got[t.kind] = got[t.kind] + 1 end \
             local made = {{splitter = 0, dive = 0}} for _, x in ipairs(storage.bus_test.steps) do if x.op == 'replace' then if x.type == 'input' then made.dive = made.dive + 1 elseif not x.type then made.splitter = made.splitter + 1 end end end \
             rcon.print(helpers.table_to_json({{dir = b.dir, lines = lines, got = got, made = made}}))"
        ),
    )
    .await?;
    check_eq!(T, again["dir"], json!(dir), "{what}: read again: {again}");
    check_eq!(T, again["lines"], made["lines"], "{what}: the tapped bus");
    check_eq!(
        T,
        again["got"],
        again["made"],
        "{what}: standing taps: {again}"
    );
    wait_ticks(server, 2400).await?;
    let got = rates(server, 900).await?;
    let near = |v: &Value, to: f64| (v.as_f64().unwrap_or(-1.0) - to).abs() <= 0.5;
    for k in 0..n {
        let chest = &got[at["main"][k].as_str().unwrap_or_default()];
        // (The line that goes on has the splitter's priority: drained, it keeps everything.)
        check!(
            T,
            near(&chest["rate"], 15.0) && chest["items"] == json!([ITEMS[k]]),
            "{what}: line {k} gives {chest}, wanted 15 of {}: {got}",
            ITEMS[k]
        );
    }
    for (b, _) in c.take.iter().enumerate() {
        let chest = &got[at["branch"][b].as_str().unwrap_or_default()];
        check!(
            T,
            chest["rate"].as_f64().unwrap_or(0.0) <= 0.1,
            "{what}: branch {b} takes from a line that takes it all: {chest}: {got}"
        );
    }
    // The tapped lines drained slowly: each branch gets what its line can't take, and no more.
    let tapped: Vec<String> = c.take.iter().map(|&k| c.offsets[k].to_string()).collect();
    let tapped = tapped.join(", ");
    let drained = lua(server, &format!(
        "local out = {{}} for _, j in ipairs({{{tapped}}}) do s.find_entities_filtered{{name = 'loader-1x1', position = W({dir}, 24, j)}}[1].destroy() \
         s.find_entities_filtered{{name = 'steel-chest', position = W({dir}, 25, j)}}[1].destroy() make('transport-belt', W({dir}, 24, j), {dir}) \
         make('burner-inserter', W({dir}, 25, j), ({dir} + 2) % 4).get_fuel_inventory().insert{{name = 'coal', count = 50}} make('steel-chest', W({dir}, 26, j), 0) \
         local p = W({dir}, 26, j) out[#out + 1] = p.x .. ',' .. p.y end rcon.print(helpers.table_to_json(out))"
    )).await?;
    wait_ticks(server, 2400).await?;
    let part = rates(server, 900).await?;
    for (b, &k) in c.take.iter().enumerate() {
        let taken = part[drained[b].as_str().unwrap_or_default()]["rate"]
            .as_f64()
            .unwrap_or(-1.0);
        let given = part[at["branch"][b].as_str().unwrap_or_default()]["rate"]
            .as_f64()
            .unwrap_or(-1.0);
        check!(
            T,
            taken > 0.3 && taken < 5.0 && (taken + given - 15.0).abs() <= 0.6,
            "{what}: line {k} keeps {taken}/s of its own, branch {b} gets {given}: {part}"
        );
    }
    let branch_rates: Vec<Value> = at["branch"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| part[b.as_str().unwrap_or_default()]["rate"].clone())
        .collect();
    // With the tapped lines' own ends shut, a branch takes the whole belt.
    lua(server, &format!("for _, j in ipairs({{{tapped}}}) do s.find_entities_filtered{{name = 'burner-inserter', position = W({dir}, 25, j)}}[1].destroy() end rcon.print(1)")).await?;
    wait_ticks(server, 2400).await?;
    let full = rates(server, 900).await?;
    for (b, &k) in c.take.iter().enumerate() {
        let chest = &full[at["branch"][b].as_str().unwrap_or_default()];
        check!(
            T,
            near(&chest["rate"], 15.0) && chest["items"] == json!([ITEMS[k]]),
            "{what}: branch {b} alone gives {chest}, wanted 15: {full}"
        );
    }
    lua(server, &format!("for _, j in ipairs({{{tapped}}}) do s.find_entities_filtered{{name = 'transport-belt', position = W({dir}, 24, j)}}[1].destroy() end rcon.print(1)")).await?;
    // Undone, newest first, what stood before stands again (but the two shut ends and the branch's own sinks).
    lua(server, "local t = mod('bus_taps') for i = #storage.bus_test.steps, 1, -1 do apply(t.inverse(storage.bus_test.steps[i])) end game.speed = 1 rcon.print(1)").await?;
    check_eq!(T, lua(server, standing).await?, before, "{what}: undone");
    println!(
        "{what}: {} steps, {} -> branch {}/s with the line drained, its surplus when not, 15/s with it shut; main lines 15/s",
        made["plan"]["steps"],
        made["plan"]["items"],
        json!(branch_rates)
    );
    Ok(())
}

/// What isn't a bus, a tap that can't be done, and the engineer's own bus and the owner's blueprint read.
async fn reading(server: &Server) -> R<()> {
    let not = lua(
        server,
        "local r = mod('bus_read') local out = {} \
         clear() run(1, 0, -20, 20) out.alone = select(2, r.read(s, f, W(1, 0, 0))) \
         clear() run(1, 0, -20, 20) run(1, 1, -20, 20) for i = -18, 18, 3 do make('inserter', W(1, i, -1), 2) make('inserter', W(1, i, 2), 0) end out.fed = select(2, r.read(s, f, W(1, 0, 0))) \
         clear() run(1, 0, -20, 20) run(1, 1, -20, 20) for l = 1, 1 do local e = s.find_entities_filtered{name = 'transport-belt', position = W(1, 3, 0)}[1] e.get_transport_line(1).insert_at_back{name = 'iron-plate'} e = s.find_entities_filtered{name = 'transport-belt', position = W(1, 9, 0)}[1] e.get_transport_line(1).insert_at_back{name = 'copper-plate'} end out.sushi = select(2, r.read(s, f, W(1, 0, 0))) \
         clear() run(1, 0, -20, 20) run(1, 6, -20, 20) out.apart = select(2, r.read(s, f, W(1, 0, 0))) \
         clear() run(1, 0, -20, 20) run(1, 1, -20, 20) make('small-electric-pole', W(1, -3, 2), 0) local b = assert(r.read(s, f, W(1, 0, 0))) local t = mod('bus_taps') \
         out.blocked = select(2, t.plan(b, {lines = {1}, side = 'right', at = -4}, r.world(s, f, b))) \
         out.close = select(2, t.plan(b, {lines = {1, 0}, side = 'right', at = {-6, -5}}, r.world(s, f, b))) \
         out.group = select(2, t.plan(b, {group = 1, count = 3, side = 'right', at = -4}, r.world(s, f, b))) \
         out.clear = b.clear.right rcon.print(helpers.table_to_json(out))",
    )
    .await?;
    println!("not a bus, and refusals: {not}");
    let said = |k: &str, part: &str| not[k].as_str().is_some_and(|x| x.contains(part));
    check!(T, said("alone", "one belt alone"), "a lone belt: {not}");
    check!(T, said("fed", "inserters"), "a feed with inserters: {not}");
    check!(
        T,
        said("sushi", "more than one item"),
        "a mixed lane: {not}"
    );
    check!(T, said("apart", "side by side"), "belts far apart: {not}");
    check!(
        T,
        said("blocked", "small-electric-pole is in the way"),
        "blocked: {not}"
    );
    check!(
        T,
        said("group", "has 2 belts, not 3"),
        "too many belts: {not}"
    );
    check!(
        T,
        said("close", "plain belt"),
        "two taps too close together: {not}"
    );
    check!(
        T,
        super::util::list(&not["clear"])
            .iter()
            .any(|c| c["depth"] == json!(0)
                && c["x0"].as_i64().unwrap_or(1) <= -3
                && c["x1"].as_i64().unwrap_or(-9) >= -3),
        "the pole leaves no free row beside the bus at x -3: {not}"
    );

    // The engineer's own bus, as bus.lua lays it: three lines touching.
    let own = lua(
        server,
        "clear() local bus = mod('bus') local g = {x0 = -30, y0 = -10, X = 12, top = 3, bottom = 3, width = 9} \
         local function put(list) for _, p in ipairs(list) do local name, spec = p[1], p[2] if name == 'transport-belt' or name == 'splitter' or name == 'underground-belt' then \
           if not s.find_entities_filtered{position = spec.position, type = {'transport-belt', 'underground-belt', 'splitter'}, radius = 0.1}[1] or name == 'splitter' then \
             for _, e in ipairs(s.find_entities_filtered{position = spec.position, type = 'transport-belt', radius = 0.6}) do if name == 'splitter' then e.destroy() end end \
             s.create_entity{name = name, position = spec.position, direction = (spec.direction or 0) * 4, type = spec.type, force = f} end end end end \
         put((bus.base(g))) put(bus.slot(g, 0, {}, 25)) \
         for i = g.X + 14, g.X + 40 do for row = 5, 7 do s.create_entity{name = 'transport-belt', position = bus.tile(g, i, row), direction = bus.dir(g, 1) * 4, force = f} end end \
         local b, why = mod('bus_read').read(s, f, bus.tile(g, g.X + 25, 6)) local lines = {} for _, l in ipairs(b and b.lines or {}) do lines[#lines + 1] = l.y end \
         rcon.print(helpers.table_to_json({why = why, lines = lines, dir = b and b.dir, groups = b and #b.groups, taps = b and #b.taps, clear = b and b.clear}))",
    )
    .await?;
    println!("the engineer's own bus: {own}");
    check!(
        T,
        own["lines"] == json!([-1, 0, 1]) && own["dir"] == json!(1) && own["groups"] == json!(1),
        "the engineer's bus reads as three touching lines: {own}"
    );

    let text = std::fs::read_to_string(root().join(BLUEPRINT))
        .or_else(|_| std::fs::read_to_string(root().join("../..").join(BLUEPRINT)));
    let Ok(text) = text else {
        crate::case::skip("bus-tap: the owner's blueprint", "it isn't here");
        return Ok(());
    };
    let owner = lua(
        server,
        &format!(
            "clear() local inv = game.create_inventory(1) inv[1].set_stack{{name = 'blueprint'}} inv[1].import_stack('{}') \
             for _, g in ipairs(inv[1].build_blueprint{{surface = s, force = f, position = {{0, 0}}, build_mode = defines.build_mode.forced, skip_fog_of_war = true}}) do g.revive() end inv.destroy() \
             local r, best, b, why = mod('bus_read'), nil, nil, nil \
             local east = s.find_entities_filtered{{type = 'transport-belt', force = f}} \
             for n = 1, #east, 5 do local e = east[n] if e.direction == 4 then local got = r.read(s, f, e.position) if got and got.dir == 1 and (not b or #got.lines > #b.lines) then b, best = got, e.position end end end \
             local prof = helpers.create_profiler() if best then b, why = r.read(s, f, best) end prof.stop() local lines = {{}} for _, l in ipairs(b and b.lines or {{}}) do lines[#lines + 1] = {{y = l.y, length = l.to - l.from + 1, belt = l.belt}} end \
             storage.bus_prof = prof rcon.print(helpers.table_to_json({{at = best, why = why, lines = lines, dir = b and b.dir, groups = b and b.groups, taps = b and b.taps, excluded = b and b.excluded}}))",
            text.trim()
        ),
    )
    .await?;
    println!("the owner's bus: {owner}");
    let cost = modl(
        server,
        "rcon.print({'', storage.bus_prof or ''}) storage.bus_prof = nil",
    )
    .await?;
    println!("read of the owner's bus: {}", cost.trim());
    check!(
        T,
        super::util::list(&owner["lines"]).len() == 2 && owner["dir"] == json!(1),
        "the owner's bus reads as two lines heading east: {owner}"
    );
    Ok(())
}

/// The meter: a line shut at its end backs up, a drained one is full, an unfed one empty.
async fn meter(server: &Server) -> R<()> {
    lua(server, "bus(1, {{0, 'iron-plate'}, {1, 'copper-plate'}}, -20, 24) run(1, 2, -20, 24) s.find_entities_filtered{name = 'loader-1x1', position = W(1, 24, 0)}[1].destroy() game.speed = 20 rcon.print(1)").await?;
    wait_ticks(server, 2400).await?;
    lua(server, "game.tick_paused = true local b = assert(mod('bus_read').read(s, f, W(1, 0, 0))) storage.bus_meter = mod('bus_meter').start(s, b) mod('bus_meter').step(storage.bus_meter) rcon.print(1)").await?;
    let mut done = false;
    for _ in 0..80 {
        let next = lua(server, "game.ticks_to_run = storage.bus_meter.every rcon.print(helpers.table_to_json({until_tick = game.tick + storage.bus_meter.every}))").await?;
        let until = next["until_tick"].as_i64().unwrap_or(0);
        server
            .until("the ticks to run", 60.0, async || {
                Ok((tick(server).await? >= until).then_some(()))
            })
            .await?;
        let step = lua(
            server,
            "rcon.print(helpers.table_to_json({done = mod('bus_meter').step(storage.bus_meter)}))",
        )
        .await?;
        if step["done"] == json!(true) {
            done = true;
            break;
        }
    }
    check!(T, done, "the meter finishes");
    let r = lua(server, "game.tick_paused = false game.speed = 1 rcon.print(helpers.table_to_json(mod('bus_meter').result(storage.bus_meter)))").await?;
    println!("metered (shut, drained, unfed): {r}");
    for (line, state, left) in [(0, "backed up", 7.5), (1, "full", 0.0), (2, "empty", 0.0)] {
        for lane in 0..2 {
            let x = &r[line]["lanes"][lane];
            check!(
                T,
                x["state"] == json!(state)
                    && (x["left_per_s"].as_f64().unwrap_or(-1.0) - left).abs() < 0.3,
                "line {line} lane {lane}: {state}, {left} to spare: {r}"
            );
        }
    }
    Ok(())
}

/// What a read of eight lines 300 tiles long costs, three times over.
async fn cost(server: &Server) -> R<()> {
    let out = modl(
        server,
        &format!(
            "{LIB}bus(1, {rows}, -150, 150) local r = mod('bus_read') local b local t = {{}} \
             for k = 1, 3 do local prof = helpers.create_profiler() b = r.read(s, f, W(1, 0, 0)) prof.stop() t[#t + 1] = prof end \
             local tap = mod('bus_taps') local world = r.world(s, f, b) local prof = helpers.create_profiler() local plan = tap.plan(b, {{group = 1, count = 4, side = 'right', at = 0}}, world) prof.stop() \
             rcon.print({{'', 'lines ', tostring(#b.lines), ', length ', tostring(b.extent.to - b.extent.from + 1), '; read ', t[1], ' / ', t[2], ' / ', t[3], '; a plan of four belts past a group (', tostring(plan and #plan.steps), ' steps): ', prof}})",
            rows = rows(&[0, 1, 2, 3, 6, 7, 8, 9])
        ),
    )
    .await?;
    println!("8 lines x 300 tiles: {}", out.trim());
    check!(
        T,
        out.contains("lines 8, length 298")
            || out.contains("lines 8, length 299")
            || out.contains("lines 8, length 300"),
        "read whole: {out}"
    );
    Ok(())
}

pub async fn run() -> R<()> {
    with_session(T, async |s: &Session| {
        let mut o = StartOptions::port(ports::BUS_TAP);
        o.space_age = true;
        s.server(o, async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            modj(server, "local s = game.surfaces[1] s.peaceful_mode = true game.forces.player.research_all_technologies() \
                 s.request_to_generate_chunks({0, 0}, 8) s.force_generate_chunk_requests() \
                 local t = {} for x = -200, 200 do for y = -200, 200 do t[#t + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(t) rcon.print('{}')").await?;
            reading(server).await?;
            meter(server).await?;
            cost(server).await?;
            for c in &CASES {
                for dir in 0..4 {
                    tap(server, c, dir).await?;
                }
            }
            println!("Bus tap test passed.");
            Ok(())
        })
        .await
    })
    .await
}
