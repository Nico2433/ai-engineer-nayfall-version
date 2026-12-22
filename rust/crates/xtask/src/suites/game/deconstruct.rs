//! The `deconstruct` tool in the game suite: chests of the force marked for its robots, a tree only when asked for, a cancel clears the marks.
use super::Ctx;
use super::tools::{done, parsed};
use crate::suites::util::text;
use crate::{R, check, check_eq};
use serde_json::json;

/// How many entities of `kind` in the test square are marked.
async fn marked(c: &Ctx<'_>, kind: &str) -> R<i64> {
    let lua = format!(
        r#"local n=0 for _,o in pairs(game.surfaces[1].find_entities_filtered{{type="{kind}",area={{{{200,200}},{{216,216}}}}}}) do if o.to_be_deconstructed() then n=n+1 end end rcon.print(n)"#
    );
    Ok(c.lua(&lua).await?.trim().parse::<i64>().unwrap_or(-1))
}

/// Two chests and a tree marked, as the owner's force: `clear` walks to each, mines it and the items come to the inventory; then with
/// construction robots covering the marks it starts nothing and says so, and `by_hand` still does it.
async fn clear(c: &Ctx<'_>, case: &str, area: &serde_json::Value) -> R<()> {
    let remark = r###"local s=game.surfaces[1] for _,o in pairs(s.find_entities_filtered{area={{200,200},{216,216}}}) do if o.type~="character" then o.destroy() end end
for i=0,1 do s.create_entity{name="wooden-chest",position={203.5+i*2,208.5},force="player"} end
s.create_entity{name="tree-01",position={210.5,208.5}}
local e=game.surfaces[1].find_entities_filtered{type="character"}[1] e.teleport({208,212}) rcon.print(1)"###;
    let left = r###"rcon.print(game.surfaces[1].count_entities_filtered{area={{200,200},{216,216}},type={"container","tree"}})"###;
    c.lua(remark).await?;
    c.tool("deconstruct", json!({"area":area,"trees":true}))
        .await?;
    let started = c
        .tool("deconstruct", json!({"action":"clear","area":area}))
        .await?;
    check!(
        case,
        started["started"].is_string(),
        "clear starts a job: {started}"
    );
    let r = match done(c, case, 60_000).await {
        Ok(r) => r,
        Err(err) => {
            let state = c.modlua(r###"local rec=storage.engineers[0] local j=rec.job local cur=j and j.current local e=rec.entity rcon.print(serpent.line({job=j and j.describe, kind=j and j.kind, cur=cur and {name=cur.name, since=cur.since, walk=cur.walk and {path=cur.walk.path and #cur.walk.path, req=cur.walk.request, nopath=cur.walk.no_path, r=cur.walk.radius, stuck=cur.walk.stuck}}, pos=e.position, reach=e.resource_reach_distance, log=storage.job_log, mining=e.mining_state}))"###).await?;
            return Err(format!("{err}: {state}").into());
        }
    };
    check_eq!(
        case,
        r["data"]["result"]["total"],
        json!(3),
        "all three taken down: {r}"
    );
    check_eq!(
        case,
        c.lua(left).await?.trim(),
        "0",
        "nothing is left standing"
    );
    check!(
        case,
        !r["data"]["result"]["got"]
            .as_array()
            .is_none_or(|g| g.is_empty()),
        "the items came to the inventory: {r}"
    );

    c.lua(remark).await?;
    // Robots on the marks (they launch within a tick, so none are free any more): nothing starts, the note says the robots do it.
    c.lua(r###"local s=game.surfaces[1] local p=s.create_entity{name="roboport",position={208,222},force="player"} p.get_inventory(defines.inventory.roboport_robot).insert{name="construction-robot",count=2}
local pole=s.create_entity{name="small-electric-pole",position={210.5,220.5},force="player"} local gen=s.create_entity{name="electric-energy-interface",position={212.5,220.5},force="player"} gen.power_production=1e6 gen.electric_buffer_size=1e9 gen.energy=1e9 rcon.print(1)"###).await?;
    c.tool("deconstruct", json!({"area":area,"trees":true}))
        .await?;
    let robots = c
        .tool("deconstruct", json!({"action":"clear","area":area}))
        .await?;
    check!(
        case,
        robots["started"] == json!(false) && text(&robots["note"]).contains("robots"),
        "robots cover it: nothing starts, it says so: {robots}"
    );
    // The roboport and its robots gone, the marks made again: `by_hand` does it by hand.
    c.lua(r###"local s=game.surfaces[1] for _,o in pairs(s.find_entities_filtered{name={"roboport","small-electric-pole","electric-energy-interface","construction-robot"}}) do o.destroy() end rcon.print(1)"###).await?;
    c.lua(remark).await?;
    c.tool("deconstruct", json!({"area":area,"trees":true}))
        .await?;
    let hand = c
        .tool(
            "deconstruct",
            json!({"action":"clear","area":area,"by_hand":true}),
        )
        .await?;
    check!(
        case,
        hand["started"].is_string(),
        "by_hand starts the job: {hand}"
    );
    let r = done(c, case, 180_000).await?;
    check_eq!(
        case,
        r["data"]["result"]["total"],
        json!(3),
        "by hand when asked: {r}"
    );
    Ok(())
}

pub async fn run(c: &Ctx<'_>) -> R<()> {
    let case = "game/deconstruct";
    println!("[{case}] start");
    // Clean ground far from the other cases, three chests of the force and one tree.
    let made = parsed(
        &c.modlua(
            r###"local s=game.surfaces[1] for _,o in pairs(s.find_entities_filtered{area={{200,200},{216,216}}}) do if o.type~="character" then o.destroy() end end
local t={} for x=200,216 do for y=200,216 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t)
for i=0,2 do s.create_entity{name="wooden-chest",position={203.5+i*2,208.5},force="player"} end
s.create_entity{name="tree-01",position={210.5,208.5}}
rcon.print(helpers.table_to_json({trees=s.count_entities_filtered{type="tree",area={{200,200},{216,216}}}}))"###,
        )
        .await?,
    )?;
    check_eq!(
        case,
        made["trees"],
        json!(1),
        "one tree to test with: {made}"
    );
    let area = json!({"x1":200,"y1":200,"x2":216,"y2":216});

    let r = c.tool("deconstruct", json!({"area":area})).await?;
    check_eq!(case, r["total"], json!(3), "the chests are marked: {r}");
    check_eq!(
        case,
        r["by_name"][0]["name"],
        json!("wooden-chest"),
        "counted by name: {r}"
    );
    check_eq!(
        case,
        marked(c, "container").await?,
        3,
        "the chests are to be deconstructed"
    );
    check_eq!(case, marked(c, "tree").await?, 0, "the tree is left alone");

    let r = c
        .tool("deconstruct", json!({"area":area,"trees":true}))
        .await?;
    check_eq!(case, r["total"], json!(1), "only the tree is new: {r}");
    check_eq!(
        case,
        r["already_marked"],
        json!(3),
        "the chests were marked: {r}"
    );
    check_eq!(
        case,
        marked(c, "tree").await?,
        1,
        "the tree is marked when asked"
    );

    let r = c
        .tool(
            "deconstruct",
            json!({"action":"cancel","area":area,"trees":true}),
        )
        .await?;
    check_eq!(case, r["total"], json!(4), "four marks cancelled: {r}");
    check!(
        case,
        marked(c, "container").await? == 0 && marked(c, "tree").await? == 0,
        "nothing is marked any more: {r}"
    );

    println!("[{case}] marks ok, clearing");
    clear(c, case, &area).await?;
    println!("[{case}] clear ok");

    let wide = c
        .tool(
            "deconstruct",
            json!({"area":{"x1":0,"y1":0,"x2":500,"y2":10}}),
        )
        .await;
    check!(
        case,
        wide.is_err() || wide.unwrap().to_string().contains("200"),
        "an area over 200 tiles is refused"
    );
    Ok(())
}
