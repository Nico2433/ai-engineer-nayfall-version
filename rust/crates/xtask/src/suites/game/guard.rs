//! A handler that raises costs a line in the log and one in the chat, not the game (core/guard.lua).
use super::*;
use crate::suites::util::{modj, wait_ticks};

/// Each kind of registration made to raise: an event, two calls of a tick, a remote function and the app's command; and what
/// is caught elsewhere: a pass over the engineers, an app's request. First in the order is an engineer without an owner, which
/// the game has no player for and raises on; the one after it has a stand-in (a headless game has no player), and hears.
pub(super) async fn a_broken_handler_goes_on(c: &Ctx<'_>) -> R<()> {
    c.game
        .call("test_engineer", json!({"owner": 7, "id": 9}))
        .await?;
    modj(
        c.server,
        concat!(
            "local G = mod('guard') storage.said = {} assert(storage.engineers[0].owner == 0 and mod('util').engineer_order()[1] == 0) ",
            "guard_case = {player = G.player, built = mod('parts').built, gui = mod('gui').tick, ",
            "director = mod('director').tick, handle = mod('bridge').handle, run = mod('tools').run, after = 0} ",
            "G.player = function(i) assert(i > 0, 'no player 0') if i == 7 then return {connected = true, print = function(m) storage.said[#storage.said + 1] = m[2] end} end end ",
            "mod('tools').run = function() error('on purpose request') end ",
            "rcon.print('{}')"
        ),
    )
    .await?;
    // (An app's request first: after it the command itself is broken.)
    let asked = c.game.tool("observe", json!({})).await?;
    modj(
        c.server,
        concat!(
            "local u, rec = mod('util'), storage.engineers[0] ",
            // (A table's address in the error: it is another one on each machine, and must not be kept.)
            "mod('parts').built = function() error('on purpose ' .. tostring({})) end ",
            "mod('gui').tick = function() error('on purpose gui') end ",
            "mod('director').tick = function(e) guard_case.after = guard_case.after + 1 return guard_case.director(e) end ",
            "local s = game.surfaces[1] local at = s.find_non_colliding_position('wooden-chest', rec.entity.position, 20, 1) ",
            "local chest = s.create_entity{name = 'wooden-chest', position = at, force = rec.entity.force} ",
            "script.raise_script_built{entity = chest} script.raise_script_built{entity = chest} chest.destroy() ",
            "remote.call('ai-engineer-vehicles', 'on_entity_replaced', nil) ",
            "for _ = 1, 2 do u.guarded('the test pass', 0, function() error('on purpose pass') end) end ",
            // (Two catches of one line of ours, then an expected end and work of one machine alone: one line in the chat in all.)
            "u.unexpected('first thing', '__m__/scripts/x.lua:5: on purpose same line') ",
            "u.unexpected('second thing', '__m__/scripts/x.lua:5: on purpose same line') ",
            "u.unexpected('an end', {expected = true, message = 'on purpose end'}) ",
            "mod('guard').call_local('local work', function() u.unexpected('inner', 'on purpose inner') end) ",
            // (Thrown inside a module of ours and caught in a pass, told to nobody: the log alone says the way there.)
            "mod('guard').call_local('local work', function() u.guarded('the deep pass', 0, function() u.during({}, 'k', 1, error, 'on purpose deep') end) end) ",
            "mod('bridge').handle = function() error('on purpose aie') end ",
            "rcon.print('{}')"
        ),
    )
    .await?;
    let reply = c.server.command_raw("/aie {}").await?;
    wait_ticks(c.server, 30).await?;
    let got = modj(
        c.server,
        concat!(
            "local G, was = mod('guard'), guard_case ",
            "G.player, mod('parts').built, mod('gui').tick = was.player, was.built, was.gui ",
            "mod('director').tick, mod('bridge').handle, mod('tools').run = was.director, was.handle, was.run ",
            "local kept = {} for what in pairs(storage.told_broke[7]) do ",
            "kept[#kept + 1] = (what:gsub('^.*/scripts/', ''):gsub(':%d+$', '')) end table.sort(kept) ",
            "table.sort(storage.said) ",
            "rcon.print(helpers.table_to_json({said = storage.said, kept = kept, after = was.after, name = storage.engineers[0].name})) ",
            "storage.said, storage.told_broke, guard_case = nil, nil, nil"
        ),
    )
    .await?;
    modj(
        c.server,
        "assert(mod('roster').remove_engineer(9)) rcon.print('{}')",
    )
    .await?;
    let name = got["name"].as_str().unwrap_or_default();
    check_eq!(
        "game/guard-said-once",
        got["said"],
        json!([
            "/aie",
            "ai-engineer-vehicles.on_entity_replaced",
            "first thing",
            "on_tick gui",
            format!("request tool observe of {name}"),
            "script_raised_built/script_raised_revive",
            format!("the test pass of {name}")
        ]),
        "{got}"
    );
    // (The line of ours where the error names one, else what broke; never its words.)
    check_eq!(
        "game/guard-kept",
        got["kept"],
        json!([
            "/aie",
            "crew/vehicle_route.lua",
            "on_tick gui",
            "request tool observe",
            "script_raised_built/script_raised_revive",
            "the test pass",
            "x.lua"
        ]),
        "{got}"
    );
    check!(
        "game/guard-tick-goes-on",
        int(&got["after"]) >= 20,
        "the calls after the broken one still ran: {got}"
    );
    check!(
        "game/guard-command-answers",
        reply.contains(r#""ok":false"#) && reply.contains("on purpose aie") && !asked.ok,
        "the app is told: {reply}; {}",
        asked.error
    );
    // What any suite makes of these lines: each fails it (taken here, so that this one goes on).
    let faults = c.server.faults().await.err().unwrap_or_default();
    for what in [
        "/aie",
        "ai-engineer-vehicles.on_entity_replaced",
        "on_tick gui",
        "script_raised_built/script_raised_revive",
        "the test pass of engineer #0",
        "request tool observe",
        "inner",
    ] {
        let line = format!("{what} raised an unexpected error");
        check!(
            "game/guard-fails-suites",
            faults.contains(&line),
            "{what}: {faults}"
        );
    }
    let log = c.server.log();
    let line = |what: &str| {
        let what = format!("{what} raised an unexpected error");
        log.lines().find(|l| l.contains(&what)).unwrap_or_default()
    };
    for (what, frame) in [
        ("request tool observe", "bridge.lua:"),
        ("the deep pass of engineer #0", "util.lua:"),
    ] {
        check!(
            "game/guard-says-where",
            line(what)
                .split(" | from ")
                .nth(1)
                .is_some_and(|way| way.contains(frame)),
            "{what}: {}",
            line(what)
        );
    }
    check!(
        "game/guard-says-where",
        !asked.error.contains(" | from "),
        "in the log only: {}",
        asked.error
    );
    check!(
        "game/guard-nothing-else",
        faults
            .lines()
            .filter(|l| l.contains("unexpected error"))
            .all(|l| l.contains("on purpose") || l.contains("on_entity_replaced")),
        "{faults}"
    );
    Ok(())
}
