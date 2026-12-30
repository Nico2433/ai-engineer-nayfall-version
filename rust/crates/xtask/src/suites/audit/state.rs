//! What is kept in the save and beside it: one goal's error is its own, and nothing set for the length of a call outlives an error. And what
//! is caught is told: in the game's log as a bug, and in the answer in words.
use super::{case, wanted};
use crate::server::Server;
use crate::{R, check};

/// For the cases that break something: `boom(what)` raises, `with(t, key, value, fn)` replaces a field for one call.
const BREAK: &str = r##"
        local function boom(what) return function() error("boom on purpose: " .. what) end end
        local function with(t, key, value, fn)
          local was = rawget(t, key)
          t[key] = value
          local ok, err = pcall(fn)
          t[key] = was
          if not ok then error(err, 0) end
        end
        storage.goals, rec.job, rec.starter, rec.held_order = {}, nil, nil, nil
        "##;

/// The log says that `what` raised, as a bug (`util.unexpected`).
async fn in_the_log(server: &Server, name: &str, what: &[&str]) -> R<()> {
    if !wanted(name) {
        return Ok(());
    }
    server.lua("rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let log = server.log();
    let told = |w: &&&str| {
        let text = format!("boom on purpose: {w}");
        log.lines()
            .any(|l| l.contains("raised an unexpected error") && l.contains(&text))
    };
    let missing: Vec<_> = what.iter().filter(|w| !told(w)).collect();
    check!(
        "audit",
        missing.is_empty(),
        "{name}: not in the game's log as a bug: {missing:?}"
    );
    Ok(())
}

pub(super) async fn state(server: &Server) -> R<()> {
    server.expect_fault("boom on purpose");
    // One goal that raises is blocked with the reason; the one behind it gets its turn. An item whose planning raised is passed over.
    case(
        server,
        "raises",
        r#"storage.goals = {}
        local cells, D = mod('production.cells'), mod('auto.autopilot_decide')
        local a, b = G.add(rec, "iron-gear-wheel", 30, "PLAYER"), G.add(rec, "copper-cable", 30, "PLAYER")
        assert(a.status == "ACTIVE" and b.status == "ACTIVE", a.status .. " " .. b.status)
        local decide = cells.decide
        cells.decide = function(_, _, goal) if goal == a then error("boom on purpose") end return {kind = "walk", args = {x = 1, y = 1}, describe = "for the other"} end
        local ok, action = pcall(D.decide, rec, mod('auto.autopilot_survey').survey(rec), false)
        cells.decide = decide
        assert(ok, "the error went up: " .. tostring(type(action) == "table" and action.message or action))
        assert(action and action.describe:find("for the other"), "the goal behind it wasn't asked: " .. serpent.line(action))
        assert(a.status == "BLOCKED" and a.reason:find("^EXECUTOR_ERROR: .*boom"), a.status .. " " .. tostring(a.reason))
        assert(b.status == "ACTIVE", "the other goal: " .. b.status)
        storage.goals = {}
        local first = G.next_autonomous(rec, false, false)
        G.pass_over(rec, first)
        local second = G.next_autonomous(rec, false, false)
        assert(first and second and first ~= second, tostring(first) .. " then " .. tostring(second))
        storage.goals[0].passed[first] = game.tick
        assert(G.next_autonomous(rec, false, false) == first, "tried again later")
        storage.goals = {}"#,
    )
    .await?;
    // What a module keeps for the length of a call is as before once the call raised: a player who joins later has no other value.
    case(
        server,
        "during",
        r##"local util, cells, A = mod('core.util'), mod('production.cells'), mod('auto.autopilot')
        storage.goals, storage.ai_turn = {}, nil
        G.add(rec, "iron-gear-wheel", 30, "PLAYER")
        rec.auto, rec.job, rec.crafting = nil, nil, nil
        local watch = cells.watch_piped
        cells.watch_piped = function() error("boom on purpose") end
        local ok2, err2 = pcall(A.tick)
        cells.watch_piped = watch
        assert(ok2, tostring(err2))
        assert(rec.auto.status and rec.auto.status:find("boom"), "it didn't raise in the decision: " .. tostring(rec.auto.status))
        assert(rawget(A, "deciding") == nil, "left behind by the error")
        rec.auto, storage.goals = nil, {}
        local t = {k = 1}
        local ok, err = pcall(util.during, t, "k", 2, function(x) assert(t.k == 2 and x == 3) error({message = "no"}) end, 3)
        assert(not ok and err.message == "no" and t.k == 1, "put back, and the same error: " .. serpent.line(err))
        assert(select("#", util.during(t, "k", 2, function() return nil, nil end)) == 2, "every result")"##,
    )
    .await?;
    // An index of what goals reserve is made a few goals a call, by their place in the list: one pruned meanwhile makes it skip no other.
    case(
        server,
        "pruned",
        r##"storage.goals, storage.layout_index = {}, nil
        local items = {"iron-gear-wheel", "copper-cable", "iron-stick", "pipe", "stone-brick", "iron-chest", "stone-furnace", "wooden-chest", "transport-belt"}
        for _, item in ipairs(items) do G.add(rec, item, 30, "PLAYER") end
        local list = G.list(0)
        for _, g in ipairs(list) do g.status = "ACTIVE" end
        assert(#list >= 8, "goals: " .. #list)
        list[2].status, list[2].cancelled_at, list[2].block, list[2].farm, list[2].outpost = "CANCELLED", game.tick - 6 * 3600, nil, nil, nil
        local surface = rec.entity.surface.name
        for _, g in ipairs(list) do g.surface = surface end
        storage.layout_index, storage.layout_work = nil, nil
        assert(not G.layout_ready(surface), "made at once: nothing to look at")
        local n = #list
        G.prune(rec, storage.goals[0])
        assert(#list == n - 1, "one pruned")
        local idx = G.layout_index(surface)
        for _, g in ipairs(list) do assert(idx.by_goal["0:" .. g.id], g.id .. " of " .. #list .. " was skipped: " .. serpent.line(idx.by_goal, {maxlevel = 1})) end
        storage.goals, storage.layout_index = {}, nil"##,
    )
    .await?;
    // A player called "3" isn't player 3; the owner repeating a guest's order makes it theirs; no table's address is kept as a reason.
    case(
        server,
        "names",
        r##"local util, memory = mod('core.util'), mod('crew.memory')
        local had, mem = storage.test_players, rec.memory
        storage.test_players = {{name = "3", index = 99, connected = true}, {name = "Cy", index = 3, connected = true}}
        assert(util.find_player(3).name == "Cy", "the number 3 found " .. util.find_player(3).name)
        assert(util.find_player("3").index == 99 and util.find_player("cy").index == 3 and util.find_player("99").index == 99, "by a text")
        rec.memory = nil
        local e = memory.add(rec, "order", "keep the lamps lit", nil, nil, "Cy")
        assert(rec.memory.entries[1].by_index == 3, "a guest's: " .. serpent.line(rec.memory.entries))
        memory.add(rec, "order", "keep the lamps lit")
        assert(#rec.memory.entries == 1 and rec.memory.entries[1].by == nil and memory.followed(rec, rec.memory.entries[1]), "the owner's now: " .. serpent.line(rec.memory.entries))
        storage.test_players, rec.memory = had, mem
        for _, x in ipairs({{status = "ACTIVE"}, {message = "no"}, "why"}) do assert(not util.words(x):find("table:", 1, true), util.words(x)) end"##,
    )
    .await?;
    super::kinds::kinds(server).await?;
    logged(server).await?;
    kept(server).await?;
    // The goal there is for an item, running and no farm, is why no farm of it can be added: said in words.
    case(
        server,
        "why_no_farm",
        &format!(
            r##"{BREAK}
        local goal = G.add(rec, "iron-gear-wheel", 30, "PLAYER")
        assert(goal.status == "ACTIVE" and not goal.farm and goal.reason == nil, goal.status)
        rec.farm_tried, rec.farm_why = nil, nil
        with(G, "farm_plan", function() return {{}} end, function()
          local farm, why = G.ensure_farm(rec, "iron-gear-wheel", 30, "PLAYER")
          assert(farm == nil and why == rec.farm_why["iron-gear-wheel"], tostring(why))
        end)
        local why = rec.farm_why["iron-gear-wheel"]
        rec.farm_tried, rec.farm_why, storage.goals = nil, nil, {{}}
        why = mod('words.init').say(why) assert(why:find("isn't a farm", 1, true), why)
        -- And why the ore lines aren't planned, or a nest in the way isn't taken first: the refusal's own words.
        local function no() mod('core.util').fail("no on purpose") end
        rec.auto = {{lines_work = {{stage = "fields", i = 1, steps = 0, lines = setmetatable({{}}, {{__index = no}})}}}}
        mod('auto.autopilot').lines_step(rec)
        local lines = mod('words.init').say(rec.auto.lines_work.why)
        rec.auto = nil
        local nest = s.create_entity{{name = "biter-spawner", position = {{45, 45}}, force = "enemy"}}
        local job = setmetatable({{all = {{}}}}, {{__index = function(_, k) if k == "vehicle_only" then no() end end}})
        mod('combat.clear').adopt(rec, job, nest)
        nest.destroy()
        assert(lines == "planning failed: no on purpose" and job.blocker_why == "no on purpose", tostring(lines) .. "; " .. tostring(job.blocker_why))"##
        ),
    )
    .await?;
    // Why no farm can be added is in the unlock's refusal as a sentence (a plant takes Space Age).
    case(
        server,
        "unlock_no_farm",
        r##"if not prototypes.entity["tree-plant"] then return end
        local G, sources, words = mod('goals'), mod('knowledge.sources'), mod('words.init')
        local tech = f.technologies["electronics"]
        local smelt = prototypes.recipe["copper-plate"]
        local h = {smelt_recipe = function(_, _, _, any) if any then return smelt end end, search_center = function() return e.position end,
          gathers = mod('autopilot').H.gathers}
        local had, was_of, was_ensure = tech.researched, sources.of, G.ensure_farm
        tech.researched = false
        sources.of = function() return {{name = "tree-plant"}} end
        G.ensure_farm = function() return nil, {code = "no_tower_here"} end
        local ok, a, why = pcall(mod('unlock').advance, rec, {}, tech, h)
        sources.of, G.ensure_farm, tech.researched = was_of, was_ensure, had
        assert(ok, a)
        local said = why and words.say(why)
        assert(said and said:find("no farm can be added: " .. words.say({code = "no_tower_here"}), 1, true), tostring(said))"##,
    )
    .await
}

/// Errors that were told to one person, or in words nobody looks for, are in the log as bugs, and the answer still says why.
async fn logged(server: &Server) -> R<()> {
    let code = r##"
        local jobs, memory, util = mod('job.jobs'), mod('crew.memory'), mod('core.util')
        local bad = {}
        local function want(ok, what) if not ok then bad[#bad + 1] = what end end
        -- A vehicle to be made again.
        local told
        storage.ai_turn = nil
        with(memory, "replacing", function() return {pending = {name = "car", type = "car"}} end, function()
          with(memory, "missing", function(_, _, why) told = why end, function()
            with(rec, "memory", rec.memory or {}, function() with(jobs, "get_items", boom("a replacement"), mod('auto.replace').tick) end)
          end)
        end)
        want(told and told:find("boom", 1, true), "the owner of the vehicle: " .. tostring(told))
        -- A blocked goal planned again.
        local goal = G.add(rec, "iron-gear-wheel", 30, "PLAYER")
        G.blocked(goal, {{code = "NOT_MADE", text = "a test"}})
        storage.goals[0].replan_at, storage.goals[0].replan_cursor = 0, nil
        G.replan_tick(rec)
        want(plan_out(rec), "no plan was looked for")
        local reached = false
        with(util, "turn", function() return true end, function()
          with(util, "budget_left", function() return 1000 end, function() with(G, "add", function() reached = true boom("a goal")() end, function() G.replan_tick(rec) end) end)
        end)
        want(reached and goal.status == "BLOCKED", "the goal: " .. goal.status .. ", planned again: " .. tostring(reached))
        -- What keeps the goals going.
        storage.goals = {}
        G.add(rec, "iron-gear-wheel", 30, "PLAYER")
        rec.auto, rec.crafting = nil, nil
        with(mod('production.cells'), "watch_piped", boom("a decision"), mod('auto.autopilot').tick)
        want(rec.auto and rec.auto.status and rec.auto.status:find("boom", 1, true), "the status: " .. tostring(rec.auto and rec.auto.status))
        rec.auto, rec.job, storage.goals = nil, nil, {}
        -- The walk out of a storm.
        local storm = mod('combat.storm')
        with(storm, "strikes", function() return true end, function()
          with(storm, "covered", function() return false end, function()
            with(storm, "rod_items", function() return {} end, function()
              with(jobs.kinds.walk, "tick", boom("a storm"), function()
                local done = jobs.kinds.shelter.tick(rec, {current = {}, started = game.tick, struck = game.tick})
                want(done and done.note:find("boom", 1, true), "the shelter: " .. serpent.line(done))
              end)
            end)
          end)
        end)
        -- The guard and the kit: the engineer loses that look, the game goes on.
        local defense = mod('combat.defense')
        with(defense.kit, "tick", boom("a guard"), defense.guns_and_kit)
        -- A chest marked for an order that waits for its drills.
        local chest = put("steel-chest", 5.5, 5.5)
        rec.starter = {order = {kind = "insert", args = {item = "iron-plate", count = 5, x = 5.5, y = 5.5}}}
        with(util, "may_use", function() return true end, function()
          with(mod('core.containers'), "hold_on", boom("a marked chest"), function()
            local said = jobs.direct_supply(rec, {index = 1, force = e.force}, 5.5, 5.5, s.name)
            want(said == "The insert destination is gone.", "the chest: " .. tostring(said))
          end)
        end)
        rec.starter = nil
        chest.destroy()
        assert(#bad == 0, table.concat(bad, "; "))"##;
    case(server, "logged", &format!("{BREAK}{code}")).await?;
    let all = [
        "a replacement",
        "a goal",
        "a decision",
        "a storm",
        "a guard",
        "a marked chest",
    ];
    in_the_log(server, "logged", &all).await
}

/// Errors that were thrown away: what went wrong is said as it is, and what was to be done after it is still done.
async fn kept(server: &Server) -> R<()> {
    let code = r##"
        local jobs = mod('job.jobs')
        local bad = {}
        local function want(ok, what) if not ok then bad[#bad + 1] = what end end
        -- A ghost whose place can't be judged: no enemies are blamed. (`safe` false: something is near its chunk, so its place is asked about.)
        local ghost = s.create_entity{name = "entity-ghost", inner_name = "steel-chest", position = {5.5, 5.5}, force = f}
        with(mod('knowledge.calm'), "may", boom("a ghost"), function()
          local why = mod('job.jobs_ghost_rules').unsafe_spot(rec, {safe = {[mod('core.geometry').chunk_key(ghost.position)] = {clear = false, till = game.tick + 600}}}, ghost)
          why = why and mod('words.init').say(why)
          want(why and not why:find("enemies", 1, true), "the ghost: " .. tostring(why))
        end)
        ghost.destroy()
        -- A recipe the machine can't be set to: said, not put in under another one.
        local machine = put("assembling-machine-1", 8.5, 8.5)
        local ok, err = pcall(jobs.kinds.insert.start, rec, {x = 8.5, y = 8.5, item = "iron-plate", count = 1, recipe = "no-such-recipe"})
        want(not ok and err.expected and err.message:find("no-such-recipe", 1, true), "the recipe: " .. (ok and "nothing said" or serpent.line(err)))
        machine.destroy()
        -- Arming from the corpse picked up.
        local corpse = s.create_entity{name = "character-corpse", position = {e.position.x + 1, e.position.y}, inventory_size = 10, force = f}
        local corpses = rec.corpses
        rec.corpses = {{entity = corpse}}
        with(jobs, "corpse_grabbed", boom("a corpse"), function() want(jobs.grab_corpse(rec), "the corpse isn't picked up") end)
        rec.corpses = corpses
        corpse = s.create_entity{name = "character-corpse", position = {e.position.x + 1, e.position.y}, inventory_size = 10, force = f}
        with(jobs, "corpse_grabbed", boom("one asked for, a corpse"), function()
          want(jobs.kinds.pickup.tick(rec, {target = corpse, name = corpse.name}), "the corpse asked for isn't picked up")
        end)
        -- A spidertron's aim that couldn't be put back is tried again; one whose trip raised stands still.
        rec.defense = rec.defense or {}
        local aim = {vehicle = {valid = true}, was = true}
        rec.defense.aim = aim
        with(mod('core.spider_aim'), "put_back", boom("an aim"), function() mod('core.spider_aim').restore(rec) end)
        want(rec.defense.aim == aim, "the aim is forgotten")
        with(mod('core.spider_aim'), "put_back", function() end, function() mod('core.spider_aim').restore(rec) end)
        want(rec.defense.aim == nil, "the aim isn't put back at the next try")
        rec.defense.aim = nil
        local spider = put("spidertron", 12, 12)
        spider.autopilot_destination = {40, 12}
        want(spider.autopilot_destination, "the spidertron has no way to go")
        local remote = mod('combat.vehicle_remote')
        with(remote, "tick", boom("a trip"), function()
          local ok, err = pcall(remote.tick_group, rec, {members = {{vehicle = spider, remote = true, name = "one"}}, left_out = {}, remote = true})
          want(not ok and err.expected and err.message:find("boom", 1, true), "the trip: " .. serpent.line(err))
        end)
        want(not spider.autopilot_destination, "the spidertron walks on, with nobody looking after it")
        spider.destroy()
        assert(#bad == 0, table.concat(bad, "; "))"##;
    case(server, "kept", &format!("{BREAK}{code}")).await?;
    in_the_log(
        server,
        "kept",
        &[
            "a ghost",
            "a corpse",
            "one asked for, a corpse",
            "an aim",
            "a trip",
        ],
    )
    .await
}
