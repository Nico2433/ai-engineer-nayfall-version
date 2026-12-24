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
    c.tool(
        "deconstruct",
        json!({"area":area,"trees":true,"force":true}),
    )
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
    c.tool(
        "deconstruct",
        json!({"area":area,"trees":true,"force":true}),
    )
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
    c.tool(
        "deconstruct",
        json!({"area":area,"trees":true,"force":true}),
    )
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

/// The test square emptied, and what `lua` puts there (`s`, `e`: its surface and the engineer's body).
async fn square(c: &Ctx<'_>, lua: &str) -> R<()> {
    c.modlua(&format!(
        r#"local s=game.surfaces[1] for _,o in pairs(s.find_entities_filtered{{area={{{{200,200}},{{216,216}}}}}}) do if o.type~="character" then o.destroy() end end local rec=storage.engineers[0] local e=rec.entity e.teleport({{208,212}}) {lua}"#
    ))
    .await?;
    Ok(())
}

/// Which chests `mark` takes: the engineer's own empty one; not one with things in it, nor a chest with a role, unless they are
/// named or `force` is given. When a guest asked, their owner is told how much was marked.
async fn kept(c: &Ctx<'_>, case: &str, area: &serde_json::Value) -> R<()> {
    square(c, r#"for name, x in pairs({mine = 201.5, full = 203.5, stock = 213.5}) do local b = s.create_entity{name="wooden-chest",position={x,208.5},force="player"} mod("built").add(rec, b) if name=="full" then b.insert{name="iron-plate",count=5} end end"#).await?;
    c.tool(
        "memory",
        json!({"action":"chest","x":213.5,"y":208.5,"role":"storage"}),
    )
    .await?;
    c.modlua(r#"settings.global["ai-engineer-access"] = {value = "everyone"} storage.test_players = storage.test_players or {} storage.test_players[99] = {index = 99, name = "Stranger", connected = true, force = game.forces.player} storage.engineers[0].speaker = {index = 99, tick = game.tick}"#).await?;
    let r = c.tool("deconstruct", json!({"area":area})).await?;
    let why: Vec<&str> = r["left_out"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|l| text(&l["why"]))
        .collect();
    check!(
        case,
        r["total"] == json!(1) && why == ["one with things in it", "your storage chest"],
        "only its own empty chest: {r}"
    );
    let told = c
        .modlua(r#"local l = storage.chat_log[0] rcon.print(l[#l].text)"#)
        .await?;
    check!(
        case,
        told.contains("Stranger") && told.contains("mark 1 ") && told.contains("2 chests"),
        "the owner is told what a guest had marked: {told}"
    );
    c.modlua(r#"settings.global["ai-engineer-access"] = {value = "owner"} storage.test_players[99] = nil storage.engineers[0].speaker = nil"#).await?;
    let r = c
        .tool("deconstruct", json!({"area":area,"name":"wooden-chest"}))
        .await?;
    check!(
        case,
        r["total"] == json!(2) && r["already_marked"] == json!(1) && r.get("left_out").is_none(),
        "named, they are all marked: {r}"
    );
    c.tool("memory", json!({"action":"forget","x":213.5,"y":208.5}))
        .await?;
    Ok(())
}

/// Rocks are marked only when asked for.
async fn rocks(c: &Ctx<'_>, case: &str, area: &serde_json::Value) -> R<()> {
    square(
        c,
        r#"s.create_entity{name="big-rock",position={208.5,206.5}}"#,
    )
    .await?;
    let r = c
        .tool("deconstruct", json!({"area":area,"trees":true}))
        .await?;
    check_eq!(case, r["total"], json!(0), "a rock isn't a tree: {r}");
    let r = c
        .tool("deconstruct", json!({"area":area,"rocks":true}))
        .await?;
    check!(
        case,
        r["total"] == json!(1) && r["by_name"][0]["name"] == json!("big-rock"),
        "the rock is marked when asked: {r}"
    );
    Ok(())
}

/// What goes while the engineer is on its way, unmarked or mined by somebody else, is passed over; a job saved by the version
/// before (its list holds the things themselves) goes on.
async fn stale(c: &Ctx<'_>, case: &str, area: &serde_json::Value) -> R<()> {
    let four = r#"for i=0,3 do s.create_entity{name="wooden-chest",position={201.5+i*3,208.5},force="player"} end e.teleport({200,208})"#;
    let chest = |x: &str| {
        format!(
            r#"local b = game.surfaces[1].find_entities_filtered{{name="wooden-chest",position={{{x},208.5}}}}[1] "#
        )
    };
    for old in [false, true] {
        square(c, four).await?;
        c.tool("deconstruct", json!({"area":area,"force":true}))
            .await?;
        c.tool("deconstruct", json!({"action":"clear","area":area}))
            .await?;
        // (The second is unmarked and the third destroyed before it gets to them.)
        c.modlua(&format!(
            "do {}b.cancel_deconstruction(game.forces.player) end do {}b.destroy() end",
            chest("204.5"),
            chest("207.5")
        ))
        .await?;
        if old {
            c.modlua(r#"local j = storage.engineers[0].job local todo = {} for _, t in ipairs(j.targets or j.todo) do local e = t if t.valid == nil then e = t.entity end if e.valid then todo[#todo+1] = e end end j.todo, j.targets, j.current = todo, nil, nil"#).await?;
        }
        let r = done(c, case, 60_000).await?;
        check!(
            case,
            r["data"]["result"]["total"] == json!(2) && r["data"]["result"]["left"].is_null(),
            "the two still marked, taken down (old save: {old}): {r}"
        );
        check_eq!(
            case,
            marked(c, "container").await?,
            0,
            "nothing marked is left"
        );
    }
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

    // A chest the engineer didn't place itself is left standing, and said; `force` marks it.
    let r = c.tool("deconstruct", json!({"area":area})).await?;
    check!(
        case,
        r["total"] == json!(0)
            && r["left_standing"] == json!(3)
            && text(&r["left_out"][0]["why"]).contains("did not place")
            && r.get("hint").is_none(),
        "somebody's chests are left, and said: {r}"
    );
    check_eq!(case, marked(c, "container").await?, 0, "none is marked");
    let r = c
        .tool("deconstruct", json!({"area":area,"force":true}))
        .await?;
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

    println!("[{case}] marks ok, whose chests");
    kept(c, case, &area).await?;
    rocks(c, case, &area).await?;
    stale(c, case, &area).await?;
    println!("[{case}] clearing");
    clear(c, case, &area).await?;
    println!("[{case}] clear ok");

    let wide = c
        .tool(
            "deconstruct",
            json!({"area":{"x1":0,"y1":0,"x2":500,"y2":10}}),
        )
        .await;
    let wide = format!("{wide:?}");
    check!(
        case,
        wide.contains("wider than 200 tiles"),
        "an area over 200 tiles is refused: {wide}"
    );
    Ok(())
}
