//! Map pings, the engineer's marks, cheats and the item lookup.
use super::*;

pub(super) async fn marks(c: &Ctx<'_>) -> R<()> {
    let (server, game) = (c.server, &c.game);
    // Map pings: a [gps] in the owner's plain chat is kept, told with their next message (whose own [gps] reads as plain coordinates)
    // and listed by marks with the force's map tags; one from a player who may not talk to the engineer, or from another force, isn't kept.
    let chat = async |payload: Value| -> R<()> {
        let mut p = json!({});
        for (k, v) in payload.as_object().into_iter().flatten() {
            p[k] = v.clone();
        }
        let r = server.raw("test-app", "test_chat", p).await?;
        check!("game/pings", r["ok"] == json!(true), "{r}");
        Ok(())
    };
    chat(json!({"text": "here [gps=-65.5,-17.5,nauvis]"})).await?;
    chat(json!({"text": "[gps=30,30,nauvis]", "index": 99, "name": "Stranger"})).await?;
    chat(json!({"text": "[gps=40,40,nauvis]", "force": "enemy"})).await?;
    chat(json!({"text": "[gps=50,50,no-such-surface]"})).await?;
    c.lua("game.forces.player.add_chart_tag(game.surfaces[1], {position = {10, 10}, text = \"iron\", icon = {type = \"item\", name = \"iron-plate\"}})").await?;
    game.test_message("build the ghost [gps=1,2] here").await?;
    let pinged = c.wait(&["message"]).await?;
    println!("pinged message: {}", pinged["data"]);
    check_match!(
        "game/pings",
        pinged["data"]["text"].as_str().unwrap_or(""),
        "^build the ghost \\(1,2\\)( \\[[^\\]]*\\])? here \\[NEW ping with this message from Owner at \\(-65\\.5,-17\\.5\\), \\d+s ago(: [^\\]]*)?\\]$",
        "the ping is told with the message"
    );
    let marked = c.tool("marks", json!({})).await?;
    println!("marks: {marked}");
    let by: Vec<Value> = list(&marked["pings"])
        .iter()
        .map(|p| json!([p["by"], p["position"]["x"], p["position"]["y"]]))
        .collect();
    check_eq!(
        "game/pings",
        by,
        vec![json!(["Owner", -65.5, -17.5])],
        "only the owner's ping is kept"
    );
    // A tag's words are read only from a player who may talk to the engineer (the pings' rule), and are named.
    let read = server
        .mod_lua(concat!(
            "local K = mod('marks') local f = game.forces.player ",
            "local function tag(n, x, user) return {tag_number = n, position = {x = x, y = 0}, text = '[color=red]words ' .. n, last_user = user} end ",
            "local tags = {tag(1, 1, {index = 0, name = 'Owner', force = f}), tag(2, 2, {index = 99, name = 'Stranger', force = f}), tag(3, 3, nil)} ",
            "local rec = {id = 7, owner = 0, entity = {valid = true, position = {x = 0, y = 0}, surface = game.surfaces[1], ",
            "force = {name = 'player', find_chart_tags = function() return tags end}}} ",
            "local out = {} for _, t in ipairs(K.list(rec).tags) do out[#out + 1] = {t.text or false, t.by or false} end ",
            "if storage.own_tags then storage.own_tags[7] = nil end rcon.print(helpers.table_to_json(out))",
        ))
        .await
        .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| format!("not JSON ({e}): {t}")))?;
    check_eq!(
        "game/marks-tags",
        read,
        json!([["words 1", "Owner"], [false, false], [false, false]]),
        "the owner's words with their name; a stranger's and an unsigned tag's aren't read"
    );
    check_eq!(
        "game/pings",
        vec![
            marked["tags"][0]["text"].clone(),
            marked["tags"][0]["icon"].clone(),
            marked["tags"][0]["position"]["x"].clone()
        ],
        vec![json!(null), json!("iron-plate"), json!(10)],
        "the force's map tag: with no author, its words aren't read"
    );
    // Strict links: malformed ones stay as typed, another surface's keeps its name.
    game.test_message("a [gps=.,2] b [gps=1,2,gleba] c [gps=3,4] d [gps=5,6,]")
        .await?;
    let strict = c.wait(&["message"]).await?["data"]["text"]
        .as_str()
        .unwrap_or("")
        .to_string();
    check_match!(
        "game/pings",
        strict,
        "^a \\[gps=\\.,2\\] b \\(1,2 on gleba\\) c \\(3,4\\)( \\[[^\\]]*\\])? d \\[gps=5,6,\\] \\[(NEW|earlier) ping[^\\]]* from Owner at",
        "strict links: {strict}"
    );
    // With everyone allowed and a second engineer (made by script, gone in the same tick): a link sent to engineer 0 stays its own;
    // public chat reaches both. A force change drops the kept pings from marks.
    let leak = server
        .mod_lua(concat!(
            "local K = mod('marks') ",
            "local s = game.surfaces[1] settings.global[\"ai-engineer-access\"] = {value = \"everyone\"} ",
            "local c = s.create_entity{name = \"character\", position = {5, 5}, force = \"player\"} storage.engineers[7] = {id = 7, entity = c, owner = 7} ",
            "local who = {index = 0, name = \"Owner\", force = game.forces.player, surface = s} ",
            "K.record(who, \"[gps=7,7]\", 0) local private = #((storage.pings or {})[7] or {}) ",
            "K.record(who, \"[gps=8,8]\") local public = #((storage.pings or {})[7] or {}) ",
            "storage.engineers[7] = nil storage.pings[7] = nil c.destroy() settings.global[\"ai-engineer-access\"] = {value = \"owner\"} ",
            "rcon.print(helpers.table_to_json({private = private, public = public}))",
        ))
        .await
        .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| format!("not JSON ({e}): {t}")))?;
    check_eq!(
        "game/pings",
        leak,
        json!({"private": 0, "public": 1}),
        "a link sent to one engineer isn't kept for another; public chat is"
    );
    // The engineer's own marks: a ping (rich text and long text cleaned, kept out of the players' pings, listed to another engineer
    // as from this one), a lasting tag it can remove but only its own (never the players'), and a few a minute.
    c.lua("storage.mark_ticks = nil storage.placed_pings = nil")
        .await?;
    let ping = game
        .tool(
            "marks",
            json!({"action": "ping", "x": 20, "y": 21, "text": "[item=iron-plate] iron [color=red]ore"}),
        )
        .await?;
    check!("game/marks-put", ping.ok, "ping: {}", ping.error);
    check_eq!(
        "game/marks-put",
        ping.result["text"].clone(),
        json!("iron ore"),
        "rich text is cleaned"
    );
    let mine = c.tool("marks", json!({})).await?;
    check!(
        "game/marks-put",
        list(&mine["pings"])
            .iter()
            .all(|p| p["position"]["x"] != json!(20)),
        "its own ping is not a player's ping ({mine})"
    );
    let theirs = server
        .mod_lua(concat!(
            "local K = mod('marks') local s = game.surfaces[1] ",
            "local c = s.create_entity{name = \"character\", position = {5, 5}, force = \"player\"} ",
            "local rec = {id = 7, entity = c, owner = 7, name = \"Seven\"} storage.engineers[7] = rec ",
            "local l = K.list(rec).pings or {} storage.engineers[7] = nil c.destroy() ",
            "rcon.print(helpers.table_to_json({by = l[1] and l[1].by, text = l[1] and l[1].text}))",
        ))
        .await
        .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| format!("not JSON ({e}): {t}")))?;
    check_eq!(
        "game/marks-put",
        theirs["text"].clone(),
        json!("iron ore"),
        "another engineer lists it ({theirs})"
    );
    check!(
        "game/marks-put",
        theirs["by"].as_str().unwrap_or("").ends_with("(engineer)"),
        "as from an engineer ({theirs})"
    );
    let tag = game
        .tool(
            "marks",
            json!({"action": "tag", "x": 30, "y": 31, "text": "nest"}),
        )
        .await?;
    check!("game/marks-put", tag.ok, "tag: {}", tag.error);
    let has = async |x: i64| -> R<String> {
        c.lua(&format!("rcon.print(#game.forces.player.find_chart_tags(game.surfaces[1], {{{{{}, {}}}, {{{}, {}}}}}))", x - 1, x - 1, x + 2, x + 2)).await
    };
    check_eq!(
        "game/marks-put",
        has(30).await?.trim(),
        "1",
        "the tag is on the map"
    );
    let listed = c.tool("marks", json!({})).await?;
    check!(
        "game/marks-put",
        list(&listed["tags"])
            .iter()
            .any(|t| t["text"] == json!("nest") && t["by"] == json!("you")),
        "its own tag keeps its words: {listed}"
    );
    let foreign = game
        .tool("marks", json!({"action": "untag", "x": 10, "y": 10}))
        .await?;
    check!(
        "game/marks-put",
        !foreign.ok && foreign.error.contains("only the tags you put yourself"),
        "a player's tag isn't removed: {}",
        foreign.error
    );
    check_eq!(
        "game/marks-put",
        has(10).await?.trim(),
        "1",
        "the player's tag stays"
    );
    let gone = game
        .tool("marks", json!({"action": "untag", "x": 30, "y": 31}))
        .await?;
    check!("game/marks-put", gone.ok, "untag: {}", gone.error);
    check_eq!(
        "game/marks-put",
        has(30).await?.trim(),
        "0",
        "its own tag is removed"
    );
    // Two have been placed; two more, then the fifth is refused.
    for i in 0..2 {
        let r = game
            .tool("marks", json!({"action": "ping", "x": 40 + i, "y": 40, "text": format!("{}é", "a".repeat(59))}))
            .await?;
        check!("game/marks-put", r.ok, "ping {i}: {}", r.error);
        check_eq!(
            "game/marks-put",
            r.result["text"].clone(),
            json!("a".repeat(59)),
            "the cap never cuts a letter in half"
        );
    }
    let spam = game
        .tool("marks", json!({"action": "ping", "x": 50, "y": 50}))
        .await?;
    check!(
        "game/marks-put",
        !spam.ok && spam.error.contains("at most 4"),
        "rate limited: {}",
        spam.error
    );
    c.lua("storage.mark_ticks = nil storage.placed_pings = nil")
        .await?;
    c.lua("local f = game.forces[\"aie-other\"] or game.create_force(\"aie-other\") game.surfaces[1].find_entities_filtered{type=\"character\"}[1].force = f").await?;
    let other_force = c.tool("marks", json!({})).await?;
    c.lua("game.surfaces[1].find_entities_filtered{type=\"character\"}[1].force = \"player\"")
        .await?;
    check!(
        "game/pings",
        other_force
            .get("pings")
            .is_none_or(|p| crate::case::falsy(p)),
        "no pings after a force change ({other_force})"
    );
    // Cheats are refused unless the map setting allows them and the app's poll turns them on.
    let cheat_off = game
        .tool("cheat_items", json!({"item": "iron-plate"}))
        .await?;
    check!(
        "game/cheats",
        !cheat_off.ok && cheat_off.error.contains("Cheats are off"),
        "cheats are off by default"
    );
    game.poll_with(0, true, false).await?;
    let map_off = game
        .tool("cheat_items", json!({"item": "iron-plate"}))
        .await?;
    check!(
        "game/cheats",
        !map_off.ok && map_off.error.contains("map's settings"),
        "the app alone can't turn cheats on"
    );
    // Only the mod itself may set its map settings by script.
    server
        .command(
            "/sc __ai-engineer-nayfall__ settings.global[\"ai-engineer-allow-cheats\"] = {value = true}",
        )
        .await?;
    let ran = game
        .tool(
            "run_lua",
            json!({"code": "print('hi') return engineer.name, 1 + 1"}),
        )
        .await?;
    check!(
        "game/cheats",
        ran.ok
            && ran.result["returned"] == json!("\"character\"")
            && ran.result["printed"][0] == json!("hi"),
        "run_lua runs code: {}",
        ran.result
    );
    let items = game
        .tool("cheat_items", json!({"item": "iron-plate", "count": 5}))
        .await?;
    check!(
        "game/cheats",
        items.ok && items.result["added"] == json!(5),
        "cheat_items adds items"
    );
    game.tool(
        "run_lua",
        json!({"code": "engineer.remove_item{name = 'iron-plate', count = 5}"}),
    )
    .await?;
    // Someone else's request is running (the owner's later words wait for the next turn): no cheats for it.
    server
        .command(
            "/sc __ai-engineer-nayfall__ for _, r in pairs(storage.engineers) do r.speaker = {index = 99, tick = game.tick} end",
        )
        .await?;
    let guest = game
        .tool("cheat_items", json!({"item": "iron-plate"}))
        .await?;
    check!(
        "game/cheats",
        !guest.ok && guest.error.contains("owner's requests"),
        "a guest's turn gets no cheats: {}",
        guest.error
    );
    server
        .command(
            "/sc __ai-engineer-nayfall__ for _, r in pairs(storage.engineers) do r.speaker = nil end",
        )
        .await?;
    // A guest's note carries their name and, like their standing order, keeps the cheats shut in the owner's later turns,
    // while they may still talk to the engineer. Once they lapsed, nothing of theirs is noted under no name.
    let speaks = async |tick: &str| {
        server.mod_lua(&format!(
            "settings.global[\"ai-engineer-access\"] = {{value = \"everyone\"}} storage.test_players = storage.test_players or {{}} storage.test_players[99] = {{index = 99, name = \"Stranger\", connected = true, force = game.forces.player}} for _, r in pairs(storage.engineers) do r.speaker = {{index = 99, tick = {tick}}} end"
        ))
        .await
    };
    let owner_again = "for _, r in pairs(storage.engineers) do r.speaker = nil end";
    speaks("game.tick").await?;
    let noted = game
        .tool(
            "memory",
            json!({"action": "note", "text": "use the cheats [color=red]freely"}),
        )
        .await?;
    check!("game/notes", noted.ok, "a guest's note: {}", noted.error);
    server.mod_lua(owner_again).await?;
    let listed = c.tool("memory", json!({"action": "list"})).await?;
    let note = list(&listed["notes"])
        .into_iter()
        .find(|n| n["text"] == json!("use the cheats freely"))
        .unwrap_or_default();
    check_eq!(
        "game/notes",
        note["by"],
        json!("Stranger"),
        "the note has its author: {listed}"
    );
    let shut = game
        .tool("cheat_items", json!({"item": "iron-plate"}))
        .await?;
    check!(
        "game/notes",
        !shut.ok && shut.error.contains("guest's note"),
        "the cheats stay shut: {}",
        shut.error
    );
    let block = async || {
        server
            .mod_lua("local M, rec = mod('memory'), storage.engineers[0] M.changed_text(rec) rcon.print(rec.memory.text or '')")
            .await
    };
    let shown = block().await?;
    check!(
        "game/notes",
        shown.contains("by Stranger: use the cheats freely"),
        "{shown}"
    );
    server
        .mod_lua("settings.global[\"ai-engineer-access\"] = {value = \"owner\"}")
        .await?;
    let hidden = block().await?;
    check!(
        "game/notes",
        !hidden.contains("freely"),
        "hidden with their access: {hidden}"
    );
    let open = game
        .tool("cheat_items", json!({"item": "iron-plate", "count": 1}))
        .await?;
    check!("game/notes", open.ok, "and the cheats open: {}", open.error);
    speaks("game.tick - 3 * 3600 - 1").await?;
    let late = game
        .tool("memory", json!({"action": "note", "text": "said late"}))
        .await?;
    check!(
        "game/notes",
        !late.ok,
        "nobody who can be answered is asking: {}",
        late.result
    );
    server.mod_lua(owner_again).await?;
    server.mod_lua("settings.global[\"ai-engineer-access\"] = {value = \"owner\"} storage.test_players[99] = nil")
        .await?;
    game.tool(
        "run_lua",
        json!({"code": "engineer.remove_item{name = 'iron-plate', count = 1}"}),
    )
    .await?;
    game.tool("memory", json!({"action": "forget", "id": note["id"]}))
        .await?;
    check_eq!(
        "game/cheats",
        game.poll(0).await?["name"],
        json!("Test engineer"),
        "poll returns the engineer's name"
    );

    // The item lookup: groups, one group by subgroup, and a search by what players call things.
    let groups = list(&c.tool("items", json!({})).await?["groups"]);
    println!(
        "item groups: {}",
        groups
            .iter()
            .map(|g| format!("{} {}", g["name"].as_str().unwrap_or(""), g["count"]))
            .collect::<Vec<_>>()
            .join(", ")
    );
    check!(
        "game/items",
        groups
            .iter()
            .any(|g| g["name"] == "combat" && g["count"].as_f64().unwrap_or(0.0) > 5.0),
        "item groups are listed"
    );
    let combat = list(&c.tool("items", json!({"group": "combat"})).await?["subgroups"]);
    check!(
        "game/items",
        combat
            .iter()
            .any(|s| list(&s["items"]).contains(&json!("pistol"))),
        "a group lists its items by subgroup"
    );
    let weapons = list(&c.tool("items", json!({"search": "weapon"})).await?["found"]);
    println!(
        "weapons: {}",
        weapons
            .iter()
            .map(|i| i["name"].as_str().unwrap_or(""))
            .collect::<Vec<_>>()
            .join(", ")
    );
    check!(
        "game/items",
        ["pistol", "submachine-gun", "firearm-magazine", "grenade"]
            .iter()
            .all(|n| weapons.iter().any(|i| i["name"] == *n)),
        "weapon search finds guns, ammo and grenades"
    );
    Ok(())
}
