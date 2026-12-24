//! Names, colours, the cap and who may see, speak to and stop an engineer.
use super::*;

pub(super) async fn access(server: &Server) -> R<(i64, i64, i64)> {
    // ---- Names: above the head for every player, on the map for its force (the owner's colour needs a real player: stubbed).
    let labels = j(
        server,
        "local W, rec = mod('where'), storage.engineers[20] local real = W.owner_player W.owner_player = function() return {color = {1, 1, 1}} end mod('engineer').decorate(rec) W.owner_player = real \
         local function seen(o) return {text = o.text, players = #(o.players or {}), forces = #(o.forces or {}), own = o.forces and o.forces[1] == rec.entity.force or false} end \
         rcon.print(helpers.table_to_json({head = seen(rec.label), map = seen(rec.marker_name)}))",
    )
    .await?;
    check_eq!(
        "roster/labels",
        labels,
        json!({"head": {"text": "Anna One", "players": 0, "forces": 0, "own": false},
            "map": {"text": "    Anna One", "players": 0, "forces": 1, "own": true}}),
        "everyone sees the name, its force sees it on the map"
    );

    // ---- Its own color (/ai color) paints the body and both names, opaque like a player's name.
    let painted = j(
        server,
        "local W, rec = mod('where'), storage.engineers[20] local real = W.owner_player W.owner_player = function() return {color = {1, 1, 1}} end \
         mod('engineer').set_color(rec, {r = 1, g = 0, b = 0, a = 0.5}) W.owner_player = real \
         local function c(o) local k = o.color return {k.r, k.g, k.b, k.a} end \
         rcon.print(helpers.table_to_json({head = c(rec.label), map = c(rec.marker_name), body = rec.entity.color.r}))",
    )
    .await?;
    check_eq!(
        "roster/color",
        painted,
        json!({"head": [1, 0, 0, 1], "map": [1, 0, 0, 1], "body": 1}),
        "the engineer's color is on its body and its names"
    );
    // (In the chat too, light enough to read; an engineer without a color talks in its owner's.)
    let talks = j(
        server,
        "local U, rec = mod('util'), storage.engineers[20] \
         local out = {red = U.chat_color(rec), none = U.chat_color({}, {r = 1, g = 0.63, b = 0.26}), black = U.chat_color({color = {0, 0, 0}})} \
         mod('gui').log(20, rec.name, 'hello') local l = storage.chat_log[20] out.window = l[#l].color \
         rcon.print(helpers.table_to_json(out))",
    )
    .await?;
    check_eq!(
        "roster/chat-color",
        talks,
        json!({"red": "1.00,0.29,0.29", "none": "1.00,0.63,0.26", "black": "0.50,0.50,0.50", "window": "1.00,0.29,0.29"}),
        "the engineer talks in its color"
    );

    // ---- The cap: three by default; a fourth is refused; lowering it deletes nobody and blocks the next.
    check_match!(
        "roster/cap",
        line0(&say(server, 3, "create \"Two\"").await?),
        "^made\\|.*#2.*Two",
        "second"
    );
    check_match!(
        "roster/cap",
        line0(&say(server, 3, "create \"Three\"").await?),
        "^made\\|.*#3.*Three",
        "third"
    );
    let fourth = say(server, 3, "create \"Four\"").await?;
    check_match!(
        "roster/cap",
        line0(&fourth),
        "^cap\\|",
        "{}",
        line0(&fourth)
    );
    check_eq!(
        "roster/cap",
        owned(server, 3)
            .await?
            .iter()
            .map(|e| e.1)
            .collect::<Vec<_>>(),
        vec![1, 2, 3],
        "numbers #1..#3"
    );
    setting(server, "ai-engineer-max-per-player", json!(2)).await?;
    check_eq!(
        "roster/cap",
        owned(server, 3).await?.len(),
        3,
        "lowering the cap deletes nobody"
    );
    check_match!(
        "roster/cap",
        line0(&say(server, 3, "create \"Again\"").await?),
        "^cap\\|",
        "and blocks the next"
    );
    // (Assigned ones aren't counted: Bob has one of his own and may be given more.)
    setting(server, "ai-engineer-max-per-player", json!(3)).await?;
    let ids: Vec<i64> = owned(server, 3).await?.iter().map(|e| e.0).collect();
    let (one, two, three) = (ids[0], ids[1], ids[2]);
    check!(
        "roster/cap",
        one == 20 && two > one && three > two,
        "ids only grow: {one} {two} {three}"
    );

    // ---- A guest without an app: nothing without an assignment (owner-only), then chat and watch, never control.
    check_eq!(
        "roster/guest",
        und(&view(server, 9).await?, "selected"),
        undefined(),
        "Cy sees nothing to select"
    );
    check_eq!(
        "roster/guest",
        view(server, 9).await?["may"][one.to_string()],
        json!(false),
        "Cy may not use Anna One"
    );
    let cy0 = say(server, 9, "hello there").await?;
    check!(
        "roster/guest",
        !error_of(&cy0).is_empty() || cy0["lines"].as_array().is_some_and(|l| !l.is_empty()),
        "refused: not Cy's engineer"
    );
    check_eq!(
        "roster/guest",
        events(server, one, "message").await?.len(),
        0,
        "nothing reached the engineer"
    );
    check_match!(
        "roster/guest",
        line0(&say(server, 9, &format!("assign {one} Dee")).await?),
        "^only-owner-assign\\|Anna",
        "a guest can't assign"
    );
    check_match!(
        "roster/guest",
        line0(&say(server, 3, &format!("assign {one} Cy")).await?),
        "^assigned\\|.*Anna One\\|Cy$",
        "Anna assigns it"
    );
    check_eq!(
        "roster/guest",
        view(server, 9).await?["usable"],
        json!([one]),
        "assigned: Cy may use it even with Owner only"
    );
    check_match!(
        "roster/guest",
        line0(&say(server, 9, &format!("select {one}")).await?),
        "^selected",
        "Cy selects it"
    );
    check_eq!(
        "roster/guest",
        und(&say(server, 9, "walk to the iron").await?, "error"),
        undefined(),
        "Cy talks to it"
    );
    let from: Vec<Value> = events(server, one, "message")
        .await?
        .iter()
        .map(|e| e["from"].clone())
        .collect();
    check_eq!(
        "roster/guest",
        from,
        vec![json!("Cy")],
        "Cy's message reached the engineer, by name"
    );
    for word in ["clear", "autopilot", "name Zed"] {
        check_match!(
            "roster/guest",
            error_of(&say(server, 9, word).await?),
            "^owner-only-do\\|Anna",
            "{word} is the owner's"
        );
    }
    for text in [
        format!("remove {one} confirm"),
        format!("unassign {one} Cy"),
        "create \"Mine\"".to_string(),
    ] {
        check!(
            "roster/guest",
            say(server, 9, &text)
                .await?
                .get("lines")
                .and_then(|l| l.get(0))
                .is_some(),
            "{text} answers"
        );
    }
    check_eq!(
        "roster/guest",
        owned(server, 3).await?.len(),
        3,
        "Cy removed and created nothing of Anna's"
    );
    check_eq!(
        "roster/guest",
        owned(server, 9).await?.len(),
        0,
        "Cy has no app: no engineer of their own"
    );
    check_eq!(
        "roster/guest",
        events(server, one, "stop").await?.len() + events(server, one, "reset").await?.len(),
        0,
        "no stop or clear reached it"
    );
    // Stop is for whoever may use it (owner's decision, 2026-12-19): the job, the queue, the goals and the autopilot end, and the owner reads who did it.
    let busy = format!("rcon.print(tostring((storage.keep_busy or {{}})[{one}] == true))");
    server
        .mod_lua(&format!(
            "storage.keep_busy = storage.keep_busy or {{}} storage.keep_busy[{one}] = true rcon.print(1)"
        ))
        .await?;
    check_eq!(
        "roster/guest",
        error_of(&say(server, 9, "stop").await?),
        "",
        "an allowed guest may stop it"
    );
    check_eq!(
        "roster/guest",
        events(server, one, "stop").await?.len(),
        1,
        "the stop reached the engineer"
    );
    check_eq!(
        "roster/guest",
        server.mod_lua(&busy).await?.trim(),
        "false",
        "its autopilot is off"
    );
    let told = server
        .mod_lua(&format!(
            "local out = 'no' for _, l in ipairs(storage.chat_log[{one}] or {{}}) do if type(l.text) == 'string' and l.text:find('Cy stopped me', 1, true) then out = 'yes' end end rcon.print(out)"
        ))
        .await?;
    check_eq!(
        "roster/guest",
        told.trim(),
        "yes",
        "the owner's chat says who stopped it"
    );
    check_eq!(
        "roster/guest",
        chat_gen(server, one).await?,
        0.0,
        "no clear"
    );

    // ---- Two viewers of one engineer: Cy and Dee both see it and speak to it; Anna reads both in its shared chat.
    say(server, 3, &format!("assign {one} Dee")).await?;
    say(server, 11, &format!("select {one}")).await?;
    let echoed = say(server, 11, "I am here too").await?;
    let echo_lines: Vec<&str> = echoed["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    check!(
        "roster/viewers",
        echo_lines
            .iter()
            .any(|l| l.starts_with("said|") && l.ends_with("|I am here too")),
        "the speaker's own message is echoed in the game chat: {echo_lines:?}"
    );
    let log = j(
        server,
        &tpl(
            "local o = {} for _, l in ipairs(storage.chat_log[@one@] or {}) do if l.by then o[#o + 1] = l.by .. ':' .. l.text end end rcon.print(helpers.table_to_json(o))",
            &[("one", &one)],
        ),
    )
    .await?;
    let lines: Vec<&str> = log
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    check!(
        "roster/viewers",
        lines.contains(&"9:walk to the iron") && lines.contains(&"11:I am here too"),
        "both viewers' lines are in its one conversation: {lines:?}"
    );
    let from: Vec<Value> = events(server, one, "message")
        .await?
        .iter()
        .map(|e| e["from"].clone())
        .collect();
    check_eq!(
        "roster/viewers",
        from,
        vec![json!("Cy"), json!("Dee")],
        "both reached it"
    );
    check_eq!(
        "roster/viewers",
        vec![
            view(server, 9).await?["selected"].clone(),
            view(server, 11).await?["selected"].clone()
        ],
        vec![json!(one), json!(one)],
        "both select it"
    );

    // ---- A guest who also hosts: Bob has an app and his own engineer, and is given Anna's second one.
    say(server, 3, &format!("assign {two} Bob")).await?;
    let bob = view(server, 7).await?;
    check_eq!(
        "roster/bob",
        bob["usable"],
        json!([30, two]),
        "his own first, then the one assigned"
    );
    check_eq!(
        "roster/bob",
        vec![bob["own"].clone(), bob["selected"].clone()],
        vec![json!(true), json!(30)],
        "own and selected"
    );
    check_match!(
        "roster/bob",
        line0(&say(server, 7, &format!("select {two}")).await?),
        "^selected-guest",
        "selecting the assigned one"
    );
    check_eq!(
        "roster/bob",
        view(server, 7).await?["own"],
        json!(false),
        "no longer his own"
    );
    say(server, 7, "from Bob to Anna's #2").await?;
    let from: Vec<Value> = events(server, two, "message")
        .await?
        .iter()
        .map(|e| e["from"].clone())
        .collect();
    check_eq!(
        "roster/bob",
        from,
        vec![json!("Bob")],
        "his message reached #2"
    );
    check_match!(
        "roster/bob",
        error_of(&say(server, 7, "stop").await?),
        "^$",
        "an allowed guest may stop the engineer he selected"
    );
    check_eq!(
        "roster/bob",
        events(server, two, "stop").await?.len(),
        1,
        "#2 was stopped"
    );
    check_eq!(
        "roster/bob",
        events(server, 30, "stop").await?.len(),
        0,
        "and did not stop his own"
    );
    check_match!(
        "roster/bob",
        line0(&say(server, 7, "select 30").await?),
        "^selected",
        "back on his own"
    );
    say(server, 7, "stop").await?;
    check_eq!(
        "roster/bob",
        events(server, 30, "stop").await?.len(),
        1,
        "back on his own, stop is his"
    );

    Ok((one, two, three))
}
