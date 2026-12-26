//! Machines bigger than the 3x3 a goal's column holds, with everything researched: on Fulgora the electromagnetic plant and the biolab,
//! on Nauvis (Space Age) the biter spawner.
use super::{parse, tool};
use crate::planets::World;
use crate::{R, check};
use serde_json::{Value, json};

const CASE: &str = "planets/big-machines";
const AI: &str = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force local s = e.surface ";

// The machine of the goal's build task for its own item, and its width.
async fn built_in(w: &World<'_>, id: &Value) -> R<Value> {
    parse(&w.lua(&format!(r##"{AI}for _, g in ipairs(storage.goals[0].list) do if g.id == {id} then for _, t in ipairs(g.tasks) do if t.kind == "BUILD" and t.target == g.item and t.machine then rcon.print(helpers.table_to_json({{machine = t.machine, width = prototypes.entity[t.machine].tile_width}})) return end end end end rcon.print("{{}}")"##)).await?)
}

async fn research_all(w: &World<'_>) -> R<()> {
    tool(w, "stop", json!({})).await?;
    w.lua(&format!("{AI}f.research_all_technologies() rcon.print(1)"))
        .await?;
    Ok(())
}

// Fulgora: a recipe two categories make goes to the one a column holds, and labs bigger than 3x3 chain.
pub(super) async fn check_fallback(w: &World<'_>) -> R<String> {
    research_all(w).await?;
    // A recipe whose first category is the 4x4 plant goes to the next machine that fits.
    let r = tool(w, "goal", json!({"item": "lightning-rod"})).await?;
    let id = r["result"]["id"].clone();
    let m = built_in(w, &id).await?;
    check!(
        CASE,
        m["width"].as_u64().is_some_and(|x| x <= 3),
        "lightning-rod goes into a machine a column holds ({m} {})",
        r["result"]["reason"]
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    // Two 5x5 labs one gap apart are a chain, and the next spot is as far again. (The biolab is Nauvis's alone, pressure 1000, and the
    // next spot is asked of the game's own build check: the surface is given Nauvis's pressure for this.)
    let chain = parse(&w.lua(&format!(r##"{AI}local C = mod("cells") local at = s.find_non_colliding_position("rocket-silo", {{e.position.x + 40, e.position.y}}, 200, 1, true) local x, y = math.floor(at.x) + 0.5, math.floor(at.y) + 0.5 for _, o in pairs(s.find_entities_filtered{{area = {{{{x - 4, y - 4}}, {{x + 20, y + 4}}}}}}) do if o.type ~= "character" then o.destroy() end end local labs = {{}} local pressure = s.get_property("pressure") s.set_property("pressure", 1000) for i = 0, 1 do labs[#labs + 1] = assert(s.create_entity{{name = "biolab", position = {{x + 6 * i, y}}, force = f}}) end local view = {{labs = labs, burner_labs = {{}}}} local tech = f.technologies["automation"] local chain = C.lab_chain(view, tech, labs[1]) local nxt = C.chain_spot(rec, view, tech, labs[1]) rcon.print(helpers.table_to_json({{edges = #chain.edges, gap = nxt and math.abs(nxt.x - labs[2].position.x) + math.abs(nxt.y - labs[2].position.y) or 0}})) for _, lab in ipairs(labs) do lab.destroy() end storage.lab_chains = nil s.set_property("pressure", pressure)"##)).await?)?;
    check!(
        CASE,
        chain["edges"] == 1 && chain["gap"] == 6,
        "5x5 labs chain ({chain})"
    );
    Ok(format!(
        "big machines: lightning-rod in {}, biolabs {chain}",
        m["machine"]
    ))
}

// Nauvis: only a bigger machine makes it.
pub(super) async fn check_only_big(w: &World<'_>) -> R<String> {
    research_all(w).await?;
    // Only a bigger one makes it: blocked, naming it and what can be done.
    let big = tool(w, "goal", json!({"item": "biter-egg"})).await?;
    let reason = big["result"]["reason"].as_str().unwrap_or("").to_string();
    check!(
        CASE,
        big["result"]["status"] == "BLOCKED"
            && reason.contains("captive-biter-spawner")
            && reason.contains("5x5")
            && reason.contains("by hand"),
        "biter-egg is blocked naming the machine, its size and what to do ({big})"
    );
    tool(
        w,
        "goal",
        json!({"action": "cancel", "id": big["result"]["id"]}),
    )
    .await?;
    Ok(format!("big machines: biter-egg: {reason}"))
}
