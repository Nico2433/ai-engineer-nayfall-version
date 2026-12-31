//! The audit's cases of waits: something counts as "being made" only while it is, and a wait that comes no nearer is
//! looked at again.
use super::{HEAD, case};
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};
use crate::{R, check};

/// A clean patch with copper ore under the engineer's feet and no belt of the base: `held(f)` a furnace holding one plate
/// (its drill's ore gone), and an iron furnace at work beside it. The engineer's kit is off in these scenes: with a scene and its
/// question further apart than usual, restocking it had taken the plate, or kept the hands crafting.
const DRY: &str = r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
    mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil rec.defense = {kit_on = false} e.clear_items_inside() e.teleport({-10, 0})
    local was, built = rec.auto, rec.built
    rec.auto, rec.built, storage.goals = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}, {}
    local function own(n, x, y) local m = put(n, x, y) rec.built[m.unit_number] = m return m end
    for x = 6, 9 do for y = 6, 9 do s.create_entity{name = "copper-ore", position = {x + 0.5, y + 0.5}, amount = 500} end end
    own("burner-mining-drill", -2, -2) -- (nothing left under it)
    local dry = own("stone-furnace", -2, 0) dry.get_output_inventory().insert{name = "copper-plate", count = 1}
    local iron = own("stone-furnace", 3, 0) iron.insert{name = "coal", count = 5} iron.insert{name = "iron-ore", count = 20}
    storage.t_was, storage.t_built = was, built
    "#;

/// What the next call asks with, the furnaces at work by now.
const ASK: &str = r#"local was, built = storage.t_was, storage.t_built
    local AP = mod('autopilot')
    local function ask() local a, why = AP.get_items(rec, AP.survey(rec), {{"copper-plate", 74}}, "x") return a, why and mod('words.init').say(why) end
    local dry = s.find_entities_filtered{name = "stone-furnace", position = {-2, 0}, radius = 0.5}[1]
    "#;

async fn dry_case(server: &Server, name: &str, set: &str, ask: &str) -> R<()> {
    if !super::wanted(name) {
        return Ok(());
    }
    modl(
        server,
        &format!("{HEAD} {} rcon.print('')", [DRY, set].concat()),
    )
    .await?;
    wait_ticks(server, 30).await?;
    case(server, name, &[ASK, ask].concat()).await
}

/// A plate held by a furnace that has nothing to smelt is stock to take, not copper being made: the plate is taken, and
/// with it gone the copper is seen to (keep-busy waited for 73 more for good, other furnaces at work).
pub(super) async fn held_plate(server: &Server) -> R<()> {
    dry_case(
        server,
        "held_plate",
        "",
        r#"local a, why = ask()
        assert(a, "waits on a held plate: " .. tostring(why))
        assert(serpent.line(a):find("copper-plate", 1, true), "the plate held is taken: " .. serpent.line(a))
        dry.get_output_inventory().clear()
        a, why = ask()
        assert(a, "nothing makes copper and nothing is done: " .. tostring(why))
        rec.auto, rec.built = was, built e.clear_items_inside()"#,
    )
    .await
}

/// A furnace with ore and no fuel counts as about to smelt, so the plates are waited for; when the wait comes no nearer in
/// a few minutes it is looked at again and the plates are got some other way.
pub(super) async fn long_wait(server: &Server) -> R<()> {
    dry_case(
        server,
        "long_wait",
        r#"dry.get_output_inventory().clear() dry.insert{name = "copper-ore", count = 5}"#,
        r#"local a, why = ask()
        assert(not a and why:find("waiting for 74 more", 1, true), "it waits for the furnace: " .. serpent.line({a, why}))
        for _, x in pairs(rec.auto.waits or {}) do x.since = x.since - 4 * 3600 end
        a, why = ask()
        assert(a, "still waiting with nothing nearer: " .. tostring(why))
        rec.auto, rec.built = was, built e.clear_items_inside()"#,
    )
    .await
}

/// The planners that fuel a standing furnace of the engineer's (a pair's earlier batch, the hand smelting of a goal), with
/// wood in its slot and coal held. Both ask the same of the slot, by what it holds burns for: a batch the wood covers gets
/// nothing more; one it doesn't has the wood taken out before the coal goes in.
pub(super) async fn other_fuel(server: &Server) -> R<()> {
    case(
        server,
        "other_fuel",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside() e.teleport({0, 0})
        local was, built = rec.auto, rec.built
        rec.auto, rec.built, storage.goals = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}, {}
        for x = 6, 9 do for y = -2, 1 do s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 500} end end
        storage.sources_seen = nil -- (an earlier case's "no iron patch here" is kept, and ore a script makes doesn't change it)
        local m = put("stone-furnace", -4, 0) rec.built[m.unit_number] = m m.get_fuel_inventory().insert{name = "wood", count = 1}
        e.insert{name = "coal", count = 20} e.insert{name = "iron-ore", count = 100} e.insert{name = "stone-furnace"}
        local AP = mod('autopilot')
        local bad = {}
        local function order(what, want, a, why)
          local out = {}
          for _, st in ipairs(a and a.args and a.args.steps or {}) do out[#out + 1] = st.action .. " " .. tostring(st.item) end
          local said = table.concat(out, ", ")
          if said ~= want then bad[#bad + 1] = what .. ": '" .. said .. "' (" .. tostring(why and mod('words.init').say(why)) .. "), not '" .. want .. "'" end
        end
        -- (One wood is 2 MJ: six plates. Twenty take 5.76 MJ; fifty 14.4, which four wood (8 MJ) don't cover.)
        local function pair(n, want) order("a pair's batch of " .. n, want, AP.get_items(rec, AP.survey(rec), {{"iron-plate", n}}, "x")) end
        local function hand(n, want)
          rec.auto.hand_furnace = {x = -4, y = 0}
          order("a goal's hand smelting of " .. n, want, AP.hand_smelt(rec, AP.survey(rec), "iron-plate", n, AP.smelt_recipe(rec, "iron-plate", 0, true)))
        end
        pair(5, "insert iron-ore") hand(5, "insert iron-ore")
        pair(20, "take wood, insert coal, insert iron-ore") hand(20, "take wood, insert coal, insert iron-ore")
        m.get_fuel_inventory().insert{name = "wood", count = 3}
        pair(50, "take wood, insert coal, insert iron-ore") hand(50, "take wood, insert coal, insert iron-ore")
        assert(#bad == 0, table.concat(bad, "; "))
        rec.auto, rec.built = was, built e.clear_items_inside()"#,
    )
    .await
}

/// A drill and chest that can't be planned yet (the hands are crafting) isn't one that can't be: it is asked again.
pub(super) async fn not_yet(server: &Server) -> R<()> {
    case(
        server,
        "not_yet",
        &[
            DRY,
            r#"for x = -9, -6 do for y = 6, 9 do s.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 500} end end
        e.insert{name = "iron-plate", count = 40} e.insert{name = "stone", count = 20} e.insert{name = "wood", count = 10} e.insert{name = "coal", count = 60}
        rec.auto.hand_mined = {stone = 3}
        local jobs = mod('jobs') local from_patch = jobs.from_patch
        jobs.from_patch = function() return true end -- (the flat test map places no ore of its own)
        local AP = mod('autopilot')
        e.begin_crafting{recipe = "iron-gear-wheel", count = 5}
        local a = AP.recurring_outlet(rec, AP.survey(rec), "stone")
        assert(not a, "built while the hands craft: " .. serpent.line(a))
        assert(not (rec.auto.outlet_fails or {}).stone, "a wait was taken for a failure")
        while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = 100} end
        e.insert{name = "burner-mining-drill", count = 1} e.insert{name = "wooden-chest", count = 1}
        a = AP.recurring_outlet(rec, AP.survey(rec), "stone")
        jobs.from_patch = from_patch
        assert(a, "the outlet isn't tried again")
        rec.auto, rec.built = was, built e.clear_items_inside()"#,
        ]
        .concat(),
    )
    .await
}

/// A cell whose maker never gets one of its ingredients (cable's copper comes by a belt that brings none): the engineer
/// waits for the inserter between them while the maker finishes crafts, and when it has finished none in a few minutes
/// gets the item itself, from what the base holds.
pub(super) async fn starved_maker(server: &Server) -> R<()> {
    const NAME: &str = "starved_maker";
    if !super::wanted(NAME) {
        return Ok(());
    }
    modl(
        server,
        &format!(
            "{HEAD} {}",
            r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil rec.defense = {kit_on = false} e.clear_items_inside() e.teleport({-8, 0})
        storage.t_was, storage.t_built = rec.auto, rec.built
        rec.auto, rec.built, storage.goals = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}, {}
        local function own(n, x, y) local m = put(n, x, y) rec.built[m.unit_number] = m return m end
        put("small-electric-pole", 2.5, 2.5) put("electric-energy-interface", 5, 2)
        local cable = own("assembling-machine-1", 0.5, 0.5) cable.set_recipe("copper-cable")
        local circuit = own("assembling-machine-1", 0.5, 4.5) circuit.set_recipe("electronic-circuit")
        s.create_entity{name = "inserter", position = {0.5, 2.5}, direction = defines.direction.north, force = f}
        own("stone-furnace", -5, 0).get_output_inventory().insert{name = "copper-plate", count = 100}
        storage.t_goal = {id = "g1", kind = "automate", item = "electronic-circuit", recipe = "electronic-circuit", rate = 30, surface = s.name,
          origin = "PLAYER", status = "ACTIVE", made = 0, units = {}, samples = {}, tasks = {},
          kit = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest", long = "long-handed-inserter"},
          block = {bus = true, placed = true, kit = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest"}, cells = {{x = 0.5, y = 0.5}, {x = 0.5, y = 4.5}}, machines = {"assembling-machine-1", "assembling-machine-1"},
            recipes = {"copper-cable", "electronic-circuit"}, outputs = {}}}
        rcon.print('')"#
        ),
    )
    .await?;
    wait_ticks(server, 30).await?;
    case(
        server,
        NAME,
        r#"local cells, h, goal = mod('cells'), mod('autopilot_helpers').H, storage.t_goal
        local cable = s.find_entities_filtered{name = "assembling-machine-1", position = {0.5, 0.5}, radius = 0.5}[1]
        local circuit = s.find_entities_filtered{name = "assembling-machine-1", position = {0.5, 4.5}, radius = 0.5}[1]
        -- (What can be had around here is looked for one search a tick, and all of this is one tick: the searches are run as
        -- events_ticks runs them, until the answer is kept. One never kept stays unanswered past the limit.)
        local looks = 0
        local function ask()
          while true do
            local a, why = cells.feed(rec, mod('autopilot_survey').survey(rec), goal, h)
            why = why and mod('words.init').say(why)
            if a or not (why and why:find("seeing what can be had here", 1, true)) or looks >= 200 then return a, why end
            looks = looks + 1
            storage.had_budget = nil
            mod('reach').had_tick()
          end
        end
        local function age()
          goal.starved = {[circuit.unit_number] = {tick = game.tick - 3600, finished = circuit.products_finished}}
          for _, x in pairs(rec.auto.waits or {}) do x.since = x.since - 4 * 3600 end
        end
        age()
        local a, why = ask()
        assert(not a and why:find("waiting for copper-cable", 1, true), "it waits for the inserter: " .. serpent.line({a, why}))
        age()
        cable.products_finished = 3
        a, why = ask()
        assert(not a and why:find("waiting for copper-cable", 1, true), "the maker has finished some: " .. serpent.line({a, why}))
        -- (A full maker finishes nothing either, and isn't starved: what it holds is taken, one craft's worth, and no more is made.)
        cable.get_output_inventory().insert{name = "copper-cable", count = 10}
        age()
        a, why = ask()
        local put_in = 0
        for _, st in ipairs(a and a.args.steps or {}) do if st.action == "insert" then put_in = put_in + st.count end end
        assert(put_in == 3 and not serpent.line(a):find("copper-plate", 1, true), "a maker holding cable is taken for starved: " .. serpent.line({a, why}))
        cable.get_output_inventory().clear()
        age()
        a, why = ask()
        assert(a and serpent.line(a):find("copper-plate", 1, true), "the maker finishes nothing and nothing is fetched: " .. serpent.line({a, why}))
        e.insert{name = "copper-plate", count = 100}
        local brought
        for _ = 1, 3 do
          age()
          a, why = ask()
          for _, st in ipairs(a and a.args.steps or {}) do
            if st.action == "insert" and st.item == "copper-cable" and math.abs(st.y - 4.5) < 0.1 then brought = st.count end
          end
          if brought then break end
          -- (The crafting it started, done at once.)
          local n = 0
          for _, c in ipairs(e.crafting_queue or {}) do if c.recipe == "copper-cable" then n = n + c.count * 2 end end
          while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = 1000} end
          e.insert{name = "copper-cable", count = n}
        end
        assert(brought and brought > 0, "the cable never reaches the circuit machine: " .. serpent.line({a, why, e.get_item_count("copper-cable")}))
        if looks > 0 then log("starved_maker: " .. looks .. " looks before what can be had was known") end
        mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
        -- (For the next part: gears that no inserter passes on, for a machine that has its plates by belt and its circuits.)
        s.find_entities_filtered{name = "inserter", position = {0.5, 2.5}, radius = 0.4}[1].destroy()
        cable.set_recipe("iron-gear-wheel") circuit.set_recipe("inserter") circuit.insert{name = "electronic-circuit", count = 20}
        goal.item, goal.recipe, goal.block.recipes = "inserter", "inserter", {"iron-gear-wheel", "inserter"}"#,
    )
    .await?;
    wait_ticks(server, 30).await?;
    case(
        server,
        NAME,
        r#"local goal = storage.t_goal
        local gears = s.find_entities_filtered{name = "assembling-machine-1", position = {0.5, 0.5}, radius = 0.5}[1]
        local arms = s.find_entities_filtered{name = "assembling-machine-1", position = {0.5, 4.5}, radius = 0.5}[1]
        gears.get_output_inventory().insert{name = "iron-gear-wheel", count = 3} e.insert{name = "iron-plate", count = 50}
        local function ask(since)
          goal.starved = {[arms.unit_number] = {tick = game.tick - since, finished = arms.products_finished}}
          local a = mod('cells').feed(rec, mod('autopilot_survey').survey(rec), goal, mod('autopilot_helpers').H)
          local put_in, made = 0, 0
          for _, st in ipairs(a and a.args.steps or {}) do if st.action == "insert" and st.item == "iron-gear-wheel" then put_in = put_in + st.count end end
          for _, c in ipairs(e.crafting_queue or {}) do if c.recipe == "iron-gear-wheel" then made = made + c.count end end
          return put_in, made
        end
        local put_in, made = ask(60)
        assert(put_in == 3 and made == 0, "a machine only just short is given what its maker holds: " .. put_in .. ", " .. made)
        put_in, made = ask(3600)
        assert(put_in == 3 and made >= 10, "one short for a while, its maker full at three gears: the rest is made from the plates carried: " .. put_in .. ", " .. made)
        rec.auto, rec.built, storage.goals, storage.t_goal = storage.t_was, storage.t_built, {}, nil
        mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()"#,
    )
    .await
}

/// Two brick furnaces and one of them with an inserter into the wall assembler: what the other holds is carried there, a batch at a
/// time (it stood full for good, and the walls came at one furnace's rate).
pub(super) async fn spare_maker(server: &Server) -> R<()> {
    const NAME: &str = "spare_maker";
    if !super::wanted(NAME) {
        return Ok(());
    }
    modl(
        server,
        &format!(
            "{HEAD} {}",
            r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil rec.defense = {kit_on = false} e.clear_items_inside() e.teleport({-8, 0})
        storage.t_was, storage.t_built = rec.auto, rec.built
        rec.auto, rec.built, storage.goals = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}, {}
        local function own(n, x, y) local m = put(n, x, y) rec.built[m.unit_number] = m return m end
        put("small-electric-pole", 2.5, 8.5) put("electric-energy-interface", 5, 8)
        own("stone-furnace", 1, 1) own("stone-furnace", 1, 5)
        f.recipes["stone-wall"].enabled = true
        own("assembling-machine-1", 0.5, 8.5).set_recipe("stone-wall")
        s.create_entity{name = "inserter", position = {0.5, 6.5}, direction = defines.direction.north, force = f}
        local kit = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest", long = "long-handed-inserter"}
        storage.t_goal = {id = "g1", kind = "automate", item = "stone-wall", recipe = "stone-wall", rate = 5, surface = s.name,
          origin = "PLAYER", status = "ACTIVE", made = 0, units = {}, samples = {}, tasks = {}, kit = kit,
          block = {placed = true, kit = kit, m = {1, 0, 0, 1}, cells = {{x = 0.5, y = 0.5}, {x = 0.5, y = 4.5}, {x = 0.5, y = 8.5}},
            machines = {"stone-furnace", "stone-furnace", "assembling-machine-1"}, recipes = {"stone-brick", "stone-brick", "stone-wall"}, outputs = {}}}
        rcon.print('')"#
        ),
    )
    .await?;
    wait_ticks(server, 30).await?;
    case(
        server,
        NAME,
        r#"local goal = storage.t_goal
        local spare = s.find_entities_filtered{name = "stone-furnace", position = {1, 1}, radius = 0.5}[1]
        local function ask()
          local a, why = mod('cells').feed(rec, mod('autopilot_survey').survey(rec), goal, mod('autopilot_helpers').H)
          why = why and mod('words.init').say(why)
          local taken, put_in = 0, 0
          for _, st in ipairs(a and a.args.steps or {}) do
            if st.item == "stone-brick" and st.action == "take" then taken = taken + st.count end
            if st.item == "stone-brick" and st.action == "insert" then put_in = put_in + st.count end
          end
          return taken, put_in, serpent.line({a, why})
        end
        spare.get_output_inventory().insert{name = "stone-brick", count = 10}
        local taken, put_in, said = ask()
        assert(taken == 0 and put_in == 0, "a trip for a few bricks: " .. said)
        spare.get_output_inventory().insert{name = "stone-brick", count = 50}
        -- (A chest of the engineer's holds more: what the slot has room for beyond the furnace's bricks isn't fetched from it.)
        local chest = put("wooden-chest", -3.5, 8.5) rec.built[chest.unit_number] = chest
        chest.insert{name = "stone-brick", count = 100}
        taken, put_in, said = ask()
        assert(taken == 60 and put_in == 60, "what the other furnace holds, no less and no more: " .. taken .. ", " .. put_in .. " " .. said)
        rec.auto, rec.built, storage.goals, storage.t_goal = storage.t_was, storage.t_built, {}, nil
        mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()"#,
    )
    .await
}

/// One ask of keep-busy's general route: where it stands.
const GENERAL: &str = "local A = mod('autopilot') A.general(rec, A.survey(rec)) local r = mod('milestones').record_of(0, s) \
    local asked = 0 for _, x in ipairs(storage.events or {}) do if x.kind == 'keep_busy_needs_owner' then asked = asked + 1 end end \
    local said = tostring(r.state) .. ': ' .. tostring(r.reason) ";

async fn stands(server: &Server, state: &str) -> R<()> {
    server
        .until("keep-busy with nothing to do", 60.0, async || {
            let out = modl(server, &format!("{HEAD}{GENERAL} rcon.print(said)")).await?;
            Ok(out.trim().starts_with(state).then_some(()))
        })
        .await
}

/// What keep-busy says it waits for is true of why it set it aside: a goal the owner cancelled waits for the owner (it was
/// "trying again soon" for good), only what is really tried again says so, with when, and what needs none of it goes on.
pub(super) async fn set_aside(server: &Server) -> R<()> {
    if !super::wanted("set_aside") {
        return Ok(());
    }
    case(
        server,
        "set_aside",
        r#"mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
        storage.goals, storage.milestones, storage.events = {}, nil, {}
        rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}
        for _, t in pairs(f.technologies) do if not t.researched then t.enabled = false end end
        f.research_queue = {} f.technologies.toolbelt.researched = false mod('milestones').research_changed(f)
        local red = G.add(rec, "automation-science-pack", 5, "PLAYER") red.status = "COMPLETE"
        local g = G.add(rec, "logistic-science-pack", 5, "PLAYER")
        mod('tools').run(0, "goal", {action = "cancel", id = g.id})"#,
    )
    .await?;
    stands(server, "needs_owner").await?;
    case(
        server,
        "set_aside",
        &[GENERAL, r#"A.general(rec, A.survey(rec))
        assert(said:find("say if you want the goal for logistic-science-pack again", 1, true) and not said:find("again soon", 1, true), said)
        A.general(rec, A.survey(rec))
        local n = 0 for _, x in ipairs(storage.events) do if x.kind == 'keep_busy_needs_owner' then n = n + 1 end end
        assert(n == 1, "asked " .. n .. " times: " .. said)
        local MS = mod('milestones')
        MS.skip_for(rec, "trigger:oil-processing", "crude-oil can't be mined by hand (oil-processing)", true)
        A.general(rec, A.survey(rec)) r = MS.record_of(0, s)
        assert(r.state == "needs_owner" and r.reason:find("by myself: crude-oil", 1, true), r.state .. ": " .. r.reason)
        MS.skip_for(rec, "research:steel-axe", "nothing to do for it for a while")
        A.general(rec, A.survey(rec)) r = MS.record_of(0, s)
        assert(r.state == "waiting" and r.reason:find("trying research steel-axe again in about 5 min", 1, true)
          and r.reason:find("logistic-science-pack", 1, true), r.state .. ": " .. r.reason)
        -- (The owner's queued research needs the pack nothing makes: only the owner can move it.)
        f.technologies.logistics.researched = false f.research_queue = {"toolbelt"}
        local _, _, _, code, _, owner = A.carry_out(rec, A.survey(rec), {kind = "research", tech = "logistics", key = "research:logistics"})
        owner = owner and mod('words.init').say(owner)
        assert(code == "UNDER_WAY" and owner and owner:find("take toolbelt off the research queue", 1, true), tostring(code) .. " " .. tostring(owner))
        -- (What needs red only is taken up all the same.)
        f.research_queue = {} storage.milestones = nil MS.research_changed(f)
        local function own(m) rec.built = rec.built or {} rec.built[m.unit_number] = m end
        own(put("electric-energy-interface", 9, -3)) own(put("substation", 9, 1)) own(put("lab", 4.5, 4.5))
        e.insert{name = "automation-science-pack", count = 20}"#]
        .concat(),
    )
    .await?;
    server
        .until("work that needs no green science", 60.0, async || {
            let out = modl(
                server,
                &format!("{HEAD}{GENERAL} rcon.print(tostring(r.tech) .. ' ' .. said)"),
            )
            .await?;
            Ok(out.trim().starts_with("logistics working").then_some(()))
        })
        .await?;
    case(
        server,
        "set_aside",
        r#"for _, t in pairs(f.technologies) do t.enabled = true end f.research_all_technologies() f.research_queue = {}
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
        storage.goals, storage.milestones, storage.events, rec.auto = {}, nil, {}, nil
        for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end rec.built = {}"#,
    )
    .await
}

/// Technologies waiting on an import all fall back to the first pack nothing makes: one need, asked at one figure (each
/// asked at its own lab time's, and the two threw each other's plan away).
pub(super) async fn one_rate(server: &Server) -> R<()> {
    case(
        server,
        "one_rate",
        r#"storage.goals, storage.milestones = {}, nil rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}
        local A = mod('autopilot') local w, asked, rate, planned = A.survey(rec), {}, A.autonomous_rate, G.planned
        A.autonomous_rate = function(_, _, t) return t and t.research_unit_energy / 60 or 5 end
        G.planned = function(_, item, per) asked[#asked + 1] = item .. ' ' .. per return false end
        local ok, err = pcall(function()
          for _, n in ipairs({'automation', 'rocket-silo'}) do
            A.carry_out(rec, w, {kind = 'import', key = 'import:' .. n, tech = n, needs = {'iron-plate'}, text = n})
          end
        end)
        A.autonomous_rate, G.planned = rate, planned
        assert(ok, tostring(err))
        assert(#asked == 2 and asked[1] == asked[2], 'asked: ' .. table.concat(asked, '; '))"#,
    )
    .await
}

/// A pack the machines standing here make isn't asked for again, whoever put them up and whatever goal was cancelled:
/// held in their output, or made lately. Dry ones don't count, nor the count a machine brought from another recipe, and
/// while the surface is still being looked through nothing is added and nothing asked.
pub(super) async fn made_here(server: &Server) -> R<()> {
    if !super::wanted("made_here") {
        return Ok(());
    }
    const RED: &str = "local P = 'automation-science-pack' local H = mod('knowledge.made_here') \
        local function how() return H.of(s, f, P) end \
        local function reread() storage.find_index = nil end ";
    case(
        server,
        "made_here",
        r#"mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside()
        storage.goals, storage.milestones, storage.events, storage.find_index = {}, nil, {}, nil
        rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}
        f.research_all_technologies() f.research_queue = {}
        f.technologies['logistic-science-pack'].researched = false
        for n, t in pairs(f.technologies) do if not t.researched and n ~= 'logistic-science-pack' then t.enabled = false end end
        mod('milestones').research_changed(f)
        f.get_item_production_statistics(s).clear()
        put("electric-energy-interface", 9, -3) put("substation", 9, 1) put("substation", -3, 12) put("lab", 4.5, 4.5)
        storage.t_red = {}
        for i = 1, 6 do
          local m = put("assembling-machine-2", -18.5 + 4 * i, 10.5)
          m.set_recipe("automation-science-pack")
          m.insert{name = "copper-plate", count = 20} m.insert{name = "iron-gear-wheel", count = 20}
          m.get_output_inventory().insert{name = "automation-science-pack", count = 50}
          storage.t_red[i] = m
        end
        local g = G.add(rec, "automation-science-pack", 5, "PLAYER")
        mod('tools').run(0, "goal", {action = "cancel", id = g.id})"#,
    )
    .await?;
    wait_ticks(server, 300).await?;
    // (The candidates are ranked over several decisions: asked until one is chosen.)
    server
        .until(
            "a technology chosen beside six full machines",
            60.0,
            async || {
                let out = modl(
                    server,
                    &format!("{HEAD}{GENERAL} rcon.print(tostring(r.tech) .. ' ' .. said)"),
                )
                .await?;
                check!(
                    "audit",
                    !out.contains("needs_owner"),
                    "made_here: asked beside six full machines: {out}"
                );
                Ok(out
                    .trim()
                    .starts_with("logistic-science-pack ")
                    .then_some(()))
            },
        )
        .await?;
    case(
        server,
        "made_here",
        &[
            RED,
            GENERAL,
            r#"
        assert(how() == "machines", "six full machines: " .. tostring(how()) .. " " .. storage.t_red[1].status)
        local goals = #G.list(rec.id)
        for _, g in ipairs(G.list(rec.id)) do assert(g.item ~= P or g.status == "CANCELLED", "a goal for it: " .. g.status) end
        -- (Dry: nothing in them, nothing made lately. While the surface is being looked through, neither yes nor no.)
        for _, m in ipairs(storage.t_red) do m.clear_items_inside() end
        storage.events = {}
        local index = mod('knowledge.index') local now = index.NOW index.NOW = 0 reread()
        assert(how() == nil, "while looking: " .. tostring(how()))
        A.general(rec, A.survey(rec)) r = mod('milestones').record_of(0, s)
        assert(r.state == "waiting" and #G.list(rec.id) == goals, tostring(r.state) .. ": " .. tostring(r.reason))
        for _, x in ipairs(storage.events) do assert(x.kind ~= 'keep_busy_needs_owner', "asked while looking") end
        index.NOW = now reread()
        assert(how() == false, "six dry machines: " .. tostring(how()))"#,
        ]
        .concat(),
    )
    .await?;
    stands(server, "needs_owner").await?;
    // (What is produced shows in the ten-minute figure a moment later, once its sample closes.)
    case(
        server,
        "made_here",
        &[
            RED,
            GENERAL,
            r#"assert(said:find("say if you want the goal for automation-science-pack again", 1, true), said)
        f.get_item_production_statistics(s).on_flow(P, 5)"#,
        ]
        .concat(),
    )
    .await?;
    wait_ticks(server, 120).await?;
    case(
        server,
        "made_here",
        &[
            RED,
            r#"assert(how() == "machines", "short for a moment: " .. tostring(how()))
        local red = storage.t_red
        for i = 2, 6 do red[i].destroy() end
        f.get_item_production_statistics(s).clear()
        -- (A machine just switched over brings its old count with it.)
        red[1].set_recipe("iron-gear-wheel") red[1].products_finished = 40 red[1].set_recipe(P)
        assert(red[1].products_finished == 40, "count after the switch: " .. red[1].products_finished)
        assert(how() == false, "switched just now: " .. tostring(how()))
        f.get_item_production_statistics(s).on_flow(P, 5)"#,
        ]
        .concat(),
    )
    .await?;
    wait_ticks(server, 120).await?;
    case(
        server,
        "made_here",
        &[
            RED,
            r#"assert(how() == "machines", "the flow shows: " .. tostring(how()))
        storage.t_red[1].destroy()
        assert(how() == false, "no machine, only the flow: " .. tostring(how()))
        for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        rec.built, rec.auto, storage.goals, storage.milestones, storage.events = {}, nil, {}, nil, {}
        for _, t in pairs(f.technologies) do t.enabled = true end f.research_all_technologies()
        f.get_item_production_statistics(s).clear()"#,
        ]
        .concat(),
    )
    .await
}

/// A goal whose fluid machines nobody can lay is refused, whichever of its recipes is first (one that began with an
/// item's went ACTIVE and built nothing more), and a reason is said once, in a goal and in what keep-busy asks.
pub(super) async fn no_pipes(server: &Server) -> R<()> {
    case(
        server,
        "no_pipes",
        r#"storage.goals, storage.milestones = {}, nil
        for _, t in pairs(f.technologies) do t.enabled = true end f.research_all_technologies()
        local g = G.add(rec, 'production-science-pack', 5, 'PLAYER')
        local first for _, t in ipairs(g.tasks) do if t.kind == 'BUILD' then first = t break end end
        assert(first.executor ~= 'fluid_stage' and first.executor ~= 'fluid_line', 'the first recipe is an item one: ' .. first.target)
        local _, times = tostring(g.reason):gsub('at most 4 are linked', '')
        assert(g.status == 'BLOCKED' and times == 1, g.status .. ': ' .. tostring(g.reason))
        G.cancel(rec.id, g)
        storage.milestones = {[0] = {skip = {['import:a'] = {cant = true, why = 'no packs: x'}, ['import:b'] = {cant = true, why = 'no packs: x'},
          ['import:c'] = {cant = true, why = 'no packs: y'}}}}
        local _, cant = mod('milestones').set_aside(0, {}, game.tick)
        assert(#cant == 2, table.concat(cant, '; '))
        storage.goals, storage.milestones = {}, nil"#,
    )
    .await
}

/// What it was sent for isn't what it makes its armor of: forty-five plates an order took from a chest, then as many keep-busy went for,
/// stay plates; with an enemy near it is alive first.
pub(super) async fn sent_for(server: &Server) -> R<()> {
    const NAME: &str = "sent_for";
    const PLATES: &str = r#"assert(e.get_item_count("iron-plate") == 45 and e.crafting_queue_size == 0 and e.get_item_count("light-armor") == 0,
          e.get_item_count("iron-plate") .. " plates, " .. e.crafting_queue_size .. " crafts, armor " .. e.get_item_count("light-armor")) "#;
    if !super::wanted(NAME) {
        return Ok(());
    }
    let fresh = format!(
        r#"{HEAD} for _, x in pairs(s.find_entities_filtered{{area = {{{{-60, -60}}, {{60, 60}}}}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.last_end, rec.armor_again = nil, nil
        rec.crafts = {{trip = {{coal = {{n = 1, till = 0}}}}}} -- (an old one that is over)
        e.clear_items_inside() e.teleport({{0, 0}}) rec.memory, rec.built = nil, {{}}
        rec.defense = {{kit_on = false}}
        local chest = put("iron-chest", 3, 0) chest.insert{{name = "iron-plate", count = 45}} rec.built[chest.unit_number] = chest "#
    );
    for start in [
        r#"mod('jobs').start(rec, "take", {x = 3, y = 0, item = "iron-plate", count = 45})"#,
        r#"rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}
        rec.built = {} mod('memory').set_place(rec, "yard", {x = 0, y = 0}, s.name, nil, 30) rec.given_view = nil
        local AP = mod('autopilot') local a, why = AP.get_items(rec, AP.survey(rec), {{"iron-plate", 45}}, "x") assert(a, why)
        mod('jobs').start(rec, a.kind, a.args, {label = "x"})"#,
    ] {
        modl(server, &format!("{fresh} {start} rcon.print('')")).await?;
        wait_ticks(server, 240).await?;
        case(server, NAME, PLATES).await?;
    }
    // What each is sent for is its own: a smaller gathering beside it (three plates for an inserter) and its end leave a goal's as it is,
    // and a goal that feeds its machines neither renews nor counts down what an order took.
    case(
        server,
        NAME,
        r#"local C = mod('crafts') local function gather(who, n, action) C.for_builds(function() return action end)(rec, nil, {{"iron-plate", n}}, who) end
        local function kept(n, when) local k = 45 - C.free(rec, "iron-plate", "kit") assert(k == n, when .. ": " .. k .. " kept, not " .. n .. " " .. serpent.line(C.trip(rec))) end
        rec.crafts = nil gather("gear machines", 40, {}) gather("inserter", 3, {}) gather("inserter", 3) kept(40, "the larger")
        C.feeds(rec, "gear machines", "iron-plate", 35) kept(5, "what is not in the machines yet")
        C.took(rec, {["iron-plate"] = 20}) kept(25, "the order's beside it")
        local till = C.trip(rec).order["iron-plate"].till C.feeds(rec, "gear machines", "iron-plate", 5)
        kept(23, "the goal's is in the machines, the order's and the inserter's are left") assert(C.trip(rec).order["iron-plate"].till == till, "renewed by a goal")
        -- (The gun's five are of whatever it fires: two of a kind that can't be made here don't hide that three are missing.)
        C.took(rec, {["iron-plate"] = 45}) local guns, slot = e.get_inventory(defines.inventory.character_guns), e.get_inventory(defines.inventory.character_ammo)[1]
        guns.clear() slot.clear() guns[1].set_stack{name = "pistol"} slot.set_stack{name = "piercing-rounds-magazine", count = 2}
        assert(C.gun_short(rec, "firearm-magazine") == 3 and C.spare(rec, "firearm-magazine", 3) == 3, "short of " .. C.gun_short(rec, "firearm-magazine"))
        slot.set_stack{name = "piercing-rounds-magazine", count = 5} assert(C.gun_short(rec, "firearm-magazine") == 0 and C.spare(rec, "firearm-magazine", 3) == 0, "it has its five")
        slot.clear() guns.clear() rec.crafts = nil"#,
    )
    .await?;
    modl(
        server,
        &format!("{HEAD} rec.armor_again = nil storage.t_worm = s.create_entity{{name = 'small-worm-turret', position = {{40, 0}}, force = 'enemy'}} rcon.print('')"),
    )
    .await?;
    wait_ticks(server, 60).await?;
    case(
        server,
        NAME,
        r#"storage.t_worm.destroy() storage.t_worm = nil
        assert(e.get_item_count("iron-plate") == 5, "with an enemy near the armor is made: " .. e.get_item_count("iron-plate") .. " plates")
        mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts, rec.defense = nil, nil e.clear_items_inside()"#,
    )
    .await
}

/// A goal is blocked with the bill of what can't be had until it stood whole once: a column half built is, a finished one isn't,
/// nor an outpost with drills or a farm with something standing. A farm with only its site chosen is.
pub(super) async fn what_stands(server: &Server) -> R<()> {
    case(
        server,
        "what_stands",
        r#"mod('jobs').stop(rec) e.clear_items_inside()
        local G, C, D = mod('goals'), mod('cells'), mod('autopilot_decide')
        local was = {C.decide, G.hurt, G.runnable, G.can_have, G.block_bill, G.parts_left, G.note_waiting, rec.auto, rec.starter}
        local ok, err = pcall(function()
          rec.auto, rec.starter = {fails = {}, skip = {}, skipped = {}}, nil
          local goal, blocked
          G.hurt = function() return {} end G.runnable = function() return {goal} end G.can_have = function() return false end
          G.parts_left = function() return nil end G.note_waiting = function() end G.block_bill = function() blocked = true end
          C.decide = function(r) r.unmade = {tick = game.tick, text = "probe", bill = {["iron-gear-wheel"] = 5}} return nil, "needs probe" end
          local function asked(g) goal, blocked = g, false D.decide(rec, mod('autopilot').survey(rec), false) return blocked end
          local function g(more) local out = {id = "g1", item = "iron-plate", status = "ACTIVE", origin = "PLAYER", surface = s.name, parts = {}}
            for k, v in pairs(more) do out[k] = v end return out end
          local one = {{name = "assembling-machine-1", unit = 1}}
          assert(asked(g({})), "a goal with nothing of it standing isn't blocked")
          assert(asked(g({parts = one, block = {}})), "a column half built waits for ever")
          assert(not asked(g({parts = one, block = {placed = true}})), "a column that stood is blocked over a part")
          assert(not asked(g({outpost = {drills_built = 1}})), "an outpost with drills is blocked")
          assert(not asked(g({parts = one, farm = {site = {}}})), "a farm with its tower is blocked")
          assert(asked(g({farm = {site = {}}})), "a farm with only its site waits as if something stood")
        end)
        C.decide, G.hurt, G.runnable, G.can_have, G.block_bill, G.parts_left, G.note_waiting, rec.auto, rec.starter = table.unpack(was, 1, 9)
        rec.unmade = nil
        assert(ok, err)"#,
    )
    .await
}
