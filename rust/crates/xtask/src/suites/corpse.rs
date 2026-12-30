//! The engineer's corpse on flat ground: after respawning it walks back for it by itself when the way is safe;
//! beside a worm it doesn't go, says why once, and the recover_corpse tool refuses unless forced.
use super::util::{Feed, flat, und, undefined};
use crate::harness::with_session;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;

mod full;
mod losses;
mod survival;
mod turn;
use survival::survive;

pub async fn run() -> R<()> {
    with_session("corpse", async |s| {
        s.server(StartOptions::port(ports::CORPSE), body).await?;
        s.server(StartOptions::port(ports::CORPSE), losses::losses)
            .await?;
        let pack = StartOptions {
            fixture_mods: vec![losses::pack_mod()],
            ..StartOptions::port(ports::CORPSE)
        };
        s.server(pack, losses::pack).await
    })
    .await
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
    // (Its owner isn't there: the line waits in the window for them, and the event says they have it to read.)
    let lines = mod_ctx(server, "local n = 0 for _, l in ipairs(storage.chat_log[0] or {}) do if serpent.line(l.text):find('corpse-got', 1, true) then n = n + 1 end end rcon.print(n)").await?;
    check_eq!(
        "corpse/safe",
        lines.trim(),
        "1",
        "told in the window while its owner is away"
    );
    check!(
        "corpse/safe",
        feed.of("corpse_recovered")[0]["data"]["told_owner"] == true,
        "and the event says so"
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
    server.lua("storage.test_worm=game.surfaces[1].create_entity{name=\"medium-worm-turret\",position={70,0},force=\"enemy\"} storage.test_worm.disabled_by_script=true").await?;
    // (A worm doesn't appear in a moment in play: what was kept of who is about, from before it, goes.)
    mod_ctx(server, "storage.kept_about=nil").await?;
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
        "^a risky way .*medium-worm-turret",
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

    // 3. The tool: an order goes by a risky way and says so; a sure death is refused, with force too.
    let asked = feed.game.tool("recover_corpse", json!({})).await?;
    check!(
        "corpse/tool",
        asked.ok && asked.result.to_string().contains("A risky way"),
        "asked, it goes and says the way is risky: {:?} {}",
        asked.result,
        asked.error
    );
    feed.game.tool("stop", json!({})).await?;
    server.lua("storage.test_worm.destroy() storage.test_worm=game.surfaces[1].create_entity{name=\"behemoth-worm-turret\",position={70,0},force=\"enemy\"} storage.test_worm.disabled_by_script=true").await?;
    for args in [json!({}), json!({"force": true})] {
        let refused = feed.game.tool("recover_corpse", args).await?;
        check!(
            "corpse/tool",
            !refused.ok
                && refused
                    .error
                    .contains("Not started: the trip to the corpse")
                && refused.error.contains("sure death"),
            "recover_corpse refuses a sure death: {:?} {}",
            refused.result,
            refused.error
        );
    }
    server.lua("storage.test_worm.destroy() storage.test_worm=game.surfaces[1].create_entity{name=\"medium-worm-turret\",position={70,0},force=\"enemy\"} storage.test_worm.disabled_by_script=true").await?;
    let forced = feed
        .game
        .tool("recover_corpse", json!({"force": true}))
        .await?;
    check!("corpse/tool", forced.ok, "it sets out: {}", forced.error);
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
        .lua("local s=game.surfaces[1] storage.test_spawner=s.create_entity{name='biter-spawner', position={138,100}, force='enemy'} storage.test_spawner.disabled_by_script=true for _, u in pairs(s.find_entities_filtered{type='unit', force='enemy'}) do u.destroy() end rcon.print(1)")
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
        .lua("storage.test_worm=game.surfaces[1].create_entity{name='behemoth-worm-turret', position={125,0}, force='enemy'} rcon.print(1)")
        .await?;
    // (Nor does this one: what was kept of who is about goes.)
    mod_ctx(server, "storage.kept_about=nil").await?;
    let walk = feed.game.tool("walk_to", json!({"x": 121, "y": 0})).await?;
    check!(
        "corpse/walk-hint",
        !walk.ok && walk.error.contains("recover_corpse"),
        "walk_to at the corpse names recover_corpse: {}",
        walk.error
    );
    survive(server, &mut feed).await?;
    turn::turned(server, &mut feed).await?;
    full::full_pack(server, &mut feed).await?;
    audit(server, &mut feed).await?;
    stopped(server, &mut feed).await?;
    println!("Corpse test passed.");
    Ok(())
}

/// The owner's chat line, by the mod's own way (the test's owner has no player).
const SAY: &str = "local f = game.forces.player local function say(t) mod('bridge_chat').player_says({index = 0, name = 'Owner', force = f, surface = game.surfaces[1], valid = true, connected = true, print = function() end}, t) end ";

/// What the engineer is at once it has looked for corpses again (every half second).
async fn looked(server: &Server) -> R<String> {
    tokio::time::sleep(Duration::from_secs(3)).await;
    Ok(mod_ctx(server, GOING).await?.trim().to_string())
}

async fn walking(server: &Server) -> R<()> {
    server
        .until("the walk back to the corpse", 60.0, async || {
            Ok((mod_ctx(server, GOING).await?.trim() == "recover").then_some(()))
        })
        .await
}

const GOING: &str = "local j = storage.engineers[0].job rcon.print(j and j.kind or 'idle')";

/// A stop leaves the corpses alone: said while it is dead, before a corpse is due or on the way, and after a death that follows,
/// until the owner says something, the autopilot is switched on or `recover_corpse` is asked for.
async fn stopped(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua("local s = game.surfaces[1] for _, e in pairs(s.find_entities_filtered{force = 'enemy'}) do e.destroy() end rcon.print(1)")
        .await?;
    // (Where the audit left the engineer isn't known: it is given a body first.)
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let die = "local c = storage.engineers[0].entity c.teleport({60, 60}) c.insert{name = 'stone-brick', count = 40} c.die() ";
    // (Stopped with no trip under way: the corpse it leaves isn't due for ten seconds yet.)
    mod_ctx(server, &format!("{SAY}say('carry on') {die}for _, c in ipairs(storage.engineers[0].corpses) do c.next_check = game.tick + 600 end rcon.print(1)")).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    mod_ctx(server, &format!("{SAY}say('stop') rcon.print(1)")).await?;
    tokio::time::sleep(Duration::from_secs(9)).await;
    let early = looked(server).await?;
    mod_ctx(
        server,
        &format!("{SAY}say('carry on') {die}say('stop') rcon.print(1)"),
    )
    .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let dead = looked(server).await?;
    mod_ctx(server, &format!("{die}rcon.print(1)")).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let again = looked(server).await?;
    check_eq!(
        "corpse/stopped",
        [early.as_str(), dead.as_str(), again.as_str()],
        ["idle"; 3],
        "stopped before the corpse was due, stopped while dead, a death after that: it doesn't go back by itself"
    );

    mod_ctx(server, &format!("{SAY}say('carry on') rcon.print(1)")).await?;
    walking(server).await?;
    feed.game.tool("stop", json!({})).await?;
    check_eq!(
        "corpse/stopped",
        looked(server).await?,
        "idle",
        "stopped on the way: it doesn't set out again"
    );
    mod_ctx(server, "mod('bridge_chat').set_busy(0, true) rcon.print(1)").await?;
    walking(server).await?;
    mod_ctx(
        server,
        "mod('bridge_chat').set_busy(0, false) rcon.print(1)",
    )
    .await?;
    feed.game.tool("stop", json!({})).await?;
    let asked = feed.game.tool("recover_corpse", json!({})).await?;
    check!(
        "corpse/stopped",
        asked.ok,
        "asked for, it goes: {}",
        asked.error
    );
    feed.game.tool("stop", json!({})).await?;
    check_eq!(
        "corpse/stopped",
        mod_ctx(
            server,
            "rcon.print(tostring(mod('stopped').holds(storage.engineers[0], 'corpse')))"
        )
        .await?
        .trim(),
        "true",
        "stopped again: held"
    );
    // The player's Stop to a living engineer with nothing lying holds for the death that follows it.
    mod_ctx(server, &format!("{SAY}say('carry on') for _, c in pairs(game.surfaces[1].find_entities_filtered{{type = 'character-corpse'}}) do c.destroy() end local r = storage.engineers[0] r.corpses, r.corpse = nil, nil say('stop') {die}rcon.print(1)")).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    let after = looked(server).await?;
    // The model's own `stop` with Autopilot on ends what is being done and holds nothing: the corpse is gone back for when due.
    mod_ctx(server, &format!("{SAY}say('carry on') mod('bridge_chat').set_busy(0, true) {die}for _, c in ipairs(storage.engineers[0].corpses) do c.next_check = game.tick + 600 end rcon.print(1)")).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.game.tool("stop", json!({})).await?;
    let mut tool = String::new();
    for _ in 0..200 {
        tool = mod_ctx(server, GOING).await?.trim().to_string();
        if tool == "recover" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    mod_ctx(
        server,
        "mod('bridge_chat').set_busy(0, false) rcon.print(1)",
    )
    .await?;
    check_eq!(
        "corpse/stopped",
        [after.as_str(), tool.as_str()],
        ["idle", "recover"],
        "a death after the player's Stop, and the model's stop with Autopilot on"
    );
    told_stopped(server, feed, die).await
}

/// A death while it is stopped, alone and in a fight's summary: no promise that it goes back by itself; it says why its things
/// stay there and what sends it, and its owner is told too.
async fn told_stopped(server: &Server, feed: &mut Feed, die: &str) -> R<()> {
    const NOTE: &str = "local n for _, ev in ipairs(storage.events) do if ev.engineer == 0 and ev.kind == 'engineer_died' then n = ev.data.note end end rcon.print(n or '')";
    mod_ctx(server, &format!("{SAY}say('stop') storage.engineers[0].deaths, storage.events = nil, {{}} \
        local G, W = mod('gui'), mod('where') local tell, who = G.tell, W.owner_player storage.said = {{}} \
        G.tell = function(_, text) storage.said[#storage.said + 1] = type(text) == 'table' and text[1] or text end W.owner_player = function() return {{connected = true}} end \
        {die}G.tell, W.owner_player = tell, who mod('deaths').QUIET = 60 rcon.print(1)")).await?;
    let alone = mod_ctx(server, NOTE).await?;
    let read = mod_ctx(server, "local n for _, ev in ipairs(storage.events) do if ev.engineer == 0 and ev.kind == 'engineer_died' then n = tostring(ev.data.told_owner) .. ' ' .. tostring(ev.data.act) end end rcon.print(n or '')").await?;
    check_eq!(
        "corpse/stopped-told",
        read.trim(),
        "true true",
        "the line is read, and there is still something to do"
    );
    let said = mod_ctx(
        server,
        "rcon.print(table.concat(storage.said, ' | ')) storage.said = nil",
    )
    .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    mod_ctx(server, &format!("{die}rcon.print(1)")).await?;
    let fight = server
        .until("the fight's summary", 30.0, async || {
            let note = mod_ctx(server, NOTE).await?;
            Ok(note.contains("in this fight").then_some(note))
        })
        .await?;
    mod_ctx(server, "mod('deaths').QUIET = 90 * 60 rcon.print(1)").await?;
    for (which, note) in [("alone", &alone), ("in a fight", &fight)] {
        check!(
            "corpse/stopped-told",
            !note.contains("by itself")
                && [
                    "stopped",
                    "new message",
                    "Autopilot turned on",
                    "recover_corpse"
                ]
                .iter()
                .all(|w| note.contains(w)),
            "{which}: it stays put and says why and what sends it: {note}"
        );
    }
    check!(
        "corpse/stopped-told",
        said.contains("ai-engineer-chat.corpse-held"),
        "and the owner reads it: {said}"
    );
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
