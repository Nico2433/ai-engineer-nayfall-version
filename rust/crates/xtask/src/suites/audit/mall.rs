//! The audit's cases of the mall: it chooses its parts like every goal, and a wait on them is said.
use super::{HEAD, case, wanted};
use crate::R;
use crate::case::skip;
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};

/// No wood anywhere, an empty pack and power about.
const MALL_GROUND: &str = r#"storage.goals, storage.sources_seen, rec.job = {}, nil, nil
    for _, o in ipairs(s.find_entities_filtered{type = {'resource', 'tree'}}) do o.destroy() end
    e.clear_items_inside() e.teleport({0, 0})
    local eei = put('electric-energy-interface', 8, 8) eei.power_production, eei.electric_buffer_size = 1000000, 100000000
    for x = -16, 16, 6 do for y = -16, 16, 6 do if not (x == 8 and y == 8) then put('medium-electric-pole', x + 0.5, y + 0.5) end end end
    "#;

/// The same with iron chests and medium poles in the pack, and a mall asked for.
const MALL: &str = r#"for name, n in pairs({['iron-chest'] = 20, ['medium-electric-pole'] = 20, ['iron-plate'] = 400, ['copper-plate'] = 200}) do e.insert{name = name, count = n} end
    G.add_mall(rec, 'PLAYER') local g = storage.goals[rec.id].list[1]
    "#;

/// The finished parts, more of each than the mall takes.
const BRING_PARTS: &str = "for name, n in pairs(g.blockers[1].bill) do rec.entity.insert{name = name, count = 2 * n + 5} end \
    rec.entity.insert{name = 'wooden-chest', count = 60} storage.goals[rec.id].replan_at = 0";

/// Half of each part said, and what the other half is made of.
const BRING_HALF: &str = "for name, n in pairs(g.blockers[1].bill) do local h = math.floor(n / 2) if h > 0 then rec.entity.insert{name = name, count = h} end \
    local r = f.recipes[name] for _, i in ipairs(r.ingredients) do rec.entity.insert{name = i.name, count = i.amount * math.ceil((n - h) / r.products[1].amount)} end end \
    storage.goals[rec.id].replan_at = 0";

/// A goal waiting on a bill, made by hand (nothing runs it): what `crafts.spare` then leaves the kit. Each line its own command (the
/// bill is looked at once a tick).
const BILL: &str = r#"local crafts = mod('crew.crafts') rec.crafts, rec.defense = nil, {kit_on = false} e.clear_items_inside()
    for _, r in ipairs({'electronic-circuit', 'inserter', 'long-handed-inserter', 'repair-pack'}) do f.recipes[r].enabled = true end
    local function goal(t) storage.goals = {[rec.id] = {next = 2, replan_at = 1e12, list = {t}}} t.id, t.item, t.kind, t.surface, t.trace, t.tasks = 'g1', 'inserter', 'automate', s.name, {}, {} end
    local function held(list) for n, c in pairs(list) do e.insert{name = n, count = c} end end
    local function spare(n) return crafts.spare(rec, n, 1) end
    local function done() storage.goals = {} e.clear_items_inside() end
    local function blocked(bill) return {status = 'BLOCKED', blockers = {{code = 'NO_INGREDIENT', bill = bill}}} end
    local MAKINGS = {['iron-gear-wheel'] = 3, ['electronic-circuit'] = 3, ['iron-plate'] = 3}
"#;
/// The kit's own pass, all of it now, with the pack holding exactly what a blocked goal's bill is made of: it wants repair packs, which
/// take those gears and circuits (two sets of them: the kit crafts only what it could make twice, `surplus_ok`).
const KIT_PASS: &str = "goal(blocked({inserter = 6})) held(MAKINGS) held(MAKINGS) rec.job = nil rec.defense = {kit_on = true, kit_next = 0} \
    local kit = mod('defense').kit kit.tick(rec, e) assert(rec.defense.kit_run, 'no pass of the kit') \
    for _ = 1, 100 do if not rec.defense.kit_run then break end rec.defense.kit_run.tick = -1 kit.step_all() end \
    local short = mod('handcraft').expand(e, {{'inserter', 6}}).raw \
    assert(not next(short), 'the goal cannot build its bill: short ' .. serpent.line(short) .. ', the kit crafting ' .. serpent.line(e.crafting_queue)) \
    done()";

/// A trip that picks up what it then puts in: a queued craft is refused only what has to come out of the pack.
const TRIP_BRINGS: &str = "held({['iron-gear-wheel'] = 1, ['electronic-circuit'] = 1, ['iron-plate'] = 1}) \
    local function gears(x) local m = put('assembling-machine-2', e.position.x + x, e.position.y) m.set_recipe('iron-gear-wheel') return m end \
    local from, to = gears(4), gears(8) local made = from.get_output_inventory() \
    local take = {action = 'take', x = from.position.x, y = from.position.y} \
    local some = {action = 'take', x = from.position.x, y = from.position.y, item = 'iron-gear-wheel', count = 5} \
    local function give(item, n) return {action = 'insert', item = item, count = n, x = to.position.x, y = to.position.y} end \
    local gear, plate = give('iron-gear-wheel', 5), give('iron-plate', 1) \
    local function order(steps, current) rec.job = {kind = 'steps', describe = 'trip', index = current and 1 or 0, current = current, steps = steps} \
        return crafts.order(rec, {recipe = 'inserter', count = 1, by = 'autopilot'}) end \
    local function undo() while e.crafting_queue_size > 0 do e.cancel_crafting{index = 1, count = e.crafting_queue[1].count} end rec.crafts = nil e.clear_items_inside() end \
    assert(not order({take, gear}), 'the gear to go in was spent, though the take finds nothing') \
    made.insert{name = 'iron-gear-wheel', count = 2} \
    assert(not order({some, gear}), 'a take was counted for more than the machine has') \
    made.insert{name = 'iron-gear-wheel', count = 3} \
    assert(not order({gear, take}), 'the gear to go in before the take was spent') \
    assert(not order({take, gear, plate}), 'the plate to go in, which nothing brings, was spent') \
    local ten = give('iron-gear-wheel', 10) \
    assert(not order({some, some, ten}) and not order({take, take, ten}) and not order({some, take, ten}), 'two takes from one machine counted what it holds twice') \
    assert(order({take, gear}, {kind = 'take', target = from}), 'refused, though the trip is picking its gears up') \
    undo() held({['iron-gear-wheel'] = 1, ['electronic-circuit'] = 1, ['iron-plate'] = 1}) \
    assert(order({some, gear}), 'refused, though the trip picks its gears up itself') \
    rec.job = nil undo() from.destroy() to.destroy() done()";

/// A build's queued craft that can't start when its turn comes: its hold on the makings stands until the build asks again.
const DROP_HOLDS: &str = "held({['iron-plate'] = 4}) \
    rec.crafts = {build = {key = 'inserter', till = game.tick + 3600, done = true, list = {{'inserter', 1}}, items = {['iron-plate'] = 4}}, \
        list = {{id = 1, recipe = 'inserter', item = 'inserter', count = 1, by = 'autopilot', build = true}}} \
    crafts.tick(rec) assert(not crafts.busy(rec), 'the inserter started') \
    assert(spare('firearm-magazine') == 0, 'the kit took the plates of a craft that never came') \
    rec.crafts = nil done()";

const BILLS: [&str; 6] = [
    "goal(blocked({inserter = 3})) held(MAKINGS) assert(spare('repair-pack') == 0, 'the kit took the makings of a bill that is covered') done()",
    "goal(blocked({inserter = 3})) held({['iron-gear-wheel'] = 3, ['electronic-circuit'] = 3}) assert(spare('repair-pack') == 1, 'a bill not covered held something') done()",
    "local g = blocked({inserter = 3}) g.status = 'PAUSED' goal(g) held(MAKINGS) assert(spare('repair-pack') == 1, 'a paused goal held something') done()",
    "goal(blocked({inserter = 3})) held({inserter = 3, ['iron-gear-wheel'] = 1, ['iron-plate'] = 1}) assert(spare('long-handed-inserter') == 0, 'the kit took a part of the bill') done()",
    "goal({status = 'ACTIVE', bill = {inserter = 3}}) held(MAKINGS) assert(spare('repair-pack') == 0, 'taken up again, not yet building: taken') done()",
    "local g = blocked({inserter = 3}) goal(g) G.blocked(g, {{code = 'NO_PLACEMENT', text = 'no room'}}) held(MAKINGS) assert(spare('repair-pack') == 1, 'a reason with no bill held something') done()",
];

/// Parts nothing here gives.
const VANILLA_PARTS: &str = "g.kit = {chest = 'wooden-chest', inserter = 'inserter', long = 'long-handed-inserter', pole = 'small-electric-pole'}";

/// What the goal `g` says to bring is brought, and it is looked at at once.
const BRING: &str = "for name, n in pairs(g.blockers[1].bill) do rec.entity.insert{name = name, count = n} end storage.goals[rec.id].replan_at = 0";

/// `goal resume` of the goal `g`.
const RESUME: &str = "mod('tools').run(0, 'goal', {action = 'resume', id = g.id})";

/// What a mall case leaves behind, taken away.
const CLEAR: &str = r#"game.speed = 1 local T = mod('tools')
    pcall(T.run, 0, 'stop', {crafting = true}) pcall(T.run, 0, 'queue', {action = 'clear'})
    for _, o in ipairs(s.find_entities_filtered{force = f, area = {{-64, -64}, {64, 64}}}) do if o ~= e then o.destroy() end end
    e.clear_items_inside() rec.crafts, rec.unmade, rec.placed = nil, nil, nil storage.goals, storage.sources_seen = {}, nil "#;

/// Waits until `cond` holds of the first goal `g`, however long the ticks take.
async fn until(server: &Server, name: &str, cond: &str) -> R<()> {
    let mut last = String::new();
    let waited = server
        .until(name, 600.0, async || {
            last = modl(
                server,
                &format!("{HEAD} local g = storage.goals[rec.id].list[1] rcon.print(({cond}) and 'yes' or serpent.line({{g.status, g.reason, left = G.parts_left(rec, g), pack = rec.entity.get_main_inventory().get_contents()}}, {{comment = false}}))"),
            )
            .await?;
            Ok((last.trim() == "yes").then_some(()))
        })
        .await;
    waited.map_err(|why| format!("[audit] {name}: {why}: not {cond}: {last}"))
}

pub(super) async fn cases(server: &Server) -> R<()> {
    let run = async |lua: String| modl(server, &format!("{HEAD}{lua}")).await;

    // The mall chooses its parts as every goal does, and no module's own table goes into the save.
    if wanted("mall_kit") {
        run(format!("{MALL_GROUND} {MALL} rcon.print(1)")).await?;
        wait_ticks(server, 5400).await?;
        case(
            server,
            "mall_kit",
            r#"local g = storage.goals[rec.id].list[1]
            local VANILLA = mod('goal_kit').VANILLA
            assert(g.kit, 'no kit')
            local asked = G.cell_kit(f, true, mod('reach').context(f, s, {x = 0, y = 0}), nil, function(n) return e.get_item_count(n) > 0 end)
            assert(serpent.line(g.kit) == serpent.line(asked), serpent.line(g.kit) .. ' not ' .. serpent.line(asked))
            assert(g.block, 'no block: ' .. serpent.line({g.status, g.reason, g.waiting}))
            assert(not rawequal(g.kit, VANILLA) and not rawequal(g.block.kit, VANILLA), "the module's table is saved")"#,
        )
        .await?;
        run(format!("{CLEAR} rcon.print(1)")).await?;
    }

    // Where no tree grows (Fulgora), with iron chests and medium poles held, it takes those and waits for no wood.
    if wanted("mall_fulgora") {
        if !std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1") {
            skip("mall_fulgora", "needs TEST_SPACE_AGE=1");
        } else {
            case(
                server,
                "mall_fulgora",
                r#"local fulgora = game.planets.fulgora.create_surface()
                fulgora.request_to_generate_chunks({0, 0}, 4) fulgora.force_generate_chunk_requests()
                local was = e.position
                storage.goals, storage.sources_seen = {}, nil e.clear_items_inside()
                assert(e.teleport({0, 0}, fulgora), 'not there')
                for name, n in pairs({['iron-chest'] = 20, ['medium-electric-pole'] = 20}) do e.insert{name = name, count = n} end
                local ok, g = pcall(G.add_mall, rec, 'PLAYER')
                e.teleport(was, s) e.clear_items_inside() storage.goals, storage.sources_seen = {}, nil
                assert(ok, type(g) == 'table' and g.message or tostring(g))
                assert(g.kit and g.kit.chest == 'iron-chest' and g.kit.pole == 'medium-electric-pole', serpent.line(g.kit))"#,
            )
            .await?;
        }
    }

    // An old version's mall, stuck for wood where none grows (`old_plan`, marked at migration): it chooses its parts anew.
    if wanted("mall_oldplan") {
        if !std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1") {
            skip("mall_oldplan", "needs TEST_SPACE_AGE=1");
        } else {
            // Twice: the new plan goes ahead, or waits itself (made to, here) and is what the goal keeps even so.
            for waits in [false, true] {
                run(r#"local fulgora = game.planets.fulgora.create_surface()
                fulgora.request_to_generate_chunks({0, 0}, 4) fulgora.force_generate_chunk_requests()
                storage.goals, storage.sources_seen, rec.job = {}, nil, nil e.clear_items_inside()
                storage.was_at = {e.position.x, e.position.y}
                assert(e.teleport({0, 0}, fulgora), 'not there')
                for name, n in pairs({['iron-chest'] = 20, ['medium-electric-pole'] = 20}) do e.insert{name = name, count = n} end
                local g = G.add_mall(rec, 'PLAYER')
                g.kit = {chest = 'wooden-chest', inserter = 'inserter', long = 'long-handed-inserter', pole = 'small-electric-pole'}
                rec.unlock_short = {bill = {['wooden-chest'] = 9}, tick = game.tick}
                G.block(rec, g, 'NO_INGREDIENT', 'waits for wood')
                storage.goals[rec.id].replan_at = 0 game.speed = 10 rcon.print(1)"#.into()).await?;
                wait_ticks(server, 3600).await?;
                // (In one command: the pass runs as soon as the mark is set.)
                let forced = if waits {
                    "local real = G.add_mall G.add_mall = function(...) G.add_mall = real local g, had = real(...) rec.unlock_short = {{bill = {{['iron-chest'] = 99}}, tick = game.tick}} G.block(rec, g, 'NO_INGREDIENT', 'the case') return g, had end"
                } else {
                    ""
                };
                case(
                server,
                "mall_oldplan",
                &format!(
                    r#"local g = storage.goals[rec.id].list[1]
                    assert(g.status == 'BLOCKED' and g.kit.chest == 'wooden-chest', 'not the stuck mall: ' .. g.status .. ' ' .. g.kit.chest)
                    {forced} g.old_plan = true storage.goals[rec.id].replan_at = 0"#
                ),
            )
            .await?;
                // (A wait for parts that can't be had isn't planned again by itself: what it has then is what stays.)
                let came = if waits {
                    "g.reason and g.reason:find('the case', 1, true) ~= nil"
                } else {
                    "g.kit.chest == 'iron-chest' and not g.old_plan"
                };
                until(server, "mall_oldplan", came).await?;
                if waits {
                    case(server, "mall_oldplan", "local g = storage.goals[rec.id].list[1] assert(g.status == 'BLOCKED' and g.kit.chest == 'iron-chest' and not g.old_plan, 'kept the old plan: ' .. serpent.line({g.status, g.kit.chest, g.old_plan}))").await?;
                }
                run(format!("{CLEAR} e.teleport(storage.was_at, game.surfaces[1]) storage.was_at = nil rcon.print(1)")).await?;
            }
        }
    }

    // A part nothing here gives is a wait that is said, the goal blocked on it; with what it was told to bring, the plan it was
    // billed by goes on (a new one could take one pole more).
    if wanted("mall_wait") {
        run(format!(
            "{MALL_GROUND} {MALL} {VANILLA_PARTS} game.speed = 10 rcon.print(1)"
        ))
        .await?;
        until(server, "mall_wait", "g.status == 'BLOCKED'").await?;
        case(
            server,
            "mall_wait",
            &format!("local g = storage.goals[rec.id].list[1] assert(g.reason:find('wood', 1, true), g.reason) g.block.marked = true {BRING}"),
        )
        .await?;
        until(server, "mall_wait", "g.status ~= 'BLOCKED'").await?;
        case(
            server,
            "mall_wait",
            r#"local g = storage.goals[rec.id].list[1]
            assert(g.block and g.block.marked, 'planned anew, not the plan it was billed by')"#,
        )
        .await?;
        run(format!("{CLEAR} rcon.print(1)")).await?;
    }

    // The ground of the billed plan taken meanwhile: it is planned anew.
    if wanted("mall_ground") {
        run(format!(
            "{MALL_GROUND} {MALL} {VANILLA_PARTS} game.speed = 10 rcon.print(1)"
        ))
        .await?;
        until(server, "mall_ground", "g.status == 'BLOCKED'").await?;
        case(
            server,
            "mall_ground",
            &format!("local g = storage.goals[rec.id].list[1] g.block.marked = true local p = G.machine_pos(g.block, 1) put('stone-furnace', p.x, p.y) {BRING}"),
        )
        .await?;
        until(server, "mall_ground", "not (g.block and g.block.marked)").await?;
        run(format!("{CLEAR} rcon.print(1)")).await?;
    }

    if wanted("bill_held") {
        for line in BILLS {
            wait_ticks(server, 2).await?;
            case(server, "bill_held", &format!("{BILL} {line}")).await?;
        }
    }

    for (name, scene) in [("trip_brings", TRIP_BRINGS), ("drop_holds", DROP_HOLDS)] {
        if wanted(name) {
            wait_ticks(server, 2).await?;
            case(server, name, &format!("{BILL} {scene}")).await?;
        }
    }

    if wanted("mall_bill") {
        case(server, "mall_bill", &format!("{BILL} {KIT_PASS}")).await?;
    }

    // Part of what a stopped goal asks for is brought, not all: what it still says to bring is what is still short.
    if wanted("bill_stale") {
        case(server, "bill_stale", &format!("{BILL} f.recipes.inserter.enabled = false goal({{status = 'ACTIVE'}}) local g = storage.goals[rec.id].list[1] mod('goals').block_bill(rec, g, 'needs inserter', {{inserter = 6}}) assert(g.reason:find('6 inserter', 1, true), g.reason) e.insert{{name = 'inserter', count = 4}} storage.goals[rec.id].replan_at = 0")).await?;
        wait_ticks(server, 90).await?;
        case(server, "bill_stale", "local g = storage.goals[rec.id].list[1] assert(g.status == 'BLOCKED' and g.reason:find('(2 inserter)', 1, true) and g.reason:find('NO_INGREDIENT: needs inserter; bring', 1, true) == 1, g.status .. ' ' .. tostring(g.reason)) storage.goals = {} e.clear_items_inside() f.recipes.inserter.enabled = true").await?;
    }

    // It dies with machines of the mall standing and its things are lost: brought the parts, it finishes that mall where it
    // stands (it built a whole second one beside it).
    // Brought exactly what it says, the finished parts and more (not the list's: any of them), or half of them and the makings of the rest.
    for (brought, bring) in [
        ("bill", BRING),
        ("parts", BRING_PARTS),
        ("half", BRING_HALF),
        // The same, said with `goal resume`: first with nothing brought.
        ("resume", BRING_PARTS),
        // A column half up is billed and finished like the mall.
        ("column", BRING_PARTS),
    ] {
        if !wanted("mall_midway") {
            break;
        }
        println!("mall_midway: {brought}");
        let asked = if brought == "column" {
            "G.add(rec, 'iron-gear-wheel', 240, 'PLAYER')"
        } else {
            "G.add_mall(rec, 'PLAYER')"
        };
        run(format!(
            "{MALL_GROUND} for name, n in pairs({{['iron-plate'] = 800, ['copper-plate'] = 400, ['iron-gear-wheel'] = 200, ['electronic-circuit'] = 200, \
             ['assembling-machine-3'] = 30, inserter = 60, ['long-handed-inserter'] = 20, ['wooden-chest'] = 20, ['transport-belt'] = 100, pipe = 50, \
             ['small-electric-pole'] = 40}}) do e.insert{{name = name, count = n}} end {asked} rcon.print(1)"
        ))
        .await?;
        until(
            server,
            "mall_midway",
            "g.block and not g.block.placed and mod('parts').stands(g)",
        )
        .await?;
        case(
            server,
            "mall_midway",
            r#"local g = storage.goals[rec.id].list[1]
            g.block.marked = true
            e.die()
            for _, x in pairs(s.find_entities_filtered{type = 'character-corpse'}) do x.destroy() end
            mod('engineer_body').respawn({index = 1, name = 'P', connected = true, valid = true, surface = s, force = f, color = {1, 1, 1}}, rec)
            rec.entity.clear_items_inside() rec.entity.insert{name = 'iron-plate', count = 400} rec.entity.insert{name = 'copper-plate', count = 200}
            game.speed = 10"#,
        )
        .await?;
        until(server, "mall_midway", "g.status == 'BLOCKED'").await?;
        let mut said = String::new();
        if brought == "resume" {
            case(
                server,
                "mall_midway",
                &format!("local g = storage.goals[rec.id].list[1] {RESUME} assert(g.status == 'ACTIVE', 'not gone on with: ' .. g.status)"),
            )
            .await?;
            until(server, "mall_midway", "g.status == 'BLOCKED'").await?;
            said = RESUME.into();
        }
        case(
            server,
            "mall_midway",
            &format!("local g = storage.goals[rec.id].list[1] {bring} {said}"),
        )
        .await?;
        until(
            server,
            "mall_midway",
            "g.status ~= 'BLOCKED' and g.block and g.block.placed",
        )
        .await?;
        case(
            server,
            "mall_midway",
            r#"local g = storage.goals[rec.id].list[1]
            assert(g.block.marked, 'another mall was planned')
            local a, out = g.block.area, 0
            for _, m in pairs(s.find_entities_filtered{type = 'assembling-machine', force = f}) do
              local p = m.position
              if p.x < a.left_top.x or p.x > a.right_bottom.x or p.y < a.left_top.y or p.y > a.right_bottom.y then out = out + 1 end
            end
            assert(out == 0, out .. ' machines left outside the mall')"#,
        )
        .await?;
        run(format!("{CLEAR} rcon.print(1)")).await?;
    }

    // Stop holds a blocked goal: what it waits for brought, nothing is done until it is resumed. Resumed with nothing brought, it says what
    // is short now.
    if wanted("mall_stop") {
        run(format!(
            "{MALL_GROUND} {MALL} {VANILLA_PARTS} game.speed = 10 rcon.print(1)"
        ))
        .await?;
        until(server, "mall_stop", "g.status == 'BLOCKED'").await?;
        case(
            server,
            "mall_stop",
            &format!(
                r#"local g = storage.goals[rec.id].list[1] g.block.marked, g.reason = true, g.reason:gsub('%([^()]*%)$', '(999 old-part)')
                {RESUME}
                assert(g.status == 'BLOCKED' and g.reason:find('wooden-chest', 1, true) and not g.reason:find('old-part', 1, true), 'resumed with nothing: ' .. serpent.line({{g.status, g.reason}}))
                mod('jobs').stop(rec) G.pause_all(rec)
                assert(g.status == 'PAUSED' and g.reason:find('wood', 1, true) and g.blockers, 'stop: ' .. serpent.line({{g.status, g.reason}}))
                {BRING} storage.stopped_at = {{e.position.x, e.position.y}}"#
            ),
        )
        .await?;
        wait_ticks(server, 37000).await?;
        case(
            server,
            "mall_stop",
            &format!(
                r#"local g = storage.goals[rec.id].list[1]
                assert(g.status == 'PAUSED' and not rec.job and not mod('parts').stands(g), 'it went on after stop: ' .. serpent.line({{g.status, rec.job and rec.job.describe}}))
                assert(e.position.x == storage.stopped_at[1] and e.position.y == storage.stopped_at[2], 'it walked')
                storage.stopped_at = nil
                {RESUME}
                assert(g.status == 'ACTIVE', 'not resumed: ' .. serpent.line({{g.status, g.reason}}))"#
            ),
        )
        .await?;
        until(server, "mall_stop", "g.block and g.block.placed").await?;
        // Its jobs kept failing, then stop: the retry time passes and it stays stopped. Keep-busy's own comes back as it was.
        case(
            server,
            "mall_stop",
            r#"local g = storage.goals[rec.id].list[1]
            assert(g.block.marked, 'another mall was planned')
            G.block(rec, g, 'EXECUTOR_ERROR', 'boom') mod('jobs').stop(rec) G.pause_all(rec)
            g.finished = game.tick - 1000000 storage.goals[rec.id].replan_at = 0"#,
        )
        .await?;
        wait_ticks(server, 3600).await?;
        case(
            server,
            "mall_stop",
            &format!(
                r#"local g = storage.goals[rec.id].list[1]
                assert(g.status == 'PAUSED' and not rec.job, 'retried after stop: ' .. g.status)
                {RESUME}
                assert(g.status == 'ACTIVE' or g.status == 'COMPLETE', 'not resumed: ' .. g.status)
                g.origin = 'AUTONOMOUS' G.block(rec, g, 'NO_FLUID', 'dry')
                G.keep_busy_changed(rec, false) assert(g.status == 'PAUSED', g.status)
                G.keep_busy_changed(rec, true)
                assert(g.status == 'BLOCKED' and g.reason:find('dry', 1, true) and g.blockers[1].code == 'NO_FLUID', serpent.line({{g.status, g.reason}}))"#
            ),
        )
        .await?;
        run(format!("{CLEAR} rcon.print(1)")).await?;
    }

    // A goal without a kit is a fault, not a vanilla one: a save from before kits has them given on load.
    case(
        server,
        "kitless",
        r#"local K = mod('goal_kit')
        assert(not pcall(K.of, {}), 'a goal with no kit passes for a vanilla one')
        local old = {id = 'g1', kind = 'automate', item = 'iron-gear-wheel', status = 'ACTIVE', surface = s.name, trace = {}, tasks = {},
          block = {placed = true, cells = {}, machines = {}, recipes = {}, outputs = {}}}
        storage.goals = {[rec.id] = {next = 2, list = {old}}}
        G.migrate('0.2.80')
        storage.goals = {}
        assert(old.kit and old.block.kit and old.kit.chest == 'wooden-chest', serpent.line(old.kit))
        assert(not rawequal(old.kit, K.VANILLA) and not rawequal(old.block.kit, K.VANILLA), "the module's table is saved")"#,
    )
    .await
}
