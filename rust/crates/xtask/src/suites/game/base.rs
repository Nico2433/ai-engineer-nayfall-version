use super::{Ctx, timed};
use crate::suites::util::num;
use crate::timing;
use crate::{R, check, check_match};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;
const BASE: &str = r###"/sc __ai-engineer-nayfall__ local B, J, A = mod('base_supply'), mod('jobs'), mod('autopilot') local rec for _,r in pairs(storage.engineers) do rec=r end local s=game.surfaces[1] local e=rec.entity local T=storage.test_bs "###;
const COUNTS: &str = r###"local o = {} for k, c in pairs(T) do if c.valid and c.type == "container" then o[k] = c.get_item_count("iron-plate") end end local n = 0 for i = 1, 2 do n = n + T.belt.get_transport_line(i).get_item_count("iron-plate") end o.belt = n rcon.print(helpers.table_to_json(o))"###;
const STEPS: &str = r#"local f, why = B.find(rec, "iron-plate", "normal", 1) if why then rcon.print(why) return end "#;
fn parse(s: &str) -> R<Value> {
    serde_json::from_str(s).map_err(|e| format!("not JSON: {s}: {e}"))
}
fn array(v: &Value) -> R<&Vec<Value>> {
    v.as_array()
        .ok_or_else(|| format!("expected an array: {v}"))
}
async fn warm(c: &Ctx<'_>, code: &str, tries: usize) -> R<Value> {
    for _ in 0..tries {
        let out = c.server.command(&format!("{BASE}{code}")).await?;
        if out.trim() != "scanning" {
            return parse(&out);
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err("the base was never scanned".into())
}
async fn measure(c: &Ctx<'_>, code: &str, re: &regex::Regex) -> R<Vec<f64>> {
    let mut times = Vec::new();
    for _ in 0..60 {
        let s = c.server.command(&format!("{BASE}{code}")).await?;
        if let Some(cap) = re.captures(&s) {
            times.push(cap[1].parse::<f64>().map_err(|e| e.to_string())?);
        }
        sleep(Duration::from_millis(50)).await;
    }
    Ok(times)
}
/// `times` in call order; over a limit, the caller measures again (`timing::retrying`).
fn profile(label: &str, times: &[f64], limit: f64, max: Option<f64>) -> R<()> {
    let mut t = timing::best(label, times);
    t.sort_by(|a, b| b.total_cmp(a));
    let p95 = t[t.len() / 20];
    let median = t[t.len() / 2];
    println!(
        "{label}: {} samples, p95 {p95:.3} ms, median {median:.3} ms, longest {:.3} ms",
        t.len(),
        t[0]
    );
    timed(label, p95, median, limit, max.map(|m| (t[0], m)))
}
pub async fn run(c: &Ctx<'_>) -> R<()> {
    let cmd = async |code: &str| c.server.command(&format!("{BASE}{code}")).await;

    check!(
        "game/base",
        cmd(
            r###"rcon.print(tostring(settings.global["ai-engineer-use-force-production"].value))"###
        )
        .await?
        .trim()
            == "false",
        "{}",
        "off by default"
    );
    let setup = cmd(r###"T = {} storage.test_bs = T T.home = {x = e.position.x, y = e.position.y} s.request_to_generate_chunks({256, 0}, 6) s.force_generate_chunk_requests() for _, x in pairs(s.find_entities_filtered{area = {{60, -200}, {460, 200}}, force = "enemy"}) do x.destroy() end for _, x in pairs(s.find_entities_filtered{area = {{180, -70}, {330, 70}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = 180, 330 do for y = -70, 70 do t[#t + 1] = {name = "grass-1", position = {x, y}} end end s.set_tiles(t) local function ins(name, at, to, force) for _, d in ipairs({0, 4, 8, 12}) do local i = s.create_entity{name = name, position = at, direction = d, force = force or "player"} if i and math.floor(i.drop_position.x) == math.floor(to[1]) and math.floor(i.drop_position.y) == math.floor(to[2]) then return i end if i then i.destroy() end end error("no direction for " .. name) end local function chest(at, n, force) local c = s.create_entity{name = "wooden-chest", position = at, force = force or "player"} if n > 0 then c.insert{name = "iron-plate", count = n} end return c end local function furnace(at, force) return s.create_entity{name = "stone-furnace", position = at, force = force or "player"} end furnace({250, -10}) ins("inserter", {249.5, -8.5}, {249.5, -7.5}) T.CA = chest({249.5, -7.5}, 40) furnace({236, 4}) ins("inserter", {235.5, 5.5}, {235.5, 6.5}) T.CB = chest({235.5, 6.5}, 8) furnace({244, -1}) ins("inserter", {244.5, -2.5}, {244.5, -3.5}) T.D1 = chest({244.5, -3.5}, 100) local a = s.create_entity{name = "assembling-machine-1", position = {244.5, -6.5}, force = "player"} a.set_recipe("iron-gear-wheel") a.get_output_inventory().insert{name = "iron-gear-wheel", count = 10} ins("inserter", {244.5, -4.5}, {244.5, -5.5}) T.D2 = chest({230.5, -10.5}, 100) local rival = game.forces.rival or game.create_force("rival") furnace({232, 10}, "rival") ins("inserter", {231.5, 11.5}, {231.5, 12.5}, "rival") T.R = chest({231.5, 12.5}, 100, "rival") furnace({255, 17}) ins("inserter", {254.5, 18.5}, {254.5, 19.5}) T.CL = chest({254.5, 19.5}, 100) ins("long-handed-inserter", {256.5, 19.5}, {258.5, 19.5}) for x = 236, 239 do s.create_entity{name = "transport-belt", position = {x + 0.5, -20.5}, direction = 4, force = "player"} end ins("inserter", {240.5, -20.5}, {241.5, -20.5}) T.CT = chest({241.5, -20.5}, 0) T.belt = s.find_entity("transport-belt", {239.5, -20.5}) for _, i in ipairs({1, 2}) do for _, p in ipairs({0.25, 0.75}) do T.belt.get_transport_line(i).insert_at(p, {name = "iron-plate", count = 1}) end end for x = 236, 244 do s.create_entity{name = "transport-belt", position = {x + 0.5, -23.5}, direction = 4, force = "player"} end ins("inserter", {240.5, -22.5}, {240.5, -21.5}) T.CB2 = chest({240.5, -21.5}, 0) local bus = s.find_entity("transport-belt", {240.5, -23.5}) for _, p in ipairs({0.25, 0.75}) do bus.get_transport_line(1).insert_at(p, {name = "iron-plate", count = 1}) end furnace({226, 0}) ins("inserter", {225.5, 1.5}, {225.5, 2.5}) T.CG = chest({225.5, 2.5}, 100) e.teleport({240.5, 0.5}) e.remove_item{name = "iron-plate", count = 100000} e.remove_item{name = "iron-gear-wheel", count = 100000} e.remove_item{name = "inserter", count = 100000} rcon.print("ok")"###).await?;
    check!("game/base", setup.trim() == "ok", "{}", setup);
    check!(
        "game/base",
        c.tool("observe", json!({"radius":16}))
            .await?
            .get("base_surplus")
            .is_none(),
        "off: no base_surplus"
    );
    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        true
    ))
    .await?;
    let sources = warm(
        c,
        r###"local l = B.sources(rec) rcon.print(l and helpers.table_to_json(l) or "scanning")"###,
        50,
    )
    .await?;
    let src = array(&sources)?;
    for (x, y, want) in [
        (249.5, -7.5, "chest"),
        (235.5, 6.5, "chest"),
        (241.5, -20.5, "chest"),
        (240.5, -21.5, "chest"),
        (225.5, 2.5, "chest"),
        (244.5, -3.5, ""),
        (230.5, -10.5, ""),
        (254.5, 19.5, ""),
        (231.5, 12.5, ""),
        (244.5, -6.5, "machine"),
    ] {
        let kinds: Vec<_> = src
            .iter()
            .filter(|s| num(&s["x"]) == x && num(&s["y"]) == y)
            .map(|s| &s["kind"])
            .collect();
        check!(
            "game/base",
            if want.is_empty() {
                kinds.is_empty()
            } else {
                kinds.len() == 1 && kinds[0] == want
            },
            "source at {x},{y}: {kinds:?}"
        );
    }
    let belts: Vec<_> = src
        .iter()
        .filter(|s| s["kind"] == "belt")
        .map(|s| json!([s["x"], s["y"]]))
        .collect();
    check!(
        "game/base",
        belts == vec![json!([239.5, -20.5])],
        "only the terminal belt tile"
    );
    println!("{} {}", "base sources:", sources.to_string());

    let classes = parse(&cmd(r###"local function k(x) local en = B.classify(x) return en and en.kind or "none" end local o, made = {}, {} local function mk(name, at) local m = s.create_entity{name = name, position = at, force = "player"} made[#made + 1] = m return m end o.dummy = k(mk("assembling-machine-1", {270.5, 30.5})) local a3 = mk("assembling-machine-1", {282.5, 30.5}) a3.set_recipe("iron-gear-wheel") o.with_recipe = k(a3) o.furnace_empty = k(mk("stone-furnace", {288, 30})) local f2 = mk("stone-furnace", {292, 30}) if f2.type ~= "furnace" then f2.set_recipe("iron-plate") end f2.get_output_inventory().insert{name = "iron-plate", count = 2} o.furnace_with_output = k(f2) for _, m in ipairs(made) do m.destroy() end rcon.print(helpers.table_to_json(o))"###).await?)?;
    check!(
        "game/base",
        classes
            == json!({"dummy":"none","with_recipe":"machine","furnace_empty":"none","furnace_with_output":"machine"}),
        "{}",
        "machines with no recipe and an empty output are skipped"
    );
    cmd("e.teleport({241.5, 1.5}) storage.base_supply.views = {} rcon.print(1)").await?;
    let cold = c.tool("inventory", json!({})).await?["base_surplus"].clone();
    check_match!(
        "game/base",
        cold.as_str().ok_or("expected text")?,
        "still being looked through",
        "{}",
        format!("a cold view is said: {}", cold.to_string())
    );
    warm(
        c,
        r###"local x = B.surplus(rec, 8) rcon.print(x and "[]" or "scanning")"###,
        50,
    )
    .await?;
    let warmed = c.tool("inventory", json!({})).await?["base_surplus"].clone();
    check!(
        "game/base",
        !warmed.is_string(),
        "once scanned, the real values"
    );
    cmd("e.teleport({240.5, 0.5}) rcon.print(1)").await?;

    check!("game/base", warm(c,&format!(r###"local f, why = B.find(rec, "iron-plate", "normal", {}) rcon.print(why or helpers.table_to_json(f and {{x = f.x, y = f.y, avail = f.avail}} or {{none = true}}))"###,10),50).await? == json!({"x":249.5,"y":-7.5,"avail":35}), "{}", "nearest covering 10, past the nearer partial");
    check!("game/base", warm(c,&format!(r###"local f, why = B.find(rec, "iron-plate", "normal", {}) rcon.print(why or helpers.table_to_json(f and {{x = f.x, y = f.y, avail = f.avail}} or {{none = true}}))"###,2),50).await? == json!({"x":235.5,"y":6.5,"avail":3}), "{}", "the nearer one covers 2");
    check!("game/base", warm(c,&format!(r###"local f, why = B.find(rec, "iron-plate", "normal", {}) rcon.print(why or helpers.table_to_json(f and {{x = f.x, y = f.y, avail = f.avail}} or {{none = true}}))"###,200),50).await? == json!({"x":225.5,"y":2.5,"avail":95}), "{}", "none covers 200: the fullest");
    // A few steps on it is the same view; farther, the last one says at once what there is, and never that there is none.
    let near = parse(&cmd(r###"e.teleport({243.5, 0.5}) rcon.print(helpers.table_to_json({ready = B.ready(rec)}))"###).await?)?;
    check!(
        "game/base",
        near == json!({"ready": true}),
        "three tiles on, the same view: {near}"
    );
    let off = parse(&cmd(r###"e.teleport({262.5, 0.5}) local f = B.find(rec, "iron-plate", "normal", 10) local none, why = B.find(rec, "uranium-ore", "normal", 1) local out = {x = f and f.x, none = none == nil, why = why, ready = B.ready(rec)} e.teleport({240.5, 0.5}) rcon.print(helpers.table_to_json(out))"###).await?)?;
    check!(
        "game/base",
        off == json!({"x": 249.5, "none": true, "why": "scanning", "ready": false}),
        "22 tiles off, what the last view holds: {off}"
    );
    cmd(r###"storage.goals = storage.goals or {} storage.goals[42] = {next = 2, list = {{id = 1, status = "ACTIVE", surface = "nauvis", item = "iron-plate", block = {area = {left_top = {x = 222, y = -2}, right_bottom = {x = 228, y = 4}}}}}} storage.base_supply.res = nil rcon.print(1)"###).await?;
    check!("game/base", warm(c,&format!(r###"local f, why = B.find(rec, "iron-plate", "normal", {}) rcon.print(why or helpers.table_to_json(f and {{x = f.x, y = f.y, avail = f.avail}} or {{none = true}}))"###,200),50).await? == json!({"x":249.5,"y":-7.5,"avail":35}), "{}", "another engineer's goal area is reserved");
    cmd(r###"J.start(rec, "supply", {item = "iron-plate", count = 10}) rcon.print(1)"###).await?;
    let trip = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    println!("{} {}", "supply:", trip["data"].to_string());
    check!(
        "game/base",
        trip["kind"] == "job_done",
        "{}",
        trip["data"].to_string()
    );
    check!(
        "game/base",
        trip["data"]["result"]["taken"] == 10,
        "{}",
        "test-game.ts:171"
    );
    check_match!(
        "game/base",
        trip["data"]["result"]["receipts"][0]
            .as_str()
            .ok_or("expected text")?,
        r###"^Took 10 iron-plate from the output chest at \(249\.5,-7\.5\); 30 remain$"###,
        "{}",
        "test-game.ts:172"
    );
    cmd(r###"J.start(rec, "steps", {steps = {{action = "collect", item = "iron-plate", count = 60}}}) rcon.print(1)"###).await?;
    let many = c.wait_for(&["job_done", "job_failed"], 90000).await?;
    println!("{} {}", "collect from the base:", many["data"].to_string());
    check!(
        "game/base",
        many["kind"] == "job_done",
        "{}",
        many["data"].to_string()
    );
    let got = many["data"]["result"]["results"][0].clone();
    check!("game/base", got["collected"] == 31, "{}", got.to_string());
    check_match!(
        "game/base",
        got["note"].as_str().ok_or("expected text")?,
        "Only 31 of the 60",
        "{}",
        "test-game.ts:181"
    );
    check!(
        "game/base",
        got["receipts"].as_array().ok_or("expected an array")?.len() == 3,
        "{}",
        "test-game.ts:182"
    );
    check!(
        "game/base",
        parse(&cmd(COUNTS).await?)?
            == json!({"CA":5,"CB":5,"D1":100,"D2":100,"R":100,"CL":100,"CG":100,"CT":0,"CB2":0,"belt":1}),
        "{}",
        "floors kept, decoys untouched"
    );
    cmd(r###"T.CA.insert{name = "iron-plate", count = 50} B.forget(T.CA) rcon.print(1)"###).await?;
    let rewired = warm(c,r###"local f, why = B.find(rec, "iron-plate", "normal", 10) if why then rcon.print(why) return end local v = s.create_entity{name = "inserter", position = {250.5, -7.5}, direction = 12, force = "player"} if math.floor(v.pickup_position.x) ~= 249 then v.destroy() v = s.create_entity{name = "inserter", position = {250.5, -7.5}, direction = 4, force = "player"} end e.teleport({248.5, -6.5}) local r, w = B.withdraw(rec, f, "iron-plate", "normal", 10) v.destroy() rcon.print(helpers.table_to_json({x = f.x, taken = r and r.taken or 0, why = w, left = T.CA.get_item_count("iron-plate")}))"###,50).await?;
    check!(
        "game/base",
        rewired
            == json!({"x":249.5,"taken":0,"why":"the wooden-chest at {x = 249.5, y = -7.5} isn't production output any more","left":55}),
        "{}",
        rewired.to_string()
    );
    let switched = warm(c,r###"local f, why = B.find(rec, "iron-plate", "normal", 10) if why then rcon.print(why) return end settings.global["ai-engineer-use-force-production"] = {value = false} local r, w = B.withdraw(rec, f, "iron-plate", "normal", 10) settings.global["ai-engineer-use-force-production"] = {value = true} rcon.print(helpers.table_to_json({taken = r and r.taken or 0, why = w}))"###,50).await?;
    check!(
        "game/base",
        switched["taken"] == 0,
        "{}",
        "test-game.ts:196"
    );
    check_match!(
        "game/base",
        switched["why"].as_str().ok_or("expected text")?,
        "turned off",
        "{}",
        "test-game.ts:197"
    );
    cmd(r###"e.teleport({240.5, 0.5}) J.start(rec, "supply", {item = "iron-plate", count = 10}) rcon.print(1)"###).await?;
    sleep(Duration::from_millis(300)).await;
    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        false
    ))
    .await?;
    let walk_off = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    check!(
        "game/base",
        walk_off["data"]["result"]["taken"] == 0,
        "{}",
        walk_off["data"].to_string()
    );
    check!(
        "game/base",
        parse(&cmd(COUNTS).await?)?["CA"] == 55,
        "{}",
        "nothing taken once switched off"
    );
    let off_plan = parse(&cmd(r###"local st = J.make_steps(rec, "iron-plate", e.get_item_count("iron-plate") + 13) rcon.print(helpers.table_to_json(st and st[1] or {}))"###).await?)?;
    check!(
        "game/base",
        off_plan["action"] == "collect",
        "{}",
        "off: make_steps collects as before"
    );
    let off_get = parse(&cmd(r###"local ok, a = pcall(A.H.get_items, rec, A.survey(rec), {{"inserter", 1}}, "test", {no_harvest = true}) rcon.print(helpers.table_to_json({kind = ok and (a and a.kind or "none") or tostring(a)}))"###).await?)?;
    check!(
        "game/base",
        off_get["kind"] != "supply",
        "{}",
        "off: get_items never takes from the base"
    );
    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        true
    ))
    .await?;
    let get_items = warm(c,r###"e.teleport({240.5, 0.5}) local ok, a, w = pcall(A.H.get_items, rec, A.survey(rec), {{"inserter", 1}}, "test", {no_harvest = true}) if not ok then rcon.print(helpers.table_to_json({error = tostring(a)})) return end if not a and w and w:find("looking through") then rcon.print("scanning") return end rcon.print(helpers.table_to_json({kind = a and a.kind or "none", item = a and a.args and a.args.item, why = w}))"###,50).await?;
    check!(
        "game/base",
        json!([get_items["kind"], get_items["item"]]) == json!(["supply", "iron-gear-wheel"]),
        "{}",
        get_items.to_string()
    );
    let mut surplus = Value::Null;
    for _ in 0..20 {
        surplus = c.tool("observe", json!({"radius":16})).await?["base_surplus"].clone();
        if !crate::case::falsy(&surplus) {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }

    println!("{} {}", "base_surplus:", surplus.to_string());
    for (item, n) in [("iron-plate", 50), ("iron-gear-wheel", 9)] {
        check!(
            "game/base",
            array(&surplus)?
                .iter()
                .find(|v| v["item"] == item)
                .is_some_and(|v| v["count"] == n),
            "surplus {item}: {surplus}"
        );
    }

    let home = "e.teleport({240.5, 0.5}) ";
    cmd(&format!("{}{}",home,r###"e.remove_item{name = "iron-plate", count = 100000} e.insert{name = "iron-plate", count = 7} T.CB.insert{name = "iron-plate", count = 3} B.forget(T.CB) rcon.print(1)"###)).await?;
    c.tool(
        "insert",
        json!({"x":249.5,"y":-7.5,"item":"iron-plate","count":10}),
    )
    .await?;
    let into_c_a = c.wait_for(&["job_done", "job_failed"], 240000).await?;
    println!(
        "{} {}",
        "insert into a source:",
        into_c_a["data"].to_string()
    );
    check!(
        "game/base",
        into_c_a["data"]["result"]["inserted"] == 10,
        "{}",
        into_c_a["data"].to_string()
    );
    check!(
        "game/base",
        into_c_a["data"]["result"]["from_base"]["receipts"]
            == json!(["Took 3 iron-plate from the output chest at (235.5,6.5); 5 remain"]),
        "test-game.ts:237: {}",
        into_c_a["data"]["result"]["from_base"]
    );
    check!(
        "game/base",
        parse(&cmd(COUNTS).await?)?["CA"] == 65,
        "{}",
        "the destination only gained"
    );
    cmd(&format!("{}{}",home,r###"T.CA.remove_item{name = "iron-plate", count = 52} e.remove_item{name = "iron-plate", count = 100000} B.forget(T.CA) rcon.print(1)"###)).await?;
    let partial = warm(c,&format!("{}{}",STEPS,r###"local st, w = J.make_steps(rec, "iron-plate", 12) rcon.print(helpers.table_to_json(st or {why = w}))"###),50).await?;
    println!("{} {}", "partial plan:", partial.to_string());
    check!(
        "game/base",
        partial[0] == json!({"action":"collect","item":"iron-plate","count":8}),
        "{}",
        "the base's 8 first"
    );
    let ps = array(&partial)?;
    check!(
        "game/base",
        ps.iter()
            .any(|s| s["action"] == "insert" && s["item"] == "iron-ore" && s["count"] == 4),
        "only 4 smelted"
    );
    check!(
        "game/base",
        ps.iter()
            .find(|s| s["action"] != "collect")
            .is_some_and(|s| s["action"] == "place"),
        "a furnace of its own"
    );

    check!(
        "game/base",
        !ps.iter()
            .any(|s| [(250, -10), (236, 4), (244, -1), (226, 0), (255, 17)]
                .iter()
                .any(|&(x, y)| s["x"] == x && s["y"] == y)),
        "never a furnace it doesn't own"
    );

    let burner = warm(c,&format!("{}{}",STEPS,r###"local st, w = J.make_steps(rec, "burner-inserter", e.get_item_count("burner-inserter") + 1) rcon.print(helpers.table_to_json(st or {why = w}))"###),50).await?;
    println!("{} {}", "burner inserter plan:", burner.to_string());
    check!(
        "game/base",
        array(&burner)?
            .iter()
            .any(|s| s["action"] == "collect" && s["item"] == "iron-gear-wheel" && s["count"] == 1),
        "the gear from the base"
    );
    check!(
        "game/base",
        array(&burner)?
            .iter()
            .any(|s| s["action"] == "craft" && s["recipe"] == "burner-inserter"),
        "burner inserter craft"
    );

    let ghost_list = r###"local l = {} for i = 1, 5 do l[i] = {item = "stone-furnace", quality = "normal", per = 1} end "###;
    cmd(r###"e.remove_item{name = "stone", count = 100000} e.remove_item{name = "stone-furnace", count = 100000} T.CA.insert{name = "stone-furnace", count = 10} B.forget(T.CA) rcon.print(1)"###).await?;
    let stocked = warm(c,&format!("{}{}",STEPS,format!("{}{}",format!("{}{}",ghost_list,"local ok, err = pcall(J.ghost_preflight, rec, l, {x = 240, y = 0}, 10, nil) rec.starter = nil "),"rcon.print(helpers.table_to_json({ok = ok, err = not ok and tostring(err.message or err) or nil}))")),50).await?;
    check!(
        "game/base",
        stocked == json!({"ok":true}),
        "{}",
        "no drills for stocked furnaces"
    );
    cmd(r###"T.CA.remove_item{name = "stone-furnace", count = 10} B.forget(T.CA) rcon.print(1)"###)
        .await?;
    let unstocked = warm(c,&format!("{}{}",STEPS,format!("{}{}",format!("{}{}",ghost_list,"local ok, err = pcall(J.ghost_preflight, rec, l, {x = 240, y = 0}, 10, nil) rec.starter = nil "),"rcon.print(helpers.table_to_json({ok = ok, pending = not ok and err.pending or nil}))")),50).await?;
    check!(
        "game/base",
        unstocked == json!({"ok":false,"pending":true}),
        "{}",
        "with none, drills first"
    );
    let starter_out = warm(c,&format!("{}{}",STEPS,r###"for x = 209, 213 do for y = 29, 33 do s.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 500} end end local d = s.create_entity{name = "burner-mining-drill", position = {211, 31}, direction = 8, force = "player"} local c = s.create_entity{name = "wooden-chest", position = d.drop_position, force = "player"} rec.built[d.unit_number] = d rec.built[c.unit_number] = c T.drill = d rec.own_view = nil local a = J.make_steps(rec, "stone", 60, nil, true) local b1, w1, o1 = J.make_steps(rec, "stone", 60) d.destroy() local b2, w2, o2 = J.make_steps(rec, "stone", 60, nil, true) rcon.print(helpers.table_to_json({own = a and a[1], ores = o1 and #o1 or 0, after = b2 and "plan" or w2, again = o2 and #o2 or 0}))"###),50).await?;
    println!("{} {}", "starter output:", starter_out.to_string());
    check!(
        "game/base",
        starter_out["own"] == json!({"action":"collect","item":"stone","count":60,"wait":true}),
        "{}",
        "collects (waiting) from its own drill's chest"
    );
    check!(
        "game/base",
        starter_out["ores"] == 1,
        "{}",
        "not ready: drills first"
    );
    check_match!(
        "game/base",
        starter_out["after"].as_str().ok_or("expected text")?,
        "drills built for it",
        "{}",
        "test-game.ts:277"
    );
    check!(
        "game/base",
        starter_out["again"] == 0,
        "{}",
        "never the same drills again"
    );
    c.tool(
        "insert",
        json!({"x":230.5,"y":-10.5,"item":"stone","count":60}),
    )
    .await?;
    let handoff = c.wait_for(&["job_done", "job_failed"], 240000).await?;
    cmd("rec.starter = nil J.cancel(rec) rcon.print(1)").await?;
    println!("{} {}", "handoff:", handoff["data"].to_string());
    check!(
        "game/base",
        handoff["kind"] == "job_done",
        "{}",
        handoff["data"].to_string()
    );
    check_match!(
        "game/base",
        handoff["data"]["result"]["pending"]
            .as_str()
            .ok_or("expected text")?,
        "^Not started yet",
        "{}",
        "test-game.ts:285"
    );
    let queued = c.game.tool("queue",json!({"tool":"insert","args":json!({"x":230.5,"y":-10.5,"item":"stone","count":60}),"title":"stone into the chest"})).await?;
    check!("game/base", queued.ok, "queue: {}", queued.error);

    let mut pending_task = false;
    for _ in 0..80 {
        sleep(Duration::from_millis(250)).await;
        pending_task = cmd("rcon.print(tostring(rec.starter ~= nil and rec.starter.task ~= nil))")
            .await?
            .trim()
            == "true";
        if pending_task {
            break;
        }
    }
    check!(
        "game/base",
        pending_task,
        "{}",
        "the task's id goes with the order to its drills"
    );

    let early = c.game.poll(c.after.get()).await?;
    check!(
        "game/base",
        !early["items"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|i| matches!(
                i["kind"].as_str(),
                Some("task_done" | "queue_done" | "task_failed")
            )),
        "no task end at the handover: {early}"
    );
    cmd(&format!("{}{}",home,r###"J.cancel(rec) e.insert{name = "stone", count = 60} local st = rec.starter rec.starter = nil A.start_order(rec, st) rcon.print(1)"###)).await?;
    let task_end = c.wait_for(&["task_done", "task_failed"], 240000).await?;
    println!(
        "{} {}",
        "task after the drills:",
        task_end["data"].to_string()
    );
    check!(
        "game/base",
        task_end["kind"] == "task_done",
        "{}",
        task_end["data"].to_string()
    );
    check!(
        "game/base",
        task_end["data"]["result"]["inserted"] == 60,
        "{}",
        task_end["data"].to_string()
    );

    // A second queued insert, this time with no test-side restart or inventory changes once queued.
    let owner = c
        .server
        .raw("test-app", "test_player", json!({"index":0,"name":"Owner"}))
        .await?;
    check!("game/base", owner["ok"] == true, "register owner: {owner}");
    let before = parse(&cmd(r#"T.stock = s.create_entity{name = "wooden-chest", position = {236.5, -8.5}, force = e.force} T.stock.insert{name = "stone", count = 45} T.stock.insert{name = "copper-plate", count = 9} e.remove_item{name = "stone", count = 100000} e.insert{name = "stone", count = 3} rcon.print(helpers.table_to_json({held = e.get_item_count("stone"), isolated = not B.classify(T.stock), dest = T.D2.get_item_count("stone"), drills = s.count_entities_filtered{type = "mining-drill", force = e.force}}))"#).await?)?;
    check!(
        "game/base",
        before["held"] == 3 && before["isolated"] == true,
        "stock fixture: {before}"
    );
    let title = "stone from the owner's stock";
    let order = c.tool("queue", json!({"tool":"insert","args":{"x":230.5,"y":-10.5,"item":"stone","count":23},"title":title})).await?;
    let id = order["queued"]["id"]
        .as_i64()
        .ok_or("missing queued stock task id")?;
    let started = c.wait(&["task_started", "task_failed"]).await?;
    check!(
        "game/base",
        started["kind"] == "task_started" && started["data"]["id"] == id,
        "stock task: {started}"
    );
    let mut armed = false;
    for _ in 0..80 {
        armed = cmd(&format!(
            "rcon.print(tostring(rec.starter ~= nil and rec.starter.task == {id}))"
        ))
        .await?
        .trim()
            == "true";
        if armed {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    check!(
        "game/base",
        armed,
        "stock task {id} never reached the drill handoff"
    );
    let say = c
        .server
        .raw(
            "test-app",
            "test_say",
            json!({"as":0,"text":"supply [gps=236.5,-8.5]"}),
        )
        .await?;
    check!(
        "game/base",
        say["ok"] == true && say["error"].is_null(),
        "owner's supply command: {say}"
    );
    let done = c.wait_for(&["task_done", "task_failed"], 240000).await?;
    check!(
        "game/base",
        done["kind"] == "task_done"
            && done["data"]["id"] == id
            && done["data"]["result"]["inserted"] == 23,
        "stock task completion: {done}"
    );
    let after_done = c.after.get();
    let end = c.wait(&["task_done", "task_failed", "queue_done"]).await?;
    check!(
        "game/base",
        end["kind"] == "queue_done" && end["data"]["last"] == title,
        "stock queue end: {end}"
    );
    let after = parse(&cmd(r#"rcon.print(helpers.table_to_json({stone = T.stock.get_item_count("stone"), copper = T.stock.get_item_count("copper-plate"), dest = T.D2.get_item_count("stone"), held = e.get_item_count("stone"), drills = s.count_entities_filtered{type = "mining-drill", force = e.force}, waiting = rec.starter ~= nil}))"#).await?)?;
    check!(
        "game/base",
        after
            == json!({"stone":25,"copper":9,"dest":before["dest"].as_i64().ok_or("missing initial destination count")? + 23,"held":0,"drills":before["drills"],"waiting":false}),
        "stock delivery: before {before}, after {after}"
    );
    let feed = c.game.poll(after_done).await?;
    check!(
        "game/base",
        !array(&feed["items"])?.iter().any(|i| i["data"]["id"] == id
            && matches!(
                i["kind"].as_str(),
                Some("task_done" | "task_started" | "task_failed")
            )),
        "duplicate stock task event: {feed}"
    );
    cmd("T.stock.destroy() T.stock = nil rcon.print(1)").await?;

    for how in ["cancel", "stop"] {
        c.game.tool("queue", json!({"action":"resume"})).await?;
        c.game.tool("queue",json!({"tool":"insert","args":{"x":230.5,"y":-10.5,"item":"stone","count":60},"title":format!("stone, then {how}")})).await?;
        let mut id = -1.;
        for _ in 0..80 {
            sleep(Duration::from_millis(250)).await;
            id=crate::case::number(&cmd("rcon.print(rec.starter and rec.starter.task or -1) if rec.starter then T.st = rec.starter end").await?);
            if id >= 0. {
                break;
            }
        }
        check!(
            "game/base",
            id >= 0.,
            "{how}: the task waits with its order for the drills"
        );
        if how == "cancel" {
            check!(
                "game/base",
                c.game
                    .tool("queue", json!({"action":"cancel","id":id as i64}))
                    .await?
                    .ok,
                "cancel"
            );
        } else {
            c.tool("stop", json!({})).await?;
        }
        check!(
            "game/base",
            cmd("rcon.print(tostring(rec.starter == nil))")
                .await?
                .trim()
                == "true",
            "{how}: no starter left"
        );
        let status=cmd(&format!("for _, t in ipairs(storage.tasks[rec.id].list) do if t.id == {id} then rcon.print(t.status .. \" \" .. tostring(storage.tasks[rec.id].paused == true)) end end")).await?;
        check!(
            "game/base",
            status.trim()
                == if how == "cancel" {
                    "cancelled false"
                } else {
                    "queued true"
                },
            "{how}: the task's state"
        );
        cmd("J.cancel(rec) A.start_order(rec, T.st) rcon.print(tostring(rec.job == nil))").await?;
        check!(
            "game/base",
            cmd("rcon.print(tostring(rec.job == nil))").await?.trim() == "true",
            "{how}: the order isn't started again"
        );
    }
    c.game.tool("queue", json!({"action":"clear"})).await?;
    c.game.tool("queue", json!({"action":"resume"})).await?;
    cmd(r###"s.create_entity{name = "stone-furnace", position = {246, 12}, force = "player"} for _, d in ipairs({0, 4, 8, 12}) do local x = s.create_entity{name = "inserter", position = {245.5, 13.5}, direction = d, force = "player"} if math.floor(x.drop_position.y) == 14 and math.floor(x.drop_position.x) == 245 then break end x.destroy() end T.own = s.create_entity{name = "wooden-chest", position = {245.5, 14.5}, force = "player"} T.own.insert{name = "iron-gear-wheel", count = 10} rec.built[T.own.unit_number] = T.own rec.own_view = nil e.remove_item{name = "iron-gear-wheel", count = 100000} B.forget(T.own) rcon.print(1)"###).await?;
    let once = warm(c,&format!("{}{}",STEPS,r###"local st, w = J.make_steps(rec, "iron-gear-wheel", 24) rcon.print(helpers.table_to_json(st or {why = w}))"###),50).await?;
    check!(
        "game/base",
        once[0] == json!({"action":"collect","item":"iron-gear-wheel","count":19}),
        "{}",
        format!("own and shared counted once ({})", once.to_string())
    );
    let copies = parse(&cmd(r###"rec.own_view = nil local a, b, c = {}, {}, {} J.stock_stage(rec, a, "iron-gear-wheel", e.get_item_count("iron-gear-wheel") + 5) local n1 = a.collect and #a.collect or 0 if a.collect then while #a.collect > 0 do table.remove(a.collect) end end J.stock_stage(rec, b, "iron-gear-wheel", e.get_item_count("iron-gear-wheel") + 5) rcon.print(helpers.table_to_json({first = n1, second = b.collect and #b.collect or 0}))"###).await?)?;
    check!(
        "game/base",
        (num(&copies["first"]) > 0.) && (copies["second"] == copies["first"]),
        "{}",
        format!(
            "a second order sees the same own sources ({})",
            copies.to_string()
        )
    );
    cmd(&format!("{}{}",home,r###"J.start(rec, "steps", {steps = {{action = "collect", item = "iron-gear-wheel", count = 5}}}) T.own.force = "rival" rcon.print(1)"###)).await?;
    let recheck = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    println!(
        "{} {}",
        "own source given away:",
        recheck["data"].to_string()
    );
    check!(
        "game/base",
        recheck["data"]["result"]["results"][0]["collected"] == 5,
        "{}",
        recheck["data"].to_string()
    );
    check!(
        "game/base",
        crate::case::number(
            &cmd(r###"rcon.print(T.own.get_item_count("iron-gear-wheel"))"###).await?
        ) == 10.,
        "{}",
        "the chest given away kept its gears"
    );
    cmd(r###"local a = s.create_entity{name = "assembling-machine-1", position = {236.5, 18.5}, force = "player"} a.set_recipe("iron-gear-wheel") a.get_output_inventory().insert{name = "iron-gear-wheel", count = 8} rec.built[a.unit_number] = a T.asm = a rec.own_view = nil e.remove_item{name = "iron-gear-wheel", count = 100000} rcon.print(1)"###).await?;
    cmd(&format!("{}{}",format!("{}{}",format!("{}{}",home,r###"J.start(rec, "steps", {steps = {{action = "collect", item = "iron-gear-wheel", count = 4}}}) "###),r###"storage.goals[44] = {next = 2, list = {{id = 1, status = "ACTIVE", surface = "nauvis", item = "iron-gear-wheel", block = {area = {left_top = {x = 233, y = 15}, right_bottom = {x = 240, y = 22}}}}}} "###),"storage.base_supply.res = nil rcon.print(1)")).await?;
    let reserved_own = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    println!(
        "{} {}",
        "own assembler reserved:",
        reserved_own["data"].to_string()
    );
    check!(
        "game/base",
        reserved_own["data"]["result"]["results"][0]["collected"] == 4,
        "{}",
        reserved_own["data"].to_string()
    );
    check!(
        "game/base",
        crate::case::number(
            &cmd(
                r###"rcon.print(T.asm.get_output_inventory().get_item_count("iron-gear-wheel"))"###
            )
            .await?
        ) == 8.,
        "{}",
        "the reserved assembler kept its gears"
    );
    cmd("storage.goals[44] = nil rec.built[T.asm.unit_number] = nil T.asm.destroy() rec.own_view = nil storage.base_supply.res = nil rcon.print(1)").await?;
    cmd(r###"storage.goals[43] = {next = 2, list = {{id = 1, status = "ACTIVE", surface = "nauvis", item = "iron-plate", block = {area = {left_top = {x = 241, y = -21}, right_bottom = {x = 242, y = -20}}}}}} storage.base_supply.res = nil rcon.print(1)"###).await?;
    let reserved_belt = warm(c,r###"local l = B.sources(rec) if not l then rcon.print("scanning") return end local n = 0 for _, x in ipairs(l) do if x.kind == "belt" then n = n + 1 end end rcon.print(n)"###,50).await?;
    check!(
        "game/base",
        reserved_belt == 0,
        "{}",
        "the belt feeding a reserved chest"
    );
    cmd("storage.goals[43] = nil storage.base_supply.res = nil rcon.print(1)").await?;
    cmd(&format!("{}{}",format!("{}{}",home,"rec.auto = rec.auto or {} rec.auto.saving_plates = {goal = 999, till = game.tick + 100000} "),r###"J.start(rec, "supply", {item = "iron-plate", count = 2, plates = {["iron-plate"] = true}}) rcon.print(1)"###)).await?;
    let saving = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    cmd("rec.auto.saving_plates = nil rcon.print(1)").await?;
    check!(
        "game/base",
        saving["data"]["result"]["taken"] == 0,
        "{}",
        saving["data"].to_string()
    );
    check_match!(
        "game/base",
        saving["data"]["result"]["changed"]
            .as_str()
            .ok_or("expected text")?,
        "saved",
        "{}",
        "test-game.ts:374"
    );
    cmd(&format!("{}{}",format!("{}{}",home,r###"T.ghost = s.create_entity{name = "entity-ghost", inner_name = "wooden-chest", position = {238.5, 8.5}, force = "player"} "###),r###"J.start(rec, "supply", {item = "iron-plate", count = 2, ghost = T.ghost}) rcon.print(1)"###)).await?;
    sleep(Duration::from_millis(200)).await;
    cmd("if T.ghost.valid then T.ghost.destroy() end rcon.print(1)").await?;
    let ghost_gone = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    check!(
        "game/base",
        ghost_gone["data"]["result"]["taken"] == 0,
        "{}",
        ghost_gone["data"].to_string()
    );
    check_match!(
        "game/base",
        ghost_gone["data"]["result"]["changed"]
            .as_str()
            .ok_or("expected text")?,
        "ghost",
        "{}",
        "test-game.ts:381"
    );
    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        false
    ))
    .await?;
    check!(
        "game/base",
        cmd("rcon.print(tostring(storage.base_supply == nil))")
            .await?
            .trim()
            == "true",
        "{}",
        "off drops the cache"
    );
    cmd(r###"e.teleport({180.5, 0.5}) J.start(rec, "steps", {steps = {{action = "collect", item = "iron-plate", count = 5}}}) rcon.print(1)"###).await?;
    sleep(Duration::from_millis(300)).await;
    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        true
    ))
    .await?;
    let legacy = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    println!("{} {}", "legacy collect:", legacy["data"].to_string());
    check!(
        "game/base",
        legacy["data"]["result"]["results"][0]["collected"] == 0,
        "{}",
        legacy["data"].to_string()
    );
    let legacy_counts = parse(&cmd(COUNTS).await?)?;
    check!(
        "game/base",
        json!([legacy_counts["D1"], legacy_counts["D2"]]) == json!([100, 100]),
        "{}",
        "nothing taken from others' chests once on"
    );
    cmd(&format!("{}{}",format!("{}{}",r###"local dir for _, d in ipairs({0, 4, 8, 12}) do local i = s.create_entity{name = "inserter", position = {256.5, 33.5}, direction = d, force = "player"} local ok = math.floor(i.drop_position.y) == 34 i.destroy() if ok then dir = d break end end for r = 0, 9 do local y = 32 + 3 * r for x = 256, 287 do s.create_entity{name = "transport-belt", position = {x + 0.5, y + 0.5}, direction = 4, force = "player"} s.create_entity{name = "inserter", position = {x + 0.5, y + 1.5}, direction = dir, force = "player"} local c = s.create_entity{name = "wooden-chest", position = {x + 0.5, y + 2.5}, force = "player"} c.insert{name = "copper-plate", count = 10} end end "###,home),"rcon.print(1)")).await?;
    let re = regex::Regex::new(r"Duration: ([\d.]+)ms").unwrap();
    timing::retrying(async || {
        cmd("B.orig = B.orig or B.tick B.prof = {} B.tick = function() local p = helpers.create_profiler() B.orig() p.stop() B.prof[#B.prof + 1] = p end storage.base_supply = nil local function ask(s, f, at) storage.base_supply = storage.base_supply or {cells = {}, scans = {}} local d, key = storage.base_supply, s.index .. \"|\" .. f.index d.cells[key] = d.cells[key] or {} for cx = math.floor(at.x / 8) - 8, math.floor(at.x / 8) + 8 do for cy = math.floor(at.y / 8) - 8, math.floor(at.y / 8) + 8 do B.enqueue(d, key, {surface = s.index, force = f.index}, {x = cx, y = cy, k = cx * 1048576 + cy}) end end end ask(e.surface, e.force, e.position) rcon.print(1)").await?;
        let dense_sources = warm(c,r###"local l = B.sources(rec) if not l then rcon.print("scanning") return end local n = 0 for _, x in ipairs(l) do if x.y > 32 and x.kind == "chest" then n = n + 1 end end rcon.print(n)"###,600).await?;
        let prof = cmd(
            r###"B.tick = B.orig for _, p in ipairs(B.prof) do rcon.print({"", p}) end B.prof = nil"###,
        )
        .await?;
        let ticks = re
            .captures_iter(&prof)
            .map(|m| m[1].parse::<f64>().map_err(|e| e.to_string()))
            .collect::<R<Vec<_>>>()?;

        check!(
            "game/base-timing",
            num(&dense_sources) > 100.,
            "dense chests: {dense_sources}"
        );
        check!(
            "game/base-timing",
            ticks.len() > 10,
            "base_supply.tick timed: {}",
            ticks.len()
        );
        profile("base_supply.tick", &ticks, 1., Some(3.))
    })
    .await?;
    let decision = r###"local p = helpers.create_profiler() local l = B.around(rec) if not l then p.stop() rcon.print("scanning") return end B.find(rec, "copper-plate", "normal", 10) B.available(rec, "iron-plate") B.available(rec, "iron-gear-wheel") B.find(rec, "iron-plate", "normal", 3) p.stop() rcon.print({"", p})"###;
    warm(c,r###"B.VIEW_TTL = 1000000000 local l = B.sources(rec) rcon.print(l and #l or "scanning")"###,600).await?;
    timing::retrying(async || {
        let decisions = measure(c, decision, &re).await?;
        check!("game/base-timing", decisions.len() >= 55, "decisions timed");
        profile("a decision on the dense chunk", &decisions, 1., None)
    })
    .await?;

    cmd(&format!(
        "{}{}",
        home, "J.cancel(rec) rec.starter = nil rec.own_view = nil rcon.print(1)"
    ))
    .await?;
    sleep(Duration::from_millis(1500)).await;
    println!("{} {}", "order decision state:",cmd("local n = 0 for _ in pairs(rec.built) do n = n + 1 end rcon.print(helpers.table_to_json({built = n, near = #(rec.own_view and rec.own_view.list or {}), job = rec.job and rec.job.describe or false, x = e.position.x, y = e.position.y}))").await?.trim());
    let decide = |item: &str, n: i64| {
        format!(
            r#"{}J.make_steps(rec, "{item}", e.get_item_count("{item}") + {n}) p.stop() rcon.print({{"", p}})"#,
            r###"local p = helpers.create_profiler() if not B.around(rec) then p.stop() rcon.print("scanning") return end J.stock_stage(rec, {}, "copper-plate", e.get_item_count("copper-plate") + 20) "###
        )
    };

    for (label, item, limit) in [
        ("a stocked give/insert decision", "copper-plate", 1.),
        ("a planned give/insert decision", "iron-gear-wheel", 3.),
    ] {
        timing::retrying(async || {
            let times = measure(c, &decide(item, 5), &re).await?;
            check!(
                "game/base-timing",
                times.len() >= 55,
                "the give/insert decisions were timed"
            );
            profile(label, &times, limit, None)
        })
        .await?;
    }
    println!(
        "own buildings: {}",
        cmd("local n = 0 for _ in pairs(rec.built) do n = n + 1 end rcon.print(n)").await?
    );

    cmd("B.VIEW_TTL = 60 rcon.print(1)").await?;
    let surplus_ms = cmd(
        r#"local p = helpers.create_profiler() B.surplus(rec, 8) p.stop() rcon.print({"", p})"#,
    )
    .await?;
    println!("surplus: {surplus_ms}");

    let engine = cmd(r###"local w = {{e.position.x - 64, e.position.y - 64}, {e.position.x + 64, e.position.y + 64}} local t = {} for _, it in ipairs({"copper-plate", "iron-plate"}) do local p = helpers.create_profiler() local l = s.find_entities_filtered{area = w, force = e.force, type = {"container", "furnace", "assembling-machine"}, has_item_inside = {name = it, quality = "normal"}} p.stop() rcon.print({"", it, " ", #l, " ", p}) end"###).await?;
    println!(
        "has_item_inside on the dense chunk: {}",
        engine.split_whitespace().collect::<Vec<_>>().join(" ")
    );

    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        false
    ))
    .await?;
    cmd("storage.goals[42] = nil rec.built[T.drill and T.drill.valid and T.drill.unit_number or 0] = nil rec.built[T.own and T.own.valid and T.own.unit_number or 0] = nil e.teleport(T.home) storage.test_bs = nil rcon.print(1)").await?;
    let cmd = async |code: &str| {
        c.server.command(&format!("{}{}","/sc __ai-engineer-nayfall__ local rec for _,r in pairs(storage.engineers) do rec=r end local s=game.surfaces[1] local e=rec.entity local inv=e.get_main_inventory() ",code)).await
    };

    let ground = r###"local n = 0 for _, x in ipairs(s.find_entities_filtered{type = "item-entity", position = {203.5, 50.5}, radius = 3}) do if x.stack.valid_for_read and x.stack.name == "iron-gear-wheel" then n = n + x.stack.count end end "###;
    check!("game/items-state", cmd(r###"storage.test_ik = {x = e.position.x, y = e.position.y} e.teleport({200.5, 50.5}) e.remove_item{name = "iron-gear-wheel", count = 100000} e.remove_item{name = "wood", count = 100000} e.insert{name = "wood", count = 10} e.insert{name = "wooden-chest", count = 1} e.insert{name = "iron-gear-wheel", count = 70} inv.insert{name = "stone-brick", count = inv.count_empty_stacks() * 100} s.create_entity{name = "tree-01", position = {203.5, 50.5}} s.create_entity{name = "item-on-ground", position = {203.5, 50.5}, stack = {name = "iron-gear-wheel", count = 100}} rcon.print(inv.count_empty_stacks() .. " " .. inv.get_insertable_count("iron-gear-wheel"))"###).await?.trim() == "0 30", "{}", "the room left");
    c.tool("place", json!({"item":"wooden-chest","x":203.5,"y":50.5}))
        .await?;
    let placed = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    let after = parse(&cmd(&format!("{}{}",ground,r###"rcon.print(helpers.table_to_json({held = e.get_item_count("iron-gear-wheel"), ground = n}))"###)).await?)?;
    println!(
        "{} {} {}",
        "ground stack:",
        placed["data"].to_string(),
        after.to_string()
    );
    check!(
        "game/items-state",
        after == json!({"held":100,"ground":70}),
        "{}",
        "30 picked up, the other 70 left on the ground"
    );
    // (A normal chest left in the pack by the lines before is what build_site builds from first - held_stack prefers a normal stack, by design - so the pack is emptied of those too.)
    // The shared build_site: the held stack's quality goes into the entity and comes out of the inventory (a quality mod's `uncommon`
    // when the world has it, else normal), and the build hooks of a player's build (rec.built, jobs.on_placed) run.
    let built = parse(&cmd(r###"local q = prototypes.quality["uncommon"] and "uncommon" or "normal" e.teleport({200.5, 60.5}) e.remove_item{name = "wooden-chest", count = 100000, quality = q} e.remove_item{name = "wooden-chest", count = 100000} e.insert{name = "wooden-chest", count = 2, quality = q} local F = mod("jobs") local was, hit = F.on_placed, 0 F.on_placed = function() hit = hit + 1 end local b = mod("build_site") local p = b.place(rec, {name = "wooden-chest", position = {203.5, 60.5}}) F.on_placed = was local left = e.get_item_count({name = "wooden-chest", quality = q}) rcon.print(helpers.table_to_json({q = q, placed = p and p.quality.name, left = left, built = p and rec.built[p.unit_number] == p, hook = hit})) if p then p.destroy() end e.remove_item{name = "wooden-chest", count = 100000, quality = q}"###).await?)?;
    println!("build_site: {built}");
    check!(
        "game/items-state",
        built["placed"] == built["q"]
            && built["left"] == 1
            && built["built"] == true
            && built["hook"] == 1,
        "{}",
        "a placement keeps the held quality, uses one of it up, and runs the build hooks"
    );
    cmd(&format!("{}{}",format!("{}{}",format!("{}{}",r###"e.remove_item{name = "stone-brick", count = 100000} e.remove_item{name = "iron-gear-wheel", count = 100000} e.remove_item{name = "repair-pack", count = 100000} "###,format!(r###"{} for _, x in ipairs(s.find_entities_filtered{{type = "item-entity", position = {{203.5, 50.5}}, radius = 3}}) do x.destroy() end "###,ground)),r###"local c = s.create_entity{name = "wooden-chest", position = {206.5, 50.5}, force = "player"} c.insert{name = "repair-pack", count = 5} "###),r###"c.get_inventory(defines.inventory.chest)[1].durability = 123 s.create_entity{name = "wooden-chest", position = {209.5, 50.5}, force = "player"} rcon.print(1)"###)).await?;
    c.tool(
        "take",
        json!({"x":206.5,"y":50.5,"item":"repair-pack","count":5}),
    )
    .await?;
    let took = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    check!(
        "game/items-state",
        took["kind"] == "job_done",
        "{}",
        took["data"].to_string()
    );
    let held_dur = crate::case::number(&cmd(r###"local st = inv.find_item_stack("repair-pack") rcon.print(st and st.count == 5 and st.durability or -1)"###).await?);
    c.tool(
        "insert",
        json!({"x":209.5,"y":50.5,"item":"repair-pack","count":5}),
    )
    .await?;
    let put = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    check!(
        "game/items-state",
        put["kind"] == "job_done",
        "{}",
        put["data"].to_string()
    );
    let chest_dur = crate::case::number(&cmd(r###"local c = s.find_entity("wooden-chest", {209.5, 50.5}) local st = c.get_inventory(defines.inventory.chest)[1] rcon.print(st.valid_for_read and st.count == 5 and st.durability or -1)"###).await?);
    println!(
        "{}",
        format!(
            "repair pack durability: held {}, in the chest {}",
            held_dur, chest_dur
        )
    );
    check!(
        "game/items-state",
        held_dur == 123. && chest_dur == 123.,
        "durability survives take and insert"
    );
    let rounds = r###"local function rounds(inv) local n = 0 for i = 1, #inv do local st = inv[i] if st.valid_for_read and st.name == "firearm-magazine" then n = n + (st.count - 1) * 10 + st.ammo end end return n end "###;
    let before = crate::case::number(&cmd(&format!("{}{}",format!("{}{}",format!("{}{}",format!("{}{}",format!("{}{}",format!("{}{}",rounds,r###"e.remove_item{name = "repair-pack", count = 100000} "###),r###"for i = 1, #inv do if inv[i].valid_for_read and inv[i].name == "firearm-magazine" then inv[i].clear() end end "###),r###"inv.insert{name = "firearm-magazine", count = 197} inv.insert{name = "stone-brick", count = inv.count_empty_stacks() * 100} "###),r###"local c = s.create_entity{name = "wooden-chest", position = {212.5, 50.5}, force = "player"} c.insert{name = "firearm-magazine", count = 10} "###),"c.get_inventory(defines.inventory.chest)[1].ammo = 4 storage.test_mag = c "),"rcon.print(rounds(inv) + rounds(c.get_inventory(defines.inventory.chest)))")).await?);
    c.tool(
        "take",
        json!({"x":212.5,"y":50.5,"item":"firearm-magazine","count":5}),
    )
    .await?;
    let mags = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    let after_rounds = parse(&cmd(&format!("{}{}",format!("{}{}",rounds,"local c = storage.test_mag.get_inventory(defines.inventory.chest) "),r###"rcon.print(helpers.table_to_json({total = rounds(inv) + rounds(c), held = inv.get_item_count("firearm-magazine"), left = c.get_item_count("firearm-magazine")}))"###)).await?)?;
    println!(
        "{} {} {} {}",
        "magazines:",
        mags["data"].to_string(),
        before,
        after_rounds.to_string()
    );
    check!(
        "game/items-state",
        num(&after_rounds["total"]) == before
            && after_rounds == json!({"total":after_rounds["total"],"held":200,"left":7}),
        "3 moved, every round kept: {after_rounds}"
    );
    cmd(r###"e.remove_item{name = "stone-brick", count = 100000} e.remove_item{name = "firearm-magazine", count = 100000} storage.test_mag = nil rcon.print(1)"###).await?;
    cmd("e.teleport(storage.test_ik) storage.test_ik = nil rcon.print(1)").await?;
    Ok(())
}
