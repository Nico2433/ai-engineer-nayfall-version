//! Several engineers of one owner in one base. Owner 7 has
//! three: #11 (the one its app drives), #12 and #13, made by test_engineer; the siblings are driven through the mod's own Lua
//! (tools.run), as the app will.
//!  - the same local goal id g1 in two ledgers: separate goals, outputs, owned buildings, no area on top of the other's;
//!  - stopping one leaves the other running;
//!  - a force's production isn't credited twice to two engineers asking for it;
//!  - ids are ordered (util.engineer_order), the decision turn and the planning turn/budget rotate fairly and stay inside the tick's
//!    budget, the state in storage;
//!  - a save in the middle of it (a turn queue and a decision turn pending) loads to the same, and both engineers go on.
use super::util::{PRELUDE, list, num};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, root};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::cell::RefCell;

pub(super) const RUN: &str = "local function run(id, name, args) local ok, r = pcall(mod('tools').run, id, name, args) if ok then return {ok = true, result = r} end return {ok = false, error = type(r) == 'table' and r.message or tostring(r)} end";

/// Every inserter's ends movable, as Smart Inserters sets them, and one that picks up from ten tiles away.
fn movable_inserters_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"aie-movable-inserters","version":"0.0.1","title":"movable inserters fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local far = table.deepcopy(data.raw.inserter["long-handed-inserter"])
far.name = "aie-thrower"
far.pickup_position = {0, -10}
data:extend{far}
for _, i in pairs(data.raw.inserter) do i.allow_custom_vectors = i.name ~= "aie-thrower" end
"#;
    (
        "aie-movable-inserters".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

const FLAT: &str = concat!(
    "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-160,-160},{160,160}}}) do e.destroy() end ",
    "local t={} for x=-160,159 do for y=-160,159 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end ",
    "local eei=s.create_entity{name='electric-energy-interface',position={-12,-12},force='player'} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ",
    "s.create_entity{name='small-electric-pole',position={-10.5,-10.5},force='player'} ",
    "local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics'}) do f.technologies[n].researched=true end ",
    "f.chart(s,{{-96,-96},{96,96}}) rcon.print('ready')",
);

fn sim(rounds: u32) -> String {
    format!(
        concat!(
            "local U = mod('util') local S = storage.sim local order = U.engineer_order() ",
            "for k = 1, {r} do S.t = S.t + 30 local t = S.t for _, id in ipairs(U.decision_order()) do if U.decision_turn(id, t) then ",
            "if U.turn(id .. ':g1', t, U.budget_left(t) >= 4) then U.take(4, t) S.served[id] = (S.served[id] or 0) + 1 local gap = t - (S.last[id] or S.start) if gap > (S.maxgap[id] or 0) then S.maxgap[id] = gap end S.last[id] = t end end end end ",
            "rcon.print(helpers.table_to_json({{order = #order, served = S.served, maxgap = S.maxgap}}))",
        ),
        r = rounds
    )
}

/// The mod's Lua with `mod` and `run` in scope: the printed text, and the same parsed.
async fn ml(server: &Server, code: &str) -> R<String> {
    server.mod_lua(&format!("{PRELUDE} {RUN} {code}")).await
}

async fn mj(server: &Server, code: &str) -> R<Value> {
    let text = ml(server, code).await?;
    serde_json::from_str(&text).map_err(|e| {
        format!(
            "not JSON ({e}): {}",
            text.chars().take(300).collect::<String>()
        )
    })
}

fn counts(v: &Value) -> Vec<f64> {
    v.as_object()
        .into_iter()
        .flatten()
        .map(|(_, n)| num(n))
        .collect()
}

pub async fn run() -> R<()> {
    with_session("multi-engineer", async |s: &Session| {
        let save = root().join(".local").join("multi-save.zip");
        std::fs::create_dir_all(save.parent().expect("a parent")).map_err(|e| e.to_string())?;
        let _remove = RemoveOnDrop(save.clone());
        let carried: RefCell<(Value, Value)> = RefCell::new((Value::Null, Value::Null));
        s.server(
            StartOptions {
                fixture_mods: vec![movable_inserters_mod()],
                ..StartOptions::port(ports::MULTI_ENGINEER)
            },
            async |server: &Server| {
                let (pending, first) = first(server, &save).await?;
                *carried.borrow_mut() = (pending, first);
                Ok(())
            },
        )
        .await?;
        let mut again = StartOptions::port(ports::MULTI_ENGINEER_2);
        again.save = Some(save.clone());
        again.fixture_mods = vec![movable_inserters_mod()];
        let (pending, first) = carried.borrow().clone();
        s.server(again, async |server: &Server| {
            second(server, &pending, &first).await
        })
        .await?;
        println!("Multi-engineer test passed.");
        Ok(())
    })
    .await
}

struct RemoveOnDrop(std::path::PathBuf);
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn overlap(a: &Value, b: &Value) -> bool {
    let p = |v: &Value, c: &str, k: &str| num(&v[c][k]);
    p(a, "left_top", "x") < p(b, "right_bottom", "x")
        && p(b, "left_top", "x") < p(a, "right_bottom", "x")
        && p(a, "left_top", "y") < p(b, "right_bottom", "y")
        && p(b, "left_top", "y") < p(a, "right_bottom", "y")
}

async fn first(server: &Server, save: &std::path::Path) -> R<(Value, Value)> {
    let app = server.game("multi");
    server.lua("rcon.print(1)").await?;
    server.lua(FLAT).await?;
    check_eq!(
        "multi/setup",
        server
            .raw("multi", "test_pair", json!({"owner": 7}))
            .await?["ok"],
        json!(true),
        "paired"
    );
    let e11 = app
        .test_engineer(7, 11, Some("First"), Some((0.0, 0.0)))
        .await?;
    let e12 = app
        .test_engineer(7, 12, Some("Second"), Some((0.0, 10.0)))
        .await?;
    let e13 = app
        .test_engineer(7, 13, Some("Third"), Some((0.0, 20.0)))
        .await?;
    let rows: Vec<Value> = [&e11, &e12, &e13]
        .iter()
        .map(|e| json!([e["id"], e["owner"], e["number"]]))
        .collect();
    check_eq!(
        "multi/setup",
        rows,
        vec![json!([11, 7, 1]), json!([12, 7, 2]), json!([13, 7, 3])],
        "one owner, three engineers, numbered #1-#3"
    );
    check_eq!(
        "multi/setup",
        mj(server, "rcon.print(helpers.table_to_json({owned = mod('engineer').owned(7), order = mod('util').engineer_order(), first = mod('engineer').id_of(7)}))").await?,
        json!({"owned": [11, 12, 13], "order": [11, 12, 13], "first": 11}),
        "ordered ids"
    );
    ml(server, "for _, r in pairs(storage.engineers) do r.entity.insert{name='iron-plate',count=600} r.entity.insert{name='copper-plate',count=600} r.entity.insert{name='wood',count=40} end rcon.print('ok')").await?;

    // The same local goal id in two ledgers, one asked through the app (engineer #11), one by the sibling.
    let g1 = app
        .tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 15}),
        )
        .await?;
    check!("multi/ledgers", g1.ok, "{}", g1.error);
    let g2 = mj(server, "rcon.print(helpers.table_to_json(run(12, 'goal', {item = 'iron-gear-wheel', per_minute = 12})))").await?;
    check!("multi/ledgers", g2["ok"] == json!(true), "{g2}");
    check_eq!(
        "multi/ledgers",
        mj(
            server,
            "rcon.print(helpers.table_to_json({a = storage.goals[11].list[1].id .. storage.goals[11].list[1].item, b = storage.goals[12].list[1].id .. storage.goals[12].list[1].item, c = storage.goals[13] and #storage.goals[13].list or 0}))"
        )
        .await?,
        json!({"a": "g1electronic-circuit", "b": "g1iron-gear-wheel", "c": 0}),
        "two ledgers, the same g1"
    );

    // Both build, side by side, near the same power.
    ml(server, "game.speed = 4 rcon.print('ok')").await?;
    let built = server
        .until("both goals to place their blocks", 420.0, async || {
            let r = mj(server, "local o = {} for _, id in ipairs({11, 12}) do local g = storage.goals[id].list[1] o[tostring(id)] = {block = g.block ~= nil, status = g.status} end rcon.print(helpers.table_to_json(o))").await?;
            Ok((r["11"]["block"] == json!(true) && r["12"]["block"] == json!(true)).then_some(r))
        })
        .await?;
    println!("goals: {built}");
    let geometry = mj(
        server,
        concat!(
            "local G = mod('goals') local out = {boxes = {}, built = {}} for _, id in ipairs({11, 12}) do out.boxes[tostring(id)] = G.areas(id) end ",
            "for _, id in ipairs({11, 12}) do local mine = {} for u in pairs(storage.engineers[id].built or {}) do mine[#mine + 1] = u end table.sort(mine) out.built[tostring(id)] = mine end rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    let (b11, b12) = (
        list(&geometry["boxes"]["11"]),
        list(&geometry["boxes"]["12"]),
    );
    for a in &b11 {
        for b in &b12 {
            check!(
                "multi/areas",
                !overlap(a, b),
                "the two goals' areas never overlap: {a} {b}"
            );
        }
    }
    check!(
        "multi/areas",
        !b11.is_empty() && !b12.is_empty(),
        "each goal has an area of its own"
    );
    let (m11, m12) = (
        list(&geometry["built"]["11"]),
        list(&geometry["built"]["12"]),
    );
    let shared: Vec<&Value> = m11.iter().filter(|u| m12.contains(u)).collect();
    check!(
        "multi/areas",
        shared.is_empty(),
        "no building is both engineers' own: {shared:?}"
    );
    server
        .until("both goals to run", 420.0, async || {
            let r = mj(server, "local o = {} for _, id in ipairs({11, 12}) do o[#o + 1] = storage.goals[id].list[1].status end rcon.print(helpers.table_to_json(o))").await?;
            Ok(r.as_array().is_some_and(|a| a.iter().all(|s| s == "COMPLETE")).then_some(r))
        })
        .await?;
    // Own outputs: each goal's output chest holds its own product (circuits for #11's goal, gears for #12's).
    let outputs = mj(
        server,
        concat!(
            "local o = {} for _, id in ipairs({11, 12}) do local g = storage.goals[id].list[1] local s = game.surfaces[1] local total = {} ",
            "for _, op in ipairs(g.block.outputs or {}) do local c = op.chest and s.find_entities_filtered{position = op.chest, radius = 0.6, type = 'container'}[1] ",
            "if c then for _, st in ipairs(c.get_inventory(defines.inventory.chest).get_contents()) do total[st.name] = (total[st.name] or 0) + st.count end end end o[tostring(id)] = total end rcon.print(helpers.table_to_json(o))",
        ),
    )
    .await?;
    println!("outputs: {outputs}");
    check!(
        "multi/outputs",
        outputs["11"].get("iron-gear-wheel").is_none()
            && outputs["12"].get("electronic-circuit").is_none(),
        "no goal's chest holds the other's product"
    );

    // Task queues are theirs: each runs its own tasks in order, the app of #11 hears only #11's, and pausing #12's queue leaves #11's.
    let queued = mj(
        server,
        concat!(
            "local o = {} o.a = run(11, 'queue', {action = 'add', tool = 'walk_to', args = {x = 20, y = 0}, title = 'a-walk'}) ",
            "o.b = run(12, 'queue', {action = 'add', tool = 'walk_to', args = {x = -20, y = 0}, title = 'b-walk'}) ",
            "o.c = run(12, 'queue', {action = 'add', tool = 'walk_to', args = {x = -30, y = 0}, title = 'b-walk-2'}) rcon.print(helpers.table_to_json(o))",
        ),
    )
    .await?;
    check!(
        "multi/queues",
        queued["a"]["ok"] == json!(true)
            && queued["b"]["ok"] == json!(true)
            && queued["c"]["ok"] == json!(true),
        "{queued}"
    );
    server
        .until("both queues to run out", 120.0, async || {
            let r = mj(server, "local o = {} for _, id in ipairs({11, 12}) do local n = 0 for _, t in ipairs(storage.tasks[id].list) do if t.status ~= 'done' then n = n + 1 end end o[#o + 1] = n end rcon.print(helpers.table_to_json(o))").await?;
            Ok((r[0] == json!(0) && r[1] == json!(0)).then_some(()))
        })
        .await?;
    let titles = mj(
        server,
        "local o = {} for _, id in ipairs({11, 12}) do local l = {} for _, t in ipairs(storage.tasks[id].list) do l[#l + 1] = t.id .. ':' .. t.title end o[tostring(id)] = l end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    check_eq!(
        "multi/queues",
        titles,
        json!({"11": ["1:a-walk"], "12": ["1:b-walk", "2:b-walk-2"]}),
        "task ids are each queue's own"
    );
    let told: Vec<Value> = app.poll(0).await?["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| i["kind"] == "task_done")
        .map(|i| i["data"]["title"].clone())
        .collect();
    check_eq!(
        "multi/queues",
        told,
        vec![json!("a-walk")],
        "the app hears its own engineer's tasks only"
    );
    mj(
        server,
        "rcon.print(helpers.table_to_json(run(12, 'queue', {action = 'pause'})))",
    )
    .await?;
    let paused = mj(
        server,
        "local o = {a = run(11, 'queue', {action = 'add', tool = 'walk_to', args = {x = 10, y = 0}, title = 'a-again'}), b = run(12, 'queue', {action = 'add', tool = 'walk_to', args = {x = -10, y = 0}, title = 'b-again'})} rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    check!(
        "multi/queues",
        paused["a"]["ok"] == json!(true) && paused["b"]["ok"] == json!(true),
        "{paused}"
    );
    server
        .until("#11's second task", 60.0, async || {
            Ok((mj(
                server,
                "rcon.print(helpers.table_to_json({storage.tasks[11].list[2].status}))",
            )
            .await?[0]
                == "done")
                .then_some(()))
        })
        .await?;
    check_eq!(
        "multi/queues",
        mj(server, "rcon.print(helpers.table_to_json({storage.tasks[12].list[3].status, storage.tasks[12].paused == true}))").await?,
        json!(["queued", true]),
        "#12's paused queue holds its task while #11's ran"
    );
    mj(
        server,
        "rcon.print(helpers.table_to_json(run(12, 'queue', {action = 'resume'})))",
    )
    .await?;
    server
        .until("#12's task after resuming", 60.0, async || {
            Ok((mj(
                server,
                "rcon.print(helpers.table_to_json({storage.tasks[12].list[3].status}))",
            )
            .await?[0]
                == "done")
                .then_some(()))
        })
        .await?;

    // Stopping one leaves the other running.
    ml(server, "game.speed = 1 rcon.print('ok')").await?;
    let walks = mj(server, "rcon.print(helpers.table_to_json({a = run(11, 'walk_to', {x = 140, y = 0}), b = run(12, 'walk_to', {x = -140, y = 0})}))").await?;
    check!(
        "multi/stop",
        walks["a"]["ok"] == json!(true) && walks["b"]["ok"] == json!(true),
        "{walks}"
    );
    // (What the owner's "stop" does for one engineer: its job, its goals; the tool alone only ends the job.)
    mj(server, "local r = run(12, 'stop', {}) mod('goals').pause_all(storage.engineers[12]) rcon.print(helpers.table_to_json(r))").await?;
    check_eq!(
        "multi/stop",
        mj(
            server,
            "rcon.print(helpers.table_to_json({a = storage.engineers[11].job ~= nil, b = storage.engineers[12].job ~= nil, ga = storage.goals[11].list[1].status, gb = storage.goals[12].list[1].status}))"
        )
        .await?,
        json!({"a": true, "b": false, "ga": "COMPLETE", "gb": "PAUSED"}),
        "#12 stopped (job gone, goals paused), #11 walks on with its goal untouched"
    );

    // Use the base: two engineers asking the same furnace's plates are not both credited the same ones.
    // (The mod's own context, as the TS suite's `lua` is: its settings and its `storage`.)
    ml(
        server,
        "settings.global['ai-engineer-use-force-production'] = {value = true} rcon.print('ok')",
    )
    .await?;
    ml(
        server,
        concat!(
            "local s = game.surfaces[1] local f = s.create_entity{name = 'stone-furnace', position = {60, 60}, force = 'player'} ",
            "f.get_output_inventory().insert{name = 'iron-plate', count = 30} storage.test_furnace = f for _, id in ipairs({11, 12}) do local e = storage.engineers[id].entity e.teleport({62, 60}) end rcon.print('ok')",
        ),
    )
    .await?;
    let credit = server
        .until("the force's production to be scanned", 120.0, async || {
            let r = mj(
                server,
                concat!(
                    "local B = mod('base_supply') local a, b = storage.engineers[11], storage.engineers[12] local sa, wa = B.find(a, 'iron-plate', 'normal', 25, {}) local sb, wb = B.find(b, 'iron-plate', 'normal', 25, {}) ",
                    "if not (sa and sb) then rcon.print(helpers.table_to_json({wait = tostring(wa) .. tostring(wb)})) return end ",
                    "local ta, tb = B.withdraw(a, sa, 'iron-plate', 'normal', 25), B.withdraw(b, sb, 'iron-plate', 'normal', 25) ",
                    "rcon.print(helpers.table_to_json({a = ta and ta.taken or 0, b = tb and tb.taken or 0, left = storage.test_furnace.get_output_inventory().get_item_count('iron-plate')}))",
                ),
            )
            .await?;
            Ok(r.get("wait").is_none().then_some(r))
        })
        .await?;
    println!("force's plates: {credit}");
    check!(
        "multi/credit",
        num(&credit["a"]) + num(&credit["b"]) <= 29.0,
        "the 30 plates (one stays as the floor) aren't credited twice: {credit}"
    );
    check_eq!(
        "multi/credit",
        num(&credit["a"]) + num(&credit["b"]) + num(&credit["left"]),
        30.0,
        "what was taken and what is left are the 30 there were"
    );
    check_eq!(
        "multi/credit",
        credit["a"],
        json!(25),
        "the first took its 25"
    );

    // Chests count in a game whose inserters' ends a player can move (Smart Inserters sets that on every one: no chest of the
    // owner's counted, and the engineer dug ore by hand beside 800 plates); one a far thrower picks up from doesn't.
    ml(
        server,
        concat!(
            "local s = game.surfaces[1] local function fed(y) s.create_entity{name = 'stone-furnace', position = {60, y}, force = 'player'} ",
            "for _, d in ipairs({0, 4, 8, 12}) do local i = s.create_entity{name = 'inserter', position = {61.5, y + 0.5}, direction = d, force = 'player'} if i.pickup_position.x < 61 then break end i.destroy() end ",
            "s.create_entity{name = 'wooden-chest', position = {62.5, y + 0.5}, force = 'player'}.insert{name = 'copper-plate', count = 200} end fed(65) fed(75) ",
            "for _, d in ipairs({0, 4, 8, 12}) do local i = s.create_entity{name = 'aie-thrower', position = {72.5, 75.5}, direction = d, force = 'player'} if i.pickup_position.x < 63 then break end i.destroy() end ",
            "mod('base_supply').drop() rcon.print('ok')",
        ),
    )
    .await?;
    let chests = server
        .until("the chests to be scanned", 120.0, async || {
            let r = mj(server, "local l = mod('base_supply').sources(storage.engineers[11]) local o = {} for _, x in ipairs(l or {}) do if x.kind == 'chest' then o[#o + 1] = x.y end end rcon.print(helpers.table_to_json({ready = l ~= nil, y = o}))").await?;
            Ok((r["ready"] == json!(true)).then_some(r["y"].clone()))
        })
        .await?;
    println!("chests with movable inserters: {chests}");
    check_eq!(
        "multi/movable-inserters",
        chests,
        json!([65.5]),
        "the fed chest counts, the one a thrower ten tiles away empties doesn't"
    );

    // Two busy surfaces' scans take turns: the scan served last is kept, the next goes first (not always the first key).
    let scans = mj(
        server,
        concat!(
            "local B = mod('base_supply') local s2 = game.surfaces['aie-second'] or game.create_surface('aie-second') s2.request_to_generate_chunks({0, 0}, 4) s2.force_generate_chunk_requests() ",
            "B.drop() local function ask(s, f, at) storage.base_supply = storage.base_supply or {cells = {}, scans = {}} local d, key = storage.base_supply, s.index .. \"|\" .. f.index d.cells[key] = d.cells[key] or {} for cx = math.floor(at.x / 8) - 8, math.floor(at.x / 8) + 8 do for cy = math.floor(at.y / 8) - 8, math.floor(at.y / 8) + 8 do B.enqueue(d, key, {surface = s.index, force = f.index}, {x = cx, y = cy, k = cx * 1048576 + cy}) end end end ask(game.surfaces[1], game.forces.player, {x = 0, y = 0}) ask(s2, game.forces.player, {x = 0, y = 0}) local seen, keys = {}, {} ",
            "for k in pairs(storage.base_supply.scans) do keys[#keys + 1] = k end table.sort(keys) ",
            "local u, c = B.UNITS_PER_TICK, B.CELLS_PER_TICK B.UNITS_PER_TICK, B.CELLS_PER_TICK = 1, 1 ",
            "for i = 1, 6 do B.tick() seen[#seen + 1] = storage.base_supply.scan_last end B.UNITS_PER_TICK, B.CELLS_PER_TICK = u, c rcon.print(helpers.table_to_json({keys = keys, seen = seen}))",
        ),
    )
    .await?;
    check_eq!(
        "multi/scans",
        list(&scans["keys"]).len(),
        2,
        "two surfaces asked: {scans}"
    );
    let (k0, k1) = (scans["keys"][0].clone(), scans["keys"][1].clone());
    check_eq!(
        "multi/scans",
        scans["seen"],
        json!([k0, k1, k0, k1, k0, k1]),
        "with a budget for one scan a tick, the two surfaces' scans alternate: {scans}"
    );

    // A scan that has nothing to do doesn't take the turn: the cursor moves only with progress.
    let idle = mj(
        server,
        concat!(
            "local B = mod('base_supply') local s1, s2 = game.surfaces[1], game.surfaces['aie-second'] B.drop() local function ask(s, f, at) storage.base_supply = storage.base_supply or {cells = {}, scans = {}} local d, key = storage.base_supply, s.index .. \"|\" .. f.index d.cells[key] = d.cells[key] or {} for cx = math.floor(at.x / 8) - 8, math.floor(at.x / 8) + 8 do for cy = math.floor(at.y / 8) - 8, math.floor(at.y / 8) + 8 do B.enqueue(d, key, {surface = s.index, force = f.index}, {x = cx, y = cy, k = cx * 1048576 + cy}) end end end ask(s1, game.forces.player, {x = 0, y = 0}) ",
            "local key1 for k in pairs(storage.base_supply.scans) do key1 = k end local n = 0 ",
            "while n < 3000 do n = n + 1 B.tick() local sc = storage.base_supply.scans[key1] if sc and #sc.queue == 0 and not sc.cur then break end end ",
            "ask(s2, game.forces.player, {x = 0, y = 0}) storage.base_supply.scan_last = nil local u, c = B.UNITS_PER_TICK, B.CELLS_PER_TICK B.UNITS_PER_TICK, B.CELLS_PER_TICK = 1, 1 B.tick() ",
            "local out = {first_idle = key1, last = storage.base_supply.scan_last} B.UNITS_PER_TICK, B.CELLS_PER_TICK = u, c rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    check!(
        "multi/scans",
        !idle["last"].is_null() && idle["last"] != idle["first_idle"],
        "a finished scan never takes the turn from one that works: {idle}"
    );

    // A plan belongs to the surface it was made on: a body elsewhere (or none) neither hides it nor puts it on another surface.
    let surfaces = mj(
        server,
        concat!(
            "local ap, cells = mod('autopilot'), mod('cells') local a, b = storage.engineers[11], storage.engineers[12] ",
            "local plan = {site = {x = 300, y = 300}, chests = {{x = 307.5, y = 300}, {x = 307.5, y = 312}}, done = true} b.auto.ore_plan = plan ",
            "local out = {} plan.surface = 'aie-second' out.made_elsewhere = #cells.sibling_areas(a, false, ap.H.planned_areas) plan.surface = 'nauvis' out.made_here = #cells.sibling_areas(a, false, ap.H.planned_areas) ",
            "b.entity.teleport({0, 0}, game.surfaces['aie-second']) out.body_elsewhere = #cells.sibling_areas(a, false, ap.H.planned_areas) b.entity.teleport({0, 10}, game.surfaces[1]) b.auto.ore_plan = nil ",
            "local places = {{'steam-engine', {position = {x = 312, y = 298}}}} b.auto.ore_plan = {site = {x = 295, y = 295}, chests = {{x = 302.5, y = 295}, {x = 302.5, y = 307}}, done = true, surface = 'nauvis'} out.clash = ap.footprint_clash(a, places) or '' ",
            "b.auto.ore_plan = nil out.free = ap.footprint_clash(a, {{'steam-engine', {position = {x = 900, y = 900}}}}) or '' rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    check_eq!(
        "multi/plan-surface",
        vec![
            surfaces["made_elsewhere"].clone(),
            json!(num(&surfaces["made_here"]) > 0.0),
            json!(num(&surfaces["body_elsewhere"]) > 0.0)
        ],
        vec![json!(0), json!(true), json!(true)],
        "claims follow the plan's own surface: {surfaces}"
    );
    check_match!(
        "multi/plan-surface",
        surfaces["clash"].as_str().unwrap_or(""),
        "another plan's or goal's ground",
        "a plant footprint over another plan is refused whole"
    );
    check_eq!(
        "multi/plan-surface",
        surfaces["free"],
        json!(""),
        "and one clear of every claim is not"
    );
    // A plan from an older save has no surface: it is the one its engineer's body stands on, until migration (or the next plan) tags it.
    let untagged = mj(
        server,
        concat!(
            "local ap, cells, E = mod('autopilot'), mod('cells'), mod('engineer') local a, b = storage.engineers[11], storage.engineers[12] ",
            "b.auto.ore_plan = {site = {x = 300, y = 300}, chests = {{x = 307.5, y = 300}, {x = 307.5, y = 312}}, done = true} local out = {} ",
            "out.here = #cells.sibling_areas(a, false, ap.H.planned_areas) b.entity.teleport({0, 0}, game.surfaces['aie-second']) out.moved = #cells.sibling_areas(a, false, ap.H.planned_areas) ",
            "E.tag_plans() out.tag = b.auto.ore_plan.surface b.entity.teleport({0, 10}, game.surfaces[1]) out.back = #cells.sibling_areas(a, false, ap.H.planned_areas) b.auto.ore_plan = nil rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    check_eq!(
        "multi/plan-surface",
        vec![
            json!(num(&untagged["here"]) > 0.0),
            untagged["moved"].clone(),
            untagged["tag"].clone(),
            untagged["back"].clone()
        ],
        vec![json!(true), json!(0), json!("aie-second"), json!(0)],
        "an untagged plan follows its body until migration tags it: {untagged}"
    );

    // With using the base off, a sibling's private chest isn't collected from (selection and right before taking); one nobody owns is.
    ml(
        server,
        "settings.global['ai-engineer-use-force-production'] = {value = false} rcon.print('ok')",
    )
    .await?;
    let privacy = mj(
        server,
        concat!(
            "storage.test_furnace.destroy() local s = game.surfaces[1] local c = s.create_entity{name = 'wooden-chest', position = {80, 80}, force = 'player'} c.insert{name = 'iron-plate', count = 50} ",
            "local a, b = storage.engineers[11], storage.engineers[12] b.built = b.built or {} b.built[c.unit_number] = c a.entity.teleport({82, 80}) a.entity.clear_items_inside() local J = mod('jobs') ",
            "local ok1, err = pcall(J.start, a, 'collect', {item = 'iron-plate', count = 10}) local out = {sibling = ok1, why = ok1 and '' or (type(err) == 'table' and err.message or tostring(err))} J.cancel(a) ",
            "b.built[c.unit_number] = nil local ok2 = pcall(J.start, a, 'collect', {item = 'iron-plate', count = 10}) out.nobody = ok2 J.cancel(a) c.destroy() rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    check_eq!(
        "multi/privacy",
        privacy["sibling"],
        json!(false),
        "a sibling's chest isn't collected from: {privacy}"
    );
    check_match!(
        "multi/privacy",
        privacy["why"].as_str().unwrap_or(""),
        "Nothing nearby has or makes iron-plate",
        "why"
    );
    check_eq!(
        "multi/privacy",
        privacy["nobody"],
        json!(true),
        "the same chest with no owner is"
    );

    // Claims are reciprocal and belong to the plan, not the body. Engineer #12 published an ore plan (its future bus corridor
    // included) and holds a goal; #11's plans keep out of all of it, and a plan of #11's whose only overlap is a corridor is refused.
    let claims = mj(
        server,
        concat!(
            "local ap, cells, bus = mod('autopilot'), mod('cells'), mod('bus') local a, b = storage.engineers[11], storage.engineers[12] ",
            "local plan = {site = {x = 300, y = 300}, chests = {{x = 307.5, y = 300}, {x = 307.5, y = 312}}, done = true} b.auto = b.auto or {} b.auto.ore_plan = plan ",
            "local out = {with = #cells.sibling_areas(a, false, ap.H.planned_areas), without = #cells.sibling_areas(a, true, ap.H.planned_areas), claims = #ap.claims(a)} ",
            "local mine = {site = {x = 500, y = 500}, chests = {{x = 507.5, y = 500}, {x = 507.5, y = 512}}, box = {left_top = {x = 500, y = 500}, right_bottom = {x = 506, y = 512}}, places = {}, done = true} ",
            "local c2 = bus.area(bus.geometry(mine, true)) out.before = tostring(ap.lines_clash(a, {plan = mine})) ",
            "table.insert(storage.goals[12].list, {id = 'g99', item = 'race', surface = 'nauvis', status = 'PAUSED', origin = 'PLAYER', block = {area = {left_top = {x = c2.right_bottom.x - 3, y = c2.left_top.y + 2}, right_bottom = {x = c2.right_bottom.x - 1, y = c2.left_top.y + 4}}}}) ",
            "out.corridor_only = tostring(ap.lines_clash(a, {plan = mine})) table.remove(storage.goals[12].list) rcon.print(helpers.table_to_json(out))",
        ),
    )
    .await?;
    check!(
        "multi/claims",
        num(&claims["with"]) >= 1.0 && claims["without"] == claims["with"],
        "one engineer's own column on its own bus never takes away another's bus: {claims}"
    );
    check_eq!(
        "multi/claims",
        claims["before"],
        json!("nil"),
        "a plan with no claim over it fits"
    );
    check_match!(
        "multi/claims",
        claims["corridor_only"].as_str().unwrap_or(""),
        "main bus",
        "a plan whose only overlap is its future bus corridor over another's claim is refused"
    );
    // A dead engineer's plan goes on reserving (its body is gone, its plan's surface is kept), and after a respawn too.
    let reserve = async || {
        mj(
            server,
            concat!(
                "local ap, cells = mod('autopilot'), mod('cells') local a, b = storage.engineers[11], storage.engineers[12] ",
                "local plan = {site = {x = 300, y = 300}, chests = {{x = 307.5, y = 300}, {x = 307.5, y = 312}}, box = {left_top = {x = 300, y = 300}, right_bottom = {x = 306, y = 312}}, places = {}, done = true} ",
                "b.auto.ore_plan = {site = plan.site, chests = plan.chests, done = true, box = plan.box} ",
                "rcon.print(helpers.table_to_json({valid = b.entity.valid, areas = #cells.sibling_areas(a, false, ap.H.planned_areas), clash = tostring(ap.lines_clash(a, {plan = plan}))}))",
            ),
        )
        .await
    };
    check_eq!(
        "multi/dead-plan",
        reserve().await?["valid"],
        json!(true),
        "#12 is alive"
    );
    ml(
        server,
        "storage.engineers[12].entity.die() rcon.print('ok')",
    )
    .await?;
    let dead = reserve().await?;
    check_eq!(
        "multi/dead-plan",
        dead["valid"],
        json!(false),
        "#12 is dead"
    );
    check!(
        "multi/dead-plan",
        num(&dead["areas"]) >= 1.0,
        "its plan still reserves with no body"
    );
    check_match!(
        "multi/dead-plan",
        dead["clash"].as_str().unwrap_or(""),
        "smelting area goes",
        "a competing publish clashes with a dead engineer's plan"
    );
    ml(server, "mod('engineer').respawn({index = 7, force = game.forces.player, color = {1, 1, 1}, name = 'Seven'}, storage.engineers[12]) rcon.print('ok')").await?;
    let back = reserve().await?;
    check_eq!(
        "multi/dead-plan",
        vec![back["valid"].clone(), json!(num(&back["areas"]) >= 1.0)],
        vec![json!(true), json!(true)],
        "and after the respawn"
    );
    check_match!(
        "multi/dead-plan",
        back["clash"].as_str().unwrap_or(""),
        "smelting area goes",
        "still clashes"
    );
    ml(
        server,
        "storage.engineers[12].auto.ore_plan = nil rcon.print('ok')",
    )
    .await?;

    // Simultaneous held-order surveys: one a tick across engineers (the shared budget), measured in real tick time.
    let survey = ml(
        server,
        concat!(
            "local ap = mod('autopilot') local recs = {storage.engineers[11], storage.engineers[12], storage.engineers[13]} local ss = {} ",
            "for i, r in ipairs(recs) do r.job = {kind = 'insert', item = 'coal', count = 100000, making = {}} r.crafting = false ss[i] = ap.H.state(r) ss[i].order_check = 0 end storage.tick_budget = nil storage.outpost_turn = nil ",
            "local p = helpers.create_profiler() for i, r in ipairs(recs) do ap.fuel_order(r, ss[i]) end p.stop() local n = 0 for i = 1, 3 do if ss[i].order_check > 0 then n = n + 1 end end ",
            "for _, r in ipairs(recs) do r.job = nil r.held_order = nil end rcon.print({'', n, ' surveys, ', p})",
        ),
    )
    .await?;
    let survey = survey.trim().to_string();
    println!("held-order surveys in one tick: {survey}");
    check_match!(
        "multi/survey",
        survey,
        "^1 surveys",
        "three engineers with an order each: one survey this tick"
    );
    let ms = regex::Regex::new(r"Duration: ([\d.]+)ms")
        .map_err(|e| e.to_string())?
        .captures(&survey)
        .and_then(|c| c[1].parse::<f64>().ok())
        .unwrap_or(f64::NAN);
    check!(
        "multi/survey",
        ms < 10.0,
        "the whole tick of three engineers' order checks took {ms} ms"
    );

    // Starvation: twelve ready engineers, the production cadence (a decision every 30 ticks, in turn): every planner waiting for its turn
    // is served again and again, none gives up its place.
    ml(server, "for i = 1, 9 do storage.engineers[100 + i] = {id = 100 + i, owner = 7} end storage.engineer_order = nil storage.outpost_turn = nil storage.decision_turn = nil storage.tick_budget = nil storage.sim = {t = 200000, start = 200000, served = {}, last = {}, maxgap = {}} rcon.print('ok')").await?;
    let first_run = mj(server, &sim(60)).await?;
    check_eq!(
        "multi/starvation",
        first_run["order"],
        json!(12),
        "twelve engineers"
    );
    let counts1 = counts(&first_run["served"]);
    check_eq!(
        "multi/starvation",
        counts1.len(),
        12,
        "every engineer's planner was served"
    );
    check!(
        "multi/starvation",
        counts1.iter().cloned().fold(f64::INFINITY, f64::min) >= 4.0,
        "each of twelve is served every round, not starved: {}",
        first_run["served"]
    );
    check!(
        "multi/starvation",
        counts(&first_run["maxgap"])
            .iter()
            .cloned()
            .fold(0.0, f64::max)
            <= (30 * 12 * 2) as f64,
        "no engineer waits more than two rounds between turns: {}",
        first_run["maxgap"]
    );
    ml(server, "for i = 1, 9 do storage.engineers[100 + i] = nil end storage.engineer_order = nil rcon.print('ok')").await?;

    // Ordered ids, rotating decision turns and a shared tick budget (a made-up clock: nothing waits for real time).
    let simulated = mj(
        server,
        concat!(
            "local U = mod('util') storage.decision_turn = nil storage.outpost_turn = nil storage.tick_budget = nil local served, seq, lines, worst = {}, {}, {}, 0 ",
            "for k = 1, 60 do local t = 100000 + k * 30 for _, id in ipairs(U.decision_order()) do if U.decision_turn(id, t) then seq[#seq + 1] = id served[id] = (served[id] or 0) + 1 end end ",
            "for _, id in ipairs(U.engineer_order()) do if U.turn(id .. ':lines', t, U.budget_left(t) >= 16) then U.take(16, t) lines[id] = (lines[id] or 0) + 1 end end ",
            "for _, id in ipairs(U.engineer_order()) do U.take(4, t) end worst = math.max(worst, U.TICK_UNITS - U.budget_left(t)) end ",
            "local first = {} for i = 1, 6 do first[i] = seq[i] end rcon.print(helpers.table_to_json({served = served, first = first, lines = lines, worst = worst}))",
        ),
    )
    .await?;
    check_eq!(
        "multi/turns",
        simulated["first"],
        json!([11, 12, 13, 11, 12, 13]),
        "decision turns rotate in id order"
    );
    check_eq!(
        "multi/turns",
        simulated["served"],
        json!({"11": 20, "12": 20, "13": 20}),
        "each engineer decides as often as the others"
    );
    let lines = counts(&simulated["lines"]);
    let (hi, lo) = (
        lines.iter().cloned().fold(0.0, f64::max),
        lines.iter().cloned().fold(f64::INFINITY, f64::min),
    );
    check!(
        "multi/turns",
        lines.len() == 3 && hi - lo <= 1.0,
        "planning turns are shared evenly: {}",
        simulated["lines"]
    );
    check!(
        "multi/turns",
        num(&simulated["worst"]) <= 24.0,
        "no tick spends more than the shared budget: {}",
        simulated["worst"]
    );

    // A save in the middle: a pending planning turn queue and a decision turn load to the same, and both engineers go on.
    ml(server, "local U = mod('util') storage.outpost_turn = nil U.turn('11:g1', game.tick, false) U.turn('12:g1', game.tick, false) U.decision_turn(12) game.tick_paused = true rcon.print('ok')").await?;
    let pending = mj(server, "rcon.print(helpers.table_to_json({q = storage.outpost_turn.q, d = storage.decision_turn, a = storage.engineers[11].job ~= nil}))").await?;
    check_eq!(
        "multi/save",
        list(&pending["q"]).len(),
        2,
        "two keys wait for a turn"
    );
    server.keep_save(save).await?;
    Ok((pending, first_run["served"].clone()))
}

async fn second(server: &Server, pending: &Value, first_served: &Value) -> R<()> {
    server.lua("rcon.print(1)").await?;
    ml(server, "game.tick_paused = true rcon.print('ok')").await?;
    let loaded = mj(server, "rcon.print(helpers.table_to_json({q = storage.outpost_turn.q, d = storage.decision_turn, a = storage.engineers[11].job ~= nil}))").await?;
    check_eq!(
        "multi/save",
        loaded,
        *pending,
        "the turn queue, the decision turn and the jobs survive the save"
    );
    check_eq!(
        "multi/save",
        mj(
            server,
            "rcon.print(helpers.table_to_json(mod('util').engineer_order()))"
        )
        .await?,
        json!([11, 12, 13]),
        "the same order"
    );
    // The planners' turns after the reload: twelve engineers again, the same cadence, every one still served.
    ml(server, "for i = 1, 9 do storage.engineers[100 + i] = {id = 100 + i, owner = 7} end storage.engineer_order = nil storage.outpost_turn = nil rcon.print('ok')").await?;
    let second_run = mj(server, &sim(60)).await?;
    let served = second_run["served"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    check!(
        "multi/reload",
        served.len() == 12
            && served.iter().all(|(id, n)| num(n)
                >= (if first_served[id].is_null() {
                    0.0
                } else {
                    num(&first_served[id])
                }) + 4.0),
        "after the reload every planner goes on being served: {first_served} {}",
        second_run["served"]
    );
    ml(server, "for i = 1, 9 do storage.engineers[100 + i] = nil end storage.engineer_order = nil rcon.print('ok')").await?;
    ml(
        server,
        "game.tick_paused = false game.speed = 4 rcon.print('ok')",
    )
    .await?;
    server
        .until("#11's walk to end", 120.0, async || {
            Ok((ml(server, "rcon.print(storage.engineers[11].job == nil)")
                .await?
                .trim()
                == "true")
                .then_some(()))
        })
        .await?;
    let status = mj(server, "rcon.print(helpers.table_to_json({a = storage.goals[11].list[1].status, b = storage.goals[12].list[1].status}))").await?;
    check_eq!(
        "multi/reload",
        status["b"],
        json!("PAUSED"),
        "#12 stays stopped across the save, #11 finished its own walk"
    );
    two_owners(server).await
}

/// Ten furnaces in a row with twenty plates each, and two engineers of two owners standing together by them.
const TWO: &str = "for _, id in ipairs({11, 12, 13}) do run(id, 'stop', {}) end \
    settings.global['ai-engineer-use-force-production'] = {value = true} local s = game.surfaces[1] \
    for i = 0, 9 do s.create_entity{name = 'stone-furnace', position = {100 + 2 * i, 120}, force = 'player'}.get_output_inventory().insert{name = 'iron-plate', count = 20} end \
    mod('engineer').create(8, s, game.forces.player, {x = 80, y = 140}, {1, 0, 0}, 'Other', 21) \
    storage.engineers[11].entity.teleport({80, 140}) \
    for _, id in ipairs({11, 21}) do storage.engineers[id].entity.get_main_inventory().clear() end rcon.print('ok')";

/// What each of the two is told of the base's iron plate: the line's makers, or that it's still reading.
const BOTH: &str = "local V = mod('production.index_view') local o = {} for _, id in ipairs({11, 21}) do local r = V.report(storage.engineers[id], 'iron-plate') \
    o[#o + 1] = r.scanning or (r.made and r.made[1]:match('^(%d+ stone%-furnace making iron%-plate)')) end rcon.print(helpers.table_to_json(o))";

async fn two_owners(server: &Server) -> R<()> {
    check_eq!("multi/two", ml(server, TWO).await?.trim(), "ok", "set up");
    // Both ask in one tick of a base read over several: one reading serves both, nothing counted twice.
    ml(server, "local I = mod('production.index') storage.find_index = nil storage.kept = {I.NOW, I.PER_TICK} I.NOW, I.PER_TICK = 0, 5 rcon.print('ok')").await?;
    let first = mj(server, BOTH).await?;
    check!(
        "multi/two-scanning",
        first[0].as_str().is_some_and(|l| l.starts_with("still ")) && first[0] == first[1],
        "{first}"
    );
    let both = server
        .until("the reading both asked for", 120.0, async || {
            let r = mj(server, BOTH).await?;
            Ok((!r.to_string().contains("still ")).then_some(r))
        })
        .await?;
    check_eq!(
        "multi/two-find",
        both,
        json!([
            "10 stone-furnace making iron-plate",
            "10 stone-furnace making iron-plate"
        ]),
        "the same line, counted once"
    );
    ml(server, "local I = mod('production.index') I.NOW, I.PER_TICK = storage.kept[1], storage.kept[2] storage.kept = nil rcon.print('ok')").await?;

    // Both take from the line at once, stepped ten ticks at a time: never on their way to the same furnace.
    ml(server, "game.tick_paused = true for _, id in ipairs({11, 21}) do assert(run(id, 'take', {x = 109, y = 120.9, item = 'iron-plate', count = 60, group = true}).ok) end rcon.print('ok')").await?;
    let mut same = 0;
    let mut done = false;
    for _ in 0..600 {
        let said = mj(server, "local a, b = storage.engineers[11].job, storage.engineers[21].job game.ticks_to_run = 10 \
            rcon.print(helpers.table_to_json({done = not a and not b, same = (a and b and a.target and a.target == b.target) and true or false}))").await?;
        same += u32::from(said["same"] == json!(true));
        if said["done"] == json!(true) {
            done = true;
            break;
        }
    }
    check!("multi/two-take", done, "both takes end");
    check_eq!(
        "multi/two-take",
        same,
        0,
        "samples with both heading to one furnace"
    );
    check_eq!(
        "multi/two-take",
        mj(server, "local n, least = 0, 99 for _, m in ipairs(game.surfaces[1].find_entities_filtered{name = 'stone-furnace', area = {{98, 118}, {121, 122}}}) do local c = m.get_output_inventory().get_item_count('iron-plate') n, least = n + c, math.min(least, c) end game.tick_paused = false \
            rcon.print(helpers.table_to_json({a = storage.engineers[11].entity.get_item_count('iron-plate'), b = storage.engineers[21].entity.get_item_count('iron-plate'), left = n, least = least >= 1}))").await?,
        json!({"a": 60, "b": 60, "left": 80, "least": true}),
        "each its own sixty, one left in every furnace"
    );
    Ok(())
}
