//! Ghosts, placed and reserved.
use super::*;

pub(super) async fn ghosts(c: &Ctx<'_>) -> R<()> {
    let case = "game/ghosts";
    let before = c.lua(POSITION).await?;
    c.lua(r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] e.teleport({14,17}) for _,n in pairs({"stone-furnace","assembling-machine-1","transport-belt","stone-brick","steel-chest"}) do e.remove_item{name=n,count=1000} end e.insert{name="stone-furnace",count=1} e.insert{name="assembling-machine-1",count=1} e.insert{name="stone-brick",count=5} e.insert{name="iron-plate",count=20} s.create_entity{name="entity-ghost",inner_name="stone-furnace",position={10,22},force="player"} local a=s.create_entity{name="entity-ghost",inner_name="assembling-machine-1",position={14.5,22.5},force="player",recipe="iron-gear-wheel"} if not a.get_recipe() then a.set_recipe("iron-gear-wheel") end for x=10,15 do s.create_entity{name="entity-ghost",inner_name="transport-belt",position={x+0.5,26.5},direction=defines.direction.east,force="player"} end for x=10,12 do s.create_entity{name="tile-ghost",inner_name="stone-path",position={x+0.5,30.5},force="player"} end s.create_entity{name="entity-ghost",inner_name="steel-chest",position={18.5,22.5},force="player"} if not game.forces.other then game.create_force("other") end s.create_entity{name="entity-ghost",inner_name="wooden-chest",position={17.5,28.5},force="other"} rcon.print(1)"###).await?;
    let seen = &c.tool("observe", json!({"radius":20})).await?["ghosts"];
    check_eq!(
        case,
        seen["count"],
        json!(12),
        "observe counts the force's ghosts, not another force's"
    );
    check_eq!(
        case,
        seen["items_ready_for"],
        json!(2 + 3),
        "the held furnace and assembler, and 3 tiles from 5 bricks"
    );
    let pairs = |rows: &Value, name: &str, count: &str| {
        rows.as_array().map(|a| {
            a.iter()
                .map(|v| format!("{} {}", text(&v[name]), v[count]))
                .collect::<Vec<_>>()
        })
    };
    check_eq!(
        case,
        pairs(&seen["missing_items"], "item", "short"),
        Some(vec![
            "steel-chest 1".to_string(),
            "transport-belt 6".to_string()
        ]),
        "missing items are listed"
    );
    c.tool("build_ghosts", json!({"x":14,"y":26,"radius":10}))
        .await?;
    let built = done(c, case, 120_000).await?;
    let r = &built["data"]["result"];
    check_eq!(
        case,
        pairs(&r["built"], "name", "count"),
        Some(
            [
                "assembling-machine-1 1",
                "stone-furnace 1",
                "stone-path 3",
                "transport-belt 6"
            ]
            .map(String::from)
            .to_vec()
        ),
        "built ghosts"
    );
    check!(
        case,
        r["skipped"].as_array().is_some_and(|s| s.len() == 1
            && s[0]["name"] == "steel-chest"
            && text(&s[0]["why"]).contains("no steel-chest to be had here")),
        "the steel chest is reported"
    );
    let world = parsed(&c.lua(r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] local a=s.find_entities_filtered{name="assembling-machine-1",position={14.5,22.5},radius=0.5}[1] local belts=0 for _,b in pairs(s.find_entities_filtered{name="transport-belt",area={{10,26},{16,27}}}) do if b.direction==defines.direction.east then belts=belts+1 end end local tiles=0 for x=10,12 do if s.get_tile(x,30).name=="stone-path" then tiles=tiles+1 end end rcon.print(helpers.table_to_json({furnace=s.count_entities_filtered{name="stone-furnace",position={10,22},radius=0.5}, recipe=a and a.get_recipe() and a.get_recipe().name or "none", belts=belts, tiles=tiles, steel_ghost=s.count_entities_filtered{name="entity-ghost",ghost_name="steel-chest"}, other_ghost=s.count_entities_filtered{name="entity-ghost",force="other"}, held={furnace=e.get_item_count("stone-furnace"), assembler=e.get_item_count("assembling-machine-1"), bricks=e.get_item_count("stone-brick")}}))"###).await?)?;
    check_eq!(
        case,
        world,
        json!({"furnace":1,"recipe":"iron-gear-wheel","belts":6,"tiles":3,"steel_ghost":1,"other_ghost":1,"held":{"furnace":0,"assembler":0,"bricks":2}}),
        "after build_ghosts"
    );
    let start = c.modlua(&[MODULES,r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] e.insert{name="transport-belt",count=300} for x=20,39 do for y=34,48 do s.create_entity{name="entity-ghost",inner_name="transport-belt",position={x+0.5,y+0.5},direction=defines.direction.east,force="player"} end end local K = J.kinds.ghosts K.orig = K.orig or K.tick J.prof = {} K.tick = function(rec, job) local p = helpers.create_profiler() local ok, r = pcall(K.orig, rec, job) p.stop() J.prof[#J.prof + 1] = p if not ok then error(r, 0) end return r end local p = helpers.create_profiler() local ok, r = pcall(T.run, 0, "build_ghosts", {x = 30, y = 41, radius = 15}) p.stop() rcon.print({"", "start ", p, " ", tostring(ok)})"###].concat()).await?;
    check_match!(case, start, "true", "{start}");
    let big = c.wait_for(JOB, 180_000).await?;
    let ticks = c.modlua(&[MODULES,r###"local K = J.kinds.ghosts K.tick = K.orig for _, p in ipairs(J.prof) do rcon.print({"", p}) end J.prof = nil"###].concat()).await?;
    let re = Regex::new(r"Duration: ([\d.]+)ms").map_err(|e| e.to_string())?;
    let start_ms = re
        .captures(&start)
        .map_or(f64::NAN, |m| crate::case::number(&m[1]));
    let times: Vec<_> = re
        .captures_iter(&ticks)
        .map(|m| crate::case::number(&m[1]))
        .collect();
    let longest = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    println!(
        "300 belt ghosts: start {start_ms:.2} ms, {} ticks, the longest {longest:.2} ms; {}",
        times.len(),
        big["data"]["result"]
    );
    check_eq!(case, big["kind"], json!("job_done"), "{big}");
    check_eq!(
        case,
        big["data"]["result"]["built"],
        json!([{"name":"transport-belt","count":300}]),
        "300 belt ghosts"
    );
    // (The start is one sample of one call, not repeatable: 15.8 ms was seen on a machine running other builds; the ticks are many.)
    crate::check!(
        case,
        start_ms.is_finite() && !times.is_empty(),
        "the ghost job was timed: {start} {ticks}"
    );
    crate::timing::limit(
        case,
        start_ms <= 25. && times.iter().all(|t| *t <= 15.),
        format!("no tick of the ghost job over 15 ms (start {start_ms}, longest tick {longest})"),
    )?;
    c.lua(r###"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] for _,d in pairs(s.find_entities_filtered{name="burner-mining-drill"}) do local t=d.drop_target if d.mining_target and d.mining_target.name=="stone" then if t then t.destroy() end d.destroy() end end for _,c in pairs(s.find_entities_filtered{type="container",force="player"}) do c.remove_item{name="stone",count=10000} end for _,n in pairs({"stone","stone-furnace"}) do e.remove_item{name=n,count=10000} end e.insert{name="burner-mining-drill",count=2} e.insert{name="wooden-chest",count=2} e.insert{name="coal",count=20} for i=0,2 do s.create_entity{name="entity-ghost",inner_name="stone-furnace",position={i*3,52},force="player"} end rcon.print(1)"###).await?;
    refused(c,case,"build_ghosts",json!({"x":3,"y":52,"radius":5}),"Not started yet: for 3 stone-furnace you lack \\d+ more stone .*than is mined by hand.*a drill and chest, for stone").await?;
    let stone = done(c, case, 300_000).await?;
    let r = &stone["data"]["result"];
    check_eq!(
        case,
        r["built"],
        json!([{"name":"stone-furnace","count":3}]),
        "{r}"
    );
    let hand = &r["mined_by_hand"]["stone"];
    check!(
        case,
        hand.is_null() || num(hand) <= 10.,
        "no more than 10 stone by hand"
    );
    c.lua(&format!(r#"game.surfaces[1].find_entities_filtered{{type="character"}}[1].teleport({{{}}}) rcon.print(1)"#,before.trim())).await?;
    Ok(())
}

/// Ghosts in goals' reserved areas take no items. 12 belt and 4 underground ghosts: 4 + 2 in the engineer's own g1, 3 belts in
/// the g1 of a second engineer of the same owner, 5 + 2 free.
pub(super) async fn reserved_ghosts(c: &Ctx<'_>) -> R<()> {
    let case = "game/reserved-ghosts";
    let before = c.lua(POSITION).await?;
    // (The engineer's ledger is set aside so its goal is g1 too; the underground recipe is off so one free ghost can't be had.)
    let number = c.modlua(r###"local E, G = mod('engineer'), mod('goals') local rec for _,r in pairs(storage.engineers) do rec=r end storage.test_rec = rec.id local e = rec.entity local s = game.surfaces[1] for _,o in pairs(s.find_entities_filtered{area={{42,20},{58,28}}}) do if o.type ~= "character" then o.destroy() end end for _,n in pairs({"transport-belt","underground-belt","iron-gear-wheel","iron-plate"}) do e.remove_item{name=n,count=100000} end for _,o in pairs(s.find_entities_filtered{type="container",force="player"}) do for _,n in pairs({"transport-belt","underground-belt","iron-gear-wheel"}) do o.remove_item{name=n,count=100000} end end e.teleport({50,18}) e.insert{name="transport-belt",count=2} e.insert{name="underground-belt",count=1} e.insert{name="iron-plate",count=20} local r = e.force.recipes["underground-belt"] storage.test_ug = r.enabled r.enabled = false local b = E.create(rec.owner, s, e.force, {x=50,y=8}, {1,1,1}, "Sibling") b.entity.clear_items_inside() storage.test_sibling = b.id storage.test_goals = storage.goals and storage.goals[rec.id] storage.goals = storage.goals or {} storage.goals[rec.id] = nil storage.layout_index = nil local function box(x0,y0,x1,y1) return {left_top={x=x0,y=y0},right_bottom={x=x1,y=y1}} end local function goal(item, boxes) return {item=item, surface=s.name, status="PAUSED", origin="PLAYER", rate=60, tasks={}, block={boxes=boxes}} end local mine = G.add_custom(rec, goal("iron-plate", {box(44,22,48,23), box(44,25,46,26)})) local theirs = G.add_custom(b, goal("copper-plate", {box(48,22,51,23)})) assert(mine.id == "g1" and theirs.id == "g1") local function ghost(name, x, y) s.create_entity{name="entity-ghost",inner_name=name,position={x,y},direction=defines.direction.east,force=e.force} end for x=44,55 do ghost("transport-belt", x+0.5, 22.5) end for _,x in pairs({44,45,51,53}) do ghost("underground-belt", x+0.5, 25.5) end rcon.print(b.number)"###).await?;
    let number: i64 = number
        .trim()
        .parse()
        .map_err(|e| format!("[{case}] fixture ({e}): {number}"))?;
    let seen = c.tool("observe", json!({"radius":16})).await?["ghosts"].clone();
    check_eq!(
        case,
        vec![
            seen["count"].clone(),
            seen["reserved_count"].clone(),
            seen["items_ready_for"].clone()
        ],
        vec![json!(16), json!(9), json!(3)],
        "held items go to free ghosts only: {seen}"
    );
    check_eq!(
        case,
        seen["missing_items"].as_array().map(|a| a
            .iter()
            .map(|v| (text(&v["item"]), num(&v["short"])))
            .collect::<Vec<_>>()),
        Some(vec![("transport-belt", 3.), ("underground-belt", 1.)]),
        "reserved ghosts are no deficit: {seen}"
    );
    check_eq!(
        case,
        seen["reserved"],
        json!([
            {"count":6,"goal":"g1","item":"iron-plate","area":{"x0":44,"y0":22,"x1":48,"y1":26}},
            {"count":3,"engineer":number,"item":"copper-plate","area":{"x0":48,"y0":22,"x1":51,"y1":23}}
        ]),
        "own goal by id, the sibling's g1 by engineer"
    );
    c.tool("build_ghosts", json!({"x":50,"y":24,"radius":10}))
        .await?;
    let built = done(c, case, 120_000).await?;
    let r = &built["data"]["result"];
    check_eq!(
        case,
        r["built"],
        json!([{"name":"transport-belt","count":5},{"name":"underground-belt","count":1}]),
        "only the buildable ghosts: {r}"
    );
    let skipped: Vec<_> = r["skipped"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| (text(&v["name"]), num(&v["count"]), text(&v["why"])))
        .collect();
    let own = "in an area reserved for a goal: your goal g1 (iron-plate)";
    let sibling = format!(
        "in an area reserved for a goal of engineer #{number} (not one of your goals) (copper-plate)"
    );
    for (name, count, why) in [
        ("transport-belt", 4., own),
        ("transport-belt", 3., sibling.as_str()),
        ("underground-belt", 2., own),
    ] {
        check!(
            case,
            skipped.contains(&(name, count, why)),
            "{count} {name} skipped as {why}: {r}"
        );
    }
    check!(
        case,
        skipped.len() == 4
            && skipped
                .iter()
                .any(|(name, count, why)| *name == "underground-belt"
                    && *count == 1.
                    && why.contains("no underground-belt to be had here")),
        "the free underground with no item says why: {r}"
    );
    // 3 belts short: two crafts (4 belts, 6 plates), one belt over. Counting the reserved ones would craft more.
    let after = parsed(&c.modlua(r###"local e = storage.engineers[storage.test_rec].entity local s = game.surfaces[1] rcon.print(helpers.table_to_json({belt=e.get_item_count("transport-belt"), underground=e.get_item_count("underground-belt"), plates=e.get_item_count("iron-plate"), gears=e.get_item_count("iron-gear-wheel"), ghosts=s.count_entities_filtered{name="entity-ghost",area={{42,20},{58,28}}}}))"###).await?)?;
    check_eq!(
        case,
        after,
        json!({"belt":1,"underground":0,"plates":14,"gears":0,"ghosts":10}),
        "nothing crafted or got for reserved ghosts"
    );
    c.modlua(r###"local R = mod('roster') assert(R.remove_engineer(storage.test_sibling, true)) storage.goals[storage.test_rec] = storage.test_goals storage.layout_index = nil storage.engineers[storage.test_rec].entity.force.recipes["underground-belt"].enabled = storage.test_ug for _,o in pairs(game.surfaces[1].find_entities_filtered{area={{42,20},{58,28}}}) do if o.type ~= "character" then o.destroy() end end storage.test_sibling, storage.test_goals, storage.test_ug = nil, nil, nil storage.test_rec = nil rcon.print(1)"###).await?;
    c.lua(&format!(r#"game.surfaces[1].find_entities_filtered{{type="character"}}[1].teleport({{{}}}) rcon.print(1)"#,before.trim())).await?;
    Ok(())
}
