//! The second part of the game suite: the goal planner on made-up recipe graphs (`test_plan`), fluid line layouts on a pond, real
//! prototypes, goals from the real game data and the plan tool.
use super::Ctx;
use crate::suites::util::{list, modj, num, pins_agree, und, undefined};
use crate::{R, check, check_eq, check_match};
use regex::Regex;
use serde_json::{Value, json};

mod beside;
mod lines;
mod loops;

fn codes(p: &Value) -> Vec<Value> {
    list(&p["blockers"])
        .iter()
        .map(|b| b["code"].clone())
        .collect()
}

fn has_code(p: &Value, code: &str) -> bool {
    codes(p).contains(&json!(code))
}

fn texts(v: &Value) -> String {
    v.to_string()
}

/// `{...base, ...more}`.
fn merge(base: Value, more: Value) -> Value {
    let mut b = base;
    for (k, v) in more.as_object().into_iter().flatten() {
        b[k] = v.clone();
    }
    b
}

fn wet(more: Value) -> Value {
    merge(
        json!({
            "recipes": [
                {"name": "brew", "ingredients": [["water", 10, "fluid"], ["ore", 1]], "products": [["brew", 1]], "category": "mixing", "enabled": true},
                {"name": "dry-mix", "ingredients": [["ore", 2]], "products": [["dry-mix", 1]], "category": "mixing", "enabled": true},
                {"name": "boil", "ingredients": [["water", 10, "fluid"]], "products": [["steam", 10, "fluid"]], "category": "boiling", "enabled": true},
                {"name": "steamed", "ingredients": [["steam", 20, "fluid"]], "products": [["steamed", 1]], "category": "mixing", "enabled": true},
                {"name": "slag", "ingredients": [["lava", 10, "fluid"]], "products": [["slag", 1]], "category": "mixing", "enabled": true},
                {"name": "tar", "ingredients": [["crude", 10, "fluid"]], "products": [["tar", 1]], "category": "mixing", "enabled": true},
                {"name": "soak", "ingredients": [["water", 10, "fluid"]], "products": [["soak", 1]], "category": "mixing", "enabled": true},
                {"name": "rinse", "ingredients": [["water", 10, "fluid"]], "products": [["rinse", 1]], "category": "filtered", "enabled": true},
                {"name": "etch", "ingredients": [["acid", 10, "fluid"], ["water", 10, "fluid"]], "products": [["etch", 1]], "category": "duo", "enabled": true},
            ],
            "sources": ["ore"],
            "fluid_sources": ["crude"],
            "fluids": ["water", "steam", "lava", "crude", "acid"],
            "tiles": ["water", "acid"],
            "pumps": [{"name": "pump"}],
            "imports": {"water": ["nauvis"]},
            "machines": {
                "mixing": [{"name": "dry-mixer"}, {"name": "wet-mixer", "inputs": ["water", "steam", "crude"]}],
                "boiling": {"name": "boiler", "inputs": ["*"], "outputs": ["steam"]},
                // (A box filtered to the wrong fluid; a filtered and an unfiltered box competing: acid must take its own.)
                "filtered": {"name": "steam-only", "inputs": ["steam"]},
                "duo": {"name": "duo-mixer", "inputs": ["*", "acid"]},
            },
        }),
        more,
    )
}

fn oily(more: Value, cracks: bool) -> Value {
    wet(merge(
        json!({
            "recipes": [
                {"name": "adv", "ingredients": [["crude", 100, "fluid"], ["water", 50, "fluid"]], "products": [["heavy", 25, "fluid"], ["light", 45, "fluid"], ["gas", 55, "fluid"]], "category": "oilc", "energy": 5, "enabled": true},
                {"name": "hcrack", "ingredients": [["water", 30, "fluid"], ["heavy", 40, "fluid"]], "products": [["light", 30, "fluid"]], "category": "chem", "energy": 2, "enabled": cracks},
                {"name": "lcrack", "ingredients": [["water", 30, "fluid"], ["light", 30, "fluid"]], "products": [["gas", 20, "fluid"]], "category": "chem", "energy": 2, "enabled": cracks},
                {"name": "plast", "ingredients": [["gas", 20, "fluid"], ["coal", 1]], "products": [["plastic", 2]], "category": "chem", "energy": 1, "enabled": true},
            ],
            "sources": ["coal"], "fluid_sources": ["crude"], "fluids": ["water", "crude", "heavy", "light", "gas"], "tiles": ["water"], "pumps": [{"name": "pump"}], "imports": {},
            "machines": {"oilc": {"name": "refinery", "inputs": ["*", "*"], "outputs": ["*", "*", "*"]}, "chem": {"name": "chem-plant", "inputs": ["*", "*"], "outputs": ["*", "*"]}},
        }),
        more,
    ))
}

fn sorted_strings(v: &Value) -> Vec<String> {
    let mut s: Vec<String> = list(v)
        .iter()
        .map(|x| x.as_str().unwrap_or("").to_string())
        .collect();
    s.sort();
    s
}

fn recipe_row(plan: &Value, name: &str) -> Value {
    list(&plan["recipes"])
        .into_iter()
        .find(|r| r["recipe"] == name)
        .unwrap_or(Value::Null)
}

pub async fn run(c: &Ctx<'_>) -> R<()> {
    let game = &c.game;
    let resolve =
        async |item: &str, more: Value| -> R<Value> { game.test_plan(fixture(), item, more).await };

    let gear = resolve("gear", json!({})).await?;
    check_eq!(
        "game/planner",
        gear["recipe"],
        json!("gear-a"),
        "an unlocked recipe beats one that needs research"
    );
    check_eq!(
        "game/planner",
        gear["alternatives"],
        json!(["gear-a", "gear-b"]),
        "the other recipes are listed"
    );
    check_eq!(
        "game/planner",
        list(&gear["recipes"])
            .iter()
            .find(|r| r["item"] == "plate")
            .map(|r| r["recipe"].clone()),
        Some(json!("plate-b")),
        "a recipe with an ingredient nothing makes is passed over"
    );
    check_eq!(
        "game/planner",
        codes(&gear),
        Vec::<Value>::new(),
        "gear is feasible"
    );
    check_eq!(
        "game/planner",
        resolve("gear", json!({"recipe": "gear-b"})).await?["research"][0],
        json!("t-gear"),
        "a chosen recipe brings its research"
    );
    let part = resolve("gear", json!({"recipe": "plate-a"})).await?;
    check!(
        "game/planner",
        part["recipe"] == "gear-a" && recipe_row(&part, "plate-a") != Value::Null,
        "a part's recipe can be chosen ({})",
        part["recipes"]
    );
    let a = resolve("a", json!({})).await?;
    check_eq!(
        "game/planner",
        codes(&a),
        Vec::<Value>::new(),
        "a cycle is avoided when another recipe breaks it"
    );
    check!(
        "game/planner",
        list(&a["recipes"])
            .iter()
            .any(|r| r["recipe"] == "b-from-ore"),
        "b comes from ore, not from a"
    );
    check!(
        "game/planner",
        has_code(&resolve("x", json!({})).await?, "CYCLE"),
        "a pure cycle is blocked, not expanded forever"
    );
    check!(
        "game/planner",
        has_code(&resolve("widget", json!({})).await?, "NO_SOURCE"),
        "an ingredient nothing makes blocks"
    );
    check_eq!(
        "game/planner",
        list(&resolve("chip", json!({})).await?["research"]),
        vec![json!("t1"), json!("t2"), json!("t3")],
        "research comes prerequisites first"
    );
    check!(
        "game/planner",
        has_code(&resolve("goo", json!({})).await?, "UNKNOWN_CAPABILITY"),
        "a recipe no machine can make blocks"
    );
    check_eq!(
        "game/planner",
        resolve("dust", json!({})).await?["recipe"],
        json!("z-dust-slow"),
        "a recipe that can't be made on this surface is passed over"
    );
    check!(
        "game/planner",
        has_code(
            &resolve("dust", json!({"recipe": "moon-dust"})).await?,
            "NO_VALID_SURFACE"
        ),
        "and blocks when chosen"
    );
    // What a product entry gives on average: an extra count, its own roll, and its range of a roll the products share. 60 nuggets a minute
    // are 60 crafts of 1.5, 0.25 or 0.5 of one.
    let chancy = json!({"recipes": [
        {"name": "extra", "ingredients": [["ore", 1]], "products": [{"name": "extra", "amount": 1, "extra_count_fraction": 0.5}], "enabled": true},
        {"name": "rare", "ingredients": [["ore", 1]], "products": [{"name": "rare", "amount": 1, "independent_probability": 0.25}], "enabled": true},
        {"name": "split", "ingredients": [["ore", 1]], "products": [{"name": "split", "amount": 1, "shared_probability": {"min": 0.25, "max": 0.75}}], "enabled": true},
    ], "sources": ["ore"]});
    for (item, want) in [("extra", 40.0), ("rare", 240.0), ("split", 120.0)] {
        let p = game.test_plan(chancy.clone(), item, json!({})).await?;
        check!(
            "game/planner",
            (num(&p["recipes"][0]["crafts"]) - want).abs() < 1e-6,
            "{item} takes {want} crafts a minute ({})",
            p["recipes"]
        );
    }
    // Hand-crafting for a count goes by what a craft gives for certain: nothing for a roll, the low end of a range.
    let hand = modj(
        c.server,
        "local h=mod('handcraft') local function p(t) local r={products={t}} return {h.makes(r,'x'),h.sure(r,'x')} end \
         rcon.print(helpers.table_to_json({p{name='x',amount=1,extra_count_fraction=0.5},p{name='x',amount=2,independent_probability=0.25},p{name='x',amount_min=1,amount_max=3}}))",
    )
    .await?;
    let hand: Vec<f64> = list(&hand).iter().flat_map(list).map(|v| num(&v)).collect();
    check_eq!(
        "game/planner",
        hand,
        vec![1.5, 1.0, 0.5, 0.0, 2.0, 1.0],
        "average and sure amounts"
    );
    let rate = resolve("gear", json!({"rate": 120})).await?;
    check_eq!(
        "game/planner",
        list(&rate["recipes"])
            .iter()
            .find(|r| r["recipe"] == "gear-a")
            .map(|r| r["count"].clone()),
        Some(json!(2)),
        "machine counts follow the rate"
    );
    check_eq!(
        "game/planner",
        list(&resolve("gear", json!({"supplied": ["plate"]})).await?["raw"])
            .first()
            .map(|r| r["supplied"].clone()),
        Some(json!(true)),
        "supplied items aren't expanded"
    );
    // A recipe by another name that gives only the item, from strictly less in no more steps, beats the item's own. One that
    // takes something else (casting), gives it by chance or beside other things (recycling) doesn't, however small.
    let boards = json!({
        "recipes": [
            {"name": "board", "ingredients": [["sheet", 2], ["wafer", 1]], "products": [["board", 2]], "enabled": true},
            {"name": "board-cast", "ingredients": [["melt", 1]], "products": [["board", 1]], "enabled": true},
            {"name": "board-iron", "ingredients": [["sheet", 2]], "products": [["board", 1]], "enabled": true},
            {"name": "sheet", "ingredients": [["ore", 1]], "products": [["sheet", 1]], "enabled": true},
            {"name": "wafer", "ingredients": [["wood", 1]], "products": [["wafer", 1]], "enabled": true},
            {"name": "cog", "ingredients": [["sheet", 1], ["wafer", 1]], "products": [["cog", 1]], "enabled": true},
            {"name": "cog-and-slag", "ingredients": [["ore", 1]], "products": [["cog", 1], ["slag", 1]], "enabled": true},
            {"name": "cog-shared", "ingredients": [["ore", 1]],
             "products": [{"name": "cog", "amount": 1, "shared_probability": {"min": 0, "max": 0.25}}], "enabled": true},
            {"name": "cog-scrapped", "ingredients": [["ore", 1]],
             "products": [{"name": "cog", "amount": 1, "probability": 0.25}], "enabled": true},
        ],
        "sources": ["ore", "wood", "melt"],
    });
    let board = game.test_plan(boards.clone(), "board", json!({})).await?;
    check_eq!(
        "game/planner",
        board["recipe"],
        json!("board-iron"),
        "the recipe that needs no wood ({})",
        board["recipes"]
    );
    check_eq!(
        "game/planner",
        board["alternatives"],
        json!(["board", "board-cast", "board-iron"]),
        "the others are still listed"
    );
    check_eq!(
        "game/planner",
        game.test_plan(boards, "cog", json!({})).await?["recipe"],
        json!("cog"),
        "recycling and by-products don't take the item's own recipe's place"
    );
    // Imports: what this surface can't give but another planet does is asked of the owner, the highest such item in the chain (plates,
    // not ore), 10 minutes at the rate it's needed; never the goal's own item, and not below an item this surface gives another way
    // (that stays a missing source).
    // The same recipes on two worlds: the iron one where there is ore, the gold one where there is none.
    let world = |sources: Value| {
        json!({
            "recipes": [
                {"name": "card", "ingredients": [["sheet", 2], ["wafer", 1]], "products": [["card", 2]], "enabled": true},
                {"name": "card-iron", "ingredients": [["sheet", 2]], "products": [["card", 1]], "enabled": true},
                {"name": "card-gold", "ingredients": [["gold", 1], ["wafer", 1]], "products": [["card", 1]], "enabled": true},
                {"name": "sheet", "ingredients": [["ore", 1]], "products": [["sheet", 1]], "enabled": true},
                {"name": "wafer", "ingredients": [["wood", 1]], "products": [["wafer", 1]], "enabled": true},
            ],
            "sources": sources,
        })
    };
    for (sources, want) in [
        (json!(["ore", "wood"]), "card-iron"),
        (json!(["gold", "wood"]), "card-gold"),
        // (With no ore both take it from elsewhere, and the own one takes half as much of it: it stays.)
        (json!(["wood"]), "card"),
    ] {
        check_eq!(
            "game/planner",
            game.test_plan(world(sources.clone()), "card", json!({}))
                .await?["recipe"],
            json!(want),
            "the recipe whose materials are here ({sources})"
        );
    }
    // Only the recipes usable now are named beside the chosen one, four and then "+n".
    let mut many = vec![
        json!({"name": "knob", "ingredients": [["ore", 1]], "products": [["knob", 1]], "enabled": true}),
    ];
    for i in 1..=60 {
        many.push(json!({"name": format!("knob-{i:02}"), "ingredients": [["ore", 2]], "products": [["knob", 1]], "enabled": i <= 6}));
    }
    let knob = game
        .test_plan(
            json!({"recipes": many, "sources": ["ore"]}),
            "knob",
            json!({}),
        )
        .await?;
    let line = list(&knob["trace"])
        .iter()
        .filter_map(|l| l.as_str().map(str::to_string))
        .find(|l| l.starts_with("knob: recipe"))
        .unwrap_or_default();
    check!(
        "game/planner",
        line.starts_with("knob: recipe knob (or knob-01, knob-02, knob-03, knob-04, +2), ")
            && line.len() < 120,
        "a plan line names a few usable recipes only: {line}"
    );
    let far = json!({
        "planet": "moon",
        "recipes": [
            {"name": "cog", "ingredients": [["plate", 2]], "products": [["cog", 1]], "enabled": true},
            {"name": "plate", "ingredients": [["far-ore", 1]], "products": [["plate", 1]], "enabled": true},
            {"name": "home-plate", "ingredients": [["far-ore", 1]], "products": [["home-plate", 1]], "enabled": true},
            {"name": "bar", "ingredients": [["home-plate", 1]], "products": [["bar", 1]], "enabled": true},
        ],
        "imports": {"plate": ["nauvis", "vulcanus"], "far-ore": ["nauvis"], "home-plate": ["nauvis"]},
        "native": ["home-plate"],
    });
    let far_plan = async |item: &str| game.test_plan(far.clone(), item, json!({})).await;
    let cog = far_plan("cog").await?;
    let cog_import = list(&cog["blockers"])
        .into_iter()
        .find(|b| b["code"] == "NEEDS_IMPORT")
        .unwrap_or(Value::Null);
    check_eq!(
        "game/imports",
        codes(&cog),
        vec![json!("NEEDS_IMPORT")],
        "only the import blocks the cog ({})",
        cog["blockers"]
    );
    check_eq!(
        "game/imports",
        cog_import["what"],
        json!("plate"),
        "the plate is imported, not its ore"
    );
    check_eq!(
        "game/imports",
        cog_import["count"],
        json!(1200),
        "10 minutes of 120 plates/min"
    );
    check_eq!(
        "game/imports",
        cog_import["text"],
        json!(
            "needs plate, which can't be made on moon: ask your owner to bring 1200 (found on nauvis, vulcanus), then ask me again"
        ),
        "the text"
    );
    check_eq!(
        "game/imports",
        cog["ask_owner"],
        json!({"item": "plate", "count": 1200, "planets": ["nauvis", "vulcanus"]}),
        "the plan says what to ask the owner for"
    );
    check!(
        "game/imports",
        list(&cog["raw"]).iter().any(|r| r["item"] == "plate")
            && !list(&cog["raw"]).iter().any(|r| r["item"] == "far-ore"),
        "the import is a raw input"
    );
    let plate_goal = far_plan("plate").await?;
    check_eq!(
        "game/imports",
        list(&plate_goal["blockers"])
            .iter()
            .find(|b| b["code"] == "NEEDS_IMPORT")
            .map(|b| b["what"].clone()),
        Some(json!("far-ore")),
        "a goal's own item is never the import"
    );
    let bar = far_plan("bar").await?;
    check!(
        "game/imports",
        has_code(&bar, "NO_SOURCE") && !has_code(&bar, "NEEDS_IMPORT"),
        "no import below an item made here another way ({})",
        bar["blockers"]
    );
    check_eq!(
        "game/imports",
        und(&resolve("widget", json!({})).await?, "ask_owner"),
        undefined(),
        "a graph without imports asks for nothing"
    );
    // The machine is made of what it makes (assemblers and circuits): it only needs its research, it's hand-crafted.
    let boot = json!({
        "recipes": [
            {"name": "assembler", "ingredients": [["chip", 2]], "products": [["assembler", 1]]},
            {"name": "chip", "ingredients": [["ore", 1]], "products": [["chip", 1]], "enabled": true},
        ],
        "technologies": [{"name": "automation", "unlocks": ["assembler"]}],
        "sources": ["ore"],
        "machines": {"crafting": {"name": "assembler", "unlocked": false, "item": "assembler"}},
    });
    let chip = game.test_plan(boot, "chip", json!({})).await?;
    check_eq!(
        "game/imports",
        codes(&chip),
        Vec::<Value>::new(),
        "a machine made of its own product isn't a cycle"
    );
    check_eq!(
        "game/imports",
        list(&chip["research"]),
        vec![json!("automation")],
        "it needs the machine's research"
    );
    // A pack where everything turns into everything (crushing, matter, recycling): 24 items, each made from any other or smelted from ore.
    // Every result met a cycle and none was kept, so one plan walked the whole tree 12 deep and the game hung for good; now it answers at
    // once, with the direct recipes.
    let n = 24;
    let mut loops = Vec::new();
    for k in 0..n {
        loops.push(json!({"name": format!("z-smelt-{k}"), "ingredients": [["ore", 1]], "products": [[format!("i{k}"), 1]], "enabled": true}));
        for j in (0..n).filter(|j| *j != k) {
            loops.push(json!({"name": format!("a-turn-{j}-{k}"), "ingredients": [[format!("i{j}"), 1]], "products": [[format!("i{k}"), 1]], "enabled": true}));
        }
    }
    // (Reached two ways - the top takes two of them - so a looped answer kept for one route is never used inside the loop it came from.)
    loops.push(json!({"name": "top", "ingredients": [["i0", 1], ["i1", 1]], "products": [["top", 1]], "enabled": true}));
    let started = std::time::Instant::now();
    let looped = game
        .test_plan(
            json!({"recipes": loops, "sources": ["ore"]}),
            "top",
            json!({}),
        )
        .await?;
    let took = started.elapsed().as_secs_f64();
    check!(
        "game/planner",
        codes(&looped).is_empty(),
        "every item made from every other is planned: {}",
        looped["blockers"]
    );
    crate::timing::limit(
        "game/planner",
        took < 5.0,
        format!("every item made from every other is planned at once: {took:.1} s"),
    )?;
    check!(
        "game/planner",
        ["z-smelt-0", "z-smelt-1"]
            .iter()
            .all(|n| list(&looped["recipes"]).iter().any(|r| r["recipe"] == *n)),
        "the direct recipes are chosen ({})",
        looped["recipes"]
    );
    // A way cut for being too many steps away says nothing about the same item nearer the goal: the long way round to `part`
    // meets `engine` 11 steps down, where the rods of its recipe are too far. One step down they are two ordinary steps.
    let step = |name: &str, takes: &str, gives: &str| json!({"name": name, "ingredients": [[takes, 1]], "products": [[gives, 1]], "enabled": true});
    let mut far = vec![
        json!({"name": "top", "ingredients": [["part", 1], ["engine", 1]], "products": [["top", 1]], "enabled": true}),
        step("a-around", "c1", "part"),
        step("b-direct", "ore", "part"),
        step("engine", "void", "engine"),
        step("engine-of-rods", "rod", "engine"),
        step("rod", "ingot", "rod"),
        step("ingot", "ore", "ingot"),
        step("c9", "engine", "c9"),
    ];
    far.extend((1..9).map(|k| step(&format!("c{k}"), &format!("c{}", k + 1), &format!("c{k}"))));
    let near = game
        .test_plan(
            json!({"recipes": far, "sources": ["ore"]}),
            "top",
            json!({}),
        )
        .await?;
    check!(
        "game/planner",
        codes(&near).is_empty()
            && list(&near["recipes"])
                .iter()
                .any(|r| r["recipe"] == "engine-of-rods"),
        "an item met too far down is weighed again nearer the goal: {:?} in {}",
        near["blockers"],
        near["trace"]
    );
    loops::loops(c).await?;
    lines::lines(c).await?;
    beside::beside(c).await?;
    super::fluid::fluid_lines_and_goals(c).await
}

/// The made-up recipe graph most planner cases run on.
fn fixture() -> Value {
    json!({
        "recipes": [
            {"name": "gear-a", "ingredients": [["plate", 2]], "products": [["gear", 1]], "enabled": true},
            {"name": "gear-b", "ingredients": [["plate", 1]], "products": [["gear", 1]]},
            {"name": "plate-a", "ingredients": [["unobtainium", 1]], "products": [["plate", 1]], "enabled": true},
            {"name": "plate-b", "ingredients": [["ore", 1]], "products": [["plate", 1]], "enabled": true},
            {"name": "a-from-b", "ingredients": [["b", 1]], "products": [["a", 1]], "enabled": true},
            {"name": "b-from-a", "ingredients": [["a", 1]], "products": [["b", 1]], "enabled": true},
            {"name": "b-from-ore", "ingredients": [["ore", 1]], "products": [["b", 1]], "enabled": true},
            {"name": "x-from-y", "ingredients": [["y", 1]], "products": [["x", 1]], "enabled": true},
            {"name": "y-from-x", "ingredients": [["x", 1]], "products": [["y", 1]], "enabled": true},
            {"name": "widget", "ingredients": [["nothing", 1]], "products": [["widget", 1]], "enabled": true},
            {"name": "chip", "ingredients": [["gear", 1]], "products": [["chip", 1]]},
            {"name": "goo", "ingredients": [["ore", 1]], "products": [["goo", 1]], "category": "chemistry", "enabled": true},
            {"name": "moon-dust", "ingredients": [["ore", 1]], "products": [["dust", 1]], "enabled": true},
            {"name": "z-dust-slow", "ingredients": [["ore", 5]], "products": [["dust", 1]], "enabled": true},
        ],
        "technologies": [
            {"name": "t1"},
            {"name": "t2", "prerequisites": ["t1"]},
            {"name": "t3", "prerequisites": ["t2"], "unlocks": ["chip"]},
            {"name": "t-gear", "unlocks": ["gear-b"]},
        ],
        "sources": ["ore"],
        "wrong_surface": ["moon-dust"],
    })
}
