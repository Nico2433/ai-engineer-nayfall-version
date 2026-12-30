//! A part a player takes out of a belt line or a farm the engineer built (knowledge/parts.lua): it stays out and is said; asked
//! for again, or put back by hand, the goal goes on. A script raises no mined event: `parts.taken` is called as control.lua's
//! handler does, then the entity goes.
use super::belt::BeltOpts;
use super::{lua_json, modlua, s, sleep_ms};
use crate::planets::World;
use crate::suites::util::{num, tpl};
use crate::{R, check};
use serde_json::Value;

/// The goal, what stands at the taken spot, and whether its removal was said.
const LOOK: &str = r#"local g = mod('goals').get(0, "@id@") local t = storage.t_taken local s = game.surfaces[g.surface] local said = 0 for _, ev in ipairs(storage.events or {}) do if ev.kind == "goal_blocked" and ev.data.goal == g.id and tostring(ev.data.result):find("PART_REMOVED", 1, true) then said = said + 1 end end rcon.print(helpers.table_to_json({status = g.status, there = s.count_entities_filtered{name = t.name, position = t.position, radius = 0.4}, said = said, tick = game.tick}))"#;

/// Takes the entity `@pick@` of the goal (an expression over `g` and `s`) as a player would; the engineer is given its item, and the
/// line's parts are due to be looked at again at once (every ten minutes otherwise).
const TAKE: &str = r#"local g = mod('goals').get(0, "@id@") local s = game.surfaces[g.surface] local x = @pick@ local unit = x.unit_number local bound = storage.parts.units[unit] ~= nil g.parts_checked = nil storage.t_taken = {name = x.name, position = x.position, direction = x.direction} mod('parts').taken(unit) x.destroy() mod('goals').parts_watch() storage.engineers[0].entity.insert{name = storage.t_taken.name, count = 1} rcon.print(helpers.table_to_json({bound = bound, status = g.status}))"#;

async fn look(world: &World<'_>, id: &str) -> R<Value> {
    lua_json(world, &(modlua("") + &tpl(LOOK, &[("id", &id)]))).await
}

/// Looks until `done`, at most `minutes` of the game's time; the last look.
async fn until(world: &World<'_>, id: &str, minutes: f64, done: fn(&Value) -> bool) -> R<Value> {
    let from = num(&look(world, id).await?["tick"]);
    loop {
        let now = look(world, id).await?;
        if done(&now) || num(&now["tick"]) - from > minutes * 3600.0 {
            return Ok(now);
        }
        sleep_ms(500).await;
    }
}

async fn take(case: &str, world: &World<'_>, id: &str, pick: &str) -> R<Value> {
    let took = lua_json(
        world,
        &(modlua("") + &tpl(TAKE, &[("id", &id), ("pick", &pick)])),
    )
    .await?;
    check!(
        case,
        took["bound"] == true,
        "what was built is the goal's part ({took})"
    );
    Ok(took)
}

/// One drill of a belt line (where the run asks for it): the others go on, it isn't put back, and a resume has it built again.
pub(super) async fn belt(opts: &BeltOpts, world: &World<'_>, created: &Value) -> R<()> {
    const CASE: &str = "planet-goals/belt-taken";
    if !opts.taken {
        return Ok(());
    }
    let id = &s(&created["id"]);
    let drill = r#"s.find_entities_filtered{type = "mining-drill", position = g.block.belt.drills[1], radius = 0.5}[1]"#;
    take(CASE, world, id, drill).await?;
    let out = until(world, id, 2.0, |_| false).await?;
    check!(
        CASE,
        out["there"] == 0 && out["status"] == "COMPLETE" && out["said"] == 1,
        "the drill taken out stays out, said once, the line goes on ({out})"
    );
    world
        .game
        .tool("goal", serde_json::json!({"action": "resume", "id": id}))
        .await?;
    let back = until(world, id, 4.0, |v| v["there"] == 1).await?;
    check!(
        CASE,
        back["there"] == 1,
        "resumed, the drill is built again ({back})"
    );
    println!("  a drill taken out: {out}; resumed: {back}");
    Ok(())
}

/// The farm run's later checks, after what was measured: the empty farm, then (last: it leaves a goal_blocked of its own, which
/// the empty farm counts) the tower taken out.
pub(super) async fn farm_runs(world: &World<'_>, measured: String) -> R<String> {
    let empty = super::empty_farm::check(world).await?;
    farm(world).await?;
    Ok(format!("{measured}; {empty}"))
}

/// The farm's tower: the goal pauses and nothing is built in its place; put back by hand, it goes on.
async fn farm(world: &World<'_>) -> R<()> {
    const CASE: &str = "planet-goals/farm-taken";
    let id = s(&lua_json(
        world,
        &(modlua("")
            + r#"for _, g in pairs(storage.goals[0].list) do if g.farm and g.status ~= "CANCELLED" then rcon.print(helpers.table_to_json({id = g.id})) end end"#),
    )
    .await?["id"]);
    let tower = r#"s.find_entities_filtered{type = "agricultural-tower"}[1]"#;
    let took = take(CASE, world, &id, tower).await?;
    check!(
        CASE,
        took["status"] == "PAUSED_BY_OWNER",
        "nothing comes of it: {took}"
    );
    let out = until(world, &id, 2.0, |_| false).await?;
    check!(
        CASE,
        out["there"] == 0 && out["status"] == "PAUSED_BY_OWNER" && out["said"] == 1,
        "no tower is built in its place, said once ({out})"
    );
    world
        .lua(&(modlua("")
            + r#"local t = storage.t_taken local g = storage.goals[0].list mod('parts').built(game.surfaces[storage.engineers[0].entity.surface.name].create_entity{name = t.name, position = t.position, direction = t.direction, force = "player"}) rcon.print(1)"#))
        .await?;
    let back = until(world, &id, 2.0, |v| v["status"] != "PAUSED_BY_OWNER").await?;
    check!(
        CASE,
        back["there"] == 1 && back["status"] != "PAUSED_BY_OWNER" && back["status"] != "BLOCKED",
        "the tower put back by hand, the farm goes on ({back})"
    );
    println!("  the tower taken out: {out}; put back: {back}");
    Ok(())
}
