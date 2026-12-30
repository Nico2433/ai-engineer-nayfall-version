//! The one hand-crafting queue (crew/crafts.lua) with a second engineer, id 880, whose inventory each case sets anew: who goes first,
//! what an interruption keeps, when `crafting_done` is told, and a queue from before the orders.
use super::Ctx;
use crate::suites::util::modj;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

/// Defines `rec`, `e`, `C` (the queue) and helpers for a case's Lua.
const HEAD: &str = r##"local C = mod("crafts") local rec = storage.engineers[880] local e = rec.entity
local inv = e.get_main_inventory()
local function reset(items) C.cancel(rec, "all") rec.crafts, rec.crafting = nil, false rec.queued = nil inv.clear()
  e.get_inventory(defines.inventory.character_armor).clear() e.get_inventory(defines.inventory.character_armor).insert{name = "heavy-armor"}
  for _, x in ipairs(e.surface.find_entities_filtered{type = "item-entity", position = e.position, radius = 40}) do x.destroy() end
  e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear()
  for n, c in pairs(items) do e.insert{name = n, count = c} end
  e.character_crafting_speed_modifier = 0 storage.events = {} end
local function order(recipe, count, by, quiet) local id, n = C.order(rec, {recipe = recipe, count = count, by = by, quiet = quiet}) return id, n end
local function state() local q, told, done = {}, 0, {}
  for _, x in ipairs(e.crafting_queue or {}) do if not x.prerequisite then q[#q + 1] = x.recipe .. ":" .. x.count end end
  for _, o in ipairs(rec.crafts and rec.crafts.list or {}) do done[#done + 1] = o.by .. ":" .. o.recipe .. ":" .. o.count end
  for _, ev in ipairs(storage.events or {}) do if ev.engineer == 880 and ev.kind == "crafting_done" then told = told + 1 end end
  local ground = 0 for _, x in ipairs(e.surface.find_entities_filtered{type = "item-entity", position = e.position, radius = 40}) do ground = ground + x.stack.count end
  local armor = e.get_inventory(defines.inventory.character_armor)[1]
  return {running = q, waiting = done, by = rec.crafts and rec.crafts.now and rec.crafts.now.by or "", busy = C.busy(rec), crafting = rec.crafting and true or false, told = told, ground = ground,
    gears = e.get_item_count("iron-gear-wheel"), mags = e.get_item_count("firearm-magazine"), plates = e.get_item_count("iron-plate"),
    chests = e.get_item_count("iron-chest"), armor = armor.valid_for_read and armor.name or "", credited = storage.test_credit or 0} end
local function out() rcon.print(helpers.table_to_json(state())) end "##;

async fn run_lua(c: &Ctx<'_>, code: &str) -> R<Value> {
    modj(c.server, &format!("{HEAD}{code}").replace('\n', " ")).await
}

/// Waits for `ready` over the case's state.
async fn until(c: &Ctx<'_>, what: &str, ready: impl Fn(&Value) -> bool) -> R<Value> {
    c.server
        .until(what, 60.0, async || {
            let s = run_lua(c, "out()").await?;
            Ok(ready(&s).then_some(s))
        })
        .await
}

fn idle(s: &Value) -> bool {
    s["busy"] == json!(false)
}

/// Lua lists serialize as `{}` when empty.
fn empty(v: &Value) -> bool {
    v.as_array().is_none_or(Vec::is_empty) && v.as_object().is_none_or(|o| o.is_empty())
}

pub async fn run(c: &Ctx<'_>) -> R<()> {
    c.modlua(
        &r##"local E = mod("engineer") local rec = E.create(88, game.surfaces[1], game.forces.player, {x = 30, y = 30}, {1, 1, 1}, "Crafting test", 880)
rec.kit_given = true local T = mod("triggers") storage.test_credit = 0
local orig = T.update T.test_orig = orig T.update = function(r, now)
  if r.id == 880 then local done = (r.queued and r.queued["iron-gear-wheel"] or 0) - (now["iron-gear-wheel"] or 0)
    if done > 0 then storage.test_credit = storage.test_credit + done end end
  orig(r, now) end rcon.print(1)"##
            .replace('\n', " "),
    )
    .await?;
    urgent_goes_first(c).await?;
    no_room_no_interruption(c).await?;
    request_before_waiting(c).await?;
    told_once_and_own_order(c).await?;
    armor_during_a_long_craft(c).await?;
    queue_from_before(c).await?;
    set_aside_for_a_build(c).await?;
    enough_packs_to_stop_feeding(c).await?;
    c.modlua(
        r##"local T = mod("triggers") T.update, T.test_orig = T.test_orig, nil storage.test_credit = nil local rec = storage.engineers[880] rec.entity.destroy() storage.engineers[880] = nil rcon.print(1)"##,
    )
    .await?;
    Ok(())
}

/// Turret ammo with every plate inside a long craft: the craft is taken off, the ammo made, the craft ends with its full count.
async fn urgent_goes_first(c: &Ctx<'_>) -> R<()> {
    let case = "game/crafting-urgent";
    run_lua(
        c,
        r#"reset({["iron-plate"] = 1012}) storage.test_credit = 0 order("iron-gear-wheel", 500, "request") out()"#,
    )
    .await?;
    until(c, "a few gears", |s| s["gears"].as_i64() >= Some(3)).await?;
    // (In one command: nothing finishes between the order and the look.)
    let s = run_lua(
        c,
        r#"local n = mod("defense_ammo").craft(rec, "firearm-magazine", 3, true) local s = state() s.started = n rcon.print(helpers.table_to_json(s))"#,
    )
    .await?;
    check_eq!(
        case,
        s["started"],
        json!(3),
        "the magazines start at once: {s}"
    );
    check_eq!(case, s["by"], json!("upkeep"), "ammo runs: {s}");
    check_eq!(case, s["running"], json!(["firearm-magazine:3"]), "{s}");
    check!(
        case,
        s["waiting"][0]
            .as_str()
            .is_some_and(|w| w.starts_with("request:iron-gear-wheel:")),
        "the long craft waits: {s}"
    );
    check_eq!(case, s["ground"], json!(0), "nothing spilled: {s}");
    run_lua(c, "e.character_crafting_speed_modifier = 200 out()").await?;
    let s = until(c, "both crafts done", idle).await?;
    check!(
        case,
        s["gears"] == json!(500) && s["mags"] == json!(3) && s["plates"] == json!(0),
        "full counts, nothing lost: {s}"
    );
    check_eq!(
        case,
        s["credited"],
        json!(500),
        "each gear counted once for research: {s}"
    );
    check_eq!(case, s["told"], json!(1), "told once: {s}");
    Ok(())
}

/// With no room for what a cancel would give back, the urgent order waits instead: the game would spill the ingredients.
async fn no_room_no_interruption(c: &Ctx<'_>) -> R<()> {
    let case = "game/crafting-no-room";
    let s = run_lua(
        c,
        r#"reset({["iron-plate"] = 112}) order("iron-gear-wheel", 50, "request", true)
for i = 1, #inv do if not inv[i].valid_for_read then inv[i].set_stack{name = "stone", count = 50} end end
order("firearm-magazine", 3, "upkeep", true) out()"#,
    )
    .await?;
    check_eq!(case, s["by"], json!("request"), "not interrupted: {s}");
    check_eq!(
        case,
        s["waiting"],
        json!(["upkeep:firearm-magazine:3"]),
        "{s}"
    );
    check_eq!(case, s["ground"], json!(0), "nothing spilled: {s}");
    run_lua(
        c,
        r#"inv.remove{name = "stone", count = 500} e.character_crafting_speed_modifier = 200 out()"#,
    )
    .await?;
    let s = until(c, "both crafts done", idle).await?;
    check!(
        case,
        s["gears"] == json!(50)
            && s["mags"] == json!(3)
            && s["plates"] == json!(0)
            && s["ground"] == json!(0),
        "everything made, nothing lost: {s}"
    );
    Ok(())
}

/// A request goes before orders already waiting and doesn't interrupt what runs; the same order is topped up; stop empties all.
async fn request_before_waiting(c: &Ctx<'_>) -> R<()> {
    let case = "game/crafting-priority";
    let s = run_lua(
        c,
        r#"reset({["iron-plate"] = 400}) order("iron-gear-wheel", 40, "autopilot", true) order("iron-chest", 1, "kit", true)
order("iron-chest", 2, "kit", true) order("iron-gear-wheel", 2, "autopilot", true) local waiting = state().crafting
order("iron-chest", 1, "request") local s = state() s.before = waiting rcon.print(helpers.table_to_json(s))"#,
    )
    .await?;
    check!(
        case,
        s["before"] == json!(false) && s["crafting"] == json!(true),
        "a waiting background order doesn't count as crafting, a request does: {s}"
    );
    check_eq!(case, s["running"], json!(["iron-gear-wheel:40"]), "{s}");
    check_eq!(
        case,
        s["waiting"],
        json!([
            "kit:iron-chest:3",
            "autopilot:iron-gear-wheel:2",
            "request:iron-chest:1"
        ]),
        "topped up, not doubled: {s}"
    );
    run_lua(c, "e.character_crafting_speed_modifier = 4 out()").await?;
    // (The request takes a few ticks: a slow poll may find it done, and the autopilot's gears after it, with the kit's order running.
    // Done is told; dropped or passed over isn't.)
    let s = until(c, "the next order", |s| s["by"] != json!("autopilot")).await?;
    check!(
        case,
        s["by"] == json!("request")
            || (!s["waiting"].to_string().contains("request:") && s["told"] == json!(1)),
        "request is next: {s}"
    );
    let s = run_lua(c, r#"C.stop(rec) out()"#).await?;
    check!(
        case,
        idle(&s) && empty(&s["waiting"]) && s["ground"] == json!(0),
        "stop empties both: {s}"
    );
    let s = run_lua(
        c,
        r#"local _, n = order("iron-chest", 1, "kit", true) local s = state() s.kit = n rcon.print(helpers.table_to_json(s))"#,
    )
    .await?;
    check_eq!(case, s["kit"], json!(0), "held after stop: {s}");
    Ok(())
}

/// `crafting_done` comes when the last order that isn't quiet ends, with quiet ones still waiting; a job waits for its own order.
async fn told_once_and_own_order(c: &Ctx<'_>) -> R<()> {
    let case = "game/crafting-told";
    let s = run_lua(
        c,
        r#"reset({["iron-plate"] = 1000}) storage.test_job = mod("jobs").kinds.craft.start(rec, {recipe = "iron-chest", count = 1})
order("iron-gear-wheel", 2, "request") order("iron-gear-wheel", 400, "autopilot", true) out()"#,
    )
    .await?;
    check_eq!(case, s["told"], json!(0), "{s}");
    run_lua(c, "e.character_crafting_speed_modifier = 3 out()").await?;
    let s = until(c, "the telling", |s| s["told"] != json!(0)).await?;
    check!(
        case,
        s["told"] == json!(1) && s["busy"] == json!(true) && s["by"] == json!("autopilot"),
        "told while the quiet craft still runs: {s}"
    );
    let s = run_lua(
        c,
        r#"local r = mod("jobs").kinds.craft.tick(rec, storage.test_job) storage.test_job = nil local s = state() s.done = r ~= nil rcon.print(helpers.table_to_json(s))"#,
    )
    .await?;
    check!(
        case,
        s["done"] == json!(true) && s["busy"] == json!(true),
        "the job's own order is done while another runs: {s}"
    );
    run_lua(c, "e.character_crafting_speed_modifier = 200 out()").await?;
    let s = until(c, "the rest", idle).await?;
    check_eq!(case, s["told"], json!(1), "once: {s}");
    Ok(())
}

/// Armor doesn't wait for a long craft where its plates are spare: self-care's craft goes first, and the order loses none of its own.
async fn armor_during_a_long_craft(c: &Ctx<'_>) -> R<()> {
    let case = "game/crafting-care";
    run_lua(
        c,
        r#"reset({["iron-plate"] = 1080}) order("iron-gear-wheel", 520, "request", true)
e.get_inventory(defines.inventory.character_armor).clear() out()"#,
    )
    .await?;
    let s = until(c, "the armor order", |s| {
        s["by"] == json!("care") || s["armor"] != json!("")
    })
    .await?;
    check_eq!(case, s["ground"], json!(0), "nothing spilled: {s}");
    run_lua(c, "e.character_crafting_speed_modifier = 100 out()").await?;
    let s = until(c, "the armor worn", |s| s["armor"] != json!("") && idle(s)).await?;
    check!(
        case,
        s["armor"] == json!("light-armor") && s["gears"] == json!(520),
        "armor worn, every gear asked for made: {s}"
    );
    Ok(())
}

/// A save from before the orders: the running queue is taken as a request and told at its end.
async fn queue_from_before(c: &Ctx<'_>) -> R<()> {
    let case = "game/crafting-old-save";
    run_lua(
        c,
        r#"reset({["iron-plate"] = 40}) e.begin_crafting{recipe = "iron-gear-wheel", count = 20} rec.crafting = true out()"#,
    )
    .await?;
    let s = until(c, "the queue taken over", |s| s["by"] == json!("request")).await?;
    check_eq!(case, s["told"], json!(0), "{s}");
    run_lua(c, "e.character_crafting_speed_modifier = 200 out()").await?;
    let s = until(c, "done", idle).await?;
    let s = if s["told"] == json!(0) {
        until(c, "the telling", |s| s["told"] != json!(0)).await?
    } else {
        s
    };
    check!(
        case,
        s["gears"] == json!(20) && s["told"] == json!(1),
        "{s}"
    );
    Ok(())
}

/// What a build's list will craft from is set aside while it is gathered: an automatic craft takes only the spare, the build's own
/// and upkeep's don't care, a hold nothing is added to ends, and the list all at hand lets go. A craft whose part isn't carried is only
/// refused when that part would be made of what is set aside.
async fn set_aside_for_a_build(c: &Ctx<'_>) -> R<()> {
    let case = "game/crafting-set-aside";
    // (A burner drill from 7 plates and 10 stone: 5 of the stone go into its furnace.)
    let s = run_lua(
        c,
        r#"reset({["iron-plate"] = 7, stone = 10}) local own, nested
local drill, chest = {{"burner-mining-drill", 1}}, {{"wooden-chest", 1}}
local gather = C.for_builds(function() return nil, "mining", true end)
local out = {}
local function look(k) out[k] = {stone = C.free(rec, "stone"), plates = C.free(rec, "iron-plate")} end
C.for_builds(function() return nil, "mining", true end)(rec, nil, {{"stone", 10}}, "p") look("plain")
gather(rec, nil, drill, "a") look("held")
out.kit = select(2, C.order(rec, {recipe = "iron-gear-wheel", count = 1, by = "kit"}))
C.for_builds(function() own = select(2, C.order(rec, {recipe = "stone-furnace", count = 1, by = "autopilot"}))
  C.for_builds(function() return nil, "", true end)(rec, nil, chest, "n") nested = rec.crafts.build.key return nil, "", true end)(rec, nil, drill, "a")
out.own, out.nested = own, nested
reset({["iron-plate"] = 7, stone = 10}) gather(rec, nil, drill, "a")
rec.crafts.build.till = game.tick look("ended") gather(rec, nil, drill, "a") look("given_up")
rec.crafts.build.till = game.tick - 3 * 3600 gather(rec, nil, drill, "a") look("again")
C.for_builds(function() return nil, nil, false end)(rec, nil, drill, "a") look("at_hand")
reset({["iron-plate"] = 7, stone = 10}) gather(rec, nil, drill, "a")
local inserter = {{"burner-inserter", 1}}
out.second = mod("words.init").say(select(2, gather(rec, nil, inserter, "b"))):find("set aside to build burner-mining-drill", 1, true) ~= nil
out.lone = mod("words.init").say(select(2, gather(rec, nil, {{"iron-gear-wheel", 1}}, "c"))):find("set aside", 1, true) ~= nil
out.holder = rec.crafts.build.key
rec.crafts.build.till = game.tick - 3600 gather(rec, nil, inserter, "b") out.turn = rec.crafts.build.key
reset({["iron-plate"] = 7, stone = 10})
C.for_builds(function() C.order(rec, {recipe = "iron-gear-wheel", count = 3, by = "autopilot"}) C.order(rec, {recipe = "stone-furnace", count = 1, by = "autopilot"})
  return nil, nil, false end)(rec, nil, drill, "a")
out.queued = rec.crafts.build ~= nil and C.free(rec, "stone") == 5
local function built(k, ask) reset({["iron-plate"] = 7, stone = 10}) gather(rec, nil, drill, "a") e.insert{name = "burner-mining-drill"} ask()
  gather(rec, nil, {{"burner-inserter", 1}}, "b") out[k] = rec.crafts.build.key end
built("asked_again", function() gather(rec, nil, drill, "a") end) built("not_asked", function() C.tick(rec) end)
local function other(plates) reset({["iron-plate"] = plates, stone = 10}) gather(rec, nil, drill, "a") return select(2, C.order(rec, {recipe = "burner-inserter", count = 1, by = "autopilot"})) end
out.part_made_of_spare, out.part_made_of_held = other(30), other(7)
reset({}) rcon.print(helpers.table_to_json(out))"#,
    )
    .await?;
    let (all, spare) = (
        json!({"stone":10,"plates":7}),
        json!({"stone":5,"plates":0}),
    );
    check_eq!(
        case,
        s,
        json!({"plain":all,"held":spare,"kit":0,"own":1,"nested":"burner-mining-drill","ended":all,"given_up":all,"again":spare,"at_hand":all,"second":true,"lone":true,"holder":"burner-mining-drill","turn":"burner-inserter","queued":true,"asked_again":"burner-inserter","not_asked":"burner-inserter","part_made_of_spare":1,"part_made_of_held":0}),
        "{s}"
    );
    Ok(())
}

/// The autopilot's own running goal for a science pack isn't hand fed past what the research under way needs, and ten minutes of the
/// labs' use; one the player asked for, or one still being proved, is.
async fn enough_packs_to_stop_feeding(c: &Ctx<'_>) -> R<()> {
    let case = "game/feeding-enough-packs";
    let s = run_lua(
        c,
        r#"reset({}) local cells = mod("production.cells") local s, f = e.surface, e.force
local queue, pre = {}, f.technologies["automation-science-pack"] local was, built = pre.researched, rec.built
for _, t in ipairs(f.research_queue) do queue[#queue + 1] = t.name end f.research_queue = {}
local lab = s.create_entity{name = "lab", position = {36, 30}, force = f} local box = s.create_entity{name = "iron-chest", position = {39, 30}, force = f}
rec.built = {[lab.unit_number] = lab, [box.unit_number] = box}
local goal = {origin = "AUTONOMOUS", status = "COMPLETE", item = "automation-science-pack"}
local function at(n) box.clear_items_inside() if n > 0 then box.insert{name = goal.item, count = n} end return cells.has_enough(rec, goal) end
local out = {under = at(19), floor = at(20)}
goal.origin = "PLAYER" out.asked = at(200) goal.origin, goal.status = "AUTONOMOUS", "ACTIVE" out.proving = at(200) goal.status = "COMPLETE"
local big, before, names = nil, {}, {} for name, t in pairs(f.technologies) do local x = t.research_unit_ingredients if not t.researched and #x == 1 and x[1].name == goal.item and t.research_unit_count > 36000 / t.research_unit_energy then names[#names + 1] = name end end
table.sort(names) big = f.technologies[names[1]] for name, t in pairs(big.prerequisites) do before[name] = t.researched t.researched = true end
f.research_queue = {big.name} local n = big.research_unit_count out.short, out.covered = at(n - 1), at(n)
f.research_queue = {} for name, done in pairs(before) do f.technologies[name].researched = done end f.research_queue = queue pre.researched = was rec.built = built lab.destroy() box.destroy()
local M, r = mod("milestones"), {requests = {}, told = {}}
local function ask(goal) return M.request(r, "import:x", {items = {"stone"}, count = 10, planets = {"nauvis"}, what = "stone (goal " .. goal .. ")"}) end
out.first, out.replanned = ask("g1"), ask("g2")
rcon.print(helpers.table_to_json(out))"#,
    )
    .await?;
    check_eq!(
        case,
        s,
        json!({"under":false,"floor":true,"asked":false,"proving":false,"short":false,"covered":true,"first":"new","replanned":false}),
        "{s}"
    );
    Ok(())
}
