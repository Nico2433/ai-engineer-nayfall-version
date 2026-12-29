//! Lignumis's mine_patch blockers, stone by effort, the owner's `supply [gps]` and the tree-seed loop on a farmed tower.
use super::{begin, parse, re, tool};
use crate::case::falsy;
use crate::planets::World;
use crate::suites::util::{list, tpl};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;

mod farming;
pub(super) use farming::{check_gold_farm, check_gold_outlet, check_next_pack, check_seed_loop};

// The owner's first order on a fresh start: walk_to a chest 9 tiles away, there within 10 s of game time. First with the
// game's time paused (the owner's map editor): nothing can move, and the answers say so instead of only "started".
pub(super) async fn check_fresh_walk(w: &World<'_>) -> R<String> {
    let case = "planets/fresh-walk";
    let s = json!(w.surface).to_string();
    let spot = w
        .lua(&tpl(
            r##"local s=game.surfaces[@S@] local e=s.find_entities_filtered{type="character"}[1] local p=s.find_non_colliding_position("steel-chest",{e.position.x-7,e.position.y+6},5,0.5) local c=s.create_entity{name="steel-chest",position=p,force=e.force} game.tick_paused=true rcon.print(helpers.table_to_json({x=c.position.x,y=c.position.y,tick=game.tick}))"##,
            &[("S", &s)],
        ))
        .await?;
    let spot = parse(&spot)?;
    let to = json!({"x": spot["x"], "y": spot["y"]});
    let walk = tool(w, "walk_to", to).await?;
    let seen = tool(w, "observe", json!({})).await?;
    for got in [&walk, &seen] {
        check!(
            case,
            !falsy(&got["result"]["game_paused"]),
            "a paused game is said ({got})"
        );
    }
    let start = w
        .lua("game.tick_paused=false rcon.print(game.tick)")
        .await?;
    let start: i64 = start.parse().map_err(|e| format!("{case}: {e}: {start}"))?;
    let check = tpl(
        r##"local s=game.surfaces[@S@] local e=s.find_entities_filtered{type="character"}[1] local dx,dy=e.position.x-(@X@),e.position.y-(@Y@) rcon.print(helpers.table_to_json({tick=game.tick,d=math.sqrt(dx*dx+dy*dy)}))"##,
        &[("S", &s), ("X", &spot["x"]), ("Y", &spot["y"])],
    );
    loop {
        let got = parse(&w.lua(&check).await?)?;
        if got["d"].as_f64().is_some_and(|d| d < 3.0) {
            break;
        }
        check!(
            case,
            got["tick"].as_i64().is_some_and(|t| t - start < 600),
            "arrived within 10 s of game time ({got})"
        );
        sleep(Duration::from_millis(100)).await;
    }
    let seen = tool(w, "observe", json!({})).await?;
    check!(
        case,
        seen["result"]["game_paused"].is_null(),
        "no pause is said once it runs ({seen})"
    );
    w.lua(&tpl(
        r##"for _,c in pairs(game.surfaces[@S@].find_entities_filtered{name="steel-chest",position={@X@,@Y@}}) do c.destroy() end rcon.print(1)"##,
        &[("S", &s), ("X", &spot["x"]), ("Y", &spot["y"])],
    ))
    .await?;
    // With no turret to build, fortify names the research that gives one soonest here, not the base game's.
    let none = tool(w, "fortify", json!({"x": 0, "y": 0})).await?;
    check!(
        case,
        none["ok"] == json!(false)
            && none["error"]
                .as_str()
                .is_some_and(|e| e.contains("research basic-gun-turret")),
        "the nearest turret research is named ({none})"
    );
    // Nor does the pollution line name the base game's turret research.
    let near = w
        .lua(r##"__ai-engineer-nayfall__ local P = mod('pollution') local old = P.status P.status = function() return {nests = 1, level = "prepare", prepare_at = 3, gap = 2} end local ok, v = pcall(P.summary, storage.engineers[0]) P.status = old rcon.print(ok and v.status or tostring(v))"##)
        .await?;
    check!(
        case,
        near.contains("the basic-gun-turret research"),
        "pollution names this pack's turret research ({near})"
    );
    // Attacked with no turret, the autopilot researches this pack's turret first. (An older save's attack, taken in as its loading does.)
    let first = w
        .lua(r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local f = rec.entity.force local had = {} for n, p in pairs(f.technologies['basic-gun-turret'].prerequisites) do had[n] = p.researched p.researched = true end local was, mine, queue = rec.auto, rec.own_research, {} for i, q in ipairs(f.research_queue) do queue[i] = q.name end f.research_queue = {} rec.auto = {fails = {}, skip = {}, skipped = {}, home = rec.entity.position, attacks = {{position = rec.entity.position, tick = game.tick}}} local guard = storage.guard storage.guard = nil mod('guard_places').take_in(rec) mod('autopilot_defend').turrets_first(rec) storage.guard = guard local got = f.current_research and f.current_research.name or 'nothing' f.research_queue = queue rec.auto, rec.own_research = was, mine for n, p in pairs(had) do f.technologies[n].researched = p end rcon.print(got)"##)
        .await?;
    check_eq!(
        case,
        first.trim(),
        "basic-gun-turret",
        "attacked: its turret is researched first"
    );
    // A technology with no packs says so, and wood is sought where it surely comes, not in the peat that gives it now and then.
    let plan = tool(w, "plan", json!({"goal": "automation-science-pack"})).await?;
    let said = plan["result"].to_string();
    check!(
        case,
        said.contains("no science packs") && !said.contains("x ()"),
        "no empty list of packs ({plan})"
    );
    let lumber = tool(w, "craft", json!({"recipe": "lumber"})).await?;
    let said = lumber.to_string();
    check!(
        case,
        said.contains("missing wood") && !said.contains("mine it (peat"),
        "wood is not sent to peat ({lumber})"
    );
    Ok("fresh start: walk_to arrives; a paused game is said; fortify names this pack's turret research".into())
}

// mine_patch's early blockers on Lignumis, each naming the by-hand drill and chest (which check_peat_chest then places): mixed peat
// is UNSUPPORTED at once; stone with no belt to be had is RATE_LIMIT saying a lower rate won't help. Belt recipes and the drill are
// put back.
pub(super) async fn check_outpost_blockers(w: &World<'_>) -> R<String> {
    let case = "planets/outpost-blockers";
    let s = json!(w.surface).to_string();
    // (The call to make and its two limits, not the sentence around them.)
    let by_hand = |reason: &str| -> R<()> {
        for part in [
            r#"place \(item [^,]+,.*output = "chest"\)"#,
            "not an outpost",
            "no rate",
        ] {
            check_match!(case, reason, part, "the by-hand drill and chest");
        }
        Ok(())
    };
    let mine = async |resource: &str| -> R<Value> {
        let r = tool(w, "mine_patch", json!({"resource": resource, "drills": 1})).await?;
        check!(
            case,
            r["ok"] == json!(true) && !falsy(&r["result"]["id"]),
            "mine_patch {resource} ({r})"
        );
        Ok(r["result"].clone())
    };
    let peat = mine("peat").await?;
    check_eq!(
        case,
        peat["status"],
        json!("BLOCKED"),
        "mixed peat is blocked at once ({peat})"
    );
    let reason = peat["reason"].as_str().unwrap_or("");
    check_match!(
        case,
        reason,
        r"^UNSUPPORTED: .*more than one product \([^)]*peat[^)]*\)",
        "mixed peat"
    );
    by_hand(reason)?;
    tool(w, "goal", json!({"action": "cancel", "id": peat["id"]})).await?;

    let belts = w
        .lua(&tpl(
            r##"local e=game.surfaces[@S@].find_entities_filtered{type="character"}[1] e.insert{name="burner-mining-drill",count=1} local off={} for _,p in pairs(prototypes.get_entity_filtered{{filter="type",type="transport-belt"}}) do local i=p.items_to_place_this and p.items_to_place_this[1] local r=i and e.force.recipes[i.name] if r and r.enabled then r.enabled=false off[#off+1]=r.name end end rcon.print(table.concat(off,","))"##,
            &[("S", &s)],
        ))
        .await?;
    let mut stone_id = Value::Null;
    async {
        let stone = mine("stone").await?;
        stone_id = stone["id"].clone();
        let mut got = stone.clone();
        w.lua("game.speed = 20").await?;
        for _ in 0..90 {
            if got["status"] != "ACTIVE" {
                break;
            }
            sleep(Duration::from_millis(1000)).await;
            w.game.poll(0).await?;
            got = tool(w, "goal", json!({"action": "status", "id": stone["id"]})).await?["result"]
                .clone();
        }
        check_eq!(
            case,
            got["status"],
            json!("BLOCKED"),
            "no belt blocks the outpost ({got})"
        );
        let reason = got["reason"].as_str().unwrap_or("");
        check_match!(
            case,
            reason,
            r"^RATE_LIMIT: .*no belt.*lower rate won't help",
            "no belt"
        );
        check!(
            case,
            !re(r"ask for (less|at most)")?.is_match(reason),
            "no lower rate is suggested ({reason})"
        );
        by_hand(reason)
    }
    .await?;
    // (Cancelled before the belts come back, so no goal still ACTIVE builds with them.)
    if !falsy(&stone_id) {
        let _ = tool(w, "goal", json!({"action": "cancel", "id": stone_id})).await;
    }
    w.lua(&tpl(
        r##"game.speed = 1 local e=game.surfaces[@S@].find_entities_filtered{type="character"}[1] e.remove_item{name="burner-mining-drill",count=1} for n in string.gmatch(@B@,"[^,]+") do e.force.recipes[n].enabled=true end rcon.print(1)"##,
        &[("S", &s), ("B", &json!(belts))],
    ))
    .await?;
    Ok("outpost blockers: mixed peat UNSUPPORTED, no belt RATE_LIMIT, both naming drill + chest by hand".into())
}

// One rich patch and two Lignumis big-rocks, all within the first search radius. The patch has the shortest trip for one stone; for
// ten it needs ten mining actions from the same spot, versus one on the nearer rock. Asking by entity name ignores the patch and
// chooses the shorter of the two rock trips.
pub(super) async fn check_stone_effort(w: &World<'_>) -> R<String> {
    let case = "planets/stone-effort";
    let out = w
        .lua(r##"__ai-engineer-nayfall__ local J, S = mod('jobs'), mod('sources') local names = J.resolve("stone") local rock = "big-rock" local s = game.create_surface("aie_test_effort") s.request_to_generate_chunks({0, 0}, 1) s.force_generate_chunk_requests() for _, x in pairs(s.find_entities_filtered{}) do x.destroy() end local ok, res = pcall(function() local patch = assert(s.create_entity{name = "stone", position = {6.5, 0.5}, amount = 100}) local near = assert(s.create_entity{name = rock, position = {-10, 0}}) local far = assert(s.create_entity{name = rock, position = {0, 15}}) local o = {x = 0, y = 0} local function pick(list, count) local got = J.nearest(s, list, o, nil, nil, nil, o, count and {item = "stone", count = count}) return got == patch and "patch" or got == near and "near rock" or got == far and "far rock" or "none" end local function cost(e, n) local p = e.position return S.effort(e, "stone", n, 2 * math.sqrt(p.x^2 + p.y^2)) end local own, item = J.resolve(rock) return {rock = rock, yield = S.yield(rock, "stone"), one = pick(names, 1), ten = pick(names, 10), oneMargin = cost(near, 1) / cost(patch, 1), tenMargin = cost(patch, 10) / cost(near, 10), own = item == nil and #own == 1 and own[1] == rock, named = pick(own)} end) game.delete_surface(s) rcon.print(ok and helpers.table_to_json(res) or tostring(res))"##)
        .await?;
    check!(
        case,
        out.starts_with('{'),
        "the stone choice was made ({out})"
    );
    let got = parse(&out)?;
    let at_least = |v: &Value, n: f64| v.as_f64().is_some_and(|x| x >= n);
    check!(
        case,
        at_least(&got["yield"], 10.0),
        "a rock giving 10 stone or more ({out})"
    );
    let over = |v: &Value| v.as_f64().is_some_and(|x| x > 1.2);
    check!(
        case,
        over(&got["oneMargin"]) && over(&got["tenMargin"]),
        "runtime walking and mining costs clearly favor the expected sources ({out})"
    );
    check_eq!(
        case,
        json!([got["one"], got["ten"], got["own"], got["named"]]),
        json!(["patch", "near rock", true, "near rock"]),
        "stone sources by effort ({out})"
    );
    let rock = got["rock"].as_str().unwrap_or("");
    Ok(format!(
        "stone by effort: 1 from the patch, 10 from a {rock}; asked for by name, the nearer {rock}"
    ))
}

// `supply [gps=...]` (the owner's live report: gathering peat for fuel ignored a chest of peat they pointed at). An automatic mine of
// a named item (here the AI's own mine job) takes exactly what it is short of from the marked plain chest; only a player who may use the engineer directs it. The
// engineer starts with no peat source within 32 tiles, so it can't mine any before the command arrives.
pub(super) async fn check_supply_chest(w: &World<'_>) -> R<String> {
    let case = "planets/supply";
    let raw = async |op: &str, payload: Value| -> R<Value> {
        w.server.raw("planet-lignumis", op, payload).await
    };
    // (`window`: typed in the window showing engineer 0, so the guest needn't stand near it.)
    let say = async |who: i64, text: &str| -> R<Value> {
        let r = raw("test_say", json!({"as": who, "text": text, "window": 0})).await?;
        check_eq!(case, r["ok"], json!(true), "{r}");
        Ok(r)
    };
    for (index, name) in [(0, "Owner"), (5, "Guest")] {
        let r = raw("test_player", json!({"index": index, "name": name})).await?;
        check_eq!(case, r["ok"], json!(true), "test_player {name} ({r})");
    }
    let ai = r##"__ai-engineer-nayfall__ local J = mod('jobs') local rec = storage.engineers[0] local e = rec.entity local s = e.surface "##;
    tool(w, "stop", json!({})).await?;
    let out = w
        .lua(&format!(
            r##"{ai}storage.grants = storage.grants or {{}} storage.grants[0] = {{[5] = true}} local names = J.resolve("peat") local home = e.position local from for r = 0, 192, 16 do for _, d in ipairs({{{{1, 0}}, {{-1, 0}}, {{0, 1}}, {{0, -1}}, {{1, 1}}, {{-1, -1}}, {{1, -1}}, {{-1, 1}}}}) do local q = not from and s.find_non_colliding_position("character", {{home.x + r * d[1], home.y + r * d[2]}}, 4, 0.5) if q and s.count_entities_filtered{{name = names, position = q, radius = 32}} == 0 then from = q end end end if not from then rcon.print("no spot without peat") return end e.teleport(from) local p = s.find_non_colliding_position("wooden-chest", {{from.x + 14, from.y}}, 8, 1, true) local c = s.create_entity{{name = "wooden-chest", position = p, force = e.force}} c.insert{{name = "peat", count = 50}} c.insert{{name = "wood", count = 7}} J.start(rec, "mine", {{name = "peat", count = 20}}) rcon.print(helpers.table_to_json({{x = c.position.x, y = c.position.y, held = rec.job.start_count, target = rec.job.start_count + rec.job.wanted, home = home}}))"##
        ))
        .await?;
    check!(case, out.starts_with('{'), "the supply fixture ({out})");
    let at = parse(&out)?;
    let n = |v: &Value| {
        v.as_i64()
            .ok_or_else(|| format!("[{case}] no number in {at}"))
    };
    let (held, target) = (n(&at["held"])?, n(&at["target"])?);
    let chest = format!(
        r##"local c = s.find_entities_filtered{{name = "wooden-chest", position = {{{}, {}}}, radius = 0.4}}[1] "##,
        at["x"], at["y"]
    );
    let state = async || -> R<Value> {
        parse(
            &w.lua(&format!(
                r##"{ai}{chest}rcon.print(helpers.table_to_json({{peat = c.get_item_count("peat"), wood = c.get_item_count("wood"), held = e.get_item_count("peat"), mining = rec.job ~= nil and rec.job.kind == "mine", direct = rec.job ~= nil and rec.job.direct ~= nil}}))"##
            ))
            .await?,
        )
    };
    async {
        // (The made-up players stand on Nauvis, so the mark names the surface.)
        let command = format!("supply [gps={},{},{}]", at["x"], at["y"], w.surface);
        let pickup = re("^One pickup of peat")?;
        let accepted = |r: &Value| {
            falsy(&r["error"])
                && list(&r["lines"])
                    .iter()
                    .any(|l| pickup.is_match(l.as_str().unwrap_or("")))
        };
        // A player who may not use the engineer changes nothing.
        w.lua(&format!(
            "{ai}storage.grants[0] = {{}} rcon.print('revoked')"
        ))
        .await?;
        let r = raw(
            "test_say",
            json!({"as": 5, "text": command, "window": 0}),
        )
        .await?;
        check!(
            case,
            !accepted(&r),
            "a player without permission is refused ({r})"
        );
        check_eq!(
            case,
            state().await?,
            json!({"peat": 50, "wood": 7, "held": held, "mining": true, "direct": false}),
            "the refused player changed nothing"
        );
        // An allowed guest directs it as its owner does (owner's decision, 2026-12-19).
        w.lua(&format!(
            "{ai}storage.grants[0] = {{[5] = true}} rcon.print('allowed')"
        ))
        .await?;
        let said = say(5, &command).await?;
        check!(
            case,
            accepted(&said),
            "an allowed guest's pickup is accepted ({said})"
        );
        let mut now = state().await?;
        w.lua("game.speed = 10").await?;
        for _ in 0..60 {
            if now["mining"] != json!(true) {
                break;
            }
            sleep(Duration::from_millis(250)).await;
            now = state().await?;
        }
        check_eq!(
            case,
            now,
            json!({"peat": 50 - (target - held), "wood": 7, "held": target, "mining": false, "direct": false}),
            "exactly the shortfall taken from the marked chest ({at}; {now})"
        );
        Ok::<(), String>(())
    }
    .await?;
    w.lua("game.speed = 1").await?;
    tool(w, "stop", json!({})).await?;
    w.lua(&format!(
        r##"{ai}{chest}if c then c.destroy() end e.remove_item{{name = "peat", count = {}}} e.teleport({{{}, {}}}) storage.grants[0] = nil storage.test_players = nil rcon.print(1)"##,
        target - held,
        at["home"]["x"],
        at["home"]["y"]
    ))
    .await?;
    Ok(format!(
        "supply: a player without permission refused; the chest an allowed guest marked gave the {} peat the automatic mine was short of",
        target - held
    ))
}
