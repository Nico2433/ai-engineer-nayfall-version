//! The engineer's corpse on flat ground: after respawning it walks back for it by itself when the way is safe;
//! beside a worm it doesn't go, says why once, and the recover_corpse tool refuses unless forced.
use super::util::{Feed, flat, und, undefined};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("corpse", StartOptions::port(ports::CORPSE), body).await
}

const ENGINEER: &str = "game.surfaces[1].find_entities_filtered{type=\"character\"}[1]";
/// Forgets the test engineer's fight (its death storm), so the next death is told as a first.
const RESET: &str = "local r=storage.engineers[0] r.deaths=nil rcon.print(1)";

async fn corpses(server: &Server) -> R<f64> {
    Ok(crate::case::number(
        &server
            .lua("rcon.print(#game.surfaces[1].find_entities_filtered{type=\"character-corpse\"})")
            .await?,
    ))
}

async fn bricks(server: &Server) -> R<f64> {
    Ok(crate::case::number(
        &server
            .lua(&format!(
                "local c={ENGINEER} rcon.print(c and c.get_item_count(\"stone-brick\") or -1)"
            ))
            .await?,
    ))
}

async fn body(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("corpse-test"));
    server.lua("rcon.print(1)").await?;
    // Flat empty ground, no enemies, daylight.
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;

    // No corpse record: the mod says recover_corpse has nothing to do; with one, it doesn't.
    check_eq!(
        "corpse/tool-listing",
        feed.game.poll(0).await?["unavailable_tools"],
        json!(["recover_corpse"]),
        "no corpse: recover_corpse is unavailable"
    );

    // 1. Dies 40 tiles out with 50 bricks (nothing it crafts by itself uses them); respawns and goes back for them.
    feed.game.poll_turn(0, 4000).await?;
    server.lua(&format!("local c={ENGINEER} c.teleport({{40,0}}) c.insert{{name=\"stone-brick\",count=50}} c.die()")).await?;
    // The turn stamp is kept on the engineer's record while it has no body (a death): an answer without it would be taken for an
    // older save by the app (rewound.rs).
    check_eq!(
        "corpse/turn-stamp",
        (
            feed.game.poll_turn(0, 4001).await?["turn"].clone(),
            feed.game.poll_turn(0, 4002).await?["turn"].clone()
        ),
        (json!(4000), json!(4001)),
        "a body-less engineer still answers the stamp it held"
    );
    check_eq!(
        "corpse/safe",
        corpses(server).await?,
        1.0,
        "a corpse with the inventory"
    );
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?; // stands in for the respawn (the test owner has no player)
    check_eq!(
        "corpse/tool-listing",
        und(&feed.game.poll(0).await?, "unavailable_tools"),
        undefined(),
        "a corpse to go back for: recover_corpse is not listed"
    );
    feed.until(server, "the safe corpse recovered", 60.0, |f| {
        f.count("corpse_recovered") > 0
    })
    .await?;
    check_eq!(
        "corpse/safe",
        corpses(server).await?,
        0.0,
        "the corpse is gone"
    );
    let chars = server
        .lua("local o={} for _,c in pairs(game.surfaces[1].find_entities_filtered{type=\"character\"}) do o[#o+1]=c.unit_number..\"@\"..math.floor(c.position.x)..\":\"..c.get_item_count(\"stone-brick\") end rcon.print(table.concat(o,\" \"))")
        .await?;
    check!(
        "corpse/safe",
        bricks(server).await? >= 50.0,
        "its bricks are back: {chars}"
    );
    println!(
        "safe corpse: {}",
        feed.of("corpse_recovered")
            .first()
            .map(|e| e["data"].to_string())
            .unwrap_or_default()
    );

    // 2. Dies beside a worm: it doesn't go back, and says why once. (Each case is a fight of its own: a death soon after another is folded.)
    mod_ctx(server, RESET).await?;
    server.lua(&format!("local c={ENGINEER} c.teleport({{60,0}}) c.insert{{name=\"copper-plate\",count=30}} c.die()")).await?;
    server.lua("storage.test_worm=game.surfaces[1].create_entity{name=\"medium-worm-turret\",position={70,0},force=\"enemy\"} storage.test_worm.active=false").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.until(server, "the corpse_unsafe notice", 30.0, |f| {
        f.count("corpse_unsafe") > 0
    })
    .await?;
    let unsafe_data = feed.of("corpse_unsafe")[0]["data"].clone();
    println!("unsafe corpse: {unsafe_data}");
    check_match!(
        "corpse/unsafe",
        unsafe_data["danger"].as_str().unwrap_or(""),
        "^deadly: within reach of an enemy medium-worm-turret",
        "the danger is named"
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    let at: Value = server
        .lua_json(&format!(
            "local c={ENGINEER} rcon.print(helpers.table_to_json(c.position))"
        ))
        .await?;
    check!(
        "corpse/unsafe",
        at["x"].as_f64().unwrap_or(f64::NAN).abs() < 10.0,
        "it stayed away from the worm"
    );
    check_eq!(
        "corpse/unsafe",
        corpses(server).await?,
        1.0,
        "the corpse is still there"
    );

    // 3. The tool: refused with the reason, unless the owner said to try anyway.
    let refused = feed.game.tool("recover_corpse", json!({})).await?;
    check!(
        "corpse/tool",
        !refused.ok && refused.error.contains("Not started: the way to the corpse"),
        "recover_corpse refuses a deadly trip: {}",
        refused.error
    );
    let forced = feed
        .game
        .tool("recover_corpse", json!({"force": true}))
        .await?;
    check!("corpse/tool", forced.ok, "force starts it");
    server.lua("storage.test_worm.destroy()").await?;
    feed.until(server, "the forced trip", 60.0, |f| f.count("job_done") > 0)
        .await?;
    check_eq!(
        "corpse/tool",
        corpses(server).await?,
        0.0,
        "the forced trip took the corpse"
    );
    let none = feed.game.tool("recover_corpse", json!({})).await?;
    check!(
        "corpse/tool",
        !none.ok && none.error.contains("no corpse"),
        "nothing left to recover: {}",
        none.error
    );

    // Dying twice at a spot makes it deadly for a while: walking there is refused.
    server
        .lua(&format!("local c={ENGINEER} c.teleport({{-60,0}}) c.die()"))
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server
        .lua(&format!("local c={ENGINEER} c.teleport({{-60,0}}) c.die()"))
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    // (A warning, never a refusal on its own: nothing hostile is there.)
    let walk = feed.game.tool("walk_to", json!({"x": -60, "y": 0})).await?;
    check!(
        "corpse/died-twice",
        walk.ok,
        "a spot it died at twice, with nothing hostile there, is walked to: {}",
        walk.error
    );
    let a = super::util::modl(
        server,
        "local D = mod('danger') local a = D.assess(game.surfaces[1], {x = -60, y = 0}) rcon.print(a.level .. '|' .. tostring(a.warnings and a.warnings[1]))",
    )
    .await?;
    check_match!(
        "corpse/died-twice",
        a.trim(),
        "^safe\\|the engineer died here 2 times",
        "the deaths are a warning: {a}"
    );
    // A hostile force that isn't called "enemy" (a mod's natives) counts: the engineer's force's enemies, not the name.
    let a = super::util::modl(
        server,
        "local s = game.surfaces[1] local N = game.forces.natives or game.create_force('natives') \
         N.set_cease_fire(game.forces.player, false) game.forces.player.set_cease_fire(N, false) \
         local at = s.find_non_colliding_position('medium-worm-turret', {x = -60, y = 60}, 20, 2) \
         local w = s.create_entity{name = 'medium-worm-turret', position = at, force = N} \
         local D = mod('danger') local p = {x = at.x + 10, y = at.y} \
         local with = D.assess(s, p, game.forces.player).level local without = D.assess(s, p).level \
         w.destroy() rcon.print(with .. '|' .. without)",
    )
    .await?;
    check!(
        "corpse/natives",
        a.trim() == "deadly|safe",
        "a worm of a modded hostile force is counted for the engineer's force, not for the name enemy: {a}"
    );
    feed.game.tool("stop", json!({})).await?;

    // A corpse 38 tiles from a quiet spawner (no units out): recover_corpse goes, grabs it at once and comes back; a walk_to at a corpse in a
    // deadly spot says to use recover_corpse.
    server
        .lua(&format!("local c={ENGINEER} c.teleport({{100,100}}) c.insert{{name=\"stone-brick\",count=30}} c.die()"))
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server
        .lua("local s=game.surfaces[1] storage.test_spawner=s.create_entity{name='biter-spawner', position={138,100}, force='enemy'} storage.test_spawner.active=false for _, u in pairs(s.find_entities_filtered{type='unit', force='enemy'}) do u.destroy() end rcon.print(1)")
        .await?;
    // (A new spawner puts a unit out within a moment: those are cleared, so it is a quiet one.)
    tokio::time::sleep(Duration::from_millis(1500)).await;
    server.lua("for _, u in pairs(game.surfaces[1].find_entities_filtered{type='unit', force='enemy'}) do u.destroy() end rcon.print(1)").await?;
    // (The corpse at x, y: the older one at -60 holds more and an argument-less call would go there first, then here.)
    let go = feed
        .game
        .tool("recover_corpse", json!({"x": 100, "y": 100}))
        .await?;
    check!(
        "corpse/quiet-spawner",
        go.ok,
        "a quiet spawner 38 tiles away doesn't stop it: {}",
        go.error
    );
    server
        .until("the corpse of the quiet spot taken", 90.0, async || {
            let n = crate::case::number(&server.lua("rcon.print(#game.surfaces[1].find_entities_filtered{type='character-corpse', position={100,100}, radius=6})").await?);
            Ok((n == 0.0).then_some(()))
        })
        .await?;
    check_eq!(
        "corpse/quiet-spawner",
        crate::case::number(
            &server
                .lua("rcon.print(#game.surfaces[1].find_entities_filtered{type='character-corpse', position={100,100}, radius=6})")
                .await?
        ),
        0.0,
        "grabbed (older corpses of the other cases stand elsewhere)"
    );
    check_eq!(
        "corpse/quiet-spawner",
        bricks(server).await?,
        30.0,
        "with its bricks"
    );
    server
        .lua("storage.test_spawner.destroy() local e = game.surfaces[1].find_entities_filtered{type='character'}[1] e.teleport({0,0}) rcon.print(1)")
        .await?;
    server
        .lua(&format!("local c={ENGINEER} c.teleport({{120,0}}) c.insert{{name=\"stone-brick\",count=30}} c.die()"))
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server
        .lua("storage.test_worm=game.surfaces[1].create_entity{name='medium-worm-turret', position={125,0}, force='enemy'} rcon.print(1)")
        .await?;
    let walk = feed.game.tool("walk_to", json!({"x": 121, "y": 0})).await?;
    check!(
        "corpse/walk-hint",
        !walk.ok && walk.error.contains("recover_corpse"),
        "walk_to at the corpse names recover_corpse: {}",
        walk.error
    );
    survive(server, &mut feed).await?;
    audit(server, &mut feed).await?;
    println!("Corpse test passed.");
    Ok(())
}

/// A stand-in for the owner's player, so `respawn_dead` can act (a headless server has none).
const STAND_IN: &str = "local function stand_in(c) return {connected = c, force = game.forces.player, color = {1, 1, 1}, surface = game.surfaces[1]} end";
/// While it is dead: it doesn't go back for its corpses by itself when it respawns (the tests that call recover_corpse themselves).
const NO_AUTO: &str = "storage.engineers[0].corpse_forgotten = true rcon.print(1)";

/// Runs Lua in the mod's own context (`storage` there is the mod's; the console's `server.lua` has the scenario's).
async fn mod_ctx(server: &Server, code: &str) -> R<String> {
    super::util::modl(server, code).await
}

async fn deaths_of(server: &Server, expr: &str) -> R<String> {
    Ok(super::util::modl(
        server,
        &format!("local r = storage.engineers[0] local D = mod('deaths') rcon.print({expr})"),
    )
    .await?
    .trim()
    .to_string())
}

/// Everything the 0.2.79 survival fixes check, on the same flat ground: its own corpses (B), a fight that keeps killing it (A), who is
/// hostile (C) and where a wall goes (D).
async fn survive(server: &Server, feed: &mut Feed) -> R<()> {
    let clean = "local s=game.surfaces[1] \
        for _, u in pairs(s.find_entities_filtered{type={'unit','character-corpse','turret','unit-spawner','character'}}) do u.destroy() end \
        local r=storage.engineers[0] r.deaths=nil r.corpse=nil r.corpses=nil r.corpse_forgotten=nil \
        game.forces.player.set_cease_fire('enemy', false) game.forces.enemy.set_cease_fire('player', false) storage.aggressors=nil rcon.print(1)";
    feed.game.tool("stop", json!({})).await?;
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;

    // ---- B. It dies with its gear, then twice with nothing: the corpse with the gear is still the one it goes back for (the empty ones
    // aren't kept), by itself, and it brings everything back.
    feed.poll().await?;
    let recovered_before = feed.count("corpse_recovered");
    server.lua(&format!("local c={ENGINEER} c.teleport({{120,5}}) c.insert{{name=\"stone-brick\",count=80}} c.insert{{name=\"submachine-gun\",count=1}} c.die()")).await?;
    check_eq!(
        "survive/keep",
        corpses(server).await?,
        1.0,
        "the rich corpse stands"
    );
    mod_ctx(server, NO_AUTO).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    for _ in 0..2 {
        server
            .lua(&format!("local c={ENGINEER} c.teleport({{-60,5}}) c.die()"))
            .await?;
        mod_ctx(server, NO_AUTO).await?;
        feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    }
    check_eq!(
        "survive/keep",
        deaths_of(server, "#D.corpses(r)").await?,
        "1",
        "two empty-handed deaths added nothing to the list"
    );
    // (Then it goes by itself, as it always did.)
    mod_ctx(
        server,
        "storage.engineers[0].corpse_forgotten = nil rcon.print(1)",
    )
    .await?;
    feed.until(
        server,
        "the corpse with the gear recovered by itself",
        90.0,
        |f| f.count("corpse_recovered") > recovered_before,
    )
    .await?;
    check_eq!(
        "survive/keep",
        bricks(server).await?,
        80.0,
        "with its 80 bricks"
    );
    check_eq!(
        "survive/keep",
        deaths_of(server, "#D.corpses(r)").await?,
        "0",
        "and the list is empty again"
    );

    // ---- B. Several rich corpses: observe names them, recover_corpse with no arguments goes through all, one at x, y takes only that one,
    // and a corpse that isn't its own is never taken.
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.lua(&format!("local c={ENGINEER} c.teleport({{120,5}}) c.insert{{name=\"stone-brick\",count=80}} c.insert{{name=\"submachine-gun\",count=1}} c.die()")).await?;
    mod_ctx(server, NO_AUTO).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.lua(&format!("local c={ENGINEER} c.teleport({{-60,5}}) c.insert{{name=\"stone-brick\",count=30}} c.die()")).await?;
    mod_ctx(server, NO_AUTO).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    // (Nearer and richer than either, and nobody's of ours: another body's corpse.)
    server.lua("local s=game.surfaces[1] local o=s.create_entity{name='character', position={20,-5}, force='player'} o.insert{name='stone-brick',count=900} o.die() rcon.print(1)").await?;
    let forgot = feed
        .game
        .tool("recover_corpse", json!({"forget": true}))
        .await?;
    check!(
        "survive/list",
        forgot.ok && forgot.result["corpses_left"] == json!(2),
        "forget stops the automatic trip and says two corpses of its own still stand: {:?}",
        forgot.result
    );
    let seen = feed.game.tool("observe", json!({"radius": 8})).await?;
    let listed = seen.result["corpses"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    check!(
        "survive/list",
        listed.len() == 2
            && listed[0]["x"]
                .as_f64()
                .is_some_and(|x| (x - 120.0).abs() < 2.0)
            && listed[0]["items"].as_i64().unwrap_or(0) >= 80
            && listed[0]["gear"]
                .as_str()
                .is_some_and(|g| g.contains("submachine-gun")),
        "observe names its two corpses, the one with the gun first (where, items, gear, time left): {listed:?}"
    );
    let wrong = feed
        .game
        .tool("recover_corpse", json!({"x": 20, "y": -5}))
        .await?;
    check!(
        "survive/list",
        !wrong.ok && wrong.error.contains("None of the engineer's own corpses"),
        "the corpse of another body is not one of its own: {}",
        wrong.error
    );
    let jobs_done = feed.count("job_done");
    let go = feed.game.tool("recover_corpse", json!({})).await?;
    check!(
        "survive/list",
        go.ok,
        "recover_corpse with no arguments: {}",
        go.error
    );
    feed.until(server, "all its corpses recovered", 120.0, |f| {
        f.count("job_done") > jobs_done
    })
    .await?;
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"].clone())
        .unwrap_or_default();
    check!(
        "survive/list",
        bricks(server).await? == 110.0 && deaths_of(server, "#D.corpses(r)").await? == "0",
        "both of its corpses taken, one after the other (110 bricks): {result}"
    );
    let left = server
        .lua("rcon.print(#game.surfaces[1].find_entities_filtered{type='character-corpse', position={20,-5}, radius=3})")
        .await?;
    check_eq!(
        "survive/list",
        left.trim(),
        "1",
        "the other body's corpse is untouched"
    );
    // One at x, y.
    server.lua(&format!("local c={ENGINEER} c.teleport({{60,-20}}) c.insert{{name=\"stone-brick\",count=40}} c.die()")).await?;
    mod_ctx(server, NO_AUTO).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let jobs_done = feed.count("job_done");
    let one = feed
        .game
        .tool("recover_corpse", json!({"x": 61, "y": -19}))
        .await?;
    check!("survive/list", one.ok, "the corpse at x, y: {}", one.error);
    feed.until(server, "the corpse at x, y", 60.0, |f| {
        f.count("job_done") > jobs_done
    })
    .await?;
    check_eq!(
        "survive/list",
        bricks(server).await?,
        150.0,
        "its 40 bricks on top of the 110"
    );
    let none = feed.game.tool("recover_corpse", json!({})).await?;
    check!(
        "survive/list",
        !none.ok && none.error.contains("no corpse"),
        "nothing of its own left: {}",
        none.error
    );
    // A save from before the list: its single `corpse` record is taken in.
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.lua(&format!("local c={ENGINEER} c.teleport({{90,0}}) c.insert{{name=\"stone-brick\",count=20}} c.die()")).await?;
    mod_ctx(server, NO_AUTO).await?;
    super::util::modl(server, "local r = storage.engineers[0] local c = r.corpses[1] r.corpses = nil r.corpse = {entity = c.entity, position = c.position, surface = c.surface} rcon.print(1)").await?;
    check_eq!(
        "survive/migrate",
        deaths_of(server, "#D.corpses(r) .. '/' .. tostring(r.corpse)").await?,
        "1/nil",
        "the old single record becomes an entry of the list"
    );
    mod_ctx(server, clean).await?;

    // ---- A. A fight that keeps killing it: told once, with a count, not a wake per death.
    // (An engineer of its own with an owner, so `respawn_dead` has a player to answer to: a stand-in.)
    super::util::modl(
        server,
        &format!("{STAND_IN} local s = game.surfaces[1] local E = mod('engineer') mod('deaths').QUIET = 120 \
          local rec = E.create(77, s, game.forces.player, {{x = 100, y = 0}}, {{1, 1, 1}}, 'Fold test', 771) \
          for i = 1, 3 do \
            rec.entity.die() \
            E.respawn_dead(function() return stand_in(true) end) \
          end \
          local died, respawned = 0, 0 \
          for _, ev in ipairs(storage.events) do if ev.engineer == 771 then if ev.kind == 'engineer_died' then died = died + 1 elseif ev.kind == 'engineer_respawned' then respawned = respawned + 1 end end end \
          storage.test_fold = {{died = died, respawned = respawned, count = rec.deaths.fold.count}} rcon.print(1)"),
    )
    .await?;
    let state = super::util::modj(
        server,
        "rcon.print(helpers.table_to_json(storage.test_fold))",
    )
    .await?;
    check!(
        "survive/fold",
        state["died"] == json!(1) && state["respawned"] == json!(1) && state["count"] == json!(3),
        "three deaths in one fight: one engineer_died and one engineer_respawned so far, not a wake per death: {state}"
    );
    server
        .until("the folded deaths told once", 30.0, async || {
            let n = crate::case::number(
                &super::util::modl(server, "local n = 0 for _, ev in ipairs(storage.events) do if ev.engineer == 771 and ev.kind == 'engineer_died' then n = n + 1 end end rcon.print(n)").await?,
            );
            Ok((n >= 2.0).then_some(()))
        })
        .await?;
    let told = super::util::modj(server, "local last for _, ev in ipairs(storage.events) do if ev.engineer == 771 and ev.kind == 'engineer_died' then last = ev end end rcon.print(helpers.table_to_json(last.data))").await?;
    check!(
        "survive/fold",
        told["count"] == json!(3) && told["more"] == json!(2),
        "one event with the count (3 deaths, 2 more than told): {told}"
    );
    super::util::modl(
        server,
        "mod('deaths').QUIET = 90 * 60 local rec = storage.engineers[771] rec.entity.destroy() storage.engineers[771] = nil mod('util').roster_changed() rcon.print(1)",
    )
    .await?;
    // The spot: thirty behemoths round the spawn; the body is made outside every unit's vision plus a margin, not beside them.
    let spot = super::util::modj(
        server,
        "local s = game.surfaces[1] local E = mod('engineer') local made = {} \
         for i = 0, 29 do local u = s.create_entity{name = 'behemoth-biter', position = {x = -12 + (i % 6) * 5, y = -12 + math.floor(i / 6) * 5}, force = 'enemy'} u.commandable.set_command{type = defines.command.stop, ticks_to_wait = 3600 * 60} made[#made + 1] = u end \
         local function nearest(p) local d = math.huge for _, u in ipairs(made) do d = math.min(d, math.sqrt((u.position.x - p.x)^2 + (u.position.y - p.y)^2)) end return d end \
         local a, why_a, m_a = E.safe_respawn_spot(s, game.forces.player, {x = 0, y = 0}) \
         game.forces.player.set_cease_fire('enemy', true) \
         local c = E.safe_respawn_spot(s, game.forces.player, {x = 0, y = 0}) \
         game.forces.player.set_cease_fire('enemy', false) \
         rcon.print(helpers.table_to_json({a = nearest(a), c = nearest(c), why = why_a, m = m_a, reach = made[1].prototype.vision_distance or 30}))",
    )
    .await?;
    let reach = spot["reach"].as_f64().unwrap_or(30.0);
    check!(
        "survive/spot",
        spot["a"].as_f64().unwrap_or(0.0) >= reach + 9.9
            && spot["why"] == json!("away from them")
            && spot["m"].as_f64().unwrap_or(-1.0) >= 0.0,
        "the respawn spot is outside every behemoth's vision plus a margin, not beside them: {spot}"
    );
    check!(
        "survive/spot",
        spot["c"].as_f64().unwrap_or(0.0) >= reach + 9.9,
        "with the player force at cease-fire toward the biters (they still attack) the spot is just as clear: {spot}"
    );

    // ---- No automatic trip for a corpse while hostile units are near it; it goes once they are gone.
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.lua(&format!("local c={ENGINEER} c.teleport({{150,0}}) c.insert{{name=\"stone-brick\",count=30}} c.die()")).await?;
    mod_ctx(server, "local u = game.surfaces[1].create_entity{name = 'behemoth-biter', position = {150, 42}, force = 'enemy'} u.commandable.set_command{type = defines.command.stop, ticks_to_wait = 3600 * 60} storage.test_biter = u rcon.print(1)").await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    tokio::time::sleep(Duration::from_secs(4)).await;
    let at: Value = server
        .lua_json(&format!(
            "local c={ENGINEER} rcon.print(helpers.table_to_json(c.position))"
        ))
        .await?;
    check!(
        "survive/near",
        at["x"].as_f64().unwrap_or(f64::NAN).abs() < 10.0 && corpses(server).await? == 1.0,
        "a behemoth 42 tiles from the corpse (outside danger's own 30): it stays away from it: {at}"
    );
    mod_ctx(server, "storage.test_biter.destroy() for _, c in ipairs(storage.engineers[0].corpses) do c.next_check = 0 end rcon.print(1)").await?;
    let recovered_before = feed.count("corpse_recovered");
    feed.until(server, "the trip once they are gone", 90.0, |f| {
        f.count("corpse_recovered") > recovered_before
    })
    .await?;

    // ---- C. One rule for who is hostile: a force our side holds fire against still counts when it is at war with us (the biters
    // are), and a unit that attacks something of ours counts from then on, whatever its force.
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let c1 = super::util::modj(
        server,
        "local s = game.surfaces[1] local H = mod('enemies') local P = game.forces.player \
         local u = s.create_entity{name = 'behemoth-biter', position = {20, 20}, force = 'enemy'} u.commandable.set_command{type = defines.command.stop, ticks_to_wait = 3600 * 60} \
         P.set_cease_fire('enemy', true) local one = H.hostile(P, u) \
         local N = game.forces.hush or game.create_force('hush') N.set_cease_fire(P, true) P.set_cease_fire(N, true) \
         local q = s.create_entity{name = 'small-biter', position = {22, 20}, force = N} q.commandable.set_command{type = defines.command.stop, ticks_to_wait = 3600 * 60} \
         local two = H.hostile(P, q) \
         storage.test_units = {u, q} rcon.print(helpers.table_to_json({cease_fire_ours = one, peaceful = two}))",
    )
    .await?;
    check!(
        "survive/hostile",
        c1["cease_fire_ours"] == json!(true) && c1["peaceful"] == json!(false),
        "biters count though our side holds fire; a force at peace with us doesn't: {c1}"
    );
    let seen = feed.game.tool("observe", json!({"radius": 32})).await?;
    check!(
        "survive/hostile",
        seen.result["enemies"]["biters"] == json!(1),
        "observe counts the hostile one only: {:?}",
        seen.result["enemies"]
    );
    let hunt = feed
        .game
        .tool("clear", json!({"x": 20, "y": 20, "radius": 32}))
        .await?;
    check!(
        "survive/hostile",
        hunt.ok,
        "clear at the biters starts (it hunts loose units with no nests): {}",
        hunt.error
    );
    feed.game.tool("stop", json!({})).await?;
    super::util::modl(
        server,
        "local s = game.surfaces[1] local P = game.forces.player local N = game.forces.hush \
         local q = s.create_entity{name = 'small-biter', position = {22, 24}, force = N} q.commandable.set_command{type = defines.command.stop, ticks_to_wait = 3600 * 60} storage.test_units[2] = q \
         local w = s.create_entity{name = 'stone-wall', position = {24.5, 20.5}, force = P} storage.test_wall = w \
         w.damage(50, N, 'physical', q, q) rcon.print(1)",
    )
    .await?;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let c2 = super::util::modj(
        server,
        "local H = mod('enemies') local P = game.forces.player local q = storage.test_units[2] local after = q.valid and H.hostile(P, q) local seen = serpent.line({valid = q.valid, ag = storage.aggressors, wall = storage.test_wall.valid and storage.test_wall.health}) \
         for _, u in ipairs(storage.test_units) do if u.valid then u.destroy() end end if storage.test_wall.valid then storage.test_wall.destroy() end storage.aggressors = nil P.set_cease_fire('enemy', false) \
         rcon.print(helpers.table_to_json({after = after, seen = seen}))",
    )
    .await?;
    check!(
        "survive/hostile",
        c2["after"] == json!(true),
        "a unit that hits something of ours is hostile from then on: {c2}"
    );

    // ---- D. A wall at whole-number x after one a tile to its west: the tile it snaps to, not the neighbour's, is what is looked at.
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.lua(&format!("local c={ENGINEER} c.teleport({{12,4}}) c.insert{{name=\"stone-wall\",count=4}} rcon.print(1)")).await?;
    let jobs_done = feed.count("job_done");
    let first = feed
        .game
        .tool("place", json!({"item": "stone-wall", "x": 12, "y": 8}))
        .await?;
    check!("survive/place", first.ok, "first wall: {}", first.error);
    feed.until(server, "the first wall", 30.0, |f| {
        f.count("job_done") > jobs_done
    })
    .await?;
    let second = feed
        .game
        .tool("place", json!({"item": "stone-wall", "x": 13, "y": 8}))
        .await?;
    check!(
        "survive/place",
        second.ok,
        "a wall at x=13 right after one at x=12 isn't 'already there': {}",
        second.error
    );
    feed.until(server, "the second wall", 30.0, |f| {
        f.count("job_done") > jobs_done + 1
    })
    .await?;
    let walls = server
        .lua("rcon.print(#game.surfaces[1].find_entities_filtered{name='stone-wall', position={13.5,8.5}, radius=0.4})")
        .await?;
    check_eq!(
        "survive/place",
        walls.trim(),
        "1",
        "the second wall stands on its own tile (13.5, 8.5)"
    );
    let again = feed
        .game
        .tool("place", json!({"item": "stone-wall", "x": 13, "y": 8}))
        .await?;
    check!(
        "survive/place",
        !again.ok && again.error.contains("already at"),
        "the same tile twice still is: {}",
        again.error
    );
    server.lua("for _, w in pairs(game.surfaces[1].find_entities_filtered{name='stone-wall'}) do w.destroy() end rcon.print(1)").await?;
    Ok(())
}

/// The pre-release audit's checks for the core/crew side: two corpses near each other asked for by x, y; an engineer removed with
/// map tags; an aggressor of one force that isn't another's; and what the engine's own enemy search says under a one-way cease-fire.
async fn audit(server: &Server, feed: &mut Feed) -> R<()> {
    perf_cost(server, feed).await?;
    let clean = "local s=game.surfaces[1] for _, u in pairs(s.find_entities_filtered{type={'unit','character-corpse','turret','unit-spawner','character'}}) do u.destroy() end \
        local r=storage.engineers[0] r.deaths=nil r.corpse=nil r.corpses=nil r.corpse_forgotten=nil rcon.print(1)";
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;

    // Two corpses 3 tiles apart: recover_corpse at x, y takes that one, and the job doesn't end before it (the grab takes the nearest in reach).
    for (x, n) in [(100, 50), (103, 60)] {
        server.lua(&format!("local c={ENGINEER} c.teleport({{{x},40}}) c.insert{{name=\"stone-brick\",count={n}}} c.die()")).await?;
        mod_ctx(server, NO_AUTO).await?;
        feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    }
    let jobs_done = feed.count("job_done");
    let go = feed
        .game
        .tool("recover_corpse", json!({"x": 100, "y": 40}))
        .await?;
    check!("audit/two", go.ok, "recover_corpse at x, y: {}", go.error);
    feed.until(server, "the corpse at x, y", 90.0, |f| {
        f.count("job_done") > jobs_done
    })
    .await?;
    let left = mod_ctx(server, "local r = storage.engineers[0] local o = {} for _, c in ipairs(mod('deaths').corpses(r)) do o[#o+1] = math.floor(c.position.x) end rcon.print(table.concat(o, ','))").await?;
    check!(
        "audit/two",
        !left.trim().split(',').any(|x| x == "100"),
        "the corpse asked for at x 100 is taken (left: {left})"
    );
    mod_ctx(server, clean).await?;

    // An engineer removed with map tags: the tags leave the map and the records go.
    let tags = super::util::modj(
        server,
        "local s = game.surfaces[1] local E = mod('engineer') local rec = E.create(78, s, game.forces.player, {x = 0, y = 30}, {1, 1, 1}, 'Tag test', 772) \
         local before = #game.forces.player.find_chart_tags(s) \
         mod('marks').put(rec, {action = 'tag', x = 5, y = 30, text = 'mine'}) \
         local mid = #game.forces.player.find_chart_tags(s) \
         assert(mod('roster').remove_engineer(772)) \
         rcon.print(helpers.table_to_json({before = before, mid = mid, after = #game.forces.player.find_chart_tags(s), own = (storage.own_tags or {})[772] ~= nil, ticks = (storage.mark_ticks or {})[772] ~= nil}))",
    )
    .await?;
    check!(
        "audit/tags",
        tags["mid"].as_i64() == Some(tags["before"].as_i64().unwrap_or(-9) + 1)
            && tags["after"] == tags["before"]
            && tags["own"] == json!(false)
            && tags["ticks"] == json!(false),
        "its tag goes with it, and own_tags and mark_ticks are dropped: {tags}"
    );

    // An aggressor is one force's: forces at peace with each other, one hits a wall of the first.
    let ag = super::util::modj(
        server,
        "local H = mod('enemies') local A = game.forces.audit_a or game.create_force('audit_a') local B = game.forces.audit_b or game.create_force('audit_b') \
         local N = game.forces.audit_n or game.create_force('audit_n') \
         for _, x in ipairs({A, B, N}) do for _, y in ipairs({A, B, N}) do if x ~= y then x.set_cease_fire(y, true) end end end \
         local before = H.hostile_force(A, N) H.note_aggressor(A, N) \
         rcon.print(helpers.table_to_json({before = before, a = H.hostile_force(A, N), b = H.hostile_force(B, N), listed_a = #H.forces(A), listed_b = #H.forces(B)})) \
         storage.aggressors = nil",
    )
    .await?;
    check!(
        "audit/aggressor",
        ag["before"] == json!(false)
            && ag["a"] == json!(true)
            && ag["b"] == json!(false)
            && ag["listed_a"].as_i64() > ag["listed_b"].as_i64(),
        "what attacked force A is hostile to A and not to B: {ag}"
    );

    // What the engine's own enemy search does under a one-way cease-fire (our side holds fire, the biters still attack).
    let eng = super::util::modj(
        server,
        "local s = game.surfaces[1] local P = game.forces.player local u = s.create_entity{name = 'small-biter', position = {30, 60}, force = 'enemy'} \
         u.commandable.set_command{type = defines.command.stop, ticks_to_wait = 3600 * 60} \
         local at = {x = 30, y = 50} local plain = s.find_nearest_enemy{position = at, max_distance = 50, force = P} ~= nil \
         P.set_cease_fire('enemy', true) \
         local one_way = s.find_nearest_enemy{position = at, max_distance = 50, force = P} ~= nil \
         local units = #s.find_enemy_units(at, 50, P) \
         P.set_cease_fire('enemy', false) u.destroy() \
         rcon.print(helpers.table_to_json({plain = plain, one_way = one_way, units = units}))",
    )
    .await?;
    println!("engine enemy search, one-way cease-fire: {eng}");
    check!(
        "audit/engine",
        eng["plain"] == json!(true) && eng["one_way"] == json!(false) && eng["units"] == json!(1),
        "under a one-way cease-fire the engine's find_nearest_enemy sees no one (enemies.near is used instead), find_enemy_units still does: {eng}"
    );
    Ok(())
}

/// What the idle slots cost a tick with eight corpses and 60 hostile units about (printed, not asserted: it depends on the host): the corpse
/// check (30-tick slot) with nothing due and with every corpse due, the deaths slot, and the respawn spot with the spawn inside their reach.
async fn perf_cost(server: &Server, feed: &mut Feed) -> R<()> {
    let clean = "local s=game.surfaces[1] for _, u in pairs(s.find_entities_filtered{type={'unit','character-corpse','turret','unit-spawner','character'}}) do u.destroy() end \
        local r=storage.engineers[0] r.deaths=nil r.corpse=nil r.corpses=nil r.corpse_forgotten=nil rcon.print(1)";
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let out = mod_ctx(
        server,
        "local s = game.surfaces[1] local r = storage.engineers[0] local C, D, E = mod('corpse'), mod('deaths'), mod('engineer') \
         local function stand(p) local c = s.create_entity{name = 'character', position = p, force = 'player'} c.insert{name = 'stone-brick', count = 50} c.die() \
           return s.find_entities_filtered{type = 'character-corpse', position = p, radius = 3}[1] end \
         r.corpses = {} \
         for i = 1, 8 do local c = stand({x = 80 + i * 25, y = -90 + i * 20}) r.corpses[i] = {entity = c, position = {x = c.position.x, y = c.position.y}, surface = s.name, tick = game.tick, items = 50, gear = {}} end \
         for i = 0, 59 do local a = i * 0.7 local d = i < 30 and (8 + i) or (160 + (i - 30) * 3) \
           local u = s.create_entity{name = 'behemoth-biter', position = {x = d * math.cos(a), y = d * math.sin(a)}, force = 'enemy'} \
           if u then u.commandable.set_command{type = defines.command.stop, ticks_to_wait = 3600 * 60} end end \
         local function time(f, n) local acc = helpers.create_profiler(true) for _ = 1, n do local p = helpers.create_profiler() f() p.stop() acc.add(p) end return acc end \
         local n = 100 \
         for _, c in ipairs(r.corpses) do c.next_check = game.tick + 600000 end \
         local none = time(function() C.tick() end, n) \
         local all = time(function() for _, c in ipairs(r.corpses) do c.next_check = 0 end C.tick() end, n) \
         r.deaths = {fold = {count = 3, first = 0, last = game.tick, told = 0, told_count = 3}} \
         local slot = time(function() D.tick() end, n) \
         local spot = time(function() E.safe_respawn_spot(s, game.forces.player, {x = 0, y = 0}) end, 20) \
         r.corpses = nil r.deaths = nil \
         rcon.print({'', 'ms per call over ', n, ' (20 for the spot): corpse tick, nothing due ', none, ' | every corpse due ', all, ' | deaths slot ', slot, ' | respawn spot ', spot})",
    )
    .await?;
    println!("PERF {out}");
    mod_ctx(server, clean).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    Ok(())
}
