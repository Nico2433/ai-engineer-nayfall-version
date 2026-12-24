//! The farm run's checks: its site search timed, then: with every plant gone and no seed anywhere it says so once and stands blocked,
//! and goes on once a seed is there.
use super::{lua_json, modlua, s, sleep_ms};
use crate::planets::World;
use crate::{R, check};
use serde_json::{Value, json};

const CASE: &str = "planet-goals/empty-farm";

// The farm goal as it stands; `said`: the goal_blocked events about it.
const LOOK: &str = r#"local g for _, x in pairs(storage.goals[0].list) do if x.farm and x.status ~= "CANCELLED" then g = x end end local kinds = {} for _, b in ipairs(g.blockers or {}) do kinds[#kinds + 1] = b.code end local said = 0 for _, ev in ipairs(storage.events or {}) do if ev.kind == "goal_blocked" and ev.data.goal == g.id then said = said + 1 end end rcon.print(helpers.table_to_json({id = g.id, status = g.status, reason = g.reason or "", kinds = table.concat(kinds, ","), said = said, growing = game.surfaces[g.surface].count_entities_filtered{type = "plant", area = g.farm.area}}))"#;

// Every plant, and every seed and fruit wherever it lies (an inserter's hand too): all that could start the farm again.
const EMPTY: &str = r#"local s = storage.engineers[0].entity.surface for _, p in pairs(s.find_entities_filtered{type = "plant"}) do p.destroy() end for _, x in pairs(s.find_entities_filtered{name = "item-on-ground"}) do if x.stack.name:find("yumako") then x.destroy() end end for _, x in pairs(s.find_entities_filtered{force = {"player", "neutral"}}) do if x.type == "inserter" and x.held_stack.valid_for_read and x.held_stack.name:find("yumako") then x.held_stack.clear() end for i = 1, x.get_max_inventory_index() do local inv = x.get_inventory(i) for _, n in ipairs({"yumako-seed", "yumako"}) do local k = inv and inv.get_item_count(n) or 0 if k > 0 then inv.remove{name = n, count = k} end end end end storage.sources_seen = {} rcon.print("emptied")"#;

pub(super) async fn check(world: &World<'_>) -> R<String> {
    Ok(format!(
        "{}; {}",
        timed(world).await?,
        emptied(world).await?
    ))
}

async fn timed(world: &World<'_>) -> R<String> {
    let timed = world
        .lua(
            &(modlua(r#"M.F = mod('farm') M.A = mod('autopilot') M.C = mod('cells')"#)
                + concat!(
                    r#"local rec = storage.engineers[0] local goal for _, x in pairs(storage.goals[0].list) do if x.farm then goal = x end end "#,
                    r#"local p = helpers.create_profiler() local s, why = M.F.find_site(rec, goal, M.A.H, M.C) p.stop() "#,
                    r#"rcon.print({"", "site search: ", p, " (", s and ("found " .. s.cells .. " cells") or tostring(why), ")"})"#,
                )),
        )
        .await?;
    println!("  {timed}");
    Ok(timed)
}

async fn emptied(world: &World<'_>) -> R<String> {
    let look = async || lua_json(world, &(modlua("") + LOOK)).await;
    // (The game is at the suite's speed: half a second is some ten game seconds.)
    let until = async |done: fn(&Value) -> bool| -> R<Value> {
        let mut now = look().await?;
        for _ in 0..120 {
            if done(&now) {
                break;
            }
            sleep_ms(500).await;
            now = look().await?;
        }
        Ok(now)
    };
    world.lua(&(modlua("") + EMPTY)).await?;
    let out = until(|g| g["status"] == "BLOCKED").await?;
    let reason = s(&out["reason"]);
    check!(
        CASE,
        out["status"] == "BLOCKED" && out["kinds"] == "NO_SEED",
        "the empty farm is blocked for want of a seed ({out})"
    );
    check!(
        CASE,
        reason.contains("yumako-seed") && reason.contains("yumako-tree"),
        "it names the seed and the plant ({reason})"
    );
    // (Past a re-planning pass, five game minutes.)
    sleep_ms(20_000).await;
    let later = look().await?;
    check!(
        CASE,
        later["status"] == "BLOCKED" && later["said"] == 1,
        "said once, and it stays so ({later})"
    );
    let again = world
        .game
        .tool("goal", json!({"item": "yumako", "per_minute": 10}))
        .await?
        .result;
    check!(
        CASE,
        again["id"] == out["id"]
            && again["status"] == "BLOCKED"
            && again["already_planned"].is_null()
            && s(&again["reason"]) == reason,
        "asked again it answers the same ({again})"
    );
    world
        .lua(&(modlua("") + r#"storage.engineers[0].entity.insert{name = "yumako-seed", count = 10} rcon.print(1)"#))
        .await?;
    let back = until(|g| g["status"] != "BLOCKED" && g["growing"].as_u64() > Some(0)).await?;
    check!(
        CASE,
        back["status"] != "BLOCKED" && back["growing"].as_u64() > Some(0),
        "with a seed there it plants again ({back})"
    );
    Ok(format!("empty farm: {reason}; then {back}"))
}
