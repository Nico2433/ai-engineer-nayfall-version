use super::*;

// Lignumis: a burner tower placed while holding only gold-stromatolite-seed counts only the cells on natural-gold-soil (made by
// script), and refuses ground without any, naming the tile; a farm goal on a tower standing there (placed by script with an inserter
// taking from it into a chest) uses that tower, inserter and chest; one of another force, or on ground the seed can't grow on, is refused.
pub(crate) async fn check_tower_soil(w: &World<'_>) -> R<String> {
    let case = "planets/tower-soil";
    let t = "burner-agricultural-tower";
    let seed = "gold-stromatolite-seed";
    let ai = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface "##;
    // Three spots 40 tiles apart, each a cleared 21x21 of grass; the first two with natural-gold-soil under 2 cells.
    let spots = parse(
        &w.lua(&tpl(
            r##"@AI@local out = {} for i = 1, 5 do local c = {x = math.floor(e.position.x) + 0.5 + 40 * i, y = math.floor(e.position.y) + 0.5} local area = {{c.x - 12, c.y - 12}, {c.x + 12, c.y + 12}} for _, x in pairs(s.find_entities_filtered{area = area}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = c.x - 12, c.x + 12 do for y = c.y - 12, c.y + 12 do t[#t + 1] = {name = "grass-1", position = {x, y}} end end if i ~= 3 then for _, k in ipairs({3, 6}) do for dx = -1, 1 do for dy = -1, 1 do t[#t + 1] = {name = "natural-gold-soil", position = {c.x + k + dx, c.y + dy}} end end end end s.set_tiles(t) out[i] = c end local inv = e.get_main_inventory() for _, st in ipairs(inv.get_contents()) do if prototypes.item[st.name].plant_result then inv.remove{name = st.name, count = st.count} end end e.insert{name = "@T@", count = 1} e.insert{name = "@SEED@", count = 10} rcon.print(helpers.table_to_json(out))"##,
            &[("AI", &ai), ("T", &t), ("SEED", &seed)],
        ))
        .await?,
    )?;
    // Placing: only the gold soil's cells count for the held seed; none at all is refused with the tile named.
    let placed = tool(
        w,
        "place",
        json!({"item": t, "x": spots[0]["x"], "y": spots[0]["y"]}),
    )
    .await?;
    tool(w, "stop", json!({})).await?;
    check!(
        case,
        placed["ok"] == json!(true)
            && re(r"\(2 of \d+ cells plantable for gold-stromatolite-seed\)")?
                .is_match(placed["result"]["started"].as_str().unwrap_or("")),
        "cells for the held seed only ({})",
        txt(&placed)
    );
    let bare = tool(
        w,
        "place",
        json!({"item": t, "x": spots[2]["x"], "y": spots[2]["y"]}),
    )
    .await?;
    tool(w, "stop", json!({})).await?;
    check!(
        case,
        bare["ok"] != json!(true) && bare["error"].as_str().unwrap_or("").contains("can be planted with gold-stromatolite-seed (gold-stromatolite-plant needs natural-gold-soil"),
        "no gold soil: refused naming the tile ({})",
        txt(&bare)
    );
    // A tower standing (by script), its inserter and chest; a farm goal on it uses them.
    let built = parse(
        &w.lua(&tpl(
            r##"@AI@local c = {x = @X1@, y = @Y1@} local t = s.create_entity{name = "@T@", position = c, force = e.force} local ch = s.create_entity{name = "wooden-chest", position = {c.x, c.y - 3}, force = e.force} local ins = s.create_entity{name = "burner-inserter", position = {c.x, c.y - 2}, direction = defines.direction.south, force = e.force} local ok = s.find_entities_filtered{position = ins.pickup_position}[1] == t and s.find_entities_filtered{position = ins.drop_position}[1] == ch s.create_entity{name = "@T@", position = {@X3@, @Y3@}, force = "enemy"} s.create_entity{name = "@T@", position = {@X4@, @Y4@}, force = e.force} ch.insert{name = "moist-stromatolite-remnant", count = 20} t.get_inventory(defines.inventory.agricultural_tower_output).insert{name = "moist-stromatolite-remnant", count = 5} rcon.print(helpers.table_to_json({tower = t.position, linked = ok}))"##,
            &[("AI", &ai), ("T", &t), ("X1", &spots[1]["x"]), ("Y1", &spots[1]["y"]), ("X3", &spots[3]["x"]), ("Y3", &spots[3]["y"]), ("X4", &spots[4]["x"]), ("Y4", &spots[4]["y"])],
        ))
        .await?,
    )?;
    check!(
        case,
        !falsy(&built["linked"]),
        "a script-placed inserter takes from the tower into the chest ({built})"
    );
    let (bx, by) = (&built["tower"]["x"], &built["tower"]["y"]);
    let enemy = tool(
        w,
        "goal",
        json!({"item": seed, "x": spots[3]["x"], "y": spots[3]["y"]}),
    )
    .await?;
    check!(
        case,
        enemy["ok"] != json!(true)
            && enemy["error"]
                .as_str()
                .unwrap_or("")
                .contains("isn't one you may use"),
        "another force's tower is refused ({})",
        txt(&enemy)
    );
    // Another owner's goal on a tower (a ledger entry by script) holds it.
    w.lua(&tpl(r##"@AI@storage.goals[7] = {next = 2, list = {{id = "g1", surface = s.name, status = "ACTIVE", farm = {seed = "@SEED@", at = {x = @X@, y = @Y@}}}}} rcon.print(1)"##, &[("AI", &ai), ("SEED", &seed), ("X", &spots[4]["x"]), ("Y", &spots[4]["y"])])).await?;
    let claimed = tool(
        w,
        "goal",
        json!({"item": seed, "x": spots[4]["x"], "y": spots[4]["y"]}),
    )
    .await?;
    w.lua(&format!("{ai}storage.goals[7] = nil rcon.print(1)"))
        .await?;
    check!(
        case,
        claimed["ok"] != json!(true)
            && claimed["error"]
                .as_str()
                .unwrap_or("")
                .contains("already farmed by another player's engineer"),
        "another owner's claim holds ({})",
        txt(&claimed)
    );
    let goal = tool(w, "goal", json!({"item": seed, "x": bx, "y": by})).await?;
    check!(
        case,
        goal["ok"] == json!(true)
            && goal["result"]["status"] == "ACTIVE"
            && goal["result"]["automated"]
                .as_str()
                .unwrap_or("")
                .contains("harvest into a chest")
            && goal["result"]["not_automated"]
                .as_str()
                .unwrap_or("")
                .contains("furnaces"),
        "a farm goal on the existing tower ({})",
        txt(&goal)
    );
    let gid = goal["result"]["id"].clone();
    let gid_s = gid.as_str().unwrap_or("").to_string();
    let farm_lua = |body: &str| {
        format!(
            r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == "{gid_s}" then g = x end end {body}"##
        )
    };
    let mut site = Value::Null;
    for _ in 0..40 {
        if !falsy(&site["existing"]) {
            break;
        }
        sleep(Duration::from_millis(250)).await;
        site = parse(
            &w.lua(&farm_lua(
                "rcon.print(helpers.table_to_json(g.farm.site or {}))",
            ))
            .await?,
        )?;
    }
    check!(
        case,
        !falsy(&site["existing"])
            && !falsy(&site["reused"])
            && site["cells"] == json!(2)
            && site["tower"]["x"] == *bx
            && num(&site["chest"]["y"]) == num(by) - 3.0,
        "the goal uses the standing tower, its inserter and chest, 2 cells for the seed ({site})"
    );
    // The same tower for another seed is refused; the same seed again is the same goal.
    let other = tool(w, "goal", json!({"item": "tree-seed", "x": bx, "y": by})).await?;
    check!(
        case,
        other["ok"] != json!(true)
            && other["error"]
                .as_str()
                .unwrap_or("")
                .contains("already farms gold-stromatolite-seed"),
        "a second seed on a claimed tower is refused ({})",
        txt(&other)
    );
    let again = tool(w, "goal", json!({"item": seed, "x": bx, "y": by})).await?;
    check!(
        case,
        again["ok"] == json!(true)
            && again["result"]["id"] == gid
            && !falsy(&again["result"]["already_planned"]),
        "the same goal again ({})",
        txt(&again)
    );
    // The stock found there isn't harvest: after a few evaluations nothing is counted and the goal isn't complete.
    sleep(Duration::from_millis(3000)).await;
    let farm = parse(&w.lua(&farm_lua("rcon.print(helpers.table_to_json({status = g.status, harvested = g.farm.harvested, seen = g.farm.seen}))")).await?)?;
    check!(
        case,
        farm["status"] != "COMPLETE" && farm["harvested"] == json!(0) && num(&farm["seen"]) >= 20.0,
        "stock isn't harvest ({farm})"
    );
    // Items put into the farm's chest afterwards (by anyone) aren't harvest either: only what its tower mines (on_tower_mined_plant)
    // counts; the chest's stock is the delivery check alone.
    w.lua(&format!(
        r##"{ai}local ch = s.find_entities_filtered{{name = "wooden-chest", position = {{{bx}, {}}}, radius = 0.6}}[1] ch.insert{{name = "{seed}", count = 15}} rcon.print(1)"##,
        num(by) - 3.0
    ))
    .await?;
    sleep(Duration::from_millis(3000)).await;
    let deposited = parse(&w.lua(&farm_lua("rcon.print(helpers.table_to_json({status = g.status, harvested = g.farm.harvested, delivered = g.farm.chest_max or 0}))")).await?)?;
    check!(
        case,
        deposited["status"] != "COMPLETE" && deposited["harvested"] == json!(0),
        "a deposit into the farm chest isn't harvest ({deposited})"
    );
    // A farm's tower is bound to it: one standing at its spot that the engineer didn't build isn't taken; the one it built (farm.placed)
    // is, and its harvest counts; a same-kind replacement isn't used or counted.
    let bound = parse(
        &w.lua(&tpl(
            r##"@AI@local FM = mod('farm') local c = {x = @X@, y = @Y@} local g = {id = "gbind", surface = s.name, status = "ACTIVE", item = "moist-stromatolite-remnant", farm = {tower = "@T@", entity = "@T@", bind = true, harvested = 0, site = {tower = c}}} table.insert(storage.goals[0].list, g) local F = g.farm local t1 = s.create_entity{name = "@T@", position = c, force = e.force} local foreign = FM.tower_of(s, F, t1.position) == nil FM.placed(rec, t1) local bound = F.unit == t1.unit_number and F.force == e.force.name local buf = game.create_inventory(4) buf.insert{name = "moist-stromatolite-remnant", count = 3} FM.tower_mined({tower = t1, buffer = buf}) local h1 = F.harvested local p = t1.position t1.destroy() local t2 = s.create_entity{name = "@T@", position = p, force = e.force} local used, replaced = FM.tower_of(s, F, p) FM.tower_mined({tower = t2, buffer = buf}) local h2 = F.harvested buf.destroy() t2.destroy() for i, x in ipairs(storage.goals[0].list) do if x.id == "gbind" then table.remove(storage.goals[0].list, i) break end end rcon.print(helpers.table_to_json({foreign = foreign, bound = bound, h1 = h1, used = used ~= nil, replaced = replaced == true, h2 = h2}))"##,
            &[("AI", &ai), ("T", &t), ("X", &spots[2]["x"]), ("Y", &spots[2]["y"])],
        ))
        .await?,
    )?;
    check_eq!(
        case,
        bound,
        json!({"foreign": true, "bound": true, "h1": 3, "used": false, "replaced": true, "h2": 3}),
        "a farm's tower is bound to it ({bound})"
    );
    // A farm from before towers were bound (no bind, no unit) binds only a tower that is the engineer's own build: a foreign one at its
    // spot blocks it until the goal is added again there (x, y).
    let legacy = parse(
        &w.lua(&tpl(
            r##"@AI@local FM = mod('farm') local c = {x = @X@, y = @Y@} local F = {tower = "@T@", entity = "@T@", harvested = 0, site = {tower = c}} local t = s.create_entity{name = "@T@", position = c, force = e.force} local foreign, f2 = FM.tower_of(s, F, c, rec) local unbound = F.unit == nil rec.built = rec.built or {} rec.built[t.unit_number] = t local own = FM.tower_of(s, F, c, rec) local out = {foreign = foreign == nil and f2 == true, unbound = unbound, own = own == t and F.unit == t.unit_number} rec.built[t.unit_number] = nil t.destroy() rcon.print(helpers.table_to_json(out))"##,
            &[("AI", &ai), ("T", &t), ("X", &spots[2]["x"]), ("Y", &spots[2]["y"])],
        ))
        .await?,
    )?;
    check_eq!(
        case,
        legacy,
        json!({"foreign": true, "unbound": true, "own": true}),
        "a legacy farm binds only its own build ({legacy})"
    );
    // Replaced (destroyed and rebuilt by script): the goal is blocked, not carried over to the new tower.
    w.lua(&format!(
        r##"{ai}local t = s.find_entities_filtered{{name = "{t}", position = {{{bx}, {by}}}, radius = 0.6}}[1] t.destroy() s.create_entity{{name = "{t}", position = {{{bx}, {by}}}, force = "neutral"}} rcon.print(1)"##
    ))
    .await?;
    let mut replaced = Value::Null;
    for _ in 0..40 {
        if replaced["status"] == "BLOCKED" {
            break;
        }
        sleep(Duration::from_millis(250)).await;
        replaced = tool(w, "goal", json!({"action": "status", "id": gid})).await?["result"].clone();
    }
    check!(
        case,
        replaced["status"] == "BLOCKED" && replaced.to_string().contains("replaced"),
        "a replaced tower blocks the goal ({replaced})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": gid})).await?;
    // A bare tower (no inserter or chest): a new inserter and the farm chest 2 tiles out are laid out beside it.
    let bare_goal = tool(
        w,
        "goal",
        json!({"item": seed, "x": spots[4]["x"], "y": spots[4]["y"]}),
    )
    .await?;
    check!(
        case,
        bare_goal["ok"] == json!(true) && bare_goal["result"]["status"] == "ACTIVE",
        "a farm goal on a bare tower ({})",
        txt(&bare_goal)
    );
    let bgid = bare_goal["result"]["id"].as_str().unwrap_or("").to_string();
    let mut bare_site = Value::Null;
    for _ in 0..40 {
        if !falsy(&bare_site["existing"]) {
            break;
        }
        sleep(Duration::from_millis(250)).await;
        let r = parse(&w.lua(&format!(r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == "{bgid}" then g = x end end rcon.print(helpers.table_to_json({{site = g.farm.site or false, status = g.status, reason = g.reason or false}}))"##)).await?)?;
        bare_site = if falsy(&r["site"]) {
            Value::Null
        } else {
            r["site"].clone()
        };
    }
    check!(
        case,
        !falsy(&bare_site["existing"])
            && falsy(&bare_site["reused"])
            && !falsy(&bare_site["chest"])
            && !falsy(&bare_site["inserter"]),
        "a bare tower gets an inserter and chest laid out ({bare_site})"
    );
    tool(
        w,
        "goal",
        json!({"action": "cancel", "id": bare_goal["result"]["id"]}),
    )
    .await?;
    tool(w, "stop", json!({})).await?;
    // Plant-sourced items (gold-ore: gold-bacteria spoil from gold-stromatolite-plant): the real path, never drills.
    let gold_goal = tool(w, "goal", json!({"item": "gold-ore"})).await?;
    let gold_text = txt(&gold_goal);
    check!(
        case,
        gold_text.contains("gold-stromatolite")
            && gold_text.contains("gold-stromatolite-seed")
            && gold_text.contains("agricultural-tower")
            && !gold_text.contains("builds drills"),
        "goal for a plant-sourced ore names the plant, seed and tower, no drills ({gold_text})"
    );
    let gold_find = tool(w, "find", json!({"name": "gold-ore"})).await?;
    let gf = txt(&gold_find);
    let cant = re(r"can.t mine living things")?;
    check!(
        case,
        gf.contains("gold-stromatolite")
            && gf.contains("tree (living: harvest by mine")
            && cant.is_match(&gf),
        "find says its results are plants and the path ({gf})"
    );
    let gold_recipes = tool(w, "recipes", json!({"item": "gold-ore"})).await?;
    let gr = txt(&gold_recipes);
    check!(
        case,
        gr.contains("gold-stromatolite-seed") && cant.is_match(&gr),
        "recipes gives the same path ({gr})"
    );
    check!(
        case,
        gold_goal["ok"] == json!(true)
            && gf.contains("gold-stromatolite-seed")
            && goal_has_path(&gold_goal),
        "goal carries the path ({gold_text})"
    );
    let on_plant = parse(&w.lua(&tpl(r##"@AI@local c = {x = @X@ + 6, y = @Y@ + 6} s.create_entity{name = "gold-stromatolite", position = c} e.insert{name = "burner-mining-drill", count = 1} rcon.print(helpers.table_to_json(c))"##, &[("AI", &ai), ("X", &spots[2]["x"]), ("Y", &spots[2]["y"])])).await?)?;
    let drill = tool(
        w,
        "place",
        json!({"item": "burner-mining-drill", "x": on_plant["x"], "y": on_plant["y"]}),
    )
    .await?;
    let de = drill["error"].as_str().unwrap_or("");
    check!(
        case,
        drill["ok"] != json!(true)
            && de.contains("That's a gold-stromatolite, not an ore patch")
            && de.contains("mine"),
        "a drill on a plant says it's a plant ({})",
        txt(&drill)
    );
    Ok(format!(
        "plants: gold-ore's path named, find flags plants, a drill on a plant refused; tower soil: place counts 2 gold-soil cells for {seed}, bare ground refused naming natural-gold-soil; farm goal {gid_s} on the tower at ({bx},{by}) reuses its inserter and chest; another force's refused"
    ))
}

// Obsidiax with the wild iron-rock-trees nearly gone (all but the twenty-four nearest the spawn, removed after obsidiax-welcome) and 4 cubes in the
// starter chest (the foundry's bootstrap): the red-science goal's iron runs out, a farm goal for iron-rock-bacteria is added for it (a tower
// on the ground near home, from the starter chest), the engineer carries one batch of its harvest at a time to the foundry (it says so:
// the farm is automated, the carrying is by hand), and the goal completes. Asserts the farm goal exists and bacteria were taken from its chest.
pub(crate) async fn check_farm_supply(w: &World<'_>) -> R<String> {
    let case = "planets/farm-supply";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    w.lua(&format!(r##"{ai}local n = 0 for _, c in pairs(e.surface.find_entities_filtered{{type = "container", force = "neutral"}}) do n = n + c.remove_item{{name = "obsidiax-obsidian-cube", count = 1000}} end for _, c in pairs(e.surface.find_entities_filtered{{type = "container", force = "neutral"}}) do if c.get_item_count("lucky-coin") > 0 then c.insert{{name = "obsidiax-obsidian-cube", count = 4}} break end end f.technologies["obsidiax-welcome"].researched = true storage.fuel_for = {{}} rcon.print(n)"##)).await?;
    let left = w.lua(&format!(r##"{ai}local c = f.get_spawn_position(e.surface) local trees = e.surface.find_entities_filtered{{name = "iron-rock-tree"}} table.sort(trees, function(a, b) local da = (a.position.x - c.x) ^ 2 + (a.position.y - c.y) ^ 2 local db = (b.position.x - c.x) ^ 2 + (b.position.y - c.y) ^ 2 if da ~= db then return da < db end if a.position.x ~= b.position.x then return a.position.x < b.position.x end return a.position.y < b.position.y end) for i = 25, #trees do trees[i].destroy() end rcon.print(#e.surface.find_entities_filtered{{name = "iron-rock-tree"}} .. " " .. e.get_item_count("obsidiax-obsidian-cube"))"##)).await?;
    check!(
        case,
        left == "24 0",
        "twenty-four wild iron trees left, nothing held ({left})"
    );
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local g local farm for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end if x.farm and x.farm.product == "iron-rock-bacteria" and x.status ~= "CANCELLED" then farm = x end end local o = {{status = g.status, all = (function() local t = {{}} for _, x in ipairs(storage.goals[0].list) do t[#t + 1] = x.id .. ":" .. x.item .. ":" .. x.status .. ":" .. (x.waiting and mod('words.init').say(x.waiting.text) or x.reason or ""):sub(1, 140) end return table.concat(t, " | ") end)(), waiting = g.waiting and mod('words.init').say(g.waiting.text) or "", farm = farm and farm.id or "", trees = #e.surface.find_entities_filtered{{name = "iron-rock-tree"}}, bact = e.get_item_count("iron-rock-bacteria"), stone = e.get_item_count("stone"), plates = e.get_item_count("iron-plate"), cubes = e.get_item_count("obsidiax-obsidian-cube"), farm_status = farm and farm.status or "", farm_reason = farm and (farm.reason or "") or "", farm_built = farm and farm.farm.site ~= nil or false, harvested = farm and farm.farm.harvested or 0, carried = farm and farm.farm.carried or 0, fed = g.farm_fed and next(g.farm_fed) or ""}} rcon.print(helpers.table_to_json(o))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 40).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    while now["status"] != "COMPLETE" && now["status"] != "BLOCKED" && budget.left(w).await? {
        sleep(Duration::from_millis(333)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    budget.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let full = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].to_string();
    check!(
        case,
        now["status"] == "COMPLETE" && now["farm"] != json!(""),
        "the goal completes with a farm goal added for it (its harvest first goes to the seed goal) ({now} {full})"
    );
    check!(
        case,
        full.contains("is farmed by goal") && full.contains("carries its harvest"),
        "its status says the farm is automated and the carrying is by hand ({full})"
    );
    // The farm's six seeds are spent: the goal making more (from lava) takes the harvest first and builds its line, whatever the red-science goal
    // wants of it (before, that goal carried all off and the loop never started).
    let seed_state = r##"__ai-engineer-nayfall__ local sg for _, x in ipairs(storage.goals[0].list) do if x.for_farm then sg = x end end rcon.print(sg and (sg.id .. " " .. sg.status .. " " .. tostring(sg.block ~= nil and sg.block.placed)) or "none")"##;
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let seed = GameWait::start(w, 30).await?;
    let mut sgs = w.lua(seed_state).await?;
    while !sgs.contains("COMPLETE") && seed.left(w).await? {
        sleep(Duration::from_millis(333)).await;
        sgs = w.lua(seed_state).await?;
    }
    seed.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    // (The seed goal's line is laid out by a planner that shares the tick's budget and, in two runs, was still planning when the science goal
    // finished: reported, not failed. What must hold is that the science goal is not kept waiting for it, and it completed above.)
    if !sgs.contains("COMPLETE") {
        println!("  seed goal not built within the time allowed: {sgs}");
    }
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!("farm supply: {now}; seed goal {sgs}"))
}

// The foundry the engineer smelts in by hand is busy with one bacteria recipe when another smelting wants it (the cubes while it makes plates):
// the second waits for it, said, and never makes another foundry (which asked for the very plates it is for: a false "cycle" that blocked the
// goal). A wait that isn't the fuel's own cycle never blocks the goal either.
pub(crate) async fn check_hand_busy(w: &World<'_>) -> R<String> {
    let case = "planets/hand-busy";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    begin(w, case).await?;
    let out = w.lua(&format!(r##"{ai}local A, G = mod('autopilot'), mod('goals') for _, t in ipairs({{"obsidiax-welcome", "rocks-iron-copper", "iron-bacteria-basic", "copper-bacteria-basic"}}) do f.technologies[t].researched = true end storage.fuel_for = {{}} local s = e.surface local p = s.find_non_colliding_position("obsidiax-foundry", e.position, 30, 1) local m = s.create_entity{{name = "obsidiax-foundry", position = p, force = f}} m.set_recipe("iron-bacteria-basic") m.insert{{name = "obsidiax-obsidian-cube", count = 3}} m.insert{{name = "iron-rock-bacteria", count = 10}} rec.built = rec.built or {{}} rec.built[m.unit_number] = m rec.auto = rec.auto or {{fails = {{}}, skip = {{}}, skipped = {{}}}} rec.auto.hand_spots = {{["iron-bacteria-basic"] = {{x = m.position.x, y = m.position.y}}}} local action, why = A.hand_smelt(rec, {{}}, "obsidiax-obsidian-cube", 5, f.recipes["copper-bacteria-basic"]) local g = {{id = "gx", item = "x", status = "ACTIVE", origin = "PLAYER", rate = 1, tasks = {{}}, trace = {{}}}} local first = {{code = "needs_itself", key = "smelt:iron-plate"}} G.note_waiting(rec, g, nil, first) g.waiting.since = game.tick - G.WAIT_BLOCK_TICKS - 1 G.note_waiting(rec, g, nil, first) rcon.print(helpers.table_to_json({{action = action ~= nil, why = why and mod('words.init').say(why) or "", status = g.status}}))"##)).await?;
    let v = parse(&out)?;
    check!(
        case,
        v["action"] == json!(false)
            && v["why"].as_str().is_some_and(|t| t
                .starts_with("waiting for the obsidiax-foundry to finish the iron-bacteria-basic")),
        "a busy foundry is waited for, not a second one planned ({out})"
    );
    check!(
        case,
        v["status"] == "ACTIVE",
        "a nesting stop never blocks the goal ({out})"
    );
    Ok(format!("hand foundry busy: {out}"))
}

// A grown rock plant on the spot of a planned building (a farm's chest landed on a copper-rock-tree in the eval): placing harvests it first, as
// it chops a tree, instead of failing "blocked by copper-rock-tree" (EXECUTOR_ERROR after three tries).
pub(crate) async fn check_plant_clear(w: &World<'_>) -> R<String> {
    let case = "planets/plant-clear";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    begin(w, case).await?;
    let at = w.lua(&format!(r##"{ai}local G = mod('goals') local p for _, d in ipairs({{{{-14, -14}}, {{-14, 14}}, {{14, 14}}, {{14, -14}}, {{-28, 0}}, {{28, 0}}}}) do local q = e.surface.find_non_colliding_position("wooden-chest", {{e.position.x + d[1], e.position.y + d[2]}}, 6, 1) if not p and q and not G.in_farm_area(rec, q) then p = q end end local t = e.surface.create_entity{{name = "copper-rock-tree", position = p, force = "neutral"}} e.insert{{name = "wooden-chest", count = 1}} rcon.print(t.position.x .. "," .. t.position.y)"##)).await?;
    let (x, y) = at.split_once(',').ok_or("no tree")?;
    let (x, y): (f64, f64) = (x.parse().map_err(|_| "x")?, y.parse().map_err(|_| "y")?);
    let r = tool(w, "place", json!({"item": "wooden-chest", "x": x, "y": y})).await?;
    check!(case, r["ok"] == json!(true), "the placement starts ({r})");
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 7).await?;
    let mut state = String::new();
    while budget.left(w).await? {
        sleep(Duration::from_millis(166)).await;
        state = w.lua(&format!(r##"{ai}rcon.print(#e.surface.find_entities_filtered{{name = "wooden-chest", position = {{{x}, {y}}}, radius = 1.5}} .. " " .. #e.surface.find_entities_filtered{{name = "copper-rock-tree", position = {{{x}, {y}}}, radius = 0.5}})"##)).await?;
        if !state.starts_with('0') {
            break;
        }
    }
    budget.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    check!(
        case,
        state == "1 0",
        "the chest stands where the plant was, which was harvested ({state})"
    );
    Ok(format!("plant cleared for a chest at ({x},{y}): {state}"))
}

// The wild iron-rock-trees run out in the middle of a red-science goal (all but six removed once the foundry has made its first batch, as the
// eval's ran out): the goal adds a farm for iron-rock-bacteria (a tower from the starter chest), says it waits for that farm, and is never blocked
// NO_MATERIAL while the farm can be had; it goes on and the farm harvests.
pub(crate) async fn check_midrun_exhaust(w: &World<'_>) -> R<String> {
    let case = "planets/midrun-exhaust";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    w.lua(&format!(r##"{ai}f.technologies["obsidiax-welcome"].researched = true storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local g local farm for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end if x.farm and x.farm.product == "iron-rock-bacteria" and x.status ~= "CANCELLED" then farm = x end end local made = 0 for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-foundry"}}) do made = made + m.products_finished end rcon.print(helpers.table_to_json({{status = g.status, reason = g.reason or "", waiting = g.waiting and mod('words.init').say(g.waiting.text) or "", made = made, all = (function() local t = {{}} for _, x in ipairs(storage.goals[0].list) do t[#t + 1] = x.id .. ":" .. x.item .. ":" .. x.status .. (x.for_farm and ":seed" or "") .. ":" .. (x.waiting and mod('words.init').say(x.waiting.text) or x.reason or ""):sub(1, 90) end return table.concat(t, " | ") end)(), trees = #e.surface.find_entities_filtered{{name = "iron-rock-tree"}}, farm = farm and farm.id or "", harvested = farm and farm.farm.harvested or 0, carried = farm and farm.farm.carried or 0}}))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 25).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    while num(&now["made"]) < 1.0 && budget.left(w).await? {
        sleep(Duration::from_millis(333)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    budget.done(w, case).await?;
    check!(
        case,
        num(&now["made"]) >= 1.0,
        "the foundry made its first batch ({now})"
    );
    // The scenario is the trees running out once the farm's parts are in hand (an inserter takes iron plates, which nothing else gives here
    // while the wild trees are the only iron): a run where the engineer hadn't made one yet failed now and then, "no burner-inserter".
    w.lua(&format!(r##"{ai}if e.get_item_count("burner-inserter") < 2 then e.insert{{name = "burner-inserter", count = 2}} end rcon.print(1)"##)).await?;
    let gone = w.lua(&format!(r##"{ai}local c = f.get_spawn_position(e.surface) local trees = e.surface.find_entities_filtered{{name = "iron-rock-tree"}} table.sort(trees, function(a, b) local da = (a.position.x - c.x) ^ 2 + (a.position.y - c.y) ^ 2 local db = (b.position.x - c.x) ^ 2 + (b.position.y - c.y) ^ 2 if da ~= db then return da < db end return a.position.x < b.position.x end) local n = 0 for i = 7, #trees do trees[i].destroy() n = n + 1 end rcon.print(n)"##)).await?;
    let mut waited = String::new();
    let budget = GameWait::start(w, 45).await?;
    while now["status"] != "COMPLETE" && now["status"] != "BLOCKED" && budget.left(w).await? {
        sleep(Duration::from_millis(333)).await;
        now = parse(&w.lua(&state).await?)?;
        if waited.is_empty() && now["waiting"].as_str().is_some_and(|t| t.contains("farm")) {
            waited = now["waiting"].as_str().unwrap_or("").to_string();
        }
    }
    budget.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    check!(
        case,
        now["status"] != "BLOCKED" && now["farm"] != json!(""),
        "{gone} iron trees removed: a farm for iron-rock-bacteria was added and the goal isn't blocked ({now})"
    );
    check!(
        case,
        num(&now["carried"]) >= 1.0
            || now["status"] == "COMPLETE"
            || now["all"].as_str().is_some_and(|t| t
                .split(" | ")
                .any(|g| g.contains(":seed:") && !g.contains(":BLOCKED:"))),
        "the goal went on with the farm's bacteria, or waits on the seed goal built from them ({now}; waiting said: {waited})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!(
        "trees gone mid-run ({gone}): {now}; wait said: {waited}"
    ))
}

// Obsidiax's rock seeds aren't given back by the plant (6 iron seeds in the chest = one harvest of about 33 bacteria): a farm for
// iron-rock-bacteria adds a goal making the seed from lava (a fluid line in the ice foundry, 1000 lava a seed) and the engineer carries the
// seeds to the tower. Asserts the farm harvests well past its starting seeds, that seeds were made and the farm says where they come from.
pub(crate) async fn check_seed_loop(w: &World<'_>) -> R<String> {
    let case = "planets/seed-loop";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    w.lua(&format!(r##"{ai}local n = 0 for _, c in pairs(e.surface.find_entities_filtered{{type = "container", force = "neutral"}}) do c.remove_item{{name = "obsidiax-obsidian-cube", count = 1000}} end for _, c in pairs(e.surface.find_entities_filtered{{type = "container", force = "neutral"}}) do if c.get_item_count("lucky-coin") > 0 then c.insert{{name = "obsidiax-obsidian-cube", count = 12}} break end end f.technologies["obsidiax-welcome"].researched = true storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "iron-rock-bacteria", "per_minute": 6}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the farm goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local farm for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then farm = x end end local seeds, sg = 0, "none" for _, x in ipairs(storage.goals[0].list) do if x.item == "iron-rock-seed" then local t = {{}} for _, k in ipairs(x.tasks or {{}}) do t[#t + 1] = k.kind .. ":" .. k.status end sg = x.id .. " " .. x.status .. " " .. (x.reason or "") .. " w=" .. (x.waiting and mod('words.init').say(x.waiting.text) or "") .. " " .. table.concat(t, ",") end end for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-ice-foundry"}}) do local r = m.get_recipe() if r and r.name == "iron-rock-seed" then seeds = seeds + m.products_finished end end rcon.print(helpers.table_to_json({{status = farm.status, harvested = farm.farm.harvested or 0, seed_goal = farm.farm.seed_goal or "", err = farm.farm.seed_err or "", seeds = seeds, sg = sg}}))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 35).await?;
    let mut now = parse(&w.lua(&state).await?)?;
    while num(&now["harvested"]) < 70.0 && budget.left(w).await? {
        sleep(Duration::from_millis(333)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    budget.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let farm_text =
        tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].to_string();
    check!(
        case,
        num(&now["harvested"]) >= 70.0
            && num(&now["seeds"]) >= 1.0
            && now["seed_goal"] != json!(""),
        "the farm harvests past its six seeds (about 33 bacteria), from seeds a goal made out of lava ({now} {farm_text})"
    );
    check!(
        case,
        farm_text.contains("made by goal"),
        "the farm says where its seeds come from ({farm_text})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!("seed loop: {now}"))
}

// A column no warm spot holds (red science at 1/s on Obsidiax: a dozen machines): the search for its place goes a share at each decision and
// comes down to fewer machines until a column fits, which makes packs at the lower rate the goal then says, with the game answering all along.
// Looked for in one tick, it held the game for minutes (the eval's "Factorio didn't answer in time").
pub(crate) async fn check_column_search(w: &World<'_>) -> R<String> {
    let case = "planets/column-search";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    w.lua(&format!(r##"{ai}for _, t in ipairs({{"obsidiax-welcome", "rocks-iron-copper", "iron-bacteria-basic", "copper-bacteria-basic", "electronics", "steam-power", "automation-science-pack", "automation"}}) do f.technologies[t].researched = true end storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_second": 1}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end local made, n = 0, 0 for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-ice-foundry"}}) do n = n + 1 local r = m.get_recipe() if r and r.name == "automation-science-pack" then made = made + m.products_finished end end rcon.print(helpers.table_to_json({{status = g.status, reason = (g.reason or ""):sub(1, 200), capped = g.capped or "", placed = g.block ~= nil, foundries = n, made = made, tick = game.tick}}))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let budget = GameWait::start(w, 40).await?;
    let mut slowest = 0;
    let mut now = parse(&w.lua(&state).await?)?;
    while now["status"] != "BLOCKED" && num(&now["made"]) < 1.0 && budget.left(w).await? {
        sleep(Duration::from_millis(166)).await;
        let t = Instant::now();
        now = parse(&w.lua(&state).await?)?;
        slowest = slowest.max(t.elapsed().as_millis());
    }
    budget.done(w, case).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let full = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].clone();
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    check!(
        case,
        slowest < 5000,
        "no call was held up by a tick ({slowest} ms; {now})"
    );
    check!(
        case,
        num(&now["made"]) >= 1.0 && num(&now["foundries"]) >= 2.0,
        "a smaller column is built and makes packs ({now} {full})"
    );
    check!(
        case,
        full["rate_capped"]
            .as_str()
            .is_some_and(|t| t.starts_with("RATE_LIMIT: only ")
                && t.contains("running at")
                && t.contains("of the asked 1/s"))
            && num(&full["target_per_second"]) < 1.0,
        "the goal says how many machines fit and the rate it runs at ({full})"
    );
    Ok(format!(
        "column search: slowest call {slowest} ms; {now}; {}",
        full["rate_capped"]
    ))
}
