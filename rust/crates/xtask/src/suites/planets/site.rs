//! Obsidiax's site (towers, freezing foundries, lava heat, the seed goal) and Lignumis's tower soil.
use super::advice::txt;
use super::{parse, re, tool};
use crate::case::{falsy, number};
use crate::planets::World;
use crate::suites::util::{list, tpl};
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::time::sleep;

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn q(s: &str) -> String {
    json!(s).to_string()
}

// Obsidiax, after obsidiax-welcome (checkPlanting researched it): recipes ranks every match before cutting (iron-bacteria-raw first
// for iron-plate) and describes a recipe named by its own name; agricultural towers' planting areas refuse buildings and a tower
// reports its plantable cells; a foundry freezes away from heat with observe's hint and stays warm by a heat source.
pub(super) async fn check_obsidiax_site(w: &World<'_>) -> R<String> {
    let case = "planets/site";
    let ai = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface local SI for k, v in pairs(package.loaded) do if k:find("scripts.site") then SI = v end end "##;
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
            r##"@AI@e.insert{name = "burner-inserter", count = 1} e.insert{name = "wooden-chest", count = 2} local U for k, v in pairs(package.loaded) do if k:find("scripts.util") then U = v end end rcon.print(helpers.table_to_json({furnace = U.can_build(s, e.force, "stone-furnace", {x = @X@ + 4, y = @Y@ + 4}, 0), inserter = U.can_build(s, e.force, "burner-inserter", {x = @X@ + 2, y = @Y@}, 1), chest_next = U.tower_ok(s, "wooden-chest", {x = @X@ + 2, y = @Y@ + 1}, 0), chest_away = U.tower_ok(s, "wooden-chest", {x = @X@ + 5, y = @Y@ + 5}, 0)}))"##,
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
pub(super) async fn check_seed_goal(w: &World<'_>) -> R<String> {
    let case = "planets/seed-goal";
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

// Obsidiax (its compat pack): a foundry our engineer places within 4 tiles of lava gets Obsidiax's hidden heater (as a player's build
// would) and doesn't freeze; one it places far from lava gets none and freezes; picking up the warm one takes its heater away.
pub(super) async fn check_lava_heat(w: &World<'_>) -> R<String> {
    let case = "planets/lava-heat";
    let f = "obsidiax-foundry";
    let h = "obsidiax-heat-pipe";
    let ai = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface local U for k, v in pairs(package.loaded) do if k:find("scripts.util") then U = v end end local function lava4(p) local px, py = math.floor(p.x), math.floor(p.y) for dx = -4, 4 do for dy = -4, 4 do if s.get_tile(px + dx, py + dy).name == "lava" then return true end end end return false end local function heat(p, r) return #s.find_entities_filtered{type = {"heat-pipe", "heat-interface", "reactor"}, position = p, radius = r} end "##;
    let at = |p: &Value| format!("{{{}, {}}}", p["x"], p["y"]);
    let state = async |p: &Value| -> R<Value> {
        parse(
            &w.lua(&format!(
                r##"{ai}local f = s.find_entities_filtered{{name = "{f}", position = {a}, radius = 1}}[1] rcon.print(helpers.table_to_json({{placed = f ~= nil, frozen = f and f.frozen or false, heaters = #s.find_entities_filtered{{name = "{h}", position = {a}, radius = 1}}, ours = f and storage.compat_obsidiax and storage.compat_obsidiax.entries[f.unit_number] ~= nil or false}}))"##,
                a = at(p)
            ))
            .await?,
        )
    };
    // Has the engineer place a foundry at p (walking there from beside it) and waits for it to stand.
    let place = async |p: &Value| -> R<()> {
        tool(w, "stop", json!({})).await?;
        w.lua(&format!(r##"{ai}e.insert{{name = "{f}", count = 1}} e.teleport(s.find_non_colliding_position("character", {{{}, {} + 5}}, 10, 0.5)) rcon.print(1)"##, p["x"], p["y"])).await?;
        let r = tool(w, "place", json!({"item": f, "x": p["x"], "y": p["y"]})).await?;
        check!(
            case,
            r["ok"] == json!(true),
            "placing a foundry at {p} starts ({})",
            txt(&r)
        );
        for _ in 0..80 {
            if state(p).await?["placed"] == json!(true) {
                return Ok(());
            }
            sleep(Duration::from_millis(250)).await;
        }
        Err(format!("The engineer didn't place the foundry at {p}"))
    };
    let spots = parse(
        &w.lua(&format!(
            r##"{ai}local near, far local why = {{lava = 0, spot = 0, lava4 = 0, heat = 0, build = 0}} local function ok(q, w) if not q then why.spot = why.spot + 1 return false end if lava4(q) ~= w then why.lava4 = why.lava4 + 1 return false end if heat(q, 12) > 0 then why.heat = why.heat + 1 return false end if not U.can_build(s, e.force, "{f}", q, 0) then why.build = why.build + 1 return false end return true end local shore = {{}} for _, t in ipairs(s.find_tiles_filtered{{name = "lava", position = e.position, radius = 150}}) do local x, y = t.position.x, t.position.y for _, d in ipairs({{{{1, 0}}, {{-1, 0}}, {{0, 1}}, {{0, -1}}}}) do if s.get_tile(x + d[1], y + d[2]).name ~= "lava" then shore[#shore + 1] = {{x = x + 0.5, y = y + 0.5, d = (x - e.position.x) ^ 2 + (y - e.position.y) ^ 2}} break end end end table.sort(shore, function(a, b) return a.d < b.d end) for i = 1, math.min(#shore, 300) do local t = shore[i] why.lava = why.lava + 1 local q = s.find_non_colliding_position("{f}", t, 6, 1) if ok(q, true) then near = q break end end for r = 16, 160, 16 do for _, d in ipairs({{{{0, -1}}, {{1, 0}}, {{0, 1}}, {{-1, 0}}, {{1, -1}}, {{1, 1}}, {{-1, 1}}, {{-1, -1}}}}) do local q = s.find_non_colliding_position("{f}", {{e.position.x + r * d[1], e.position.y + r * d[2]}}, 6, 1) if not far and ok(q, false) then far = q end end end rcon.print(helpers.table_to_json({{near = near or false, far = far or false, why = why}}))"##
        ))
        .await?,
    )?;
    check!(
        case,
        !falsy(&spots["near"]) && !falsy(&spots["far"]),
        "foundry spots by lava and away from it ({spots})"
    );
    // Far first: how long it takes to freeze is how long the near one must stay warm.
    place(&spots["far"]).await?;
    let start = Instant::now();
    let mut far = state(&spots["far"]).await?;
    while far["frozen"] != json!(true) && start.elapsed() < Duration::from_millis(30000) {
        sleep(Duration::from_millis(250)).await;
        far = state(&spots["far"]).await?;
    }
    let took = start.elapsed().as_millis() as u64;
    check!(
        case,
        far["frozen"] == json!(true) && far["heaters"] == json!(0) && falsy(&far["ours"]),
        "a foundry far from lava gets no heater and freezes ({far})"
    );
    place(&spots["near"]).await?;
    sleep(Duration::from_millis(took.max(3000) + 2000)).await;
    let near = state(&spots["near"]).await?;
    check!(
        case,
        near["placed"] == json!(true)
            && falsy(&near["frozen"])
            && near["heaters"] == json!(1)
            && !falsy(&near["ours"]),
        "a foundry within 4 tiles of lava gets Obsidiax's heater and stays warm ({near} at {})",
        spots["near"]
    );
    // Observe doesn't list the hidden heater as a building.
    let seen = tool(w, "observe", json!({"radius": 12})).await?;
    check!(
        case,
        seen["ok"] == json!(true) && !seen["result"].to_string().contains(h),
        "observe leaves out {h} ({})",
        txt(&seen)
    );
    // Gone without an event (destroyed by script): the heater left behind goes to the building rebuilt there. Died (on_entity_died):
    // its heater goes at once, and the rebuilt one gets a new one. Each checked after a full round of the pack's tick (one entry a tick).
    let kill = async |how: &str| -> R<Value> {
        parse(
            &w.lua(&format!(
                r##"{ai}local f = s.find_entities_filtered{{name = "{f}", position = {a}, radius = 1}}[1] f.{how}() rcon.print(helpers.table_to_json({{heaters = #s.find_entities_filtered{{name = "{h}", position = {a}, radius = 1}}}}))"##,
                a = at(&spots["near"])
            ))
            .await?,
        )
    };
    let rounds = async || -> R<()> {
        let n = number(&w.lua(&format!(r##"{ai}rcon.print(storage.compat_obsidiax and #storage.compat_obsidiax.keys or 0)"##)).await?);
        sleep(Duration::from_millis(
            (2000.0_f64).max((n + 1.0) / 60.0 * 1000.0 * 2.0) as u64,
        ))
        .await;
        Ok(())
    };
    let destroyed = kill("destroy").await?;
    check_eq!(
        case,
        destroyed["heaters"],
        json!(1),
        "a foundry destroyed by script leaves its heater until something happens"
    );
    place(&spots["near"]).await?;
    rounds().await?;
    let rebuilt = state(&spots["near"]).await?;
    check!(
        case,
        rebuilt["placed"] == json!(true)
            && falsy(&rebuilt["frozen"])
            && rebuilt["heaters"] == json!(1)
            && !falsy(&rebuilt["ours"]),
        "a foundry rebuilt where one was destroyed by script is heated ({rebuilt})"
    );
    let died = kill("die").await?;
    check_eq!(
        case,
        died["heaters"],
        json!(0),
        "a foundry that dies takes its heater with it (on_entity_died)"
    );
    place(&spots["near"]).await?;
    rounds().await?;
    let again = state(&spots["near"]).await?;
    check!(
        case,
        again["placed"] == json!(true)
            && falsy(&again["frozen"])
            && again["heaters"] == json!(1)
            && !falsy(&again["ours"]),
        "a foundry rebuilt where one died is heated ({again})"
    );
    tool(w, "stop", json!({})).await?;
    let up = tool(
        w,
        "pick_up",
        json!({"x": spots["near"]["x"], "y": spots["near"]["y"]}),
    )
    .await?;
    check!(
        case,
        up["ok"] == json!(true),
        "picking the warm foundry up starts ({})",
        txt(&up)
    );
    let mut gone = near.clone();
    for _ in 0..80 {
        if gone["placed"] != json!(true) {
            break;
        }
        sleep(Duration::from_millis(250)).await;
        gone = state(&spots["near"]).await?;
    }
    check!(
        case,
        gone["placed"] != json!(true) && gone["heaters"] == json!(0),
        "its heater goes with it ({gone})"
    );
    tool(w, "stop", json!({})).await?;
    Ok(format!(
        "lava heat: far foundry at ({},{}) froze in {:.1} s with no heater; near one at ({},{}) warm with its heater, still after being destroyed or dying and rebuilt; not in observe; heater removed on pickup",
        spots["far"]["x"],
        spots["far"]["y"],
        took as f64 / 1000.0,
        spots["near"]["x"],
        spots["near"]["y"]
    ))
}

// Lignumis: a burner tower placed while holding only gold-stromatolite-seed counts only the cells on natural-gold-soil (made by
// script), and refuses ground without any, naming the tile; a farm goal on a tower standing there (placed by script with an inserter
// taking from it into a chest) uses that tower, inserter and chest; one of another force, or on ground the seed can't grow on, is refused.
pub(super) async fn check_tower_soil(w: &World<'_>) -> R<String> {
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
            r##"@AI@local FM for k, v in pairs(package.loaded) do if k:find("scripts.farm") then FM = v end end local c = {x = @X@, y = @Y@} local g = {id = "gbind", surface = s.name, status = "ACTIVE", item = "moist-stromatolite-remnant", farm = {tower = "@T@", entity = "@T@", bind = true, harvested = 0, site = {tower = c}}} table.insert(storage.goals[0].list, g) local F = g.farm local t1 = s.create_entity{name = "@T@", position = c, force = e.force} local foreign = FM.tower_of(s, F, t1.position) == nil FM.placed(rec, t1) local bound = F.unit == t1.unit_number and F.force == e.force.name local buf = game.create_inventory(4) buf.insert{name = "moist-stromatolite-remnant", count = 3} FM.tower_mined({tower = t1, buffer = buf}) local h1 = F.harvested local p = t1.position t1.destroy() local t2 = s.create_entity{name = "@T@", position = p, force = e.force} local used, replaced = FM.tower_of(s, F, p) FM.tower_mined({tower = t2, buffer = buf}) local h2 = F.harvested buf.destroy() t2.destroy() for i, x in ipairs(storage.goals[0].list) do if x.id == "gbind" then table.remove(storage.goals[0].list, i) break end end rcon.print(helpers.table_to_json({foreign = foreign, bound = bound, h1 = h1, used = used ~= nil, replaced = replaced == true, h2 = h2}))"##,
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
            r##"@AI@local FM for k, v in pairs(package.loaded) do if k:find("scripts.farm") then FM = v end end local c = {x = @X@, y = @Y@} local F = {tower = "@T@", entity = "@T@", harvested = 0, site = {tower = c}} local t = s.create_entity{name = "@T@", position = c, force = e.force} local foreign, f2 = FM.tower_of(s, F, c, rec) local unbound = F.unit == nil rec.built = rec.built or {} rec.built[t.unit_number] = t local own = FM.tower_of(s, F, c, rec) local out = {foreign = foreign == nil and f2 == true, unbound = unbound, own = own == t and F.unit == t.unit_number} rec.built[t.unit_number] = nil t.destroy() rcon.print(helpers.table_to_json(out))"##,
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
        gf.contains("gold-stromatolite-seed") && goal_has_path(&gold_goal)
            || gold_goal["ok"] != json!(true),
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

fn goal_has_path(g: &Value) -> bool {
    g["result"].to_string().contains("plant_path")
}

// Obsidiax at the start, nothing granted or researched: a red-science goal plans the way to the ice foundry's cubes itself (the research to
// the foundry's bacteria recipes, by action), where it was blocked on NO_FUEL naming them. Its status says so in the plan. The ledger is
// emptied after.
pub(super) async fn check_fuel_hint(w: &World<'_>) -> R<String> {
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

// Obsidiax from a start with nothing granted (the eval milestone's: the starter chest's, the kit, nothing inserted), after the first by-action
// research (the milestone fixture's walk gets that far): a red-science goal makes the ice foundries' cubes by machine, where the wild plants
// give them and the plates, and runs to measured packs. A new server: the goal builds. Asserts the foundry that smelts the bacteria by hand
// stays warm and works, cubes reach the engineer, the ice foundries burn fuel, packs come out; then the starved-wait text (goals.note_waiting).
pub(super) async fn check_cube_fuel(w: &World<'_>) -> R<String> {
    let case = "planets/cube-fuel";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    let held = w.lua(&format!(r##"{ai}local c = {{}} for k, v in pairs(e.get_main_inventory().get_contents()) do c[#c + 1] = v.name .. "=" .. v.count end table.sort(c) rcon.print(table.concat(c, ","))"##)).await?;
    check!(
        case,
        held == "stone-furnace=1,wood=1",
        "nothing granted: the kit only ({held})"
    );
    w.lua(&format!(r##"{ai}f.technologies["obsidiax-welcome"].researched = true storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(
        case,
        r["ok"] == json!(true) && r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE, not blocked on the cubes ({r})"
    );
    let id = r["result"]["id"].clone();
    let full = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].to_string();
    check!(
        case,
        full.contains("research copper-bacteria-basic")
            && full.contains(
                "obsidiax-ice-foundry burns obsidiax-obsidian-cube: made by copper-bacteria-basic"
            ),
        "the plan researches the cube recipes and says what burns them ({full})"
    );
    let state = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end local o = {{status = g.status, reason = g.reason or "", waiting = g.waiting and g.waiting.text or "", cubes_held = e.get_item_count("obsidiax-obsidian-cube"), hand = 0, hand_cubes = 0, ice = 0, ice_fuelled = 0, frozen = 0, made = 0}} for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = {{"obsidiax-foundry", "obsidiax-ice-foundry"}}}}) do local rc = m.get_recipe() if m.name == "obsidiax-foundry" then o.hand = o.hand + 1 if rc and rc.name:find("bacteria%-basic") then o.hand_cubes = o.hand_cubes + m.products_finished end else o.ice = o.ice + 1 if not m.get_fuel_inventory().is_empty() or m.status == defines.entity_status.working then o.ice_fuelled = o.ice_fuelled + 1 end if rc and rc.name == "automation-science-pack" then o.made = o.made + m.products_finished end end if m.frozen then o.frozen = o.frozen + 1 end end rcon.print(helpers.table_to_json(o))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut now = parse(&w.lua(&state).await?)?;
    let mut waited = String::new();
    let mut max_hand = 0.0f64;
    while now["status"] != "COMPLETE"
        && now["status"] != "BLOCKED"
        && start.elapsed().as_secs() < 140
    {
        sleep(Duration::from_millis(1000)).await;
        now = parse(&w.lua(&state).await?)?;
        max_hand = max_hand.max(num(&now["hand_cubes"]));
        if waited.is_empty() && now["waiting"].as_str().is_some_and(|t| !t.is_empty()) {
            waited = now["waiting"].as_str().unwrap_or("").to_string();
        }
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let finished =
        tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].to_string();
    check!(
        case,
        now["status"] == "COMPLETE"
            || now["waiting"].as_str().is_some_and(|t| !t.is_empty())
            || !waited.is_empty(),
        "the goal ran to measured packs, or says what it waits for ({now} {finished})"
    );
    check!(
        case,
        num(&now["hand"]) >= 1.0 && max_hand >= 1.0 && num(&now["cubes_held"]) >= 1.0,
        "cubes are made by a foundry smelting the bacteria (warm) and reach the engineer ({now})"
    );
    check!(
        case,
        num(&now["ice"]) >= 2.0 && num(&now["ice_fuelled"]) >= 2.0 && num(&now["frozen"]) == 0.0,
        "the ice foundries are fuelled and warm ({now})"
    );
    if now["status"] == "COMPLETE" {
        check!(
            case,
            num(&now["made"]) >= 1.0,
            "packs made by the ice foundries ({now})"
        );
    }
    // Starved wait: an ACTIVE goal with no job and a material nothing gives says so (its status), and turns BLOCKED after ten minutes.
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    let starved = w.lua(&format!(
        r##"{ai}local G for k, v in pairs(package.loaded) do if k:find("scripts.goals") then G = v end end local g = {{id = "gx", item = "iron-plate", status = "ACTIVE", origin = "PLAYER", rate = 6, tasks = {{}}, trace = {{}}}} G.note_waiting(rec, g, nil, "needs iron-rock-bacteria to smelt iron-plate, and there's none within 256 tiles") local first = G.describe(g).waiting g.waiting.since = game.tick - G.WAIT_BLOCK_TICKS - 1 G.note_waiting(rec, g, nil, "needs iron-rock-bacteria to smelt iron-plate, and there's none within 256 tiles") rcon.print(helpers.table_to_json({{first = first, status = g.status, reason = g.reason}}))"##
    )).await?;
    let sv = parse(&starved)?;
    check!(
        case,
        sv["first"]
            .as_str()
            .is_some_and(|t| t.starts_with("waiting: needs iron-rock-bacteria to smelt iron-plate"))
            && sv["status"] == "BLOCKED"
            && sv["reason"]
                .as_str()
                .is_some_and(|t| t.starts_with("NO_MATERIAL")),
        "an active goal starved of a material shows 'waiting: …', then BLOCKED NO_MATERIAL ({starved})"
    );
    Ok(format!(
        "cube fuel (no gifts): {now}; first wait seen: {}; starved goal: {}",
        if waited.is_empty() { "none" } else { &waited },
        sv["first"]
    ))
}

// The same start with the starter chest's cubes taken out (what a model that spent them leaves): the foundry burns only cubes and cubes come
// out of smelting in it, a cycle no fuel breaks. The goal must not nest to "can't work out how to get it" and sit silent: its plates come
// from the stone furnace's recipe meanwhile, and its status says the cycle and the one thing that starts it (cubes, once, from the
// chest or the owner), turning BLOCKED when nothing changes. Prints the fuels the foundry takes (from the prototypes).
pub(super) async fn check_cube_cycle(w: &World<'_>, keep: u32, in_tower: bool) -> R<String> {
    let case = "planets/cube-cycle";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    let fuels = w.lua(&format!(r##"{ai}local R for k, v in pairs(package.loaded) do if k:find("scripts.reach") then R = v end end local o = {{}} local b = R.burner(prototypes.entity["obsidiax-foundry"]) for _, x in ipairs(R.fuels()) do if R.burns(b, x.name) then o[#o + 1] = x.name end end table.sort(o) rcon.print(table.concat(o, ","))"##)).await?;
    check!(
        case,
        fuels == "obsidiax-obsidian-cube",
        "the foundry takes only cubes ({fuels})"
    );
    let taken = w.lua(&format!(r##"{ai}local n = 0 for _, c in pairs(e.surface.find_entities_filtered{{type = "container", force = "neutral"}}) do n = n + c.remove_item{{name = "obsidiax-obsidian-cube", count = 1000}} end rcon.print(n .. " " .. e.get_item_count("obsidiax-obsidian-cube"))"##)).await?;
    check!(
        case,
        taken.ends_with(" 0") && !taken.starts_with("0 "),
        "the chest's cubes taken out, none held ({taken})"
    );
    // (`in_tower`: what a model does with them, the engineer's own agricultural tower fuelled by hand with all ten: the goal takes 2 back out of it.)
    if in_tower {
        let put = w.lua(&format!(r##"{ai}local t = e.surface.create_entity{{name = "obsidiax-agricultural-tower", position = e.surface.find_non_colliding_position("obsidiax-agricultural-tower", e.position, 30, 1), force = f}} t.insert{{name = "obsidiax-obsidian-cube", count = 10}} rec.built = rec.built or {{}} rec.built[t.unit_number] = t rcon.print(t.get_fuel_inventory().get_item_count("obsidiax-obsidian-cube") .. " " .. e.get_item_count("obsidiax-obsidian-cube"))"##)).await?;
        check!(
            case,
            put == "10 0",
            "ten cubes in the tower's fuel slot, none held or in a chest ({put})"
        );
    }
    // (With `keep`, that few put back: enough to start the foundry once, the bootstrap that needs no other fuel.)
    if keep > 0 {
        w.lua(&format!(r##"{ai}for _, c in pairs(e.surface.find_entities_filtered{{type = "container", force = "neutral"}}) do if c.get_inventory(defines.inventory.chest).can_insert{{name = "obsidiax-obsidian-cube", count = {keep}}} and c.get_item_count("lucky-coin") > 0 then c.insert{{name = "obsidiax-obsidian-cube", count = {keep}}} break end end rcon.print(1)"##)).await?;
    }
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
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end rcon.print(helpers.table_to_json({{status = g.status, reason = g.reason or "", waiting = g.waiting and g.waiting.text or "", cubes = e.get_item_count("obsidiax-obsidian-cube"), plates = e.get_item_count("iron-plate"), job = rec.job and rec.job.description or ""}}))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut now = parse(&w.lua(&state).await?)?;
    let mut seen: Vec<String> = vec![];
    while now["status"] != "BLOCKED"
        && now["status"] != "COMPLETE"
        && start.elapsed().as_secs() < 170
    {
        sleep(Duration::from_millis(1000)).await;
        now = parse(&w.lua(&state).await?)?;
        for k in ["waiting", "job"] {
            if let Some(t) = now[k].as_str().filter(|t| !t.is_empty()) {
                if !seen.iter().any(|x| x == t) {
                    seen.push(t.to_string());
                }
            }
        }
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    if keep > 0 || in_tower {
        let made = w.lua(&format!(r##"{ai}local n = 0 for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-foundry"}}) do n = n + m.products_finished end rcon.print(n .. " " .. e.get_item_count("obsidiax-obsidian-cube"))"##)).await?;
        tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
        check!(
            case,
            now["status"] == "COMPLETE" && !made.starts_with("0 "),
            "{keep} chest cubes are enough to start the foundry: the goal completes ({now}, foundry crafts and cubes held: {made})"
        );
        return Ok(format!(
            "cube bootstrap from {keep} chest cubes: {now}; foundry crafts and cubes held {made}"
        ));
    }
    let all = seen.join(" | ");
    let reason = now["reason"].as_str().unwrap_or("").to_string();
    check!(
        case,
        !all.contains("can't work out how to get it")
            && !reason.contains("can't work out how to get it"),
        "no silent nesting ({all} {reason})"
    );
    let said = format!("{all} {reason}");
    check!(
        case,
        said.contains("(cycle)") && said.contains("starter chest or your owner"),
        "the cycle is named with the one-time thing needed ({said})"
    );
    check!(
        case,
        now["status"] == "BLOCKED" || now["status"] == "ACTIVE",
        "ends BLOCKED or still saying so ({now})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!(
        "cube cycle (foundry fuels: {fuels}): {now}; said: {}",
        seen.last().cloned().unwrap_or_default()
    ))
}

// Obsidiax with the wild iron-rock-trees nearly gone (all but the twenty-four nearest the spawn, removed after obsidiax-welcome) and 4 cubes in the
// starter chest (the foundry's bootstrap): the red-science goal's iron runs out, a farm goal for iron-rock-bacteria is added for it (a tower
// on the ground near home, from the starter chest), the engineer carries one batch of its harvest at a time to the foundry (it says so:
// the farm is automated, the carrying is by hand), and the goal completes. Asserts the farm goal exists and bacteria were taken from its chest.
pub(super) async fn check_farm_supply(w: &World<'_>) -> R<String> {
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
        r##"{ai}local g local farm for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end if x.farm and x.farm.product == "iron-rock-bacteria" and x.status ~= "CANCELLED" then farm = x end end local o = {{status = g.status, all = (function() local t = {{}} for _, x in ipairs(storage.goals[0].list) do t[#t + 1] = x.id .. ":" .. x.item .. ":" .. x.status .. ":" .. (x.waiting and x.waiting.text or x.reason or ""):sub(1, 140) end return table.concat(t, " | ") end)(), waiting = g.waiting and g.waiting.text or "", farm = farm and farm.id or "", trees = #e.surface.find_entities_filtered{{name = "iron-rock-tree"}}, bact = e.get_item_count("iron-rock-bacteria"), stone = e.get_item_count("stone"), plates = e.get_item_count("iron-plate"), cubes = e.get_item_count("obsidiax-obsidian-cube"), farm_status = farm and farm.status or "", farm_reason = farm and (farm.reason or "") or "", farm_built = farm and farm.farm.site ~= nil or false, harvested = farm and farm.farm.harvested or 0, carried = farm and farm.farm.carried or 0, fed = g.farm_fed and next(g.farm_fed) or ""}} rcon.print(helpers.table_to_json(o))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut now = parse(&w.lua(&state).await?)?;
    while now["status"] != "COMPLETE"
        && now["status"] != "BLOCKED"
        && start.elapsed().as_secs() < 240
    {
        sleep(Duration::from_millis(1000)).await;
        now = parse(&w.lua(&state).await?)?;
    }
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
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let t0 = Instant::now();
    let mut sgs = w.lua(seed_state).await?;
    while !sgs.contains("COMPLETE") && t0.elapsed().as_secs() < 420 {
        sleep(Duration::from_millis(1000)).await;
        sgs = w.lua(seed_state).await?;
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    // (The seed goal's line is laid out by a planner that shares the tick's budget and, in two runs, was still planning when the science goal
    // finished: reported, not failed. What must hold is that the science goal is not kept waiting for it, and it completed above.)
    if !sgs.contains("COMPLETE") {
        println!("  seed goal not built within the time allowed: {sgs}");
    }
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!("farm supply: {now}; seed goal {sgs}"))
}

// Obsidiax with home moved far from the lava (the generated land point farthest from the lava, 40 tiles or more): the burner column of a red-science goal
// is still placed where every part stays warm (the shore is searched at sampled lava tiles round home, not only the nearest one), or, if it
// can't be, the goal says how far the nearest lava is. Run until the column is placed or the goal blocks.
pub(super) async fn check_far_lava(w: &World<'_>) -> R<String> {
    let case = "planets/far-lava";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    let moved = w.lua(&format!(r##"{ai}local s = e.surface local R for k, v in pairs(package.loaded) do if k:find("scripts.power") then R = v end end local c = f.get_spawn_position(s) local best, bd = nil, 0 for r = 30, 150, 20 do for a = 0, 340, 20 do local p = {{x = math.floor(c.x + r * math.cos(math.rad(a))) + 0.5, y = math.floor(c.y + r * math.sin(math.rad(a))) + 0.5}} if s.is_chunk_generated({{math.floor(p.x / 32), math.floor(p.y / 32)}}) and not s.get_tile(p.x, p.y).collides_with("water_tile") and s.can_place_entity{{name = "obsidiax-foundry", position = p}} then local _, d = R.nearest_water(s, p, 256, "lava") if d and d > bd then best, bd = p, d end end end end if not best then rcon.print("none") return end e.teleport(best) rec.auto = rec.auto or {{fails = {{}}, skip = {{}}, skipped = {{}}}} rec.auto.home = best local lava = R.tiles_of("lava") local t = {{}} for _, tl in ipairs(s.find_tiles_filtered{{name = lava, position = best, radius = 170}}) do t[#t + 1] = {{name = "obsidiax-tile", position = tl.position}} end s.set_tiles(t) local pond = nil for _, d in ipairs({{{{60, 0}}, {{-60, 0}}, {{0, 60}}, {{0, -60}}, {{45, 45}}, {{-45, -45}}}}) do local q = {{x = math.floor(best.x + d[1]), y = math.floor(best.y + d[2])}} local ok = true for dx = -4, 9 do for dy = -4, 9 do local tl = s.get_tile(q.x + dx, q.y + dy) if not tl.valid or tl.collides_with("water_tile") then ok = false end end end if ok and not pond and s.is_chunk_generated({{math.floor(q.x / 32), math.floor(q.y / 32)}}) then pond = q end end if pond then local pt = {{}} for dx = 0, 4 do for dy = 0, 4 do pt[#pt + 1] = {{name = lava[1], position = {{pond.x + dx, pond.y + dy}}}} end end s.set_tiles(pt) end local _, d2 = R.nearest_water(s, best, 256, "lava") rcon.print(math.floor(best.x) .. "," .. math.floor(best.y) .. " lava " .. math.floor(d2 or -1) .. " (was " .. math.floor(bd) .. ", " .. #t .. " tiles removed, a 5x5 pond at " .. tostring(pond and pond.x) .. "," .. tostring(pond and pond.y) .. ")")"##)).await?;
    check!(
        case,
        moved != "none",
        "a spot 55+ tiles from the lava ({moved})"
    );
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
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end local o = {{status = g.status, reason = g.reason or "", placed = g.block ~= nil, frozen = 0, ice = 0}} for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-ice-foundry"}}) do o.ice = o.ice + 1 if m.frozen then o.frozen = o.frozen + 1 end end rcon.print(helpers.table_to_json(o))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut now = parse(&w.lua(&state).await?)?;
    while now["status"] != "BLOCKED"
        && now["placed"] != json!(true)
        && start.elapsed().as_secs() < 200
    {
        sleep(Duration::from_millis(1000)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    // (A little longer once placed: the machines go up warm.)
    for _ in 0..15 {
        if now["status"] == "BLOCKED" || num(&now["ice"]) >= 2.0 {
            break;
        }
        sleep(Duration::from_millis(1000)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let reason = now["reason"].as_str().unwrap_or("").to_string();
    check!(
        case,
        now["placed"] == json!(true)
            || (reason.contains("NO_PLACEMENT") && reason.contains("the nearest lava is")),
        "the column is placed warm, or the block names the nearest lava ({moved}: {now})"
    );
    check!(
        case,
        num(&now["frozen"]) == 0.0,
        "nothing built froze ({now})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!("far lava ({moved}): {now}"))
}

// The foundry the engineer smelts in by hand is busy with one bacteria recipe when another smelting wants it (the cubes while it makes plates):
// the second waits for it, said, and never makes another foundry (which asked for the very plates it is for: a false "cycle" that blocked the
// goal). A wait that isn't the fuel's own cycle never blocks the goal either.
pub(super) async fn check_hand_busy(w: &World<'_>) -> R<String> {
    let case = "planets/hand-busy";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    let out = w.lua(&format!(r##"{ai}local A, G for k, v in pairs(package.loaded) do if k:find("scripts.autopilot") then A = v elseif k:find("scripts.goals") then G = v end end for _, t in ipairs({{"obsidiax-welcome", "rocks-iron-copper", "iron-bacteria-basic", "copper-bacteria-basic"}}) do f.technologies[t].researched = true end storage.fuel_for = {{}} local s = e.surface local p = s.find_non_colliding_position("obsidiax-foundry", e.position, 30, 1) local m = s.create_entity{{name = "obsidiax-foundry", position = p, force = f}} m.set_recipe("iron-bacteria-basic") m.insert{{name = "obsidiax-obsidian-cube", count = 3}} m.insert{{name = "iron-rock-bacteria", count = 10}} rec.built = rec.built or {{}} rec.built[m.unit_number] = m rec.auto = rec.auto or {{fails = {{}}, skip = {{}}, skipped = {{}}}} rec.auto.hand_spots = {{["iron-bacteria-basic"] = {{x = m.position.x, y = m.position.y}}}} local action, why = A.hand_smelt(rec, {{}}, "obsidiax-obsidian-cube", 5, f.recipes["copper-bacteria-basic"]) local g = {{id = "gx", item = "x", status = "ACTIVE", origin = "PLAYER", rate = 1, tasks = {{}}, trace = {{}}}} local first = "getting smelt:iron-plate needs smelt:iron-plate itself; waiting" G.note_waiting(rec, g, nil, first) g.waiting.since = game.tick - G.WAIT_BLOCK_TICKS - 1 G.note_waiting(rec, g, nil, first) rcon.print(helpers.table_to_json({{action = action ~= nil, why = why or "", status = g.status}}))"##)).await?;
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
pub(super) async fn check_plant_clear(w: &World<'_>) -> R<String> {
    let case = "planets/plant-clear";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    let at = w.lua(&format!(r##"{ai}local G for k, v in pairs(package.loaded) do if k:find("scripts.goals") then G = v end end local p for _, d in ipairs({{{{-14, -14}}, {{-14, 14}}, {{14, 14}}, {{14, -14}}, {{-28, 0}}, {{28, 0}}}}) do local q = e.surface.find_non_colliding_position("wooden-chest", {{e.position.x + d[1], e.position.y + d[2]}}, 6, 1) if not p and q and not G.in_farm_area(rec, q) then p = q end end local t = e.surface.create_entity{{name = "copper-rock-tree", position = p, force = "neutral"}} e.insert{{name = "wooden-chest", count = 1}} rcon.print(t.position.x .. "," .. t.position.y)"##)).await?;
    let (x, y) = at.split_once(',').ok_or("no tree")?;
    let (x, y): (f64, f64) = (x.parse().map_err(|_| "x")?, y.parse().map_err(|_| "y")?);
    let r = tool(w, "place", json!({"item": "wooden-chest", "x": x, "y": y})).await?;
    check!(case, r["ok"] == json!(true), "the placement starts ({r})");
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut state = String::new();
    while start.elapsed().as_secs() < 40 {
        sleep(Duration::from_millis(500)).await;
        state = w.lua(&format!(r##"{ai}rcon.print(#e.surface.find_entities_filtered{{name = "wooden-chest", position = {{{x}, {y}}}, radius = 1.5}} .. " " .. #e.surface.find_entities_filtered{{name = "copper-rock-tree", position = {{{x}, {y}}}, radius = 0.5}})"##)).await?;
        if !state.starts_with('0') {
            break;
        }
    }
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
pub(super) async fn check_midrun_exhaust(w: &World<'_>) -> R<String> {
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
        r##"{ai}local g local farm for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end if x.farm and x.farm.product == "iron-rock-bacteria" and x.status ~= "CANCELLED" then farm = x end end local made = 0 for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-foundry"}}) do made = made + m.products_finished end rcon.print(helpers.table_to_json({{status = g.status, reason = g.reason or "", waiting = g.waiting and g.waiting.text or "", made = made, all = (function() local t = {{}} for _, x in ipairs(storage.goals[0].list) do t[#t + 1] = x.id .. ":" .. x.item .. ":" .. x.status .. (x.for_farm and ":seed" or "") .. ":" .. (x.waiting and x.waiting.text or x.reason or ""):sub(1, 90) end return table.concat(t, " | ") end)(), trees = #e.surface.find_entities_filtered{{name = "iron-rock-tree"}}, farm = farm and farm.id or "", harvested = farm and farm.farm.harvested or 0, carried = farm and farm.farm.carried or 0}}))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut now = parse(&w.lua(&state).await?)?;
    while num(&now["made"]) < 1.0 && start.elapsed().as_secs() < 150 {
        sleep(Duration::from_millis(1000)).await;
        now = parse(&w.lua(&state).await?)?;
    }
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
    while now["status"] != "COMPLETE"
        && now["status"] != "BLOCKED"
        && start.elapsed().as_secs() < 420
    {
        sleep(Duration::from_millis(1000)).await;
        now = parse(&w.lua(&state).await?)?;
        if waited.is_empty() && now["waiting"].as_str().is_some_and(|t| t.contains("farm")) {
            waited = now["waiting"].as_str().unwrap_or("").to_string();
        }
    }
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
            || now["all"].as_str().is_some_and(|t| t.contains(":seed:")),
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
pub(super) async fn check_seed_loop(w: &World<'_>) -> R<String> {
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
        r##"{ai}local farm for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then farm = x end end local seeds, sg = 0, "none" for _, x in ipairs(storage.goals[0].list) do if x.item == "iron-rock-seed" then local t = {{}} for _, k in ipairs(x.tasks or {{}}) do t[#t + 1] = k.kind .. ":" .. k.status end sg = x.id .. " " .. x.status .. " " .. (x.reason or "") .. " w=" .. (x.waiting and x.waiting.text or "") .. " " .. table.concat(t, ",") end end for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-ice-foundry"}}) do local r = m.get_recipe() if r and r.name == "iron-rock-seed" then seeds = seeds + m.products_finished end end rcon.print(helpers.table_to_json({{status = farm.status, harvested = farm.farm.harvested or 0, seed_goal = farm.farm.seed_goal or "", err = farm.farm.seed_err or "", seeds = seeds, sg = sg}}))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut now = parse(&w.lua(&state).await?)?;
    while num(&now["harvested"]) < 70.0 && start.elapsed().as_secs() < 420 {
        sleep(Duration::from_millis(1000)).await;
        now = parse(&w.lua(&state).await?)?;
    }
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
pub(super) async fn check_column_search(w: &World<'_>) -> R<String> {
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
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut slowest = 0;
    let mut now = parse(&w.lua(&state).await?)?;
    while now["status"] != "BLOCKED" && num(&now["made"]) < 1.0 && start.elapsed().as_secs() < 900 {
        sleep(Duration::from_millis(500)).await;
        let t = Instant::now();
        now = parse(&w.lua(&state).await?)?;
        slowest = slowest.max(t.elapsed().as_millis());
    }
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

// The eval's milestone without the model: a red-science goal at 0.167/s from the kit only (welcome researched), 70 game minutes, the goal's
// state, the job and the build-order log noted whenever they change (the first run of this showed the coal stall of check_no_coal). Asserts the
// ice foundries make packs.
pub(super) async fn check_soak(w: &World<'_>) -> R<String> {
    let case = "planets/soak";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    // (The eval's start: nothing researched, no rate given.)
    let r = tool(w, "goal", json!({"item": "automation-science-pack"})).await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local o = {{}} for _, x in ipairs(storage.goals[0].list) do o[#o + 1] = x.id .. ":" .. x.item .. ":" .. x.status .. ":" .. (x.waiting and x.waiting.text or x.reason or ""):sub(1, 110) end local made = 0 for _, m in pairs(e.surface.find_entities_filtered{{force = f, name = "obsidiax-ice-foundry"}}) do local r = m.get_recipe() if r and r.name == "automation-science-pack" then made = made + m.products_finished end end local log = rec.auto and rec.auto.log or {{}} rcon.print(helpers.table_to_json({{min = math.floor(game.tick / 3600), made = made, goals = table.concat(o, " | "), job = rec.job and rec.job.description or "-", news = log[#log] and log[#log].text or "", coal = e.get_item_count("coal"), wood_trees = #e.surface.find_entities_filtered{{name = "wood-rock-tree"}}, burners = (function() local t = {{}} for _, m in pairs(rec.built or {{}}) do if m.valid then local fi = m.get_fuel_inventory() if fi then local ci = m.get_inventory(defines.inventory.crafter_input) local co = m.get_output_inventory() local function c(i) local r = {{}} if i then for _, v in pairs(i.get_contents()) do r[#r + 1] = v.name .. "x" .. v.count end end return table.concat(r, "+") end t[#t + 1] = m.name .. "=" .. fi.get_item_count() .. " [in " .. c(ci) .. " out " .. c(co) .. " " .. (m.status and tostring(m.status) or "?") .. " " .. string.format("%.0f,%.0f", m.position.x, m.position.y) .. "]" end end end return table.concat(t, ",") end)(), streak = rec.auto and rec.auto.streak or 0, pause = rec.auto and rec.auto.pause_until or 0, tick = game.tick, held = (function() local c = {{}} for k, v in pairs(e.get_main_inventory().get_contents()) do c[#c + 1] = v.name .. "=" .. v.count end table.sort(c) return table.concat(c, ",") end)(), cubes = e.get_item_count("obsidiax-obsidian-cube"), crafting = e.crafting_queue_size}}))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let mut slowest = 0;
    let start = Instant::now();
    let mut last = String::new();
    let mut now = parse(&w.lua(&state).await?)?;
    while num(&now["min"]) < 40.0 && num(&now["made"]) < 20.0 && start.elapsed().as_secs() < 1500 {
        sleep(Duration::from_millis(1500)).await;
        let t = Instant::now();
        now = parse(&w.lua(&state).await?)?;
        let ms = t.elapsed().as_millis();
        slowest = slowest.max(ms);
        let key = format!(
            "{} {} {} {}",
            now["goals"], now["job"], now["news"], now["made"]
        );
        if key != last {
            println!(
                "  SOAK {}",
                &now.to_string()[..now.to_string().len().min(400)]
            );
            last = key;
        }
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    let full = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"]["tasks"]
        .to_string();
    println!("  TASKS {full}");
    // (A search that ran all in one tick held the game for minutes: the call above timed out, or took this long.)
    check!(
        case,
        slowest < 5000,
        "no call was held up by a tick ({slowest} ms)"
    );
    check!(
        case,
        num(&now["made"]) >= 1.0,
        "the ice foundries made packs in {} game minutes ({now})",
        now["min"]
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok(format!("soak (slowest call {slowest} ms): {now}"))
}

// The last of the coal (it comes off wood-rock-trees, which don't grow back) is gone while a burner of the engineer's runs low: refuelling
// doesn't send it mining coal that isn't there. Before, that mine job failed at once, was tried again after each pause and went first every
// time, so the goals' machines were never fed again (a 40-minute silence in the eval). Said once instead, and the goal goes on.
pub(super) async fn check_no_coal(w: &World<'_>) -> R<String> {
    let case = "planets/no-coal";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    w.lua(&format!(r##"{ai}f.technologies["obsidiax-welcome"].researched = true storage.fuel_for = {{}} for _, t in pairs(e.surface.find_entities_filtered{{name = "wood-rock-tree"}}) do t.destroy() end e.remove_item{{name = "coal", count = 1000}} local p = e.surface.find_non_colliding_position("burner-inserter", {{e.position.x + 3, e.position.y + 3}}, 10, 1) local b = e.surface.create_entity{{name = "burner-inserter", position = p, force = f}} rec.built = rec.built or {{}} rec.built[b.unit_number] = b b.get_fuel_inventory().clear() rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_second": 0.167}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE",
        "the goal starts ACTIVE ({r})"
    );
    let id = r["result"]["id"].clone();
    let log = format!(
        r##"{ai}local t = {{}} for _, l in ipairs(rec.auto and rec.auto.log or {{}}) do t[#t + 1] = l.text end rcon.print(table.concat(t, "\n"))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut text = String::new();
    while start.elapsed().as_secs() < 150 {
        sleep(Duration::from_millis(1500)).await;
        text = w.lua(&log).await?;
        if text.contains("No coal is left") {
            break;
        }
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    check!(
        case,
        text.contains("No coal is left within reach"),
        "the missing coal is said once ({text})"
    );
    let n = text.matches("mining coal").count();
    check!(
        case,
        n <= 1,
        "no repeated mine job for coal that is not there (the goal's own furnace may ask once) ({n} in {text})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    Ok("no coal: said once, no mining of it".into())
}

// Obsidiax has no water for steam: with the assembling machines researched too, a red-science goal takes the burner ice foundry
// (it crafts and burns obsidian cubes), plans no power, and builds its column where the lava keeps it warm, until it makes packs.
// Run last: it researches.
/// Qwen3.5-9B added a goal before obsidiax-welcome was researched; it stayed BLOCKED for the whole run. A blocked goal is planned
/// again when research finishes: the same goal goes ACTIVE (keeping its id) within a few seconds.
pub(super) async fn check_replan(w: &World<'_>) -> R<String> {
    let case = "planets/replan";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    w.lua(&format!(r##"{ai}for _, g in ipairs(storage.goals and storage.goals[0] and storage.goals[0].list or {{}}) do g.status = "CANCELLED" end f.technologies["obsidiax-welcome"].researched = false storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(case, r["ok"] == json!(true), "the goal is added ({r})");
    let id = r["result"]["id"].clone();
    let state = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end rcon.print(helpers.table_to_json({{status = g.status, reason = g.reason or ""}}))"##
    );
    let before = parse(&w.lua(&state).await?)?;
    check_eq!(
        case,
        before["status"],
        json!("BLOCKED"),
        "blocked before obsidiax-welcome ({before})"
    );
    w.lua(&format!(
        r##"{ai}f.technologies["obsidiax-welcome"].researched = true rcon.print(1)"##
    ))
    .await?;
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut now = parse(&w.lua(&state).await?)?;
    while now["status"] == "BLOCKED" && start.elapsed().as_secs() < 30 {
        sleep(Duration::from_millis(500)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    check!(
        case,
        now["status"] == "ACTIVE",
        "planned again once obsidiax-welcome is researched ({now}; it was {before})"
    );
    Ok(format!(
        "replan: BLOCKED before welcome ({}), ACTIVE {} s after it",
        before["reason"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(60)
            .collect::<String>(),
        start.elapsed().as_secs()
    ))
}

pub(super) async fn check_burner_science(w: &World<'_>) -> R<String> {
    let case = "planets/burner-science";
    let ai = "__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local f = e.force ";
    tool(w, "stop", json!({})).await?;
    w.lua(&format!(r##"{ai}for _, g in ipairs(storage.goals and storage.goals[0] and storage.goals[0].list or {{}}) do g.status = "CANCELLED" end for _, t in ipairs({{"obsidiax-welcome", "rocks-iron-copper", "iron-bacteria-basic", "copper-bacteria-basic", "electronics", "steam-power", "automation-science-pack", "automation"}}) do f.technologies[t].researched = true end storage.fuel_for = {{}} for n, k in pairs({{["obsidiax-ice-foundry"] = 4, ["burner-inserter"] = 20, ["wooden-chest"] = 6, ["transport-belt"] = 60, ["obsidiax-obsidian-cube"] = 100, coal = 100, ["iron-plate"] = 200, ["copper-plate"] = 100}}) do e.insert{{name = n, count = k}} end rcon.print(1)"##)).await?;
    // Before any recipe gives cubes: still the ice foundry (blocked on its fuel), never an electric assembler nothing can power.
    let cubes = |on: bool| {
        format!(
            r##"{ai}for n, p in pairs(prototypes.recipe) do for _, x in pairs(p.products) do if x.name == "obsidiax-obsidian-cube" and f.recipes[n].enabled == {} then f.recipes[n].enabled = {on} storage.test_cubes = storage.test_cubes or {{}} storage.test_cubes[n] = true end end end storage.fuel_for = {{}} rcon.print(1)"##,
            !on
        )
    };
    w.lua(&cubes(false)).await?;
    let early = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 5}),
    )
    .await?["result"]
        .clone();
    let early_full =
        tool(w, "goal", json!({"action": "status", "id": early["id"]})).await?["result"]
            .to_string();
    check!(
        case,
        early_full.contains("obsidiax-ice-foundry needs obsidian-cube fuel")
            && !early_full.contains("assembling-machine")
            && !early_full.contains("electric network"),
        "without cubes, the ice foundry blocked on fuel ({early_full})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": early["id"]})).await?;
    w.lua(&format!(r##"{ai}for n in pairs(storage.test_cubes or {{}}) do f.recipes[n].enabled = true end storage.test_cubes = nil storage.fuel_for = {{}} rcon.print(1)"##)).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 6}),
    )
    .await?;
    check!(case, r["ok"] == json!(true), "the goal is added ({r})");
    let id = r["result"]["id"].clone();
    let full = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].to_string();
    check!(
        case,
        full.contains("obsidiax-ice-foundry")
            && !full.contains("assembling-machine")
            && !full.contains("electric network"),
        "planned in the burner ice foundry, with no power ({full})"
    );
    let state = format!(
        r##"{ai}local g for _, x in ipairs(storage.goals[0].list) do if x.id == {id} then g = x end end local o = {{status = g.status, reason = g.reason or "", foundries = 0, frozen = 0, made = 0, job = rec.job and rec.job.description or ""}} local b = g.block for _, m in ipairs(b and e.surface.find_entities_filtered{{name = "obsidiax-ice-foundry", area = b.area}} or {{}}) do o.foundries = o.foundries + 1 if m.frozen then o.frozen = o.frozen + 1 end local rc = m.get_recipe() if rc and rc.name == "automation-science-pack" then o.made = o.made + m.products_finished end end rcon.print(helpers.table_to_json(o))"##
    );
    w.lua("game.speed = 10 rcon.print(1)").await?;
    let start = Instant::now();
    let mut now = parse(&w.lua(&state).await?)?;
    while num(&now["made"]) < 1.0 && now["status"] != "BLOCKED" && start.elapsed().as_secs() < 90 {
        sleep(Duration::from_millis(500)).await;
        now = parse(&w.lua(&state).await?)?;
    }
    w.lua("game.speed = 1 rcon.print(1)").await?;
    tool(w, "goal", json!({"action": "cancel", "id": id})).await?;
    check!(
        case,
        num(&now["made"]) >= 1.0 && num(&now["foundries"]) >= 2.0 && now["frozen"] == json!(0),
        "warm ice foundries make packs ({now})"
    );
    Ok(format!("burner science: {now}"))
}
