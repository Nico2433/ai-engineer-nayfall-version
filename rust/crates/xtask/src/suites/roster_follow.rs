//! Part of the roster suite (its server, called at the end of its body): engineers see and reach each other. `observe` lists the people
//! near (players, other engineers); `follow_me`, `come_to_me` and `give` take a `player` or an `engineer` (id or name, "Fay's engineer"
//! in any case is the engineer, never the player Fay); a name that fits nobody or several fails listing who it could mean; with no name
//! they go to whoever asked (a guest's message), else the owner; two engineers can't follow each other; a followed engineer's death and
//! respawn is waited out and said once; `follow_me` right after an arming job waits for it. Made-up players with a position
//! (`test_player` with x, y) stand in for people who are here.
mod held;

use super::multi_engineer::RUN;
use super::roster::{raw_ok, setting};
use super::util::modj;
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const T: &str = "roster/follow";

/// A tool of engineer `id` run through the mod's own `tools.run`: `{ok, result}` or `{ok: false, error}`.
async fn call(server: &Server, id: i64, tool: &str, args: Value) -> R<Value> {
    modj(
        server,
        &format!(
            "{RUN} rcon.print(helpers.table_to_json(run({id}, '{tool}', helpers.json_to_table([=[{args}]=]))))"
        ),
    )
    .await
}

async fn lua(server: &Server, code: &str) -> R<Value> {
    modj(server, &format!("{RUN} {code}")).await
}

async fn ok_call(server: &Server, id: i64, tool: &str, args: Value) -> R<Value> {
    let r = call(server, id, tool, args.clone()).await?;
    check!(T, r["ok"] == json!(true), "{tool} {args} of {id}: {r}");
    Ok(r["result"].clone())
}

async fn refused(server: &Server, id: i64, tool: &str, args: Value, why: &str) -> R<String> {
    let r = call(server, id, tool, args.clone()).await?;
    let error = r["error"].as_str().unwrap_or("").to_string();
    check!(
        T,
        r["ok"] == json!(false) && error.contains(why),
        "{tool} {args} of {id} fails with '{why}': {r}"
    );
    Ok(error)
}

/// Distance between engineer `a` and engineer `b` (or the point `(x, y)`).
async fn apart(server: &Server, a: i64, b: i64) -> R<f64> {
    let v = lua(
        server,
        &format!(
            "local p, q = storage.engineers[{a}].entity.position, storage.engineers[{b}].entity.position rcon.print(helpers.table_to_json({{d = mod('util').distance(p, q)}}))"
        ),
    )
    .await?;
    Ok(v["d"].as_f64().unwrap_or(-1.0))
}

async fn to(server: &Server, id: i64, x: f64, y: f64) -> R<()> {
    lua(
        server,
        &format!("storage.engineers[{id}].entity.teleport({{{x}, {y}}}) rcon.print('{{}}')"),
    )
    .await?;
    Ok(())
}

async fn job_of(server: &Server, id: i64) -> R<Value> {
    lua(
        server,
        &format!(
            "local j = storage.engineers[{id}].job rcon.print(helpers.table_to_json({{kind = j and j.kind, describe = j and j.describe, target = j and j.walk and j.walk.target}}))"
        ),
    )
    .await
}

async fn waits(server: &Server, what: &str, id: i64, other: i64, within: f64) -> R<()> {
    server
        .until(what, 60.0, async || {
            Ok((apart(server, id, other).await? <= within).then_some(()))
        })
        .await
}

async fn waits_tick(server: &Server, ticks: i64) -> R<()> {
    let v = lua(server, "rcon.print(helpers.table_to_json({t = game.tick}))").await?;
    let until = v["t"].as_i64().unwrap_or(0) + ticks;
    server
        .until("game ticks to pass", 120.0, async || {
            let v = lua(server, "rcon.print(helpers.table_to_json({t = game.tick}))").await?;
            Ok((v["t"].as_i64().unwrap_or(0) >= until).then_some(()))
        })
        .await
}

async fn events(server: &Server, id: i64, kind: &str) -> R<Vec<Value>> {
    let v = lua(
        server,
        &format!(
            "local o = {{}} for _, e in ipairs(storage.events) do if e.engineer == {id} and e.kind == '{kind}' then o[#o + 1] = e.data or {{}} end end rcon.print(helpers.table_to_json({{list = o}}))"
        ),
    )
    .await?;
    Ok(v["list"].as_array().cloned().unwrap_or_default())
}

/// 45 biters round (x, y), standing still.
async fn crowd(server: &Server, x: i64, y: i64) -> R<()> {
    lua(server, &format!("local s = storage.engineers[191].entity.surface for i = 0, 44 do local u = s.create_entity{{name = 'medium-biter', position = {{{x} - 8 + (i % 9) * 2, {y} - 8 + math.floor(i / 9) * 4}}, force = 'enemy'}} u.disabled_by_script = true end rcon.print('{{}}')")).await?;
    Ok(())
}

async fn no_crowd(server: &Server) -> R<()> {
    lua(server, "for _, u in pairs(storage.engineers[191].entity.surface.find_entities_filtered{type = 'unit', force = 'enemy'}) do u.destroy() end rcon.print('{}')").await?;
    Ok(())
}

/// Who it follows stands where going is sure death: it stays a follow, no nearer than is safe, says so once until it has caught
/// up again, and catches up by itself when the way opens.
async fn way_to_death(server: &Server) -> R<()> {
    no_crowd(server).await?;
    // (The roster's world is peaceful: its biters would be after nobody.)
    lua(
        server,
        "storage.engineers[191].entity.surface.peaceful_mode = false rcon.print('{}')",
    )
    .await?;
    lua(server, "for _, id in ipairs{191, 193} do local e = storage.engineers[id].entity e.clear_items_inside() e.health = e.max_health storage.engineers[id].defense = {kit_on = false} end rcon.print('{}')").await?;
    to(server, 191, 0.0, 0.0).await?;
    to(server, 193, 80.0, 0.0).await?;
    crowd(server, 80, 0).await?;
    let told = events(server, 191, "follow_waiting").await?.len();
    ok_call(server, 191, "follow_me", json!({"engineer": "193"})).await?;
    let stays = |what: &'static str, said: usize| async move {
        waits_tick(server, 600).await?;
        check_eq!(
            T,
            job_of(server, 191).await?["kind"].clone(),
            json!("follow"),
            "{what}: still following"
        );
        check!(
            T,
            apart(server, 191, 193).await? > 15.0,
            "{what}: not walking to its death"
        );
        let now = events(server, 191, "follow_waiting").await?;
        check_eq!(
            T,
            now.len(),
            said,
            "{what}: why it isn't beside them, once: {now:?}"
        );
        Ok::<(), String>(())
    };
    stays("they stand among biters", told + 1).await?;
    to(server, 193, 0.0, 40.0).await?;
    waits(server, "to catch up when they walk out", 191, 193, 5.0).await?;
    to(server, 193, 80.0, 0.0).await?;
    stays("back among them", told + 2).await?;
    // The way closing while it is on it: turned back, and still a follow.
    no_crowd(server).await?;
    waits(server, "to catch up when they are gone", 191, 193, 5.0).await?;
    // (Caught up is nearer than `waits` asks: a moment more.)
    waits_tick(server, 120).await?;
    to(server, 193, -90.0, 0.0).await?;
    waits_tick(server, 120).await?;
    crowd(server, -90, 0).await?;
    // (A long way: it is turned back well along it.)
    waits_tick(server, 1500).await?;
    stays("turned back on the way", told + 3).await?;
    // They die there: waited for as any death is, and a removed engineer ends the follow as ever.
    lua(
        server,
        "storage.engineers[193].entity.destroy() rcon.print('{}')",
    )
    .await?;
    waits_tick(server, 700).await?;
    check_eq!(
        T,
        job_of(server, 191).await?["kind"].clone(),
        json!("follow"),
        "dead: still following"
    );
    lua(
        server,
        "assert(mod('roster').remove_engineer(193)) rcon.print('{}')",
    )
    .await?;
    server
        .until(
            "the follow of a removed engineer to end",
            30.0,
            async || Ok((job_of(server, 191).await?["kind"].is_null()).then_some(())),
        )
        .await?;
    lua(
        server,
        "storage.engineers[191].entity.surface.peaceful_mode = true rcon.print('{}')",
    )
    .await?;
    no_crowd(server).await?;
    Ok(())
}

pub async fn run(server: &Server) -> R<()> {
    // Eve (181) owns #191 "Eve's engineer", #193 "Eve Scout" and two called Twin (#194, #195); Fay (182) owns #192 "Fay's engineer"; Gil (183)
    // has no engineer and stands at (-25, 0). The access setting stays Owner: only the owner's own are the players' to use.
    for (index, name) in [(181, "Eve"), (182, "Fay")] {
        raw_ok(server, "test_player", json!({"index": index, "name": name})).await?;
    }
    raw_ok(
        server,
        "test_player",
        json!({"index": 183, "name": "Gil", "x": -25, "y": 0}),
    )
    .await?;
    for (owner, id, name, x, y) in [
        (181, 191, "Eve's engineer", 0, 0),
        (182, 192, "Fay's engineer", 10, 0),
        (181, 193, "Eve Scout", 0, 12),
        (181, 194, "Twin", -10, 10),
        (181, 195, "Twin", -12, 10),
    ] {
        raw_ok(
            server,
            "test_engineer",
            json!({"owner": owner, "id": id, "name": name, "position": {"x": x, "y": y}}),
        )
        .await?;
    }
    lua(server, "game.speed = 3 rcon.print('{}')").await?;

    // ---- observe: the people near, compactly, never what they hold.
    let seen = ok_call(server, 191, "observe", json!({"radius": 30})).await?;
    let people = seen["people"].as_array().cloned().unwrap_or_default();
    let fay = people
        .iter()
        .find(|p| p["id"] == json!(192))
        .cloned()
        .unwrap_or(Value::Null);
    check!(
        T,
        fay["kind"] == json!("engineer")
            && fay["owner"] == json!("Fay")
            && fay["name"] == json!("Fay's engineer"),
        "observe lists Fay's engineer: {people:?}"
    );
    let mut keys: Vec<&str> = fay
        .as_object()
        .map(|o| o.keys().map(String::as_str).collect())
        .unwrap_or_default();
    keys.sort();
    check_eq!(
        T,
        keys,
        vec!["distance", "id", "kind", "name", "owner", "position"],
        "an engineer's entry has only who, where and how far"
    );
    check!(
        T,
        people
            .iter()
            .any(|p| p["kind"] == json!("player") && p["name"] == json!("Gil")),
        "and a player who is here: {people:?}"
    );
    check!(
        T,
        !people.iter().any(|p| p["id"] == json!(191)),
        "never itself"
    );
    let near = ok_call(server, 191, "observe", json!({"radius": 8})).await?;
    check!(
        T,
        !near["people"].as_array().is_some_and(|a| a
            .iter()
            .any(|p| p["id"] == json!(192) || p["id"] == json!(193))),
        "only within the radius: {}",
        near["people"]
    );

    // ---- A name: "Fay's engineer" in any case is the engineer, never the player Fay; "Fay" is the player, under today's rule (Owner access: refused).
    let r = ok_call(
        server,
        191,
        "come_to_me",
        json!({"engineer": "FAY'S ENGINEER"}),
    )
    .await?;
    check!(
        T,
        r["started"] == json!("coming to Fay's engineer"),
        "come to an engineer by name: {r}"
    );
    waits(server, "to reach Fay's engineer", 191, 192, 5.0).await?;
    let r = ok_call(
        server,
        191,
        "come_to_me",
        json!({"player": "fay's engineer"}),
    )
    .await?;
    check!(
        T,
        r["started"] == json!("coming to Fay's engineer"),
        "an engineer's name given as a player is still the engineer: {r}"
    );
    refused(
        server,
        191,
        "come_to_me",
        json!({"player": "Fay"}),
        "I only walk to and follow your owner and players allowed to talk to you",
    )
    .await?;
    ok_call(server, 191, "stop", json!({})).await?;

    // ---- A name that fits nobody lists who it could mean; two of one name ask for the id; both arguments, or itself, are refused.
    let e = refused(
        server,
        191,
        "follow_me",
        json!({"engineer": "Nobody"}),
        "No player or engineer called Nobody",
    )
    .await?;
    check!(
        T,
        e.contains("Players:")
            && e.contains("Gil")
            && e.contains("Fay's engineer (engineer 192, owner Fay)"),
        "the valid names are listed: {e}"
    );
    refused(
        server,
        191,
        "follow_me",
        json!({"engineer": "twin"}),
        "Several engineers are called 'twin': pass engineer with the id",
    )
    .await?;
    refused(
        server,
        191,
        "follow_me",
        json!({"engineer": "191"}),
        "No player or engineer called 191",
    )
    .await?;
    refused(
        server,
        191,
        "follow_me",
        json!({"player": "Gil", "engineer": "192"}),
        "not both",
    )
    .await?;
    let r = ok_call(server, 191, "come_to_me", json!({"engineer": "195"})).await?;
    check!(
        T,
        r["started"] == json!("coming to Twin"),
        "an id settles it: {r}"
    );
    ok_call(server, 191, "stop", json!({})).await?;

    // ---- Following an engineer that moves: a short gap, no new path while it stands, on again when it goes.
    to(server, 191, 0.0, 0.0).await?;
    let r = ok_call(server, 191, "follow_me", json!({"engineer": "192"})).await?;
    check!(
        T,
        r["started"] == json!("following Fay's engineer"),
        "the result names who is followed: {r}"
    );
    to(server, 192, 40.0, 20.0).await?;
    waits(
        server,
        "to catch up with the engineer it follows",
        191,
        192,
        5.0,
    )
    .await?;
    let gap = apart(server, 191, 192).await?;
    check!(T, gap >= 1.0, "it keeps a gap, not on top of it: {gap}");
    waits_tick(server, 120).await?;
    let before = job_of(server, 191).await?;
    waits_tick(server, 240).await?;
    let after = job_of(server, 191).await?;
    check_eq!(
        T,
        before["kind"].clone(),
        json!("follow"),
        "still following"
    );
    check_eq!(
        T,
        after["target"].clone(),
        before["target"].clone(),
        "no new path while the target stands still"
    );
    check_eq!(
        T,
        after["describe"].clone(),
        json!("following Fay's engineer"),
        "the job names who"
    );
    to(server, 192, 40.0, -25.0).await?;
    waits(server, "to follow again", 191, 192, 5.0).await?;

    // ---- Two engineers never follow each other, directly or round a chain.
    let e = refused(
        server,
        192,
        "follow_me",
        json!({"engineer": "191"}),
        "would only circle",
    )
    .await?;
    check!(T, e.contains("Eve's engineer"), "{e}");
    ok_call(server, 193, "follow_me", json!({"engineer": "191"})).await?;
    refused(
        server,
        192,
        "follow_me",
        json!({"engineer": "193"}),
        "would only circle",
    )
    .await?;
    ok_call(server, 193, "stop", json!({})).await?;

    // ---- The target dies: it waits, says so once, and goes on with the new body (the old record, a new body).
    lua(
        server,
        "storage.engineers[192].entity.destroy() rcon.print('{}')",
    )
    .await?;
    server
        .until("the one word that it waits", 60.0, async || {
            Ok((events(server, 191, "follow_waiting").await?.len() == 1).then_some(()))
        })
        .await?;
    let said = events(server, 191, "follow_waiting").await?;
    check!(
        T,
        said[0]["note"]
            .as_str()
            .is_some_and(|n| n.contains("Fay's engineer") && n.contains("dead")),
        "{said:?}"
    );
    waits_tick(server, 700).await?;
    check_eq!(
        T,
        events(server, 191, "follow_waiting").await?.len(),
        1,
        "told once, not every few seconds"
    );
    check_eq!(
        T,
        job_of(server, 191).await?["kind"].clone(),
        json!("follow"),
        "and still following"
    );
    let back = lua(
        server,
        "rcon.print(helpers.table_to_json({n = mod('engineer').respawn_dead(function() return {connected = true, force = game.forces.player, color = {1, 1, 1}} end)}))",
    )
    .await?;
    check_eq!(
        T,
        back["n"].clone(),
        json!(1),
        "it came back with a new body"
    );
    waits(server, "to find the new body", 191, 192, 5.0).await?;
    ok_call(server, 191, "stop", json!({})).await?;

    // ---- A removed engineer ends the job (nobody to wait for); a follow of a removed player's engineer isn't kept either.
    ok_call(server, 191, "follow_me", json!({"engineer": "194"})).await?;
    lua(
        server,
        "storage.engineers[194].entity.clear_items_inside() assert(mod('roster').remove_engineer(194)) rcon.print('{}')",
    )
    .await?;
    server
        .until(
            "the follow of a removed engineer to end",
            30.0,
            async || Ok((job_of(server, 191).await?["kind"].is_null()).then_some(())),
        )
        .await?;
    let failed = events(server, 191, "job_failed").await?;
    check!(
        T,
        failed
            .last()
            .is_some_and(|f| f["reason"].as_str().is_some_and(|r| r.contains("removed"))),
        "{failed:?}"
    );

    // ---- With no name: whoever asked (a guest), else the owner; the owner speaking, or three minutes, ends the guest's claim.
    setting(server, "ai-engineer-access", json!("everyone")).await?;
    // The requester is bound when the app's poll takes the message, not when it is sent: a message is sent, then the owner's app polls.
    server
        .raw("ro-follow", "test_pair", json!({"owner": 181}))
        .await?;
    let app = server.game("ro-follow");
    let said = async |text: &'static str, who: i64| -> R<()> {
        let seen = lua(server, "local m = 0 for _, e in ipairs(storage.events) do m = math.max(m, e.id) end rcon.print(helpers.table_to_json({m = m}))").await?;
        raw_ok(
            server,
            "test_say",
            json!({"as": who, "text": text, "window": 191}),
        )
        .await?;
        app.call(
            "poll",
            json!({"engineer": 191, "after": seen["m"].as_i64().unwrap_or(0), "cheats": false, "thinking": false, "build_after": 0}),
        )
        .await?;
        Ok(())
    };
    said("ven aquí", 183).await?;
    let spoke = lua(server, "rcon.print(helpers.table_to_json({i = storage.engineers[191].speaker and storage.engineers[191].speaker.index}))").await?;
    check_eq!(
        T,
        spoke["i"].clone(),
        json!(183),
        "the guest's message is remembered as the last speaker"
    );
    let r = ok_call(server, 191, "come_to_me", json!({})).await?;
    check_eq!(
        T,
        r["started"].clone(),
        json!("coming to Gil"),
        "no name: to the guest who asked"
    );
    server
        .until("the walk to the guest to end", 60.0, async || {
            Ok((job_of(server, 191).await?["kind"].is_null()).then_some(()))
        })
        .await?;
    let r = ok_call(server, 191, "follow_me", json!({"player": "me"})).await?;
    check_eq!(
        T,
        r["started"].clone(),
        json!("following Gil"),
        "\"me\" is whoever asked"
    );
    lua(
        server,
        "storage.test_players[183].position = {x = -25, y = 30} rcon.print('{}')",
    )
    .await?;
    server
        .until("to follow the guest", 60.0, async || {
            let v = lua(server, "local p = storage.engineers[191].entity.position rcon.print(helpers.table_to_json({d = mod('util').distance(p, {x = -25, y = 30})}))").await?;
            Ok((v["d"].as_f64().unwrap_or(99.0) <= 5.0).then_some(()))
        })
        .await?;
    ok_call(server, 191, "stop", json!({})).await?;
    said("hola", 181).await?;
    refused(server, 191, "come_to_me", json!({}), "Your owner").await?;
    refused(
        server,
        191,
        "give",
        json!({"item": "iron-plate", "count": 5}),
        "Your owner",
    )
    .await?;
    said("ven otra vez", 183).await?;
    // The app still holds the guest's words (a model switch, a model that doesn't answer): the owner speaking doesn't take them over.
    let waiting = async |thinking: bool, unanswered: bool| -> R<Value> {
        let seen = lua(server, "local m = 0 for _, e in ipairs(storage.events) do m = math.max(m, e.id) end rcon.print(helpers.table_to_json({m = m}))").await?;
        raw_ok(
            server,
            "test_say",
            json!({"as": 181, "text": "sigue", "window": 191}),
        )
        .await?;
        let mut poll = json!({"engineer": 191, "after": seen["m"].as_i64().unwrap_or(0), "cheats": false, "thinking": thinking, "build_after": 0});
        if unanswered {
            poll["unanswered"] = json!(true);
        }
        app.call("poll", poll).await?;
        lua(server, "local _, state = mod('access').asking(storage.engineers[191]) rcon.print(helpers.table_to_json({i = storage.engineers[191].speaker and storage.engineers[191].speaker.index, state = state}))").await
    };
    let held = waiting(false, true).await?;
    check!(
        T,
        held["i"] == json!(183) && held["state"] == json!("guest"),
        "the guest's words still wait: they are who asks, {held}"
    );
    // (A poll with no new event keeps them too, and so does the running turn's: the owner's words are held for the next one.)
    let held = waiting(true, false).await?;
    check!(T, held["i"] == json!(183), "mid-turn: {held}");
    let held = waiting(false, true).await?;
    check!(
        T,
        held["i"] == json!(183),
        "the next turn, still waiting: {held}"
    );
    let owner = waiting(false, false).await?;
    check!(
        T,
        owner["state"] == json!("owner"),
        "nothing of the guest's waits: the owner again, {owner}"
    );

    // ---- Taking everything just after an arming waits for the owner's word: one written after it, in the turn that answers it.
    said("ármate", 181).await?;
    lua(
        server,
        "local rec = storage.engineers[191] rec.defense = rec.defense or {} rec.defense.arm_done = game.tick \
         local c = rec.entity.surface.create_entity{name = 'steel-chest', position = {40.5, 0.5}, force = rec.entity.force} c.insert{name = 'heavy-armor', count = 5} rcon.print('{}')",
    )
    .await?;
    let all = json!({"x": 40.5, "y": 0.5, "all": true});
    let ask = "ask your owner if they want everything";
    refused(server, 191, "take", all.clone(), ask).await?;
    said("cógelo todo", 183).await?;
    refused(server, 191, "take", all.clone(), ask).await?;
    said("sí, todo", 181).await?;
    ok_call(server, 191, "take", all.clone()).await?;
    ok_call(server, 191, "stop", json!({})).await?;
    said("cógelo todo", 183).await?;
    refused(server, 191, "take", all.clone(), ask).await?;
    // (Armed again: that answer was for the time before.)
    said("sí, todo", 181).await?;
    lua(
        server,
        "storage.engineers[191].defense.arm_done = game.tick rcon.print('{}')",
    )
    .await?;
    refused(server, 191, "take", all, ask).await?;
    lua(
        server,
        "local rec = storage.engineers[191] rec.defense.arm_done = nil rec.entity.surface.find_entities_filtered{name = 'steel-chest', position = {40.5, 0.5}, radius = 1}[1].destroy() rcon.print('{}')",
    )
    .await?;
    said("ven otra vez", 183).await?;
    // give with no name goes to the guest who asked, decided at the start and kept in the job, whatever the speaker does later.
    let g = lua(
        server,
        concat!(
            "local rec = storage.engineers[191] rec.entity.insert{name = 'iron-plate', count = 20} ",
            "local first = run(191, 'give', {item = 'iron-plate', count = 5}) local who = rec.job and rec.job.player ",
            "rec.speaker.tick = game.tick - 3 * 3600 - 1 local later = rec.job and rec.job.player ",
            "mod('jobs').cancel(rec) rec.entity.clear_items_inside() ",
            // (What it is made of in the pack: the plates in the chests about are a player's, not the order's to count on.)
            "for name, n in pairs{['iron-ore'] = 5, coal = 5, ['stone-furnace'] = 1} do rec.entity.insert{name = name, count = n} end ",
            "local owners, why = mod('jobs').make_steps(rec, 'iron-plate', 5, nil) assert(owners, why) rec.speaker.tick = game.tick ",
            "rcon.print(helpers.table_to_json({first = first, who = who, later = later, owner_step = owners[#owners] and owners[#owners].player}))",
        ),
    )
    .await?;
    check!(
        T,
        g["first"]["ok"] == json!(true)
            && g["first"]["result"]["started"] == json!("giving iron-plate to Gil"),
        "give went to the guest: {g}"
    );
    check_eq!(T, g["who"].clone(), json!("Gil"), "the job keeps who asked");
    check_eq!(
        T,
        g["later"].clone(),
        json!("Gil"),
        "and keeps him after the speaker lapses"
    );
    check_eq!(
        T,
        g["owner_step"].clone(),
        json!("owner"),
        "an order made for the owner says so, so a later speaker can't take it"
    );
    lua(
        server,
        "storage.engineers[191].speaker.tick = game.tick rcon.print('{}')",
    )
    .await?;
    lua(
        server,
        "storage.engineers[191].speaker.tick = game.tick - 3 * 3600 - 1 rcon.print('{}')",
    )
    .await?;
    refused(server, 191, "follow_me", json!({}), "Your owner").await?;
    setting(server, "ai-engineer-access", json!("owner")).await?;

    // ---- give to an engineer: its owner's (or an allowed player's) only; walking up to any is fine.
    lua(
        server,
        "storage.engineers[191].entity.insert{name = 'iron-plate', count = 20} rcon.print('{}')",
    )
    .await?;
    let count = |id: i64| async move {
        let v = lua(server, &format!("rcon.print(helpers.table_to_json({{n = storage.engineers[{id}].entity.get_item_count('iron-plate')}}))")).await?;
        Ok::<i64, String>(v["n"].as_i64().unwrap_or(-1))
    };
    let had = count(193).await?;
    ok_call(
        server,
        191,
        "give",
        json!({"item": "iron-plate", "count": 5, "engineer": "Eve Scout"}),
    )
    .await?;
    server
        .until("the give to a sibling", 60.0, async || {
            Ok((job_of(server, 191).await?["kind"].is_null()).then_some(()))
        })
        .await?;
    check_eq!(
        T,
        count(193).await?,
        had + 5,
        "the items reached the other engineer"
    );
    let e = refused(
        server,
        191,
        "give",
        json!({"item": "iron-plate", "count": 5, "engineer": "192"}),
        "You can only give items to engineers",
    )
    .await?;
    check!(T, e.contains("Fay's engineer"), "{e}");
    lua(
        server,
        "storage.grants = storage.grants or {} storage.grants[191] = {[182] = true} rcon.print('{}')",
    )
    .await?;
    ok_call(
        server,
        191,
        "give",
        json!({"item": "iron-plate", "count": 5, "engineer": "192"}),
    )
    .await?;
    ok_call(server, 191, "stop", json!({})).await?;
    lua(server, "storage.grants[191] = nil rcon.print('{}')").await?;

    // ---- An arming job (defense arm fetching from chests) isn't replaced by a follow right after it: it follows once armed.
    lua(
        server,
        "storage.engineers[191].entity.teleport({0, 0}) rcon.print('{}')",
    )
    .await?;
    lua(
        server,
        "mod('jobs').start(storage.engineers[191], 'arm', {steps = {{action = 'walk_to', x = 12, y = 0}}, tolerant = true, defense = 'arm', describe = 'arming myself from my chests'}) rcon.print('{}')",
    )
    .await?;
    let r = ok_call(server, 191, "follow_me", json!({"engineer": "193"})).await?;
    check!(
        T,
        r["after"] == json!("arming myself from my chests") && r["replaced"].is_null(),
        "it waits for the arming and replaces nothing: {r}"
    );
    check!(
        T,
        job_of(server, 191).await?["describe"] == json!("arming myself from my chests"),
        "the arming job is still the one running"
    );
    server
        .until("the follow after the arming", 60.0, async || {
            Ok((job_of(server, 191).await?["kind"] == json!("follow")).then_some(()))
        })
        .await?;
    check_eq!(
        T,
        job_of(server, 191).await?["describe"].clone(),
        json!("following Eve Scout"),
        "then it follows"
    );
    ok_call(server, 191, "stop", json!({})).await?;
    // A job that isn't arming is replaced, and the result says so.
    ok_call(server, 191, "walk_to", json!({"x": 20, "y": 0})).await?;
    let r = ok_call(server, 191, "follow_me", json!({"engineer": "193"})).await?;
    check!(T, r["replaced"].is_string(), "a replaced job is named: {r}");
    ok_call(server, 191, "stop", json!({})).await?;
    lua(server, "game.speed = 1 rcon.print('{}')").await?;
    way_to_death(server).await?;
    held::fires_after_turn_back(server).await?;
    println!("Follow and people checks passed.");
    Ok(())
}
