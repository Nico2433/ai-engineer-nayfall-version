//! Where the owner is and what the sources say.
use super::*;

/// The owner in the map editor (no character) is still here for give and come_to_me; a dead engineer's respawn avoids enemies; pings are told
/// newest first with the current request's marked; the chests the engineer may take from are its own, those in memory and those the owner
/// pinged in this request (the setting off), never the base's others; take and insert say why they fail.
pub(super) async fn owner_presence_and_sources(c: &Ctx<'_>) -> R<()> {
    let raw = crate::suites::util::modl(
        c.server,
        &r#"local ok, err = pcall(function() local J = mod("jobs") local M = mod("marks") local E = mod("engineer") local memory = mod("memory") local rec = storage.engineers[0] local e = rec.entity local s = e.surface local f = e.force local out = {}
        local function chest(x, y, item, n) local c = s.create_entity{name = "wooden-chest", position = {x, y}, force = f} if item then c.insert{name = item, count = n} end return c end
        local editor = {connected = true, valid = true, surface = s, position = {x = 5, y = 5}, controller_type = defines.controllers.editor}
        out.present_editor = J.present(rec, editor) == editor
        out.present_offline = J.present(rec, {connected = false, valid = true, surface = s, position = {x = 5, y = 5}}) == nil
        local spawn = f.get_spawn_position(s)
        local worm = s.create_entity{name = "medium-worm-turret", position = {spawn.x + 6, spawn.y + 6}, force = "enemy"}
        local at, why = E.safe_respawn_spot(s, f, spawn)
        out.respawn_moved = why ~= nil and math.sqrt((at.x - worm.position.x) ^ 2 + (at.y - worm.position.y) ^ 2) > 35
        worm.destroy()
        local at2, why2 = E.safe_respawn_spot(s, f, spawn)
        out.respawn_home = why2 == nil and at2.x == spawn.x
        local far = {x = 120, y = 120}
        local pinged = chest(far.x, far.y, "rocket-fuel", 30) local pinged_beside = chest(far.x + 2, far.y, "rocket-fuel", 20)
        local base = chest(far.x + 40, far.y, "rocket-fuel", 50) local given = chest(far.x, far.y + 40, "rocket-fuel", 10)
        local function count() return #J.allowed_chests(rec, "rocket-fuel") end
        out.before = count()
        storage.pings = storage.pings or {}
        storage.pings[0] = storage.pings[0] or {}
        table.insert(storage.pings[0], {by = "Owner", index = 0, force = f.name, x = far.x, y = far.y, surface = s.name, tick = game.tick})
        storage.request_since = storage.request_since or {} storage.request_since[0] = game.tick - 60
        out.pinged = count()
        memory.designate(rec, given, "storage")
        out.with_memory = count()
        storage.request_since[0] = game.tick + 600
        out.old_ping = count()
        storage.pings[0] = {{by = "Owner", index = 0, force = f.name, x = 1, y = 1, surface = s.name, tick = game.tick - 6840}, {by = "Owner", index = 0, force = f.name, x = 2, y = 2, surface = s.name, tick = game.tick}}
        storage.msg_tick = storage.msg_tick or {} storage.msg_tick[0] = game.tick - 3000
        out.annotated = M.annotate(0, 0, "go there")
        f.chart(s, {{641, 641}, {670, 670}})
        s.request_to_generate_chunks({680, 665}, 5) s.force_generate_chunk_requests()
        for _, n in ipairs(s.find_entities_filtered{area = {{520, 520}, {830, 830}}, force = "enemy"}) do n.destroy() end
        s.create_entity{name = "biter-spawner", position = {675, 665}, force = "enemy"}
        local c1 = chest(160, 160, "rocket-fuel", 5) local c2 = chest(170, 170, "rocket-fuel", 5) local c3 = chest(180, 180, "rocket-fuel", 5)
        storage.pings[0] = {} storage.request_points = {}
        out.text_before = count()
        M.annotate(0, 0, "the fuel is in the chest at (160, 160), and in [gps=170,170,nauvis] but not 7,8 plates")
        out.text_after = count()
        for _, x in ipairs({c1, c2, c3}) do x.destroy() end
        for _, x in ipairs({pinged, pinged_beside, base, given}) do x.destroy() end
        storage.pings[0] = {}
        rcon.print(helpers.table_to_json(out)) end) if not ok then rcon.print(tostring(err)) end"#
            .replace('\n', " "),
    )
    .await?;
    let r: Value = serde_json::from_str(raw.trim()).map_err(|e| format!("{e}: {raw}"))?;
    check_eq!(
        "game/presence",
        r["present_editor"],
        json!(true),
        "the owner in the editor is here ({r})"
    );
    check_eq!(
        "game/presence",
        r["present_offline"],
        json!(true),
        "a disconnected owner is not ({r})"
    );
    check_eq!(
        "game/respawn-spot",
        r["respawn_moved"],
        json!(true),
        "enemies at the starting area move the respawn ({r})"
    );
    check_eq!(
        "game/respawn-spot",
        r["respawn_home"],
        json!(true),
        "none: the starting area ({r})"
    );
    check_eq!(
        "game/sources",
        r["before"],
        json!(0),
        "a chest nobody pointed at is not a source ({r})"
    );
    check_eq!(
        "game/sources",
        r["pinged"],
        json!(2),
        "the pinged chest and the one beside it are ({r})"
    );
    check_eq!(
        "game/sources",
        r["with_memory"],
        json!(3),
        "a chest given a role in memory is too ({r})"
    );
    check_eq!(
        "game/sources",
        r["old_ping"],
        json!(1),
        "a ping of an earlier request no longer counts ({r})"
    );
    check!(
        "game/sources",
        r["text_after"].as_i64() == r["text_before"].as_i64().map(|n| n + 2),
        "chests at the coordinates and the [gps] link of the owner's message are sources for that request, the one elsewhere not ({r})"
    );
    check_match!(
        "game/pings",
        r["annotated"].as_str().unwrap_or(""),
        r"^go there \[NEW ping with this message from Owner at \(2,2\), 0s ago(: [^\]]*)?\] \[earlier ping, an old one from Owner at \(1,1\), 114s ago(: [^\]]*)?\]$",
        "newest first, this request's marked: {r}"
    );
    // Eight pings from one player (kept: the last five, each named), and a ping on charted ground with a nest on the uncharted side of it.
    for _ in 0..40 {
        let done = crate::suites::util::modl(c.server, "local f = game.forces.player rcon.print(f.is_chunk_requested_for_charting(game.surfaces[1], {20, 20}))").await?;
        if done.starts_with("true") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    let second = modj(
        c.server,
        r#"local M = mod("marks") local f = game.forces.player local s = game.surfaces[1] local out = {}
        storage.pings[0] = {{by = "Owner", index = 0, force = f.name, x = 665, y = 665, surface = s.name, tick = game.tick}}
        out.uncharted_text = M.annotate(0, 0, "x")
        out.nest_charted = f.is_chunk_charted(s, {21, 20}) or f.is_chunk_requested_for_charting(s, {21, 20})
        out.here_charted = f.is_chunk_charted(s, {20, 20}) or f.is_chunk_requested_for_charting(s, {20, 20})
        for _, n in ipairs(s.find_entities_filtered{position = {675, 665}, radius = 3, force = "enemy"}) do n.destroy() end
        storage.pings[0] = {}
        for i = 1, 8 do M.record({index = 0, name = "Owner", force = f, surface = s}, "[gps=" .. (i * 3) .. "," .. (i * 3) .. "] look") end
        out.eight = M.annotate(0, 0, "look")
        rcon.print(helpers.table_to_json(out))"#,
    )
    .await?;
    check!(
        "game/pings",
        second["here_charted"] == json!(true)
            && second["nest_charted"] == json!(false)
            && !second["uncharted_text"]
                .as_str()
                .unwrap_or("")
                .contains("nest"),
        "a nest on uncharted ground is not counted in what a ping on charted ground says ({second})"
    );
    let eight = second["eight"].as_str().unwrap_or("");
    check!(
        "game/pings",
        eight.matches("from Owner at").count() == 5,
        "eight pings from one player: the last five are kept, each named ({eight})"
    );
    Ok(())
}
