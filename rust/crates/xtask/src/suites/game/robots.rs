//! The engineer's own robots in the game suite: before a far walk it waits for its personal construction robots to dock (says so, and
//! starts only after), a short walk inside the roboport's radius doesn't wait, and a base roboport near it doesn't change that.
use super::Ctx;
use super::tools::parsed;
use crate::{R, check, check_match};
use serde_json::{Value, json};
use tokio::time::{Duration, Instant, sleep};

const CASE: &str = "game/robots";

/// The mod's longest wait for the robots, in ticks.
const ROBOT_WAIT: i64 = 15 * 60;

/// Where it stands, what the job says, and whether its robots are out (network totals), as JSON.
const STATE: &str = r###"local e=storage.engineers[0].entity local n=e.logistic_network local j=storage.engineers[0].job
rcon.print(helpers.table_to_json({x=e.position.x,doing=j and j.describe or "",out=n and n.all_construction_robots>n.available_construction_robots or false,
 robots=n and n.all_construction_robots or -1,cells=n and #n.cells or -1,tick=game.tick}))"###;

async fn state(c: &Ctx<'_>) -> R<Value> {
    parsed(&c.modlua(STATE).await?)
}

pub async fn run(c: &Ctx<'_>) -> R<()> {
    c.modlua(
        r###"local s=game.surfaces[1] local e=storage.engineers[0].entity
s.request_to_generate_chunks({300,240},6) s.force_generate_chunk_requests()
for _,o in pairs(s.find_entities_filtered{area={{230,230},{380,255}}}) do if o.type~="character" then o.destroy() end end
local t={} for x=230,380 do for y=230,255 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t)
storage.robots_from={x=e.position.x,y=e.position.y} e.teleport({240,240}) storage.engineers[0].job=nil
local arm=e.get_inventory(defines.inventory.character_armor)[1] arm.set_stack{name="power-armor"}
arm.grid.put{name="personal-roboport-equipment"} arm.grid.put{name="battery-equipment"} arm.grid.put{name="battery-equipment"}
e.insert{name="construction-robot",count=4} e.insert{name="wooden-chest",count=6}"###,
    )
    .await?;
    // The grid's energy comes a tick after the equipment is put in, and the cell with it: fill it up and look until it is there.
    let mut ready = String::new();
    for _ in 0..30 {
        ready = c
            .modlua(
                r###"local e=storage.engineers[0].entity local g=e.get_inventory(defines.inventory.character_armor)[1].grid
for _,q in ipairs(g.equipment) do q.energy=q.max_energy end
local n=e.logistic_network local ok=false if n then for _,c in ipairs(n.cells) do if c.mobile and c.owner==e then ok=true end end end
rcon.print(ok and "ok" or ("no cell: network "..tostring(n).." cell "..tostring(e.logistic_cell).." robots "..e.get_item_count("construction-robot")))"###,
            )
            .await?;
        if ready.trim() == "ok" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    check_match!(
        CASE,
        ready.trim(),
        "^ok$",
        "the armor gives it a personal roboport cell: {ready}"
    );

    // Ghosts inside the radius (about 10 tiles): its robots fly out, then the order to go 100 tiles.
    c.modlua(
        r###"local s=game.surfaces[1] for i=0,3 do s.create_entity{name="entity-ghost",inner_name="wooden-chest",position={247.5+i*2,236.5},force="player"} end"###,
    )
    .await?;
    let ordered = state(c).await?["tick"].as_i64().unwrap_or(0);
    c.tool("walk_to", json!({"x":340,"y":240})).await?;
    let mut waited = false;
    let mut started = Value::Null;
    for _ in 0..100 {
        let st = state(c).await?;
        if st["doing"]
            .as_str()
            .is_some_and(|d| d.contains("waiting for my robots"))
            && st["x"].as_f64().unwrap_or(0.0) < 242.0
        {
            waited = true;
        }
        if st["x"].as_f64().unwrap_or(0.0) > 244.0 {
            started = st;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    check!(
        CASE,
        waited,
        "it stood and said it waits for its robots while they were out"
    );
    check!(CASE, !started.is_null(), "the walk started in the end");
    // All docked when it walked, or the wait's cap had passed (jobs_walking.lua ROBOT_WAIT) and it went without them.
    let elapsed = started["tick"].as_i64().unwrap_or(0) - ordered;
    check!(
        CASE,
        started["out"] == json!(false) || elapsed >= ROBOT_WAIT,
        "it walked with its robots docked, or after the cap ({elapsed} ticks: {started})"
    );
    let chests = c
        .modlua(r###"rcon.print(game.surfaces[1].count_entities_filtered{name="wooden-chest",area={{240,230},{260,245}}})"###)
        .await?;
    check_match!(
        CASE,
        chests.trim(),
        "^4$",
        "its robots built the four ghosts before it went: {chests}"
    );
    c.tool("stop", json!({})).await?;

    // A short walk inside the radius, robots out again: no waiting.
    c.modlua(
        r###"local s=game.surfaces[1] local e=storage.engineers[0].entity e.teleport({240,240}) storage.engineers[0].job=nil
for i=0,3 do s.create_entity{name="entity-ghost",inner_name="wooden-chest",position={247.5+i*2,242.5},force="player"} end"###,
    )
    .await?;
    robots_out(c, "storage.engineers[0].entity", true).await?;
    c.tool("walk_to", json!({"x":244,"y":240})).await?;
    let st = state(c).await?;
    check!(
        CASE,
        !st["doing"]
            .as_str()
            .unwrap_or("")
            .contains("waiting for my robots"),
        "a short walk doesn't wait: {st}"
    );

    // A base roboport beside it, its robots out on the base's own work: they are not the engineer's to wait for.
    c.tool("stop", json!({})).await?;
    c.modlua(
        r###"local s=game.surfaces[1] local e=storage.engineers[0].entity e.teleport({240,240}) storage.engineers[0].job=nil
for _,o in pairs(s.find_entities_filtered{name="entity-ghost",area={{230,230},{260,250}}}) do o.destroy() end rcon.print(1)"###,
    )
    .await?;
    // (Its own robots are home first: what is out below is the base's.)
    robots_out(c, "storage.engineers[0].entity", false).await?;
    c.modlua(
        r###"local s=game.surfaces[1] local e=storage.engineers[0].entity
local rp=s.create_entity{name="roboport",position={236,246},force="player"} rp.insert{name="construction-robot",count=4} rp.energy=1e9
s.create_entity{name="electric-energy-interface",position={230,250},force="player"} s.create_entity{name="substation",position={232,247},force="player"}
s.create_entity{name="passive-provider-chest",position={233.5,243.5},force="player"}.insert{name="wooden-chest",count=20}
for i=0,7 do s.create_entity{name="entity-ghost",inner_name="wooden-chest",position={192.5,232.5+i*3},force="player"} end rcon.print(1)"###,
    )
    .await?;
    // (A personal network never joins a roboport's here, so the base's robots are read from the roboport's own.)
    robots_out(
        c,
        "game.surfaces[1].find_entities_filtered{name='roboport',position={236,246}}[1]",
        true,
    )
    .await?;
    c.tool("walk_to", json!({"x":340,"y":240})).await?;
    let mut moved = false;
    for _ in 0..20 {
        if state(c).await?["x"].as_f64().unwrap_or(0.0) > 243.0 {
            moved = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    check!(
        CASE,
        moved,
        "with the base's robots flying about it walks at once"
    );
    c.tool("stop", json!({})).await?;
    // Leave the world as found: the engineer where it was, no armor, robots or roboport.
    c.modlua(
        r###"local s=game.surfaces[1] local rec=storage.engineers[0] local e=rec.entity rec.job=nil
for _,o in pairs(s.find_entities_filtered{name={"roboport","entity-ghost","construction-robot","electric-energy-interface","substation","passive-provider-chest","wooden-chest"},area={{185,200},{380,255}}}) do o.destroy() end
e.get_inventory(defines.inventory.character_armor).clear() e.remove_item{name="construction-robot",count=100} e.remove_item{name="wooden-chest",count=100}
e.teleport(storage.robots_from) storage.robots_from=nil rcon.print(1)"###,
    )
    .await?;
    Ok(())
}

/// Waits until construction robots of the network of `who` (a Lua entity) are out (`out`) or all home.
async fn robots_out(c: &Ctx<'_>, who: &str, out: bool) -> R<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    let count = format!(
        "local n=({who}).logistic_network rcon.print(n and n.all_construction_robots-n.available_construction_robots or -1)"
    );
    loop {
        let n: i64 = c
            .modlua(&count)
            .await?
            .trim()
            .parse()
            .map_err(|e| format!("robots of {who}: {e}"))?;
        if n >= 0 && (n > 0) == out {
            return Ok(());
        }
        check!(
            CASE,
            Instant::now() < deadline,
            "robots out={out} of {who}: {n}"
        );
        sleep(Duration::from_millis(300)).await;
    }
}
