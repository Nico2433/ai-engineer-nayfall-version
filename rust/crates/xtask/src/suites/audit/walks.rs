//! Cases for boxes of the flow map (docs/flows) that no other case walked, each on the audit's flat grass cleared first.
use super::{HEAD, case, wanted};
use crate::R;
use crate::check;
use crate::server::Server;
use crate::suites::util::modl;
use serde_json::Value;
use std::time::Duration;

/// The flat ground empty and the engineer at its middle with nothing: no job, goal, keep-busy or remembered source.
const CLEAR: &str = r#"for _, x in pairs(s.find_entities_filtered{area = {{-60, -60}, {60, 60}}}) do if x ~= e then x.destroy() end end
    mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside() e.teleport({0, 0})
    storage.goals, storage.keep_busy, storage.events, storage.ai_turn, rec.auto, rec.built, rec.defense = {}, {}, {}, nil, nil, {}, nil
    storage.sources_seen, storage.sources_counts = nil, nil "#;

/// A tower with a tree growing in its area and no seed anywhere or to be made: asked twice, said once. (The seed stands for one
/// nothing here can make: uranium ore, with no patch.)
const SEEDS: &str = r#"put("electric-energy-interface", 0, 6) put("medium-electric-pole", 2, 4)
    local tower = put("agricultural-tower", 6, 0)
    s.create_entity{name = "tree-plant", position = {10.5, 0.5}, force = f}
    local F = {tower = "agricultural-tower", entity = "agricultural-tower", chest = "wooden-chest", inserter = "burner-inserter", seed = "uranium-ore", plant = "tree-plant",
      product = "wood", electric = true, unit = tower.unit_number, force = f.name, harvested = 0, area = {left_top = {x = -5, y = -11}, right_bottom = {x = 17, y = 11}},
      site = {tower = tower.position, chest = {x = -20.5, y = 0.5}, inserter = {x = -19.5, y = 0.5}, dir = 3, cells = 8, total = 8}}
    local goal = {id = "g90", kind = "farm", item = "wood", status = "ACTIVE", surface = s.name, force = f.name, origin = "PLAYER", farm = F, trace = {},
      made = 0, units = {}, samples = {}, tasks = {{id = "g90/build", kind = "BUILD", target = "wood", status = "COMPLETE"}, {id = "g90/verify", kind = "VERIFY", target = "wood"}}}
    storage.goals = {[0] = {next = 91, list = {goal}}}
    local cells, H = mod('cells'), mod('autopilot_helpers').H
    for _ = 1, 2 do cells.decide(rec, mod('autopilot_survey').survey(rec), goal, H) end
    local said = 0 for _, ev in ipairs(storage.events) do if serpent.line(ev):find("seeds running out", 1, true) then said = said + 1 end end
    assert(mod('words.init').say(F.out_of_seeds or ''):find("no more uranium-ore", 1, true), serpent.line({goal.status, goal.reason, F.out_of_seeds}))
    assert(said == 1, "said " .. said .. " times")
    assert(goal.status == "ACTIVE", "the farm doesn't go on: " .. goal.status)
    storage.goals = {}"#;

/// A case that is one call: the ground cleared, then `code`.
async fn at_once(server: &Server, name: &str, code: &str) -> R<()> {
    case(server, name, &[CLEAR, code].concat()).await
}

/// A case that runs a job: the ground cleared and `start`, then the job's end, then `after` with `ended` (its kind and data).
async fn job(server: &Server, name: &str, start: &str, after: &str) -> R<()> {
    if !wanted(name) {
        return Ok(());
    }
    let out = modl(server, &format!("{HEAD}{CLEAR}{start} rcon.print('ok')")).await?;
    check!("audit", out.trim() == "ok", "{name}: {out}");
    let ended: Value = server
        .until_every(name, 60.0, Duration::from_millis(250), async || {
            let out = modl(
                server,
                "for _, ev in ipairs(storage.events) do if ev.kind == 'job_done' or ev.kind == 'job_failed' then \
                 rcon.print(helpers.table_to_json({kind = ev.kind, data = ev.data})) return end end",
            )
            .await?;
            Ok(serde_json::from_str(out.trim()).ok())
        })
        .await?;
    let said = ended.to_string();
    case(
        server,
        name,
        &format!("local ended = helpers.json_to_table([==[{said}]==]) {after}"),
    )
    .await
}

pub(super) async fn walks(server: &Server) -> R<()> {
    // Smelting by hand goes into a furnace of its own that stands free: not a busy one, not the owner's, not one a goal keeps.
    at_once(
        server,
        "furnace_free",
        r#"local function own(x, y) local m = put("stone-furnace", x, y) rec.built[m.unit_number] = m return m end
        put("stone-furnace", 3, 0) -- the owner's
        own(0, 4).insert{name = "copper-ore", count = 5} -- busy
        own(0, -5) -- in a goal's area
        storage.goals = {[0] = {next = 2, list = {{id = "g1", item = "iron-gear-wheel", status = "ACTIVE", surface = s.name, tasks = {},
          block = {area = {left_top = {x = -2, y = -7}, right_bottom = {x = 2, y = -3}}, cells = {}, machines = {}, recipes = {}}}}}}
        if storage.base_supply then storage.base_supply.res = nil end
        own(10, 0)
        e.insert{name = "stone-furnace", count = 2} e.insert{name = "coal", count = 20} e.insert{name = "iron-ore", count = 10}
        local steps, why = mod('jobs').make_steps(rec, "iron-plate", 10)
        assert(steps, why)
        local used = {}
        for _, st in ipairs(steps) do
          assert(st.action ~= "place", "it places a furnace: " .. serpent.line(steps))
          if st.x then used[st.x .. "," .. st.y] = true end
        end
        assert(serpent.line(used) == serpent.line({["10,0"] = true}), "not the free furnace of its own at 10,0: " .. serpent.line(used))
        storage.goals = {}"#,
    )
    .await?;

    // What nothing gives by hand is refused, saying so, and no job starts.
    at_once(
        server,
        "mine_nothing",
        r#"local ok, err = pcall(mod('tools').run, 0, "mine", {name = "iron-plate", count = 5})
        assert(not ok and tostring(err.message):find("Nothing called 'iron-plate' can be mined by hand", 1, true), "mine iron-plate: " .. serpent.line(err))
        assert(not rec.job, "a job started: " .. tostring(rec.job and rec.job.describe))"#,
    )
    .await?;

    // Hand-mining with no room in the pack ends, saying so.
    job(
        server,
        "mine_full",
        r#"for x = 3, 4 do for y = 3, 4 do s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 500} end end
        e.insert{name = "wooden-chest", count = 100000}
        assert(not e.can_insert{name = "iron-ore"}, "the pack isn't full")
        mod('tools').run(0, "mine", {name = "iron-ore", count = 5})"#,
        r#"assert(ended.kind == "job_failed" and tostring(ended.data.reason):find("Inventory full after mining 0", 1, true), serpent.line(ended))
        e.clear_items_inside()"#,
    )
    .await?;

    // A source that won't be mined is left, and the next one mined.
    job(
        server,
        "mine_stuck",
        r#"local near = put("tree-01", 4.5, 0.5) near.minable_flag = false storage.t_near = near
        put("tree-01", 12.5, 0.5)
        mod('tools').run(0, "mine", {name = "wood", count = 1})"#,
        r#"assert(ended.kind == "job_done" and e.get_item_count("wood") >= 1, serpent.line(ended))
        assert(storage.t_near.valid, "the tree that can't be mined is gone")
        storage.t_near = nil"#,
    )
    .await?;

    // A mining field asked for wrongly is refused, saying what to give, and no goal is made.
    at_once(
        server,
        "patch_args",
        r#"for _, try in ipairs({
          {{resource = "iron-ore", drills = 2, per_second = 1}, "Give one of per_second, per_minute, drills or whole"},
          {{resource = "iron-ore", x = 3}, "Give both x and y, or neither"},
          {{resource = "iron-ore", y = 3}, "Give both x and y, or neither"},
          {{resource = "iron-plate"}, "No ore patch resource called iron-plate"}}) do
          local ok, err = pcall(mod('tools').run, 0, "mine_patch", try[1])
          assert(not ok and tostring(type(err) == "table" and err.message or err):find(try[2], 1, true), serpent.line(try[1]) .. ": " .. serpent.line({ok, err}))
          assert(#G.list(0) == 0, "a goal was made: " .. serpent.line(try[1]))
        end"#,
    )
    .await?;

    // A fortify with no turret held and none researched is refused, saying what to research.
    at_once(
        server,
        "fortify_bare",
        r#"local off = {}
        for name, r in pairs(f.recipes) do
          local item = r.enabled and prototypes.item[name]
          if item and item.place_result and item.place_result.type == "ammo-turret" then r.enabled = false off[#off + 1] = r end
        end
        local tech = f.technologies["gun-turret"]
        local had = tech.researched
        tech.researched = false
        local ok, err = pcall(mod('tools').run, 0, "fortify", {x = 10, y = 10})
        tech.researched = had
        for _, r in ipairs(off) do r.enabled = true end
        local said = not ok and tostring(type(err) == "table" and err.message or err) or serpent.line(err)
        assert(not ok and said:find("There is no turret I can build here", 1, true) and said:find("research gun-turret", 1, true), said)
        assert(not rec.job, "a job started")"#,
    )
    .await?;

    // Keep-busy leaves the engineer alone for a moment after the AI acted, and waits longer after each failure, a minute at most.
    at_once(
        server,
        "ai_quiet",
        r#"local A = mod('autopilot')
        G.add(rec, "iron-gear-wheel", 30, "PLAYER")
        local function looks(acted)
          rec.auto, rec.job, rec.crafting, storage.tick_budget = nil, nil, nil, nil
          storage.ai_turn = {[0] = acted}
          A.tick()
          return rec.job ~= nil or (rec.auto ~= nil and rec.auto.status ~= nil)
        end
        assert(not looks(game.tick), "it takes over while the AI is at work")
        assert(looks(game.tick - A.AI_QUIET_TICKS), "it stays quiet for good")
        mod('jobs').stop(rec)
        rec.auto, storage.goals, storage.ai_turn = nil, {}, {}
        local waits = {}
        for i = 1, 7 do
          A.finished(rec, {auto = {what = "x"}, describe = "x"}, false, "no way")
          waits[i] = rec.auto.pause_until - game.tick
        end
        assert(serpent.line(waits) == serpent.line({120, 240, 480, 960, 1920, 3600, 3600}), "waits after failures: " .. serpent.line(waits))
        A.finished(rec, {auto = {what = "x", goal = "y", label = "y"}, describe = "y"}, true, {})
        assert(rec.auto.streak == 0, "a job that went through doesn't end the run of failures")"#,
    )
    .await?;

    // Nothing left to do is told the AI once, not at every look; so is what the owner is asked for.
    at_once(
        server,
        "left_once",
        r#"local R, MS = mod('autopilot_routes'), mod('milestones')
        rec.auto, storage.milestones = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}, nil
        local r = MS.record(0, s)
        local function told(kind) local n = 0 for _, ev in ipairs(storage.events) do if ev.kind == kind then n = n + 1 end end return n end
        R.settle(rec, r, "nothing_left", "nothing left here")
        R.settle(rec, r, "nothing_left", "nothing left here")
        assert(told("keep_busy_done") == 1, "told " .. told("keep_busy_done") .. " times")
        R.settle(rec, r, "needs_owner", "bring uranium")
        R.settle(rec, r, "needs_owner", "bring uranium")
        assert(told("keep_busy_needs_owner") == 1, "asked " .. told("keep_busy_needs_owner") .. " times")
        R.settle(rec, r, "nothing_left", "nothing left here")
        assert(told("keep_busy_done") == 1, "the same nothing left told again: " .. told("keep_busy_done"))
        storage.milestones = nil"#,
    )
    .await?;

    // A reason's sentence, made from its code and facts (words/): each template's is the one the mod said before.
    at_once(
        server,
        "words_said",
        r#"local words, util = mod('words.init'), mod('core.util')
        local growing = {code = "growing", plant = "tree-plant", secs = 30}
        local said = "tree-plant near home still growing, ready in 30 s; call remind_me(seconds=35) and mine it then"
        assert(words.say(growing) == said, words.say(growing))
        local ok, err = pcall(util.fail, growing)
        assert(not ok and err.message == said and util.walk_no(err) == growing, serpent.line(err))
        assert(words.say({code = "gun", words = "a gun"}) == "a gun", "a code with its words beside it")
        assert(words.say("no room for it") == "no room for it", "an old save's sentence")
        for _, row in ipairs({
          {{code = "no_lab", packs = {"a", "b"}, labs = {{name = "lab", locked = true}, {name = "biolab"}}}, "no lab the engineer can make takes a, b (lab's recipe is locked; biolab doesn't work here)"},
          {{code = "no_lab", packs = {}, labs = {}}, "no lab the engineer can make takes its packs"},
          {{code = "kept_quality", quality = "rare"}, "is of rare quality"},
          {{code = "kept_better", name = "inserter"}, "is better than a inserter"},
          {{code = "kept_other_kind", name = "pipe"}, "is another kind of thing than a pipe"},
          {{code = "not_a_building", name = "x"}, "'x' is not a building that can be placed"},
          {{code = "cant_place_here", at = {x = 1, y = 2}, because = "water"}, "can't be placed at (1,2): water"},
          {{code = "nothing_placed", at = {x = 1, y = 2}}, "the game placed nothing at (1,2)"},
          {{code = "stands_there", name = "pipe", at = {x = 1, y = 2}, because = {code = "not_ours"}}, "the pipe at (1,2) stands there and isn't ours"},
          {{code = "in_the_way_of", name = "pipe"}, "is in the way of a pipe"},
          {{code = "players_own", player = "Ann"}, "is Ann's"},
          {{code = "few_ore_tiles", n = 2, of = 4, resource = "coal"}, "only 2 of 4 tiles have coal"},
          {{code = "not_at_drill", name = "d", at = {x = 1, y = 2}, feeds = "f"}, "not at any drill's output: the d at {x = 1, y = 2} already feeds the f"},
          {{code = "not_at_drill", name = "d", at = {x = 1, y = 2}, drop = {x = 1, y = 3}, far = true}, "not at any drill's output: the d at {x = 1, y = 2} drops at {x = 1, y = 3}, too far from here to snap to it (place the chest there)"},
          {{code = "not_at_drill", name = "d", at = {x = 1, y = 2}, drop = {x = 1, y = 3}}, "not at any drill's output: the d at {x = 1, y = 2} drops at {x = 1, y = 3}, where it can't be placed"},
          {{code = "engineer_gone"}, "isn't in the game any more"},
          {{code = "engineer_dead"}, "is dead and waits to respawn"},
          {{code = "engineer_elsewhere", surface = "vulcanus"}, "is on vulcanus (I can travel there if you want me to; I don't go by myself)"},
          {{code = "rockets_loaded", rockets = {{at = {x = 1, y = 2}, items = {{item = "a", count = 1}, {item = "b", count = 5}, {item = "c", count = 2}, {item = "d", count = 1}}, used = 4, slots = 10}}}, "every ready rocket left here is loaded: the one at {x = 1, y = 2} carries 5 b, 2 c, 1 a and 1 more kinds (4 of 10 slots). I fly with that cargo aboard if my owner says so: ask them which (a ping on it), or if they already said to, travel again with force true"},
          {{code = "no_rocket_ready"}, "no rocket of yours here is ready (each of us needs their own)"},
          {{code = "production_off"}, "using the force's production was turned off in the map settings"},
          {{code = "source_gone"}, "the source is gone"},
          {{code = "source_changed_hands"}, "the source changed hands"},
          {{code = "drill_gone"}, "the drill that filled the belt is gone"},
          {{code = "not_output_now", name = "c", at = {x = 1, y = 2}}, "the c at {x = 1, y = 2} isn't production output any more"},
          {{code = "may_not_take", name = "c", at = {x = 1, y = 2}, because = "it is theirs"}, "I may not take from the c at {x = 1, y = 2}: it is theirs"},
          {{code = "no_room_for", item = "coal"}, "no room in the inventory for coal"},
          {{code = "drawn_down", n = 55, item = "iron-plate"}, "55 iron-plate left there: the rest stays for what draws on it"},
          {{code = "only_left", n = 3, item = "coal"}, "only 3 coal left there"},
          {{code = "nothing_burns", machine = "stone-furnace", because = "needs wood"}, "nothing here burns in a stone-furnace: it needs wood"},
          {{code = "nothing_burns", machine = "stone-furnace"}, "nothing here burns in a stone-furnace"},
          {{code = "no_hand_source", missing = {"a", "b"}}, "it needs a, b, which can't be mined, smelted or hand-crafted here"},
          {{code = "would_hit", name = "stone-wall", mine = true}, "it would reach my stone-wall"},
          {{code = "would_hit", name = "stone-wall", force = "ally"}, "it would reach stone-wall of force ally"},
          {{code = "would_hit_me"}, "it would reach me"},
          {{code = "no_safe_side", gun = "big-worm-turret"}, "a big-worm-turret reaches the turret and it has no safe side"},
          {{code = "harm_unread", unit = "x", because = {code = "unread_body"}}, "the harm of x can't be read: it hurts with its body and its territory, which no attack of its prototype tells"},
          {{code = "harm_unread", unit = "x", because = {code = "unread_feet"}}, "the harm of x can't be read: its feet hurt, and how often they come down isn't in its prototype"},
          {{code = "harm_unread", unit = "x", because = {code = "unread_ammo"}}, "the harm of x can't be read: what it deals is its ammunition's"},
          {{code = "enemies_at_turret", n = 3, unit = "small-biter"}, "3 enemies are at it (small-biter), more than I, or the turrets once loaded, come through"},
          {{code = "sally_elsewhere"}, "it isn't where I am"},
          {{code = "sally_hurt"}, "I'm hurt"},
          {{code = "sally_stopped"}, "I was stopped, and until a new message or Autopilot turned on I only do what I'm asked"},
          {{code = "errands_off"}, "my own errands are switched off (defense kit)"},
          {{code = "sally_aboard"}, "I'm aboard a vehicle"},
          {{code = "sally_busy"}, "I'm busy"},
          {{code = "sally_busy", other = true, doing = "mining coal"}, "it's another player's and I'm busy: mining coal"},
          {{code = "sally_far", tiles = 120, most = 100}, "it's 120 tiles off and I go 100 at most"},
          {{code = "sally_following"}, "I'm following someone who isn't near it"},
          {{code = "no_ground", radius = 32, near = {x = 1, y = 2}}, "There is no ground to stand on within 32 tiles of (1,2)"},
          {{code = "not_created", near = {x = 1, y = 2}}, "Could not create the engineer near (1,2)"},
          {{code = "no_room_by_hub", platform = "Alpha"}, "there is no room beside the hub of Alpha"},
          {{code = "no_hatch", platform = "Alpha"}, "the hub of Alpha has no free cargo hatch right now"},
          {{code = "no_resource", item = "wood"}, "no resource gives wood"},
          {{code = "mine_needs_fluid", name = "uranium-ore", fluid = "sulfuric-acid"}, "uranium-ore needs sulfuric-acid to mine, which an outpost doesn't bring yet"},
          {{code = "mine_no_products", name = "rock"}, "rock gives no products to put in an outpost's chest"},
          {{code = "mine_not_one_item", name = "rock", many = true}, "rock gives more than one product, not all items, not the one item an ore-only chest takes"},
          {{code = "mine_not_one_item", name = "well", many = false}, "well gives a fluid, not the one item an ore-only chest takes"},
          {{code = "mine_mixed", name = "rock", products = {"stone", "coal"}}, "rock gives more than one product (stone, coal): an outpost's belt, outlet, rate sizing and output check handle one item only, so mixed output isn't supported yet; by hand instead: place (item a drill that mines it, on the patch, output = \"chest\"), one drill and chest, not an outpost: you keep it fueled or powered, no rate promised (the chest collects the mix)"},
          {{code = "no_patch_near_home", name = "coal", tiles = 800}, "no coal patch within 800 tiles of home"},
          {{code = "no_drill_power", resource = "coal", electric = false}, "no powered electric network within 200 tiles of the coal patch (and no electric drill can mine it), and no burner drill for coal can be made here yet"},
          {{code = "no_drill_power", resource = "coal", electric = true, unfuelled = "burner-mining-drill", because = {code = "poles_apart"}}, "the electric drills can't be powered (no room for the poles to join across the field), and nothing here fuels a burner-mining-drill"},
          {{code = "field_unpowered", resource = "coal", because = {code = "poles_miss"}}, "the coal field's electric drills can't be powered: a pole can't reach every drill and inserter"},
          {{code = "no_pole_line", tried = 3}, "no pole line from the powered network reaches the field (3 starting poles tried)"},
          {{code = "part_removed"}, "the owner removed it"},
          {{code = "other_part_there", name = "pipe"}, "another pipe that isn't the line's stands there"},
          {{code = "spot_taken", name = "pipe", at = {x = 1.5, y = 2}}, "a pipe that isn't this part stands at its spot at {x = 1.5, y = 2}"},
          {{code = "pair_gone"}, "its pair is gone from the plan"},
          {{code = "mate_removed"}, "the owner removed its mate"},
          {{code = "lane_taken", name = "pipe", at = {x = 1, y = 2}}, "a pipe of someone else stands in its lane at {x = 1, y = 2}"},
          {{code = "mate_spot_taken", name = "pipe-to-ground"}, "its mate's spot holds a pipe-to-ground that isn't the line's"},
          {{code = "surface_joins_other", name = "pipe", at = {x = 1, y = 2}}, "a pipe of another network stands at its surface connection at {x = 1, y = 2}"},
          {{code = "beside_other_network", name = "pipe", at = {x = 1, y = 2}}, "a pipe of another network stands beside it at {x = 1, y = 2}"},
          {{code = "connection_joins_other", name = "pipe", at = {x = 1, y = 2}}, "a pipe of another network stands at its connection at {x = 1, y = 2}"},
          {{code = "farm_unpowered", tower = "agricultural-tower", best = {x = 1, y = 2}, pole_tiles = 12}, "no power line reaches a site for the agricultural-tower from the electric network (the best at {x = 1, y = 2}, 12 tiles from a powered pole)"},
          {{code = "farm_unpowered", tower = "agricultural-tower", best = {x = 1, y = 2}}, "no power line reaches a site for the agricultural-tower from the electric network (the best at {x = 1, y = 2}, no powered pole within 200 tiles)"},
          {{code = "farm_no_spot", tower = "agricultural-tower", plant = "yumako-tree", tiles = {"a", "b"}, cold = true, blocked = true}, "no spot for the agricultural-tower near home: none where it can be built with cells to plant (yumako-tree needs a, b), and the spots found would leave it frozen (it needs heat), or no room beside it for an inserter and a chest"},
          {{code = "farm_tower_gone", tower = "agricultural-tower", at = {x = 1, y = 2}}, "the agricultural-tower at {x = 1, y = 2} is gone"},
          {{code = "farm_no_side", tower = "agricultural-tower", at = {x = 1, y = 2}}, "no room beside the agricultural-tower at {x = 1, y = 2} for an inserter and a chest"},
          {{code = "tap_no_belt", at = {x = 1, y = 2}}, "no plain belt to work on at {x = 1, y = 2}: nothing"},
          {{code = "tap_no_belt", at = {x = 1, y = 2}, stands = true}, "no plain belt to work on at {x = 1, y = 2}: a tunnel below"},
          {{code = "tap_in_way", name = "small-electric-pole", at = {x = 1, y = 2}}, "small-electric-pole is in the way at {x = 1, y = 2}"},
          {{code = "tap_short_underground", belt = "transport-belt"}, "transport-belt has no underground that reaches three tiles"},
          {{code = "tap_no_splitter", belt = "transport-belt"}, "transport-belt has no splitter and underground to branch with"},
          {{code = "tap_bent_line", at = {x = 1, y = 2}}, "the line doesn't run straight into {x = 1, y = 2}"},
          {{code = "bus_no_group", group = 3}, "the bus has no group 3"},
          {{code = "bus_group_short", group = 1, has = 2, count = 3}, "group 1 has 2 belts, not 3"},
          {{code = "bus_no_line", y = 4}, "the bus has no line 4 tiles across"},
          {{code = "bus_one_belt", gap = 2, run = 8}, "one belt alone isn't a bus: a bus is two belts or more side by side, going the same way, at most 2 free tiles apart, each 8 tiles or longer"},
          {{code = "bus_no_lines", left = {{x = 1, y = 2, because = {code = "belt_mixed"}}, {x = 3, y = 4, because = {code = "belt_feeds_machines"}}}, gap = 2, run = 8}, "I don't count these as bus lines: the belt by (1,2) has more than one item on a lane; the belt by (3,4) has machines' inserters along it (a machines' feed). a bus is two belts or more side by side, going the same way, at most 2 free tiles apart, each 8 tiles or longer"},
          {{code = "bus_no_lines", left = {}, gap = 2, run = 8}, "I find no bus here: a bus is two belts or more side by side, going the same way, at most 2 free tiles apart, each 8 tiles or longer"},
          {{code = "bus_ghosts"}, "only ghost belts there: a bus is read from built belts. Build them, or ping where it is built"},
          {{code = "no_belt_near", tiles = 6}, "no belt within 6 tiles"},
          {{code = "cant_pipe", recipe = "acid", because = {code = "stages_circle"}}, "can't build the pumps and pipes acid needs yet: the stages feed each other in a circle; building that isn't supported yet"},
          {{code = "own_output", recipe = "r", output = "water"}, "the r takes its own output water and nothing else makes it (a loop of one recipe)"},
          {{code = "stages_over", count = 5, max = 4}, "5 recipe stages (at most 4 are linked)"},
          {{code = "only_assembler"}, "only an assembling machine is"},
          {{code = "only_assembler", machine = "furnace", recipe = "r"}, "only an assembling machine is (the furnace for r)"},
          {{code = "not_a_chain", count = 2, graph = {stages = {{index = 1, recipe = "a"}, {index = 2, recipe = "b"}}, edges = {{from = 1, to = 2, kind = "fluid", name = "water"}}, terminals = {{name = "steam", kind = "fluid"}}}, because = {code = "stages_no_chain"}}, "its fluids come from other recipes or it's one of several (2 recipes: stage 1 a, stage 2 b; links: stage 1 -fluid water-> stage 2; ends in steam (fluid, a tank); the stages aren't one chain)"},
          {{code = "graph_row_over", rate = 600, item = "sulfur", machine = "chemical-plant", recipe = "sulfur", slots = 9, ask = 300}, "can't build a graph for 10/s of sulfur: the chemical-plant stage of sulfur needs 9 machines, over what one row can be; ask for at most 5/s"},
          {{code = "graph_pump_short", rate = 600, item = "sulfur", pump = "offshore-pump", fluid = "water", recipe = "sulfur", pumps = 1200, takes = 1300.5, ask = 300}, "can't build a graph for 10/s of sulfur: the offshore-pump for the water of sulfur pumps 1200 a second and it takes 1300.5; ask for at most 5/s"},
          {{code = "row_over", slots = 9, rate = 600, item = "sulfur", ask = 300, pump = "offshore-pump", pumps = 1200, fluid = "water", enough = 300, row = 8, unloads = 2.4, each = 2}, "can't build a row for 10/s of sulfur: its offshore-pump pumps 1200 water a second, enough for 5/s, and a row is at most 8 machines (9 are needed, one inserter unloading 2.4 items a second of the 2 each craft makes); ask for at most 5/s"},
          {{code = "row_from_wells", slots = 2, machine = "chemical-plant", resource = "crude-oil", rate = 600, item = "lubricant"}, "can't build a row of 2 chemical-plants fed from crude-oil wells for 10/s of lubricant: a pumpjack feeds one machine, and a row on a header of several pumpjacks isn't built yet; ask for the rate one chemical-plant makes"},
          {{code = "furnace_one_ingredient", machine = "electric-furnace", count = 2, recipe = "r"}, "can't feed a electric-furnace the 2 ingredients of r"},
          {{code = "machine_not_built", machine = "crafting", item = "x"}, "can't build craftings for x yet"},
          {{code = "recipe_no_step", recipe = "r", item = "x"}, "the recipe r is no step of making x from this bus"},
          {{code = "bus_lacks", item = "x", lacks = {{name = "coal"}, {name = "iron-ore", of = "iron-plate"}}}, "x takes coal and iron-ore (for iron-plate), which no line of the bus carries"},
          {{code = "block_parts_over", count = 4, bus = 0, made = {"a", "b", "c"}}, "it takes 4 parts made here, more than a block lays: put a, b or c on the bus"},
          {{code = "column_no_reach", belt = "input", left = true}, "no inserter here reaches the input belt from the left column"},
          {{code = "column_no_reach", belt = "parts"}, "no inserter here reaches the parts belt from the right column"},
          {{code = "parts_from_bus", items = {"a", "b"}, made = {"c"}}, "making its parts takes a and b from the bus, more than a block brings them: put c on the bus"},
          {{code = "block_most", most = 1.5}, "one block makes 1.50/s at most: more machines than it takes"},
          {{code = "lines_most", most = 0, limit = "iron-plate"}, "the lines leave 0.00/s at most: iron-plate"},
          {{code = "lane_most", item = "iron-plate", lane = 7.5, most = 0.7}, "one lane of iron-plate brings 7.50/s: the block gives 0.70/s at most"},
          {{code = "held_to", kind = "lane", rate = 7.5}, "a belt lane inside it holds it to 7.50/s"},
          {{code = "bigger_block", because = {code = "held_to", kind = "machine", item = "gear", rate = 1}}, "a bigger one: the gear machine holds it to 1.00/s"},
          {{code = "held_to", kind = "line", item = "gear", rate = 1}, "what the gear line has left holds it to 1.00/s"},
          {{code = "held_to", kind = "chests", rate = 1}, "the inserters into the chests holds it to 1.00/s"},
          {{code = "no_poles_way", from = {x = 1.5, y = -2}}, "no way for poles from (1.5,-2) to the block: water, cliffs or buildings in between take no pole"},
          {{code = "no_poles_way", from = {x = 1.5, y = -2}, held = true}, "no way for poles from (1.5,-2) to the block that keeps off the ground another plan or goal holds"},
          {{code = "no_farm_yet", because = "no seed", no_farm = "no ground"}, "no seed (no farm can be added yet: no ground)"},
          {{code = "and_cycle", because = {code = "block_most", most = 2}, cycle = "it takes itself (cycle)"}, "one block makes 2.00/s at most: more machines than it takes; it takes itself (cycle)"},
          {{code = "line_checking", item = "concrete"}, "checking the concrete fluid line"},
          {{code = "line_checking", item = "concrete", before_put_back = true}, "checking the concrete fluid line before putting a part back"},
          {{code = "output_checking", item = "iron-plate"}, "checking the iron-plate output"},
          {{code = "outpost_checking", item = "coal"}, "checking the coal outpost's output"},
          {{code = "parts_clash", a = "lab", b = "chest"}, "the lab and the chest don't fit side by side in this plan"},
          {{code = "recycler_no_parts"}, "there's no pole, recycler or power source to set up"},
          {{code = "recycler_planning"}, "planning the recycler's site"},
          {{code = "recycler_no_room"}, "no room near home for the recycler, its pole and its power"},
          {{code = "recycler_part_leaf", item = "holmium-plate"}, "a part of the recycler's site needs holmium-plate, which only a recycler gives here"},
          {{code = "recycler_tries", tries = 6}, "the recycler's site couldn't be placed after 6 tries"},
          {{code = "recycler_crafting"}, "hand-crafting for the recycler"},
          {{code = "hand_recycling", item = "scrap"}, "hand-recycling scrap"},
          {{code = "getting_item", item = "iron-plate"}, "getting iron-plate"},
          {{code = "holds_craft", machine = "recycler", stuck = "its output is full"}, "waiting: the recycler holds a craft and its output is full"},
          {{code = "recycling_for", from = "scrap", item = "gear"}, "recycling scrap for gear"},
          {{code = "waiting_power_machine", power = "lightning-rod", machine = "recycler"}, "waiting for the lightning-rod to power the recycler"},
          {{code = "only_recycler", item = "gear"}, "waiting: gear itself only comes out of a recycler"},
          {{code = "tech_step", goal = "g1", tech = "electronics", because = "waiting"}, "(g1, needs electronics) waiting"},
          {{code = "lab_crafting"}, "hand-crafting for the lab"},
          {{code = "being_researched", tech = "automation"}, "waiting: automation is being researched"},
          {{code = "researching", tech = "automation"}, "researching automation"},
          {{code = "waiting_power_lab", power = "lightning-rod"}, "waiting for the lightning-rod to power the lab"},
          {{code = "sorter_no_parts"}, "there's no pole or power source for the sorting cell"},
          {{code = "sorter_planning"}, "planning the sorting cell"},
          {{code = "sorter_no_room"}, "no room near home for the sorting cell"},
          {{code = "sorter_tries", tries = 6}, "the sorting cell couldn't be placed after 6 tries"},
          {{code = "drill_wait", item = "gear"}, "the scrap drill needs gear, which only a recycler gives here (or nothing does): scrap stays hand-carried until the engineer holds the drill"},
          {{code = "sorter_cant_get", item = "lab"}, "waiting: can't get lab for the sorting cell"},
          {{code = "sorter_overflow_full"}, "the sorting cell's overflow chest is full and I can't carry more"},
          {{code = "sorting_by_drill", scrap = 3, gears = 4, plates = 5, item = "iron-plate"}, "sorting: 3 scrap in the chest (a drill mines it, no hand-carrying), 4 gears and 5 iron-plate so far"},
          {{code = "sorting_waiting", scrap = 3, gears = 4, plates = 5, item = "iron-plate", made = true}, "sorting: 3 scrap waiting, 4 gears and 5 iron-plate made so far"},
          {{code = "scrap_chest_out"}, "waiting: the sorting cell's scrap chest was taken out; to have it back, resume the goal"},
          {{code = "no_scrap_near"}, "waiting: no scrap within reach to feed the sorting cell"},
          {{code = "trigger_no_hand_mine", tech = "t"}, "it can't be mined by hand (t)"},
          {{code = "unlock_growing", plant = "tree", secs = 5, tech = "t"}, "tree near home still growing, ready in 5 s (to unlock t)"},
          {{code = "unlock_none_near", names = {"a", "b"}, reach = 256, tech = "t"}, "no a or b within 256 tiles of home (to unlock t)"},
          {{code = "unlock_farm_grows", farm = "g2", plant = "seedling", item = "plate", tech = "t"}, "the farm g2 is growing seedling for the plate that t asks for"},
          {{code = "unlock_no_farm", item = "plate", tech = "t", plant = "seedling", no_farm = "no ground"}, "no recipe the engineer can hand-craft makes plate yet (t): seedling has no source left and no farm can be added: no ground"},
          {{code = "unlock_smelted_short", item = "plate", tech = "t", ore = "ore", count = 3}, "plate for t is smelted from ore, which can't be had here now: bring 3 ore (plates don't count)"},
          {{code = "unlock_no_recipe", item = "plate", tech = "t"}, "no recipe the engineer can hand-craft makes plate yet (t)"},
          {{code = "unlock_crafting", item = "gear", tech = "t"}, "crafting gear to unlock t"},
          {{code = "unlock_crafting", count = 2, item = "gear", tech = "t"}, "crafting 2 gear to unlock t"},
          {{code = "unlock_needs_fluid", recipe = "unit", fluid = "water", tech = "t"}, "unit needs water, which isn't hand-crafted (t)"},
          {{code = "unlock_cant_have", recipe = "unit", wanted = {{count = 2, item = "gear"}, {count = 1, item = "coal"}}, tech = "t"}, "unit needs 2 gear, 1 coal, which can't be had here now (t): bring them, or what they're made of"},
          {{code = "unlock_unplaceable", entity = "nil", tech = "t"}, "nil can't be placed (t)"},
          {{code = "unlock_shore", entity = "offshore-pump", tech = "t"}, "looking for a shore to build offshore-pump on (t)"},
          {{code = "unlock_no_site", entity = "lab", tech = "t"}, "nowhere legal near home to build lab (t)"},
          {{code = "unlock_stands", entity = "lab", tech = "t"}, "lab already stands at the spot for t; looking for another"},
          {{code = "lab_researched", tech = "t"}, "t is researched in a lab"},
          {{code = "trigger_not_mine", tech = "t", trigger = "launch a rocket"}, "t unlocks when you launch a rocket, which the engineer doesn't do by itself"},
          {{code = "unlock_waits", label = "research"}, "research: waiting for research"},
          {{code = "unlock_waits", label = "lab", tech = "automation"}, "lab: waiting for automation"},
          {{code = "unlock_doing", label = "lab", doing = "steam-power (craft)", because = "no coal"}, "lab: waiting for steam-power (craft); no coal"},
          {{code = "farm_chest_no_carry", item = "wood"}, "the wood farm's chest is filling and I have no room to carry any of it away"},
          {{code = "farm_chest_no_room", item = "wood", holds = "seed"}, "the wood farm's chest is filling with seed: no storage chest has room and there's no spot for another"},
          {{code = "chest_spot_search"}, "looking for a clear spot for a storage chest"},
          {{code = "waiting_tower", tower = "tower"}, "waiting for the tower"},
          {{code = "tower_no_power", tower = "tower"}, "the tower has no power"},
          {{code = "tower_gone", tower = "tower", at = {x = 1.5, y = -2}}, "the tower at {x = 1.5, y = -2} is gone"},
          {{code = "out_of_seeds", seed = "spore", how = "none can be had here yet", left = 2}, "no more spore: none can be had here yet (the tower still has 2 to plant)"},
          {{code = "farm_site_planning", item = "wood"}, "planning the wood farm's site"},
          {{code = "line_planning", item = "iron-plate", belt = true}, "planning the iron-plate belt line"},
          {{code = "fluid_line_planning", item = "concrete"}, "planning the concrete fluid line"},
          {{code = "outpost_planning", resource = "coal"}, "planning the coal outpost"},
          {{code = "outpost_fuel", fuel = "coal", item = "iron-ore"}, "gathering coal for the iron-ore outpost's fuel chests"},
          {{code = "line_lane_short", need = 16, best = 7.5}, "16.00 items/s don't fit one lane of the fastest belt here (7.50/s): a belt of its own for the ore and the fuel isn't built yet; ask for less"},
          {{code = "line_no_belt", research = "logistics"}, "a belt line needs a transport belt, and none can be made here yet; research logistics, then ask again"},
          {{code = "line_too_long", rate = 600, product = "iron-plate", drills = 40, drill = "drill", holds = 16, most = 240}, "10/s of iron-plate takes 40 drills and a belt line's one row holds 16: ask for at most 4/s (split fields aren't built yet)"},
          {{code = "line_fuel_unmined", burns = 30, fuel = "wood"}, "a belt line burns 0.5 wood/s, and wood isn't mined from a patch here, so neither the engineer by hand nor fuel drills can keep it in"},
          {{code = "line_no_fuel_patch", fuel = "coal", because = {code = "line_fuel_over", rate = 60, product = "iron-plate", burns = 30, fuel = "coal", budget = 18, most = 36}},
            "1/s of iron-plate burns 0.5 coal/s in its drills, furnaces and inserters, more than the 0.3/s the engineer can keep in by hand: ask for at most 0.6/s (and there's no coal patch near home for fuel drills)"},
          {{code = "line_no_patch", resource = "iron-ore", plant_item = "iron-ore", seed = "seed"}, "a line that runs by itself needs a iron-ore patch near home, and there's none; iron-ore comes from a plant here: a goal for seed farms it, and a farm ends at its harvest chest (not connected to furnaces)"},
          {{code = "line_no_burner_drill", resource = "coal"}, "a line that runs by itself needs a burner drill for coal, and none can be made here yet"},
          {{code = "line_drill_unfit", resource = "coal"}, "no available burner drill can mine the coal patch here (a drill that fits one needs its own kind of deposit)"},
          {{code = "line_no_resource", resource = "coal", reach = 200}, "there's no coal within 200 tiles"},
          {{code = "line_no_room", units = 2, drill = "drill", resource = "coal", tried = 600, total = 2000}, "there's no room for 2 drills in a row on the coal near home (only the 600 coal tiles nearest there were tried, of 2000; goal resume with x, y on a free part of the patch)"},
          {{code = "line_no_fuel_site", because = "too much", resource = "coal", window = 20, far = 3, drills = 2}, "too much, and there's no coal patch within 20 tiles of a belt line's head for its 2 fuel drills (3 rows too far from any)"},
          {{code = "line_no_fuel_site", because = "too much", resource = "coal", window = 20, far = 0, feedless = 4, drills = 2}, "too much, and a coal patch is within 20 tiles of the head of 4 rows with room, but no feeder for its 2 fuel drills could be built there (room, other resources, or areas kept clear)"},
          {{code = "line_frozen", drills = 4, drill = "drill", resource = "coal"}, "the only room for 4 drills in a row facing a belt on the coal near home freezes (no heat there)"},
          {{code = "belt_line_no_room", drills = 4, drill = "drill", furnaces = 8, furnace = "furnace", resource = "coal", tries = 5, tried = 800, total = 10},
            "there's no room for 4 drills in a row facing a belt with 8 furnaces beside it on the coal near home (5 layouts tried)"},
          {{code = "line_recipe_changed"}, "planning the line's parts changed its recipe, so it's built as cells fed by hand"},
          {{code = "pipe_taken_out", fluid = "water"}, "the pipe joining your water line was taken out; it isn't laid again for this goal"},
          {{code = "column_needs_both", fluid = "water"}, "a column that needs both power poles and water pipes isn't built yet"},
          {{code = "no_fluid_line", fluid = "water", because = {code = "net_unknown", what = "pump"}}, "no water line of yours near home to join: what the pump on it takes can't be told"},
          {{code = "no_fluid_line", fluid = "steam", because = {code = "net_spares", spare = 60, wanted = 120}}, "no steam line of yours near home to join: it spares 1 of the 2 a second wanted"},
          {{code = "column_beside_search", item = "iron-plate", fluid = "water"}, "looking for a clear spot for the iron-plate machines beside your water line"},
          {{code = "column_no_area_beside", item = "iron-plate", runs = 6, fluid = "water"}, "there's no clear area for the iron-plate machines within 6 pipes of your water line"},
          {{code = "column_no_pipe", fluid = "water", item = "iron-plate"}, "no pipe can be made here yet for the water of the iron-plate machines"},
          {{code = "column_output_unfaced", machine = "boiler", fluid = "steam"}, "the boiler's steam output can't face the column"},
          {{code = "column_supply_search", item = "iron-plate", fluid = "water"}, "looking for a clear spot for the iron-plate machines and their water supply"},
          {{code = "column_no_area_supply", item = "iron-plate", fluid = "water", heat = ": x"},
            "there's no clear area near home for the iron-plate machines and their water supply that stays warm (the ground freezes machines here away from heat, and I don't lay heat pipes: heat a clear spot first: x)"},
          {{code = "column_search", item = "iron-plate", cold = true}, "looking for a clear spot for the iron-plate machines that stays warm"},
          {{code = "column_no_area_seen", size = 12}, "there's no clear 7x12 area near home"},
          {{code = "column_no_area_seen", size = 12, site = true, cold = {stretch = 6, heat = " x"}},
            "there's no clear 7x12 area near the site that stays warm (machines freeze here away from heat; no lava within 96 tiles of home, and no 7x6 stretch of its shore or of a heat source is clear and warm in any of the 8 turns; clear the rock plants and buildings along that shore, or heat a clear spot near the site: x)"},
          {{code = "no_powered_pole"}, "there's no powered pole to connect to"},
          {{code = "column_no_pole_way", size = 12}, "no way for poles to a clear 7x12 area near the power network (water, cliffs, buildings or ground others hold); name an open spot: goal resume with x, y"},
          {{code = "column_no_area_power", size = 12, site = true}, "there's no clear 7x12 area near the power network"},
          {{code = "column_fewer", item = "iron-plate"}, "no room for all the iron-plate machines; looking for room for fewer"},
          {{code = "no_lab_takes", packs = {"a-pack", "b-pack"}, out = {{code = "lab_recipe_locked", name = "lab"}, {code = "lab_unfit_here", name = "lab2"}}},
            "no lab the engineer can build takes a-pack, b-pack (lab's recipe is locked; lab2 doesn't work here)"},
          {{code = "lab_none_of_base", off = true, because = {code = "no_lab_takes", packs = {"a-pack"}, out = {{code = "lab_needs_supply", name = "lab", kind = "fluid"}, {code = "lab_no_fuel", name = "lab2"}}}},
            "no lab the engineer can build takes a-pack (lab needs a fluid supply; lab2 has no fuel here) (no lab of mine and none of the base's I may use: using the force's production is off in the map settings)"},
          {{code = "researching", tech = "automation", percent = 40}, "researching automation (40%)"},
          {{code = "line_fuel_gathering", fuel = "coal", item = "iron-plate"}, "gathering coal for the iron-plate line's fuel chest"},
          {{code = "fluid_line_unbuilt", item = "concrete", because = "no pipe"}, "the concrete fluid line: no pipe"},
          {{code = "machines_moving", item = "iron-plate"}, "moving the iron-plate machines: looking for another site"},
          {{code = "machines_wiring", item = "iron-plate"}, "wiring the iron-plate machines to the power network again"},
          {{code = "machines_no_power", item = "iron-plate"}, "the machines for iron-plate have no power"},
          {{code = "belt_end_blocked", x = 1, y = 2}, "the belt's end at 1,2 is blocked"},
          {{code = "belt_start_blocked", x = 1, y = 2}, "the field's belt start at 1,2 is blocked"},
          {{code = "belt_no_route", from = {x = 1, y = 2}, to = {x = 3, y = 4}}, "there's no belt route from 1,2 to 3,4"},
          {{code = "belt_field_far"}, "the field is too far from the smelting area"},
          {{code = "belt_route_broke"}, "the belt route broke off"},
          {{code = "belt_route_crosses", at = "1,2"}, "the only belt route crosses itself at 1,2"},
          {{code = "crafting_packs", tech = "automation"}, "crafting science packs for automation"},
          {{code = "step_skipped", label = "lab"}, "skipped the lab"},
          {{code = "no_grid_lab", because = {code = "no_pole_lab_room"}}, "no lab on the power near home yet: there's no room for a lab by the power poles near home"},
          {{code = "plan_again", what = "coal belt", why = "a rock"}, "coal belt: planned again (a rock)"},
          {{code = "no_engine_boiler"}, "there's no boiler by the steam engine"},
          {{code = "no_safe_coal", reach = 200}, "there's no coal within 200 tiles that's safe from enemy nests"},
          {{code = "inserter_drop_unknown"}, "can't work out which way an inserter drops"},
          {{code = "no_boiler_inserter_room", at = {x = 1, y = 2}, tried = {{at = {1, 2}, has = {}}, {at = {3, 4}, has = {"rock", "tree"}}}}, "there's no room for an inserter beside the boiler at {x = 1, y = 2} (tried {1, 2}, {3, 4} has rock/tree)"},
          {{code = "no_coal_route", belts = 100, spots = 3, fitting = 1, at = {x = 1, y = 2}}, "there's no belt route from the coal to the boiler (within 100 belts; 3 drill spots in reach, 1 with room, coal at {x = 1, y = 2})"},
          {{code = "coal_no_burn"}, "coal doesn't burn in a boiler"},
          {{code = "coal_belt_planning"}, "planning the coal belt"},
          {{code = "no_coal_poles"}, "there's no way to run poles along the coal belt"},
          {{code = "coal_unreached"}, "the coal belt is built but no coal reaches the boiler"},
          {{code = "drills_no_power"}, "electric drills: waiting for power"},
          {{code = "drills_no_spare_power", percent = 90}, "electric drills: waiting for spare power (power at 90%)"},
          {{code = "no_safe_ore", ore = "coal", reach = 256}, "there's no coal within 256 tiles that's safe from enemy nests"},
          {{code = "electric_spot_search", on = "coal"}, "looking for a clear spot for an electric drill on coal"},
          {{code = "no_electric_room", ore = "coal"}, "there's no room for an electric drill on coal near the others"},
          {{code = "no_water", reach = 512}, "there's no water within 512 tiles"},
          {{code = "steam_shore_search", more = true}, "more steam power: looking for a shore for the offshore pump"},
          {{code = "no_water_room", at = {x = 1, y = 2}}, "there's no room by the water near {x = 1, y = 2}"},
          {{code = "plant_clash", clash = "is taken"}, "steam power: the planned plant is taken; planning it again"},
          {{code = "no_boiler_fuel"}, "steam power: nothing that burns in a boiler can be had here"},
          {{code = "lab_spot_search"}, "looking for a clear spot for a lab by the power poles"},
          {{code = "no_spare_power", at = {x = 1.5, y = -2}}, "the power network at (1.5,-2) has no spare power: more engines or fuel would give it"},
          {{code = "no_own_network", reach = 64}, "there's no electric network of ours within 64 tiles of home: a power plant there would give one"},
          {{code = "no_plant_lab_room"}, "there's no room for a lab outside the power plant's area"},
          {{code = "lab_unpowered"}, "the lab and its poles are placed but the lab has no power"},
          {{code = "no_science_room"}, "there's no room by the lab for the science and gear assemblers with their inserters, chests and poles"},
          {{code = "science_unfed"}, "the science assemblers are placed but don't feed the lab"},
          {{code = "lines_no_spare_power"}, "ore lines: waiting for spare power"},
          {{code = "ore_lines_planning"}, "ore lines: planning the layout"},
          {{code = "ore_lines_held", held = "pollution"}, "ore lines wait: pollution"},
          {{code = "lines_no_ore"}, "ore lines: waiting for ore to reach the furnaces"},
          {{code = "planning_pack", item = "a-pack"}, "planning a-pack"},
          {{code = "waiting_to_hang", item = "a-pack"}, "waiting to hang a-pack from the bus, after the block being built"},
          {{code = "automating_pack", item = "a-pack", goal = "g1", status = "active"}, "automating a-pack (g1 active)"},
          {{code = "autopilot_here", reason = "build a rocket", needs_owner = true}, "Autopilot here: waiting for you to build a rocket"},
          {{code = "order_started", order = "mine"}, "started the mine with what the base has"},
          {{code = "order_started_built", order = "mine"}, "started the mine it was building for"},
          {{code = "radar_spot_search"}, "looking for a clear spot for a radar"},
          {{code = "growth_no_spare_power"}, "growing the smelting area: waiting for spare power"},
          {{code = "no_belt_for_mine", drill = "d", because = "x"}, "no belt available (a lower rate won't help): x; by hand instead: place (item d, on the patch, output = \"chest\"), one drill and chest, not an outpost: you keep it fueled or powered, no rate promised"},
          {{code = "wrong_side", heading = "east", left = "north", right = "south", want = "west"}, "the bus heads east, so a block stands north or south of it, not west. Ask again with one of those sides"},
          {{code = "no_join_end", to = {fluid = "light-oil", entity = "chemical-plant", at = {x = 1, y = 2}}}, "no free tile beside the light-oil net of the chemical-plant at {x = 1, y = 2} to join"},
          {{code = "row_room_taken", count = 2, machine = "chemical-plant"}, "the room for the row of 2 chemical-plant was taken by other goals each time it was planned"},
          {{code = "pair_end_taken", tile = "1,2"}, "an end on a tile of the route or of another pair (1,2)"},
          {{code = "pair_lanes_overlap", line = 3}, "two lanes overlapping on line 3"},
          {{code = "goal_gone"}, "its goal is gone"},
          {{code = "goal_stopped", status = "BLOCKED"}, "its goal is blocked"},
        }) do
          assert(words.say(row[1]) == row[2], words.say(row[1]))
        end"#,
    )
    .await?;

    // Plants still growing are no failure: it waits till they are grown, said once.
    at_once(
        server,
        "still_growing",
        r#"local A = mod('autopilot')
        local why = "tree-plant near home still growing, ready in 30 s; call remind_me(seconds=35) and mine it then"
        local job = {auto = {what = "mining wood"}, describe = "mining wood", arg = "wood", no = {code = "growing", secs = 30, plant = "tree-plant"}}
        A.finished(rec, job, false, why)
        local st = rec.auto
        assert(st.grow_wait and st.grow_wait.wood and st.grow_wait.wood.till - game.tick == 31 * 60, "no wait for the plants: " .. serpent.line(st.grow_wait))
        assert(not st.streak and not st.pause_until and not next(st.fails), "it counts as a failure: " .. serpent.line({st.streak, st.pause_until, st.fails}))
        assert(st.status:find("waiting", 1, true), st.status)"#,
    )
    .await?;

    // On the way to its corpse, enemies come into reach: it turns back and says why.
    job(
        server,
        "turns_back",
        r#"s.peaceful_mode = false -- (a worm on a peaceful map is no reason to turn back)
        local c = put("character", 55.5, 0.5) c.insert{name = "iron-plate", count = 5} c.die()
        local corpse = s.find_entities_filtered{type = "character-corpse", position = {55.5, 0.5}, radius = 3}[1]
        rec.corpses = {{entity = corpse, position = {x = corpse.position.x, y = corpse.position.y}, surface = s.name, tick = game.tick, items = 0, gear = {}}}
        e.destructible = false
        mod('jobs').start(rec, "recover", {x = 55.5, y = 0.5})
        -- (Put down by a script after the trip asked who is about, which is kept for ten seconds.)
        s.create_entity{name = "big-worm-turret", position = {20, 16}, force = "enemy"} storage.kept_about = nil"#,
        r#"assert(ended.kind == "job_failed" and tostring(ended.data.reason):find("Turned back", 1, true), serpent.line(ended))
        for _, x in pairs(s.find_entities_filtered{force = "enemy"}) do x.destroy() end
        rec.corpses = nil e.destructible = true s.peaceful_mode = true"#,
    )
    .await?;

    // A clear in which nothing falls for ten minutes ends, saying where it stood.
    job(
        server,
        "clear_stalls",
        r#"e.destructible = false
        e.insert{name = "heavy-armor"} e.insert{name = "submachine-gun"} e.insert{name = "piercing-rounds-magazine", count = 200}
        e.insert{name = "gun-turret", count = 20}
        s.create_entity{name = "small-worm-turret", position = {50, 50}, force = "enemy"}
        mod('tools').run(0, "clear", {x = 50, y = 50})
        assert(rec.job and rec.job.kind == "clear", "no clear job: " .. tostring(rec.job and rec.job.kind))
        rec.job.fell_at, rec.job.left_count = game.tick - 10 * 60 * 60, 1"#,
        r#"assert(tostring(ended.data.reason or serpent.line(ended.data.result)):find("nothing has fallen in 10 minutes", 1, true), serpent.line(ended))
        for _, x in pairs(s.find_entities_filtered{force = "enemy"}) do x.destroy() end
        e.destructible = true"#,
    )
    .await?;

    // A research nothing here can do by itself: the next one that can is worked on, and with none the goal is blocked with the first's reason.
    at_once(
        server,
        "research_other",
        r#"local cells, H = mod('cells'), mod('autopilot_helpers').H
        local function goal(...)
          local tasks = {}
          for _, t in ipairs({...}) do f.technologies[t].researched = false tasks[#tasks + 1] = {id = "g1/" .. t, kind = "RESEARCH", target = t, status = "AVAILABLE"} end
          local g = {id = "g1", item = "iron-gear-wheel", recipe = "iron-gear-wheel", rate = 30, surface = s.name, origin = "PLAYER", status = "ACTIVE",
            made = 0, units = {}, samples = {}, trace = {}, tasks = tasks}
          storage.goals = {[0] = {next = 2, list = {g}}}
          return g
        end
        e.insert{name = "copper-plate", count = 50} e.insert{name = "iron-plate", count = 50}
        local g = goal("oil-processing", "automation-science-pack") -- (crafting a lab unlocks it)
        local action, why = cells.decide(rec, mod('autopilot_survey').survey(rec), g, H)
        f.technologies["oil-processing"].researched, f.technologies["automation-science-pack"].researched = true, true
        assert(g.status == "ACTIVE" and (action or why), "blocked though another can be done: " .. serpent.line({g.status, g.code, g.reason}))
        assert(serpent.line({action, why}):find("automation-science-pack", 1, true), "not the other one: " .. serpent.line({action, why}))
        mod('jobs').stop(rec)
        g = goal("oil-processing", "uranium-processing")
        action, why = cells.decide(rec, mod('autopilot_survey').survey(rec), g, H)
        f.technologies["oil-processing"].researched, f.technologies["uranium-processing"].researched = true, true
        assert(g.status == "BLOCKED" and tostring(g.reason):find("crude-oil", 1, true), "not blocked with the first's reason: " .. serpent.line({g.status, g.reason, why}))
        storage.goals = {}"#,
    )
    .await?;

    // A column of machines that burn a piped fluid, with no line of it near and no supply of its own, says so (planets/steam walks the rest).
    at_once(
        server,
        "no_fluid",
        r#"local piped, cells = mod('piped_column'), mod('cells')
        local was = piped.fluid
        piped.fluid = function() return "steam" end -- (the flat test map has no machine that burns one)
        local ok, c, why, searching, code = pcall(cells.find_column, rec, {}, {"iron-gear-wheel"}, "iron-gear-wheel", {"assembling-machine-1"},
          mod('autopilot_helpers').H, {}, {item = "iron-gear-wheel", site = {x = 0, y = 0}})
        piped.fluid = was
        assert(ok, tostring(c))
        assert(not c and not searching and code == "NO_FLUID" and why.code == "no_fluid_line" and why.fluid == "steam" and not why.because, serpent.line({c, why, searching, code}))"#,
    )
    .await?;

    // It holds still for its own robots before going far, saying so, for so long and no longer.
    if wanted("robots_back") {
        let out = modl(
            server,
            &format!(
                "{HEAD}{CLEAR}local armor = e.get_inventory(defines.inventory.character_armor) armor.insert{{name = 'modular-armor'}} local grid = armor[1].grid \
                 assert(grid.put{{name = 'personal-roboport-equipment'}}) grid.put{{name = 'battery-equipment'}}.energy = 1e9 \
                 e.insert{{name = 'construction-robot', count = 5}} e.insert{{name = 'stone-wall', count = 20}} \
                 for i = -4, 4 do s.create_entity{{name = 'entity-ghost', inner_name = 'stone-wall', position = {{i + 0.5, 6.5}}, force = f}} end rcon.print('ok')"
            ),
        )
        .await?;
        check!("audit", out.trim() == "ok", "robots_back: {out}");
        server
            .until_every("robots_back", 30.0, Duration::from_millis(100), async || {
                let out = modl(
                    server,
                    &format!(
                        "{HEAD}local holder = {{describe = 'walking'}} local walking = mod('jobs_walking') \
                         if not walking.wait_for_robots(rec, holder, {{x = 500, y = 0}}) then rcon.print('no') return end \
                         assert(holder.describe == 'waiting for my robots to come back', holder.describe) \
                         assert(not walking.wait_for_robots(rec, {{}}, {{x = 1, y = 0}}), 'it waits for robots going nowhere far') \
                         holder.robots_since, holder.robots_look = game.tick - 16 * 60, 0 \
                         assert(not walking.wait_for_robots(rec, holder, {{x = 500, y = 0}}) and holder.describe == 'walking', 'it waits for good') \
                         e.clear_items_inside() rcon.print('ok')"
                    ),
                )
                .await?;
                check!("audit", ["no", "ok"].contains(&out.trim()), "robots_back: {out}");
                Ok((out.trim() == "ok").then_some(()))
            })
            .await?;
        println!("ok robots_back");
    }

    // A farm with plants growing and no seed to be had anywhere says so once and goes on.
    if wanted("seeds_said") {
        let out = modl(
            server,
            &format!("{HEAD}{CLEAR}if not script.active_mods['space-age'] then rcon.print('skip') return end {SEEDS} rcon.print('ok')"),
        )
        .await?;
        if out.trim() == "skip" {
            crate::case::skip("seeds_said", "needs TEST_SPACE_AGE=1");
        } else {
            check!("audit", out.trim() == "ok", "seeds_said: {out}");
            println!("ok seeds_said");
        }
    }

    // The kit fetches the raw materials it lacks from a chest of its own.
    if wanted("kit_restock") {
        let out = modl(
            server,
            &format!(
                "{HEAD}{CLEAR}local function near() return #mod('supply').where(rec, {{item = 'iron-plate', need = 10, row = 'gear_near'}}).lines end \
                 assert(near() == 0) local c = put('steel-chest', 6.5, 0.5) rec.built[c.unit_number] = c storage.t_chest = c \
                 for _, n in ipairs({{'iron-plate', 'copper-plate', 'stone', 'coal', 'wood'}}) do c.insert{{name = n, count = 100}} end \
                 rec.defense = {{kit_on = true}} rcon.print(near() == 1 and 'ok' or 'its chest built since it last looked is not seen')"
            ),
        )
        .await?;
        check!("audit", out.trim() == "ok", "kit_restock: {out}");
        server
            .until_every("kit_restock", 60.0, Duration::from_millis(250), async || {
                let out = modl(
                    server,
                    &format!("{HEAD}mod('kit_stock').tick(rec, e) rcon.print(tostring(e.get_item_count('iron-plate') > 0))"),
                )
                .await?;
                Ok((out.trim() == "true").then_some(()))
            })
            .await?;
        case(
            server,
            "kit_restock",
            r#"local left = storage.t_chest.get_item_count("iron-plate")
            assert(left < 100 and e.get_item_count("iron-plate") > 0, "not from the chest: " .. left)
            storage.t_chest = nil mod('jobs').stop(rec) rec.defense = nil e.clear_items_inside()"#,
        )
        .await?;
    }

    // What an order fetches from the kit chest to put somewhere isn't gear it keeps; what it is told to take is.
    if wanted("fetched_kept") {
        let out = modl(
            server,
            &format!(
                "{HEAD}{CLEAR}local c = put('steel-chest', 6.5, 0.5) mod('memory').designate(rec, c, 'kit') c.insert{{name = 'firearm-magazine', count = 40}} \
                 put('gun-turret', 3, 4) rec.defense = {{kit_on = false}} mod('tools').run(0, 'insert', {{x = 3, y = 4, item = 'firearm-magazine', count = 20}}) rcon.print('ok')"
            ),
        )
        .await?;
        check!("audit", out.trim() == "ok", "fetched_kept: {out}");
        for (name, order) in [
            (
                "fetched_kept",
                "mod('tools').run(0, 'take', {x = 6.5, y = 0.5, item = 'firearm-magazine', count = 5})",
            ),
            ("taken_kept", ""),
        ] {
            server
                .until_every(name, 60.0, Duration::from_millis(250), async || {
                    let out = modl(
                        server,
                        &format!("{HEAD}rcon.print(tostring(rec.job == nil))"),
                    )
                    .await?;
                    Ok((out.trim() == "true").then_some(()))
                })
                .await?;
            let out = modl(
                server,
                &format!("{HEAD}rcon.print(tostring((rec.defense.taken or {{}})['firearm-magazine'] ~= nil) .. ' ' .. s.find_entity('gun-turret', {{3, 4}}).get_item_count('firearm-magazine') .. ' ' .. e.get_item_count('firearm-magazine')) {order}"),
            )
            .await?;
            let want = if order.is_empty() {
                "true 20 5"
            } else {
                "false 20 0"
            };
            check!(
                "audit",
                out.trim() == want,
                "{name}: marked, in the turret, in the pack: {out}, not {want}"
            );
            println!("ok {name}");
        }
        modl(
            server,
            &format!("{HEAD}rec.defense = nil e.clear_items_inside() rcon.print('ok')"),
        )
        .await?;
    }

    // Mending with the last pack used up and none to be made: it stops, saying why, and isn't started again for half a minute.
    if wanted("packs_out") {
        let out = modl(
            server,
            &format!(
                "{HEAD}{CLEAR}local w = put('stone-wall', 4.5, 0.5) w.health = 10 storage.t_wall = w \
                 e.insert{{name = 'repair-pack', count = 1}} e.get_main_inventory().find_item_stack('repair-pack').durability = 0.2 \
                 f.recipes['repair-pack'].enabled = false rec.defense = {{}} storage.guard = nil mod('guard_places').damaged(w) \
                 mod('jobs').start(rec, 'repair', {{defense = 'repair'}}) rcon.print('ok')"
            ),
        )
        .await?;
        check!("audit", out.trim() == "ok", "packs_out: {out}");
        server
            .until_every("packs_out", 60.0, Duration::from_millis(250), async || {
                let out = modl(
                    server,
                    "rcon.print(tostring(storage.engineers[0].defense.last_repair ~= nil))",
                )
                .await?;
                Ok((out.trim() == "true").then_some(()))
            })
            .await?;
        case(
            server,
            "packs_out",
            r#"f.recipes["repair-pack"].enabled = true
            local d = rec.defense
            assert(d.last_repair.ok == false and d.last_repair.why:find("No repair pack to repair with and none can be crafted", 1, true), serpent.line(d.last_repair))
            assert(mod('guard_places').damaged_unit(rec, storage.t_wall.unit_number), "the wall still waits to be mended")
            local wait = d.next_repair - game.tick
            assert(wait > 1200 and wait <= 1800, "tries again in " .. wait .. " ticks")
            storage.t_wall = nil"#,
        )
        .await?;
    }
    Ok(())
}
