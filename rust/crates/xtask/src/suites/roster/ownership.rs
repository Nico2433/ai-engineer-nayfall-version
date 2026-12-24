//! Revoking, the owner's clear, two owners, removing and making again.
use super::*;

pub(super) async fn ownership(server: &Server, one: i64, two: i64, three: i64) -> R<()> {
    // ---- Revoking and the blacklist end it at the next read, send or click (an open window checks the same each time).
    check_match!(
        "roster/revoke",
        line0(&say(server, 3, &format!("unassign {one} Cy")).await?),
        "^took-back\\|.*\\|Cy",
        "Anna takes it back"
    );
    let revoked = view(server, 9).await?;
    check_eq!(
        "roster/revoke",
        revoked["may"][one.to_string()],
        json!(false),
        "Cy may not"
    );
    check_eq!(
        "roster/revoke",
        und(&revoked, "selected"),
        undefined(),
        "Cy's selection ended"
    );
    let before = events(server, one, "message").await?.len();
    let after_revoke = say(server, 9, "still there?").await?;
    check!(
        "roster/revoke",
        !error_of(&after_revoke).is_empty()
            || !say(server, 9, "x").await?["lines"]
                .as_array()
                .is_none_or(|l| l.is_empty()),
        "refused after the revoke"
    );
    check_eq!(
        "roster/revoke",
        events(server, one, "message").await?.len(),
        before,
        "nothing sent"
    );
    let stops = events(server, one, "stop").await?.len();
    say(server, 9, "stop").await?;
    check_eq!(
        "roster/revoke",
        events(server, one, "stop").await?.len(),
        stops,
        "nor may Cy stop it any more"
    );
    check_eq!(
        "roster/revoke",
        view(server, 11).await?["may"][one.to_string()],
        json!(true),
        "Dee's assignment stands"
    );
    setting(server, "ai-engineer-blacklist", json!("dee")).await?;
    let black = view(server, 11).await?;
    check_eq!(
        "roster/blacklist",
        vec![
            black["may"][one.to_string()].clone(),
            und(&black, "selected")
        ],
        vec![json!(false), undefined()],
        "the blacklist wins over an assignment"
    );
    say(server, 11, "blocked").await?;
    check_eq!(
        "roster/blacklist",
        events(server, one, "message").await?.len(),
        before,
        "and its messages go nowhere"
    );
    setting(server, "ai-engineer-blacklist", json!("")).await?;
    check_eq!(
        "roster/blacklist",
        view(server, 11).await?["may"][one.to_string()],
        json!(true),
        "assigned again by lifting the blacklist"
    );
    setting(server, "ai-engineer-access", json!("everyone")).await?;
    check_eq!(
        "roster/blacklist",
        view(server, 9).await?["may"][one.to_string()],
        json!(true),
        "the access setting still applies to everyone else"
    );
    setting(server, "ai-engineer-access", json!("owner")).await?;

    // ---- Owner-only clear, per engineer: Anna clears the one she selected; nothing else moves; a guest's clear is refused.
    say(server, 3, &format!("select {two}")).await?;
    say(server, 3, "clear").await?;
    let gens = j(
        server,
        &tpl(
            "rcon.print(helpers.table_to_json({storage.engineers[@one@].chat_gen or 0, storage.engineers[@two@].chat_gen or 0, storage.engineers[@three@].chat_gen or 0}))",
            &[("one", &one), ("two", &two), ("three", &three)],
        ),
    )
    .await?;
    check_eq!(
        "roster/clear",
        gens,
        json!([0, 1, 0]),
        "only the selected engineer's chat generation moved"
    );
    check_eq!(
        "roster/clear",
        events(server, two, "reset").await?.len(),
        1,
        "#2 was reset"
    );
    check_eq!(
        "roster/clear",
        events(server, one, "reset").await?.len(),
        0,
        "#1 wasn't"
    );
    say(server, 11, &format!("select {one}")).await?;
    check_match!(
        "roster/clear",
        error_of(&say(server, 11, "clear").await?),
        "^owner-only-do\\|Anna",
        "a guest's clear is refused"
    );

    // ---- Two owners: Bob doesn't see, remove or assign Anna's engineers except the one given him.
    check_match!(
        "roster/two-owners",
        line0(&say(server, 7, &format!("remove {three} confirm")).await?),
        "^only-owner-remove\\|Anna",
        "remove"
    );
    check_match!(
        "roster/two-owners",
        line0(&say(server, 7, &format!("assign {three} Cy")).await?),
        "^only-owner-assign\\|Anna",
        "assign"
    );
    check!(
        "roster/two-owners",
        !view(server, 7).await?["usable"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|u| *u == json!(three)),
        "not usable"
    );
    check_eq!(
        "roster/two-owners",
        owned(server, 3).await?.len(),
        3,
        "Anna still has three"
    );

    // ---- Remove: confirmed only; stops its job; what it carries (and the ingredients of queued crafts) comes back; what it
    // built stays; records, selection and grants go; its id is never given again.
    modl(
        server,
        &tpl(
            concat!(
                "local e = storage.engineers[@three@].entity e.insert{name='iron-plate', count=20} e.insert{name='copper-plate', count=7} ",
                "game.surfaces[1].create_entity{name='wooden-chest', position={30, 30}, force='player'} ",
                "storage.goals[@three@] = {next = 2, list = {{id = 'g1', item = 'iron-gear-wheel'}}} storage.tasks[@three@] = {list = {}} ",
                "local U = mod('util') U.emit(@three@, 'reminder', {note = 'x'}) rcon.print('ok')",
            ),
            &[("three", &three)],
        ),
    )
    .await?;
    let total = num(&j(
        server,
        &tpl(
            "rcon.print(storage.engineers[@three@].entity.get_item_count('iron-plate'))",
            &[("three", &three)],
        ),
    )
    .await?);
    modl(
        server,
        &tpl("local e = storage.engineers[@three@].entity e.begin_crafting{recipe = 'iron-gear-wheel', count = 5} rcon.print(e.crafting_queue_size)", &[("three", &three)]),
    )
    .await?;
    say(server, 3, &format!("select {three}")).await?;
    let unconfirmed = say(server, 3, &format!("remove {three}")).await?;
    check_match!(
        "roster/remove",
        line0(&unconfirmed),
        "^remove-confirm",
        "asks first"
    );
    check_eq!(
        "roster/remove",
        owned(server, 3).await?.len(),
        3,
        "not removed without the word"
    );
    say(server, 3, &format!("assign {three} Cy")).await?;
    check_match!(
        "roster/remove",
        line0(&say(server, 3, &format!("remove {three} confirm")).await?),
        "^removed(-dropped)?\\|Anna · #3 · Three",
        "removed"
    );
    let gone = j(
        server,
        &tpl(
            concat!(
                "local on = 0 local copper = 0 for _, g in pairs(game.surfaces[1].find_entities_filtered{name = 'item-on-ground'}) do if g.stack.name == 'iron-plate' then on = on + g.stack.count elseif g.stack.name == 'copper-plate' then copper = copper + g.stack.count end end ",
                "local ev = 0 for _, e in ipairs(storage.events) do if e.engineer == @three@ then ev = ev + 1 end end ",
                "rcon.print(helpers.table_to_json({rec = storage.engineers[@three@] ~= nil, goals = storage.goals[@three@] ~= nil, tasks = storage.tasks[@three@] ~= nil, ev = ev, grant = (storage.grants or {})[@three@] ~= nil, chest = #game.surfaces[1].find_entities_filtered{name = 'wooden-chest'}, ",
                "iron = on, copper = copper, chars = #game.surfaces[1].find_entities_filtered{type = 'character'}, sel = (storage.selected or {})[3]}))",
            ),
            &[("three", &three)],
        ),
    )
    .await?;
    check_eq!(
        "roster/remove",
        vec![
            gone["rec"].clone(),
            gone["goals"].clone(),
            gone["tasks"].clone(),
            gone["ev"].clone(),
            gone["grant"].clone()
        ],
        vec![
            json!(false),
            json!(false),
            json!(false),
            json!(0),
            json!(false)
        ],
        "its records are gone"
    );
    check_eq!(
        "roster/remove",
        gone["chest"],
        json!(1),
        "what was built stays"
    );
    check!(
        "roster/remove",
        num(&gone["iron"]) >= total,
        "the carried plates and the queued craft's ingredients ({total}) are on the ground: {}",
        gone["iron"]
    );
    check_eq!("roster/remove", gone["copper"], json!(7), "the copper too");
    check!(
        "roster/remove",
        gone["sel"] != json!(three),
        "selection moved off it"
    );
    check_eq!(
        "roster/remove",
        gone["chars"],
        json!(3),
        "its body is gone (Anna's two, Bob's one)"
    );
    // ---- Delete-last and recreate: the number is made again, the id is new.
    check_match!(
        "roster/remove",
        line0(&say(server, 3, "create \"Again\"").await?),
        "^made\\|.*#3",
        "recreated as #3"
    );
    let again = *owned(server, 3).await?.last().expect("an engineer");
    check_eq!(
        "roster/remove",
        (again.1, again.0 > three),
        (3, true),
        "number #3 again, a new id"
    );
    // A removed #2 is not made again as a second #3: the smallest free number.
    say(server, 3, &format!("remove {two} confirm")).await?;
    say(server, 3, "create \"Mid\"").await?;
    let mut numbers: Vec<i64> = owned(server, 3).await?.iter().map(|e| e.1).collect();
    numbers.sort();
    check_eq!(
        "roster/remove",
        numbers,
        vec![1, 2, 3],
        "numbers stay one each"
    );
    // The same handlers the window's buttons call: remove is armed by a first click, done by the second.
    say(server, 3, &format!("select {one}")).await?;
    check_match!(
        "roster/window",
        gui(server, 3, "remove", None, Some(one)).await?,
        "^click-again",
        "armed"
    );
    check_eq!(
        "roster/window",
        owned(server, 3).await?.len(),
        3,
        "not yet removed"
    );
    check_match!(
        "roster/window",
        gui(server, 3, "remove", None, Some(one)).await?,
        "^removed",
        "removed"
    );
    check_eq!("roster/window", owned(server, 3).await?.len(), 2, "removed");
    check_match!(
        "roster/window",
        gui(server, 3, "create", Some(json!("Window made")), None).await?,
        "^made",
        "made from the window"
    );
    let listing = say(server, 3, "list").await?["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    check_match!(
        "roster/window",
        listing,
        "list-row\\|[> ]\\|\\d+\\|Anna · #\\d+ · ",
        "the list"
    );

    Ok(())
}
