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

mod one_base;
use one_base::first;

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

    // Both take from the line at once, stepped ten ticks at a time: never on their way to the same furnace. (Each take's own end is
    // asked for: the first done goes back to its goals, so the two may never be seen idle at once.)
    let from = ml(server, "game.tick_paused = true for _, id in ipairs({11, 21}) do assert(run(id, 'take', {x = 109, y = 120.9, item = 'iron-plate', count = 60, group = true}).ok) end rcon.print(game.tick)").await?;
    let step = format!(
        "if game.ticks_to_run > 0 then rcon.print('{{}}') return end \
        local a, b = storage.engineers[11], storage.engineers[21] local function over(r) return (r.last_end and r.last_end.tick or 0) >= {from} end \
        local done, late = over(a) and over(b), game.tick > {from} + 6000 if not (done or late) then game.ticks_to_run = 10 end a, b = a.job, b.job \
        rcon.print(helpers.table_to_json({{done = done, late = late, same = (not done and a and b and a.target and a.target == b.target) and true or false}}))",
        from = from.trim()
    );
    let mut same = 0;
    let every = std::time::Duration::from_millis(5);
    let done = server
        .until_every("both takes to end", 300.0, every, async || {
            let said = mj(server, &step).await?;
            same += u32::from(said["same"] == json!(true));
            Ok((said["done"] == json!(true) || said["late"] == json!(true))
                .then_some(said["done"] == json!(true)))
        })
        .await?;
    check!("multi/two-take", done, "both takes end");
    // (Two seconds more with neither at work: what they were sent for isn't spent on armor of their own.)
    ml(server, "game.ticks_to_run = 120 rcon.print('ok')").await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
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
        "each its own sixty still, one left in every furnace"
    );
    same_spot(server).await
}

/// Keep-busy of both decides on the next iron drill and furnace in one tick, with the parts in the pack: each its own spot.
async fn same_spot(server: &Server) -> R<()> {
    const C: &str = "multi/same-spot";
    let spots = mj(server, "local s, A = game.surfaces[1], mod('autopilot') for x = 100, 119 do for y = -110, -91 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 1000} end end \
        local a, b = storage.engineers[11], storage.engineers[21] local out = {} \
        for i, rec in ipairs({a, b}) do mod('jobs').cancel(rec) rec.entity.teleport({95, -100 + 3 * i}) mod('autopilot_core').state(rec).home = {x = 95, y = -100} \
          for _, x in ipairs({{'burner-mining-drill', 1}, {'stone-furnace', 1}, {'coal', 20}}) do rec.entity.insert{name = x[1], count = x[2]} end end \
        local function choose(rec) return mod('autopilot_build').build(rec, A.survey(rec), {kind = 'pair', ore = 'iron-ore', label = 'iron drill and furnace', target = 1}) end \
        local function at(job) return job and job.spot and (job.spot.x .. ',' .. job.spot.y) or 'none' end \
        local function start(rec, job) mod('jobs').start(rec, job.kind, job.args, {what = job.describe}) end \
        local first = choose(a) out.a, out.b_alone = at(first), at(choose(b)) start(a, first) local second = choose(b) out.b = at(second) \
        a.job = {kind = 'evade', aside = a.job} out.b_fighting = at(choose(b)) a.job = a.job.aside start(b, second) rcon.print(helpers.table_to_json(out))").await?;
    check!(
        C,
        spots["a"] != "none" && spots["a"] == spots["b_alone"],
        "with nobody on it, both like the same spot best: {spots}"
    );
    check!(
        C,
        spots["b"] != "none" && spots["b"] != spots["a"] && spots["b"] == spots["b_fighting"],
        "once one is on its way there the other goes elsewhere, a fight in between too: {spots}"
    );
    let built = server
        .until("both drills and furnaces", 120.0, async || {
            let v = mj(server, "local s = game.surfaces[1] local function n(name) return s.count_entities_filtered{name = name, area = {{95, -115}, {125, -85}}} end local a, b = storage.engineers[11], storage.engineers[21] \
                rcon.print(helpers.table_to_json({over = not a.job and not b.job, drills = n('burner-mining-drill'), furnaces = n('stone-furnace')}))").await?;
            Ok((v["over"] == json!(true)).then_some(v))
        })
        .await?;
    check_eq!(
        C,
        built,
        json!({"over": true, "drills": 2, "furnaces": 2}),
        "both build what they set out to"
    );
    // (A splitter lying across takes two tiles that way.)
    let box_ = ml(server, "local o = {} for d = 0, 3 do local b = mod('claims').place_box({'splitter', {position = {x = 0, y = 0}, direction = d}}) o[#o+1] = (b.right_bottom.x - b.left_top.x) .. 'x' .. (b.right_bottom.y - b.left_top.y) end rcon.print(table.concat(o, ' '))").await?;
    check_eq!(C, box_.trim(), "2x1 1x2 2x1 1x2", "a planned part's box");
    one_opening(server).await?;
    guard_first(server).await?;
    coal_first(server).await?;
    dry_pair(server).await?;
    own_lists(server).await
}

/// The plates for the ore lines are still to be smelted and one of two pairs has no ore left: it goes onto ore again, no pair more than before.
async fn dry_pair(server: &Server) -> R<()> {
    const C: &str = "multi/dry-pair";
    mj(server, "local s = game.surfaces[1] for x = 120, 135 do for y = -80, -65 do s.create_entity{name = 'iron-ore', position = {x + 0.5, y + 0.5}, amount = 1000} end end \
        local a = storage.engineers[11] local st, e = mod('autopilot_core').state(a), a.entity mod('jobs').cancel(a) e.clear_items_inside() e.insert{name = 'coal', count = 40} \
        local function own(name, x, y, d) local b = s.create_entity{name = name, position = {x, y}, direction = d, force = 'player'} mod('built').add(a, b) b.insert{name = 'coal', count = 5} return b end \
        for _, n in ipairs({'electric-mining-drill', 'transport-belt', 'inserter', 'long-handed-inserter', 'splitter', 'underground-belt'}) do e.force.recipes[n].enabled = true end local kept = {built = a.built, index = a.built_index, plan = st.ore_plan, home = st.home} a.built, a.built_index, st.home = {}, nil, {x = 118, y = -62} e.teleport({118, -62}) \
        own('burner-mining-drill', 122, -78, 8) own('stone-furnace', 122, -76) storage.t_dry = own('burner-mining-drill', 122, -50, 8) own('stone-furnace', 122, -48) \
        storage.t_kept = kept rcon.print('{}')").await?;
    // (Asked until the base has been looked through for the belts.)
    let ask = async |belts: u32| -> R<String> {
        server
            .until("an answer", 60.0, async || {
                let t = ml(server, &format!("local a = storage.engineers[11] local st, places = a.auto, {{}} for i = 0, {belts} - 1 do places[i + 1] = {{'transport-belt', {{position = {{x = 90.5 + i % 40, y = -40.5 + math.floor(i / 40)}}, direction = 0}}}} end \
                    st.ore_plan = {{places = places, parts = {{}}, surface = 'nauvis'}} local act, why = mod('autopilot_ore_lines').ore_lines(a, mod('autopilot').survey(a)) \
                    if act then mod('jobs').start(a, act.kind, act.args, {{what = act.describe}}) end rcon.print(act and act.describe or tostring(why))")).await?;
                Ok((!t.contains("looking through")).then(|| t.trim().to_string()))
            })
            .await
    };
    let (nearly, far) = (ask(8).await?, ask(400).await?);
    println!("dry pair: {nearly} / {far}");
    check!(
        C,
        far == "moving a dry iron drill and furnace" && nearly.contains("more iron-plate to smelt"),
        "moved when the wait is long, left when it is nearly over: {nearly} / {far}"
    );
    server
        .until("the pair moved", 60.0, async || {
            Ok((ml(
                server,
                "rcon.print(tostring(storage.engineers[11].job == nil))",
            )
            .await?
            .trim()
                == "true")
                .then_some(()))
        })
        .await?;
    let after = mj(server, "local a = storage.engineers[11] local w = mod('autopilot').survey(a) local k, st = storage.t_kept, mod('autopilot_core').state(a) \
        local n = 0 for _, b in pairs(a.built) do if b.valid and b.type == 'mining-drill' then n = n + 1 end end rcon.print(helpers.table_to_json({drills = n, on_ore = w.count['pair:iron-ore'], dry = #w.dry_pairs, gone = not storage.t_dry.valid})) \
        a.built, a.built_index, st.ore_plan, st.home = k.built, k.index, k.plan, k.home storage.t_kept, storage.t_dry = nil, nil").await?;
    check_eq!(
        C,
        after,
        json!({"drills": 2, "on_ore": 2, "dry": 0, "gone": true}),
        "two pairs as before, both on ore"
    );
    Ok(())
}

/// What a plan stores is the goal's own. The list of an item's recipes comes from the loaded graph's cache: two goals holding that
/// one table share it on the server that planned them and not on a joiner's, which planned neither from the same cache.
async fn own_lists(server: &Server) -> R<()> {
    let r = mj(
        server,
        "local a, b = run(11, 'goal', {item = 'solid-fuel', per_minute = 1}), run(12, 'goal', {item = 'solid-fuel', per_minute = 1}) \
         local function of(id) for _, g in ipairs(storage.goals[id].list) do if g.item == 'solid-fuel' then return g.alternatives end end end \
         local x, y = of(11), of(12) rcon.print(helpers.table_to_json({a = a, b = b, n = x and y and #x or 0, shared = x ~= nil and rawequal(x, y)}))",
    )
    .await?;
    check!(
        "multi/own-lists",
        num(&r["n"]) > 1.0 && r["shared"] == false,
        "two goals for one item each hold their own list of its recipes: {r}"
    );
    own_tables(server).await
}

/// The same for any memo that lives as long as the process: nothing in `storage` is a table one of them hands out, and the goals two
/// engineers asked for alike hold no table in common (which catches a memo this list doesn't name).
async fn own_tables(server: &Server) -> R<()> {
    let r = mj(
        server,
        "for _, id in ipairs({11, 12}) do for _, item in ipairs({'iron-plate', 'iron-gear-wheel', 'electronic-circuit', 'plastic-bar', \
           'automation-science-pack', 'petroleum-gas'}) do run(id, 'goal', {item = item, per_minute = 1}) end end \
         local memo = {} local function note(t, what) if type(t) == 'table' and not memo[t] then memo[t] = what for _, v in pairs(t) do note(v, what) end end end \
         local P, e = mod('core.proto'), storage.engineers[11].entity local g = mod('goals').game_graph(e.force, e.surface, e.position) \
         for name in pairs(prototypes.item) do note(P.recipes_making(name), 'recipes_making') note(P.recipes_making_raw(name), 'recipes_making_raw') \
           note(P.recipes_using(name), 'recipes_using') note(g.producers(name, 'item'), 'the graph, producers') end \
         for name in pairs(prototypes.fluid) do note(g.producers(name, 'fluid'), 'the graph, producers') end \
         for name in pairs(prototypes.recipe) do note(P.unlockers(name), 'unlockers') local f = g.recipe(name) note(f.ingredients, 'the graph, recipe facts') note(f.products, 'the graph, recipe facts') end \
         note(mod('core.labs').ladder(), 'labs.ladder') note(mod('knowledge.reach').fuels(), 'reach.fuels') \
         local held, seen = {}, {} local function walk(t, path) if type(t) ~= 'table' or seen[t] then return end seen[t] = true \
           if memo[t] then held[#held + 1] = path .. ' (' .. memo[t] .. ')' return end for k, v in pairs(t) do walk(v, path .. '.' .. tostring(k)) end end \
         walk(storage, 'storage') \
         local first, shared, done = {}, {}, {} local function mark(t) if type(t) == 'table' and not first[t] then first[t] = true for _, v in pairs(t) do mark(v) end end end \
         local function both(t, path) if type(t) ~= 'table' or done[t] then return end done[t] = true if first[t] then shared[#shared + 1] = path return end \
           for k, v in pairs(t) do both(v, path .. '.' .. tostring(k)) end end \
         mark(storage.goals[11]) both(storage.goals[12], 'storage.goals.12') \
         rcon.print(helpers.table_to_json({goals = #storage.goals[12].list, held = table.concat(held, ', ', 1, math.min(#held, 8)), shared = table.concat(shared, ', ', 1, math.min(#shared, 8))}))",
    )
    .await?;
    check!(
        "multi/own-tables",
        num(&r["goals"]) > 4.0 && r["held"] == "" && r["shared"] == "",
        "storage holds a memo's table, or two engineers' goals share one: {r}"
    );
    Ok(())
}

/// The drill and furnace pairs of the opening are counted together by engineers in keep-busy mode at one base.
async fn one_opening(server: &Server) -> R<()> {
    let next = mj(server, "local a, b = storage.engineers[11], storage.engineers[21] local s = mod('autopilot_core').state(a) \
        local own = {['pair:iron-ore'] = 4, ['pair:copper-ore'] = 1, ['loop:coal'] = 4, ['ring:coal'] = 1, ['chest:stone'] = 1} \
        local function ask() local g = mod('autopilot_build_order').next_goal(b, {count = own, turrets = {}}) return g and g.ore or 'done' end \
        storage.keep_busy = storage.keep_busy or {} local was = storage.keep_busy[11] storage.keep_busy[11] = true \
        s.stands = {surface = 'nauvis', force = 'player', count = {['pair:iron-ore'] = 6, ['pair:copper-ore'] = 1}} local out = {together = ask()} \
        s.stands.count['pair:iron-ore'] = 5 out.one_short = ask() s.stands.count['pair:iron-ore'] = 6 \
        s.stands.force = 'enemy' out.other_force = ask() s.stands.force = 'player' s.stands.surface = 'elsewhere' out.elsewhere = ask() s.stands.surface = 'nauvis' \
        storage.keep_busy[11] = nil out.resting = ask() storage.keep_busy[11] = was s.stands = nil rcon.print(helpers.table_to_json(out))").await?;
    check_eq!(
        "multi/one-opening",
        next,
        json!({"together": "done", "one_short": "iron-ore", "other_force": "iron-ore", "elsewhere": "iron-ore", "resting": "iron-ore"}),
        "ten iron pairs between the two"
    );
    Ok(())
}

/// Pollution coming near a nest with no turret up: growth stops at four iron pairs, for power, the lab and the turrets. Else it goes on to ten.
async fn guard_first(server: &Server) -> R<()> {
    let next = mj(server, "local a = storage.engineers[11] local s, tech = mod('autopilot_core').state(a), a.entity.force.technologies['gun-turret'] local was, known, opened = a.pollution, tech.researched, s.opened tech.researched = false \
        local w = {count = {['pair:iron-ore'] = 4, ['pair:copper-ore'] = 2, ['loop:coal'] = 4, ['ring:coal'] = 1, ['chest:stone'] = 1}, turrets = {}} \
        local function ask() local g = mod('autopilot_build_order').next_goal(a, w) return g and g.ore or 'power' end \
        local function cloud(level) a.pollution = {surface = a.entity.surface_index, next = game.tick + 9999, level = level, gap = level ~= 'clear' and 3 or nil, guards = {{x = 100, y = -100}}, threats = {}} end \
        local out = {} cloud('clear') out.no_nest = ask() cloud('prepare') out.nest = ask() w.count['pair:iron-ore'] = 3 out.too_few = ask() w.count['pair:iron-ore'] = 4 \
        s.skipped.steam = true out.no_water = ask() s.skipped.steam = nil s.guard_retry = game.tick + 600 out.no_spot = ask() s.guard_retry = nil \
        tech.researched = true out.researched = ask() w.turrets = {1} out.turret_up = ask() \
        tech.researched, a.pollution, s.opened = known, was, opened rcon.print(helpers.table_to_json(out))").await?;
    check_eq!(
        "multi/guard-first",
        next,
        json!({"no_nest": "iron-ore", "nest": "power", "too_few": "iron-ore", "no_water": "iron-ore", "no_spot": "iron-ore", "researched": "power", "turret_up": "iron-ore"}),
        "guarding before the fifth pair, only while it can come of it"
    );
    // An order waiting for its coal drill and chest: one electric drill filling a chest is what it asked for.
    let starter = mj(server, "local a = storage.engineers[11] a.starter = {ores = {{ore = 'coal', kind = 'chest', target = 1}}, order = {kind = 'insert', args = {item = 'coal', count = 1, x = 0, y = 0}}, since = game.tick} \
        local _, why = mod('autopilot').starter(a, {count = {}, mine_drills = 1}) local out = {over = a.starter == nil, why = why} a.starter = nil mod('jobs').cancel(a) rcon.print(helpers.table_to_json(out))").await?;
    check_eq!(
        "multi/starter",
        starter,
        json!({"over": true, "why": "started the insert it was building for"}),
        "the coal mine's drill counts"
    );
    Ok(())
}

/// The base is up and its coal loops are gone: the loop goes up before the machines that ran dry are refueled, and one coal stays for it.
async fn coal_first(server: &Server) -> R<()> {
    const C: &str = "multi/coal-first";
    let out = mj(server, "local s, A = game.surfaces[1], mod('autopilot') for x = 100, 111 do for y = -80, -69 do s.create_entity{name = 'coal', position = {x + 0.5, y + 0.5}, amount = 1000} end end \
        local a = storage.engineers[11] local st, e = mod('autopilot_core').state(a), a.entity e.clear_items_inside() e.insert{name = 'burner-mining-drill', count = 2} e.insert{name = 'coal', count = 10} \
        for _, b in pairs(a.built) do if b.valid and b.get_fuel_inventory() then b.get_fuel_inventory().clear() if b.burner then b.burner.remaining_burning_fuel = 0 end end end \
        local base_done, route = st.base_done, st.route st.base_done, st.route = true, 'vanilla' local out = {} \
        local function decide() local act = mod('autopilot_decide').decide(a, A.survey(a), true) return act and act.describe or 'nothing', act end \
        local function fed() local n, act = 0, mod('autopilot_upkeep').maintenance(a, A.survey(a)) for _, x in ipairs(act.args.steps or {}) do if x.action == 'insert' then n = n + x.count end end return n end \
        out.fed = fed() local act out.first, act = decide() mod('jobs').start(a, act.kind, act.args, {what = act.describe}) \
        st.base_done, st.route = base_done, route rcon.print(helpers.table_to_json(out))").await?;
    check_eq!(
        C,
        out,
        json!({"fed": 9, "first": "building a coal loop"}),
        "the loop before the refueling, one of ten coal kept for it"
    );
    server
        .until("the loop", 60.0, async || {
            Ok((ml(
                server,
                "rcon.print(tostring(storage.engineers[11].job == nil))",
            )
            .await?
            .trim()
                == "true")
                .then_some(()))
        })
        .await?;
    let after = mj(server, "local a, A = storage.engineers[11], mod('autopilot') local st = mod('autopilot_core').state(a) local base_done, route = st.base_done, st.route st.base_done, st.route = true, 'vanilla' \
        local pair = mod('autopilot').survey(a).burner_pairs[1].drill pair.get_fuel_inventory().clear() pair.burner.remaining_burning_fuel = 0 st.upkeep_after = nil \
        a.entity.insert{name = 'coal', count = 10} local w = A.survey(a) local act = mod('autopilot_decide').decide(a, w, true) st.base_done, st.route = base_done, route \
        rcon.print(helpers.table_to_json({loops = w.count['loop:coal'], next = act and act.describe}))").await?;
    check_eq!(
        C,
        after,
        json!({"loops": 2, "next": "refueling machines"}),
        "and with the loop running the machines get theirs"
    );
    Ok(())
}
