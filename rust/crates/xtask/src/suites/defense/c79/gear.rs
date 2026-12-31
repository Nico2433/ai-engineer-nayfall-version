//! Guns, pickups, tuning, trunks and refusals.
use super::*;

/// The owner's chest (0.2.80, messages 0-24 of the 6fe5ff4d conversation): submachine guns, shotguns, a rocket launcher with rockets, a spidertron
/// and a tank as items, and the engineer standing with two pistols and a tank's cannon in its slots. After an arm the submachine gun is the
/// general gun, the vehicle's hidden cannon is no gun of the character's, two pistols are not two roles, every gun weighed is said, and the
/// vehicles that are only items are named with how to use them.
pub(super) async fn c79_guns(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    // The better gun in slot 2 and the bullets on the pistol (or in the pack): it becomes the general gun, loaded; the launcher in
    // slot 3 stays. Twice by `arm`, once by the standing kit's own pass, it stays so.
    for (short, long, on_pistol, packed) in [
        ("pistol", "submachine-gun", 20, 0),
        ("pistol", "submachine-gun", 0, 20),
        ("c79-short-gun", "c79-long-gun", 20, 0),
    ] {
        let roles = "local R=mod('gear').roles(e) local t={} for _,k in ipairs({'general','area','priority','backup','spare'}) do t[#t+1]=k..'='..(R[k] and R[k].name or '-') end";
        let out = modl(
            server,
            &format!(
                "local e={E} local r=storage.engineers[0] local D=mod('defense') e.clear_items_inside() \
                 local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) \
                 g[1].set_stack{{name='{short}'}} g[2].set_stack{{name='{long}'}} g[3].set_stack{{name='rocket-launcher'}} a[3].set_stack{{name='rocket',count=10}} \
                 if {on_pistol}>0 then a[1].set_stack{{name='firearm-magazine',count={on_pistol}}} end if {packed}>0 then e.insert{{name='firearm-magazine',count={packed}}} end \
                 {roles} local o={{table.concat(t,' ')}} for i,args in ipairs{{{{}},{{}},{{surplus=true,quiet=true,unread=true}}}} do D.arm(r,args) \
                 o[i+1]=g[1].name..' '..(a[1].valid_for_read and a[1].name or 'empty')..' '..e.selected_gun_index..' '..(g[3].valid_for_read and g[3].name or 'none')..' '..(a[3].valid_for_read and a[3].count or 0) end \
                 rcon.print(table.concat(o,';'))"
            ),
        )
        .await?;
        println!("c79 guns, slot 2: {out}");
        let want = format!("{long} firearm-magazine 1 rocket-launcher 10");
        check_eq!(
            "defense/c79-guns",
            out.trim().split_once(';').map_or("", |(_, v)| v),
            [want.as_str(); 3].join(";"),
            "the better gun of another slot is the general one, loaded, and stays"
        );
    }
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil \
             e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             local g=e.get_inventory(defines.inventory.character_guns) g[1].set_stack{{name='pistol'}} g[2].set_stack{{name='pistol'}} g[3].set_stack{{name='tank-cannon'}} \
             local a=e.get_inventory(defines.inventory.character_ammo) a[1].set_stack{{name='uranium-rounds-magazine',count=100}} a[2].set_stack{{name='firearm-magazine',count=2}} \
             local c=s.create_entity{{name='steel-chest',position={{-4.5,4.5}},force='player'}} \
             for _,i in ipairs({{{{'submachine-gun',5}},{{'combat-shotgun',5}},{{'shotgun',5}},{{'flamethrower',5}},{{'rocket-launcher',5}},{{'rocket',100}},{{'piercing-shotgun-shell',100}},{{'spidertron',1}},{{'tank',1}},{{'cannon-shell',100}},{{'explosive-cannon-shell',100}},{{'uranium-cannon-shell',100}},{{'pistol',2}},{{'tank-cannon',1}},{{'piercing-rounds-magazine',100}}}}) do c.insert{{name=i[1],count=i[2]}} end \
             mod('memory').designate(r, c, 'kit') storage.c79_chest=c rcon.print(1)"
        ))
        .await?;
    let before = modj(
        server,
        "local A=mod('arms') local hidden=false for _,g in ipairs(A.hand_guns()) do if g=='tank-cannon' then hidden=true end end local v=mod('kit').vehicle_items_at_hand(storage.engineers[0]) rcon.print(helpers.table_to_json({tank_cannon_is_hand_gun=hidden,vehicles=v}))",
    )
    .await?;
    println!("c79 guns, before: {before}");
    check!(
        "defense/c79-guns",
        before["tank_cannon_is_hand_gun"] == false
            && before["vehicles"].to_string().contains("spidertron")
            && before["vehicles"].to_string().contains("tank")
            && before["vehicles"].to_string().contains("place"),
        "a vehicle's hidden gun is no hand gun, and the vehicles in the chest are named with how to use them: {before}"
    );
    // What beats what it wears and holds is told, hand-filled chests too, with the call; with nothing better, nothing.
    server
        .mod_lua("storage.c79_chest.destroy() rcon.print(1)")
        .await?;
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='light-armor'}} \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='pistol'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=40}} \
             local a=s.create_entity{{name='steel-chest',position={{20.5,0.5}},force='player'}} a.insert{{name='submachine-gun'}} \
             local b=s.create_entity{{name='steel-chest',position={{20.5,3.5}},force='player'}} b.insert{{name='copper-plate',count=200}} b.insert{{name='steel-plate',count=100}} rcon.print(1)"
        ))
        .await?;
    let report = tool(feed, "defense", json!({"action": "arm"})).await?;
    let better = report["better"].to_string();
    println!("c79 better: {better}");
    check!(
        "defense/c79-guns",
        better.contains("heavy-armor: it takes ")
            && better.contains("then craft recipe=heavy-armor")
            && better.contains(
                "submachine-gun x1 in the steel-chest at (20.5, 0.5): not mine to take: ping it, or turn on \\\"Take from the force's production\\\" in the map settings, then defense arm"
            ),
        "better armor from the chest's plates and the gun kept by hand are named: {report}"
    );
    server
        .mod_lua(&format!(
            "local e={E} for _,c in ipairs(game.surfaces[1].find_entities_filtered{{name='steel-chest'}}) do c.destroy() end e.clear_items_inside() \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=40}} rcon.print(1)"
        ))
        .await?;
    let report = tool(feed, "defense", json!({"action": "arm"})).await?;
    check!(
        "defense/c79-guns",
        report["better"].is_null(),
        "nothing better anywhere: no list: {report}"
    );
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] e.clear_items_inside() \
             e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             local g=e.get_inventory(defines.inventory.character_guns) g[1].set_stack{{name='pistol'}} g[2].set_stack{{name='pistol'}} g[3].set_stack{{name='tank-cannon'}} \
             local a=e.get_inventory(defines.inventory.character_ammo) a[1].set_stack{{name='uranium-rounds-magazine',count=100}} a[2].set_stack{{name='firearm-magazine',count=2}} \
             local c=s.create_entity{{name='steel-chest',position={{-4.5,4.5}},force='player'}} \
             for _,i in ipairs({{{{'submachine-gun',5}},{{'combat-shotgun',5}},{{'shotgun',5}},{{'flamethrower',5}},{{'rocket-launcher',5}},{{'rocket',100}},{{'piercing-shotgun-shell',100}},{{'spidertron',1}},{{'tank',1}}}}) do c.insert{{name=i[1],count=i[2]}} end \
             mod('memory').designate(storage.engineers[0], c, 'kit') storage.c79_chest=c rcon.print(1)"
        ))
        .await?;

    // (What ended before is read first: the job_done of the case before was taken for this arm's, and the slots read half-way through it.)
    feed.poll().await?;
    let done = feed.count("job_done");
    let started = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("c79 guns, arm: {}", started["guns_considered"]);
    if started["started"].is_string() {
        feed.until(server, "the arm", 240.0, |f| f.count("job_done") > done)
            .await?;
    }
    let after = modj(
        server,
        &format!("local e={E} local g=e.get_inventory(defines.inventory.character_guns) local o={{}} for i=1,#g do o[#o+1]=g[i].valid_for_read and g[i].name or '-' end rcon.print(helpers.table_to_json({{slots=o,launcher=e.get_item_count('rocket-launcher'),smg=e.get_item_count('submachine-gun')}}))"),
    )
    .await?;
    println!(
        "c79 guns, after: {after}, started {started}, ended {:?}",
        feed.of("job_done").last().map(|e| e.to_string())
    );
    let slots = after["slots"].to_string();
    check!(
        "defense/c79-guns",
        slots.contains("rocket-launcher")
            && slots.contains("combat-shotgun")
            && slots.contains("submachine-gun")
            && !slots.contains("tank-cannon")
            && !slots.contains("pistol"),
        "the launcher and the combat shotgun in their roles, the submachine gun in the slot left (the owner asked why it stayed in the chest), no cannon and no pistol: {after}"
    );
    let result = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].to_string())
        .unwrap_or_default();
    check!(
        "defense/c79-guns",
        started.to_string().contains("guns_considered") || result.contains("guns_considered"),
        "the arm says every gun it weighed: {result}"
    );
    Ok(())
}

/// 0.2.80: pick_up on the owner's chest (not placed by the engineer, or holding items) is refused with the way out (take, or force); a take of an
/// item the chest lacks names the other allowed chest that holds it.
pub(super) async fn c79_pickup(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.teleport({{0,0}}) \
             local a=s.create_entity{{name='steel-chest',position={{-4.5,4.5}},force='player'}} a.insert{{name='tank',count=1}} \
             local b=s.create_entity{{name='steel-chest',position={{-3.5,4.5}},force='player'}} b.insert{{name='spidertron',count=1}} \
             mod('memory').designate(r, a, 'kit') rcon.print(1)"
        ))
        .await?;
    let refused = tool(feed, "pick_up", json!({"x": -3.5, "y": 4.5})).await;
    let text = format!("{refused:?}");
    check!(
        "defense/c79-pickup",
        text.contains("use take") && text.contains("force true"),
        "pick_up on the owner's chest is refused with take and force as the way out: {text}"
    );
    let failed = feed.count("job_failed");
    tool(
        feed,
        "take",
        json!({"x": -4.5, "y": 4.5, "item": "spidertron", "count": 1}),
    )
    .await
    .ok();
    feed.until(server, "the take", 60.0, |f| f.count("job_failed") > failed)
        .await?;
    let text = feed
        .of("job_failed")
        .last()
        .map(|e| e["data"].to_string())
        .unwrap_or_default();
    check!(
        "defense/c79-pickup",
        text.contains("(-3.5,4.5)") && text.contains("holds 1"),
        "a take of what the chest lacks names the chest that holds it: {text}"
    );
    // The confirmation: force true mines the chest itself, and what it held comes along.
    let stood = format!(
        "rcon.print(game.surfaces[1].count_entities_filtered{{name='steel-chest',position={{-3.5,4.5}},radius=0.4}} .. ' ' .. {E}.get_item_count('spidertron'))"
    );
    check_eq!(
        "defense/c79-pickup",
        server.mod_lua(&stood).await?.trim(),
        "1 0",
        "neither the refusal nor the take touched it"
    );
    let done = feed.count("job_done");
    tool(feed, "pick_up", json!({"x": -3.5, "y": 4.5, "force": true})).await?;
    feed.until(server, "the forced pickup", 60.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    check_eq!(
        "defense/c79-pickup",
        server.mod_lua(&stood).await?.trim(),
        "0 1",
        "confirmed with force, the chest is mined"
    );
    Ok(())
}

/// 0.2.80, the spidertron's ammo by the situation (`defense.tune_vehicle_ammo`): the trunk holds both rockets that blast and plain ones. Far from
/// everything with a dense group in the blast: area ammo in all but the one launcher kept plain; enemies coming within the blast + margin of the
/// vehicle: all plain; a building of ours within it of the target: all plain (one beside the vehicle: only its own aim goes off); only plain rockets held: nothing swaps and the gap is said in one line.
pub(super) async fn c79_tune(server: &Server) -> R<()> {
    tidy(server).await?;
    let lua = format!(
        "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.teleport({{0,0}}) e.clear_items_inside() \
         local D=mod('defense') local out={{}} local made={{}} \
         local function kill() for _,x in ipairs(made) do if x.valid then x.destroy() end end made={{}} end \
         local function mk(n,p,f) local x=s.create_entity{{name=n,position=p,force=f or 'player'}} made[#made+1]=x return x end \
         local function slots(v) local inv=v.get_inventory(defines.inventory.spider_ammo) local t={{}} for i=1,#inv do t[i]=inv[i].valid_for_read and inv[i].name or '-' end return t end \
         local function fresh(area) kill() local v=mk('spidertron',{{60,60}}) local t=v.get_inventory(defines.inventory.spider_trunk) \
           t.insert{{name='rocket',count=200}} if area then t.insert{{name='explosive-rocket',count=200}} end \
           local inv=v.get_inventory(defines.inventory.spider_ammo) for i=1,#inv do inv[i].set_stack{{name='rocket',count=20}} end return v end \
         local function group(at) for i=1,6 do mk('small-biter',{{at[1]+(i%3)*0.6,at[2]+math.floor(i/3)*0.6}},'enemy') end end \
         local v=fresh(true) group({{60,90}}) D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.dense_far=slots(v) \
         v=fresh(true) group({{60,90}}) mk('small-biter',{{62,61}},'enemy') D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.enemy_close=slots(v) \
         v=fresh(true) group({{60,90}}) mk('wooden-chest',{{63,90}}) D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.own_in_blast=slots(v) \
         v=fresh(true) group({{60,90}}) mk('wooden-chest',{{63,60}}) D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.beside=slots(v) out.beside_aim=v.vehicle_automatic_targeting_parameters.auto_target_without_gunner \
         v=fresh(false) group({{60,90}}) local res=D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.plain_only=slots(v) out.swapped=res and res.swapped out.gap=D.area_gap(r,v,nil) \
         v=fresh(true) group({{60,90}}) local inv=v.get_inventory(defines.inventory.spider_ammo) for i=1,#inv do inv[i].set_stack{{name='explosive-rocket',count=20}} end \
         mk('wooden-chest',{{60+math.floor(mod('knowledge.threat').blast('explosive-rocket'))+7,60}}) D.tune_vehicle_ammo(r,v,{{x=60,y=90}}) out.aim_by_ours=v.vehicle_automatic_targeting_parameters.auto_target_without_gunner \
         kill() rcon.print(helpers.table_to_json(out))"
    );
    let out = modj(server, &lua).await?;
    println!("c79 tune: {out}");
    let plain = |v: &Value| {
        v.as_array()
            .map(|a| a.iter().filter(|x| *x == "rocket").count())
            .unwrap_or(0)
    };
    let area = |v: &Value| {
        v.as_array()
            .map(|a| a.iter().filter(|x| *x == "explosive-rocket").count())
            .unwrap_or(0)
    };
    check!(
        "defense/c79-tune",
        area(&out["dense_far"]) == 3 && plain(&out["dense_far"]) == 1,
        "far from everything, a dense group in the blast: area rockets in three of the four launchers, one kept plain: {out}"
    );
    check!(
        "defense/c79-tune",
        area(&out["enemy_close"]) == 0,
        "an enemy within the blast + margin of the vehicle: every launcher plain: {out}"
    );
    check!(
        "defense/c79-tune",
        area(&out["own_in_blast"]) == 0,
        "a building of ours within the blast + margin of the target: every launcher plain: {out}"
    );
    check!(
        "defense/c79-tune",
        area(&out["beside"]) == 3 && out["beside_aim"] == false,
        "a building of ours beside the vehicle, the target far: area rockets for the target, its own aim off: {out}"
    );
    check!(
        "defense/c79-tune",
        out["aim_by_ours"] == false,
        "a building of ours 7 tiles past the blast: the spidertron's own aim is off, as its weapons report has it: {out}"
    );
    check!(
        "defense/c79-tune",
        out["swapped"] == 0
            && area(&out["plain_only"]) == 0
            && out["gap"]
                .as_str()
                .is_some_and(|g| g.contains("in your chests") && g.contains("I use rocket")),
        "only plain rockets held: nothing swaps and the gap is said in one line: {out}"
    );
    Ok(())
}

/// What arm fetches for a spidertron stays in its trunk (its launchers are fed from there), nothing is carried back and forth, and with
/// only area rockets in the chest those are fetched. Its aim: what its owner had set is given back, whoever of two engineers switched it.
pub(super) async fn c79_trunk(server: &Server, feed: &mut Feed) -> R<()> {
    for area_only in [false, true] {
        tidy(server).await?;
        let plain = if area_only { "" } else { "{'rocket',1000}," };
        server
            .mod_lua(&format!(
                "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil r.memory=nil \
                 for _,o in ipairs(s.find_entities_filtered{{type={{'spider-vehicle','container'}},force='player'}}) do o.destroy() end \
                 local c=s.create_entity{{name='steel-chest',position={{-6.5,0.5}},force='player'}} \
                 for _,i in ipairs({{{plain}{{'explosive-rocket',1000}},{{'submachine-gun',1}},{{'piercing-rounds-magazine',200}}}}) do c.insert{{name=i[1],count=i[2]}} end \
                 storage.c79_chest=c storage.c79_spider=s.create_entity{{name='spidertron',position={{6,0}},force='player'}} mod('memory').designate(r, c, 'kit') rcon.print(1)"
            ))
            .await?;
        let count = "local c,v=storage.c79_chest,storage.c79_spider local e=storage.engineers[0].entity local t=v.get_inventory(defines.inventory.spider_trunk) local g=v.get_inventory(defines.inventory.spider_ammo) \
             local function of(n) return {chest=c.get_item_count(n),trunk=t.get_item_count(n),guns=g.get_item_count(n),pack=e.get_item_count(n)} end \
             rcon.print(helpers.table_to_json({plain=of('rocket'),area=of('explosive-rocket')}))";
        let mut seen = vec![];
        for _ in 0..2 {
            let done = feed.count("job_done");
            let started = tool(feed, "defense", json!({"action": "arm"})).await?;
            if started["started"].is_string() {
                feed.until(server, "the arm", 240.0, |f| f.count("job_done") > done)
                    .await?;
            }
            seen.push(modj(server, count).await?);
        }
        println!("c79 trunk, area only {area_only}: {seen:?}");
        let n = |i: usize, kind: &str, at: &str| seen[i][kind][at].as_i64().unwrap_or(-1);
        check!(
            "defense/c79-trunk",
            n(0, "area", "trunk") + n(0, "area", "guns") >= 160
                && n(0, "area", "pack") == 0
                && (area_only || n(0, "plain", "trunk") + n(0, "plain", "guns") >= 80),
            "what was fetched for the launchers is in them and in the trunk: {seen:?}"
        );
        check!(
            "defense/c79-trunk",
            n(0, "area", "chest") == n(1, "area", "chest")
                && n(0, "plain", "chest") == n(1, "plain", "chest"),
            "arming again takes nothing more and brings nothing back: {seen:?}"
        );
    }
    // Little plain ammo is shared between the launchers; and the aim.
    let out = modj(
        server,
        &format!(
            "local D=mod('defense') local r=storage.engineers[0] local e={E} local v=storage.c79_spider local s=v.surface local out={{}} \
             local g,t=v.get_inventory(defines.inventory.spider_ammo),v.get_inventory(defines.inventory.spider_trunk) g.clear() t.clear() e.clear_items_inside() \
             for i=1,#g do g[i].set_stack{{name='explosive-rocket',count=20}} end t.insert{{name='rocket',count=12}} \
             v.vehicle_automatic_targeting_parameters={{auto_target_with_gunner=false,auto_target_without_gunner=true}} \
             local b=s.create_entity{{name='small-biter',position={{v.position.x+2,v.position.y+1}},force='enemy'}} \
             D.tune_vehicle_ammo(r,v,nil) local n=0 for i=1,#g do if g[i].valid_for_read and g[i].name=='rocket' then n=n+1 end end out.plain=n b.destroy() \
             local function aim() local p=v.vehicle_automatic_targeting_parameters return tostring(p.auto_target_without_gunner)..' '..tostring(p.auto_target_with_gunner) end \
             out.used=aim() local other={{entity=e,defense={{}},id=99}} D.tune_vehicle_ammo(other,v,nil) out.other_was=other.defense.aim and (tostring(other.defense.aim.was.auto_target_without_gunner)..' '..tostring(other.defense.aim.was.auto_target_with_gunner)) \
             mod('core.spider_aim').restore(r) out.back=aim() rcon.print(helpers.table_to_json(out))"
        ),
    )
    .await?;
    println!("c79 trunk, shared: {out}");
    check!(
        "defense/c79-trunk",
        out["plain"] == 4,
        "twelve plain rockets are shared by the four launchers with an enemy close: {out}"
    );
    check!(
        "defense/c79-trunk",
        out["other_was"] == "true false" && out["back"] == "true false",
        "its owner's aim is what is remembered by both engineers and given back: {out}"
    );
    Ok(())
}

/// A clear refused and asked again with the same gear says so and makes no trip; once the chest holds something new it goes for it.
pub(super) async fn c79_refusal(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.teleport({{0,0}}) r.defense=r.defense or {{}} r.defense.taken=nil r.defense.clear_refused=nil r.memory=nil \
             for _,o in ipairs(s.find_entities_filtered{{type={{'spider-vehicle','container'}},force='player'}}) do o.destroy() end \
             s.request_to_generate_chunks({{90,0}},3) s.force_generate_chunk_requests() \
             for i=0,11 do local n=s.create_entity{{name=i%2==0 and 'biter-spawner' or 'behemoth-worm-turret',position={{90+(i%4)*7,-12+math.floor(i/4)*9}},force='enemy'}} if n then n.disabled_by_script=true end end \
             local c=s.create_entity{{name='steel-chest',position={{-4.5,0.5}},force='player'}} c.insert{{name='submachine-gun',count=1}} c.insert{{name='firearm-magazine',count=200}} \
             storage.c79_chest=c mod('memory').designate(r, c, 'kit') rcon.print(1)"
        ))
        .await?;
    let ask = json!({"x": 100, "y": 0, "radius": 40});
    let mut answers = vec![];
    for _ in 0..4 {
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let r = tool(feed, "clear", ask.clone()).await;
        let refused = r.is_err();
        answers.push(match r {
            Ok(v) => v.to_string(),
            Err(e) => e,
        });
        if answers.last().unwrap().contains("The same gear") {
            break;
        }
        if !refused {
            feed.until(server, "the arming and the judgement", 240.0, |f| {
                f.count("job_done") > done || f.count("job_failed") > failed
            })
            .await?;
        }
    }
    println!("c79 refusal: {answers:?}");
    check!(
        "defense/c79-refusal",
        answers.last().is_some_and(|a| a.contains("The same gear")),
        "asked again with nothing new, it says so: {answers:?}"
    );
    server
        .mod_lua("storage.c79_chest.insert{name='rocket-launcher',count=1} storage.c79_chest.insert{name='rocket',count=200} rcon.print(1)")
        .await?;
    let again = match tool(feed, "clear", ask).await {
        Ok(v) => v.to_string(),
        Err(e) => e,
    };
    println!("c79 refusal, restocked: {again}");
    check!(
        "defense/c79-refusal",
        !again.contains("The same gear") && again.contains("rocket-launcher"),
        "with a launcher put into the chest meanwhile it goes for it: {again}"
    );
    Ok(())
}
