//! The game suite's fluid line layouts (fluid_line.lua on a pond), real prototypes, goals from the real game data and the plan tool.
use super::Ctx;
use crate::case::falsy;
use crate::suites::util::{list, num};
use crate::{R, check, check_eq, check_match};
use regex::Regex;
use serde_json::{Value, json};

const FL: &str = r#"__ai-engineer-nayfall__ local FL = mod('fluid_line') local s = game.surfaces[1] local f = game.forces.player "#;

fn parsed(text: &str) -> R<Value> {
    serde_json::from_str(text.trim()).map_err(|e| format!("not JSON ({e}): {text}"))
}

fn re(pattern: &str) -> R<Regex> {
    Regex::new(pattern).map_err(|e| format!("bad pattern {pattern}: {e}"))
}

/// `FL.search(...)` with the home west of the pond, then `extra` (and `opts` inside the options table).
fn search(extra: &str, opts: &str) -> String {
    format!(
        r#"local L, code, why = FL.search(s, f, {{home = {{x = -185, y = 0.5}}, fluid = "water", pump = "offshore-pump", machine = "chemical-plant", inserter = "inserter", chest = "wooden-chest", pipe = "pipe", avoid = {{}} {opts}}}) {extra}"#
    )
}

/// Whether any of the strings of `v` matches (`tasks.some((t) => /re/.test(t))`).
fn some_match(v: &Value, pattern: &Regex) -> bool {
    list(v)
        .iter()
        .any(|t| pattern.is_match(t.as_str().unwrap_or("")))
}

fn str_of(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Nothing a goal says to the model is per minute, and its rates are per second.
fn no_minutes(what: &str, v: &Value) -> R<()> {
    let text = v.to_string();
    let per_minute = re(r"/min\b|per_minute|per minute|a minute\)")?;
    let per_second = re(r"/s\b|per_second")?;
    check!(
        "game/goals",
        !per_minute.is_match(&text),
        "{what} says nothing per minute: {}",
        text.chars().take(400).collect::<String>()
    );
    check!(
        "game/goals",
        per_second.is_match(&text),
        "{what} says its rates per second: {}",
        text.chars().take(300).collect::<String>()
    );
    Ok(())
}

pub async fn fluid_lines_and_goals(c: &Ctx<'_>) -> R<()> {
    // Fluid line layouts (fluid_line.lua) on a pond west of the test area, home west of it: a route detours round a wall (and finds
    // none when boxed in); with the nearest shore walled off another is used; a chemical plant forced to face east (its off-centre
    // input turned) is built by script and the pump's fluid box reaches it through the pipes; a pipe of another system beside the
    // first route is kept apart (nothing connects to it).
    let routes = parsed(
        &c.lua(&format!(
            "{FL}{}",
            concat!(
                "local wall = {} for y = -3, 3 do wall[\"3,\" .. y] = true end ",
                "local function ok(x, y) return not wall[x .. \",\" .. y] end ",
                "local p = FL.route({x = 0.5, y = 0.5}, {x = 6.5, y = 0.5}, ok, {-10, -10, 10, 10}, 1200) ",
                "local box = {} for x = -1, 1 do for y = -1, 1 do if x ~= 0 or y ~= 0 then box[x .. \",\" .. y] = true end end end ",
                "local none = FL.route({x = 0.5, y = 0.5}, {x = 6.5, y = 0.5}, function(x, y) return not box[x .. \",\" .. y] end, {-10, -10, 10, 10}, 1200) ",
                "local through = false for _, q in ipairs(p or {}) do if wall[math.floor(q.x) .. \",\" .. math.floor(q.y)] then through = true end end ",
                "rcon.print(helpers.table_to_json({n = p and #p or 0, through = through, boxed = none == nil}))",
            )
        ))
        .await?,
    )?;
    check!(
        "game/fluid-line",
        num(&routes["n"]) > 7.0 && falsy(&routes["through"]),
        "the route detours round the wall ({routes})"
    );
    check!(
        "game/fluid-line",
        !falsy(&routes["boxed"]),
        "no route out of a boxed-in tile"
    );
    let pond = format!(
        "{FL}{}",
        concat!(
            "s.request_to_generate_chunks({-170, 0}, 2) s.force_generate_chunk_requests() ",
            "for _, x in pairs(s.find_entities_filtered{area = {{-200, -30}, {-140, 30}}}) do if x.type ~= \"character\" then x.destroy() end end ",
            "local t = {} for x = -200, -140 do for y = -30, 30 do t[#t + 1] = {name = (x >= -170 and x < -160 and y >= -10 and y < 10) and \"water\" or \"grass-1\", position = {x, y}} end end s.set_tiles(t) ",
            "f.recipes[\"sulfur\"].enabled = true ",
        )
    );
    let first_layout = parsed(&c.lua(&format!("{pond}{}", search("rcon.print(helpers.table_to_json(L and {pump = L.pump, n = #L.pipes} or {code = code, why = why}))", ""))).await?)?;
    check!(
        "game/fluid-line",
        !falsy(&first_layout["pump"]),
        "a layout by the pond ({first_layout})"
    );
    let walled = parsed(
        &c.lua(&format!(
            "{FL}local p = helpers.json_to_table('{}') for dy = -4, 4 do s.create_entity{{name = \"stone-wall\", position = {{p.x, p.y + dy}}, force = \"player\"}} end {}",
            first_layout["pump"]["position"],
            search(
                concat!(
                    "for _, w in pairs(s.find_entities_filtered{name = \"stone-wall\"}) do w.destroy() end ",
                    "rcon.print(helpers.table_to_json(L and {pump = L.pump} or {code = code, why = why}))",
                ),
                ""
            )
        ))
        .await?,
    )?;
    println!("fluid line layouts: {first_layout} {walled}");
    check!(
        "game/fluid-line",
        !falsy(&walled["pump"])
            && (num(&walled["pump"]["position"]["y"])
                - num(&first_layout["pump"]["position"]["y"]))
            .abs()
                + (num(&walled["pump"]["position"]["x"])
                    - num(&first_layout["pump"]["position"]["x"]))
                .abs()
                >= 1.0,
        "the nearest shore walled off, another is used ({walled})"
    );
    // An electric machine's pole line keeps off the planned parts: a stand-in network whose line puts a pole a tile west of the pole
    // spot (on the inserter, chest or machine for some sides) is used only where that pole is clear, each pole tile asked once; a
    // line onto the pole spot itself, or none, is NO_POWER_LINE (never NO_PIPE_ROUTE).
    let powered = parsed(
        &c.lua(&format!(
            "{FL}{}",
            concat!(
                "local asked, twice = {}, false ",
                "local function west(p) local k = p.x .. \",\" .. p.y if asked[k] then twice = true end asked[k] = true return {{x = p.x - 1, y = p.y}} end ",
                "local o = {home = {x = -185, y = 0.5}, fluid = \"water\", pump = \"offshore-pump\", machine = \"chemical-plant\", inserter = \"inserter\", chest = \"wooden-chest\", pipe = \"pipe\", pole = \"small-electric-pole\", avoid = {}} ",
                "o.power = west local L = FL.search(s, f, o) ",
                "local bad = {} if L then local parts = {L.pump.position, L.inserter.position, L.chest, L.pole} for _, p in ipairs(L.pipes) do parts[#parts + 1] = p end ",
                "for _, lp in ipairs(L.line) do for _, p in ipairs(parts) do if math.floor(p.x) == math.floor(lp.x) and math.floor(p.y) == math.floor(lp.y) then bad[#bad + 1] = lp end end ",
                "local m = L.machine.position if math.abs(lp.x - m.x) < 1.5 and math.abs(lp.y - m.y) < 1.5 then bad[#bad + 1] = lp end end end ",
                "o.power = function(p) return {{x = p.x, y = p.y}} end local _, c1 = FL.search(s, f, o) ",
                "o.power = function() return nil end local _, c2 = FL.search(s, f, o) ",
                "rcon.print(helpers.table_to_json({ok = L ~= nil, bad = #bad, twice = twice, onto = c1, none = c2}))",
            )
        ))
        .await?,
    )?;
    println!("fluid line power lines: {powered}");
    check!(
        "game/fluid-line",
        !falsy(&powered["ok"]) && powered["bad"] == json!(0),
        "the pole line keeps off the line's parts ({powered})"
    );
    check_eq!(
        "game/fluid-line",
        powered["twice"],
        json!(false),
        "each pole tile's power line is asked once"
    );
    check_eq!(
        "game/fluid-line",
        vec![powered["onto"].clone(), powered["none"].clone()],
        vec![json!("NO_POWER_LINE"), json!("NO_POWER_LINE")],
        "a power failure is NO_POWER_LINE"
    );
    // A pipe of another system on a port tile the line doesn't use rules that machine spot out.
    let foreign_port = parsed(
        &c.lua(&format!(
            "{FL}{}",
            search(
                concat!(
                    "local box = FL.input_box(\"chemical-plant\", \"water\") local pk = math.floor(L.port.x) .. \",\" .. math.floor(L.port.y) local spot ",
                    "for i = 1, #prototypes.entity[\"chemical-plant\"].fluidbox_prototypes do for _, c in ipairs(FL.connections(\"chemical-plant\", i, L.machine.position, L.machine.direction)) do ",
                    "local k = math.floor(c.target.x) .. \",\" .. math.floor(c.target.y) if not spot and k ~= pk and s.can_place_entity{name = \"pipe\", position = c.target, force = f} then spot = c.target end end end ",
                    "local pipe = spot and s.create_entity{name = \"pipe\", position = spot, force = f} ",
                    "local L2 = FL.search(s, f, {home = {x = -185, y = 0.5}, fluid = \"water\", pump = \"offshore-pump\", machine = \"chemical-plant\", inserter = \"inserter\", chest = \"wooden-chest\", pipe = \"pipe\", avoid = {}}) ",
                    "local same = L2 and L2.machine.position.x == L.machine.position.x and L2.machine.position.y == L.machine.position.y and L2.machine.direction == L.machine.direction ",
                    "if pipe then pipe.destroy() end rcon.print(helpers.table_to_json({placed = pipe ~= nil, found = L2 ~= nil, same = same or false}))",
                ),
                ""
            )
        ))
        .await?,
    )?;
    println!("fluid line, foreign pipe on a port: {foreign_port}");
    check!(
        "game/fluid-line",
        !falsy(&foreign_port["placed"])
            && !falsy(&foreign_port["found"])
            && falsy(&foreign_port["same"]),
        "that spot is ruled out ({foreign_port})"
    );
    // Turned east, with a pipe of another system beside where the first route ran.
    let built = parsed(
        &c.lua(&format!(
            "{FL}{}",
            search(
                concat!(
                    "local mid = L.pipes[math.max(1, math.floor(#L.pipes / 2))] local other ",
                    "for _, d in ipairs({{1, 0}, {-1, 0}, {0, 1}, {0, -1}}) do local q = {x = mid.x + d[1], y = mid.y + d[2]} ",
                    "if not other and s.can_place_entity{name = \"pipe\", position = q, force = f} then local on = false for _, r in ipairs(L.pipes) do if r.x == q.x and r.y == q.y then on = true end end ",
                    "if not on and not (q.x == L.machine.position.x and q.y == L.machine.position.y) then other = s.create_entity{name = \"pipe\", position = q, force = f} end end end ",
                    "local L2, code2, why2 = FL.search(s, f, {home = {x = -185, y = 0.5}, fluid = \"water\", pump = \"offshore-pump\", machine = \"chemical-plant\", inserter = \"inserter\", chest = \"wooden-chest\", pipe = \"pipe\", avoid = {}, dirs = {1}}) ",
                    "if not L2 then rcon.print(helpers.table_to_json({code = code2, why = why2})) return end ",
                    "local pump = s.create_entity{name = \"offshore-pump\", position = L2.pump.position, direction = FL.dir(L2.pump.direction), force = f} ",
                    "local m = s.create_entity{name = \"chemical-plant\", position = L2.machine.position, direction = FL.dir(L2.machine.direction), force = f} m.set_recipe(\"sulfur\") ",
                    "local near = false for _, q in ipairs(L2.pipes) do s.create_entity{name = \"pipe\", position = q, force = f} ",
                    "if other and math.abs(q.x - other.position.x) + math.abs(q.y - other.position.y) <= 1 then near = true end end ",
                    "local port = L2.port local mp = L2.machine.position ",
                    "rcon.print(helpers.table_to_json({dir = L2.machine.direction, port = port, machine = mp, pipes = #L2.pipes, other = other and other.position, near = near, ",
                    "reaches = FL.reaches(pump, m, #L2.pipes + 4), source = pump.get_fluid_source_fluid(), ",
                    "isolated = other == nil or #(other.get_fluid_box_neighbours(1) or {}) == 0}))",
                ),
                ", dirs = {1}"
            )
        ))
        .await?,
    )?;
    println!("fluid line built by script: {built}");
    check!(
        "game/fluid-line",
        !falsy(&built["reaches"]) && built["source"] == "water",
        "the pump's fluid box reaches the turned chemical plant ({built})"
    );
    check_eq!(
        "game/fluid-line",
        built["dir"],
        json!(1),
        "the plant faces east"
    );
    check!(
        "game/fluid-line",
        built["port"]["x"] != built["machine"]["x"] && built["port"]["y"] != built["machine"]["y"],
        "its input is off-centre"
    );
    check!(
        "game/fluid-line",
        !falsy(&built["other"]) && falsy(&built["near"]) && !falsy(&built["isolated"]),
        "the other system's pipe is left apart ({built})"
    );

    // Real prototypes: a crafting-with-fluid recipe (processing-unit, sulfuric acid) gets a machine with a fluid input,
    // assembling-machine-2, never -1; the boiler's filtered boxes (plan.proto_boxes) are read by fluid name (they're LuaFluidPrototypes,
    // not tables): water in, steam out fits it, steam in doesn't.
    let machine_for = parsed(
        &c.lua(concat!(
            "__ai-engineer-nayfall__ local P = mod('plan') ",
            "local ctx = P.context(game.forces.player, game.surfaces[1]) local r = prototypes.recipe[\"processing-unit\"] ",
            "local m, c = P.recipe_machine(ctx, r) ",
            "local boxes = P.proto_boxes(prototypes.entity[\"boiler\"]) ",
            "rcon.print(helpers.table_to_json({machine = m and m.proto.name or \"none\", category = c, ",
            "am1 = prototypes.entity[\"assembling-machine-1\"].crafting_categories[c] == true, ",
            "boiler_ok = P.boxes_fit(boxes, {inputs = {\"water\"}, outputs = {\"steam\"}}), boiler_wrong = P.boxes_fit(boxes, {inputs = {\"steam\"}, outputs = {}})}))",
        ))
        .await?,
    )?;
    println!("machine for processing-unit: {machine_for}");
    check_eq!(
        "game/fluid-line",
        machine_for["machine"],
        json!("assembling-machine-2"),
        "a crafting-with-fluid recipe gets assembling-machine-2, not -1"
    );
    check_eq!(
        "game/fluid-line",
        vec![
            machine_for["boiler_ok"].clone(),
            machine_for["boiler_wrong"].clone()
        ],
        vec![json!(true), json!(false)],
        "filtered boxes match by fluid name"
    );

    // Goals from the real game data: electronic circuits plan research, two kinds of assemblers and an output check; asking again gives
    // the same goal; fluids, plates and invented recipes are refused with reasons.
    let goal = "game/goals";
    let added = c
        .tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 15}),
        )
        .await?;
    // Adding answers briefly (next step, research needed); the whole task list is in goal status.
    check!(
        goal,
        num(&added["research_needed"]) >= 1.0 && !falsy(&added["next"]),
        "the add result is short but says what's next"
    );
    // Every rate the owner and the model are told is per second (the input per_minute is still accepted): nothing in a goal's answers
    // says per minute.
    no_minutes("goal add", &added)?;
    let circuits = c
        .tool("goal", json!({"action": "status", "id": added["id"]}))
        .await?;
    no_minutes("goal status", &circuits)?;
    println!(
        "goal circuits: {}",
        serde_json::to_string_pretty(&circuits).map_err(|e| e.to_string())?
    );
    check_eq!(
        goal,
        circuits["status"],
        json!("ACTIVE"),
        "the circuits goal is active"
    );
    check!(
        goal,
        some_match(&circuits["tasks"], &re(r"research automation")?),
        "assemblers need automation research"
    );
    check!(
        goal,
        some_match(&circuits["tasks"], &re(r"making copper-cable")?)
            && some_match(&circuits["tasks"], &re(r"making electronic-circuit")?),
        "the cable and the circuit are made"
    );
    check_match!(
        goal,
        str_of(list(&circuits["tasks"]).last().unwrap_or(&Value::Null)),
        r"check 0\.25/s of electronic-circuit",
        "done only when the output is measured"
    );
    let again = c
        .tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 15}),
        )
        .await?;
    check!(
        goal,
        again["id"] == circuits["id"] && !falsy(&again["already_planned"]),
        "asking again doesn't duplicate the goal"
    );
    let faster = c
        .tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 30}),
        )
        .await?;
    check!(
        goal,
        faster["id"] == circuits["id"]
            && !falsy(&faster["already_planned"])
            && str_of(&faster["note"]).contains("Already a goal for electronic-circuit")
            && str_of(&faster["note"]).contains("rate stays"),
        "another rate returns the same goal: {faster}"
    );
    check_eq!(
        goal,
        c.tool("goal", json!({"action": "cancel", "id": circuits["id"]}))
            .await?["status"],
        json!("CANCELLED"),
        "the circuits goal is cancelled"
    );
    let chem = c
        .tool("goal", json!({"item": "chemical-science-pack"}))
        .await?;
    println!("goal chemical science: {chem}");
    check!(
        goal,
        chem["status"] == "BLOCKED" && re("UNKNOWN_CAPABILITY")?.is_match(str_of(&chem["reason"])),
        "fluid recipes are blocked with a reason"
    );
    // Plates are a goal of their own now: a line of burner drills feeding furnaces (test:lines builds one).
    let plates = c.tool("goal", json!({"item": "iron-plate"})).await?;
    check!(
        goal,
        plates["status"] == "ACTIVE" && plates["fed"] == "by its own drills",
        "plates are planned as a self-running line"
    );
    check_eq!(
        goal,
        c.tool("goal", json!({"action": "cancel", "id": plates["id"]}))
            .await?["status"],
        json!("CANCELLED"),
        "the plates goal is cancelled"
    );
    let invented = c
        .game
        .tool(
            "goal",
            json!({"item": "iron-gear-wheel", "recipe": "gear-from-air"}),
        )
        .await?;
    check!(
        goal,
        !invented.ok && re(r"recipes for it are: .*iron-gear-wheel")?.is_match(&invented.error),
        "an invented recipe is refused"
    );
    for g in [&chem, &plates] {
        // (`id: undefined` leaves the key out of the JSON.)
        let mut args = json!({"action": "cancel"});
        if let Some(id) = g.get("id") {
            args["id"] = id.clone();
        }
        c.tool("goal", args).await?;
    }
    // Oil products: crude oil is a fluid resource Nauvis places. Plastic is one chain (a pumpjack on a well, a refinery, a chemical
    // plant: planned, the wells looked for when the layout is); sulfur takes water as well as the petroleum gas piped in: the water is a
    // net of its own, with a pump of its own.
    let plastic = c.tool("goal", json!({"item": "plastic-bar"})).await?;
    check!(
        goal,
        plastic["status"] == "ACTIVE" && re("pumpjack")?.is_match(str_of(&plastic["fed"])),
        "plastic is planned as a chain from a pumpjack ({})",
        plastic.to_string().chars().take(300).collect::<String>()
    );
    c.tool("goal", json!({"action": "cancel", "id": plastic["id"]}))
        .await?;
    let sulfur = c.tool("goal", json!({"item": "sulfur"})).await?;
    // (A second fluid input is a net of its own to its bound port: water by a pump of its own beside the petroleum gas piped in.)
    check!(
        goal,
        sulfur["status"] == "ACTIVE"
            && re("pumpjack")?.is_match(str_of(&sulfur["fed"]))
            && re("water net of stage 2")?.is_match(str_of(&sulfur["fed"])),
        "sulfur is planned, its water a net of its own ({})",
        sulfur.to_string().chars().take(400).collect::<String>()
    );
    c.tool("goal", json!({"action": "cancel", "id": sulfur["id"]}))
        .await?;

    // The plan: from a fresh start, the next science pack; a technology goal; an item goal; a fuzzy goal.
    let plan = "game/plan";
    let pretty = |v: &Value| serde_json::to_string_pretty(v).map_err(|e| e.to_string());
    let start = c.tool("plan", json!({})).await?;
    println!("plan: {}", pretty(&start)?);
    check_eq!(
        plan,
        start["goal"],
        json!("automation-science-pack"),
        "the default goal is the first science pack"
    );
    check!(
        plan,
        some_match(&start["build"], &re("stone-furnace making iron-plate")?),
        "the plan builds furnaces for plates"
    );
    check!(
        plan,
        some_match(&start["build"], &re("on iron-ore")?),
        "the plan puts drills on iron ore"
    );
    let logistics = c
        .tool("plan", json!({"goal": "logistics", "per_minute": 30}))
        .await?;
    println!("plan logistics: {}", pretty(&logistics)?);
    check!(
        plan,
        str_of(list(&logistics["research"]).last().unwrap_or(&Value::Null))
            .starts_with("logistics:"),
        "the goal is researched last"
    );
    check!(
        plan,
        list(&logistics["science_packs"])
            .iter()
            .any(|l| str_of(l).starts_with("automation-science-pack:")),
        "logistics takes red science"
    );
    check!(
        plan,
        some_match(
            &logistics["build"],
            &re("assembling-machine-1 .*making automation-science-pack")?
        ),
        "red science is made in assemblers"
    );
    let steel = c.tool("plan", json!({"goal": "steel-plate"})).await?;
    println!("plan steel: {}", pretty(&steel)?);
    check!(
        plan,
        str_of(list(&steel["research"]).last().unwrap_or(&Value::Null))
            .starts_with("steel-processing:"),
        "an item goal researches the technology that unlocks it"
    );
    let blue = c
        .tool("plan", json!({"goal": "chemical-science-pack"}))
        .await?;
    println!("plan blue: {}", pretty(&blue)?);
    check!(
        plan,
        some_match(&blue["build"], &re("oil-refinery")?)
            && some_match(&blue["build"], &re("pumpjack")?),
        "blue science plans oil"
    );
    let silo = c.tool("plan", json!({"goal": "rocket-silo"})).await?;
    println!("plan silo: {}", pretty(&silo)?);
    let silo_research = list(&silo["research"]);
    check!(
        plan,
        silo_research.len() <= 26
            && str_of(silo_research.last().unwrap_or(&Value::Null)).starts_with("..."),
        "a long research path is cut short"
    );
    check!(
        plan,
        !some_match(&silo["build"], &re("barrel|making rocket-silo")?),
        "no barrel loops, and a goal building isn't mass-produced"
    );
    let fuzzy = c.game.tool("plan", json!({"goal": "oil"})).await?;
    println!(
        "plan oil: {}",
        json!({"ok": fuzzy.ok, "error": fuzzy.error})
    );
    check!(
        plan,
        !fuzzy.ok && re("oil-processing")?.is_match(&fuzzy.error),
        "an unknown goal lists technologies with that in the name"
    );
    // A trigger with no thing of its own still says what to do.
    let said = c
        .modlua("local t = mod('tech').trigger_text rcon.print(t({type = 'capture-spawner'}) .. '|' .. t({type = 'create-space-platform'}))")
        .await?;
    check_eq!(
        plan,
        said.trim(),
        "capture an enemy nest|create a space platform",
        "the two triggers that name nothing"
    );
    // What only a rocket launch gives (the base game's space science) is said by every tool that is asked for it.
    if !crate::suites::util::space_age() {
        let pack = "space-science-pack";
        let said = [
            json!(c.tool("plan", json!({"goal": pack})).await?.to_string()),
            c.tool("recipes", json!({"item": pack})).await?["note"].clone(),
            json!(c.game.tool("find", json!({"name": pack})).await?.error),
        ];
        let goal = c.tool("goal", json!({"item": pack})).await?;
        c.tool("goal", json!({"action": "cancel", "id": goal["id"]}))
            .await?;
        for text in said.iter().chain([&goal["reason"]]) {
            check!(
                plan,
                str_of(text).contains("launching satellite in a rocket (1000 a launch"),
                "it comes from a launch: {said:?} {goal}"
            );
        }
    }
    Ok(())
}
