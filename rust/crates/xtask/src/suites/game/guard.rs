//! A handler that raises costs a line in the log and one in the chat, not the game (core/guard.lua).
use super::*;
use crate::suites::util::{modj, wait_ticks};

/// Each kind of registration made to raise: an event, two calls of a tick, a remote function and the app's command. The
/// engineer's owner is a stand-in (a headless game has no player).
pub(super) async fn a_broken_handler_goes_on(c: &Ctx<'_>) -> R<()> {
    modj(
        c.server,
        concat!(
            "local G, rec = mod('guard'), storage.engineers[0] storage.said = {} ",
            "guard_case = {owner = rec.owner, player = G.player, built = mod('parts').built, gui = mod('gui').tick, ",
            "director = mod('director').tick, handle = mod('bridge').handle, after = 0} rec.owner = 901 ",
            "G.player = function(i) if i == 901 then return {connected = true, print = function(m) storage.said[#storage.said + 1] = m[2] end} end end ",
            // (A table's address in the error: it is another one on each machine, and must not be kept.)
            "mod('parts').built = function() error('on purpose ' .. tostring({})) end ",
            "mod('gui').tick = function() error('on purpose gui') end ",
            "mod('director').tick = function(e) guard_case.after = guard_case.after + 1 return guard_case.director(e) end ",
            "local s = game.surfaces[1] local at = s.find_non_colliding_position('wooden-chest', rec.entity.position, 20, 1) ",
            "local chest = s.create_entity{name = 'wooden-chest', position = at, force = rec.entity.force} ",
            "script.raise_script_built{entity = chest} script.raise_script_built{entity = chest} chest.destroy() ",
            "remote.call('ai-engineer-vehicles', 'on_entity_replaced', nil) ",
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
            "mod('director').tick, mod('bridge').handle = was.director, was.handle ",
            "local kept = {} for what in pairs(storage.told_broke[901]) do kept[#kept + 1] = what end table.sort(kept) ",
            "table.sort(storage.said) storage.engineers[0].owner = was.owner ",
            "rcon.print(helpers.table_to_json({said = storage.said, kept = kept, after = was.after})) ",
            "storage.said, storage.told_broke, guard_case = nil, nil, nil"
        ),
    )
    .await?;
    let broke = json!([
        "/aie",
        "ai-engineer-vehicles.on_entity_replaced",
        "on_tick gui",
        "script_raised_built/script_raised_revive"
    ]);
    check_eq!("game/guard-said-once", got["said"], broke, "{got}");
    check_eq!("game/guard-kept", got["kept"], broke, "{got}");
    check!(
        "game/guard-tick-goes-on",
        int(&got["after"]) >= 20,
        "the calls after the broken one still ran: {got}"
    );
    check!(
        "game/guard-command-answers",
        reply.contains(r#""ok":false"#) && reply.contains("on purpose aie"),
        "the app is told: {reply}"
    );
    // What any suite makes of these lines: each fails it (taken here, so that this one goes on).
    let faults = c.server.faults().await.err().unwrap_or_default();
    for what in broke.as_array().into_iter().flatten() {
        let line = format!(
            "{} raised an unexpected error",
            what.as_str().unwrap_or_default()
        );
        check!(
            "game/guard-fails-suites",
            faults.contains(&line),
            "{faults}"
        );
    }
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
