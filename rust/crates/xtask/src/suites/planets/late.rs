//! The kit, keep-busy's milestones and trigger executor, delivery of imports, the compat packs, and the brief's stability.
use super::advice::{contents, kit_of};
use super::{parse, re, tool};
use crate::case::{falsy, number};
use crate::planets::World;
use crate::suites::util::{list, num, tpl};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;

pub(super) async fn check_kit(name: &str, w: &World<'_>) -> R<String> {
    let inv = contents(&w.game).await?;
    if inv != kit_of(name) {
        eprintln!("{name}: inventory after spawn: {inv}");
    }
    check_eq!("planets/kit", inv, kit_of(name), "{name}'s kit");
    let shown = inv
        .as_object()
        .into_iter()
        .flatten()
        .map(|(i, n)| format!("{n} {i}"))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "kit: {}",
        if shown.is_empty() {
            "nothing".to_string()
        } else {
            shown
        }
    ))
}

// A new body for the same engineer (death, travel) gets no second kit.
pub(super) async fn check_no_second_kit(w: &World<'_>) -> R<String> {
    w.lua(r##"__ai-engineer-nayfall__ local E = mod('engineer') local rec = storage.engineers[0] local s, p = rec.entity.surface, rec.entity.position rec.entity.destroy() E.spawn_at(0, s, game.forces.player, p, {r = 1, g = 1, b = 1}, rec.name) rcon.print(1)"##).await?;
    let inv = contents(&w.game).await?;
    check_eq!(
        "planets/kit",
        inv,
        json!({}),
        "no second kit after a respawn (got {inv})"
    );
    Ok("no second kit after a respawn".into())
}

// The compat packs loaded (mod/scripts/compat/loader.lua): Obsidiax's only with Obsidiax, Lignumis's only with Lignumis, none
// elsewhere.
pub(super) async fn check_compat(name: &str, w: &World<'_>) -> R<String> {
    let loaded = w.lua(r##"__ai-engineer-nayfall__ local C = mod('compat.loader') rcon.print(table.concat(C.loaded(), ","))"##).await?;
    check_eq!(
        "planets/compat",
        loaded.as_str(),
        if ["obsidiax", "lignumis"].contains(&name) {
            name
        } else {
            ""
        },
        "{name}: compat packs loaded"
    );
    Ok(format!(
        "compat packs: {}",
        if loaded.is_empty() { "none" } else { &loaded }
    ))
}

// The plant hint (reach.plant_hint, tools' plant_note) on this surface: Gleba's yumako names its own seed and a tower that takes it (the
// seed comes from processing, not the fruit); on Nauvis wood, iron ore and coal (all drillable or plain trees) never get a "can't mine
// living things" farming hint that would send the engineer away from drills.
pub(super) async fn check_plant_hints(w: &World<'_>, name: &str) -> R<String> {
    let case = "planets/plant-hints";
    let hint = async |item: &str| -> R<Value> {
        parse(
            &w.lua(&tpl(
                r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local R, S = mod('reach'), mod('sources') local ctx = R.context(e.force, e.surface, e.position) local h = R.plant_hint(ctx, "@I@") rcon.print(helpers.table_to_json({text = h and S.plant_text("@I@", h) or false, seed = h and h.seed or false, tower = h and h.tower or false}))"##,
                &[("I", &item)],
            ))
            .await?,
        )
    };
    if name == "gleba" {
        let y = hint("yumako").await?;
        check!(
            case,
            !falsy(&y["text"])
                && y["seed"] == "yumako-seed"
                && y["tower"]
                    .as_str()
                    .unwrap_or("")
                    .contains("agricultural-tower"),
            "yumako: its seed and a tower ({y})"
        );
        let t = y["text"].as_str().unwrap_or("");
        check!(
            case,
            re(r"plant yumako-seed with a \S*agricultural-tower")?.is_match(t)
                && !t.to_lowercase().contains("never drills"),
            "yumako's text ({t})"
        );
        return Ok(format!(
            "plant hint: yumako -> {} with {}",
            y["seed"].as_str().unwrap_or(""),
            y["tower"].as_str().unwrap_or("")
        ));
    }
    for item in ["wood", "iron-ore", "coal", "stone"] {
        let h = hint(item).await?;
        let t = h["text"].as_str();
        check!(
            case,
            t.is_none()
                || !t.unwrap_or("").to_lowercase().contains("drill")
                || (t.unwrap_or("").contains("can't mine living things") && item == "wood"),
            "{item}'s hint ({h})"
        );
    }
    check_eq!(
        case,
        hint("iron-ore").await?["text"],
        json!(false),
        "a drillable deposit gets no plant hint"
    );
    Ok("plant hint: nothing for drillable ore on Nauvis".into())
}

// Gleba (Nauvis has no tower without Space Age): a vanilla agricultural tower by home (placed by script): the planners' spot checks
// keep production buildings and storage chests out of its planting area (stash's chest spot, the hand furnace's spot, util.can_build).
pub(super) async fn check_tower_planners(w: &World<'_>) -> R<String> {
    let r = parse(
        &w.lua(r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface local A, ST, SI, U = mod('autopilot'), mod('stash'), mod('site'), mod('util') local st = A.H.state(rec) local home = st.home or e.position local p = s.find_non_colliding_position("agricultural-tower", {home.x + 4, home.y}, 20, 1, true) local t = s.create_entity{name = "agricultural-tower", position = p, force = e.force} local box = SI.tower_box(t.prototype, t.position) local function inside(q, h) return q and q.x + h > box.left_top.x and q.x - h < box.right_bottom.x and q.y + h > box.left_top.y and q.y - h < box.right_bottom.y end local chest = ST.spot(rec, st, A.H, {}) local furnace = A.hand_spot(rec, "stone-furnace") rcon.print(helpers.table_to_json({box = box, chest = chest or false, furnace = furnace or false, chest_in = inside(chest, 0.5), furnace_in = inside(furnace, 1), can = U.can_build(s, e.force, "stone-furnace", {x = t.position.x + 3, y = t.position.y + 3}, 0)})) t.destroy()"##)
            .await?,
    )?;
    check!(
        "planets/tower-planners",
        !falsy(&r["chest"])
            && !falsy(&r["furnace"])
            && falsy(&r["chest_in"])
            && falsy(&r["furnace_in"])
            && r["can"] == json!(false),
        "planners keep out of the tower's planting area ({r})"
    );
    Ok(format!(
        "tower planners: stash chest at ({},{}), hand furnace at ({},{}), both outside {}",
        r["chest"]["x"], r["chest"]["y"], r["furnace"]["x"], r["furnace"]["y"], r["box"]
    ))
}

// Run last (it removes plants and researches): the brief keeps the same bytes with every plant near home gone (Obsidiax's starter
// rock plants), after research, and with the static cache rebuilt.
pub(super) async fn check_brief_stable(w: &World<'_>, brief: &str) -> R<String> {
    let case = "planets/brief-stable";
    let home = w.game.world(json!({})).await?["world"]["center"].clone();
    let plants = w
        .lua(&format!(
            r##"local n = 0 for _, e in pairs(game.surfaces["{}"].find_entities_filtered{{position = {{{}, {}}}, radius = 256, type = "plant"}}) do e.destroy() n = n + 1 end rcon.print(n)"##,
            w.surface, home["x"], home["y"]
        ))
        .await?;
    let no_plants = w.game.world(json!({})).await?["brief"].clone();
    let researched = w
        .lua(r##"local f = game.forces.player local names = {} for n, t in pairs(f.technologies) do if t.enabled and not t.researched then names[#names + 1] = n end end table.sort(names) if names[1] then f.technologies[names[1]].researched = true end rcon.print(names[1] or "none")"##)
        .await?;
    let after_research = w.game.world(json!({})).await?["brief"].clone();
    w.lua("__ai-engineer-nayfall__ storage.world_static = {} rcon.print(1)")
        .await?;
    let rebuilt = w.game.world(json!({})).await?["brief"].clone();
    check_eq!(
        case,
        no_plants,
        json!(brief),
        "the same brief with {plants} plants near home removed"
    );
    check_eq!(
        case,
        after_research,
        json!(brief),
        "the same brief after researching {researched}"
    );
    check_eq!(
        case,
        rebuilt,
        json!(brief),
        "the same brief with the static cache rebuilt"
    );
    Ok(format!(
        "brief unchanged with {plants} plants removed, after researching {researched} and with the static cache rebuilt"
    ))
}

// Keep-busy anywhere, steps 1-2: the pure selector (milestones.lua `choose`) against table fixtures,
// then the planet's first intent from the real frontier (before anything is researched), and keep-busy on: off Nauvis the engineer
// idles saying that intent, starting no vanilla step.
const MILESTONE_FIXTURES: &str = r##"
local function t(tech, extra) local x = {tech = tech, type = "craft-item", target = "thing", ok = true} for k, v in pairs(extra or {}) do x[k] = v end return x end
local function l(tech, packs, extra) local x = {tech = tech, packs = packs, units = 10, time = 5} for k, v in pairs(extra or {}) do x[k] = v end return x end
local function none() return false end
local function N(cache, key, rev, tick, read)
  local i, took = MS.next(cache, key, rev, tick, {}, {}, none)
  if cache.job then cache.job.result = read() i, took = MS.next(cache, key, rev, tick, {}, {}, none) end
  return i, took
end
local out = {}
local function check(name, got, want) if got ~= want then out[#out + 1] = name .. ": got " .. tostring(got) .. ", want " .. tostring(want) end end
local snap = {tick = 0, triggers = {t("b-tech"), t("a-tech", {type = "mine-entity", target = "rock"})}, labs = {l("lab-tech", {"red"})}}
local first = C(snap).key
for i = 1, 5 do check("deterministic " .. i, C(snap).key, first) end
check("triggers by name", first, "trigger:a-tech")
check("a pack that can be made here first", C({triggers = {t("a-late-pack", {tier = 2}), t("z-first-pack", {tier = 2, usable = true})}}).key, "trigger:z-first-pack")
check("higher tier trigger first", C({triggers = {t("a-tech"), t("z-tech", {tier = 2})}}).key, "trigger:z-tech")
local wood = {automated = {wood = true}, labs = {l("basic-gun-turret", {"wood"}, {units = 5}), l("burner-automation", {"wood"}, {units = 50, tier = 2, to_goal = 2500})}}
check("tier 2 before a cheaper tier 0", C(wood).key, "research:burner-automation")
wood.automated = {}
check("automate text names the tier-2 tech", C(wood).text, "automate wood -> burner-automation")
check("tier 1 nearest the goal", C({labs = {l("far", {"red"}, {tier = 1, to_goal = 900}), l("near", {"red"}, {tier = 1, to_goal = 300, units = 99}), l("z", {"red"}, {tier = 0, units = 1})}}).text, "automate red -> near")
check("tier before fewest packs", C({automated = {red = true}, labs = {l("a", {"red"}), l("b", {"green", "red"}, {tier = 1})}}).key, "automate:green")
check("keeps current", C({current = "trigger:b-tech", triggers = {t("a-tech"), t("b-tech")}}).key, "trigger:b-tech")
check("current gone", C({current = "trigger:gone", triggers = {t("a-tech")}}).key, "trigger:a-tech")
check("local before import", C({triggers = {t("a-tech", {ok = false, needs = {"coal"}}), t("z-tech")}}).key, "trigger:z-tech")
check("local lab before import", C({triggers = {t("a-tech", {ok = false, needs = {"coal"}})}, labs = {l("z-lab", {"red"})}}).key, "automate:red")
check("import when nothing local", C({triggers = {t("a-tech", {ok = false, needs = {"coal"}})}, labs = {l("b-lab", {"red"}, {needs = {"iron-ore"}})}}).text, "import coal -> a-tech")
local grow = C({tick = 600, triggers = {t("a-tech", {type = "mine-entity", target = "rock-plant", ready_at = 1800})}})
check("grow-wait chosen", grow.key, "trigger:a-tech")
check("grow-wait text", MS.text(grow, 600), "mine rock-plant -> a-tech (grown in 20 s)")
check("grow-wait counts down", MS.text(grow, 1200), "mine rock-plant -> a-tech (grown in 10 s)")
check("grown text", MS.text(grow, 1800), "mine rock-plant -> a-tech")
check("grow-wait kept", C({tick = 700, current = "trigger:b-tech", triggers = {t("a-tech"), t("b-tech", {ready_at = 1800})}}).key, "trigger:b-tech")
check("skips hidden, travel, unsupported", C({triggers = {t("a", {hidden = true}), t("b", {travel = true}), t("c", {type = "send-item-to-orbit"}), t("d", {ok = false})}}).key, "idle")
local shared = {labs = {l("one", {"green", "red"}), l("two", {"red"}, {units = 50})}}
check("fewest missing packs", C(shared).key, "automate:red")
shared.automated = {red = true}
check("shared pack once", C(shared).key, "research:two")
shared.current = "automate:red"
shared.automated = {}
check("keeps the pack", C(shared).key, "automate:red")
check("cheapest", C({labs = {l("b", {"red"}, {units = 5}), l("a", {"red"}, {units = 50})}}).text, "automate red -> b")
check("idle", C({}).kind, "idle")
local step = {from = "unit", item = "chip", machine = "recycler", cost = "6 unit", power = "rod", accumulator = "acc", pole = "pole"}
local rs = {triggers = {t("a", {ok = false, needs = {"x"}}), t("z", {ok = false, recycle = step})}}
check("recycle before import", C(rs).text, "recycle unit for chip -> z")
rs.labs = {l("lab", {"red"})}
check("local lab before recycle", C(rs).key, "automate:red")
check("recycle step", MS.recycle_step(step), "build a recycler (6 unit) powered by rod and acc on pole and recycle unit for chip")
local hand = {labs = {l("big", {"red"}, {recycle = step, units = 25, tier = 2}), l("small", {"red"}, {recycle = step})}}
check("recycling research fed by hand before the one asked for", C(hand).tech, "small")
hand.current = "recycle:big"
check("and the asked-for one isn't held on to", C(hand).tech, "small")
check("asked for once nothing is left to feed by hand", C({labs = {hand.labs[1]}}).tech, "big")
check("recycle blocker", MS.recycle_step({from = "unit", item = "chip", blocker = "no power"}), "unblock a recycler (recycle unit for chip): no power")
local imp = {current = "import:a-tech", triggers = {t("a-tech", {ok = false, needs = {"coal"}})}}
check("import kept while nothing local", C(imp).key, "import:a-tech")
imp.triggers[2] = t("z-tech")
check("import yields to a new local trigger", C(imp).key, "trigger:z-tech")
imp.triggers[2] = nil imp.labs = {l("z-lab", {"red"})}
check("import yields to a new local lab", C(imp).key, "automate:red")
check("import kept among imports", C({current = "import:z", triggers = {t("a", {ok = false, needs = {"x"}}), t("z", {ok = false, needs = {"y"}})}}).key, "import:z")
check("skipped", C({skip = {["trigger:a-tech"] = {why = "no"}}, triggers = {t("a-tech"), t("b-tech")}}).key, "trigger:b-tech")
local sc, sr = {}, 0
local function sread() sr = sr + 1 return {triggers = {t("a"), t("b"), t("c")}} end
N(sc, "k", "1|", 0, sread)
check("skip told first", MS.skip(sc, "trigger:a", "can't"), true)
local after, read_again = N(sc, "k", "1|", 10, sread)
check("skip chooses from the cached list", after.key, "trigger:b") check("skip doesn't read", read_again, false) check("one read", sr, 1)
MS.skip(sc, "trigger:b", "no", true)
check("second skip, cached", N(sc, "k", "1|", 20, sread).key, "trigger:c") check("still one read", sr, 1)
check("skip cleared on new goals", N(sc, "k", "1|g", 30, sread).key, "trigger:c")
check("sticky skip kept while research is the same", N(sc, "k", "1/1|g2", 40, function() return {triggers = {t("b")}} end).kind, "idle")
check("sticky skip cleared once research changed", N(sc, "k", "2|g2", 50, function() return {triggers = {t("b")}} end).key, "trigger:b")
check("same reason not told again", MS.skip(sc, "trigger:a", "can't"), false)
check("new reason told", MS.skip(sc, "trigger:a", "other"), true)
local reads, cache = 0, {}
local function read() reads = reads + 1 return {} end
local i1 = N(cache, "k", "1", 0, read) local i2, again = N(cache, "k", "1", 60, read)
check("idle once", reads, 1) check("idle cached", again, false) check("idle kind", i2.kind, "idle")
N(cache, "k", "2", 120, read) check("rev reads again", reads, 2)
N(cache, "k", "2", 120 + MS.REFRESH_TICKS, read) check("refresh reads again", reads, 3)
local wc, wr = {}, 0
local function wread() wr = wr + 1 return {triggers = {t("a", {ready_at = 300})}} end
N(wc, "k", "1", 0, wread) N(wc, "k", "1", 100, wread) N(wc, "k", "1", 300, wread)
check("grown reads again", wr, 2)
local pc = {}
local function P(rev, done) return MS.next(pc, "k", rev, 0, {}, {}, done or none) end
check("no facts yet: nothing to say", P("1|"), nil)
check("no facts yet: a job asked for", pc.job.key, "k")
pc.job.result = {triggers = {t("a"), t("b")}}
check("facts taken up", P("1|").key, "trigger:a")
check("research: what still holds meanwhile", P("2|", function(tech) return tech == "a" end).key, "trigger:b")
check("research: a job asked for", pc.job.rev, "2")
check("research: nothing holds, not idle", P("2|x", function() return true end), nil)
pc.job.result = {triggers = {}}
check("new facts: idle", P("2|x").kind, "idle")
local fake = {name = "fixture-surface", index = 9999}
local rr = MS.record(99, fake)
local q = {items = {"coal"}, fluids = {"water"}, count = 14, planets = {"nauvis"}, what = "stone-brick"}
check("request new", MS.request(rr, "k", q), "new")
check("request same not told", MS.request(rr, "k", q), false)
check("request text", MS.request_text(rr.requests.k), "bring 14 coal, water (fluid) (found on nauvis) for stone-brick")
local asked = {}
local function held(n) asked[#asked + 1] = n return n == "coal" and 14 or 0 end
check("not delivered", #MS.delivered(rr, function() return 5 end, 0), 0)
check("delivered", MS.delivered(rr, held, 0)[1], "k")
check("held asked for items only", table.concat(asked, ","), "coal")
check("delivered kept, marked", rr.requests.k.delivered, 0)
check("not delivered twice in a research revision", #MS.delivered(rr, held, 0), 0)
check("same request after delivery: still", MS.request(rr, "k", q), "still")
check("still blocked: not got", MS.after(rr, "k", q, held), nil)
check("got once", MS.after(rr, "k", nil, held), "got")
check("got only once", MS.after(rr, "k", nil, held), nil)
MS.request(rr, "r", {items = {"stone"}, count = 3, what = "y"})
check("went on without it: resolved", MS.after(rr, "r", nil, held), "resolved")
check("same request later not told again", MS.request(rr, "k", q), false)
check("fluid only never delivered", (function() MS.request(rr, "f", {fluids = {"water"}, what = "x"}) return #MS.delivered(rr, held, 0) end)(), 0)
MS.request(rr, "k", q) MS.delivered(rr, held, 0)
check("reopened by research", MS.reopen_all(rr), true)
check("delivery mark dropped", rr.requests.k.delivered, nil)
check("another surface's record", MS.record_of(99, {name = "elsewhere"}), nil)
MS.set_state(rr, "needs_owner", "a", 1) MS.set_state(rr, "needs_owner", "b", 2)
check("one transition per state change", #rr.transitions, 1)
check("lines", MS.lines(rr, 0)[1], "state: needs_owner (b)")
MS.forget(99, true) check("retry keeps the record", MS.record_of(99, fake) ~= nil, true) check("retry reopens requests", next(MS.record_of(99, fake).requests), nil)
MS.forget_surface(9999) check("surface deleted", MS.record_of(99, fake), nil)
MS.forget(99) check("forgotten", MS.record_of(99, fake), nil)
rcon.print(#out == 0 and "ok" or table.concat(out, "; "))"##;

fn first_intent(name: &str) -> Option<&'static str> {
    match name {
        "lignumis" => Some(r"^craft lumber -> wood-science-pack$"),
        "obsidiax" => Some(r"^mine [a-z-]*rock[a-z-]* -> obsidiax-welcome( \(grown in \d+ s\))?$"),
        "fulgora" => Some(r"^mine fulgoran-ruin-vault -> recycling$"),
        "gleba" | "gleba-reborn" => Some(r"^\w+ \S+ -> \S+"),
        _ => None,
    }
}

pub(super) async fn check_milestones(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/milestones";
    let modl = r##"__ai-engineer-nayfall__ local MS = mod('milestones') local C = MS.choose "##;
    let fixtures = w
        .lua(&format!("{modl}{}", MILESTONE_FIXTURES.replace('\n', " ")))
        .await?;
    check_eq!(
        case,
        fixtures.as_str(),
        "ok",
        "selector fixtures: {fixtures}"
    );
    let raw = w
        .lua(&format!(
            r##"{modl}local rec = storage.engineers[0] local e = rec.entity local W = mod('world') local f = W.frontier_facts(e.force, e.surface, e.position) local i = MS.choose({{tick = game.tick, triggers = f.triggers, labs = f.labs}}) i.shown = MS.text(i, game.tick) local tr = {{}} for _, x in ipairs(f.triggers) do tr[#tr + 1] = x.tech .. (x.ok and "" or x.needs and " (import)" or " (no)") end rcon.print(helpers.table_to_json({{text = i.shown, kind = i.kind, tech = i.tech or "", triggers = table.concat(tr, ", "), labs = #f.labs}}))"##
        ))
        .await?;
    if !raw.starts_with('{') {
        return Err(format!("frontier: {raw}"));
    }
    let first = parse(&raw)?;
    let (ftext, fkind, ftech) = (
        first["text"].as_str().unwrap_or(""),
        first["kind"].as_str().unwrap_or(""),
        first["tech"].as_str().unwrap_or(""),
    );
    if let Some(want) = first_intent(name) {
        check_match!(
            case,
            ftext,
            want,
            "{name}'s first intent (ready triggers: {}; {} lab techs)",
            first["triggers"].as_str().unwrap_or(""),
            first["labs"]
        );
    }
    // Keep-busy on: off Nauvis the status names the intent and no job starts. (Nauvis: only its route here; test:autopilot runs its
    // build order.)
    if name == "nauvis" {
        let route = w.lua(r##"__ai-engineer-nayfall__ local A = mod('autopilot') rcon.print(A.route(storage.engineers[0]))"##).await?;
        check_eq!(
            case,
            route.as_str(),
            "vanilla",
            "Nauvis keeps the vanilla build order"
        );
        return Ok(format!(
            "milestones: fixtures ok; first intent: {ftext} ({fkind}); route {route}"
        ));
    }
    // (What keep-busy does is undone after: its job cancelled, crafts cancelled, the inventory put back.)
    let inv = "local inv = storage.engineers[0].entity.get_main_inventory() ";
    let held = w
        .lua(&format!(
            "__ai-engineer-nayfall__ {inv} rcon.print(helpers.table_to_json(inv.get_contents()))"
        ))
        .await?;
    w.game.test_keep_busy(true).await?;
    let mut doing = String::new();
    let mut job = String::new();
    for _ in 0..40 {
        let out = parse(
            &w.lua(r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local s = rec.auto or {} rcon.print(helpers.table_to_json({doing = s.status or "", route = s.route or "", job = rec.job and rec.job.describe or ""}))"##)
                .await?,
        )?;
        doing = out["doing"].as_str().unwrap_or("").to_string();
        job = out["job"].as_str().unwrap_or("").to_string();
        // (A new place's facts are made a step a tick first: keep-busy says it's looking over it.)
        if !out["route"].as_str().unwrap_or("").is_empty()
            && (!doing.is_empty() || !job.is_empty())
            && !doing.contains("looking over")
        {
            check_eq!(case, out["route"], json!("general"), "{name}'s route");
            break;
        }
        sleep(Duration::from_millis(500)).await;
    }
    // Observe shows the milestone record off Nauvis (no vanilla preview), and poll says keep-busy's state.
    let seen = tool(w, "observe", json!({"radius": 8})).await?;
    let bo = seen["result"]["engineer"]["build_order"].clone();
    let poll = w.game.poll(0).await?;
    w.game.test_keep_busy(false).await?;
    check!(
        case,
        bo["base_progress"].is_array()
            && bo["base_progress"][0]
                .as_str()
                .is_some_and(|s| s.starts_with("state: "))
            && !bo.to_string().contains("iron drill/furnace"),
        "{name}: observe's base_progress is the milestone record ({bo})"
    );
    check!(
        case,
        ["working", "waiting"]
            .iter()
            .any(|s| poll["keep_busy_state"] == *s)
            && poll["autopilot"] == json!(true),
        "{name}: poll says keep-busy works ({}, {})",
        poll["keep_busy_state"],
        poll["autopilot"]
    );
    w.lua(&format!(
        r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity while e.crafting_queue_size > 0 do e.cancel_crafting{{index = 1, count = e.crafting_queue[1].count}} end rec.queued = nil {inv} inv.clear() for _, it in pairs(helpers.json_to_table('{held}') or {{}}) do inv.insert{{name = it.name, count = it.count, quality = it.quality}} end rec.auto = nil storage.milestones = nil storage.trigger_progress = nil rcon.print(1)"##
    ))
    .await?;
    // Off Nauvis keep-busy carries the intent out: a job toward its technology, or a status saying it and what it waits for.
    let said = format!("{doing} {job}");
    check!(
        case,
        said.contains(ftech) && (!job.is_empty() || doing.starts_with("keep-busy here: ")),
        "{name}: keep-busy works on its first intent {ftext} (status \"{doing}\", job \"{}\")",
        if job.is_empty() { "none" } else { &job }
    );
    check!(
        case,
        !re(r"drill and furnace|coal loop|steam|main bus|execution comes next")?.is_match(&said),
        "{name}: no vanilla step, no placeholder ({said})"
    );
    Ok(format!(
        "milestones: fixtures ok; first intent: {ftext} ({fkind}); keep-busy: {}",
        if job.is_empty() {
            format!("{doing}")
        } else {
            format!("job \"{job}\"")
        }
    ))
}

// Step 3: the trigger executor (unlock.lua) on real triggers, each job run to its end at speed 20. Lignumis: wood-science-pack's
// "craft 10 lumber" with 7 already credited crafts only the 3 left, then is researched once. Fulgora: recycling's vault (many, varying
// drops) mined as one target, researched by the game itself and not credited again by us; oil-processing's offshore pump built at a
// legal shore spot by a real place job, then researched once (the game doesn't count scripted placement); a trigger kind the engineer
// doesn't do says so.
pub(super) async fn check_trigger_exec(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/trigger-exec";
    let pre = r##"__ai-engineer-nayfall__ local U, A, J = mod('unlock'), mod('autopilot'), mod('jobs') local rec = storage.engineers[0] local e = rec.entity local f = e.force "##;
    let count = |tech: &str| {
        format!(
            r##"(function() local n = 0 for _, x in ipairs(rec.unlocked or {{}}) do if x == "{tech}" then n = n + 1 end end return n end)()"##
        )
    };
    let advance = async |tech: &str, setup: &str| -> R<Value> {
        parse(
            &w.lua(&format!(
                r##"{pre}{setup}local a, why, code = U.advance(rec, {{}}, f.technologies["{tech}"], A.H) if a then J.start(rec, a.kind, a.args) end local q = e.crafting_queue_size > 0 and e.crafting_queue[1] or nil rcon.print(helpers.table_to_json({{kind = a and a.kind or "", args = a and a.args or {{}}, why = why or "", code = code or "", craft = q and (q.recipe .. " x" .. q.count) or ""}}))"##
            ))
            .await?,
        )
    };
    let until = async |cond: &str, what: &str| -> R<()> {
        w.lua("game.speed = 20").await?;
        let mut r: R<()> = Ok(());
        let mut done = false;
        for _ in 0..120 {
            if w.lua(&format!("{pre}rcon.print(tostring({cond}))")).await? == "true" {
                done = true;
                break;
            }
            sleep(Duration::from_millis(500)).await;
        }
        if !done {
            let state = w.lua(&format!(r##"{pre}rcon.print((rec.job and rec.job.describe or "no job") .. " / queue " .. e.crafting_queue_size)"##)).await?;
            r = Err(format!("[{case}] {what}: not done ({state})"));
        }
        w.lua("game.speed = 1").await?;
        r
    };
    let mut out: Vec<String> = vec![];
    if name == "nauvis" {
        // A mine trigger on a resource tile (one isn't gone after a mining): the job ends at its first ore.
        let stub = r##"{name = "ore-probe", prototype = {research_trigger = {type = "mine-entity", entities = {"iron-ore"}}}}"##;
        let r = parse(
            &w.lua(&format!(
                r##"{pre}local before = e.get_item_count("iron-ore") storage.ore_probe = before local a, why, code = U.advance(rec, {{}}, {stub}, A.H) if a then J.start(rec, a.kind, a.args) end rcon.print(helpers.table_to_json({{kind = a and a.kind or "", args = a and a.args or {{}}, why = why or "", code = code or ""}}))"##
            ))
            .await?,
        )?;
        check!(
            case,
            r["kind"] == "mine"
                && r["args"]["count"] == json!(1)
                && r["args"].get("targets").is_none(),
            "a resource is mined for one product ({r})"
        );
        until("rec.job == nil", "mining one iron ore").await?;
        let got = number(
            &w.lua(&format!(
                r##"{pre}rcon.print(e.get_item_count("iron-ore") - storage.ore_probe)"##
            ))
            .await?,
        );
        check!(
            case,
            (1.0..=2.0).contains(&got),
            "the job ended after its first ore ({got})"
        );
        out.push(format!("resource trigger: ended after {got} iron-ore"));
    }
    if name == "lignumis" {
        let t = "wood-science-pack";
        let a = advance(
            t,
            &format!(r##"f.technologies["burner-automation"].researched = false f.technologies["{t}"].researched = false rec.unlocked = nil e.insert{{name = "wood", count = 50}} storage.trigger_progress = {{["player/{t}"] = 7}} rec.queued = nil "##),
        )
        .await?;
        let per = number(&w.lua(&format!(r##"{pre}local n = 0 for _, p in ipairs(prototypes.recipe["lumber"].products) do if p.name == "lumber" then n = n + (p.amount or 1) end end rcon.print(n)"##)).await?);
        check_eq!(
            case,
            a["craft"],
            json!(format!("lumber x{}", (3.0 / per).ceil())),
            "only the 3 lumber left are crafted ({a})"
        );
        until(
            &format!(r##"f.technologies["{t}"].researched and e.crafting_queue_size == 0"##),
            &format!("{t} by crafting"),
        )
        .await?;
        let after = parse(&w.lua(&format!(r##"{pre}rcon.print(helpers.table_to_json({{n = {}, left = (storage.trigger_progress or {{}})["player/{t}"] or 0}}))"##, count(t))).await?)?;
        check_eq!(
            case,
            after,
            json!({"n": 1, "left": 0}),
            "{t} credited once, progress cleared ({after})"
        );
        out.push(format!(
            "{t}: 7 of 10 credited, {} crafted, researched once",
            a["craft"].as_str().unwrap_or("")
        ));
        // The next choice: burner-automation (it unlocks the first assembler kind here) or its path, never a cheaper military one.
        let next = parse(
            &w.lua(&format!(
                r##"{pre}local MS, W = mod('milestones'), mod('world') local fx = W.frontier_facts(f, e.surface, e.position) local i = MS.choose({{tick = game.tick, triggers = fx.triggers, labs = fx.labs}}) local tiers = {{}} for _, l in ipairs(fx.labs) do tiers[#tiers + 1] = l.tech .. "=" .. l.tier end rcon.print(helpers.table_to_json({{tech = i.tech or "", text = i.text, tiers = table.concat(tiers, " ")}}))"##
            ))
            .await?,
        )?;
        check_eq!(
            case,
            next["tech"],
            json!("burner-automation"),
            "after {t}, keep-busy goes for burner-automation ({next})"
        );
        out.push(format!("then {}", next["text"].as_str().unwrap_or("")));
    }
    if name == "fulgora" {
        let a = advance(
            "recycling",
            r##"f.technologies["recycling"].researched = false rec.unlocked = nil "##,
        )
        .await?;
        check!(
            case,
            a["kind"] == "mine"
                && a["args"]["targets"] == json!(1)
                && a["args"]["name"] == "fulgoran-ruin-vault",
            "one vault to mine ({a})"
        );
        until("rec.job == nil", "mining the vault").await?;
        let v = parse(&w.lua(&format!(r##"{pre}rcon.print(helpers.table_to_json({{researched = f.technologies["recycling"].researched, ours = {}, scrap = e.get_item_count("scrap")}}))"##, count("recycling"))).await?)?;
        check!(
            case,
            !falsy(&v["researched"]) && v["ours"] == json!(0) && num(&v["scrap"]) > 0.0,
            "the vault mined once, recycling researched by the game, not credited again by us ({v})"
        );
        out.push(format!(
            "recycling: one vault mined ({} scrap among its drops), researched by the game",
            v["scrap"]
        ));
        let t = "oil-processing";
        let mut b = advance(
            t,
            &format!(r##"local t = f.technologies["{t}"] for _, p in pairs(t.prerequisites) do p.research_recursive() end t.researched = false rec.auto = rec.auto or {{fails = {{}}, skip = {{}}, skipped = {{}}}} rec.auto.unlock_site = nil e.insert{{name = "offshore-pump", count = 1}} "##),
        )
        .await?;
        // (The shores are read a slice a call.)
        let mut calls = 1;
        while calls < 400
            && b["why"]
                .as_str()
                .is_some_and(|y| y.contains("looking for a shore"))
        {
            b = advance(t, "").await?;
            calls += 1;
        }
        println!("  the pump's shore found in {calls} calls");
        check_eq!(
            case,
            b["kind"],
            json!("steps"),
            "a place job for the offshore pump ({b})"
        );
        until("rec.job == nil", "building the pump").await?;
        let p = parse(&w.lua(&format!(r##"{pre}local s = rec.auto.unlock_site local pump = s and e.surface.find_entities_filtered{{name = "offshore-pump", position = {{s.x, s.y}}, radius = 0.6}}[1] rcon.print(helpers.table_to_json({{researched = f.technologies["{t}"].researched, ours = {}, pump = pump ~= nil}}))"##, count(t))).await?)?;
        check!(
            case,
            !falsy(&p["researched"]) && p["ours"] == json!(1) && !falsy(&p["pump"]),
            "the pump placed by a job and {t} researched once ({p})"
        );
        out.push(format!(
            "{t}: offshore pump placed at a legal shore spot, researched once"
        ));
        let c = advance("space-platform", "").await?;
        check!(
            case,
            c["kind"] == ""
                && c["code"] == "UNSUPPORTED"
                && c["why"]
                    .as_str()
                    .unwrap_or("")
                    .contains("doesn't do by itself"),
            "an unsupported trigger says so ({c})"
        );
        out.push(format!(
            "space-platform: {}",
            c["code"].as_str().unwrap_or("")
        ));
    }
    Ok(format!("trigger executor: {}", out.join("; ")))
}

// Step 5 in the game (Fulgora): keep-busy's request for an import, with the selector and executor stubbed so the case is
// deterministic: asked once (one chat line, one keep_busy_needs_owner event); jobs in between (as a finished goal's feeding) wake nothing
// more; the items delivered but still not enough to plan with: no "Got" line and nothing repeated over many delivery checks; once it
// goes on, one "Got what I asked for". The request also names a fluid, which the delivery check never looks up as an item.
pub(super) async fn check_delivery(w: &World<'_>) -> R<String> {
    let case = "planets/delivery";
    let pre = r##"__ai-engineer-nayfall__ local A, MS, G, C = mod('autopilot'), mod('milestones'), mod('goals'), mod('cells') local rec = storage.engineers[0] local e = rec.entity "##;
    // (Feeding: a finished goal of keep-busy's being fed, through goal_work's cells.decide as in the game.)
    w.lua(&format!(
        r##"{pre}aie_rr = nil aie_test = aie_test or {{current = MS.current, carry = A.carry_out, runnable = G.runnable, decide = C.decide}} storage.test_mode = "blocked" local fed = {{id = "gT", item = "stone-brick", origin = "AUTONOMOUS", status = "COMPLETE", surface = e.surface.name}} G.runnable = function(r, kb) if storage.test_mode == "feed" then return {{fed}} end return aie_test.runnable(r, kb) end C.decide = function(r, w, goal, h) if goal == fed then storage.test_mode = "blocked" return {{kind = "walk", args = {{x = r.entity.position.x + 1, y = r.entity.position.y}}, describe = "feeding the stone-brick machines (test)"}} end return aie_test.decide(r, w, goal, h) end local intent = {{kind = "automate", key = "automate:test", pack = "stone-brick", tech = "test-tech", text = "automate stone-brick -> test-tech"}} MS.current = function(r) local c = storage.milestones and storage.milestones[0] local rr = MS.research_rev(r.entity.force) if aie_rr ~= rr then aie_rr = rr if c then c.skip = nil end end if c and c.skip and c.skip[intent.key] then return {{kind = "idle", key = "idle", text = "nothing left to do here"}} end return intent end A.carry_out = function(r) local m = storage.test_mode if m == "enough" then return nil, "test: enough here" end return nil, nil, "test: needs coal", "NEEDS_IMPORT", {{items = {{"coal"}}, fluids = {{"water"}}, count = 14, what = "stone-brick (test)"}} end e.remove_item{{name = "coal", count = 1000}} rec.auto = nil storage.milestones = nil rcon.print(1)"##
    ))
    .await?;
    let lines = std::cell::RefCell::new(Vec::<String>::new());
    let after = std::cell::Cell::new(0i64);
    let read = async || -> R<Value> {
        let p = w.game.poll_full(0, false, false, after.get()).await?;
        for l in list(&p["build_log"]) {
            after.set(after.get().max(l["n"].as_i64().unwrap_or(0)));
            lines
                .borrow_mut()
                .push(l["text"].as_str().unwrap_or("").to_string());
        }
        parse(&w.lua(&format!(
            r##"{pre}local r = MS.record_of(0, e.surface) or {{}} local n = 0 for _, x in ipairs(storage.events) do if x.owner == 0 and x.kind:find("^keep_busy") then n = n + 1 end end rcon.print(helpers.table_to_json({{state = r.state or "-", events = n, status = (rec.auto or {{}}).status or "-"}}))"##
        ))
        .await?)
    };
    let count = |pattern: &str| -> usize {
        re(pattern)
            .map(|r| lines.borrow().iter().filter(|l| r.is_match(l)).count())
            .unwrap_or(0)
    };
    let run = async |secs: u64| -> R<Value> {
        w.lua("game.speed = 20").await?;
        sleep(Duration::from_secs(secs)).await;
        w.lua("game.speed = 1").await?;
        read().await
    };
    let events0 = number(&w.lua(&format!(r##"{pre}local n = 0 for _, x in ipairs(storage.events) do if x.owner == 0 and x.kind:find("^keep_busy") then n = n + 1 end end rcon.print(n)"##)).await?);
    let all = || lines.borrow().join(" / ");
    let body = async {
        w.game.test_keep_busy(true).await?;
        let a = run(2).await?;
        check!(
            case,
            a["state"] == "needs_owner" && num(&a["events"]) - events0 == 1.0 && count(r"^I need something") == 1 && !a["status"].as_str().unwrap_or("").starts_with("error"),
            "asked once, woken once ({a}; {})",
            all()
        );
        for _ in 0..3 {
            w.lua(&format!(r##"{pre}storage.test_mode = "feed" rcon.print(1)"##)).await?;
            run(1).await?;
        }
        let b = read().await?;
        check!(case, num(&b["events"]) - events0 == 1.0 && count(r"feeding the stone-brick machines") >= 1, "a finished goal's feeding wakes nothing more ({b}; {})", all());
        w.lua(&format!(r##"{pre}e.insert{{name = "coal", count = 14}} rcon.print(1)"##)).await?;
        let c = run(4).await?; // (about 4,800 ticks: 16 delivery checks)
        check!(
            case,
            count(r"^Got what I asked for") == 0 && count(r"^I need something") == 1 && num(&c["events"]) - events0 == 1.0 && !c["status"].as_str().unwrap_or("").starts_with("error"),
            "delivered but still blocked: nothing said again ({c}; {})",
            all()
        );
        // Research changes (here by script): the request is looked at again, the coal still held counts as a delivery once more, and
        // this time it goes on (planning would now count it).
        w.lua(&format!(
            r##"{pre}storage.test_mode = "enough" local f = e.force local names = {{}} for n, t in pairs(f.technologies) do if t.enabled and not t.researched then names[#names + 1] = n end end table.sort(names) f.technologies[names[1]].researched = true rcon.print(1)"##
        ))
        .await?;
        run(2).await?;
        let d = run(3).await?;
        check!(
            case,
            count(r"^Got what I asked for") == 1 && count(r"^I need something") == 1 && d["state"] != "needs_owner",
            "after research, once it goes on: one \"Got what I asked for\", the request not told again ({d}; {})",
            all()
        );
        Ok::<String, String>(format!(
            "delivery: asked once and woken once; a finished goal's feeding woke nothing; delivered but still blocked: nothing said over 16 checks; after research one \"Got what I asked for\" ({} wake events in all)",
            num(&d["events"]) - events0
        ))
    }
    .await;
    w.game.test_keep_busy(false).await?;
    w.lua(&format!(
        r##"{pre}MS.current = aie_test.current A.carry_out = aie_test.carry G.runnable = aie_test.runnable C.decide = aie_test.decide storage.test_mode = nil rec.auto = nil storage.milestones = nil if rec.job then rec.job = nil end e.remove_item{{name = "coal", count = 1000}} rcon.print(1)"##
    ))
    .await?;
    body
}

// Fulgora past what hand-crafting reaches (every technology it does by hand marked done): green circuits, then iron and copper
// plates, only come out of a recycler's hidden recipes. The selector names that step instead of "nothing left to do here", and
// keep-busy asks for it. Run last: it researches.
pub(super) async fn check_recycle_step(w: &World<'_>) -> R<String> {
    let case = "planets/recycle-step";
    let pre = r##"__ai-engineer-nayfall__ local MS, W = mod('milestones'), mod('world') local rec = storage.engineers[0] local e = rec.entity "##;
    // (Earlier checks researched things.)
    w.lua("game.forces.player.reset() rcon.print(1)").await?;
    let mut seen = Vec::new();
    for (research, want) in [
        (
            r#""recycling","steel-processing","advanced-circuit","low-density-structure","processing-unit","battery","concrete","holmium-processing","steel-axe""#,
            r"^recycle processing-unit for electronic-circuit -> electronics$",
        ),
        (
            r#""electronics""#,
            r"^recycle \S+ for \S+ -> automation-science-pack$",
        ),
        (
            r#""automation-science-pack","plastics""#,
            r"^recycle \S+ for (copper|iron)-plate -> automation$",
        ),
    ] {
        let raw = w
            .lua(&format!(
                r##"{pre}for _, n in ipairs({{{research}}}) do e.force.technologies[n].researched = true end local f = W.frontier_facts(e.force, e.surface, e.position) local i = MS.choose({{tick = game.tick, triggers = f.triggers, labs = f.labs}}) rcon.print(helpers.table_to_json({{text = i.text, step = i.recycle and MS.recycle_step(i.recycle) or ""}}))"##
            ))
            .await?;
        let got = parse(&raw)?;
        let (text, step) = (
            got["text"].as_str().unwrap_or(""),
            got["step"].as_str().unwrap_or(""),
        );
        check_match!(case, text, want, "after {research} ({raw})");
        check!(
            case,
            re(r"^build a recycler \(.*processing-unit.*\) powered by lightning-rod( and accumulator)? on \S+ and recycle ")?
                .is_match(step),
            "the step names the recycler and its power ({step})"
        );
        seen.push(text.to_string());
    }
    // (What it can't do by hand, a lab technology past salvage.HAND_UNITS, is asked of the owner: once what it can is done.)
    w.lua(r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] rec.entity.force.technologies.automation.researched = true for _, t in pairs(rec.entity.force.technologies) do if not t.prototype.research_trigger and t.research_unit_count <= 10 then t.researched = true end end rec.auto = nil storage.milestones = nil rcon.print(1)"##)
        .await?;
    w.game.test_keep_busy(true).await?;
    let mut doing = String::new();
    for _ in 0..40 {
        doing = w
            .lua(r##"__ai-engineer-nayfall__ local s = storage.engineers[0].auto or {} rcon.print(s.status or "")"##)
            .await?;
        if doing.contains("recycler") {
            break;
        }
        sleep(Duration::from_millis(500)).await;
    }
    w.game.test_keep_busy(false).await?;
    check_match!(
        case,
        doing.as_str(),
        r"^keep-busy here: waiting for you to build a recycler ",
        "keep-busy asks for the recycler"
    );
    Ok(format!("recycle steps: {}; {doing}", seen.join("; ")))
}

// A machine asked to take something while it still holds other work (an unpowered recycler with gears, or one starved of power
// mid-craft, whose input is empty and which says it isn't crafting) is no failed step; the engineer's own furnace gives back ore
// it can't work on; a goal of the owner's blocked by failing jobs is taken up again.
pub(super) async fn check_busy_machines(w: &World<'_>) -> R<String> {
    let case = "planets/busy-machines";
    let pre = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface "##;
    let made = w
        .lua(&format!(
            r##"{pre}local function put(name) local p = s.find_non_colliding_position(name, e.position, 8, 0.5, true) local x = s.create_entity{{name = name, position = p, force = e.force}} rec.built = rec.built or {{}} rec.built[x.unit_number] = x return x end
e.force.technologies.recycling.researched = true local r, f = put("recycler"), put("stone-furnace") local pole = s.create_entity{{name = "medium-electric-pole", position = s.find_non_colliding_position("medium-electric-pole", r.position, 4, 0.5, true), force = e.force}} storage.t_r, storage.t_f = r, f e.insert{{name = "processing-unit", count = 4}} e.insert{{name = "iron-ore", count = 10}}
local held = r.insert{{name = "iron-gear-wheel", count = 3}} rcon.print(helpers.table_to_json({{r = r.position, f = f.position, energy = r.energy, held = held}}))"##
        ))
        .await?;
    let made = parse(&made)?;
    check!(
        case,
        made["energy"] == json!(0) && made["held"] == json!(3),
        "the recycler holds the gears without power ({made})"
    );
    // The insert's job to its end: its kind (job_done or job_failed) and what it said.
    let feed = async |item: &str, at: &Value| -> R<(String, Value)> {
        let seen = w.game.poll(0).await?["seq"].as_i64().unwrap_or(0);
        tool(
            w,
            "insert",
            json!({"item": item, "count": 2, "x": at["x"], "y": at["y"]}),
        )
        .await?;
        for _ in 0..120 {
            let poll = w.game.poll(seen).await?;
            if let Some(x) = list(&poll["items"])
                .iter()
                .find(|x| x["kind"] == "job_failed" || x["kind"] == "job_done")
            {
                return Ok((
                    x["kind"].as_str().unwrap_or("").to_string(),
                    x["data"].clone(),
                ));
            }
            sleep(Duration::from_millis(250)).await;
        }
        Err("the insert job didn't end".into())
    };
    let got = feed("processing-unit", &made["r"]).await?;
    check!(
        case,
        got.0 == "job_done" && got.1.to_string().contains("still holds iron-gear-wheel"),
        "an unpowered recycler holding gears: nothing put in, no failure ({got:?})"
    );
    // (A craft started with too little energy to progress: the state a lightning-fed recycler is left in.)
    w.lua(&format!(r##"{pre}storage.t_r.get_inventory(defines.inventory.crafter_input).clear() storage.t_r.insert{{name = "iron-gear-wheel", count = 1}} storage.t_r.energy = 3000 game.tick_paused = false rcon.print(1)"##)).await?;
    sleep(Duration::from_millis(1500)).await;
    let starved = w
        .lua(&format!(r##"{pre}local r = storage.t_r r.crafting_progress = 0 rcon.print(helpers.table_to_json({{empty = r.get_inventory(defines.inventory.crafter_input).is_empty(), crafting = r.is_crafting(), takes = r.can_insert{{name = "processing-unit"}}}}))"##))
        .await?;
    let starved = parse(&starved)?;
    check!(
        case,
        starved == json!({"empty": true, "crafting": false, "takes": false}),
        "starved mid-craft it looks idle and still takes nothing else ({starved})"
    );
    let got = feed("processing-unit", &made["r"]).await?;
    check!(
        case,
        got.0 == "job_done"
            && got
                .1
                .to_string()
                .contains("still finishing iron-gear-wheel-recycling"),
        "a recycler starved mid-craft: nothing put in, no failure ({got:?})"
    );
    // The wait ends: the same craft five minutes old is said as a failure, gears still in the input come back instead.
    let age = format!(
        r##"{pre}rec.machine_waits[storage.t_r.unit_number].at = game.tick - 18000 rcon.print(1)"##
    );
    w.lua(&age).await?;
    let got = feed("processing-unit", &made["r"]).await?;
    check!(
        case,
        got.0 == "job_failed" && got.1.to_string().contains("no progress for 5 minutes"),
        "a craft that made no progress for five minutes is said ({got:?})"
    );
    let had = w.lua(&format!(r##"{pre}storage.t_r.get_inventory(defines.inventory.crafter_input).insert{{name = "iron-gear-wheel", count = 2}} rcon.print(e.get_item_count("iron-gear-wheel"))"##)).await?;
    feed("processing-unit", &made["r"]).await?;
    let has = w
        .lua(&format!(
            r##"{pre}rcon.print(e.get_item_count("iron-gear-wheel"))"##
        ))
        .await?;
    check!(
        case,
        number(&has) - number(&had) == 2.0,
        "past the wait the gears come back ({had} -> {has})"
    );
    // Somebody else's furnace with other ore and no fuel: nothing will happen by itself, so it is said at once.
    w.lua(&format!(r##"{pre}storage.t_f.get_inventory(defines.inventory.crafter_input).clear() storage.t_f.insert{{name = "copper-ore", count = 3}} rec.built[storage.t_f.unit_number] = nil rcon.print(1)"##)).await?;
    let got = feed("iron-ore", &made["f"]).await?;
    check!(
        case,
        got.0 == "job_failed" && got.1.to_string().contains("has no fuel"),
        "a dry furnace is not waited for ({got:?})"
    );
    w.lua(&format!(r##"{pre}storage.t_f.get_inventory(defines.inventory.crafter_input).clear() rec.built[storage.t_f.unit_number] = storage.t_f rcon.print(1)"##)).await?;
    // The engineer's own furnace with no fuel and other ore, then another metal's plates in its output: both come back.
    for (prep, back) in [
        (
            r#"storage.t_f.insert{name = "copper-ore", count = 3}"#,
            "copper-ore",
        ),
        (
            r#"storage.t_f.get_inventory(defines.inventory.crafter_input).clear() storage.t_f.get_output_inventory().insert{name = "copper-plate", count = 3}"#,
            "copper-plate",
        ),
    ] {
        let had = w
            .lua(&format!(
                r##"{pre}{prep} rcon.print(e.get_item_count("{back}"))"##
            ))
            .await?;
        let got = feed("iron-ore", &made["f"]).await?;
        let has = w
            .lua(&format!(r##"{pre}rcon.print(e.get_item_count("{back}"))"##))
            .await?;
        check!(
            case,
            got.0 == "job_done" && number(&has) - number(&had) == 3.0,
            "the furnace's {back} comes back and the iron ore goes in ({had} -> {has}; {got:?})"
        );
    }
    // A goal of the owner's that failing jobs blocked long ago.
    w.lua(&format!(r##"{pre}local G = mod('goals') local r = G.add(rec, "iron-gear-wheel", 0.1, "player") local g = G.get(0, r.id) G.block(rec, g, "EXECUTOR_ERROR", "test") g.finished = game.tick - 36000 storage.goals[0].replan_at = 0 storage.t_goal = g.id rcon.print(1)"##)).await?;
    sleep(Duration::from_millis(2000)).await;
    let goal = w
        .lua(&format!(r##"{pre}local g = mod('goals').get(0, storage.t_goal) rcon.print(g.status .. " " .. tostring(g.retries))"##))
        .await?;
    check!(
        case,
        goal.ends_with(" 1"),
        "the blocked goal is tried again ({goal})"
    );
    Ok("busy machines: waited for without failing, stuck ore and plates taken back, a blocked goal retried".into())
}

// Keep-busy builds and runs the recycler (salvage.lua), on a fresh Fulgora server: the technologies hand-recycling reaches are
// marked done and the parts granted, then the engineer sets up recycler, lightning rod and pole, recycles blue circuits into
// green ones (electronics), makes the lab out of them (automation-science-pack) and feeds it red packs (automation).
pub(super) async fn check_recycler_build(w: &World<'_>) -> R<String> {
    let case = "planets/recycler-build";
    w.lua(r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity for _, n in ipairs({"recycling","steel-processing","advanced-circuit","low-density-structure","processing-unit","battery","concrete","holmium-processing","steel-axe"}) do e.force.technologies[n].researched = true end for n, c in pairs({recycler = 1, ["lightning-rod"] = 1, ["medium-electric-pole"] = 1, ["processing-unit"] = 5, ["low-density-structure"] = 8, ["iron-gear-wheel"] = 80, ["transport-belt"] = 0, ["solid-fuel"] = 10, battery = 5}) do if c > 0 then e.insert{name = n, count = c} end end rcon.print(1)"##)
        .await?;
    // Red science before electronics and automation: the goal takes the research steps itself (the recycle steps) and then builds the
    // sorting cell. Asked for more than the lightning can give (best case, two accumulators) it is accepted at that cap, and says so.
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_second": 0.167}),
    )
    .await?;
    let goal = &r["result"];
    check!(
        case,
        goal["status"] == "ACTIVE"
            && (num(&goal["target_per_second"]) - 0.0425).abs() < 0.0005
            && re(r"^asked 0\.167/s; lightning power on Fulgora caps this at about 0\.0425/s, so I'm building for that")?
                .is_match(goal["rate_capped"].as_str().unwrap_or(""))
            && re(r"^Started, asked 0\.167/s; lightning power on Fulgora caps")?.is_match(goal["note"].as_str().unwrap_or("")),
        "a red science goal above what the lightning gives is accepted at the cap and says so ({r})"
    );
    // (Changing a rate isn't supported: said, not answered with the status.)
    let changed = tool(w, "goal", json!({"id": goal["id"], "per_second": 0.0425})).await?;
    check!(
        case,
        changed
            .to_string()
            .contains("A goal's rate can't be changed. Cancel"),
        "a rate given with only an id says how to change it ({changed})"
    );
    tool(w, "goal", json!({"action": "cancel", "id": goal["id"]})).await?;
    let r = tool(
        w,
        "goal",
        json!({"item": "automation-science-pack", "per_minute": 1}),
    )
    .await?;
    check!(
        case,
        r["result"]["status"] == "ACTIVE"
            && re(r"sorting cell")?.is_match(r["result"]["fed"].as_str().unwrap_or("")),
        "within it, a red science goal is active and runs the research steps first ({r})"
    );
    tool(
        w,
        "goal",
        json!({"action": "cancel", "id": r["result"]["id"]}),
    )
    .await?;
    // Electronic circuits only a recycler gives: a recycle goal (one a minute asks for 5 in its chest), done when the
    // recycler it builds and feeds by hand has put them there, in words that say so and with no rate measured.
    let r = tool(
        w,
        "goal",
        json!({"item": "electronic-circuit", "per_minute": 1}),
    )
    .await?;
    let (goal, id) = (&r["result"], r["result"]["id"].clone());
    check!(
        case,
        goal["status"] == "ACTIVE"
            && goal["target_count"] == json!(5)
            && re(r"hand-fed recycling")?.is_match(goal["fed"].as_str().unwrap_or("")),
        "an electronic-circuit goal is a hand-fed recycle goal ({r})"
    );
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let mut got = goal.clone();
    for _ in 0..300 {
        if got["status"] != "ACTIVE" {
            break;
        }
        sleep(Duration::from_millis(1000)).await;
        w.game.poll(0).await?;
        got = tool(w, "goal", json!({"action": "status", "id": id})).await?["result"].clone();
    }
    let chest = w
        .lua(r##"__ai-engineer-nayfall__ local n = 0 local e = storage.engineers[0].entity for _, c in ipairs(e.surface.find_entities_filtered{type = "container"}) do n = n + c.get_item_count("electronic-circuit") end rcon.print(n)"##)
        .await?;
    let reason = got["reason"].as_str().unwrap_or("");
    check!(
        case,
        got["status"] == "COMPLETE"
            && num(&got["collected"]) >= 5.0
            && chest.trim().parse::<f64>().unwrap_or(0.0) >= 5.0
            && re(r"collected by hand-fed recycling")?.is_match(reason)
            && re(r"not an automated line")?.is_match(reason)
            && !reason.contains("is automated")
            && got["measured_per_second"].is_null()
            && got["verified"].is_null(),
        "the circuits reach the goal's chest and it says hand-fed recycling ({got}; {chest} in chests)"
    );
    // (More parts for keep-busy's own run below: the goal used some.)
    w.lua(r##"__ai-engineer-nayfall__ local e = storage.engineers[0].entity for n, c in pairs({["processing-unit"] = 5, ["iron-gear-wheel"] = 80, ["solid-fuel"] = 10}) do e.insert{name = n, count = c} end rcon.print(1)"##)
        .await?;
    w.game.test_keep_busy(true).await?;
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let read = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local o = {researched = {}, built = {}, doing = rec.auto and rec.auto.status or "", job = rec.job and rec.job.describe or "", tick = game.tick} for _, n in ipairs({"electronics","automation-science-pack","automation"}) do o.researched[n] = e.force.technologies[n].researched end for _, x in pairs(rec.built or {}) do if x.valid then o.built[x.name] = (o.built[x.name] or 0) + 1 if x.name == "recycler" then o.crafts = x.products_finished o.powered = x.is_connected_to_electric_network() end end end rcon.print(helpers.table_to_json(o))"##;
    let (mut last, mut said, mut got) = (String::new(), Vec::new(), Value::Null);
    let mut electronics = Value::Null;
    for _ in 0..600 {
        sleep(Duration::from_millis(500)).await;
        got = parse(&w.lua(read).await?)?;
        let now = format!(
            "{} | {}",
            got["doing"].as_str().unwrap_or(""),
            got["job"].as_str().unwrap_or("")
        );
        if now != last {
            said.push(format!("{}: {now}", got["tick"]));
            last = now;
        }
        if electronics.is_null() && got["researched"]["electronics"] == json!(true) {
            electronics = got.clone();
        }
        if got["researched"]["automation"] == json!(true) {
            break;
        }
    }
    w.game.test_keep_busy(false).await?;
    w.lua("game.speed = 1 rcon.print(1)").await?;
    if got["researched"]["automation"] != json!(true) {
        eprintln!(
            "recycler build: {}\n{}",
            got,
            said[said.len().saturating_sub(60)..].join("\n")
        );
    }
    check!(
        case,
        !electronics.is_null()
            && electronics["built"]["recycler"] == json!(1)
            && electronics["built"]["lightning-rod"] == json!(1)
            && electronics["built"]["medium-electric-pole"] == json!(1)
            && electronics["powered"] == json!(true)
            && num(&electronics["crafts"]) >= 1.0,
        "electronics from a powered recycler of its own ({electronics})"
    );
    check!(
        case,
        got["researched"]["automation-science-pack"] == json!(true)
            && got["researched"]["automation"] == json!(true)
            && got["built"]["lab"] == json!(1)
            && got["built"]["accumulator"] == json!(1)
            && got["built"]["recycler"] == json!(1),
        "then the lab and automation ({got})"
    );
    Ok(format!(
        "recycler build: electronics at tick {}, automation at tick {}, {} recycler crafts; built {}",
        electronics["tick"], got["tick"], got["crafts"], got["built"]
    ))
}

// The sorting cell (salvage.lua): a copper-plate goal builds two recyclers with filtered inserters and chests, the engineer
// brings scrap by hand, and gears and copper plates end up in their own chests while the rest goes to overflow chests and
// nothing is left waiting in the buffers. With `science` the goal is red science: an assembler takes the gears and copper
// plates from the cell and the packs reach a chest of their own. The parts are granted (as in `check_recycler_build`); the
// night's lightning is replaced by a strike on the rod every second of wall time, since its uptime (measured: 1 rod 6%,
// with 1 accumulator 22%, 2 accumulators 34% of the day) is what limits the rate and the test is about the sorting.
pub(super) async fn check_sorting_cell(w: &World<'_>, science: bool, drill: bool) -> R<String> {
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
pub(super) async fn check_sorting_fresh(w: &World<'_>) -> R<String> {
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
    w.lua("game.speed = 30 rcon.print(1)").await?;
    let (mut got, mut state, mut last, mut said) =
        (goal.clone(), Value::Null, String::new(), Vec::new());
    let mut cell_at = Value::Null;
    let mut idle = 0;
    for _ in 0..2400 {
        if got["status"] != "ACTIVE" {
            break;
        }
        sleep(Duration::from_millis(1000)).await;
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
        "sorting fresh: complete at tick {}, cell built at tick {}, {} packs; steps: {}",
        state["tick"],
        cell_at["tick"],
        state["packs"],
        said.iter()
            .step_by(3)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ;; ")
    ))
}
