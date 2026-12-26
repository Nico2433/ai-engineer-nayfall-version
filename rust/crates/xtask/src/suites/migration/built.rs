//! The save the old release makes: what is running in it when it is saved.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// 1. Build the 0.2.40 save.
pub(super) async fn build(server: &Server, ctx: &Ctx) -> R<Built> {
    let a = server.game("mig-a");
    let b = server.game("mig-b");
    server.lua("rcon.print(1)").await?;
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-200,-200},{200,200}}}) do if e.type~='character' then e.destroy() end end ",
            "local t={} for x=-200,199 do for y=-200,199 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
            "for _,e in pairs(s.find_entities_filtered{force='enemy'}) do e.destroy() end ",
            "local eei=s.create_entity{name='electric-energy-interface',position={-12,-12},force='player'} eei.power_production=10000000/60 eei.electric_buffer_size=100000000 ",
            "s.create_entity{name='small-electric-pole',position={-10.5,-10.5},force='player'} ",
            "local f=game.forces.player for _,n in pairs({'steam-power','electronics','automation-science-pack','automation','logistics'}) do f.technologies[n].researched=true end ",
            "f.chart(s,{{-96,-96},{96,96}}) rcon.print('ready')",
        ))
        .await?;
    // Two owners: the test owner 0 (app A) and owner 7 (app B, no player needs to exist).
    a.test_spawn(Some((0.0, 0.0)), None, None).await?;
    check_eq!(
        "migration/build",
        server
            .raw("mig-b", "test_pair", json!({"owner": 7}))
            .await?["ok"],
        json!(true),
        "owner 7 paired"
    );
    let spawned = modl(
        server,
        concat!(
            "local E = mod('engineer') ",
            "E.spawn_at(7, game.surfaces[1], game.forces.player, {x = 40, y = 40}, {0.2, 0.6, 1}, 'Second engineer') ",
            "local r = storage.engineers[7] or {} rcon.print(tostring(r.owner))",
        ),
    )
    .await?;
    check_eq!(
        "migration/build",
        spawned.trim(),
        "7",
        "owner 7's engineer spawned"
    );
    for (who, name) in [(0, "A"), (7, "B")] {
        modl(
            server,
            &format!(
                "local rec for _, r in pairs(storage.engineers) do if r.owner == {who} then rec = r end end \
                 for _, i in pairs({{{{'iron-plate',600}},{{'copper-plate',600}},{{'wood',40}}}}) do rec.entity.insert{{name=i[1],count=i[2]}} end rcon.print('{name}')"
            ),
        )
        .await?;
    }
    // Models: A's catalog, and B's with a request B's owner made (poll returns it until acknowledged).
    a.models(json!({"catalog": [{"name": "claude", "label": "Claude"}, {"name": "local", "label": "Local"}], "default": "claude", "active": "claude"})).await?;
    b.models(json!({"catalog": [{"name": "gpt", "label": "GPT"}, {"name": "mini", "label": "Mini"}], "default": "gpt", "active": "gpt"})).await?;
    let said = server
        .command(&format!(
            "/aie {}",
            json!({"op": "test_model", "app": "mig-b", "as": 7, "name": "mini"})
        ))
        .await?;
    check_match!(
        "migration/build",
        said,
        "(?i)switching to Mini",
        "B's model request"
    );
    // A pairing waiting for its owner.
    check!(
        "migration/build",
        !crate::case::falsy(&server.game("mig-c").pair("123456").await?["waiting"]),
        "a code waits"
    );
    // Settings the app sent with a poll (cheats on for A).
    a.poll_with(0, true, false).await?;
    // Pings: A's by a (test) chat, B's by the engineer's marks.
    modl(
        server,
        "local K = mod('marks') local who = {index = 7, name = 'Seven', force = game.forces.player, surface = game.surfaces[1]} K.record(who, '[gps=9,9]', 7) rcon.print('ok')",
    )
    .await?;
    server.command(&format!("/aie {}", json!({"op": "test_chat", "app": "mig-a", "index": 0, "name": "Owner", "text": "look [gps=3,4]"}))).await?;
    // Events: A has messages queued; B a reminder. The cursors are taken part of the way through.
    a.test_message("first message").await?;
    a.test_message("second [gps=5,5] message").await?;
    modl(server, "local U = mod('util') U.emit(7, 'reminder', {note = 'b-reminder-1'}) U.emit(7, 'reminder', {note = 'b-reminder-2'}) rcon.print('ok')").await?;
    // The shared chat (headless: no window to write to, so the conversation is stored as gui.lua does) and statuses, written into
    // the mod's own `storage` (the TS suite wrote them through a plain `/sc`, i.e. into the scenario's storage, so its chat and status
    // comparisons compared nothing; here they are real).
    server
        .mod_lua(concat!(
            "storage.chat_log[0] = {{who='Owner',by=0,text='hello engineer'},{who='Test engineer',text='hello owner',color='0.6,0.85,1'},{text='walking',log=true},{who='Guest',by=3,text='can I help?'}} ",
            "storage.chat_log[7] = {{who='Seven',by=7,text='hi second'},{who='Second engineer',text='hi',color='0.6,0.85,1'}} ",
            "storage.status[0] = 'Thinking... · $0.12' storage.status[7] = 'Working' rcon.print('ok')",
        ))
        .await?;
    // Goals: the same local id g1 in both ledgers.
    let ga = a
        .tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 15}),
        )
        .await?;
    check!("migration/build", ga.ok, "A's goal: {}", ga.error);
    let gb = b
        .tool(
            "goal",
            json!({"item": "electronic-circuit", "per_minute": 12}),
        )
        .await?;
    check!("migration/build", gb.ok, "B's goal: {}", gb.error);
    // A's task queue: three walks (the first running, two waiting, the pause flag untouched). B: a direct walk job.
    for (x, y, title) in [
        (150, 0, "far east"),
        (150, 60, "south east"),
        (0, 0, "home"),
    ] {
        let q = a
            .tool(
                "queue",
                json!({"tool": "walk_to", "args": {"x": x, "y": y}, "title": title}),
            )
            .await?;
        check!("migration/build", q.ok, "queue {title}: {}", q.error);
    }
    server
        .until("the queue's first task to start", 30.0, async || {
            let chars = crate::case::number(&server.lua("rcon.print(#(game.surfaces[1].find_entities_filtered{type='character'}))").await?);
            let three = list(&snapshot(server).await?["tasks"]["0"]).len() == 3;
            let task = modl(server, "local r for _, e in pairs(storage.engineers) do if e.owner == 0 then r = e end end rcon.print(tostring(r.job and r.job.task))").await?;
            Ok((chars > 0.0 && three && task.trim() != "nil").then_some(()))
        })
        .await?;
    // B's job: a walk, started and ticked once by hand so its path request is outstanding when the game is paused and saved.
    let outstanding = modl(
        server,
        concat!(
            "local T = mod('tools') local J = mod('jobs') ",
            "local key for k, r in pairs(storage.engineers) do if r.owner == 7 then key = k end end ",
            "mod('util').turn('0:g1', game.tick, false) ",
            "T.run(key, 'walk_to', {x = 100, y = 40}) J.tick({tick = game.tick}) local n = 0 for _ in pairs(storage.path_requests) do n = n + 1 end ",
            "game.tick_paused = true rcon.print(n)",
        ),
    )
    .await?
    .trim()
    .to_string();
    println!("path requests outstanding at save: {outstanding}");
    // What each app had been sent before the save, to be resumed from a cursor in the middle.
    let sent = |p: &Value| -> Vec<Value> {
        p["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| json!([i["id"], i["kind"]]))
            .collect()
    };
    let pre_a = sent(&a.poll(0).await?);
    let pre_b = sent(&b.poll(0).await?);
    check!(
        "migration/build",
        pre_a.len() >= 3 && pre_b.len() >= 2,
        "events are waiting for both apps"
    );
    let before = snapshot(server).await?;
    check!(
        "migration/build",
        before["paths"].as_object().is_some_and(|p| !p.is_empty())
            && list(&before["turn"]).len() == 1,
        "a path request and a planner key are pending: {} {}",
        before["paths"],
        before["turn"]
    );
    // The seeding reached the mod's storage: the chat and status comparisons below are about something.
    check!(
        "migration/build",
        list(&before["chat"]["0"]).len() == 4
            && list(&before["chat"]["7"]).len() == 2
            && before["status"]["0"] == "Thinking... · $0.12"
            && before["status"]["7"] == "Working",
        "the chat and statuses were seeded into the mod's storage: {} {}",
        before["chat"],
        before["status"]
    );
    if crate::case::selector("KEEP_SAVES").is_some() {
        std::fs::write(
            ctx.save1.with_extension("json"),
            serde_json::to_string_pretty(&before).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }
    server.keep_save(&ctx.save1).await?;
    Ok(Built {
        before,
        outstanding: crate::case::number(&outstanding),
        pre_a,
        pre_b,
    })
}
