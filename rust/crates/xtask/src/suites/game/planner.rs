//! The second part of the game suite: the goal planner on made-up recipe graphs (`test_plan`), fluid line layouts on a pond, real
//! prototypes, goals from the real game data and the plan tool.
use super::Ctx;
use crate::suites::util::{list, modj, num, pins_agree, und, undefined};
use crate::{R, check, check_eq, check_match};
use regex::Regex;
use serde_json::{Value, json};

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
        took < 5.0 && codes(&looped).is_empty(),
        "every item made from every other is planned at once: {took:.1} s, {}",
        looped["blockers"]
    );
    check!(
        "game/planner",
        ["z-smelt-0", "z-smelt-1"]
            .iter()
            .all(|n| list(&looped["recipes"]).iter().any(|r| r["recipe"] == *n)),
        "the direct recipes are chosen ({})",
        looped["recipes"]
    );
    // Fluids (typed ingredients, ["name", amount, "fluid"]): a tile of the fluid with a pump taking it is a raw source; no tile,
    // NO_SOURCE (never an import); only a pump filtered to another fluid, NO_PUMP; a fluid a recipe makes is expanded through it; a fluid
    // resource is mined; of two machines of a category the one with a fluid box for the recipe's fluid is chosen (none: NO_FLUID_INPUT).
    // Planned, then refused by the executor.
    let wet_plan = async |item: &str, more: Value| game.test_plan(wet(more), item, json!({})).await;
    let brew = wet_plan("brew", json!({})).await?;
    let pumped_water = list(&brew["raw"])
        .into_iter()
        .find(|r| r["item"] == "water")
        .unwrap_or(Value::Null);
    check_eq!(
        "game/fluids",
        codes(&brew),
        Vec::<Value>::new(),
        "a tile and a pump give water ({})",
        brew["blockers"]
    );
    check!(
        "game/fluids",
        !crate::case::falsy(&pumped_water["fluid"])
            && pumped_water["source"]["kind"] == "pump"
            && pumped_water["source"]["pump_entity"] == "pump",
        "water is a pumped raw fluid ({pumped_water})"
    );
    check_eq!(
        "game/fluids",
        list(&brew["recipes"])
            .iter()
            .find(|r| r["recipe"] == "brew")
            .map(|r| r["machine"].clone()),
        Some(json!("wet-mixer")),
        "the machine with a water input is chosen"
    );
    check_eq!(
        "game/fluids",
        list(&brew["refused"])
            .iter()
            .map(|r| json!([r["recipe"], r["code"]]))
            .collect::<Vec<_>>(),
        vec![json!(["brew", "UNKNOWN_CAPABILITY"])],
        "the executor still refuses fluid recipes"
    );
    check_match!(
        "game/fluids",
        list(&brew["refused"])
            .first()
            .map(|r| r["text"].as_str().unwrap_or("").to_string())
            .unwrap_or_default(),
        "isn't supported yet",
        "and says execution isn't supported yet"
    );
    let dry = wet_plan("dry-mix", json!({})).await?;
    check_eq!(
        "game/fluids",
        list(&dry["recipes"]).first().map(|r| r["machine"].clone()),
        Some(json!("dry-mixer")),
        "an item recipe keeps the category's first machine"
    );
    check_eq!(
        "game/fluids",
        list(&dry["refused"]),
        Vec::<Value>::new(),
        "an item recipe isn't refused"
    );
    let no_tile = wet_plan("brew", json!({"tiles": []})).await?;
    check_eq!(
        "game/fluids",
        codes(&no_tile),
        vec![json!("NO_SOURCE")],
        "no water tile: no source, never an import ({})",
        no_tile["blockers"]
    );
    check_eq!(
        "game/fluids",
        und(&no_tile, "ask_owner"),
        undefined(),
        "a fluid is never asked of the owner"
    );
    let wrong_pump = wet_plan(
        "brew",
        json!({"pumps": [{"name": "lava-pump", "fluid": "lava"}]}),
    )
    .await?;
    check_eq!(
        "game/fluids",
        codes(&wrong_pump),
        vec![json!("NO_PUMP")],
        "only a lava pump: no pump for water ({})",
        wrong_pump["blockers"]
    );
    let steamed = wet_plan("steamed", json!({})).await?;
    check_eq!(
        "game/fluids",
        codes(&steamed),
        Vec::<Value>::new(),
        "steam is made from pumped water ({})",
        steamed["blockers"]
    );
    check_eq!(
        "game/fluids",
        list(&steamed["recipes"])
            .iter()
            .map(|r| r["recipe"].clone())
            .collect::<Vec<_>>(),
        vec![json!("boil"), json!("steamed")],
        "a recipe-made fluid expands through its producer"
    );
    check!(
        "game/fluids",
        list(&steamed["raw"])
            .iter()
            .any(|r| r["item"] == "water" && r["source"]["kind"] == "pump"),
        "down to the pumped water"
    );
    let slag = wet_plan("slag", json!({"tiles": ["lava"]})).await?;
    check!(
        "game/fluids",
        has_code(&slag, "NO_FLUID_INPUT") && !has_code(&slag, "UNKNOWN_CAPABILITY"),
        "no mixer takes lava ({})",
        slag["blockers"]
    );
    // The one shape fluid lines build (one pumped fluid in, items out, one machine) isn't refused; more machines are.
    check_eq!(
        "game/fluids",
        list(&wet_plan("soak", json!({})).await?["refused"]),
        Vec::<Value>::new(),
        "one pumped fluid into one machine is built"
    );
    // A row of machines (commit 4): the rate takes 2 mixers, built as a row on one header; a rate beyond a row's 8 machines is a
    // RATE_LIMIT refusal naming the most that can be asked, before anything is built.
    let soak_many = game
        .test_plan(wet(json!({})), "soak", json!({"rate": 120}))
        .await?;
    check_eq!(
        "game/fluids",
        vec![
            json!(list(&soak_many["refused"]).len()),
            soak_many["recipes"][0]["count"].clone()
        ],
        vec![json!(0), json!(2)],
        "two machines are built as a row ({})",
        soak_many["refused"]
    );
    let soak_too_many = list(
        &game
            .test_plan(wet(json!({})), "soak", json!({"rate": 600}))
            .await?["refused"],
    );
    let row_limit = Regex::new(r"a row is at most 8 machines.*ask for at most 8/s")
        .map_err(|e| e.to_string())?;
    check!(
        "game/fluids",
        soak_too_many
            .first()
            .is_some_and(|r| r["code"] == "RATE_LIMIT"
                && row_limit.is_match(r["text"].as_str().unwrap_or(""))),
        "too many machines for a row: {}",
        json!(soak_too_many)
    );
    // A fluid made by another recipe is a link of a chain (commit 6): boil's steam piped into the machine that makes steamed: built,
    // from its first stage.
    let steamed_small = game
        .test_plan(wet(json!({})), "steamed", json!({"rate": 6}))
        .await?;
    check_eq!(
        "game/fluids",
        list(&steamed_small["refused"]),
        Vec::<Value>::new(),
        "a chain of fluid links is built ({})",
        steamed_small["refused"]
    );
    // (A stage that needs several machines isn't built in a chain: RATE_LIMIT, naming the stage.)
    check!(
        "game/fluids",
        list(&steamed["refused"])
            .iter()
            .any(|r| r["code"] == "RATE_LIMIT"
                && r["text"]
                    .as_str()
                    .unwrap_or("")
                    .contains("a stage of several machines isn't built in a chain yet")),
        "a many-machine stage is refused: {}",
        texts(&steamed["refused"])
            .chars()
            .take(300)
            .collect::<String>()
    );
    // An item made by one stage and taken by the next isn't piped: refused, naming the link.
    let pressed = game
        .test_plan(
            wet(json!({
                "recipes": [
                    {"name": "cast1", "ingredients": [["water", 10, "fluid"]], "products": [["ingot", 1]], "category": "mixing", "enabled": true},
                    {"name": "press", "ingredients": [["ingot", 1], ["water", 10, "fluid"]], "products": [["slab", 1]], "category": "mixing", "enabled": true},
                ],
                "tiles": ["water"], "pumps": [{"name": "pump"}], "fluids": ["water"], "sources": [], "imports": {},
                "machines": {"mixing": {"name": "wet-mixer", "inputs": ["water"], "outputs": []}},
            })),
            "slab",
            json!({}),
        )
        .await?;
    let piped = Regex::new(r"gives stage \d the item ingot \(only fluid links are piped\)")
        .map_err(|e| e.to_string())?;
    check!(
        "game/fluids",
        list(&pressed["refused"])
            .iter()
            .any(|r| piped.is_match(r["text"].as_str().unwrap_or(""))),
        "an item link isn't piped: {}",
        texts(&pressed["refused"])
            .chars()
            .take(400)
            .collect::<String>()
    );
    // Items going in with the fluid: built only with a proven supply (a raw the plan has as supplied: the base's, or an output chest of
    // another goal, which goals.add marks before it plans); an ore that is only minable, or another recipe's product, isn't one.
    check_match!(
        "game/fluids",
        list(&brew["refused"])
            .first()
            .map(|r| r["text"].as_str().unwrap_or("").to_string())
            .unwrap_or_default(),
        "no proven supply of ore",
        "an item with no proven supply is named ({})",
        brew["refused"]
    );
    let brew_fed = game
        .test_plan(wet(json!({})), "brew", json!({"supplied": ["ore"]}))
        .await?;
    check_eq!(
        "game/fluids",
        vec![json!(codes(&brew_fed)), json!(list(&brew_fed["refused"]))],
        vec![json!([]), json!([])],
        "water and a supplied item are built ({})",
        brew_fed["refused"]
    );
    // Lava and calcite make molten metal, a fluid: one stage with a fluid output is built (a tank at the machine's port); a second stage
    // taking the molten metal (casting plates) is the next machine of a chain, its fluid piped from the first's output port (commit 6).
    let forge_recipes = json!([{"name": "forge", "ingredients": [["lava", 10, "fluid"], ["calcite", 1]], "products": [["molten", 10, "fluid"]], "category": "mixing", "enabled": true}]);
    let molten_machines = json!({"mixing": {"name": "wet-mixer", "inputs": ["lava", "molten"], "outputs": ["molten"]}});
    let forge = game
        .test_plan(
            wet(json!({"recipes": forge_recipes, "tiles": ["lava"], "pumps": [{"name": "pump"}], "fluids": ["lava", "molten"], "sources": ["calcite"], "imports": {}, "machines": molten_machines})),
            "molten",
            json!({"supplied": ["calcite"]}),
        )
        .await?;
    check_eq!(
        "game/fluids",
        list(&forge["refused"]),
        Vec::<Value>::new(),
        "one stage with a fluid output is built, into a tank ({})",
        forge["refused"]
    );
    let fg = &forge["graph"];
    check!(
        "game/fluids",
        !fg.is_null()
            && list(&fg["stages"]).len() == 1
            && list(&fg["edges"]).is_empty()
            && list(&fg["terminals"]).len() == 1
            && fg["terminals"][0]["kind"] == "fluid"
            && fg["terminals"][0]["name"] == "molten",
        "the one stage ends in a fluid terminal ({fg})"
    );
    let cast_recipes = json!([
        {"name": "forge", "ingredients": [["lava", 10, "fluid"], ["calcite", 1]], "products": [["molten", 10, "fluid"]], "category": "mixing", "enabled": true},
        {"name": "cast", "ingredients": [["molten", 20, "fluid"]], "products": [["plate", 2]], "category": "mixing", "enabled": true},
    ]);
    let cast = game
        .test_plan(
            wet(json!({"recipes": cast_recipes, "tiles": ["lava"], "pumps": [{"name": "pump"}], "fluids": ["lava", "molten"], "sources": ["calcite"], "imports": {}, "machines": molten_machines})),
            "plate",
            json!({"supplied": ["calcite"]}),
        )
        .await?;
    let cg = &cast["graph"];
    check!(
        "game/fluids",
        !cg.is_null()
            && list(&cg["stages"]).len() == 2
            && list(&cg["edges"]).len() == 1
            && cg["edges"][0]["kind"] == "fluid"
            && cg["edges"][0]["name"] == "molten"
            && list(&cg["terminals"]).len() == 1
            && cg["terminals"][0]["name"] == "plate"
            && cg["terminals"][0]["kind"] == "item",
        "the graph has a typed fluid link and an item terminal ({cg})"
    );
    check_eq!(
        "game/fluids",
        list(&cast["refused"]),
        Vec::<Value>::new(),
        "forge then cast is one chain of fluid links, built ({})",
        cast["refused"]
    );
    check_match!(
        "game/fluids",
        cast["graph_text"].as_str().unwrap_or(""),
        r"stage \d (forge|cast), stage \d (forge|cast).*links: stage \d -fluid molten-> stage \d.*ends in plate \(item, a chest\)",
        "the graph says it"
    );
    // More stages than the bound are not linked.
    let too_deep = c
        .modlua(concat!(
            "local G = mod('goals') local p = {recipes = {}} ",
            "for i = 1, 5 do p.recipes[i] = {recipe = \"r\" .. i, ins = {}, outs = {}} end local g, why = G.fluid_graph(p) rcon.print(helpers.table_to_json({g = g ~= nil, why = why}))",
        ))
        .await?;
    let too_deep: Value = serde_json::from_str(too_deep.trim().lines().last().unwrap_or(""))
        .map_err(|e| format!("not JSON ({e}): {too_deep}"))?;
    check!(
        "game/fluids",
        too_deep["g"] == json!(false)
            && too_deep["why"].as_str().unwrap_or("").contains("at most 4"),
        "five stages are too many ({too_deep})"
    );
    // Co-products (commit 7): advanced oil processing makes heavy and light oil beside petroleum gas in the same crafts. The plan gives
    // each a consumer (cracking: heavy into light, light into petroleum gas), solves the crafts so every fluid balances to nothing, and
    // sizes the water the crackers take.
    let oil_plan = async |more: Value, cracks: bool, rate: f64| -> R<Value> {
        game.test_plan(
            oily(more, cracks),
            "plastic",
            json!({"rate": rate, "supplied": ["coal"]}),
        )
        .await
    };
    let adv_plan = oil_plan(json!({}), true, 120.0).await?;
    // 1 plastic craft a second asks 20 gas a second: r = 20 / 97.5 refinery crafts a second (12.31 a minute), a third of the light from the heavy.
    let crafts: Vec<Value> = ["adv", "hcrack", "lcrack", "plast"]
        .iter()
        .map(|n| recipe_row(&adv_plan, n)["crafts"].clone())
        .collect();
    check_eq!(
        "game/oil",
        codes(&adv_plan),
        Vec::<Value>::new(),
        "the plan has no blocker ({})",
        adv_plan["blockers"]
    );
    let near = |v: &Value, want: f64, tol: f64| v.as_f64().is_some_and(|x| (x - want).abs() < tol);
    check!(
        "game/oil",
        crafts.iter().all(Value::is_number)
            && near(&crafts[0], 12.3077, 0.01)
            && near(&crafts[1], 7.6923, 0.01)
            && near(&crafts[2], 26.1538, 0.01)
            && near(&crafts[3], 60.0, 0.01),
        "refinery, both crackers and the plant are sized to balance: {}",
        json!(crafts)
    );
    for f in list(&adv_plan["flows"])
        .iter()
        .filter(|x| ["heavy", "light", "gas"].contains(&x["fluid"].as_str().unwrap_or("")))
    {
        check!(
            "game/oil",
            (num(&f["made"]) - num(&f["used"])).abs() < 0.001 * num(&f["made"]).max(1.0),
            "{} made is used: {f}",
            f["fluid"]
        );
    }
    let water_raw = list(&adv_plan["raw"])
        .into_iter()
        .find(|r| r["item"] == "water")
        .unwrap_or(Value::Null);
    check!(
        "game/oil",
        !water_raw.is_null() && (num(&water_raw["rate"]) / 60.0 - 27.18).abs() < 0.05,
        "the water the refinery and both crackers take is sized ({water_raw})"
    );
    // No cracking recipe to be had: the heavy oil has nowhere to go; refused before anything is built, naming the fluid and the surplus a second.
    let stuck = oil_plan(json!({}), false, 120.0).await?;
    let stuck_text = list(&stuck["blockers"])
        .iter()
        .map(|b| b["text"].as_str().unwrap_or("").to_string())
        .collect::<Vec<_>>()
        .join(" | ");
    check!(
        "game/oil",
        has_code(&stuck, "NO_OUTLET")
            && stuck_text.contains("No sustainable outlet for heavy: 9.09 units/s surplus"),
        "heavy oil with no cracker is refused with its surplus ({stuck_text})"
    );
    // A recipe that turns the co-product into what the refinery takes is a ring: refused.
    let ring = oil_plan(
        json!({"recipes": [
            {"name": "adv", "ingredients": [["crude", 100, "fluid"], ["water", 50, "fluid"]], "products": [["heavy", 25, "fluid"], ["gas", 55, "fluid"]], "category": "oilc", "energy": 5, "enabled": true},
            {"name": "back", "ingredients": [["heavy", 25, "fluid"]], "products": [["crude", 25, "fluid"]], "category": "chem", "energy": 1, "enabled": true},
            {"name": "plast", "ingredients": [["gas", 20, "fluid"], ["coal", 1]], "products": [["plastic", 2]], "category": "chem", "energy": 1, "enabled": true},
        ]}),
        true,
        120.0,
    )
    .await?;
    check!(
        "game/oil",
        has_code(&ring, "UNSUPPORTED_LOOP"),
        "a ring of recipes is refused ({})",
        ring["blockers"]
    );
    // One recipe taking a well's fluid and a pumped one (a second fluid input is a net of its own): planned by the graph path, no refusal.
    let duo = game
        .test_plan(
            wet(json!({
                "recipes": [{"name": "duo", "ingredients": [["crude", 10, "fluid"], ["water", 10, "fluid"]], "products": [["goo", 1]], "category": "mixing", "enabled": true}],
                "fluid_sources": ["crude"], "fluid_miner": "pumpjack", "fluids": ["water", "crude"], "tiles": ["water"], "pumps": [{"name": "pump"}], "imports": {},
                "machines": {"mixing": {"name": "wet-mixer", "inputs": ["*", "*"], "outputs": []}},
            })),
            "goo",
            json!({"rate": 60}),
        )
        .await?;
    check_eq!(
        "game/oil",
        list(&duo["refused"]),
        Vec::<Value>::new(),
        "one recipe with a second fluid input is built as a graph ({})",
        duo["refused"]
    );
    check_eq!(
        "game/oil",
        duo["graph_shape"]["nets"],
        json!(["pump:water:1"]),
        "its water is a net of its own"
    );
    // The layout is a graph now (commit 7), with a pumpjack for the crude oil: at a rate one refinery makes, nothing is refused, and the
    // graph is four machines (refinery, heavy cracker, light cracker, plant), a pumped water net for each of the first three and a merge
    // each for the light oil and the petroleum gas.
    let graph_plan = oil_plan(json!({"fluid_miner": "pumpjack"}), true, 60.0).await?;
    check_eq!(
        "game/oil",
        list(&graph_plan["refused"]),
        Vec::<Value>::new(),
        "the co-product topology is built, not refused ({})",
        graph_plan["refused"]
    );
    check_eq!(
        "game/oil",
        graph_plan["graph_shape"]["stages"],
        json!(["adv", "hcrack", "lcrack", "plast"]),
        "four machines in dependency order ({})",
        graph_plan["graph_shape"]
    );
    check_eq!(
        "game/oil",
        sorted_strings(&graph_plan["graph_shape"]["nets"]),
        vec![
            "join:gas:4",
            "join:light:3",
            "pump:water:1",
            "pump:water:2",
            "pump:water:3"
        ],
        "a water pump per machine and two merges ({})",
        graph_plan["graph_shape"]
    );
    check_eq!(
        "game/oil",
        sorted_strings(&graph_plan["graph_shape"]["link_outs"]),
        vec!["gas", "heavy", "light"],
        "the refinery pipes three fluids on"
    );
    // A rate one refinery can't make (1.03 machines' worth): the stage is a row of two machines, the second branching from the net the
    // first is on; each has a pump of its own for its water, and the fluids it makes are merged into the nets of the stages that take them.
    let too_much = oil_plan(json!({"fluid_miner": "pumpjack"}), true, 120.0).await?;
    check_eq!(
        "game/oil",
        list(&too_much["refused"]),
        Vec::<Value>::new(),
        "a stage of two machines is built as a row ({})",
        too_much["refused"]
    );
    check_eq!(
        "game/oil",
        too_much["graph_shape"]["stages"],
        json!(["adv", "adv", "hcrack", "lcrack", "plast"]),
        "the refinery twice in the order ({})",
        too_much["graph_shape"]
    );
    check_eq!(
        "game/oil",
        sorted_strings(&too_much["graph_shape"]["nets"]),
        vec![
            "join:gas:5",
            "join:gas:5",
            "join:heavy:3",
            "join:light:4",
            "join:light:4",
            "pump:water:1",
            "pump:water:2",
            "pump:water:3",
            "pump:water:4"
        ],
        "each machine its water, each maker of a fluid merged into the net of the stage taking it ({})",
        too_much["graph_shape"]["nets"]
    );
    // Past what a row and a graph hold: refused with the most that can be asked.
    let way_much = oil_plan(json!({"fluid_miner": "pumpjack"}), true, 1200.0).await?;
    let way_refused = list(&way_much["refused"]);
    let most_re = Regex::new(r"ask for at most [\d.]+/s").map_err(|e| e.to_string())?;
    check!(
        "game/oil",
        way_refused.len() == 1
            && way_refused[0]["code"] == "RATE_LIMIT"
            && most_re.is_match(way_refused[0]["text"].as_str().unwrap_or("")),
        "too many machines is refused naming the most ({})",
        json!(way_refused)
    );
    // Two machines taking one fluid: each net feeds one machine, refused by name, once.
    let two_take = game
        .test_plan(
            wet(json!({
                "recipes": [
                    {"name": "split", "ingredients": [["crude", 10, "fluid"]], "products": [["gas", 10, "fluid"]], "category": "mixing", "energy": 1, "enabled": true},
                    {"name": "aux", "ingredients": [["gas", 5, "fluid"]], "products": [["steam2", 5, "fluid"]], "category": "mixing", "energy": 1, "enabled": true},
                    {"name": "plast", "ingredients": [["gas", 5, "fluid"], ["steam2", 5, "fluid"]], "products": [["plastic", 1]], "category": "mixing", "energy": 1, "enabled": true},
                ],
                "fluids": ["water", "crude", "gas", "steam2"], "fluid_sources": ["crude"], "fluid_miner": "pumpjack", "tiles": ["water"], "pumps": [{"name": "pump"}], "imports": {},
                "machines": {"mixing": {"name": "mixer", "inputs": ["*", "*"], "outputs": ["*", "*"]}},
            })),
            "plastic",
            json!({"rate": 6}),
        )
        .await?;
    let two_refused = list(&two_take["refused"]);
    check!(
        "game/oil",
        two_refused.len() == 1
            && two_refused[0]["text"]
                .as_str()
                .unwrap_or("")
                .contains("taken by two stages"),
        "a fluid taken by two stages is refused once, by name ({})",
        json!(two_refused)
    );

    // The pump is asked of every line, one machine too: a real offshore pump moves 1200 units a second, a recipe taking 2000 a craft at
    // a craft a second is over it (RATE_LIMIT with the most that can be asked: 1200/2000 of a craft a second, 36/min), half of that is not.
    let gulp_of = |water: u32| {
        wet(
            json!({"recipes": [{"name": "gulp", "ingredients": [["water", water, "fluid"]], "products": [["gulp", 1]], "category": "mixing", "enabled": true}], "pumps": [{"name": "offshore-pump"}]}),
        )
    };
    let gulp = async |rate: f64| {
        game.test_plan(gulp_of(2000), "gulp", json!({"rate": rate}))
            .await
    };
    let gulp_over = list(&gulp(60.0).await?["refused"]);
    let over_re = Regex::new(
        r"offshore-pump pumps 1200 water a second, enough for 0\.6/s.*ask for at most 0\.6/s",
    )
    .map_err(|e| e.to_string())?;
    check!(
        "game/pump",
        gulp_over.first().is_some_and(
            |r| r["code"] == "RATE_LIMIT" && over_re.is_match(r["text"].as_str().unwrap_or(""))
        ),
        "one machine over the pump: {}",
        json!(gulp_over)
    );
    check_eq!(
        "game/pump",
        list(&gulp(30.0).await?["refused"]),
        Vec::<Value>::new(),
        "within the pump: built"
    );
    // The most a refusal says can be asked is itself accepted: said rounded down (to three digits), never up: a recipe of 1100 water a
    // craft at the pump's 1200 a second is 1.0909 crafts a second, said 1.09, and 1.09 a second is built.
    let most_of = |refused: &[Value]| -> f64 {
        Regex::new(r"ask for at most ([\d.]+)/s")
            .ok()
            .and_then(|re| {
                re.captures(
                    refused
                        .first()
                        .and_then(|r| r["text"].as_str())
                        .unwrap_or(""),
                )
                .and_then(|c| c[1].parse::<f64>().ok())
            })
            .unwrap_or(f64::NAN)
    };
    let gulp1100 = async |rate: f64| {
        game.test_plan(gulp_of(1100), "gulp", json!({"rate": rate}))
            .await
    };
    let over1100 = list(&gulp1100(120.0).await?["refused"]);
    let most1100 = most_of(&over1100);
    check!(
        "game/pump",
        most1100 == 1.09,
        "1.0909 a second is said 1.09, not 1.091: {}",
        json!(over1100)
            .to_string()
            .chars()
            .take(300)
            .collect::<String>()
    );
    check_eq!(
        "game/pump",
        list(&gulp1100(most1100 * 60.0).await?["refused"]),
        Vec::<Value>::new(),
        "the suggested rate is built"
    );
    check_eq!(
        "game/pump",
        list(&gulp(most_of(&gulp_over) * 60.0).await?["refused"]),
        Vec::<Value>::new(),
        "the suggested rate of the 2000-water recipe is built"
    );
    check_eq!(
        "game/pump",
        list(
            &game
                .test_plan(
                    wet(json!({})),
                    "soak",
                    json!({"rate": most_of(&soak_too_many) * 60.0})
                )
                .await?["refused"]
        ),
        Vec::<Value>::new(),
        "the suggested row is built"
    );
    // The row's size from numbers: byproducts count against the one inserter (3 items a craft, an inserter of 0.84 items a second
    // unloads 0.28 crafts a second: 4 machines for 1 craft a second where the main product alone (1 item) would take 2 at 0.84/s); beyond
    // max_row or the pump the most is the smaller of the two.
    let size = c
        .modlua(concat!(
            "local G = mod('goals') ",
            "local a, la = G.size_row{count = 1, crafts_s = 1, out_items = 3, max_row = 8, full = 1, ins_rate = 0.84, pump_crafts = 100} ",
            "local b = G.size_row{count = 1, crafts_s = 1, out_items = 1, max_row = 8, full = 1, ins_rate = 0.84, pump_crafts = 100} ",
            "local c, lc = G.size_row{count = 1, crafts_s = 4, out_items = 3, max_row = 8, full = 1, ins_rate = 0.84, pump_crafts = 2} ",
            "local d, ld = G.size_row{count = 1, crafts_s = 5, out_items = 1, max_row = 8, full = 1, pump_crafts = 100} ",
            "rcon.print(helpers.table_to_json({a = a, la = la or false, b = b, c = c, most_c = lc and lc.most, pump_c = lc and lc.pump, row_c = lc and lc.row or false, d = d, ld = ld or false}))",
        ))
        .await?;
    let size: Value = serde_json::from_str(size.trim().lines().last().unwrap_or(""))
        .map_err(|e| format!("not JSON ({e}): {size}"))?;
    check_eq!(
        "game/rows",
        vec![size["a"].clone(), size["la"].clone(), size["b"].clone()],
        vec![json!(4), json!(false), json!(2)],
        "all items a craft makes are unloaded ({size})"
    );
    check!(
        "game/rows",
        size["c"] == json!(15)
            && size["row_c"] == json!(true)
            && size["pump_c"] == json!(2)
            && size["most_c"] == json!(2),
        "pump 2/s against a row of 8: the smaller is asked ({size})"
    );
    check!(
        "game/rows",
        size["d"] == json!(5) && size["ld"] == json!(false),
        "5 machines under 8 are fine ({size})"
    );
    // The inserter's capacity by whole-tick half turns (0.014 revolutions a tick: 36 ticks a half turn, 72 a round trip, 0.8333 items a
    // second): 8 of them carry 6.667 items a second at most, 6.7 is refused.
    let cap = c
        .modlua(concat!(
            "local G = mod('goals') local r = G.inserter_rate(\"inserter\", game.forces.player) ",
            "local ok = G.size_row{count = 1, crafts_s = 6.66, out_items = 1, max_row = 8, full = 100, ins_rate = r, pump_crafts = 1000} ",
            "local n, limit = G.size_row{count = 1, crafts_s = 6.7, out_items = 1, max_row = 8, full = 100, ins_rate = r, pump_crafts = 1000} ",
            "rcon.print(helpers.table_to_json({rate = r, ok = ok, n = n, row = limit and limit.row or false, most = limit and limit.most or 0}))",
        ))
        .await?;
    let cap: Value = serde_json::from_str(cap.trim().lines().last().unwrap_or(""))
        .map_err(|e| format!("not JSON ({e}): {cap}"))?;
    check!(
        "game/rows",
        (num(&cap["rate"]) - 60.0 / 72.0).abs() < 1e-6
            && cap["ok"] == json!(8)
            && cap["n"] == json!(9)
            && cap["row"] == json!(true)
            && (num(&cap["most"]) - 8.0 * 60.0 / 72.0).abs() < 1e-6,
        "8 inserters carry 6.667 items a second, 6.7 is over ({cap})"
    );
    let rinse = wet_plan("rinse", json!({})).await?;
    check_eq!(
        "game/fluids2",
        codes(&rinse),
        vec![json!("NO_FLUID_INPUT")],
        "a box filtered to steam doesn't take water ({})",
        rinse["blockers"]
    );
    let etch = wet_plan("etch", json!({})).await?;
    check_eq!(
        "game/fluids2",
        codes(&etch),
        Vec::<Value>::new(),
        "acid takes its filtered box and water the open one ({})",
        etch["blockers"]
    );
    check_eq!(
        "game/fluids2",
        list(&etch["recipes"]).first().map(|r| r["machine"].clone()),
        Some(json!("duo-mixer")),
        "the duo mixer"
    );
    let tar = wet_plan("tar", json!({})).await?;
    check_eq!(
        "game/fluids2",
        codes(&tar),
        Vec::<Value>::new(),
        "crude is mined ({})",
        tar["blockers"]
    );
    check_eq!(
        "game/fluids2",
        list(&tar["raw"])
            .iter()
            .find(|r| r["item"] == "crude")
            .map(|r| r["source"]["kind"].clone()),
        Some(json!("mine")),
        "a fluid resource stays a resource"
    );

    pins_agree(c.server, "game.surfaces[1]", usize::MAX).await?;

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
