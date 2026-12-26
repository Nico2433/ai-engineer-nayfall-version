//! The cheat gate knows the app's setting engineer by engineer: each runs a model of its own.
use super::*;

/// An owner's two engineers, one whose model has cheats and one whose hasn't, polling in turn as the app does; letting the app
/// go; and a save from before, which kept one setting an owner.
pub(super) async fn per_engineer(server: &Server) -> R<()> {
    const CASE: &str = "cheats/engineers";
    server
        .raw("ch-app", "test_pair", json!({"owner": 31}))
        .await?;
    raw_ok(server, "test_player", json!({"index": 31, "name": "Kim"})).await?;
    for (id, x) in [(61, 30), (62, 40)] {
        let place = json!({"owner": 31, "id": id, "position": {"x": x, "y": 30}});
        raw_ok(server, "test_engineer", place).await?;
    }
    setting(server, "ai-engineer-allow-cheats", json!(true)).await?;
    let app = server.game("ch-app");
    let poll = async |id: i64, cheats: bool| {
        let p = json!({"after": 0, "cheats": cheats, "thinking": false, "build_after": 0, "engineer": id});
        app.call("poll", p).await
    };
    let cheat = async |id: i64| {
        let p = json!({"name": "cheat_items", "args": {"item": "iron-plate"}, "engineer": id});
        app.refused("tool", p).await.unwrap_or_default()
    };
    for (with, without) in [(61, 62), (62, 61)] {
        // The other's poll comes after it, then before it.
        for order in [[with, without], [without, with]] {
            for id in order {
                poll(id, id == with).await?;
            }
            check_eq!(
                CASE,
                cheat(with).await,
                "",
                "#{with} has cheats on, polled in order {order:?}"
            );
            check_match!(
                CASE,
                cheat(without).await,
                "Cheats are off",
                "#{without} has them off, polled in order {order:?}"
            );
        }
    }
    // Letting the app go leaves no setting of its on the engineers that stay.
    let kept = "rcon.print(tostring(storage.engineers[61].app_cheats) .. ' ' .. tostring(storage.engineers[62].app_cheats))";
    app.call("unpair", json!({})).await?;
    check_eq!(
        CASE,
        server.mod_lua(kept).await?.trim(),
        "nil nil",
        "no setting left behind"
    );
    // A save from before kept it by owner: moved onto the owner's engineers, once.
    let old = "storage.engineers[61].app_cheats = nil storage.options = {[31] = {cheats = true}} \
        local m = mod('engineer_migrate') m.migrate() m.migrate() \
        rcon.print(tostring(storage.options) .. ' ' .. tostring(storage.engineers[61].app_cheats) .. ' ' .. tostring(storage.engineers[62].app_cheats))";
    check_eq!(
        CASE,
        server.mod_lua(&format!("{PRELUDE} {old}")).await?.trim(),
        "nil true true",
        "an old save's setting"
    );
    setting(server, "ai-engineer-allow-cheats", json!(false)).await
}
