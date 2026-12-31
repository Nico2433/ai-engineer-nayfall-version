use super::{Ctx, timed};
use crate::suites::util::num;
use crate::timing;
use crate::{R, check, check_match};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;
mod handling;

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
    // (Its inserters need the research: in a whole run the cases before have it.)
    c.lua(r###"for _, n in ipairs({"steam-power", "electronics", "automation"}) do game.forces.player.technologies[n].researched = true end"###).await?;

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
    let setup = cmd(r###"T = {} storage.test_bs = T T.home = {x = e.position.x, y = e.position.y} s.request_to_generate_chunks({256, 0}, 6) s.force_generate_chunk_requests() for _, x in pairs(s.find_entities_filtered{area = {{60, -200}, {460, 200}}, force = "enemy"}) do x.destroy() end for _, x in pairs(s.find_entities_filtered{area = {{180, -70}, {330, 70}}}) do if x.type ~= "character" then x.destroy() end end local t = {} for x = 180, 330 do for y = -70, 70 do t[#t + 1] = {name = "grass-1", position = {x, y}} end end s.set_tiles(t) local function ins(name, at, to, force) for _, d in ipairs({0, 4, 8, 12}) do local i = s.create_entity{name = name, position = at, direction = d, force = force or "player"} if i and math.floor(i.drop_position.x) == math.floor(to[1]) and math.floor(i.drop_position.y) == math.floor(to[2]) then return i end if i then i.destroy() end end error("no direction for " .. name) end local function chest(at, n, force) local c = s.create_entity{name = "wooden-chest", position = at, force = force or "player"} if n > 0 then c.insert{name = "iron-plate", count = n} end return c end local function furnace(at, force) return s.create_entity{name = "stone-furnace", position = at, force = force or "player"} end furnace({250, -10}) ins("inserter", {249.5, -8.5}, {249.5, -7.5}) T.CA = chest({249.5, -7.5}, 40) furnace({236, 4}) ins("inserter", {235.5, 5.5}, {235.5, 6.5}) T.CB = chest({235.5, 6.5}, 8) furnace({244, -1}) ins("inserter", {244.5, -2.5}, {244.5, -3.5}) T.D1 = chest({244.5, -3.5}, 100) local a = s.create_entity{name = "assembling-machine-1", position = {244.5, -6.5}, force = "player"} a.set_recipe("iron-gear-wheel") a.get_output_inventory().insert{name = "iron-gear-wheel", count = 10} ins("inserter", {244.5, -4.5}, {244.5, -5.5}) T.D2 = chest({230.5, -10.5}, 100) local rival = game.forces.rival or game.create_force("rival") furnace({232, 10}, "rival") ins("inserter", {231.5, 11.5}, {231.5, 12.5}, "rival") T.R = chest({231.5, 12.5}, 100, "rival") furnace({255, 17}) ins("inserter", {254.5, 18.5}, {254.5, 19.5}) T.CL = chest({254.5, 19.5}, 100) ins("long-handed-inserter", {256.5, 19.5}, {258.5, 19.5}) for x = 236, 239 do s.create_entity{name = "transport-belt", position = {x + 0.5, -20.5}, direction = 4, force = "player"} end ins("inserter", {240.5, -20.5}, {241.5, -20.5}) T.CT = chest({241.5, -20.5}, 0) T.belt = s.find_entity("transport-belt", {239.5, -20.5}) for _, i in ipairs({1, 2}) do for _, p in ipairs({0.25, 0.75}) do T.belt.get_transport_line(i).insert_at(p, {name = "iron-plate", count = 1}) end end for x = 236, 244 do s.create_entity{name = "transport-belt", position = {x + 0.5, -23.5}, direction = 4, force = "player"} end ins("inserter", {240.5, -22.5}, {240.5, -21.5}) T.CB2 = chest({240.5, -21.5}, 0) local bus = s.find_entity("transport-belt", {240.5, -23.5}) for _, p in ipairs({0.25, 0.75}) do bus.get_transport_line(1).insert_at(p, {name = "iron-plate", count = 1}) end furnace({226, 0}) ins("inserter", {225.5, 1.5}, {225.5, 2.5}) T.CG = chest({225.5, 2.5}, 100) e.teleport({240.5, 0.5}) e.remove_item{name = "iron-plate", count = 100000} e.remove_item{name = "iron-gear-wheel", count = 100000} e.remove_item{name = "inserter", count = 100000} T.machine = a T.fixture = {} for _, x in pairs(s.find_entities_filtered{force = e.force}) do if x.unit_number then T.fixture[x.unit_number] = true end end rcon.print("ok")"###).await?;
    check!("game/base", setup.trim() == "ok", "{}", setup);
    // (Drills are only asked for where there is stone to drill near home: in a whole run the cases before leave some.)
    c.lua(r###"local s = game.surfaces[1] if s.count_entities_filtered{name = "stone", position = {240, 0}, radius = 120} == 0 then for x = 270, 274 do for y = 50, 54 do s.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 500} end end end"###).await?;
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
        // (An arm draws on this one and on (254.5, 19.5): sources that keep a stack at least, all they hold.)
        (244.5, -3.5, "chest"),
        // (Nothing fills or empties it: the last of them.)
        (230.5, -10.5, "chest"),
        (254.5, 19.5, "chest"),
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
    println!("base sources: {}", sources);

    let classes = parse(&cmd(r###"local function k(x) local en = B.classify(x) return en and en.kind or "none" end local o, made = {}, {} local function mk(name, at) local m = s.create_entity{name = name, position = at, force = "player"} made[#made + 1] = m return m end o.dummy = k(mk("assembling-machine-1", {270.5, 30.5})) local a3 = mk("assembling-machine-1", {282.5, 30.5}) a3.set_recipe("iron-gear-wheel") o.with_recipe = k(a3) o.furnace_empty = k(mk("stone-furnace", {288, 30})) local f2 = mk("stone-furnace", {292, 30}) if f2.type ~= "furnace" then f2.set_recipe("iron-plate") end f2.get_output_inventory().insert{name = "iron-plate", count = 2} o.furnace_with_output = k(f2) for _, m in ipairs(made) do m.destroy() end rcon.print(helpers.table_to_json(o))"###).await?)?;
    check!(
        "game/base",
        classes
            == json!({"dummy":"none","with_recipe":"machine","furnace_empty":"none","furnace_with_output":"machine"}),
        "{}",
        "machines with no recipe and an empty output are skipped"
    );
    // (What it is as a source is far-stock's: emptied, the rest of the case is about the production's.)
    cmd("T.D2.get_inventory(defines.inventory.chest).clear() B.forget(T.D2) rcon.print(1)").await?;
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
    let other = warm(c,&format!(r###"local f, why = B.find(rec, "iron-plate", "normal", {}) rcon.print(why or helpers.table_to_json(f and {{x = f.x, y = f.y, avail = f.avail}} or {{none = true}}))"###,200),50).await?;
    check!(
        "game/base",
        other == json!({"x":249.5,"y":-7.5,"avail":35}),
        "another engineer's goal area is reserved: {other}"
    );
    cmd(r###"J.start(rec, "supply", {item = "iron-plate", count = 10}) rcon.print(1)"###).await?;
    let trip = c.wait_for(&["job_done", "job_failed"], 60000).await?;
    println!("supply: {}", trip["data"]);
    check!(
        "game/base",
        trip["kind"] == "job_done",
        "{}",
        trip["data"].to_string()
    );
    check!(
        "game/base",
        trip["data"]["result"]["taken"] == 17,
        "the supply job, sent for 10, fills up out of half of what lies there: {}",
        trip["data"]
    );
    check_match!(
        "game/base",
        trip["data"]["result"]["receipts"][0]
            .as_str()
            .ok_or("expected text")?,
        r###"^Took 17 iron-plate from the output chest at \(249\.5,-7\.5\); 23 remain$"###,
        "the receipt names the chest and the 23 left: {}",
        trip["data"]
    );
    cmd(r###"J.start(rec, "steps", {steps = {{action = "collect", item = "iron-plate", count = 60}}}) rcon.print(1)"###).await?;
    let many = c.wait_for(&["job_done", "job_failed"], 90000).await?;
    println!("collect from the base: {}", many["data"]);
    check!(
        "game/base",
        many["kind"] == "job_done",
        "{}",
        many["data"].to_string()
    );
    let got = many["data"]["result"]["results"][0].clone();
    check!("game/base", got["collected"] == 24, "{}", got.to_string());
    check_match!(
        "game/base",
        got["note"].as_str().ok_or("expected text")?,
        "Only 24 of the 60",
        "the note says only 24 of the 60 were there: {}",
        got
    );
    check!(
        "game/base",
        got["receipts"].as_array().ok_or("expected an array")?.len() == 3,
        "a receipt from each of three chests: {}",
        got
    );
    let counts = parse(&cmd(COUNTS).await?)?;
    check!(
        "game/base",
        counts
            == json!({"CA":5,"CB":5,"D1":100,"D2":0,"R":100,"CL":100,"CG":100,"CT":0,"CB2":0,"belt":1}),
        "floors kept, decoys untouched: {}",
        counts
    );
    cmd(r###"T.CA.insert{name = "iron-plate", count = 50} B.forget(T.CA) rcon.print(1)"###).await?;
    let rewired = warm(c,r###"local f, why = B.find(rec, "iron-plate", "normal", 10) if why then rcon.print(why) return end local v = s.create_entity{name = "inserter", position = {250.5, -7.5}, direction = 12, force = "player"} if math.floor(v.pickup_position.x) ~= 249 then v.destroy() v = s.create_entity{name = "inserter", position = {250.5, -7.5}, direction = 4, force = "player"} end e.teleport({248.5, -6.5}) local r, w = B.withdraw(rec, f, "iron-plate", "normal", 10) v.destroy() rcon.print(helpers.table_to_json({x = f.x, taken = r and r.taken or 0, why = w and mod("words.init").say(w), left = T.CA.get_item_count("iron-plate")}))"###,50).await?;
    check!(
        "game/base",
        rewired
            == json!({"x":249.5,"taken":0,"why":"55 iron-plate left there: the rest stays for what draws on it","left":55}),
        "{}",
        rewired.to_string()
    );
    let switched = warm(c,r###"local f, why = B.find(rec, "iron-plate", "normal", 10) if why then rcon.print(why) return end settings.global["ai-engineer-use-force-production"] = {value = false} local r, w = B.withdraw(rec, f, "iron-plate", "normal", 10) settings.global["ai-engineer-use-force-production"] = {value = true} rcon.print(helpers.table_to_json({taken = r and r.taken or 0, why = w and mod("words.init").say(w)}))"###,50).await?;
    check!(
        "game/base",
        switched["taken"] == 0,
        "with the force production setting off nothing is taken: {}",
        switched
    );
    check_match!(
        "game/base",
        switched["why"].as_str().ok_or("expected text")?,
        "turned off",
        "and it says the setting is turned off: {}",
        switched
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
        off_plan["action"] != "collect",
        "off: make_steps never collects from the base: {off_plan}"
    );
    let off_get = parse(&cmd(r###"local ok, a = pcall(A.H.get_items, rec, A.survey(rec), {{"inserter", 1}}, "test", {no_harvest = true}) rcon.print(helpers.table_to_json({kind = ok and (a and a.kind or "none") or tostring(a)}))"###).await?)?;
    check!(
        "game/base",
        off_get["kind"] == "none",
        "{}",
        "off: get_items never takes from the base"
    );
    cmd(&format!(
        r###"settings.global["ai-engineer-use-force-production"] = {{value = {}}} rcon.print(1)"###,
        true
    ))
    .await?;
    let get_items = warm(c,r###"e.teleport({240.5, 0.5}) local ok, a, w = pcall(A.H.get_items, rec, A.survey(rec), {{"inserter", 1}}, "test", {no_harvest = true}) if not ok then rcon.print(helpers.table_to_json({error = tostring(a)})) return end w = w and mod('words.init').say(w) if not a and w and w:find("looking through") then rcon.print("scanning") return end rcon.print(helpers.table_to_json({kind = a and a.kind or "none", item = a and a.args and a.args.steps and a.args.steps[1].item, why = w}))"###,50).await?;
    check!(
        "game/base",
        json!([get_items["kind"], get_items["item"]]) == json!(["steps", "iron-gear-wheel"]),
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

    println!("base_surplus: {}", surplus);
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
    cmd(&[home, r###"e.remove_item{name = "iron-plate", count = 100000} e.insert{name = "iron-plate", count = 7} T.CB.insert{name = "iron-plate", count = 3} B.forget(T.CB) rcon.print(1)"###].concat()).await?;
    c.tool(
        "insert",
        json!({"x":249.5,"y":-7.5,"item":"iron-plate","count":10}),
    )
    .await?;
    let into_c_a = c.wait_for(&["job_done", "job_failed"], 240000).await?;
    println!("insert into a source: {}", into_c_a["data"]);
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
        "the insert takes 3 plates from the other chest, 5 remain: {}",
        into_c_a["data"]["result"]["from_base"]
    );
    let counts = parse(&cmd(COUNTS).await?)?;
    check!(
        "game/base",
        counts["CA"] == 65,
        "the destination chest only gained (65): {}",
        counts
    );
    cmd(&[home, r###"T.CA.remove_item{name = "iron-plate", count = 52} e.remove_item{name = "iron-plate", count = 100000} B.forget(T.CA) rcon.print(1)"###].concat()).await?;
    let partial = warm(c,&[STEPS, r###"local st, w = J.make_steps(rec, "iron-plate", 12) rcon.print(helpers.table_to_json(st or {why = w}))"###].concat(),50).await?;
    println!("partial plan: {}", partial);
    check!(
        "game/base",
        partial[0] == json!({"action":"collect","item":"iron-plate","count":8}),
        "the base's 8 plates are collected first: {}",
        partial
    );
    let ps = array(&partial)?;
    check!(
        "game/base",
        ps.iter()
            .any(|s| s["action"] == "insert" && s["item"] == "iron-ore" && s["count"] == 4),
        "only the 4 missing plates are smelted: {}",
        partial
    );
    check!(
        "game/base",
        ps.iter()
            .find(|s| s["action"] != "collect")
            .is_some_and(|s| s["action"] == "place"),
        "after collecting, it places a furnace of its own: {}",
        partial
    );

    check!(
        "game/base",
        !ps.iter()
            .any(|s| [(250, -10), (236, 4), (244, -1), (226, 0), (255, 17)]
                .iter()
                .any(|&(x, y)| s["x"] == x && s["y"] == y)),
        "never a furnace it doesn't own: {}",
        partial
    );

    let burner = warm(c,&[STEPS, r###"local st, w = J.make_steps(rec, "burner-inserter", e.get_item_count("burner-inserter") + 1) rcon.print(helpers.table_to_json(st or {why = w}))"###].concat(),50).await?;
    println!("burner inserter plan: {}", burner);
    check!(
        "game/base",
        array(&burner)?
            .iter()
            .any(|s| s["action"] == "collect" && s["item"] == "iron-gear-wheel" && s["count"] == 1),
        "the gear is taken from the base: {}",
        burner
    );
    check!(
        "game/base",
        array(&burner)?
            .iter()
            .any(|s| s["action"] == "craft" && s["recipe"] == "burner-inserter"),
        "the burner inserter is crafted: {}",
        burner
    );

    let ghost_list = r###"local l = {} for i = 1, 5 do l[i] = {item = "stone-furnace", quality = "normal", per = 1} end "###;
    cmd(r###"e.remove_item{name = "stone", count = 100000} e.remove_item{name = "stone-furnace", count = 100000} T.CA.insert{name = "stone-furnace", count = 10} B.forget(T.CA) rcon.print(1)"###).await?;
    let stocked = warm(c,&[STEPS, ghost_list, "local ok, err = pcall(J.ghost_preflight, rec, l, {x = 240, y = 0}, 10, nil) rec.starter = nil ", "rcon.print(helpers.table_to_json({ok = ok, err = not ok and tostring(err.message or err) or nil}))"].concat(),50).await?;
    check!(
        "game/base",
        stocked == json!({"ok":true}),
        "no drills while the base has the furnaces: {}",
        stocked
    );
    cmd(r###"T.CA.remove_item{name = "stone-furnace", count = 10} B.forget(T.CA) rcon.print(1)"###)
        .await?;
    let unstocked = warm(c,&[STEPS, ghost_list, "local ok, err = pcall(J.ghost_preflight, rec, l, {x = 240, y = 0}, 10, nil) rec.starter = nil ", "rcon.print(helpers.table_to_json({ok = ok, pending = not ok and err.pending or nil}))"].concat(),50).await?;
    check!(
        "game/base",
        unstocked == json!({"ok":false,"pending":true}),
        "with none in the base, drills first: {}",
        unstocked
    );
    let starter_out = warm(c,&[STEPS, r###"for x = 209, 213 do for y = 29, 33 do s.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 500} end end local d = s.create_entity{name = "burner-mining-drill", position = {211, 31}, direction = 8, force = "player"} local c = s.create_entity{name = "wooden-chest", position = d.drop_position, force = "player"} rec.built[d.unit_number] = d rec.built[c.unit_number] = c T.drill = d rec.own_view = nil local a = J.make_steps(rec, "stone", 60, nil, true) local b1, w1, o1 = J.make_steps(rec, "stone", 60) d.destroy() local b2, w2, o2 = J.make_steps(rec, "stone", 60, nil, true) rcon.print(helpers.table_to_json({own = a and a[1], ores = o1 and #o1 or 0, after = b2 and "plan" or w2, again = o2 and #o2 or 0}))"###].concat(),50).await?;
    println!("starter output: {}", starter_out);
    check!(
        "game/base",
        starter_out["own"] == json!({"action":"collect","item":"stone","count":60,"wait":true}),
        "it collects (waiting) from its own drill's chest: {}",
        starter_out
    );
    check!(
        "game/base",
        starter_out["ores"] == 1,
        "not ready yet: drills first: {}",
        starter_out
    );
    check_match!(
        "game/base",
        starter_out["after"].as_str().ok_or("expected text")?,
        "no more drills are built for it",
        "after its own drill is gone, drills are built for it: {}",
        starter_out
    );
    check!(
        "game/base",
        starter_out["again"] == 0,
        "the same drills aren't asked for again: {}",
        starter_out
    );
    // (A little of it in the base: the order starts with that, and the rest is handed to the drills by the running job.)
    cmd(r###"e.remove_item{name = "stone", count = 100000} T.CA.insert{name = "stone", count = 8} B.forget(T.CA) rcon.print(1)"###).await?;
    c.tool(
        "insert",
        json!({"x":230.5,"y":-10.5,"item":"stone","count":60}),
    )
    .await?;
    let handoff = c.wait_for(&["job_done", "job_failed"], 240000).await?;
    cmd("rec.starter = nil J.cancel(rec) rcon.print(1)").await?;
    println!("handoff: {}", handoff["data"]);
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
        "the insert is answered as not started yet: {}",
        handoff["data"]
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
    cmd(&[home, r###"J.cancel(rec) e.insert{name = "stone", count = 60} local st = rec.starter rec.starter = nil A.start_order(rec, st) rcon.print(1)"###].concat()).await?;
    let task_end = c.wait_for(&["task_done", "task_failed"], 240000).await?;
    println!("task after the drills: {}", task_end["data"]);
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

    handling::handling(c, home).await?;
    Ok(())
}
