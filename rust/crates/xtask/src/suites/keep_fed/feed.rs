//! The round for the other lists (auto/autopilot_actions.lua's `round`): a take in front must work, a stop whose item wasn't
//! brought refused nothing, one job's length for every list, and a fuel round saved by 0.2.80 goes on.
use super::T;
use super::read::{PRELUDE, WIPE};
use crate::server::Server;
use crate::suites::util::{int, modj, modl, tick, wait_ticks};
use crate::{R, check};

/// Two furnaces and an empty chest. A round whose take in front finds nothing, with coal enough for its stops all the same.
const TAKE: &str = "storage.m = {own('stone-furnace', 3, 3), own('stone-furnace', 6, 3), own('wooden-chest', 3, -3)} e.insert{name = 'coal', count = 20} \
    local function visit(x, action, n) return {pos = x.position, step = {action = action, item = 'coal', count = n, x = x.position.x, y = x.position.y}} end \
    local a = mod('autopilot_actions').round(rec, {visit(storage.m[1], 'insert', 5), visit(storage.m[2], 'insert', 5)}, 'case', {takes = {visit(storage.m[3], 'take', 5)}}) \
    mod('jobs').start(rec, a.kind, a.args) rcon.print(tostring(a.args.tolerant))";
/// A stop that wants what the engineer doesn't hold, asked as a round of the build order's.
const UNBROUGHT: &str = "local m = storage.m[1] mod('jobs').cancel(rec) e.clear_items_inside() \
    local a = mod('autopilot_actions').round(rec, {{pos = m.position, step = {action = 'insert', item = 'coal', count = 5, x = m.position.x, y = m.position.y}}}, 'case') \
    if a then mod('jobs').start(rec, a.kind, a.args, {what = 'case'}) end rcon.print(a and 1 or 0)";
/// A fuel round as 0.2.80 saved it: a tag on each stop, no marks. Its first furnace holds wood.
const OLD: &str = "e.clear_items_inside() e.insert{name = 'coal', count = 20} storage.m[1].get_fuel_inventory().insert{name = 'wood', count = 1} \
    local steps = {} for i = 1, 2 do local p = storage.m[i].position steps[i] = {action = 'insert', item = 'coal', count = 5, x = p.x, y = p.y, tag = 'fuel'} end \
    mod('jobs').start(rec, 'steps', {steps = steps, tolerant = true}, {what = 'refueling machines', upkeep = game.tick}) rcon.print(1)";
const LOOK: &str = "rcon.print(helpers.table_to_json{a = storage.m[1].get_fuel_inventory().get_item_count('coal'), b = storage.m[2].get_fuel_inventory().get_item_count('coal'), \
    held = e.get_item_count('coal'), rests = not not mod('autopilot_core').stop_rests(rec, storage.m[1].position.x, storage.m[1].position.y), busy = rec.job ~= nil})";

/// Twelve empty labs, a chest of fifty packs for each: with the takes in front the list is longer than one job. The order's own
/// clock is held off (`keep_at`): only the case asks, or the clock may make the second trip before it does.
const CUT: &str = "f.technologies['logistic-science-pack'].researched = false f.research_queue = {} f.add_research('logistic-science-pack') \
    for i = 0, 11 do own('lab', -14.5 + i % 6 * 4, -10.5 + math.floor(i / 6) * 5) own('wooden-chest', -14.5 + i, 6.5).insert{name = 'automation-science-pack', count = 50} end rec.keep_at = game.tick + 1000000 rcon.print(1)";
const CUT_PLAN: &str = "mod('jobs').cancel(rec) rec.keep_at, rec.own_view, storage.sources_seen = nil, nil, nil local a = mod('autopilot_keep').action(rec) rec.keep_at = game.tick + 1000000 \
    local takes, labs = 0, {} for _, st in ipairs(a and a.args.steps or {}) do if st.action == 'insert' then labs[#labs + 1] = st.x .. ',' .. st.y else takes = takes + 1 end end \
    if a then mod('jobs').start(rec, a.kind, a.args, {what = a.describe}) end rcon.print(helpers.table_to_json{steps = a and #a.args.steps or 0, takes = takes, labs = labs})";

async fn run(server: &Server, code: &str) -> R<String> {
    modl(server, &format!("{PRELUDE}{code}")).await
}

async fn idle(server: &Server) -> R<()> {
    let from = tick(server).await?;
    wait_ticks(server, 30).await?;
    while run(server, "rcon.print(rec.job and 1 or 0)").await?.trim() != "0" {
        check!(
            T,
            tick(server).await? < from + 3600,
            "feed: the trip doesn't end"
        );
        wait_ticks(server, 60).await?;
    }
    Ok(())
}

pub(super) async fn cases(server: &Server) -> R<()> {
    run(server, WIPE).await?;
    let tolerant = run(server, TAKE).await?;
    idle(server).await?;
    let take = modj(server, &format!("{PRELUDE}{LOOK}")).await?;
    let mut tries = 0;
    for _ in 0..3 {
        tries += int(&serde_json::json!(
            run(server, UNBROUGHT)
                .await?
                .trim()
                .parse::<i64>()
                .unwrap_or(0)
        ));
        idle(server).await?;
    }
    let unbrought = modj(server, &format!("{PRELUDE}{LOOK}")).await?;
    run(server, OLD).await?;
    idle(server).await?;
    let old = modj(server, &format!("{PRELUDE}{LOOK}")).await?;
    run(server, WIPE).await?;
    run(server, CUT).await?;
    let order = server
        .game("keep-app")
        .tool(
            "memory",
            serde_json::json!({"action": "order", "keep": "labs", "x": 0, "y": 0, "radius": 30}),
        )
        .await?;
    check!(T, order.ok, "feed: the order: {}", order.error);
    let first = modj(server, &format!("{PRELUDE}{CUT_PLAN}")).await?;
    idle(server).await?;
    let second = modj(server, &format!("{PRELUDE}{CUT_PLAN}")).await?;
    idle(server).await?;
    let gone = server
        .game("keep-app")
        .tool(
            "memory",
            serde_json::json!({"action": "forget", "id": order.result["id"]}),
        )
        .await?;
    check!(T, gone.ok, "feed: revoked: {}", gone.error);
    println!(
        "  an empty chest in front: {take}\n  a stop whose item wasn't brought: {unbrought}\n  0.2.80's fuel round: {old}\n  12 labs and 12 chests: {first}, then {second}"
    );
    check!(
        T,
        tolerant.trim() == "true"
            && int(&take["a"]) == 0
            && int(&take["b"]) == 0
            && int(&take["held"]) == 20,
        "a take that finds nothing ends the trip: {take}"
    );
    check!(
        T,
        tries == 3 && unbrought["rests"] == false,
        "a stop whose item wasn't brought isn't counted: {tries} trips, {unbrought}"
    );
    check!(
        T,
        int(&old["a"]) == 0 && int(&old["b"]) == 5 && old["busy"] == false,
        "a fuel round saved by 0.2.80 goes on past the furnace that refuses: {old}"
    );
    let labs = |v: &serde_json::Value| v["labs"].as_array().cloned().unwrap_or_default();
    let (one, two) = (labs(&first), labs(&second));
    check!(
        T,
        int(&first["steps"]) == 20 && int(&first["takes"]) == 12 && one.len() == 8,
        "one job's length: the takes are kept and the stops fill what is left: {first}"
    );
    check!(
        T,
        two.len() == 4 && two.iter().all(|l| !one.contains(l)),
        "the next trip goes to the labs left over: {second}"
    );
    Ok(())
}
