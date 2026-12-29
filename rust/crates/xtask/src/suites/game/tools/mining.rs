//! Mining, crafting and taking from chests.
use super::*;

/// `craft` with the ingredients in a chest the owner gave (memory, role storage) and none held: one job fetches them and crafts;
/// nothing else in the inventory changes.
pub(super) async fn craft_gathers(c: &Ctx<'_>) -> R<()> {
    let case = "game/craft-gathers";
    let snap = r###"local e = storage.engineers[storage.test_rec].entity local t = {} for _, s in ipairs(e.get_main_inventory().get_contents()) do if s.name ~= "iron-plate" and s.name ~= "iron-chest" then t[s.name] = (t[s.name] or 0) + s.count end end rcon.print(helpers.table_to_json({others = t, plates = e.get_item_count("iron-plate"), chests = e.get_item_count("iron-chest")}))"###;
    let before = parsed(&c.modlua(&format!(r###"local rec for _,r in pairs(storage.engineers) do rec=r end storage.test_rec = rec.id local e = rec.entity local s = e.surface e.remove_item{{name="iron-plate",count=100000}} e.remove_item{{name="iron-chest",count=100000}} local p = s.find_non_colliding_position("wooden-chest", {{e.position.x + 6, e.position.y}}, 8, 1) local chest = s.create_entity{{name="wooden-chest", position=p, force=e.force}} chest.insert{{name="iron-plate", count=8}} storage.test_chest = chest mod("memory").designate(rec, chest, "storage") {snap}"###)).await?)?;
    c.tool("craft", json!({"recipe":"iron-chest"})).await?;
    let r = done(c, case, 120_000).await?;
    let after = parsed(&c.modlua(snap).await?)?;
    check!(
        case,
        r["data"]["result"]["steps_done"] == json!(2),
        "one job: a take, then the craft: {r}"
    );
    check!(
        case,
        after["chests"] == json!(1) && after["plates"] == json!(0),
        "crafted from the fetched plates: {after}"
    );
    check_eq!(
        case,
        after["others"],
        before["others"],
        "the rest of the kit is unchanged"
    );
    c.modlua(r###"local chest = storage.test_chest if chest and chest.valid then chest.destroy() end storage.test_chest, storage.test_rec = nil, nil rcon.print(1)"###).await?;
    Ok(())
}

pub(super) async fn mining_and_crafting(c: &Ctx<'_>) -> R<()> {
    let found = c.tool("find", json!({"name":"iron-ore","limit":2})).await?;
    check_eq!(
        "game/find",
        found["found"].as_array().map(Vec::len),
        Some(1),
        "one entry for the one patch, not two of its tiles"
    );
    let stone = c.tool("find", json!({"name":"stone","limit":2})).await?;
    check!(
        "game/find",
        ["stone", "big-rock"]
            .iter()
            .all(|n| find(&stone["found"], "name", n).is_some()),
        "rocks and patch"
    );
    c.tool("mine", json!({"name":"iron-ore","count":8})).await?;
    let mined = done(c, "game/mine", 90_000).await?;
    check!(
        "game/mine",
        num(&mined["data"]["result"]["mined"]) >= 8.,
        "mined eight ore"
    );
    check_match!(
        "game/mine",
        text(&mined["data"]["result"]["next"]),
        "insert the iron-ore into a fueled furnace",
        "says how ore becomes plates"
    );
    c.tool("mine", json!({"name":"trees","count":4})).await?;
    let wood = done(c, "game/mine", 90_000).await?;
    check_eq!(
        "game/mine",
        wood["data"]["result"]["item"],
        json!("wood"),
        "mined trees"
    );
    let rocks = r###"rcon.print(game.surfaces[1].count_entities_filtered{name="big-rock"})"###;
    let before = c.number(rocks).await?;
    c.tool("mine", json!({"name":"big-rock","count":5})).await?;
    let rock = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/mine",
        rock["data"]["result"]["item"],
        json!("stone"),
        "{rock}"
    );
    check_eq!(
        "game/mine",
        before - c.number(rocks).await?,
        1.,
        "mined one rock"
    );
    c.tool("take", json!({"x":0,"y":10,"item":"coal","count":25}))
        .await?;
    done(c, "game/take", 60_000).await?;
    c.lua(r###"for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="stone",count=10} end"###).await?;
    let crafted = c
        .tool("craft", json!({"recipe":"stone-furnace","count":2}))
        .await?;
    check_eq!(
        "game/craft",
        crafted["crafting"],
        json!(2),
        "crafting furnaces"
    );
    c.wait(&["crafting_done"]).await?;
    let bad = c
        .game
        .tool("craft", json!({"recipe":"assembling-machine-1","count":1}))
        .await?;
    check!("game/craft", !bad.ok, "cannot craft assembler");
    c.lua(r###"game.surfaces[1].find_entities_filtered{type="character"}[1].teleport({6,-6})"###)
        .await?;
    c.tool("place", json!({"item":"stone-furnace","x":6,"y":-6}))
        .await?;
    done(c, "game/place", 60_000).await?;
    for (item, count) in [("coal", 5), ("iron-ore", 8)] {
        c.tool("insert", json!({"x":6,"y":-6,"item":item,"count":count}))
            .await?;
        done(c, "game/insert", 60_000).await?;
    }
    let seen = c.tool("observe", json!({"radius":16})).await?;
    check!(
        "game/insert",
        find(&seen["buildings"], "name", "stone-furnace").is_some_and(|b| !falsy(&b["fuel"])),
        "furnace has fuel"
    );
    c.tool("take", json!({"x":6,"y":-6,"item":"iron-plate","count":8}))
        .await?;
    let smelted = c.wait_for(JOB, 60_000).await?;
    check_eq!(
        "game/take",
        smelted["data"]["result"]["taken"][0]["count"],
        json!(8),
        "take waits for the rest: {smelted}"
    );
    c.lua(r###"game.surfaces[1].find_entities_filtered{type="character"}[1].insert{name="stone",count=17}"###).await?;
    c.tool("insert", json!({"x":6,"y":-6,"item":"stone","count":17}))
        .await?;
    done(c, "game/insert", 60_000).await?;
    // Asked before the first brick: the app is told the same call later can succeed.
    c.tool("take", json!({"x":6,"y":-6,"item":"stone-brick"}))
        .await?;
    let early = c.wait_for(JOB, 60_000).await?;
    check_eq!("game/take", early["data"]["again"], json!(true), "{early}");
    let take = json!({"x":6,"y":-6,"item":"stone-brick","count":17});
    c.tool("take", take.clone()).await?;
    let left = done(c, "game/take", 120_000).await?;
    check_eq!(
        "game/take",
        left["data"]["result"]["taken"][0]["count"],
        json!(8),
        "8 bricks from 17 stone: {left}"
    );
    let note = "1 stone left; insert 1 more for the next stone-brick";
    check_match!(
        "game/take",
        text(&left["data"]["result"]["note"]),
        note,
        "says what's left"
    );
    c.tool("take", take).await?;
    let none = c.wait_for(JOB, 60_000).await?;
    check_eq!("game/take", none["kind"], json!("job_failed"), "{none}");
    let data = none["data"].to_string();
    check_match!("game/take", data, note, "reports leftover");
    check!(
        "game/take",
        !data.contains("still making the first one"),
        "{data}"
    );
    let count = inventory_count(c, "wood").await? + 2;
    c.tool("insert", json!({"x":0,"y":10,"item":"wood","count":count}))
        .await?;
    let stocked = done(c, "game/insert", 90_000).await?;
    check_eq!(
        "game/insert",
        stocked["data"]["result"]["inserted"],
        json!(count),
        "inserts the full count"
    );
    check!(
        "game/insert",
        num(&stocked["data"]["result"]["mined_first"]) >= 2.,
        "mined the missing wood first"
    );
    refused(
        c,
        "game/craft",
        "craft",
        json!({"recipe":"wooden-box"}),
        r"Did you mean wooden-chest\?",
    )
    .await?;
    let natural = c.tool("recipes", json!({"item":"stone bricks"})).await?;
    check_eq!(
        "game/recipes",
        natural["recipes"][0]["recipe"],
        json!("stone-brick"),
        "natural name: {natural}"
    );
    check_match!(
        "game/recipes",
        text(&natural["read_as"]),
        "read 'stone bricks' as stone-brick",
        "read_as"
    );
    // (Wood has no recipe: a failure carries the note too.)
    for (said, meant) in [("Iron Plates", "iron-plate"), ("the tree", "wood")] {
        let r = c.game.tool("recipes", json!({"item":said})).await?;
        let answer = format!("{} {}", r.error, r.result);
        check_match!(
            "game/names",
            answer,
            &format!("read '{said}' as {meant}"),
            "{said}"
        );
    }
    for unknown in ["wooden boxes", "unobtainium"] {
        refused(
            c,
            "game/names",
            "recipes",
            json!({"item":unknown}),
            "No recipe makes",
        )
        .await?;
    }
    c.lua(r###"game.surfaces[1].find_entities_filtered{type="character"}[1].insert{name="wood",count=2}"###).await?;
    c.tool("place", json!({"item":"wooden-chest","x":3,"y":12}))
        .await?;
    done(c, "game/place", 30_000).await?;
    c.lua(r###"local e = game.surfaces[1].find_entities_filtered{type="character"}[1] e.remove_item{name="wood", count=1000}"###).await?;
    c.tool("place", json!({"item":"wooden-chest","x":5,"y":12}))
        .await?;
    done(c, "game/place", 90_000).await?;
    c.tool("insert", json!({"x":5,"y":12,"item":"wood","count":12}))
        .await?;
    let filled = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/insert",
        filled["data"]["result"]["now_holds"],
        json!(12),
        "insert reports the chest's total: {filled}"
    );
    chest_take(c).await?;
    let wrong = c
        .tool("take", json!({"x":0,"y":10,"item":"stone","count":1}))
        .await?;
    check!("game/take", !falsy(&wrong["started"]), "take started");
    let none = c.wait(JOB).await?;
    check_match!(
        "game/take",
        text(&none["data"]["reason"]),
        "to put items in, use insert",
        "take explains insert"
    );
    c.tool("walk_to", json!({"x":-30,"y":30})).await?;
    done(c, "game/walk", 90_000).await?;
    Ok(())
}

pub(super) async fn chest_take(c: &Ctx<'_>) -> R<()> {
    let case = "game/chest-take";
    // The just-placed chest at (5,12) holds twelve wood.
    let chest = r#"local chest=game.surfaces[1].find_entities_filtered{name="wooden-chest",position={5,12},radius=1}[1]"#;
    c.lua(&format!(
        r#"{chest} chest.insert{{name="copper-cable",count=2}}"#
    ))
    .await?;
    let counts = format!(
        r#"{chest} rcon.print(chest.get_item_count("wood")..","..chest.get_item_count("copper-cable"))"#
    );
    refused(c, case, "take", json!({"x":5,"y":12}), "item").await?;
    refused(
        c,
        case,
        "take",
        json!({"x":5,"y":12,"item":"wood"}),
        r#"needs count.*take\{item="wood", count=1, x=5, y=12\}"#,
    )
    .await?;
    refused(
        c,
        case,
        "steps",
        json!({"steps":[
            {"action":"take","x":5,"y":12,"item":"wood","count":1},
            {"action":"take","x":5,"y":12}
        ]}),
        "Step 2",
    )
    .await?;
    check_eq!(
        case,
        c.modlua(&format!("{JOBS} rcon.print(tostring(rec.job == nil))"))
            .await?
            .trim(),
        "true",
        "no earlier step started"
    );
    check_eq!(
        case,
        c.lua(&counts).await?.trim(),
        "12,2",
        "refusals left both stacks untouched"
    );

    c.tool("take", json!({"x":5,"y":12,"item":"wood","count":3}))
        .await?;
    done(c, case, 60_000).await?;
    check_eq!(
        case,
        c.lua(&counts).await?.trim(),
        "9,2",
        "only the requested wood was taken"
    );
    c.tool("take", json!({"x":5,"y":12,"all":true})).await?;
    let all = done(c, case, 60_000).await?;
    let taken = &all["data"]["result"]["taken"];
    for (item, count) in [("wood", 9), ("copper-cable", 2)] {
        check_eq!(
            case,
            find(taken, "name", item).map(|s| &s["count"]),
            Some(&json!(count)),
            "all took the remaining {item}"
        );
    }
    check_eq!(
        case,
        c.lua(&counts).await?.trim(),
        "0,0",
        "all emptied both stacks"
    );
    c.lua(&format!(r#"{chest} local e=game.surfaces[1].find_entities_filtered{{type="character"}}[1] e.remove_item{{name="copper-cable",count=2}} chest.insert{{name="wood",count=e.remove_item{{name="wood",count=12}}}}"#)).await?;
    Ok(())
}
