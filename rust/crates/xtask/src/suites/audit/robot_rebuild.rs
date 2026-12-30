//! The audit's cases of the base's construction robots and what was destroyed or damaged: left to them where their network can do it, by hand
//! where it can't, has stopped trying, or an enemy is at a turret or wall (job/jobs_ghost_rules.lua).
use super::{case, wanted};
use crate::R;
use crate::server::Server;
use crate::suites::util::wait_ticks;

/// A powered roboport with five construction robots and an empty storage chest, keep-busy's works with nothing in them, and `lose(name, x, y)`:
/// a part of the works built there and destroyed.
pub(in crate::suites) const NET: &str = r#"e.teleport({-18, -18}) storage.goals = {} storage.parts, storage.robot_progress = nil, nil rec.job, rec.defense = nil, nil
    for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
    for _, x in pairs(s.find_entities_filtered{force = "enemy"}) do x.destroy() end
    e.clear_items_inside()
    local parts, R, U = mod('parts'), mod('autopilot_rebuild'), mod('autopilot_upkeep')
    local port = put("roboport", 10, 10) put("substation", 14, 10) put("electric-energy-interface", 16, 10)
    port.get_inventory(defines.inventory.roboport_robot).insert{name = "construction-robot", count = 5}
    local store = put("storage-chest", 6.5, 10.5)
    local works = {works = true, status = "BUILT", owner = rec.id, surface = s.name, parts = {}}
    local st = mod('autopilot_core').state(rec)
    st.works = works rec.built = rec.built or {}
    local function made(name, x, y) local m = put(name, x, y) rec.built[m.unit_number] = m return m end
    local function lose(name, x, y)
      local m = made(name, x, y)
      parts.bind(rec.id, works, m)
      local at = m.position parts.died(m) m.destroy()
      return mod('parts').tile_key(at), at
    end
    local function again() works.robots = nil return R.rebuild(rec, {}) end
    local function ghost(at) return s.find_entities_filtered{type = "entity-ghost", position = at}[1] end
    local waits = "something destroyed is to be put back"
    -- (The works are put back only with keep-busy on: asked so, within this command.)
    local function held_up() local kb = storage.keep_busy or {} storage.keep_busy = kb local was = kb[rec.id] kb[rec.id] = true
      local why = U.ammo_waits(rec) kb[rec.id] = was return why end
    "#;

pub(super) async fn cases(server: &Server) -> R<()> {
    let run = |name: &'static str, body: &'static str| {
        let code = [NET, body].concat();
        async move { case(server, name, &code).await }
    };
    // With the item in the network the robots put it back (a ghost is put where the game left none) and nothing waits for the engineer;
    // without it, by hand; no sign of them for minutes, by hand; their network at work, still theirs.
    run(
        "robots_rebuild",
        r#"e.insert{name = "wooden-chest", count = 2}
        local key, at = lose("wooden-chest", 0.5, 0.5)
        local a = again()
        assert(a and a.kind == "steps" and not ghost(at), "the network has none: " .. serpent.line(a))
        assert(held_up() == waits, "owed by hand: " .. tostring(held_up()))
        store.insert{name = "wooden-chest", count = 1}
        a = again()
        assert(a == nil, "built by hand beside the robots: " .. serpent.line(a))
        assert(ghost(at), "no ghost for the robots")
        assert(held_up() ~= waits, "what the robots have in hand holds other things up")
        local status = mod('defense').status(rec).robots
        assert(status and status:find("^1 "), "not said: " .. tostring(status))
        local function later() works.robots.at = game.tick - 600 works.robots.since[key].last = game.tick - 4 * 3600 return R.rebuild(rec, {}) end
        storage.robot_progress = {[port.logistic_network.network_id] = game.tick}
        assert(later() == nil, "the network is at work: still theirs")
        storage.robot_progress = nil
        a = later()
        assert(a and a.kind == "steps", "nothing moved for minutes: " .. serpent.line(a))
        works.robots.at = game.tick - 600
        assert(R.rebuild(rec, {}), "given up stays given up")"#,
    )
    .await?;
    // A wall with an enemy near goes back by hand at once; a robotless network takes nothing.
    run(
        "robots_enemy",
        r#"e.insert{name = "stone-wall", count = 2} store.insert{name = "stone-wall", count = 2}
        local _, at = lose("stone-wall", 0.5, 0.5)
        local biter = s.create_entity{name = "small-biter", position = {0.5, -20}, force = "enemy"}
        local a = again()
        assert(a and a.kind == "steps", "left to the robots under attack: " .. serpent.line(a))
        biter.destroy()
        port.get_inventory(defines.inventory.roboport_robot).clear()
        a = again()
        assert(a and a.kind == "steps", "no robots: " .. serpent.line(a))
        port.get_inventory(defines.inventory.roboport_robot).insert{name = "construction-robot", count = 5}
        assert(again() == nil and ghost(at), "quiet, with robots: theirs")"#,
    )
    .await?;
    // A goal's build places what is missing but not what the robots are putting back.
    run(
        "robots_goal",
        r#"local goal = {id = "g301", item = "iron-gear-wheel", recipe = "iron-gear-wheel", status = "ACTIVE", surface = s.name, origin = "PLAYER",
          trace = {}, made = 0, kind = "automate", rate = 30, tasks = {}, samples = {}, units = {}, created = game.tick}
        storage.goals[rec.id] = {next = 302, list = {goal}}
        local m = made("wooden-chest", 0.5, 0.5)
        local places = {{"wooden-chest", {position = m.position}}}
        parts.bind(rec.id, goal, m) parts.died(m) m.destroy()
        e.insert{name = "wooden-chest", count = 1} store.insert{name = "wooden-chest", count = 1}
        rec.deciding_goal = goal
        local state, a, why = mod('autopilot_place').stage(rec, {}, {label = "x", places = places, row = 'try', as_stands = true})
        rec.deciding_goal = nil storage.goals = {}
        why = why and mod('words.init').say(why)
        assert(state == "wait" and not a and why and why:find("robots"), "placed by hand too: " .. serpent.line({state, a, why}))"#,
    )
    .await?;
    // Damaged: theirs with a repair pack in the network, else the engineer's.
    run(
        "robots_repair",
        r#"local wall = made("stone-wall", 0.5, 0.5) wall.health = 100
        local jobs = mod('jobs')
        rec.defense = {} storage.guard = nil mod('guard_places').damaged(wall)
        local ok, why = pcall(jobs.start, rec, "repair", {defense = "repair"})
        assert(ok, "no packs there, so it is mine: " .. serpent.line(why))
        rec.job = nil storage.guard = nil mod('guard_places').damaged(wall)
        store.insert{name = "repair-pack", count = 1}
        ok, why = pcall(jobs.start, rec, "repair", {defense = "repair"})
        rec.job = nil
        assert(not ok and serpent.line(why):find("robots"), "walked beside the robots: " .. serpent.line(why))"#,
    )
    .await?;
    // A destroyed gun turret: no second one beside the robots' work, and what they put back is the engineer's to load.
    if wanted("robots_turret") {
        let code = [
            NET,
            r#"local D, A = mod('autopilot_defend'), mod('autopilot_core').state(rec)
            storage.guard, A.fails = nil, {}
            storage.keep_busy = storage.keep_busy or {} storage.keep_busy[rec.id] = true
            e.insert{name = "gun-turret", count = 2} e.insert{name = "firearm-magazine", count = 20} store.insert{name = "gun-turret", count = 1}
            local t = made("gun-turret", 1, 1)
            A.home = {x = 0, y = 0}
            mod('guards').lost(t)
            local at = t.position t.destroy()
            local a = D.defend(rec, {turrets = {}})
            assert(not a, "a second turret beside the robots': " .. serpent.line(a))
            assert(ghost(at), "no ghost for the robots")
            assert(mod('defense').status(rec).robots, "not said")
            storage.audit_robots = {at = at}"#,
        ]
        .concat();
        super::case_now(server, "robots_turret", &code).await?;
        wait_ticks(server, 900).await?;
        super::case_now(
            server,
            "robots_turret",
            r#"local t = storage.audit_robots storage.audit_robots = nil
            local turret = s.find_entities_filtered{name = "gun-turret", position = t.at}[1]
            assert(turret and rec.built[turret.unit_number], "the robots' turret isn't the engineer's")
            local a = mod('autopilot_defend').defend(rec, {turrets = {turret}})
            assert(not (a and a.fix == "turrets"), "another turret while this one waits for ammo: " .. serpent.line(a))
            storage.guard, storage.keep_busy[rec.id] = nil, nil"#,
        )
        .await?;
    }
    // A player removes the ghost: taken out, like the building; no ghost again.
    run(
        "robots_ghost_removed",
        r#"store.insert{name = "wooden-chest", count = 1}
        local key, at = lose("wooden-chest", 0.5, 0.5)
        assert(again() == nil and ghost(at), "not left to them")
        ghost(at).order_deconstruction(f)
        assert(not ghost(at) and works.parts[key].removed, "not taken out: " .. serpent.line(works.parts[key]))
        assert(again() == nil and not ghost(at), "put back against the player")
        local A = mod('autopilot_core').state(rec)
        storage.guard, A.home = nil, {x = 0, y = 0}
        local t = made("gun-turret", 1, -5) mod('guards').lost(t)
        local pos = t.position t.destroy()
        local turret = s.create_entity{name = "entity-ghost", inner_name = "gun-turret", position = pos, force = f}
        -- (A right click on the ghost is a player's mining of it: the same call as that event makes.)
        mod("guards").ghost_taken(turret)
        local place = mod('guard_places').at(s.index, f.index, pos)
        assert(place and not place.down and not place.stood, "the turret is still wanted: " .. serpent.line(place and place.down))
        storage.guard = nil"#,
    )
    .await?;
    // A guard's lost turret of a better quality: the pair that goes up asks for it (held_stack: the best held up to it). Space Age alone.
    run(
        "turret_quality",
        r#"if not prototypes.quality.uncommon then return end
        local D, A = mod('autopilot_defend'), mod('autopilot_core').state(rec)
        storage.guard, A.fails, A.home = nil, {}, {x = 0, y = 0}
        storage.keep_busy = storage.keep_busy or {} storage.keep_busy[rec.id] = true
        e.insert{name = "gun-turret", count = 2} e.insert{name = "gun-turret", quality = "uncommon", count = 2} e.insert{name = "firearm-magazine", count = 40}
        local t = s.create_entity{name = "gun-turret", quality = "uncommon", position = {1, 1}, force = f} rec.built[t.unit_number] = t
        mod('guards').lost(t) t.destroy()
        local a = D.defend(rec, {turrets = {}})
        assert(a and a.kind == "steps", serpent.line(a))
        for _, st in ipairs(a.args.steps) do assert(st.action ~= "place" or st.back == "uncommon", "it goes back as " .. tostring(st.back)) end
        storage.guard, storage.keep_busy[rec.id] = nil, nil"#,
    )
    .await?;
    // Given up and built by hand while a robot is on its way: one building, no ghost, the robot's item back in the network.
    if wanted("robots_overtaken") {
        let code = [
            NET,
            r#"local key, at = lose("wooden-chest", -20.5, 0.5) store.insert{name = "wooden-chest", count = 1}
            assert(again() == nil and ghost(at), "not left to them")
            e.insert{name = "wooden-chest", count = 1}
            storage.audit_robots = {at = at}"#,
        ]
        .concat();
        super::case_now(server, "robots_overtaken", &code).await?;
        wait_ticks(server, 60).await?;
        super::case_now(
            server,
            "robots_overtaken",
            r#"local at = storage.audit_robots.at
            local store = s.find_entities_filtered{name = "storage-chest"}[1]
            assert(store.get_item_count("wooden-chest") == 0, "no robot on its way yet")
            assert(mod('build_site').place(rec, {name = "wooden-chest", position = at}), "not built")"#,
        )
        .await?;
        wait_ticks(server, 1500).await?;
        super::case_now(
            server,
            "robots_overtaken",
            r#"local at = storage.audit_robots.at storage.audit_robots = nil
            assert(#s.find_entities_filtered{position = at, name = "wooden-chest"} == 1, "not one chest")
            assert(#s.find_entities_filtered{position = at, type = "entity-ghost"} == 0, "the ghost stayed")
            local back = 0
            for _, c in pairs(s.find_entities_filtered{name = "storage-chest"}) do back = back + c.get_item_count("wooden-chest") end
            assert(back == 1, "the robot's chest isn't back: " .. back)"#,
        )
        .await?;
    }
    // What the look costs where the robots can do nothing: no part is asked anything without a network that has some, a spot out of range
    // or without its item never whether it can be built on.
    run(
        "robots_asks",
        r#"local util, J = mod('util'), mod('jobs')
        e.insert{name = "stone-wall", count = 10}
        for i = 1, 5 do lose("stone-wall", i + 0.5, 0.5) end
        local can, share, asked, offered = util.can_build, J.robots_share, 0, 0
        util.can_build = function(...) asked = asked + 1 return can(...) end
        J.robots_share = function(r, things, ...) offered = offered + #things return share(r, things, ...) end
        local ok, err = pcall(function()
          local function look() works.robots, asked, offered = nil, 0, 0 local lost, n = parts.lost(works), 0 local theirs = J.robots_would(rec, works, lost)
            for _, x in ipairs(lost) do if not theirs[x[1]] then n = n + 1 end end return n end
          port.get_inventory(defines.inventory.roboport_robot).clear()
          assert(look() == 5 and asked == 0 and offered == 0, "no robots anywhere: " .. asked .. " " .. offered)
          local wall = made("stone-wall", 0.5, 5.5) wall.health = 100
          rec.defense = {} offered = 0
          assert(not next(J.robots_mend(rec, {wall})) and offered == 0, "mend with no robots: " .. offered)
          port.get_inventory(defines.inventory.roboport_robot).insert{name = "construction-robot", count = 5}
          assert(look() == 5 and asked == 0, "no walls in the network: " .. asked)
          store.insert{name = "stone-wall", count = 2}
          assert(look() == 3 and asked == 2, "two walls held: " .. asked)
          works.parts = {}
          lose("stone-wall", -50.5, 0.5)
          assert(look() == 1 and asked == 0 and offered == 0, "out of range: " .. asked .. " " .. offered)
        end)
        util.can_build, J.robots_share = can, share
        assert(ok, err)"#,
    )
    .await?;
    // And they do build it: what a robot put back is the part again, and the engineer's building.
    if wanted("robots_built") {
        let code = [
            NET,
            r#"local key, at = lose("wooden-chest", 0.5, 0.5) store.insert{name = "wooden-chest", count = 2}
            -- (And one of a player's that the works leaned on.)
            local theirs = put("wooden-chest", 2.5, 0.5) parts.bind(rec.id, works, theirs)
            local other = mod('parts').tile_key(theirs.position) parts.died(theirs) theirs.destroy()
            assert(again() == nil and ghost(at), "not left to them")
            storage.audit_robots = {works = works, key = key, other = other}"#,
        ]
        .concat();
        super::case_now(server, "robots_built", &code).await?;
        wait_ticks(server, 900).await?;
        super::case_now(
            server,
            "robots_built",
            r#"local t = storage.audit_robots storage.audit_robots = nil
            local part = t.works.parts[t.key]
            assert(part.unit, "the robots' building isn't the part")
            assert(rec.built[part.unit], "nor the engineer's")
            local other = t.works.parts[t.other]
            assert(other.unit and not rec.built[other.unit], "a player's building became the engineer's")
            assert((storage.robot_progress or {}) and next(storage.robot_progress or {}), "their work wasn't noted")"#,
        )
        .await?;
    }
    Ok(())
}
