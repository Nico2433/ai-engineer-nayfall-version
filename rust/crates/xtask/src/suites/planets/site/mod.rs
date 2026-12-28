//! Obsidiax's site (towers, freezing foundries, lava heat, the seed goal) and Lignumis's tower soil.
use super::advice::txt;
use super::{begin, parse, re, tool};
use crate::case::{falsy, number};
use crate::planets::World;
use crate::suites::util::{list, num, tpl};
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::time::sleep;

mod keepbusy;
mod lava;
mod science;
mod tower;

pub(crate) use keepbusy::*;
pub(crate) use lava::*;
pub(crate) use science::*;
pub(crate) use tower::*;
// A wait in game time at a raised speed: a loaded PC doesn't reach the speed asked, so the wall clock only guards against a hung game.
struct GameWait {
    from: u64,
    ticks: u64,
    started: Instant,
}

impl GameWait {
    async fn tick(w: &World<'_>) -> R<u64> {
        Ok(number(&w.lua("rcon.print(game.tick)").await?) as u64)
    }

    async fn start(w: &World<'_>, minutes: u64) -> R<Self> {
        Ok(Self {
            from: Self::tick(w).await?,
            ticks: minutes * 60 * 60,
            started: Instant::now(),
        })
    }

    async fn left(&self, w: &World<'_>) -> R<bool> {
        Ok(
            Self::tick(w).await? < self.from + self.ticks
                && self.started.elapsed().as_secs() < 1800,
        )
    }

    // The game minutes it took, said (so a budget can be set from what a passing run takes).
    async fn done(&self, w: &World<'_>, case: &str) -> R<f64> {
        let took = (Self::tick(w).await? - self.from) as f64 / 3600.0;
        println!(
            "  {case}: waited {took:.1} of {} game min",
            self.ticks / 3600
        );
        Ok(took)
    }
}

fn q(s: &str) -> String {
    json!(s).to_string()
}
// Obsidiax, after obsidiax-welcome (checkPlanting researched it): recipes ranks every match before cutting (iron-bacteria-raw first
// for iron-plate) and describes a recipe named by its own name; agricultural towers' planting areas refuse buildings and a tower
// reports its plantable cells; a foundry freezes away from heat with observe's hint and stays warm by a heat source.
pub(crate) async fn check_obsidiax_site(w: &World<'_>) -> R<String> {
    let case = "planets/site";
    let ai = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface local SI = mod('site') "##;
    let mut out: Vec<String> = vec![];
    tool(w, "stop", json!({})).await?;
    // (The kit's stone furnace in hand, as at the start of the owner's session; earlier checks may have used it.)
    w.lua(&format!(r##"{ai}game.forces.player.technologies["obsidiax-welcome"].researched = true if e.get_item_count("stone-furnace") == 0 then e.insert{{name = "stone-furnace", count = 1}} end rcon.print(1)"##)).await?;
    // A: recipes (iron-bacteria-raw in a held furnace before the foundry's, whose recipes earlier checks enabled).
    let plates = tool(w, "recipes", json!({"item": "iron-plate"})).await?;
    check!(
        case,
        plates["ok"] == json!(true)
            && plates["result"]["recipes"][0]["recipe"] == "iron-bacteria-raw"
            && !falsy(&plates["result"]["recipes"][0]["enabled"]),
        "recipes(iron-plate) lists iron-bacteria-raw first ({})",
        txt(&plates)
    );
    let named = tool(w, "recipes", json!({"item": "iron-bacteria-raw"})).await?;
    let r0 = &named["result"]["recipes"][0];
    check!(
        case,
        named["ok"] == json!(true)
            && r0["recipe"] == "iron-bacteria-raw"
            && list(&r0["makes"]).iter().any(|p| p["name"] == "iron-plate")
            && list(&r0["ingredients"])
                .iter()
                .any(|i| i["name"] == "iron-rock-bacteria")
            && named["result"]["note"]
                .as_str()
                .is_some_and(|n| n.contains("is a recipe")),
        "recipes(iron-bacteria-raw) describes the recipe ({})",
        txt(&named)
    );
    out.push(format!(
        "recipes iron-plate: {}",
        list(&plates["result"]["recipes"])
            .iter()
            .map(|r| r["recipe"].as_str().unwrap_or("").to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    out.push(format!(
        "recipes iron-bacteria-raw: {}",
        named["result"]["note"].as_str().unwrap_or("")
    ));
    // B: a tower placed by script (the engineer's force), a furnace inside its area refused, outside accepted.
    let t = "obsidiax-agricultural-tower";
    let tower = parse(
        &w.lua(&tpl(
            r##"@AI@local p = s.find_non_colliding_position("@T@", {e.position.x + 12, e.position.y}, 60, 1, true) local t = s.create_entity{name = "@T@", position = p, force = e.force} e.insert{name = "stone-furnace", count = 2} e.insert{name = "@T@", count = 1} rcon.print(helpers.table_to_json({x = t.position.x, y = t.position.y, box = SI.tower_box(t.prototype, t.position)}))"##,
            &[("AI", &ai), ("T", &t)],
        ))
        .await?,
    )?;
    let (tx, ty) = (num(&tower["x"]), num(&tower["y"]));
    let inside = tool(
        w,
        "place",
        json!({"item": "stone-furnace", "x": tx + 3.0, "y": ty + 3.0}),
    )
    .await?;
    let ie = inside["error"].as_str().unwrap_or("");
    check!(
        case,
        inside["ok"] != json!(true)
            && ie.contains("planting area")
            && ie.contains("Place it outside"),
        "a furnace inside the tower's area is refused ({})",
        txt(&inside)
    );
    let at = re(r"e\.g\. at \{x = (-?[\d.]+), y = (-?[\d.]+)\}")?
        .captures(ie)
        .map(|m| (m[1].to_string(), m[2].to_string()));
    check!(case, at.is_some(), "the refusal suggests a spot ({ie})");
    let (sx, sy) = at
        .map(|(x, y)| (number(&x), number(&y)))
        .unwrap_or_default();
    let outside = tool(
        w,
        "place",
        json!({"item": "stone-furnace", "x": sx, "y": sy}),
    )
    .await?;
    check!(
        case,
        outside["ok"] == json!(true),
        "a furnace outside the area is accepted ({})",
        txt(&outside)
    );
    let mut placed = String::new();
    for _ in 0..60 {
        if !placed.is_empty() {
            break;
        }
        sleep(Duration::from_millis(250)).await;
        placed = w.lua(&format!(r##"{ai}local f = s.find_entities_filtered{{name = "stone-furnace", position = {{{sx}, {sy}}}, radius = 1.5}}[1] rcon.print(f and "yes" or "")"##)).await?;
    }
    check!(
        case,
        !placed.is_empty(),
        "the furnace went up outside the area at {{x: {sx}, y: {sy}}}"
    );
    out.push(format!(
        "tower at ({tx},{ty}) area {}: inside refused, placed at ({sx},{sy})",
        tower["box"]
    ));
    tool(w, "stop", json!({})).await?;
    // Logistics may go in the area (an inserter, a chest next to the tower), a chest away from it may not; the planners' shared check
    // (util.can_build) agrees.
    let logi = parse(
        &w.lua(&tpl(
            r##"@AI@e.insert{name = "burner-inserter", count = 1} e.insert{name = "wooden-chest", count = 2} local U = mod('util') rcon.print(helpers.table_to_json({furnace = U.can_build(s, e.force, "stone-furnace", {x = @X@ + 4, y = @Y@ + 4}, 0), inserter = U.can_build(s, e.force, "burner-inserter", {x = @X@ + 2, y = @Y@}, 1), chest_next = U.tower_ok(s, "wooden-chest", {x = @X@ + 2, y = @Y@ + 1}, 0), chest_away = U.tower_ok(s, "wooden-chest", {x = @X@ + 5, y = @Y@ + 5}, 0)}))"##,
            &[("AI", &ai), ("X", &tx), ("Y", &ty)],
        ))
        .await?,
    )?;
    check_eq!(
        case,
        logi,
        json!({"furnace": false, "inserter": true, "chest_next": true, "chest_away": false}),
        "util.can_build in a tower's area ({logi})"
    );
    let ins = tool(
        w,
        "place",
        json!({"item": "burner-inserter", "x": tx + 2.0, "y": ty, "direction": 1}),
    )
    .await?;
    check!(
        case,
        ins["ok"] == json!(true),
        "an inserter by the tower is accepted ({})",
        txt(&ins)
    );
    tool(w, "stop", json!({})).await?;
    let away = tool(
        w,
        "place",
        json!({"item": "wooden-chest", "x": tx + 5.0, "y": ty + 5.0}),
    )
    .await?;
    check!(
        case,
        away["ok"] != json!(true)
            && away["error"]
                .as_str()
                .unwrap_or("")
                .contains("only logistics"),
        "a chest away from the tower is refused ({})",
        txt(&away)
    );
    out.push(
        "logistics: inserter accepted, chest next to the tower allowed, chest away refused".into(),
    );
    // A tower next to an obstruction: placed by the tool, its plantable cells counted.
    let t2 = parse(
        &w.lua(&tpl(
            r##"@AI@local p = s.find_non_colliding_position("@T@", {@X@, @Y@ + 30}, 60, 1, true) local q = s.find_non_colliding_position("wooden-chest", {p.x + 3, p.y}, 2, 1, true) local c = q and s.create_entity{name = "wooden-chest", position = q, force = "neutral"} local n, total = SI.plantable(s, "@T@", p) rcon.print(helpers.table_to_json({x = p.x, y = p.y, chest = c ~= nil, n = n, total = total}))"##,
            &[("AI", &ai), ("T", &t), ("X", &tx), ("Y", &ty)],
        ))
        .await?,
    )?;
    let second = tool(w, "place", json!({"item": t, "x": t2["x"], "y": t2["y"]})).await?;
    check!(
        case,
        t2["chest"] == json!(true) && num(&t2["n"]) < num(&t2["total"]),
        "an obstruction takes a cell ({t2})"
    );
    if num(&t2["n"]) > 0.0 {
        check!(
            case,
            second["ok"] == json!(true)
                && second["result"]["started"].as_str().is_some_and(
                    |s| s.contains(&format!("{} of {} cells plantable", t2["n"], t2["total"]))
                ),
            "the tower reports its plantable cells ({})",
            txt(&second)
        );
    } else {
        check!(
            case,
            second["ok"] != json!(true)
                && second["error"]
                    .as_str()
                    .unwrap_or("")
                    .contains("can be planted"),
            "a tower with no plantable cell is refused ({})",
            txt(&second)
        );
    }
    out.push(format!("second tower: {}", txt(&second)));
    tool(w, "stop", json!({})).await?;
    // C: a foundry away from heat freezes, observe says so with the hint; one by a hot heat source stays warm.
    let f = "obsidiax-foundry";
    let cold = parse(
        &w.lua(&tpl(
            r##"@AI@local function far(p) return #s.find_entities_filtered{type = {"heat-pipe", "heat-interface", "reactor"}, position = p, radius = 12} == 0 end local p for i = 1, 20 do local q = s.find_non_colliding_position("@F@", {e.position.x - 10 * i, e.position.y - 20}, 30, 1, true) if q and far(q) then p = q break end end local f = s.create_entity{name = "@F@", position = p, force = e.force} rcon.print(helpers.table_to_json({x = f.position.x, y = f.position.y, warm = SI.warm(s, "@F@", f.position, 0), heating = f.prototype.heating_energy}))"##,
            &[("AI", &ai), ("F", &f)],
        ))
        .await?,
    )?;
    let mut frozen = false;
    for _ in 0..80 {
        if frozen {
            break;
        }
        sleep(Duration::from_millis(250)).await;
        frozen = w.lua(&format!(r##"{ai}rcon.print(tostring(s.find_entities_filtered{{name = "{f}", position = {{{}, {}}}, radius = 0.5}}[1].frozen))"##, cold["x"], cold["y"])).await? == "true";
    }
    check!(
        case,
        falsy(&cold["warm"]) && frozen,
        "a foundry away from heat freezes ({cold}, frozen {frozen})"
    );
    w.lua(&format!(r##"{ai}e.teleport(s.find_non_colliding_position("character", {{{}, {} + 5}}, 10, 0.5)) rcon.print(1)"##, cold["x"], cold["y"])).await?;
    let seen = tool(w, "observe", json!({"radius": 12})).await?;
    let fd = list(&seen["result"]["buildings"])
        .into_iter()
        .find(|b| b["name"] == f)
        .unwrap_or(Value::Null);
    check!(
        case,
        !falsy(&fd)
            && fd["status"] == "frozen"
            && fd["hint"]
                .as_str()
                .unwrap_or("")
                .starts_with("frozen: needs heat"),
        "observe: frozen with the hint ({fd})"
    );
    out.push(format!(
        "cold foundry: {}",
        fd["hint"].as_str().unwrap_or("")
    ));
    // Warm: by one of Obsidiax's shore heaters if the fixture has any, else by a hot heat pipe placed by script.
    let warm = parse(
        &w.lua(&tpl(
            r##"@AI@local h = s.find_entities_filtered{name = "obsidiax-tile-pipe", position = e.position, radius = 512, limit = 1}[1] local o = {shore = h ~= nil} if not h then local q = s.find_non_colliding_position("@F@", {@X@ + 20, @Y@}, 40, 1, true) h = s.create_entity{name = "heat-pipe", position = {q.x - 2, q.y}, force = e.force} h.temperature = 800 o.at = q else o.at = s.find_non_colliding_position("@F@", h.position, 3, 1, true) end local f = o.at and s.create_entity{name = "@F@", position = o.at, force = e.force} o.placed = f ~= nil o.warm = f and SI.warm(s, "@F@", f.position, 0) or false o.source = h.name rcon.print(helpers.table_to_json(o))"##,
            &[("AI", &ai), ("F", &f), ("X", &cold["x"]), ("Y", &cold["y"])],
        ))
        .await?,
    )?;
    if falsy(&warm["shore"]) {
        out.push("no shore heaters in the fixture (Obsidiax adds them only when lava-side tiles change), so a hot heat-pipe stands in".into());
    }
    sleep(Duration::from_millis(5000)).await;
    let still = w.lua(&format!(r##"{ai}rcon.print(tostring(s.find_entities_filtered{{name = "{f}", position = {{{}, {}}}, radius = 0.5}}[1].frozen))"##, warm["at"]["x"], warm["at"]["y"])).await?;
    check!(
        case,
        !falsy(&warm["placed"]) && !falsy(&warm["warm"]) && still == "false",
        "a foundry by {} stays warm ({warm}, frozen {still})",
        warm["source"]
    );
    out.push(format!(
        "warm foundry by {}: not frozen",
        warm["source"].as_str().unwrap_or("undefined")
    ));
    Ok(format!("site: {}", out.join("; ")))
}
// Obsidiax (fluids plan, commit 1): with rocks-iron-copper researched, asking for iron-rock-seed is a goal for the seed itself (1000
// lava in the ice foundry, the lava pumped from tiles near home), never the farm of iron-rock-tree already there, which is left alone;
// it's planned as a fluid line (fluid_line.lua). Run last: it researches.
pub(crate) async fn check_seed_goal(w: &World<'_>) -> R<String> {
    let case = "planets/seed-goal";
    begin(w, case).await?;
    let s = q(&w.surface);
    let ai = "__ai-engineer-nayfall__ local b = storage.goals[0] ";
    w.lua(&tpl(
        r##"__ai-engineer-nayfall__ game.forces.player.technologies["rocks-iron-copper"].research_recursive() storage.goals = storage.goals or {} storage.goals[0] = storage.goals[0] or {next = 1, list = {}} local b = storage.goals[0] b.list[#b.list + 1] = {id = "gfarm", key = "farm:iron-rock-bacteria:" .. @S@, kind = "farm", item = "iron-rock-bacteria", rate = 10, origin = "PLAYER", root_origin = "PLAYER", status = "PAUSED", paused_from = "ACTIVE", surface = @S@, made = 0, units = {}, samples = {}, trace = {}, tasks = {}, farm = {plant = "iron-rock-tree", seed = "iron-rock-seed", product = "iron-rock-bacteria", products = {"iron-rock-bacteria"}, harvested = 0, seen = 0, tower = "obsidiax-agricultural-tower"}} rcon.print(1)"##,
        &[("S", &s)],
    ))
    .await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "iron-rock-seed", "per_minute": 1}),
    )
    .await?;
    check!(
        case,
        r["ok"] == json!(true),
        "the seed goal is added ({})",
        r["error"].as_str().unwrap_or("undefined")
    );
    let g = &r["result"];
    check!(
        case,
        falsy(&g["already_planned"]) && g["id"] != "gfarm" && g["item"] == "iron-rock-seed",
        "a goal for the seed itself, not the farm ({g})"
    );
    let full = tool(w, "goal", json!({"action": "status", "id": g["id"]})).await?["result"].clone();
    // (A fluid line now: one fluid pumped from its tiles into one machine; test:planet-goals builds it.)
    check!(
        case,
        g["status"] == "ACTIVE"
            && re(r"^by its own pump \(an? obsidiax-offshore-pump on lava")?
                .is_match(g["fed"].as_str().unwrap_or("")),
        "planned as a fluid line ({} {} | {})",
        g["status"],
        g["reason"],
        g["fed"]
    );
    let lava = list(&full["plan"])
        .into_iter()
        .filter_map(|l| l.as_str().map(String::from))
        .find(|l| l.starts_with("lava:"))
        .unwrap_or_default();
    check!(
        case,
        re(r"pumped by an? .* from lava tiles")?.is_match(&lava),
        "the lava is pumped ({})",
        full["plan"]
    );
    let farm = parse(&w.lua(&format!(r##"{ai}local f for _, x in ipairs(b.list) do if x.id == "gfarm" then f = x end end rcon.print(helpers.table_to_json({{status = f.status, origin = f.origin}}))"##)).await?)?;
    check_eq!(
        case,
        farm,
        json!({"status": "PAUSED", "origin": "PLAYER"}),
        "the farm is left alone"
    );
    tool(w, "goal", json!({"action": "cancel", "id": g["id"]})).await?;
    w.lua(&format!(r##"{ai}for i, x in ipairs(b.list) do if x.id == "gfarm" then table.remove(b.list, i) break end end rcon.print(1)"##)).await?;
    Ok(format!(
        "seed goal: {} for iron-rock-seed ({lava}), the farm left alone",
        g["id"].as_str().unwrap_or("undefined")
    ))
}
fn goal_has_path(g: &Value) -> bool {
    g["result"].to_string().contains("plant_path")
}
// Obsidiax at the start, nothing granted or researched: a red-science goal plans the way to the ice foundry's cubes itself (the research to
// the foundry's bacteria recipes, by action), where it was blocked on NO_FUEL naming them. Its status says so in the plan. The ledger is
// emptied after.
pub(crate) async fn check_fuel_hint(w: &World<'_>) -> R<String> {
    let case = "planets/fuel-hint";
    let r = tool(w, "goal", json!({"item": "automation-science-pack"})).await?;
    let reason = r["result"]["reason"].as_str().unwrap_or("").to_string();
    let id = r["result"]["id"].clone();
    let full = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].to_string();
    w.lua("__ai-engineer-nayfall__ storage.goals[0] = nil rcon.print(1)")
        .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE"
            && !reason.contains("NO_FUEL")
            && full.contains("obsidiax-ice-foundry burns obsidiax-obsidian-cube: made by copper-bacteria-basic (research obsidiax-welcome, rocks-iron-copper, copper-bacteria-basic)")
            && full.contains("research iron-bacteria-basic"),
        "the goal plans the research to the cubes instead of blocking on NO_FUEL ({r} {full})"
    );
    Ok("fuel plan: a fresh red-science goal plans the research to the cube recipes (copper and iron bacteria) instead of blocking on the fuel".into())
}
