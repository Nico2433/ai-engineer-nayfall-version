//! Plans and orders.
use super::*;

pub(super) async fn make_plan(c: &Ctx<'_>, item: &str, more: i64) -> R<Vec<Value>> {
    let code = format!(
        r#"{JOBS} local s, why = jobs.make_steps(rec, "{item}", rec.entity.get_item_count("{item}") + {more}) rcon.print(s and helpers.table_to_json(s) or ("no plan: " .. tostring(why)))"#
    );
    let out = c.modlua(&code).await?;
    if out.starts_with("no plan") {
        return Err(format!("{item}: {out}"));
    }
    serde_json::from_str(&out).map_err(|e| format!("[game/orders] {item}: {e}: {out}"))
}

pub(super) async fn run_plan(c: &Ctx<'_>, mut plan: Vec<Value>) -> R<Value> {
    check_eq!(
        "game/orders",
        plan.pop().and_then(|v| v.get("action").cloned()),
        Some(json!("give")),
        "last step gives"
    );
    c.modlua(&format!(
        r#"{JOBS} jobs.start(rec, "steps", helpers.json_to_table('{}'))"#,
        json!({"steps":plan})
    ))
    .await?;
    c.wait_for(JOB, 180_000).await
}

pub(super) fn last_result(event: &Value) -> Option<&Value> {
    event["data"]["result"]["results"].as_array()?.last()
}

// A machine somebody else set keeps its recipe when the engineer is asked to put something else in; its own is set anew.
pub(super) async fn others_recipe(c: &Ctx<'_>) -> R<()> {
    let code = format!(
        r#"{JOBS} local s,e=game.surfaces[1],rec.entity local m=s.create_entity{{name='assembling-machine-1',position={{e.position.x+4,e.position.y+4}},force=e.force}} m.set_recipe('iron-gear-wheel') local cable=e.force.recipes['copper-cable'] local had=cable.enabled cable.enabled=true e.insert{{name='copper-plate',count=2}} local function put() pcall(jobs.start,rec,'insert',{{x=m.position.x,y=m.position.y,item='copper-plate',count=2,recipe='copper-cable'}}) jobs.cancel(rec) return m.get_recipe().name end local theirs=put() rec.built=rec.built or {{}} rec.built[m.unit_number]=m local own=put() rec.built[m.unit_number]=nil m.destroy() e.remove_item{{name='copper-plate',count=2}} cable.enabled=had rcon.print(theirs..' '..own)"#
    );
    let got = c.modlua(&code).await?;
    check_eq!(
        "game/others-recipe",
        got.trim(),
        "iron-gear-wheel copper-cable",
        "somebody else's recipe is left, the engineer's own machine is set"
    );
    Ok(())
}

// `plan` names the recipe a standing goal chose, and says the choice is open where none has; a blocked goal's doesn't count.
pub(super) async fn plan_recipe(c: &Ctx<'_>) -> R<()> {
    let code = format!(
        r#"{JOBS} local G,T=mod('goals'),mod('tools_common').tools local function line() for _,l in ipairs(T.plan(rec,{{goal='solid-fuel'}}).build) do if l:find(' making solid-fuel ',1,true) then return l end end return 'none' end local list=G.list(rec.id) local function with(status) list[#list+1]={{id='g999',status=status,surface=rec.entity.surface.name,tasks={{{{kind='BUILD',item='solid-fuel',target='solid-fuel-from-heavy-oil'}}}}}} local l=line() list[#list]=nil return l end rcon.print(helpers.table_to_json({{none=line(),standing=with('PAUSED'),blocked=with('BLOCKED')}}))"#
    );
    let got = parsed(&c.modlua(&code).await?)?;
    let has = |k: &str, part: &str| got[k].as_str().is_some_and(|l| l.contains(part));
    let open = "a goal may choose another recipe";
    check!(
        "game/plan-recipe",
        has("standing", "recipe solid-fuel-from-heavy-oil")
            && !has("standing", open)
            && has("none", open)
            && !has("blocked", "from-heavy-oil")
            && has("blocked", open),
        "{got}"
    );
    Ok(())
}

pub(super) async fn orders(c: &Ctx<'_>) -> R<()> {
    let case = "game/orders";
    // A spot among trees is a spot: the place job chops them.
    const WOOD: &str = r#"local s=game.surfaces[1] local e=s.find_entities_filtered{type="character"}[1] local p=e.position"#;
    c.lua(&format!(r#"{WOOD} storage.wood={{}} for dx=1,18 do for dy=-6,6 do local t=s.create_entity{{name="tree-01",position={{p.x+dx,p.y+dy}}}} if t then storage.wood[#storage.wood+1]=t end end end"#)).await?;
    let wooded = make_plan(c, "stone-brick", 5).await;
    c.lua("for _,t in pairs(storage.wood) do if t.valid then t.destroy() end end storage.wood=nil")
        .await?;
    check_match!(
        case,
        wooded
            .as_ref()
            .ok()
            .and_then(|p| p.first())
            .map(|s| text(&s["action"]))
            .unwrap_or(""),
        "place",
        "places a furnace among trees: {wooded:?}"
    );
    let plan = make_plan(c, "stone-brick", 5).await?;
    check_eq!(
        case,
        plan.first().map(|s| &s["action"]),
        Some(&json!("place")),
        "places a furnace when none is near"
    );
    check_eq!(
        case,
        plan.iter()
            .find(|s| s["item"] == "coal")
            .map(|s| &s["count"]),
        Some(&json!(1)),
        "one coal for 5 bricks"
    );
    let bricks = run_plan(c, plan).await?;
    check_eq!(
        case,
        last_result(&bricks).map(|r| &r["taken"][0]["count"]),
        Some(&json!(5)),
        "smelts all 5"
    );
    let seen = c.tool("observe", json!({"radius":16})).await?;
    let furnace = find(&seen["buildings"], "name", "stone-furnace");
    check_match!(
        case,
        furnace.map(|b| text(&b["input"])).unwrap_or(""),
        "only what's inserted",
        "{seen}"
    );
    // (The engineer's own chest: one nobody gave it is not collected from.)
    c.modlua(&format!(r#"{JOBS} local chest=game.surfaces[1].find_entities_filtered{{name="wooden-chest", position={{0.5, 10.5}}}}[1] chest.insert{{name="iron-plate", count=20}} rec.built=rec.built or {{}} rec.built[chest.unit_number]=chest rec.own_view=nil rcon.print(1)"#)).await?;
    let plan = make_plan(c, "iron-plate", 13).await?;
    check_eq!(
        case,
        plan.first().map(|s| &s["action"]),
        Some(&json!("collect")),
        "collects from the base"
    );
    let iron = run_plan(c, plan).await?;
    check_eq!(
        case,
        iron["data"]["result"]["results"][0]["collected"],
        json!(13),
        "{iron}"
    );
    refused(
        c,
        case,
        "mine",
        json!({"name":"iron-ore","count":50}),
        "Not more than 10 iron-ore by hand",
    )
    .await?;
    let plan = make_plan(c, "firearm-magazine", 3).await?;
    check_eq!(
        case,
        plan.iter().map(|s| &s["action"]).collect::<Vec<_>>(),
        vec![&json!("craft"), &json!("give")],
        "ammo plan"
    );
    let ammo = run_plan(c, plan).await?;
    check_eq!(
        case,
        last_result(&ammo).map(|r| &r["crafted"]),
        Some(&json!(3)),
        "{ammo}"
    );
    let count = inventory_count(c, "iron-plate").await? + 3;
    c.tool(
        "insert",
        json!({"x":5,"y":12,"item":"iron-plate","count":count}),
    )
    .await?;
    let plates = c.wait_for(JOB, 180_000).await?;
    check_eq!(
        case,
        plates["data"]["result"]["inserted"],
        json!(count),
        "{plates}"
    );
    let ores = parsed(&c.modlua(&format!(r#"{JOBS} local s, why, ores = jobs.make_steps(rec, "iron-plate", rec.entity.get_item_count("iron-plate") + 60) rcon.print(helpers.table_to_json(ores or {{}}))"#)).await?)?;
    let projected = ores.as_array().map(|a| {
        a.iter()
            .map(|o| json!({"ore":o["ore"],"kind":o["kind"],"target":o["target"]}))
            .collect::<Vec<_>>()
    });
    check_eq!(
        case,
        projected,
        Some(vec![json!({"ore":"iron-ore","kind":"pair","target":3})]),
        "{ores}"
    );
    c.lua(r###"local e = game.surfaces[1].find_entities_filtered{type="character"}[1] e.insert{name="burner-mining-drill", count=6} e.insert{name="wooden-chest", count=3} e.insert{name="coal", count=50}"###).await?;
    refused(
        c,
        "game/research",
        "research",
        json!({"technology":"red-science"}),
        "automation-science-pack",
    )
    .await?;
    refused(
        c,
        "game/research",
        "research",
        json!({"technology":"lab"}),
        "isn't a technology",
    )
    .await?;
    let count = inventory_count(c, "stone").await? + 20;
    let why = refused(
        c,
        case,
        "insert",
        json!({"x":5,"y":12,"item":"stone","count":count}),
        "a drill and chest, for stone",
    )
    .await?;
    check!(case, !why.contains("coal loop"), "one drill, no coal loop");
    refused(
        c,
        case,
        "mine",
        json!({"name":"stone","count":5}),
        "still building the drills for your insert",
    )
    .await?;
    let small = c.wait_for(JOB, 300_000).await?;
    check_eq!(
        case,
        small["data"]["result"]["inserted"],
        json!(count),
        "{small}"
    );
    check_eq!(case,c.number(r###"local n = 0 for _, d in pairs(game.surfaces[1].find_entities_filtered{name="burner-mining-drill"}) do if d.mining_target and d.mining_target.name == "coal" then n = n + 1 end end rcon.print(n)"###).await?,0.,"no coal loop for a small order");
    let count = inventory_count(c, "stone").await? + 60;
    refused(
        c,
        case,
        "insert",
        json!({"x":5,"y":12,"item":"stone","count":count}),
        "3 drills, each with a chest, for stone",
    )
    .await?;
    let ordered = c.wait_for(JOB, 540_000).await?;
    check_eq!(
        case,
        ordered["data"]["result"]["inserted"],
        json!(count),
        "{ordered}"
    );
    check!(case,c.number(r###"local n = 0 for _, d in pairs(game.surfaces[1].find_entities_filtered{name="burner-mining-drill"}) do local t = d.drop_target if t and t.type == "container" and d.mining_target and d.mining_target.name == "stone" then n = n + 1 end end rcon.print(n)"###).await? >= 3.,"3 stone drills");
    let blocked = c
        .tool("place", json!({"item":"stone-furnace","x":0,"y":10}))
        .await?;
    check!("game/place", !falsy(&blocked["started"]), "place started");
    let refusal = c.wait_for(JOB, 90_000).await?;
    check_eq!(
        "game/place",
        refusal["kind"],
        json!("job_failed"),
        "blocked place: {refusal}"
    );
    c.tool("pick_up", json!({"x":6,"y":-6})).await?;
    done(c, "game/pick-up", 60_000).await?;
    let research = c.tool("research", json!({})).await?;
    check!(
        "game/research",
        research["unlock_by_doing"]
            .as_array()
            .is_some_and(|v| !v.is_empty()),
        "2.0 trigger technologies are listed"
    );
    refused(
        c,
        "game/research",
        "research",
        json!({"technology":"automation"}),
        "needs|unlocks when",
    )
    .await?;
    refused(
        c,
        "game/research",
        "goal",
        json!({"item":"automation"}),
        "technology, not an item: labs research it with automation-science-pack.*call goal",
    )
    .await?;
    c.lua(r###"local f=game.forces.player f.technologies["steam-power"].researched=true f.technologies["electronics"].researched=true for _,e in pairs(game.surfaces[1].find_entities_filtered{type="character"}) do e.insert{name="iron-plate",count=100} e.insert{name="copper-plate",count=100} end"###).await?;
    refused(
        c,
        "game/research",
        "research",
        json!({"technology":"automation-science-pack"}),
        "unlocks when.*call goal with item automation-science-pack",
    )
    .await?;
    check_eq!(
        "game/research",
        c.tool("craft", json!({"recipe":"lab"})).await?["crafting"],
        json!(1),
        "crafting lab"
    );
    let lab = c.wait(&["crafting_done"]).await?;
    check_eq!(
        "game/research",
        lab["data"]["unlocked"],
        json!(["automation-science-pack"]),
        "lab crafted: {lab}"
    );
    check_eq!("game/research",c.lua(r###"rcon.print(game.forces.player.technologies["automation-science-pack"].researched)"###).await?.trim(),"true","hand crafting triggered research");
    Ok(())
}
