//! An engineer with work on two planets: what it built, planned and remembers on the one it left is never taken for the one it stands on,
//! and is there again when it comes back. The planet it left is the surface `old`, the one it lands on is Nauvis; a save is made between
//! the two and the way back is made in the loaded game. Every case runs and what failed is said at the end; `ONLY=<name>,…` runs those.
use super::util::{flat, modl};
use crate::R;
use crate::case::{Selection, select};
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use std::cell::RefCell;

/// Lua before every case: the engineer, the two surfaces, `go` (as a trip ends: the state of the planet goes with it), `put` (built by
/// the engineer), `there` (built by somebody else) and `forget` (a case's own start).
const HEAD: &str = r#"local G, A, S, B = mod('goals'), mod('autopilot'), mod('ship'), mod('core.built')
    local rec = storage.engineers[0] local e, f = rec.entity, game.forces.player
    local nauvis, old = game.surfaces[1], game.surfaces.old
    local function go(s, x, y) assert(e.teleport({x or 0, y or 0}, s), "no way to " .. s.name) S.sweep() end
    local function there(s, n, x, y, more) local spec = {name = n, position = {x, y}, force = f, raise_built = false}
      for k, v in pairs(more or {}) do spec[k] = v end local m = s.create_entity(spec) assert(m, n) return m end
    local function put(s, n, x, y, more) local m = there(s, n, x, y, more) B.add(rec, m) return m end
    local function clear() for _, s in ipairs({nauvis, old}) do for _, x in pairs(s.find_entities_filtered{}) do if x.type ~= "character" then x.destroy() end end s.clear_pollution() end end
    local function forget() rec.job, rec.starter, rec.held_order, rec.built, rec.built_index, rec.pollution, rec.pollution_control = nil, nil, nil, {}, nil, nil, nil
      storage.goals, storage.keep_busy, storage.machines = {}, {}, nil rec.auto, rec.auto_by_surface, rec.left_by_surface, rec.defense, rec.defense_by_surface = nil, nil, nil, nil, nil
      e.clear_items_inside() clear() go(old) rec.auto = nil end
    local function goal(id, s, more) local g = {id = id, kind = "automate", item = "iron-gear-wheel", recipe = "iron-gear-wheel", rate = 30, surface = s.name, force = f.name,
        origin = "PLAYER", status = "ACTIVE", created = game.tick, trace = {}, made = 0, units = {}, samples = {},
        tasks = {{id = "verify", kind = "VERIFY", target = "iron-gear-wheel", rate = 30, status = "BLOCKED"}}} -- (every goal has its last task: the game runs on between two cases, and looks)
      for k, v in pairs(more or {}) do g[k] = v end
      storage.goals[0] = storage.goals[0] or {next = 9, list = {}} table.insert(storage.goals[0].list, g) return g end "#;

/// After `HEAD`, on Nauvis: the cloud at a nest with no turret on that side, `mine` a drill of the engineer's on its ore, `hold` the watch as
/// after a long wait (`again` with the ground read anew), `said` what it told.
const WATCH: &str = r#"forget() go(nauvis) local P, parts, words = mod('pollution'), mod('knowledge.parts'), {} local known, M = pcall(mod, "machine_off") if not known then M = {} end
        nauvis.peaceful_mode = false local nest = nauvis.create_entity{name = "biter-spawner", position = {112, 16}, force = "enemy"} nest.disabled_by_script = true
        storage.keep_busy = {[0] = true} rec.auto = {fails = {}, skip = {}, skipped = {}, opened = true, pause_until = game.tick + 1e6}
        local function mine(ore, x) for dx = -1, 0 do for dy = -1, 0 do nauvis.create_entity{name = ore, position = {x + dx + 0.5, 16 + dy + 0.5}, amount = 5000} end end return put(nauvis, "burner-mining-drill", x, 16) end
        local function hold() for x = 0, 2 do nauvis.set_pollution({16 + 32 * x, 16}, 60) end
          local c = rec.pollution_control or {paused = {}} c.changed, c.since = -100000, -100000 rec.pollution_control = c P.manage(rec, {x = 0, y = 0}, function(t) words[#words + 1] = t end) end
        local function again() rec.pollution = nil hold() end
        local function said() return table.concat(words, " | ") end "#;

/// Every case's name: what `ONLY` takes.
#[rustfmt::skip]
pub(super) const CASES: [&str; 24] = [
    "home", "goal_left_behind", "goal_told", "task_told", "pack_left", "nothing_left", "pollution", "full_chest", "next_pack", "radar", "same_place", "remembered", "drills_restarted",
    "drills_left", "drills_asked", "drills_kept_on", "drills_saved",
    "back", "older_index", "home_mended", "said", "lists", "surface_gone", "cost",
];

struct Cases<'a> {
    server: &'a Server,
    only: &'a Selection,
    failed: &'a RefCell<Vec<String>>,
}

impl Cases<'_> {
    /// Runs the case's Lua, which prints "ok" or the failed assertion's text. False when it isn't one of `ONLY`.
    async fn run(&self, name: &str, code: &str) -> R<bool> {
        assert!(CASES.contains(&name), "two-planets: {name} isn't in CASES");
        if !self.only.take(name) {
            return Ok(false);
        }
        let out = modl(
            self.server,
            &format!("local ok, err = pcall(function() {HEAD}{code} end) rcon.print(ok and 'ok' or tostring(type(err) == 'table' and serpent.line(err) or err))"),
        )
        .await?;
        let out = out.trim();
        if out == "ok" {
            println!("ok {name}");
        } else {
            println!("NOT {name}: {out}");
            self.failed.borrow_mut().push(format!("{name}: {out}"));
        }
        Ok(true)
    }

    async fn pass(&self, ticks: u32) -> R<()> {
        let at: f64 = super::util::lua_num(self.server, "rcon.print(game.tick)").await?;
        self.server
            .until("the ticks to pass", 60.0, async || {
                let now = super::util::lua_num(self.server, "rcon.print(game.tick)").await?;
                Ok((now >= at + f64::from(ticks)).then_some(()))
            })
            .await
    }
}

pub async fn run() -> R<()> {
    let only = select("ONLY", &CASES)?;
    with_session("two-planets", async |s: &Session| {
        let save = OwnSave::new("two-planets-save")?;
        let failed = RefCell::new(vec![]);
        s.server(
            StartOptions::port(ports::TWO_PLANETS),
            async |server: &Server| {
                let c = Cases {
                    server,
                    only: &only,
                    failed: &failed,
                };
                landed(&c).await?;
                server.keep_save(&save).await
            },
        )
        .await?;
        let mut again = StartOptions::port(ports::TWO_PLANETS_2);
        again.save = Some(save.to_path_buf());
        let back = s
            .server(again, async |server: &Server| {
                let c = Cases {
                    server,
                    only: &only,
                    failed: &failed,
                };
                back(&c).await
            })
            .await;
        back?;
        let failed = failed.into_inner();
        if failed.is_empty() {
            println!("Two planets test passed.");
            return Ok(());
        }
        Err(format!(
            "{} case(s) failed:\n  {}",
            failed.len(),
            failed.join("\n  ")
        ))
    })
    .await
}

async fn landed(c: &Cases<'_>) -> R<()> {
    let server = c.server;
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua("local s=game.surfaces[1] s.request_to_generate_chunks({0,0},8) s.force_generate_chunk_requests() rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("local s=game.create_surface('old',{width=1000,height=1000,default_enable_all_autoplace_controls=false,autoplace_settings={entity={treat_missing_as_default=false},decorative={treat_missing_as_default=false}}}) \
            s.request_to_generate_chunks({0,0},11) s.force_generate_chunk_requests() s.always_day=true \
            local t={} for x=-20,320 do for y=-20,320 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) \
            local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics','radar','gun-turret'}) do if f.technologies[n] then f.technologies[n].researched=true end end \
            game.speed=10 rcon.print(1)")
        .await?;
    server
        .game("test-app")
        .test_spawn(Some((0.0, 0.0)), None, None)
        .await?;

    // Home on a new planet is where it lands, not the first thing it ever built, somewhere else: the decision is keep-busy's.
    if c.run(
        "home",
        r#"forget() put(old, "iron-chest", 300, 300) go(nauvis) assert(rec.auto == nil, "nothing decided yet") storage.keep_busy[0] = true"#,
    )
    .await?
    {
        server
            .until("the first decision", 60.0, async || {
                let home = modl(server, "local a = storage.engineers[0].auto rcon.print(a and a.home and 1 or 0)").await?;
                Ok((home.trim() == "1").then_some(()))
            })
            .await?;
        c.run(
            "home",
            r#"storage.keep_busy = {} local h = rec.auto.home assert(math.abs(h.x) < 32 and math.abs(h.y) < 32, "home on nauvis is " .. serpent.line(h))
            go(old) rec.auto = {fails = {}, skip = {}, skipped = {}} put(nauvis, "iron-chest", 50, 60) put(old, "iron-chest", 20, 0) storage.keep_busy[0] = true
            for _ = 1, 200 do if not (rec.auto and rec.auto.home) then rec.job, rec.crafting = nil, nil A.tick() end end storage.keep_busy = {}
            assert(not rec.auto.home or rec.auto.home.x == 300.5, "back there it is its first building there: " .. serpent.line(rec.auto.home))"#,
        )
        .await?;
    }

    // A goal of the owner's that still runs on the planet it left decides nothing on this one.
    if c.run(
        "goal_left_behind",
        r#"forget() put(old, "iron-chest", 300, 300) goal("g1", old) go(nauvis)"#,
    )
    .await?
    {
        c.pass(400).await?;
        c.run(
            "goal_left_behind",
            r#"local h = rec.auto and rec.auto.home assert(not h or (math.abs(h.x) < 32 and math.abs(h.y) < 32), "home on nauvis is " .. serpent.line(h))
            assert(not G.any_player_goal(rec), "its goal is of the other planet") go(old) assert(G.any_player_goal(rec), "and runs there")"#,
        )
        .await?;
    }

    // Wherever goals are listed (observe, goal status, the tasks panel), one of the planet it left says where it is, and not what it
    // does next as if that went on here; one of this planet needs no word.
    c.run(
        "goal_told",
        r#"forget() local steps = {{id = "a", kind = "VERIFY", target = "iron-gear-wheel", rate = 30, status = "VERIFYING", measured = 8}}
        goal("g1", old, {tasks = steps}) goal("g2", nauvis, {tasks = steps, item = "pipe"}) goal("g3", old, {status = "COMPLETE", item = "radar"}) go(nauvis)
        local lines = G.summary(0) local all = table.concat(lines, " | ")
        assert(lines[1]:find("on old", 1, true) and lines[1]:find("waits there until I'm back", 1, true) and not lines[1]:find("next", 1, true), "the one it left: " .. all)
        assert(lines[2]:find("next [verifying]", 1, true) and not lines[2]:find(" on ", 1, true), "the one here: " .. all) assert(lines[3]:find("on old: complete", 1, true), "a finished one there: " .. all)
        local v = mod("bridge_chat").tasks_view(0).goals assert(v[1].on == "old" and not v[1].next and not v[2].on and v[2].next and v[3].on == "old", "the panel: " .. serpent.line(v))
        local one = mod("tools").run(0, "goal", {action = "status", id = "g1"}) assert(one.on == "old" and one.waiting and not one.next, "asked of one: " .. serpent.line(one))
        go(old) assert(not G.summary(0)[1]:find("on old", 1, true) and G.summary(0)[2]:find("on nauvis", 1, true), "and back there the other way round")"#,
    )
    .await?;

    // A task asked for on the planet it left is held, and the queue says where; asked for here it needs no word.
    c.run(
        "task_told",
        r#"forget() storage.tasks = {} local Q = mod("tasks") Q.act(0, "pause") Q.add(0, "walk_to", {x = 5, y = 5}, "there", "ai") go(nauvis) Q.add(0, "walk_to", {x = 5, y = 5}, "here", "ai")
        local t = mod("tools").run(0, "queue", {action = "list"}).tasks assert(t[1].on == "old" and t[2].on == nil, "the queue: " .. serpent.line(t))
        t = mod("bridge_chat").tasks_view(0).tasks assert(t[1].on == "old" and not t[2].on, "the panel: " .. serpent.line(t))
        Q.act(0, "clear") for _, x in ipairs(Q.list(0).tasks) do assert(not x.on, "over: nothing to wait for") end storage.tasks = {}"#,
    )
    .await?;

    // The pack it left in a chest there: only its own of what the chest holds, by count, whatever somebody takes out or puts in, and also
    // when the chest was swapped for another. On the other planet it is nobody's.
    c.run(
        "pack_left",
        r#"forget() rec.pack_left = nil local L, mag = mod("left_pack"), "firearm-magazine" local c = there(old, "iron-chest", 6.5, 6.5) c.insert{name = mag, count = 30}
        local function mine(want, what) local h = L.here(rec)[1] local n = h and h.get_item_count({name = mag, quality = "normal"}) or 0 assert(n == want, what .. ": " .. n .. " instead of " .. want) end
        L.add(rec, c, mag, 10) L.add(rec, c, "iron-plate", 5) mine(10, "ten of the thirty") assert(L.text(rec):find("^on old: 10 items in the chest at"), "told: " .. tostring(L.text(rec)))
        go(nauvis) mine(0, "on the other planet") go(old) mine(10, "back there") c.remove_item{name = mag, count = 24} mine(6, "somebody took the most") c.insert{name = mag, count = 40} mine(6, "and put others in")
        c.destroy() c = there(old, "steel-chest", 6.5, 6.5) c.insert{name = mag, count = 50} mine(6, "in the chest that took its place") L.taken(rec, c, mag, 4) mine(2, "less what it took")
        c.destroy() mine(0, "gone with its chest") assert(rec.pack_left == nil, "and forgotten")"#,
    )
    .await?;

    // Keep-busy with nothing left says so once for each reason: not again after every research, but again when its owner turns it on anew.
    c.run(
        "nothing_left",
        r#"forget() go(nauvis) storage.milestones = {} local MS = mod("milestones") local r = MS.record(0, nauvis)
        local function said(why) storage.events = {} A.settle(rec, r, "nothing_left", why) for _, x in ipairs(storage.events) do if x.kind == "keep_busy_done" then return true end end return false end
        assert(said("nothing left (left: a)"), "said once") for i = 1, 3 do r.woken = nil assert(not said("nothing left (left: a)"), "the same again, after research " .. i) end
        r.woken = nil assert(said("nothing left (left: b)"), "another reason is news") MS.forget(0, true) assert(said("nothing left (left: b)"), "turned on anew, it is asked for")
        storage.milestones, storage.events = nil, {}"#,
    )
    .await?;

    // The cloud nears a nest on this planet: the drills of the other are left on, and turrets go up by this planet's buildings.
    c.run(
        "pollution",
        r#"forget() local P = mod('pollution')
        for x = 9, 12 do for y = 9, 12 do old.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 5000} end end
        local drill = put(old, "burner-mining-drill", 11, 11) put(old, "stone-furnace", 80, 16)
        go(nauvis) put(nauvis, "stone-furnace", 10, 16)
        nauvis.peaceful_mode = false local nest = nauvis.create_entity{name = "biter-spawner", position = {112, 16}, force = "enemy"} nest.disabled_by_script = true
        for x = 0, 2 do nauvis.set_pollution({16 + 32 * x, 16}, 60) end
        rec.pollution_control = {paused = {}, changed = -100000} P.manage(rec, {x = 0, y = 0}, function() end)
        local p = rec.pollution
        assert(not p.off and (p.level == "reduce" or p.level == "reached"), "the cloud is near: " .. serpent.line(p))
        assert(not drill.disabled_by_script, "a drill of the other planet was switched off")
        local spots = mod('guard_places').spots(nauvis.index, rec.entity.force.index)
        assert(spots[1] and spots[1].x < 40, "turrets by the other planet's furnace: " .. (spots[1] and serpent.line{spots[1].x, spots[1].y} or "none"))
        nest.destroy() nauvis.peaceful_mode = true"#,
    )
    .await?;

    // A drill it left behind with its chest full isn't told of on the planet it lands on.
    if c.run(
        "full_chest",
        r#"forget() for x = 9, 12 do for y = 9, 12 do old.create_entity{name = "stone", position = {x + 0.5, y + 0.5}, amount = 5000} end end
        local d = put(old, "burner-mining-drill", 11, 11, {direction = defines.direction.south}) d.insert{name = "coal", count = 10}
        local c = put(old, "wooden-chest", math.floor(d.drop_position.x) + 0.5, math.floor(d.drop_position.y) + 0.5) c.insert{name = "stone", count = 5000} storage.t_drill = d"#,
    )
    .await?
    {
        c.pass(400).await?;
        c.run(
            "full_chest",
            r#"assert(storage.t_drill.status == defines.entity_status.waiting_for_space_in_destination, "the drill is stopped by its chest")
            local function told() local n = 0 for _, l in ipairs(rec.auto and rec.auto.log or {}) do if l.text:find("is stopped", 1, true) then n = n + 1 end end return n end
            go(nauvis) A.report_stuck_drills(rec) assert(told() == 0, "told of a drill of the other planet")
            go(old) A.report_stuck_drills(rec) assert(told() == 1, "and told of where it stands")"#,
        )
        .await?;
    }

    // Keep-busy goes on with science here, whatever its goals on the other planet do; a machine there makes no pack here.
    c.run(
        "next_pack",
        r#"forget() local pack = "automation-science-pack"
        local g = goal("g1", old, {item = "firearm-magazine", origin = "AUTONOMOUS"}) go(nauvis)
        local first = G.next_autonomous(rec, false, false)
        for _, status in ipairs({"ACTIVE", "PAUSED", "COMPLETE", "BLOCKED"}) do
          g.item, g.status = "firearm-magazine", status
          local next = G.next_autonomous(rec, false, false) assert(next == pack, status .. " there: " .. tostring(next))
          g.item, g.block = pack, {bus = true}
          next = G.next_autonomous(rec, false, false) assert(next == pack, "the pack's own goal " .. status .. " there: " .. tostring(next))
          g.block = nil
        end
        storage.goals = {} put(old, "assembling-machine-1", 5.5, 5.5).set_recipe(pack)
        local next = G.next_autonomous(rec, false, false) assert(next == pack, "made there: " .. tostring(next))
        go(old) next = G.next_autonomous(rec, false, false) assert(next ~= pack, "there it is made")"#,
    )
    .await?;

    // A radar there is none here, and this one goes in the middle of this base.
    c.run(
        "radar",
        r#"forget() put(old, "radar", 100.5, 100.5) put(old, "iron-chest", 300.5, 300.5) go(nauvis) e.insert{name = "radar", count = 1}
        local sub = there(nauvis, "electric-energy-interface", -20, 0) local pole = put(nauvis, "small-electric-pole", 4.5, 4.5) there(nauvis, "small-electric-pole", -17.5, 2.5)
        rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}
        local action, why = mod('autopilot_defend').radar(rec, A.survey(rec))
        local at = rec.auto.radar_spot
        assert(at, "no radar for this planet: " .. tostring(why)) assert(math.abs(at.x) < 40 and math.abs(at.y) < 40, "in the middle of both bases: " .. serpent.line(at))"#,
    )
    .await?;

    // What stands here where a goal of the other planet has its chest, its furnace or its field is no part of that goal.
    c.run(
        "same_place",
        r#"forget() local b = {cells = {{x = 5.5, y = 5.5}}, machines = {"stone-furnace"}, recipes = {"steel-plate"}, outputs = {{chest = {x = 20.5, y = 20.5}}}, placed = true}
        goal("g1", old, {item = "mall", products = {"iron-gear-wheel"}, block = b, farm = {area = {left_top = {x = 30, y = 30}, right_bottom = {x = 40, y = 40}}}})
        local at = G.machine_pos(b, 1) go(nauvis) local furnace = put(nauvis, "stone-furnace", at.x, at.y)
        local chest = there(nauvis, "wooden-chest", 20.5, 20.5) chest.insert{name = "iron-gear-wheel", count = 50}
        assert(G.cell_recipe(rec, furnace) == nil, "the furnace is taken for the goal's") assert(G.cell_lookup(rec)(furnace.position) == nil, "and in the survey")
        assert(A.to_hand(rec)("iron-gear-wheel") == 0, "the chest is taken for the goal's") assert(not G.in_farm_area(rec, {x = 35, y = 35}), "the ground is taken for the farm's")
        go(old) local own = there(old, "wooden-chest", 20.5, 20.5) own.insert{name = "iron-gear-wheel", count = 7} rec.built[own.unit_number] = own rec.built_index = nil
        assert(G.cell_lookup(rec)(at) == "steel-plate" and A.to_hand(rec)("iron-gear-wheel") == 7 and G.in_farm_area(rec, {x = 35, y = 35}), "there they are the goal's") storage.goals = {}"#,
    )
    .await?;

    // What it tried, read and was hit by on one planet says nothing of the next.
    c.run(
        "remembered",
        r#"forget() local mine, war = {"farm_tried", "farm_why", "seed_tried", "supply_tried", "no_fuel_mine", "fuel_loops", "pollution", "pollution_control"}, {"last", "worst", "shelled", "low", "short", "refuge"}
        rec.defense = {kit_on = false} for _, k in ipairs(mine) do rec[k] = {k, paused = {}} end for _, k in ipairs(war) do rec.defense[k] = {k} end
        go(nauvis) local left = {} for _, k in ipairs(mine) do if rec[k] ~= nil then left[#left + 1] = k end end
        for _, k in ipairs(war) do if rec.defense[k] ~= nil then left[#left + 1] = "defense." .. k end end
        assert(#left == 0, "still there on the next planet: " .. table.concat(left, ", ")) assert(rec.defense.kit_on == false, "its own settings go along")
        rec.farm_tried = {here = 1} go(old)
        for _, k in ipairs(mine) do assert(rec[k] and rec[k][1] == k, k .. " is there again") end for _, k in ipairs(war) do assert(rec.defense[k] and rec.defense[k][1] == k, k .. " is there again") end
        go(nauvis) assert(rec.farm_tried.here, "and this planet's own too")
        for _, k in ipairs(mine) do rec[k] = nil end go(old) for _, k in ipairs(mine) do rec[k] = nil end rec.defense = nil"#,
    )
    .await?;

    // Keep-busy turned off starts every drill it had stopped, on whichever planet.
    c.run(
        "drills_restarted",
        r#"forget() local d = put(old, "burner-mining-drill", 11, 11) d.disabled_by_script = true rec.pollution_control = {paused = {[d.unit_number] = d}, changed = 0}
        go(nauvis) rec.auto = {fails = {}, skip = {}, skipped = {}, opened = true} assert(not mod('pollution').hold(rec, {x = 0, y = 0}), "a drill stopped there holds back nothing here")
        A.reset(rec, false) assert(not d.disabled_by_script, "still off, and nothing would start it again")"#,
    )
    .await?;

    // The pollution holds drills off, and the reason ends some other way than by the nest going: the engineer leaves the planet.
    c.run(
        "drills_left",
        &format!(
            r#"{WATCH} local a, b = mine("stone", 11), mine("stone", 14) hold()
        assert(a.disabled_by_script and b.disabled_by_script, "the stone drills nobody asked for are held off")
        go(old) A.tick() assert(not a.disabled_by_script and not b.disabled_by_script, "the engineer is on another planet and its drills are still off") nest.destroy()"#
        ),
    )
    .await?;

    // What a player asked for is never switched off for it, and they are told once. Keep-busy's own is, and its goal says so, until a
    // player takes the goal up or it is cancelled.
    c.run(
        "drills_asked",
        &format!(
            r#"{WATCH} local theirs, own = goal("g1", nauvis, {{item = "iron-ore"}}), goal("g2", nauvis, {{origin = "AUTONOMOUS"}})
        local t, o = {{}}, {{}} for i = 5, 8 do t[#t + 1] = mine("iron-ore", 11 + 3 * i) parts.bind(0, theirs, t[#t]) end -- (nearest the nest)
        for i = 0, 4 do o[#o + 1] = mine("iron-ore", 11 + 3 * i) parts.bind(0, own, o[#o]) end
        local function off(l) local n = 0 for _, d in ipairs(l) do if d.disabled_by_script then n = n + 1 end end return n end
        hold() assert(off(t) == 0, off(t) .. " drills of a player's goal were switched off") assert(off(o) == 3, "keep-busy's own are: " .. off(o))
        assert(said():find("g1", 1, true), "the player isn't told of theirs: " .. said())
        local d = G.describe(own, nil, rec) assert(d.problem and d.problem:find("3 of its drills", 1, true), "the goal doesn't say it: " .. tostring(d.problem))
        assert(not G.describe(theirs, nil, rec).problem, "nor has the other anything to say")
        own.origin = "PLAYER" A.tick() assert(off(o) == 0, "taken up by a player, and still off") own.origin = "AUTONOMOUS"
        again() assert(off(o) == 3, "held again") own.status = "CANCELLED" A.tick() assert(off(o) == 0, "cancelled, and still off") nest.destroy()"#
        ),
    )
    .await?;

    // The other ends: keep-busy off with nobody told, the engineer without a body for long, the nest gone.
    c.run(
        "drills_kept_on",
        &format!(
            r#"{WATCH} local a = mine("stone", 11) hold() assert(a.disabled_by_script, "held off")
        A.tick() assert(a.disabled_by_script, "nothing changed, and it was let go")
        storage.keep_busy = {{}} A.tick() assert(not a.disabled_by_script, "keep-busy is off and the drill still is")
        storage.keep_busy = {{[0] = true}} again() assert(a.disabled_by_script, "held again")
        rec.entity = nil local ok, why = pcall(function() A.tick() assert(a.disabled_by_script, "let go as it died") M.NO_BODY_FOR = -1 A.tick()
          assert(not a.disabled_by_script, "no engineer for long, and still off") end) rec.entity = e M.NO_BODY_FOR = 7200 assert(ok, why)
        again() assert(a.disabled_by_script, "held again") nest.destroy() again() assert(not a.disabled_by_script, "the nest is gone and the drill still off")"#
        ),
    )
    .await?;

    // A save from before: drills off, put away with the planet the engineer left.
    c.run(
        "drills_saved",
        r#"forget() go(nauvis) local d = put(nauvis, "burner-mining-drill", 11, 11) d.disabled_by_script = true d.custom_status = {diode = defines.entity_status_diode.yellow, label = "Paused by the AI engineer: pollution"}
        rec.pollution_control = {paused = {[d.unit_number] = d}, changed = 0} go(old) assert(rec.left_by_surface.nauvis.pollution_control, "as such a save has it")
        storage.machines = nil storage.keep_busy = {[0] = true} A.tick() assert(not d.disabled_by_script and not d.custom_status, "off since before, and nothing starts it again")"#,
    )
    .await?;

    // Saved on the second planet, with work on both.
    c.run(
        "back",
        r#"forget() put(old, "iron-chest", 30.5, 30.5) local d = put(old, "burner-mining-drill", 11, 11)
        rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 30.5, y = 30.5}, radar_spot = {x = 40.5, y = 40.5}, plant = {boiler = 1, surface = "old"}} rec.farm_tried = {wood = 5}
        rec.defense = {last = {position = {x = 1, y = 2}, tick = game.tick, what = "x"}}
        goal("g1", old, {origin = "AUTONOMOUS", status = "PAUSED"}) goal("g2", nauvis, {status = "PAUSED"}) go(nauvis) put(nauvis, "stone-furnace", 10, 16) storage.t_drill = d"#,
    )
    .await?;
    Ok(())
}

async fn back(c: &Cases<'_>) -> R<()> {
    c.server.lua("rcon.print(1)").await?;
    // An index of a save made before the buildings were told apart by planet is made again.
    c.run(
        "older_index",
        r#"local kinds = {} for u, x in pairs(rec.built) do kinds[u] = x.type end
        rec.built_index = {of = rec.built, n = table_size(rec.built), types = {furnace = {}, container = rec.built}, kind = kinds, name = {}, surveyed = rec.built, others = {}, pruned = 0}
        assert(table_size(B.of(rec, "container")) == 0 and table_size(B.of(rec, "furnace")) == 1, "read by planet")"#,
    )
    .await?;
    c.run(
        "back",
        r#"assert(e.surface == nauvis and not (rec.auto and rec.auto.home and rec.auto.home.x == 30.5), "saved on nauvis")
        go(old) local a = rec.auto assert(a and a.home and a.home.x == 30.5 and a.radar_spot.x == 40.5 and a.plant.surface == "old", "home and plans: " .. serpent.line(a, {maxlevel = 2}))
        assert(rec.farm_tried and rec.farm_tried.wood == 5 and rec.defense.last.position.x == 1, "what it remembers of the place")
        assert(storage.t_drill.valid and not storage.t_drill.disabled_by_script, "its drill is on")
        local g = G.get(0, "g1") assert(g and g.status == "PAUSED" and g.surface == "old", "its goal")
        assert(table_size(B.of(rec, "mining-drill")) == 1 and table_size(B.of(rec, "furnace")) == 0, "its buildings")"#,
    )
    .await?;
    // A home of a test save that is the other planet's becomes one of this planet when the mod changes; a right one stays.
    c.run(
        "home_mended",
        r#"forget() put(old, "iron-chest", 40.5, 2.5) put(old, "iron-chest", 20.5, 0.5) go(nauvis) put(nauvis, "iron-chest", -60.5, 0.5) put(nauvis, "iron-chest", 30.5, 5.5)
        local M = mod('engineer') local function state(x, y) return {fails = {}, skip = {}, skipped = {}, home = {x = x, y = y}} end
        local function homes(what, x, there) for _ = 1, 2 do M.migrate() end local h, o = rec.auto.home, (rec.auto_by_surface or {}).old
          assert((h and h.x) == x and (o and o.home and o.home.x) == there, what .. ": " .. serpent.line({h, o and o.home})) end
        rec.auto, rec.auto_by_surface = state(40.5, 2.5), {old = state(40.5, 2.5)} homes("the other planet's first building, near what stands here", -60.5, 40.5)
        rec.auto, rec.auto_by_surface = state(7, 9), {old = state(-60.5, 0.5)} homes("where it once stood stays, the one kept for the other planet is mended", 7, 40.5)
        rec.auto, rec.auto_by_surface = state(900, 0), {old = state(8, 8)} homes("nothing of its own near: the other planet's building is gone since", -60.5, 8)
        B.remove(rec, next(B.here(rec))) B.remove(rec, next(B.here(rec))) rec.auto, rec.auto_by_surface = state(40.5, 2.5), nil homes("nothing built here: chosen at the next decision", nil, nil)
        rec.auto = state(6, 6) homes("nothing built here, and where it stood", 6, nil)
        rec.built, rec.auto = {}, state(300, 300) put(nauvis, "iron-chest", -290.5, 0.5) homes("an engineer that never left has the home it chose", 300, nil)"#,
    )
    .await?;
    // What it says is heard wherever it is: a pad asked about on one planet doesn't silence the question on another, a line said between the
    // landing and the sweep isn't put away with the planet it left, and the numbers the app asks by never start again.
    c.run(
        "said",
        r#"forget() local O, C = mod('outside'), mod('autopilot_core')
        local last = 0
        local function hears(n, what, when)
          local l = A.log(rec, last) or {} assert(#l == n and (n == 0 or l[n].text:find(what, 1, true)), when .. ": " .. serpent.line(l) .. " after " .. last)
          if n > 0 then last = l[n].n end end
        O.ask_take(rec, "iron-plate", {x = 1, y = 1}) hears(1, "may I take it", "asked on the first") O.ask_take(rec, "iron-plate", {x = 1, y = 1}) hears(0, "", "asked once")
        e.teleport({0, 0}, nauvis) O.ask_take(rec, "iron-plate", {x = 9, y = 9}) S.sweep() hears(1, "(9,9)", "asked on the second, as it landed")
        O.ask_take(rec, "iron-plate", {x = 9, y = 9}) hears(0, "", "asked once there too") C.tell(rec, "one") C.tell(rec, "two") hears(2, "two", "on the second")
        go(old) C.tell(rec, "back") hears(1, "back", "on the first again") S.forget_surface(nil, "old") C.tell(rec, "cleared") hears(1, "cleared", "its planet cleared")"#,
    )
    .await?;
    // Every field its record has by now is on a list of what stays with a planet or goes along (`check` reads the assignments only).
    c.run(
        "lists",
        r#"local left = mod('by_planet').unlisted(rec) assert(#left == 0, "on no list: " .. table.concat(left, ", "))"#,
    )
    .await?;
    // A surface that is deleted takes along what was kept of it, and another one gets its index at once.
    if c.run(
        "surface_gone",
        r#"forget() local gone = game.create_surface("gone") gone.request_to_generate_chunks({0, 0}, 1) gone.force_generate_chunk_requests() gone.set_tiles({{name = "grass-1", position = {5, 5}}})
        go(gone) put(gone, "iron-chest", 5.5, 5.5) assert(table_size(B.here(rec)) == 1) rec.farm_tried, rec.auto = {here = 1}, {fails = {}, skip = {}, skipped = {}, home = {x = 5.5, y = 5.5}} go(nauvis) put(nauvis, "iron-chest", 7.5, 7.5)
        assert(rec.left_by_surface.gone.farm_tried and rec.auto_by_surface.gone.home, "kept while it is there") storage.t_gone = gone.index game.delete_surface(gone)"#,
    )
    .await?
    {
        c.pass(5).await?;
        c.run(
            "surface_gone",
            r#"assert(not game.surfaces.gone, "deleted") assert(not (rec.left_by_surface.gone or rec.auto_by_surface.gone or rec.defense_by_surface.gone), "what was kept of it")
            assert(table_size(B.everywhere(rec)) == 1 and rec.built_index.on[storage.t_gone] == nil, "its buildings: " .. table_size(B.everywhere(rec)))
            local new = game.create_surface("gone") assert(new.index == storage.t_gone, "the index is given again: " .. new.index) new.request_to_generate_chunks({0, 0}, 1) new.force_generate_chunk_requests()
            go(new) assert(rec.farm_tried == nil and rec.auto == nil and table_size(B.here(rec)) == 0, "the new one starts empty") go(nauvis) game.delete_surface(new)"#,
        )
        .await?;
    }
    // What a look at one type costs with 4,000 buildings (printed, to compare with another tree's).
    if !c.only.take("cost") {
        return Ok(());
    }
    let cost = modl(
        c.server,
        &format!(
            r#"{HEAD} forget() for i = 0, 3999 do put(old, i % 10 == 0 and "stone-furnace" or "stone-wall", (i % 80) * 2, math.floor(i / 80) * 2) end
            B.of(rec, "furnace") local p = helpers.create_profiler() for _ = 1, 1000 do B.of(rec, "furnace") end p.stop()
            rec.built_index = nil local q = helpers.create_profiler() B.of(rec, "furnace") q.stop()
            local r = helpers.create_profiler() A.survey(rec) r.stop() rcon.print({{"", "4000 buildings: 1000 x built.of ", p, ", its groups made ", q, ", a survey ", r}})"#
        ),
    )
    .await?;
    println!("{}", cost.trim());
    Ok(())
}
