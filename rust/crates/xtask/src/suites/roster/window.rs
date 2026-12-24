//! The window's handlers, what a removal hands back, and pairing again.
use super::*;

pub(super) async fn window(server: &Server, two: i64) -> R<()> {
    // ---- Review round 3 -----------------------------------------------------------------------------------------------------
    // (Room under the cap first: the last one the window made goes.)
    let last = owned(server, 3).await?.last().expect("an engineer").0;
    say(server, 3, &format!("remove {last} confirm")).await?;
    say(server, 3, "create \"Zed\"").await?;
    let zed = owned(server, 3).await?.last().expect("an engineer").0;
    let first = owned(server, 3).await?[0].0;
    let anna = fake(3, "Anna");

    // H1: filming follows the selected engineer; removing a filmed one lets its viewers go (cameras and timelapses).
    let film = |who: &str| format!("rcon.print(mod('director').film_engineer({who}))");
    check_eq!(
        "roster/film",
        j(server, &film(&anna)).await?,
        json!(zed),
        "Anna selected Zed (just made): she films it"
    );
    say(server, 3, &format!("select {first}")).await?;
    check_eq!(
        "roster/film",
        j(server, &film(&anna)).await?,
        json!(first),
        "and the one she selects after"
    );
    say(server, 3, &format!("select {zed}")).await?;
    // (One call: the director's own tick drops a camera whose player doesn't exist.)
    let filmed = j(
        server,
        &tpl(
            concat!(
                "local D = mod('director') storage.cams = storage.cams or {} storage.timelapses = storage.timelapses or {} ",
                "storage.cams[9] = {engineer = @zed@, x = 0, y = 0} storage.cams[3] = {engineer = @first@, x = 0, y = 0} ",
                "storage.timelapses[11] = {engineer = @zed@, follows = 0, wides = 0, folder = 'f', next = 1e9, interval = 60} storage.timelapses[3] = {engineer = @first@, follows = 0, wides = 0, folder = 'f', next = 1e9, interval = 60} ",
                "D.forget_engineer({id = @zed@}) rcon.print(helpers.table_to_json({cam = storage.cams[9] ~= nil, tl = storage.timelapses[11] ~= nil, other_cam = storage.cams[3] ~= nil, other_tl = storage.timelapses[3] ~= nil}))",
            ),
            &[("zed", &zed), ("first", &first)],
        ),
    )
    .await?;
    check_eq!(
        "roster/film",
        filmed,
        json!({"cam": false, "tl": false, "other_cam": true, "other_tl": true}),
        "its viewers are let go, others' cameras stay"
    );

    // H2: its reservations are not believed after it goes (layout index and revisions), its paused drills restart even when it is dead.
    modl(
        server,
        &tpl(
            concat!(
                "local G = mod('goals') storage.layout_index = {nauvis = {stale = true}} storage.rev_before = G.layout_rev('nauvis') ",
                "local d = game.surfaces[1].create_entity{name = 'burner-mining-drill', position = {40, 40}, force = 'player'} d.disabled_by_script = true ",
                "storage.engineers[@zed@].pollution_control = {paused = {[1] = d}} storage.engineers[@zed@].entity.die() rcon.print('ok')",
            ),
            &[("zed", &zed)],
        ),
    )
    .await?;
    check_match!(
        "roster/dead-removal",
        line0(&say(server, 3, &format!("remove {zed} confirm")).await?),
        "^removed",
        "a dead engineer is removed too"
    );
    let after = j(
        server,
        concat!(
            "local G = mod('goals') local d = game.surfaces[1].find_entities_filtered{name = 'burner-mining-drill'}[1] ",
            "rcon.print(helpers.table_to_json({index = storage.layout_index == nil, rev = G.layout_rev('nauvis') > storage.rev_before, drill = d.disabled_by_script}))",
        ),
    )
    .await?;
    check_eq!(
        "roster/dead-removal",
        after,
        json!({"index": true, "rev": true, "drill": false}),
        "layout index dropped, revisions moved, drill restarted though the body was dead"
    );

    // H3: a removed player's engineers go through the same cleanup, in order; their grants and selection too; viewers' windows refresh.
    say(server, 3, &format!("assign {first} Bob")).await?;
    say(server, 7, &format!("select {first}")).await?;
    check_eq!(
        "roster/player-removed",
        server
            .raw(APP, "test_player_removed", json!({"index": 7}))
            .await?["ok"],
        json!(true),
        "Bob is removed"
    );
    let gone7 = j(
        server,
        &tpl(
            "rcon.print(helpers.table_to_json({eng = storage.engineers[30] ~= nil, sel = (storage.selected or {})[7] ~= nil, grant = ((storage.grants or {})[@first@] or {})[7] ~= nil, grants_two = ((storage.grants or {})[@two@] or {})[7] ~= nil, app = mod('util').owns_app(7)}))",
            &[("first", &first), ("two", &two)],
        ),
    )
    .await?;
    check_eq!(
        "roster/player-removed",
        gone7,
        json!({"eng": false, "sel": false, "grant": false, "grants_two": false, "app": false}),
        "Bob's engineer, selection, grants and app are gone"
    );
    check!(
        "roster/player-removed",
        !owned(server, 3).await?.is_empty(),
        "Anna's engineers stay"
    );

    // H4: a window sends for the engineer it displays, never redirected; one the player may not use gets nothing.
    say(server, 3, &format!("assign {first} Bob")).await?;
    let sent = async |id: i64| events(server, id, "message").await.map(|e| e.len());
    let (n1, n2) = (sent(first).await?, sent(zed).await?);
    server
        .raw(APP, "test_player", json!({"index": 7, "name": "Bob"}))
        .await?;
    let stale = server
        .raw(
            APP,
            "test_say",
            json!({"as": 9, "text": "from a stale window", "window": first}),
        )
        .await?;
    check_match!(
        "roster/window-send",
        error_of(&stale),
        "^stale-window",
        "Cy (revoked) sending from a window that still shows it"
    );
    check_eq!(
        "roster/window-send",
        (sent(first).await?, sent(zed).await?),
        (n1, n2),
        "nothing sent, nothing redirected to anyone else"
    );
    let ok = server
        .raw(
            APP,
            "test_say",
            json!({"as": 3, "text": "from the displayed one", "window": first}),
        )
        .await?;
    check_eq!(
        "roster/window-send",
        und(&ok, "error"),
        undefined(),
        "Anna's window works"
    );
    check_eq!(
        "roster/window-send",
        sent(first).await?,
        n1 + 1,
        "Anna's window for Anna One reaches Anna One, whatever else she had selected"
    );

    // M5: every control and confirmation is bound to the engineer the window displays.
    let (a, b) = (first, owned(server, 3).await?[1].0);
    check_match!(
        "roster/bound-controls",
        gui(server, 3, "remove", None, Some(a)).await?,
        "^click-again",
        "armed on A"
    );
    check_match!(
        "roster/bound-controls",
        gui(server, 3, "remove", None, Some(b)).await?,
        "^click-again",
        "the second click on another engineer only arms that one"
    );
    check_eq!(
        "roster/bound-controls",
        owned(server, 3).await?.len(),
        2,
        "nothing removed"
    );
    check_match!(
        "roster/bound-controls",
        gui(server, 9, "remove", None, Some(a)).await?,
        "^only-owner-remove\\|Anna",
        "a guest's click on it"
    );
    check_match!(
        "roster/bound-controls",
        gui(server, 9, "assign", Some(json!("Dee")), Some(a)).await?,
        "^only-owner-assign",
        "a guest's assign"
    );
    let (c0a, c0b) = (chat_gen(server, a).await?, chat_gen(server, b).await?);
    let confirm = j(
        server,
        &tpl(
            "local g = mod('gui') local p = @p@ rcon.print(helpers.table_to_json({g.confirm_clear(p, @a@), g.confirm_clear(p, @b@), g.confirm_clear(p, @b@)}))",
            &[("p", &anna), ("a", &a), ("b", &b)],
        ),
    )
    .await?;
    check_eq!(
        "roster/bound-controls",
        confirm,
        json!([false, false, true]),
        "armed on A, clicked on B: only arms B; the second B click confirms"
    );
    modl(
        server,
        &tpl(
            "mod('bridge').clear(@cy@, @a@) rcon.print('ok')",
            &[("cy", &fake(9, "Cy")), ("a", &a)],
        ),
    )
    .await?;
    check_eq!(
        "roster/bound-controls",
        chat_gen(server, a).await?,
        c0a,
        "a guest's clear on it does nothing (owner rechecked right before the change)"
    );
    modl(
        server,
        &tpl(
            "mod('bridge').clear(@anna@, @b@) rcon.print('ok')",
            &[("anna", &anna), ("b", &b)],
        ),
    )
    .await?;
    check_eq!(
        "roster/bound-controls",
        (chat_gen(server, a).await?, chat_gen(server, b).await?),
        (c0a, c0b + 1.0),
        "the owner's clears exactly the one named"
    );

    // M6: what an engineer carries is handed back with the native stack transfer (stateful items keep their state); a spill that fails
    // keeps the engineer and everything in it; the real spill is verified.
    modl(
        server,
        &tpl(
            concat!(
                "local R = mod('roster') R._dest = R._dest or R.destination R._spill = R._spill or R.spill ",
                "local chest = game.surfaces[1].create_entity{name = 'steel-chest', position = {-40, -40}, force = 'player'} R.destination = function() return chest.get_inventory(defines.inventory.chest) end ",
                "local e = storage.engineers[@b@].entity local arm = e.get_inventory(defines.inventory.character_armor)[1] arm.set_stack{name = 'modular-armor'} arm.grid.put{name = 'solar-panel-equipment'} ",
                "e.insert{name = 'repair-pack', count = 1} for i = 1, #e.get_inventory(defines.inventory.character_main) do local s = e.get_inventory(defines.inventory.character_main)[i] if s.valid_for_read and s.name == 'repair-pack' then s.durability = 5 end end ",
                "e.insert{name = 'iron-plate', count = 33} rcon.print('ok')",
            ),
            &[("b", &b)],
        ),
    )
    .await?;
    say(server, 3, &format!("select {b}")).await?;
    say(server, 3, &format!("remove {b} confirm")).await?;
    let stored = j(
        server,
        concat!(
            "local inv = game.surfaces[1].find_entities_filtered{name = 'steel-chest'}[1].get_inventory(defines.inventory.chest) local o = {plates = inv.get_item_count('iron-plate'), grid = 0, dur = false} ",
            "local arm = inv.find_item_stack('modular-armor') if arm and arm.grid then for _ in pairs(arm.grid.equipment) do o.grid = o.grid + 1 end end ",
            "for i = 1, #inv do local s = inv[i] if s.valid_for_read and s.name == 'repair-pack' and s.durability == 5 then o.dur = true end end rcon.print(helpers.table_to_json(o))",
        ),
    )
    .await?;
    check_eq!(
        "roster/hand-back",
        flags(&[
            json!(num(&stored["plates"]) >= 33.0),
            stored["grid"].clone(),
            stored["dur"].clone()
        ]),
        vec![json!(true), json!(1), json!(true)],
        "armor keeps its grid, the pack its durability, the plates come back: {stored}"
    );
    check_eq!(
        "roster/hand-back",
        owned(server, 3).await?.len(),
        1,
        "removed"
    );
    // A spill that fails (no owner to hand back to; nothing can be put down): nothing is lost and the engineer stays.
    say(server, 3, "create \"Keep\"").await?;
    let keep = owned(server, 3).await?.last().expect("an engineer").0;
    modl(
        server,
        &tpl(
            "local R = mod('roster') R.destination = function() return nil end R.spill = function() return false end storage.engineers[@keep@].entity.insert{name = 'coal', count = 11} rcon.print('ok')",
            &[("keep", &keep)],
        ),
    )
    .await?;
    let coal = async || {
        j(server, &tpl("rcon.print(storage.engineers[@keep@] and storage.engineers[@keep@].entity.get_item_count('coal') or -1)", &[("keep", &keep)])).await
    };
    check_match!(
        "roster/failed-spill",
        line0(&say(server, 3, &format!("remove {keep} confirm")).await?),
        "^remove-failed\\|.*\\|\\d+",
        "told why"
    );
    check_eq!(
        "roster/failed-spill",
        coal().await?,
        json!(11),
        "the engineer and its coal are still there"
    );
    check_eq!(
        "roster/failed-spill",
        j(
            server,
            &tpl(
                "rcon.print(tostring(storage.engineers[@keep@] ~= nil and storage.goals ~= nil))",
                &[("keep", &keep)]
            )
        )
        .await?,
        json!(true),
        "still recorded"
    );
    // The real spill, verified: it puts the stack on the ground.
    modl(
        server,
        "local R = mod('roster') R.spill = R._spill rcon.print('ok')",
    )
    .await?;
    check_match!(
        "roster/failed-spill",
        line0(&say(server, 3, &format!("remove {keep} confirm")).await?),
        "^removed-dropped\\|.*\\|0\\|\\d+$",
        "dropped"
    );
    check_eq!(
        "roster/failed-spill",
        j(server, "local n = 0 for _, g in pairs(game.surfaces[1].find_entities_filtered{name = 'item-on-ground'}) do if g.stack.name == 'coal' then n = n + g.stack.count end end rcon.print(n)").await?,
        json!(11),
        "all of it is on the ground"
    );
    modl(
        server,
        "local R = mod('roster') R.destination = R._dest rcon.print('ok')",
    )
    .await?;

    // Final review: a deleted player's engineer whose things can be put nowhere is emptied into a chest, never cleared; if even that
    // fails it stays whole.
    raw_ok(
        server,
        "test_engineer",
        json!({"owner": 15, "id": 90, "name": "Rescue", "position": {"x": -20, "y": 30}}),
    )
    .await?;
    let give = "local e = storage.engineers[90].entity local arm = e.get_inventory(defines.inventory.character_armor)[1] arm.set_stack{name = 'modular-armor'} arm.grid.put{name = 'solar-panel-equipment'} e.insert{name = 'iron-plate', count = 77}";
    modl(
        server,
        &format!(
            "local R = mod('roster') R._dest = R._dest or R.destination R._spill = R._spill or R.spill R._rescue = R._rescue or R.rescue_chest {give} \
             R.destination = function() return nil end R.spill = function() return false end R.rescue_chest = function() return nil end \
             storage.engineers[90].entity.get_inventory(defines.inventory.character_main) rcon.print('ok')"
        ),
    )
    .await?;
    let plates = async || {
        j(server, "rcon.print(storage.engineers[90] and storage.engineers[90].entity.get_item_count('iron-plate') or -1)").await
    };
    raw_ok(server, "test_player_removed", json!({"index": 15})).await?;
    check_eq!(
        "roster/rescue",
        plates().await?,
        json!(77),
        "no chest could be made: the engineer stays with everything (nothing cleared)"
    );
    modl(
        server,
        // (It is nobody's by now, and tried again now and then.)
        "local R = mod('roster') R.rescue_chest = R._rescue R.sweep() rcon.print('ok')",
    )
    .await?;
    let rescued = j(
        server,
        concat!(
            "local o = {gone = storage.engineers[90] == nil, plates = 0, grid = 0} for _, c in pairs(game.surfaces[1].find_entities_filtered{name = 'steel-chest', position = {-20, 30}, radius = 14}) do local inv = c.get_inventory(defines.inventory.chest) o.plates = o.plates + inv.get_item_count('iron-plate') local a = inv.find_item_stack('modular-armor') if a and a.grid then for _ in pairs(a.grid.equipment) do o.grid = o.grid + 1 end end end rcon.print(helpers.table_to_json(o))",
        ),
    )
    .await?;
    check_eq!(
        "roster/rescue",
        flags(&[
            rescued["gone"].clone(),
            json!(num(&rescued["plates"]) >= 77.0),
            rescued["grid"].clone()
        ]),
        vec![json!(true), json!(true), json!(1)],
        "emptied into a chest, state kept: {rescued}"
    );
    modl(
        server,
        "local R = mod('roster') R.destination = R._dest R.spill = R._spill rcon.print('ok')",
    )
    .await?;

    say(server, 3, "create \"Fresh\"").await?;
    pairing_rules(server).await?;
    super::super::roster_follow::run(server).await?;
    let _ = PRELUDE;
    println!("Roster test passed.");
    Ok(())
}
