//! The sorting cell for scrap.
use super::*;

// The sorting cell (salvage.lua): a copper-plate goal builds two recyclers with filtered inserters and chests, the engineer
// brings scrap by hand, and gears and copper plates end up in their own chests while the rest goes to overflow chests and
// nothing is left waiting in the buffers. With `science` the goal is red science: an assembler takes the gears and copper
// plates from the cell and the packs reach a chest of their own. The parts are granted (as in `check_recycler_build`); the
// night's lightning is replaced by a strike on the rod every second of wall time, since its uptime (measured: 1 rod 6%,
// with 1 accumulator 22%, 2 accumulators 34% of the day) is what limits the rate and the test is about the sorting.
pub(in super::super::super) async fn check_sorting_cell(
    w: &World<'_>,
    science: bool,
    drill: bool,
) -> R<String> {
    let case = if drill {
        "planets/sorting-drill"
    } else if science {
        "planets/sorting-science"
    } else {
        "planets/sorting-cell"
    };
    let item = if science {
        "automation-science-pack"
    } else {
        "copper-plate"
    };
    w.lua(r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity for _, n in ipairs({"recycling","electronics","steel-processing","advanced-circuit","low-density-structure","processing-unit","battery","concrete","holmium-processing","steel-axe"}) do e.force.technologies[n].researched = true end for n, c in pairs({recycler = 2, ["lightning-rod"] = 1, ["medium-electric-pole"] = 2, inserter = 9, ["iron-chest"] = 9, ["steel-chest"] = 9, ["wooden-chest"] = 9, accumulator = 2, ["assembling-machine-1"] = 1}) do e.insert{name = n, count = c} end rcon.print(1)"##)
        .await?;
    if drill {
        // (The scrap drill researched, and one held: the cell stands on the edge of the scrap patch, its input chest fed by the drill.)
        w.lua(r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity e.force.recipes["electric-mining-drill"].enabled = true e.insert{name = "electric-mining-drill", count = 1} e.insert{name = "medium-electric-pole", count = 1} rcon.print(1)"##)
            .await?;
    }
    if science {
        w.lua(r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity for _, n in ipairs({"automation-science-pack", "automation"}) do e.force.technologies[n].researched = true end rcon.print(1)"##)
            .await?;
    }
    // More than the lightning can give: accepted at the cap, and said.
    let r = tool(w, "goal", json!({"item": item, "per_minute": 10})).await?;
    let goal = &r["result"];
    let (cap, said_cap) = if drill {
        (
            0.0189,
            r"^asked 0\.167/s; lightning power on Fulgora caps this at about 0\.018\d*/s with a scrap drill on the same lightning \(0\.0425/s if I carried the scrap by hand\), so I'm building for that",
        )
    } else {
        (
            0.0425,
            r"^asked 0\.167/s; lightning power on Fulgora caps this at about 0\.0425/s, so I'm building for that",
        )
    };
    check!(
        case,
        goal["status"] == "ACTIVE"
            && (num(&goal["target_per_second"]) - cap).abs() < 0.0005
            && re(said_cap)?.is_match(goal["rate_capped"].as_str().unwrap_or("")),
        "ten a minute is more than the lightning gives: built for the cap ({r})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": goal["id"]})).await?;
    let r = tool(w, "goal", json!({"item": item, "per_minute": 1})).await?;
    let (goal, id) = (&r["result"], r["result"]["id"].clone());
    check!(
        case,
        goal["status"] == "ACTIVE"
            && goal["target_count"] == json!(5)
            && re(r"sorting cell")?.is_match(goal["fed"].as_str().unwrap_or("")),
        "a {item} goal is a sorting-cell goal ({r})"
    );
    let strike = r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity for _, rod in ipairs(e.surface.find_entities_filtered{name = "lightning-rod", force = e.force}) do e.surface.create_entity{name = "lightning", position = rod.position} end rcon.print(1)"##;
    let read = format!(
        r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity local science = {science} local o = {{drilled = false, hand_fed = 0, held_scrap = e.get_item_count("scrap"), drills = 0, rec = 0, gears = 0, copper = 0, scrap = 0, buffer = 0, overflow = 0, inserters = 0, filtered = 0, acc = 0, asm = 0, packs = 0, tick = game.tick}}
for _, x in ipairs(e.surface.find_entities_filtered{{force = e.force}}) do if x.name == "recycler" then o.rec = o.rec + 1 elseif x.name == "accumulator" then o.acc = o.acc + 1 elseif x.name == "electric-mining-drill" then o.drills = o.drills + 1 elseif x.name == "assembling-machine-1" then o.asm = o.asm + 1 o.recipe = x.get_recipe() and x.get_recipe().name elseif x.name == "inserter" then o.inserters = o.inserters + 1 if x.use_filters then o.filtered = o.filtered + 1 end end end
local g for _, goal in ipairs(storage.goals and storage.goals[0] and storage.goals[0].list or {{}}) do if goal.recycle and goal.recycle.sort and goal.status ~= "CANCELLED" then g = goal.recycle end end
if g then o.drilled = g.drilled == true o.hand_fed = g.hand_fed or 0 end
for _, x in ipairs(e.surface.find_entities_filtered{{name = "recycler", force = e.force}}) do o.crafts = (o.crafts or 0) + x.products_finished end
if g and g.site then
  local function chest(dx, dy) return e.surface.find_entities_filtered{{type = "container", position = {{g.site.x + dx, g.site.y + dy}}, radius = 0.3}}[1] end
  local s, b, gr, o1, b2, c2, o2, p = chest(-0.5, 3.5), chest(-0.5, -2.5), chest(-0.5, -4.5), chest(1.5, -2.5), chest(-3.5, -3.5), chest(-3.5, -5.5), chest(-5.5, -3.5), chest(-0.5, -8.5)
  local function n(c, name) return c and (name and c.get_item_count(name) or #c.get_inventory(defines.inventory.chest).get_contents()) or 0 end
  local function all(c) return c and c.get_inventory(defines.inventory.chest).get_item_count() or 0 end
  o.scrap, o.gears, o.copper, o.packs = n(s, "scrap"), n(science and b or gr, "iron-gear-wheel"), n(c2, "copper-plate"), n(p, "automation-science-pack")
  o.buffer = (science and 0 or all(b)) + all(b2)
  o.overflow = all(o1) + all(o2)
  o.wrong = n(o1, "iron-gear-wheel") + n(o2, "iron-gear-wheel") + n(o1, "low-density-structure") + n(o1, "copper-plate") + n(o2, "copper-plate") + n(gr, "copper-plate") + n(c2, "iron-gear-wheel")
end
rcon.print(helpers.table_to_json(o))"##
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let mut got = goal.clone();
    let mut said = Vec::new();
    for i in 0..600 {
        if got["status"] != "ACTIVE" {
            break;
        }
        sleep(Duration::from_millis(1000)).await;
        w.lua(strike).await?;
        w.game.poll(0).await?;
        got = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].clone();
        if i % 20 == 0 {
            said.push(format!(
                "{} | {}",
                parse(&w.lua(&read).await?)?,
                got["next"]
            ));
        }
    }
    // (Let what is on its way into the buffers and chests settle, still struck; and a gear come: scrap gives one in five, so the dozen
    // crafts a drill-fed cell needs for its five plates have none now and then, and three or more less than half the time.)
    for i in 0..90 {
        sleep(Duration::from_millis(1000)).await;
        w.lua(strike).await?;
        if i >= 14 && num(&parse(&w.lua(&read).await?)?["gears"]) >= 1.0 {
            break;
        }
    }
    let state = parse(&w.lua(&read).await?)?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let reason = got["reason"].as_str().unwrap_or("");
    if got["status"] != "COMPLETE" {
        eprintln!("sorting cell: {got}\n{}", said.join("\n"));
    }
    check!(
        case,
        got["status"] == "COMPLETE"
            && num(&got["collected"]) >= 5.0
            && re(r"in [\d.]+ game minutes \([\d.]+/min while it ran, \d+ gears")?.is_match(reason)
            && re(if drill {
                r"a scrap drill on the cell's own lightning filled its input chest \(0 scrap carried by hand\)"
            } else {
                r"brought the scrap by hand"
            })?
            .is_match(reason)
            && !reason.contains("is automated"),
        "the goal's chest gets its {item}s and it says how the scrap came ({got})"
    );
    if !drill {
        check!(
            case,
            got["fed"]
                .as_str()
                .unwrap_or("")
                .contains("the scrap is not an automated feed (no scrap drill: electric-mining-drill isn't available here yet"),
            "without the drill the description says the scrap is carried by hand and why ({})",
            got["fed"]
        );
    }
    if drill {
        // (Automated feed: a drill stands, the engineer put no scrap into the chest, and the recycler still crafted plenty of it.)
        check!(
            case,
            state["drills"] == json!(1)
                && state["drilled"] == json!(true)
                && num(&state["hand_fed"]) == 0.0
                // (The recyclers run on lightning, which comes and goes: 12 crafts were seen in a run that was right in every other way; the
                // point is that crafts happened with nothing hand-fed, not how many.)
                && num(&state["crafts"]) >= 8.0
                && got["fed"]
                    .as_str()
                    .unwrap_or("")
                    .contains("a scrap drill drops into the input chest")
                && got["fed"]
                    .as_str()
                    .unwrap_or("")
                    .contains("nothing is carried by hand"),
            "the scrap came from the drill, not from the engineer ({state}; {})",
            got["fed"]
        );
    }
    check!(
        case,
        state["rec"] == json!(2)
            && state["acc"] == json!(2)
            && state["inserters"] == json!(if science { 8 } else { 6 })
            && state["filtered"] == json!(5)
            && state["asm"] == json!(if science { 1 } else { 0 })
            && (!science || state["recipe"] == json!("automation-science-pack")),
        "two recyclers, two accumulators and the inserters (filters set) stand ({state})"
    );
    check!(
        case,
        num(&state["gears"]) >= 1.0
            && num(&state["wrong"]) == 0.0
            && (science && num(&state["packs"]) >= 5.0 || !science && num(&state["copper"]) >= 5.0),
        "gears and copper plates sit where they belong and nowhere else ({state})"
    );
    check!(
        case,
        num(&state["buffer"]) <= 6.0 && num(&state["overflow"]) > 0.0,
        "the rest goes to the overflow chests and the buffers are left empty, no jam ({state})"
    );
    Ok(format!(
        "{case}: {reason}; {} gears, {} copper plates, {} packs, {} scrap left, {} in overflow, buffers {}",
        state["gears"],
        state["copper"],
        state["packs"],
        state["scrap"],
        state["overflow"],
        state["buffer"]
    ))
}

// A red science goal added on a fresh Fulgora start (nothing granted, no research): it runs keep-busy's own recycle steps
// itself as its prerequisites (the vault for `recycling`, recycled circuits for `electronics`, the lab, the hand-fed lab for
// `automation`), then builds the sorting cell with its assembler. Real lightning, no forced strikes.
pub(in super::super::super) async fn check_sorting_fresh(w: &World<'_>) -> R<String> {
    let case = "planets/sorting-fresh";
    // Before the goal exists, where a model looks first says to add it (a live run never did): research, plan, and goal's refusal of a
    // technology named as the item.
    let want = r"call goal with item automation-science-pack: it researches and builds what it needs itself, the recycler prerequisites too \(mining the vault, a lightning-powered recycler, electronics, the lab, automation\), then a sorting cell and an assembler; don't mine, craft or research by hand first\.";
    let r = tool(w, "research", json!({})).await?;
    check!(
        case,
        re(&format!("^To automate automation-science-pack, {want}$"))?
            .is_match(r["result"]["first_pack_goal"].as_str().unwrap_or("")),
        "research names the first pack's goal ({r})"
    );
    let r = tool(w, "plan", json!({"goal": "automation-science-pack"})).await?;
    check!(
        case,
        re(&format!("^To automate automation-science-pack, {want}$"))?
            .is_match(r["result"]["automate_with"].as_str().unwrap_or("")),
        "plan ends with the goal to call ({r})"
    );
    let r = tool(w, "goal", json!({"item": "planet-discovery-fulgora"})).await?;
    check!(
        case,
        re(&format!(
            "is a technology, not an item: .*\\. To automate automation-science-pack, {want}"
        ))?
        .is_match(&r.to_string().replace("\\\"", "\"")),
        "goal's refusal of a technology says the same ({r})"
    );
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 1}),
    )
    .await?;
    let (goal, id) = (&r["result"], r["result"]["id"].clone());
    check!(
        case,
        goal["status"] == "ACTIVE"
            && re(r"sorting cell")?.is_match(goal["fed"].as_str().unwrap_or("")),
        "a fresh start's red science goal is a sorting-cell goal, not blocked ({r})"
    );
    let read = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity if not e.valid then rcon.print("{}") return end local o = {tick = game.tick, job = rec.job and rec.job.describe or "", status = rec.auto and rec.auto.status or "", rec = 0, ins = 0, asm = 0, acc = 0, packs = 0, researched = {}} for _, n in ipairs({"recycling", "electronics", "automation-science-pack", "automation"}) do o.researched[n] = e.force.technologies[n].researched end
for _, x in ipairs(e.surface.find_entities_filtered{force = e.force}) do if x.name == "recycler" then o.rec = o.rec + 1 elseif x.name == "inserter" then o.ins = o.ins + 1 elseif x.name == "assembling-machine-1" then o.asm = o.asm + 1 elseif x.name == "accumulator" then o.acc = o.acc + 1 end end
o.cell = rec.auto and rec.auto.sort and rec.auto.sort[e.surface.name]
if o.cell then local p = e.surface.find_entities_filtered{type = "container", position = {o.cell.x - 0.5, o.cell.y - 8.5}, radius = 0.3}[1] o.packs = p and p.get_item_count("automation-science-pack") or 0 end
rcon.print(helpers.table_to_json(o))"##;
    w.watch_deaths().await?;
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let (mut got, mut state, mut last, mut said) =
        (goal.clone(), Value::Null, String::new(), Vec::new());
    let mut cell_at = Value::Null;
    let mut idle = 0;
    // Three bolts in three seconds kill anyone, so a death by lightning is part of a run: it comes back (no player here to
    // bring it) and the goal still has to finish.
    let back = r##"__ai-engineer-nayfall__ mod('engineer').respawn({force = game.forces.player, color = {r = 1, g = 1, b = 1}, surface = game.surfaces.fulgora}, storage.engineers[0]) rcon.print(1)"##;
    let dead = r##"__ai-engineer-nayfall__ rcon.print(storage.engineers[0].entity.valid and "" or "dead")"##;
    let mut struck_down = Vec::new();
    for _ in 0..2400 {
        if got["status"] != "ACTIVE" {
            break;
        }
        sleep(Duration::from_millis(1000)).await;
        if !w.lua(dead).await?.is_empty() {
            let hits = w.hits().await?;
            if let Some(last) = hits
                .iter()
                .rfind(|h| h["died"] == true && h["type"] == "electric")
            {
                struck_down.push(last["tick"].to_string());
                w.lua(back).await?;
            }
        }
        w.game.poll(0).await?;
        got = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].clone();
        state = parse(&w.lua(read).await?)?;
        let now = format!(
            "{} | {} | {}",
            got["next"].as_str().unwrap_or(""),
            state["job"].as_str().unwrap_or(""),
            state["status"].as_str().unwrap_or("")
        );
        if now != last {
            said.push(format!("{}: {now}", state["tick"]));
            last = now;
            idle = 0;
        } else {
            idle += 1;
        }
        if idle > 400 {
            break;
        }
        // (The cell going up takes a while: snapshot it once it all stands, not at the first sample with its recyclers.)
        if cell_at.is_null()
            && !state["cell"].is_null()
            && num(&state["rec"]) >= 3.0
            && num(&state["ins"]) >= 8.0
            && state["asm"] == json!(1)
        {
            cell_at = state.clone();
        }
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    if got["status"] != "COMPLETE" {
        eprintln!(
            "sorting fresh: {got}\n{state}\n{}",
            said[said.len().saturating_sub(60)..].join("\n")
        );
    }
    // (A death by anything else ends the loop: the goal can't be asked while it is gone, and here it stays so.)
    let hits = w.hits().await?;
    let storm = w
        .lua("__ai-engineer-nayfall__ rcon.print(helpers.table_to_json(storage.engineers[0].storm or {}))")
        .await?;
    check!(
        case,
        hits.iter()
            .all(|h| h["died"] != true || h["type"] == "electric"),
        "the engineer is killed by nothing but lightning. The storm module's state: {storm}. Its last steps: {}. The hits: {}",
        said[said.len().saturating_sub(4)..].join(" ;; "),
        Value::from(hits[hits.len().saturating_sub(6)..].to_vec())
    );
    if !struck_down.is_empty() {
        println!(
            "  {case}: died to lightning {} time(s), at tick {}, came back and went on",
            struck_down.len(),
            struck_down.join(", ")
        );
    }
    check!(
        case,
        state["researched"]["recycling"] == json!(true)
            && state["researched"]["electronics"] == json!(true)
            && state["researched"]["automation"] == json!(true),
        "the goal itself did the research its cell needs ({state})"
    );
    check!(
        case,
        !cell_at.is_null() && num(&cell_at["ins"]) >= 8.0 && cell_at["asm"] == json!(1),
        "then the sorting cell stands with its inserters and assembler ({cell_at})"
    );
    check!(
        case,
        got["status"] == "COMPLETE" && num(&state["packs"]) >= 5.0,
        "and it makes packs ({got}; {state})"
    );
    Ok(format!(
        "sorting fresh: complete at tick {}, cell built at tick {}, {} packs, struck {} times; steps: {}",
        state["tick"],
        cell_at["tick"],
        state["packs"],
        hits.len(),
        said.iter()
            .step_by(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ;; ")
    ))
}
