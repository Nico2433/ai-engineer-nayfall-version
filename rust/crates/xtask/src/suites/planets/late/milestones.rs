//! Milestones and research triggers carried out.
use super::*;
use crate::suites::util::wait_ticks;

// Keep-busy anywhere, steps 1-2: the pure selector (milestones.lua `choose`) against table fixtures,
// then the planet's first intent from the real frontier (before anything is researched), and keep-busy on: off Nauvis the engineer
// idles saying that intent, starting no vanilla step.
pub(super) const MILESTONE_FIXTURES: &str = r##"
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
check("a fluid to import is named as a player reads it", C({labs = {l("b-lab", {"red"}, {needs = {"f:lava", "coal"}})}}).text, "import lava (fluid), coal -> b-lab")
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

pub(super) fn first_intent(name: &str) -> Option<&'static str> {
    match name {
        "lignumis" => Some(r"^craft lumber -> wood-science-pack$"),
        "obsidiax" => Some(r"^mine [a-z-]*rock[a-z-]* -> obsidiax-welcome( \(grown in \d+ s\))?$"),
        "fulgora" => Some(r"^mine fulgoran-ruin-vault -> recycling$"),
        "gleba" | "gleba-reborn" => Some(r"^\w+ \S+ -> \S+"),
        _ => None,
    }
}

pub(in super::super::super) async fn check_milestones(name: &str, w: &World<'_>) -> R<String> {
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
        said.contains(ftech) && (!job.is_empty() || doing.starts_with("Autopilot here: ")),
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
            doing.to_string()
        } else {
            format!("job \"{job}\"")
        }
    ))
}

// What the autopilot gathers for the step it is on is that step's, not the standing kit's: the wood for a trigger's lumber and for the lab.
// With no magazine at all the gun's own five are made first, of that wood; what is above them waits, until an enemy is near.
async fn kept_from_kit(w: &World<'_>, case: &str, pre: &str) -> R<String> {
    // (What each needs of wood and how it is asked for: again until it goes, the mod looks round for some ticks first.)
    let trigger = (
        r##"f.technologies["wood-science-pack"].researched = false storage.trigger_progress = {} rec.queued = nil need = 20 "##,
        r##"U.advance(rec, {}, f.technologies["wood-science-pack"], A.H)"##,
    );
    let lab = (
        r##"f.technologies["wood-science-pack"].researched = true local H = mod('handcraft') for n in pairs(prototypes.get_item_filtered{{filter = "place-result", elem_filters = {{filter = "type", type = "lab"}}}}) do if not storage.kept_lab and H.can(e, n) then storage.kept_lab = n end end for n, k in pairs(H.expand(e, {{storage.kept_lab, 1}}).raw) do if n == "wood" then need = k else e.insert{name = n, count = k} end end "##,
        r##"A.H.get_items(rec, A.survey(rec), {{storage.kept_lab, 1}}, "lab")"##,
    );
    let ammo = "wood-darts-magazine";
    let held = format!(
        r##"rcon.print(e.get_item_count("wood") .. " wood, " .. e.crafting_queue_size .. " crafts, " .. e.get_item_count("{ammo}") .. " magazines")"##
    );
    let mut seen = vec![];
    for (what, (set, ask)) in [("lumber", trigger), ("lab", lab)] {
        // (The goals of the scenes before are paused: an active one had it dig peat for its machines meanwhile, and one dig in ten gives
        // wood too.)
        let need = number(
            &w.lua(&format!(
                r##"{pre}mod('goals').pause_all(rec) mod('crafts').cancel(rec, "all") J.cancel(rec) rec.crafts = nil rec.defense = rec.defense or {{}} rec.defense.kit_on = false for _, n in ipairs({{"wood", "lumber", "{ammo}", "firearm-magazine"}}) do e.remove_item{{name = n, count = 100000}} end local need {set}rcon.print(need or 0)"##
            ))
            .await?,
        );
        check!(case, need >= 12.0, "wood in the {what} ({need})");
        w.server
            .until("the chopping", 60.0, async || {
                let begun = w
                    .lua(&format!(
                        r##"{pre}local a = {ask} if a then J.start(rec, a.kind, a.args) end rcon.print(a and a.kind or "")"##
                    ))
                    .await?;
                Ok((begun == "mine").then_some(()))
            })
            .await?;
        w.lua("game.speed = 20").await?;
        w.server
            .until("the wood it chops", 60.0, async || {
                let idle = w
                    .lua(&format!("{pre}rcon.print(tostring(rec.job == nil))"))
                    .await?;
                Ok((idle == "true").then_some(()))
            })
            .await?;
        // (Just what the step needs of it, whatever the tree gave.)
        let had = w.lua(&format!(r##"{pre}local had = e.get_item_count("wood") e.insert{{name = "wood", count = {need}}} e.remove_item{{name = "wood", count = had}} rec.defense.kit_on = true rec.defense.kit_next, rec.defense.kit_idle, rec.defense.low, rec.defense.short = 0, nil, nil, nil rcon.print(had)"##)).await?;
        check!(case, number(&had) > 0.0, "wood was chopped ({had})");
        wait_ticks(w.server, 1500).await?;
        let first = w.lua(&format!("{pre}{held}")).await?;
        check_eq!(
            case,
            first.trim(),
            format!("{} wood, 0 crafts, 5 magazines", need - 10.0),
            "the gun's five are made of the wood for the {what}, and no more"
        );
        w.lua(&format!(
            r##"{pre}e.insert{{name = "wood", count = 10}} rcon.print(1)"##
        ))
        .await?;
        wait_ticks(w.server, 900).await?;
        let after = w.lua(&format!("{pre}{held}")).await?;
        check_eq!(
            case,
            after.trim(),
            format!("{need} wood, 0 crafts, 5 magazines"),
            "with its five in hand the kit leaves the wood for the {what}"
        );
        // (A worm that doesn't reach it: near enough to be a danger, and it stays where it is.)
        w.lua(&format!(r##"{pre}storage.kept_worm = e.surface.create_entity{{name = "small-worm-turret", position = {{e.position.x + 40, e.position.y}}, force = "enemy"}} rcon.print(1)"##)).await?;
        let more = w
            .server
            .until("magazines with an enemy near", 60.0, async || {
                let n = w
                    .lua(&format!(r##"{pre}rcon.print(e.get_item_count("{ammo}"))"##))
                    .await?;
                Ok((number(&n) > 5.0).then_some(()))
            })
            .await;
        // (In the mod's storage, where it is kept. Left standing by the lumber's round it was near the lab's trees, or not, as they
        // fell: the kit then rightly made all of the wood into magazines.)
        let near = w.lua(&format!(r##"{pre}if storage.kept_worm and storage.kept_worm.valid then storage.kept_worm.destroy() end storage.kept_worm = nil game.speed = 1 rcon.print(e.surface.count_entities_filtered{{position = e.position, radius = 45, force = "enemy"}})"##)).await?;
        check_eq!(
            case,
            near.trim(),
            "0",
            "the worm is gone before the next round"
        );
        more?;
        seen.push(format!("{need} wood for the {what}"));
    }
    Ok(format!(
        "{}: the kit's only for the gun's five, or under attack",
        seen.join(", ")
    ))
}

// Step 3: the trigger executor (unlock.lua) on real triggers, each job run to its end at speed 20. Lignumis: wood-science-pack's
// "craft 10 lumber" with 7 already credited crafts only the 3 left, then is researched once. Fulgora: recycling's vault (many, varying
// drops) mined as one target, researched by the game itself and not credited again by us; oil-processing's offshore pump built at a
// legal shore spot by a real place job, then researched once (the game doesn't count scripted placement); a trigger kind the engineer
// doesn't do says so.
pub(in super::super::super) async fn check_trigger_exec(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/trigger-exec";
    begin(w, case).await?;
    let pre = r##"__ai-engineer-nayfall__ local U, A, J = mod('unlock'), mod('autopilot'), mod('jobs') local rec = storage.engineers[0] local e = rec.entity local f = e.force "##;
    let count = |tech: &str| {
        format!(
            r##"(function() local n = 0 for _, x in ipairs(rec.unlocked or {{}}) do if x == "{tech}" then n = n + 1 end end return n end)()"##
        )
    };
    let advance = async |tech: &str, setup: &str| -> R<Value> {
        parse(
            &w.lua(&format!(
                r##"{pre}{setup}local a, why, code = U.advance(rec, {{}}, f.technologies["{tech}"], A.H) if a then J.start(rec, a.kind, a.args) end local q = e.crafting_queue_size > 0 and e.crafting_queue[1] or nil rcon.print(helpers.table_to_json({{kind = a and a.kind or "", args = a and a.args or {{}}, why = why and mod('words.init').say(why) or "", code = code or "", craft = q and (q.recipe .. " x" .. q.count) or ""}}))"##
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
                r##"{pre}local before = e.get_item_count("iron-ore") storage.ore_probe = before local a, why, code = U.advance(rec, {{}}, {stub}, A.H) if a then J.start(rec, a.kind, a.args) end rcon.print(helpers.table_to_json({{kind = a and a.kind or "", args = a and a.args or {{}}, why = why and mod('words.init').say(why) or "", code = code or ""}}))"##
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
        out.push(kept_from_kit(w, case, pre).await?);
        // (The kit off from here: its magazines, made of wood that is nobody's, would be the first in the queue.)
        let a = advance(
            t,
            &format!(r##"mod('crafts').cancel(rec, "all") rec.defense.kit_on = false f.technologies["burner-automation"].researched = false f.technologies["{t}"].researched = false rec.unlocked = nil e.insert{{name = "wood", count = 50}} storage.trigger_progress = {{["player/{t}"] = 7}} rec.queued = nil "##),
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
