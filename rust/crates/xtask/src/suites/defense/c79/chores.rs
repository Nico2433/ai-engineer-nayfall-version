//! Hoarding, hunting, what was taken and the audit.
use super::*;

/// Item 14: once the fighting is over the combat gear beyond the loadout goes back to the kit chest in one trip and the loadout stays; not
/// between two clears in a row, not with enemies near; what a standing order names stays.
pub(super) async fn c79_hoard(server: &Server) -> R<()> {
    let stock_with = |extra: &str| {
        format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} local d=r.defense d.kit_on=true d.kit_next=0 d.hoard_next=0 d.busy_at=game.tick-5000 d.last=nil d.clear_target=nil \
         e.get_inventory(defines.inventory.character_armor).insert{{name='light-armor'}} \
         e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='piercing-rounds-magazine',count=40}} \
         for _,i in ipairs({{{{'gun-turret',34}},{{'firearm-magazine',600}},{{'piercing-rounds-magazine',200}},{{'atomic-bomb',40}},{{'iron-plate',100}}}}) do e.insert{{name=i[1],count=i[2]}} end \
         local c=storage.c79_chest if not (c and c.valid) then c=s.create_entity{{name='steel-chest',position={{30.5,0.5}},force='player'}} storage.c79_chest=c mod('memory').designate(r, c, 'kit') end {extra} rcon.print(1)"
        )
    };
    let stock = stock_with("");
    let counts = |what: &str| {
        format!(
            "local e={E} local c=storage.c79_chest local o={{}} for _,n in ipairs({{{what}}}) do o[n]={{pack=e.get_item_count(n),chest=c.get_item_count(n)}} end rcon.print(helpers.table_to_json(o))"
        )
    };
    let names =
        "'gun-turret','firearm-magazine','piercing-rounds-magazine','atomic-bomb','iron-plate'";
    tidy(server).await?;
    server.mod_lua(&stock).await?;
    let before = modj(server, &counts(names)).await?;
    println!("c79 hoard, before: {before}");
    // 1. Idle for a while, nothing going on: it goes back, once.
    server
        .until("the gear going back", 240.0, async || {
            let now = modj(server, &counts(names)).await?;
            // (One put after another, in the items' order: the turrets go in last.)
            Ok((now["atomic-bomb"]["chest"].as_i64().unwrap_or(0) >= 40
                && now["gun-turret"]["chest"].as_i64().unwrap_or(0) > 0)
                .then_some(now))
        })
        .await?;
    let after = modj(server, &counts(names)).await?;
    println!("c79 hoard, after: {after}");
    check!(
        "defense/c79-hoard",
        after["gun-turret"]["chest"].as_i64().unwrap_or(0) >= 25
            && after["gun-turret"]["pack"].as_i64().unwrap_or(0) >= 1
            && after["firearm-magazine"]["chest"].as_i64().unwrap_or(0) >= 600
            && after["iron-plate"]["pack"].as_i64() == Some(100)
            && after["piercing-rounds-magazine"]["pack"]
                .as_i64()
                .unwrap_or(0)
                >= 1,
        "the surplus went to the kit chest, the loadout (turrets of the target, the gun's ammo) and the materials stayed: {after}"
    );
    // 2. A clear was sent a minute ago (two in a row): nothing goes back.
    // (Set in the same breath as the stock: the kit's pass may run between two calls.)
    server
        .mod_lua(&stock_with(
            "d.clear_target={x=100,y=0,tick=game.tick-3600}",
        ))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
    let kept = modj(server, &counts("'atomic-bomb'")).await?;
    check!(
        "defense/c79-hoard",
        kept["atomic-bomb"]["pack"].as_i64().unwrap_or(0) == 40,
        "between two clears in a row the gear stays in the pack: {kept}"
    );
    // 3. What a standing order names stays; the rest goes back.
    server
        .mod_lua(&stock_with("r.memory=r.memory or {chests={},vehicles={},places={},entries={},next=1} r.memory.entries[#r.memory.entries+1]={id=99,kind='order',text='carry the atomic-bomb the owner gave you'}"))
        .await?;
    server
        .until("the rest going back", 240.0, async || {
            let now = modj(server, &counts(names)).await?;
            Ok((now["firearm-magazine"]["chest"].as_i64().unwrap_or(0) >= 600).then_some(now))
        })
        .await?;
    let gift = modj(server, &counts("'atomic-bomb'")).await?;
    check!(
        "defense/c79-hoard",
        gift["atomic-bomb"]["pack"].as_i64().unwrap_or(0) == 40,
        "gear a standing order names stays with it: {gift}"
    );
    Ok(())
}

/// Item 15: a hunt of loose enemy units (no nest, so no safe spot of a nest group's) in which the engineer gets badly hurt falls back to a
/// spot of its own and ends saying so, with no Lua error ("attempt to index local 'to'").
pub(super) async fn c79_hunt(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.teleport({{0,0}}) \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=40}} \
             for i=1,4 do local b=s.create_entity{{name='small-biter',position={{30+i,i}},force='enemy'}} b.disabled_by_script=true end rcon.print(1)"
        ))
        .await?;
    let before = feed.count("job_failed") + feed.count("job_done");
    let started = tool(feed, "clear", json!({"x": 30.0, "y": 0.0, "radius": 30})).await;
    println!("c79 hunt: {started:?}");
    server
        .mod_lua(&format!(
            "local e={E} e.health=e.max_health*0.2 rcon.print(1)"
        ))
        .await?;
    feed.until(server, "the hunt ending", 240.0, |f| {
        f.count("job_failed") + f.count("job_done") > before
    })
    .await?;
    let failed = feed.of("job_failed").last().map(|e| e["data"].to_string());
    let ended = failed
        .or_else(|| feed.of("job_done").last().map(|e| e["data"].to_string()))
        .unwrap_or_default();
    println!("c79 hunt, ended: {ended}");
    check!(
        "defense/c79-hunt",
        ended.contains("badly hurt") && !ended.contains("scripts/"),
        "a hunt that gets badly hurt falls back to a spot of its own and says so, with no Lua error: {ended}"
    );
    Ok(())
}

/// Item 16: gear the model took on purpose (a `take` with no tag of arm's or the kit's) isn't given back by an arm that follows; a launcher
/// whose bombs are too big to fire here stays in the pack, and the result says when it would be used.
pub(super) async fn c79_taken(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='pistol'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=2}} \
             local c=s.create_entity{{name='steel-chest',position={{14.5,0.5}},force='player'}} c.insert{{name='atomic-bomb',count=80}} c.insert{{name='rocket-launcher',count=2}} \
             mod('memory').designate(r, c, 'kit') storage.c79_chest=c rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let _ = tool(
        feed,
        "steps",
        json!({"steps": [
            {"action": "take", "item": "atomic-bomb", "count": 40, "x": 14.5, "y": 0.5},
            {"action": "take", "item": "rocket-launcher", "count": 1, "x": 14.5, "y": 0.5}
        ]}),
    )
    .await?;
    feed.until(server, "the takes", 120.0, |f| f.count("job_done") > done)
        .await?;
    let done = feed.count("job_done");
    let started = tool(feed, "defense", json!({"action": "arm"})).await?;
    if started["started"].is_string() {
        feed.until(server, "the arm", 240.0, |f| f.count("job_done") > done)
            .await?;
    }
    let after = modj(
        server,
        &format!("local e={E} local c=storage.c79_chest rcon.print(helpers.table_to_json({{pack_bombs=e.get_item_count('atomic-bomb'),pack_launcher=e.get_item_count('rocket-launcher'),chest_bombs=c.get_item_count('atomic-bomb'),chest_launcher=c.get_item_count('rocket-launcher')}}))"),
    )
    .await?;
    println!("c79 taken: {after}");
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].to_string())
        .unwrap_or_default();
    check!(
        "defense/c79-taken",
        after["pack_bombs"].as_i64() == Some(40)
            && after["pack_launcher"].as_i64().unwrap_or(0) >= 1,
        "what was taken on purpose stays with the engineer after an arm: {after}"
    );
    check!(
        "defense/c79-taken",
        result.contains("long_shot") || started.to_string().contains("long_shot"),
        "the arm says the launcher with the big bombs is kept for a long shot: {result}"
    );
    Ok(())
}

/// The pre-release audit's cases: arm with `held_only` (a clear that starts its own job) fetches nothing and puts the better armor in the
/// pack on; enemies on the engineer stop a fetch and are said; a tolerant steps job skips a step stuck over three minutes instead of failing.
pub(super) async fn c79_audit(server: &Server, _feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil \
             e.get_inventory(defines.inventory.character_armor).insert{{name='light-armor'}} e.insert{{name='heavy-armor'}} \
             local c=s.create_entity{{name='steel-chest',position={{14.5,0.5}},force='player'}} c.insert{{name='submachine-gun',count=1}} c.insert{{name='firearm-magazine',count=100}} c.insert{{name='gun-turret',count=3}} \
             mod('memory').designate(r, c, 'kit') rcon.print(1)"
        ))
        .await?;
    // 1. held_only: nothing fetched, no job, the heavier armor from the pack worn.
    let held = modj(
        server,
        &format!("local r=storage.engineers[0] local e={E} local res=mod('defense').arm_up(r,{{held_only=true}}) rcon.print(helpers.table_to_json({{job=r.job and r.job.kind or false, armor=e.get_inventory(defines.inventory.character_armor)[1].name, equipped=res.equipped~=nil, fetching=res.fetching~=nil}}))"),
    )
    .await?;
    println!("c79 audit, held_only: {held}");
    check!(
        "defense/c79-audit",
        held["job"] == false
            && held["armor"] == "heavy-armor"
            && held["equipped"] == true
            && held["fetching"] == false,
        "held_only equips what is in the pack (the better armor) and starts no fetch job: {held}"
    );
    // 2. Enemies within 40 tiles: no trip to the chests, said, and no job.
    server
        .mod_lua(&format!(
            "local s=game.surfaces[1] local e={E} local b=s.create_entity{{name='medium-biter',position={{20,0}},force='enemy'}} b.disabled_by_script=true rcon.print(1)"
        ))
        .await?;
    let chased = modj(
        server,
        "local r=storage.engineers[0] local res=mod('defense').arm_up(r,{}) rcon.print(helpers.table_to_json({job=r.job and r.job.kind or false, why=res.not_fetched or false}))",
    )
    .await?;
    println!("c79 audit, chased: {chased}");
    check!(
        "defense/c79-audit",
        chased["job"] == false
            && chased["why"]
                .as_str()
                .is_some_and(|w| w.contains("enemies within 40")),
        "with enemies on it arm fetches nothing and says why: {chased}"
    );
    // 3. A tolerant steps job skips a step stuck for over three minutes (a long ride to far chests) and goes on; a plain one fails.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local r=storage.engineers[0] e.teleport({{0,0}}) mod('jobs').start(r,'steps',{{steps={{{{action='walk_to',x=60,y=0}},{{action='walk_to',x=61,y=0}}}},tolerant=true,describe='a slow ride'}}) rcon.print(1)"
        ))
        .await?;
    // (The watch is aged only once the first walk is the step under way: with none under way the whole job fails instead.)
    // (And its walk is marked as having come no nearer: it does come nearer, and when the next tick was one of the watch's looks, every
    // thirtieth, the watch began anew and nothing was skipped.)
    wait_ticks(server, 30).await?;
    let aged = modl(
        server,
        "local j=storage.engineers[0].job if j and j.current and j.index==1 then j.watched_since=game.tick-20000 if j.mark then j.mark.far=-1 end rcon.print('aged') else rcon.print(serpent.line(j)) end",
    )
    .await?;
    check_eq!(
        "defense/c79-audit",
        aged.trim(),
        "aged",
        "the first walk is under way"
    );
    wait_ticks(server, 30).await?;
    let skipped = modj(
        server,
        "local j=storage.engineers[0].job rcon.print(helpers.table_to_json({alive=j~=nil, at=j and j.index, skipped=j and j.skipped}))",
    )
    .await?;
    println!("c79 audit, stuck step: {skipped}");
    check!(
        "defense/c79-audit",
        skipped["alive"] == true
            && skipped["at"] == 2
            && skipped["skipped"][0]["step"] == 1
            && skipped["skipped"][0]["why"]
                .as_str()
                .is_some_and(|w| w.contains("took over 3 minutes")),
        "a tolerant job skips the step that took over three minutes and goes on with the next: {skipped}"
    );
    Ok(())
}
