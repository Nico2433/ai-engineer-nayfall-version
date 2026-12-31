use super::*;

mod read;
mod stand;

/// Every chest and enemy gone, the engineer at the middle with nothing, no job, no memory, the kit off.
async fn reset(server: &Server, feed: &mut Feed) -> R<()> {
    feed.game.tool("stop", json!({})).await?;
    modl(server, "local r=storage.engineers[0] r.job=nil r.crafts=nil r.memory=nil r.pack_left=nil r.defense={kit_on=false} storage.pings={} \
         local e=r.entity while e.crafting_queue_size>0 do e.cancel_crafting{index=1,count=1000} end rcon.print(1)")
        .await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] for _,c in ipairs(s.find_entities_filtered{{type={{'container','unit','unit-spawner','turret','item-entity','corpse','character-corpse'}}}}) do c.destroy() end \
             local e={E} e.clear_items_inside() e.teleport({{0,0}}) game.speed=1 rcon.print(1)"
        ))
        .await?;
    feed.poll().await?;
    feed.events.clear();
    Ok(())
}

/// A steel chest the engineer built at `x`,`y` holding `items` (a Lua list of {name, count}), as `storage[key]`.
async fn chest(server: &Server, key: &str, x: f64, y: f64, items: &str) -> R<()> {
    server
        .lua(&format!(
            "local c=game.surfaces[1].create_entity{{name='steel-chest',position={{{x},{y}}},force='player'}} \
             for _,i in ipairs({items}) do c.insert{{name=i[1],count=i[2]}} end storage.{key}=c rcon.print(1)"
        ))
        .await?;
    modl(server, &format!(
        "local c=game.surfaces[1].find_entities_filtered{{name='steel-chest',position={{{x},{y}}}}}[1] local r=storage.engineers[0] r.built=r.built or {{}} r.built[c.unit_number]=c rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// The chest at `x`,`y` is the engineer's `role` chest.
async fn role(server: &Server, x: f64, y: f64, role: &str) -> R<()> {
    modl(server, &format!(
        "mod('memory').designate(storage.engineers[0], game.surfaces[1].find_entities_filtered{{name='steel-chest',position={{{x},{y}}}}}[1], '{role}') rcon.print(1)"
    ))
    .await?;
    Ok(())
}

async fn give(server: &Server, items: &str) -> R<()> {
    server
        .lua(&format!(
            "local e={E} for _,i in ipairs({items}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)"
        ))
        .await?;
    Ok(())
}

/// Until the engineer has no job left (one that waited behind it included), its events read.
async fn idle(server: &Server, feed: &mut Feed, what: &str) -> R<()> {
    server.lua("game.speed=5 rcon.print(1)").await?;
    let _ = server
        .until(what, 90.0, async || {
            let busy = modl(
                server,
                "rcon.print(tostring(storage.engineers[0].job~=nil))",
            )
            .await?;
            Ok((busy.trim() == "false").then_some(()))
        })
        .await;
    server.lua("game.speed=1 rcon.print(1)").await?;
    feed.poll().await?;
    Ok(())
}

fn ends(feed: &Feed) -> String {
    feed.events
        .iter()
        .filter(|e| e["kind"] == "job_done" || e["kind"] == "job_failed")
        .map(|e| format!("{} {}", e["kind"], e["data"]))
        .collect::<Vec<_>>()
        .join(" | ")
}

async fn held(server: &Server, item: &str) -> R<f64> {
    num(server, &format!("rcon.print({E}.get_item_count('{item}'))")).await
}

/// The chest `supply` planned is emptied, or left with less, while it walks there.
async fn short(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    for (left, clear) in [(0, false), (50, false), (0, true), (50, true)] {
        let case = format!("armshort left={left} clear={clear}");
        reset(server, feed).await?;
        give(server, "{{'submachine-gun',1},{'heavy-armor',1}}").await?;
        chest(server, "lv", 40.5, 0.5, "{{'firearm-magazine',200}}").await?;
        let started = if clear {
            server
                .lua("assert(game.surfaces[1].create_entity{name='biter-spawner',position={0,90},force='enemy'}) rcon.print(1)")
                .await?;
            tool(feed, "clear", json!({"x": 0, "y": 90})).await?
        } else {
            tool(feed, "defense", json!({"action": "arm"})).await?
        };
        println!("{case}: {started}");
        let walking = server
            .until("half-way to the chest", 30.0, async || {
                let x = num(server, &format!("rcon.print({E}.position.x)")).await?;
                Ok((x > 15.0).then_some(()))
            })
            .await;
        if walking.is_err() {
            bad.push(format!("{case}: never walked to the chest: {started}"));
            continue;
        }
        server
            .lua(&format!(
                "local i=storage.lv.get_inventory(defines.inventory.chest) i.clear() if {left}>0 then i.insert{{name='firearm-magazine',count={left}}} end rcon.print(1)"
            ))
            .await?;
        idle(server, feed, &case).await?;
        let said = ends(feed);
        let worn = modl(server, "local a=storage.engineers[0].entity.get_inventory(defines.inventory.character_armor)[1] rcon.print(a.valid_for_read and a.name or 'none')").await?;
        println!("{case}: worn {} / {said}", worn.trim());
        if worn.trim() != "heavy-armor" {
            bad.push(format!("{case}: no armor on ({})", worn.trim()));
        }
        if said.contains("arming failed") || said.contains("Step ") {
            bad.push(format!("{case}: the arming failed"));
        }
        // (With nothing to shoot with, the clear says so itself, of the fight. A clear plans by its own sizing: any count.)
        let lack = if clear {
            " firearm-magazine short".to_string()
        } else {
            format!("{} firearm-magazine short", 200 - left)
        };
        if !(clear && left == 0) && !said.contains(&lack) {
            bad.push(format!("{case}: doesn't say what it lacks ({lack})"));
        }
    }
    Ok(())
}

/// Four guns wanted and three slots: with them in a kit chest, a second arming finds no gun to fetch.
async fn slots(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    // (The bulk gun up close, a launcher for groups, a heavy long one, and one that reaches farther than the first.)
    chest(server, "lv", 6.5, 0.5, "{{'submachine-gun',1},{'rocket-launcher',1},{'railgun',1},{'combat-shotgun',1},\
        {'uranium-rounds-magazine',200},{'explosive-rocket',200},{'railgun-ammo',60},{'piercing-shotgun-shell',200}}").await?;
    role(server, 6.5, 0.5, "kit").await?;
    let first = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("armslots first: {first}");
    idle(server, feed, "armslots first").await?;
    let again = tool(feed, "defense", json!({"action": "arm"})).await?;
    println!("armslots again: {again}");
    idle(server, feed, "armslots again").await?;
    let fetching = again["fetching"].to_string();
    for gun in [
        "submachine-gun x",
        "railgun x",
        "rocket-launcher x",
        "combat-shotgun x",
    ] {
        if fetching.contains(gun) {
            bad.push(format!("armslots: fetches a gun again: {fetching}"));
        }
    }
    Ok(())
}

/// After a fight the building items come back: what it was told to take and its standing stock stay with it.
async fn keep(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    chest(server, "lv", 6.5, 0.5, "{}").await?;
    chest(server, "lvb", -6.5, 0.5, "{{'transport-belt',20}}").await?;
    chest(server, "lvt", 0.5, 6.5, "{{'gun-turret',30}}").await?;
    role(server, 6.5, 0.5, "kit").await?;
    role(server, -6.5, 0.5, "build").await?;
    give(server, "{{'repair-pack',5}}").await?;
    feed.game
        .tool(
            "take",
            json!({"item": "gun-turret", "count": 30, "x": 0.5, "y": 6.5}),
        )
        .await?;
    idle(server, feed, "armkeep take").await?;
    modl(server, "local r=storage.engineers[0] r.defense.swapped={items={['transport-belt']=20},from={{item='transport-belt',count=20,x=-6.5,y=0.5}},tick=game.tick-4000} \
         r.defense.kit_on=true r.defense.kit_next=0 rcon.print(1)")
    .await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    let back = server
        .until("armkeep: the belts back", 60.0, async || {
            Ok((held(server, "transport-belt").await? == 20.0).then_some(()))
        })
        .await;
    set_kit(server, false).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let state = modj(server, &format!(
        "local e={E} local k=game.surfaces[1].find_entities_filtered{{name='steel-chest',position={{6.5,0.5}}}}[1] \
         rcon.print(helpers.table_to_json({{turrets=e.get_item_count('gun-turret'),packs=e.get_item_count('repair-pack'),chest_turrets=k.get_item_count('gun-turret'),chest_packs=k.get_item_count('repair-pack')}}))"
    ))
    .await?;
    println!("armkeep: {state} / belts back: {}", back.is_ok());
    if back.is_err() || state["chest_turrets"] != json!(0) || state["chest_packs"] != json!(0) {
        bad.push(format!("armkeep: put away what it keeps: {state}"));
    }
    Ok(())
}

/// Stopped before it put anything in the build chest: nothing is owed, nothing taken out of that chest later.
async fn cut(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    chest(
        server,
        "lv",
        40.5,
        0.5,
        "{{'submachine-gun',1},{'firearm-magazine',200}}",
    )
    .await?;
    chest(server, "lvb", -40.5, 0.5, "{{'transport-belt',50}}").await?;
    role(server, 40.5, 0.5, "kit").await?;
    role(server, -40.5, 0.5, "build").await?;
    give(server, "{{'transport-belt',20}}").await?;
    let started = tool(feed, "defense", json!({"action": "arm"})).await?;
    feed.game.tool("stop", json!({})).await?;
    println!("armcut: {started}");
    modl(server, "local d=storage.engineers[0].defense if d.swapped then d.swapped.tick=game.tick-4000 end d.kit_on=true d.kit_next=0 rcon.print(1)").await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    wait_ticks(server, 600).await?;
    set_kit(server, false).await?;
    idle(server, feed, "armcut").await?;
    let chest = num(server, "rcon.print(game.surfaces[1].find_entities_filtered{name='steel-chest',position={-40.5,0.5}}[1].get_item_count('transport-belt'))").await?;
    let belts = held(server, "transport-belt").await?;
    println!("armcut: held {belts}, chest {chest}");
    if chest != 50.0 || belts != 20.0 {
        bad.push(format!(
            "armcut: took belts it never put in (held {belts}, chest {chest})"
        ));
    }
    Ok(())
}

/// A nearly full pack and a better armor held: with one stack free the three shields fit it (one kind, one stack), so the armor is changed
/// and they move over (with panels held: the grid's plan fits no shield without a generator); three kinds don't, so what is worn stays on and that is said. No piece is ever left inside an armor in the pack.
async fn off(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    let shields = "'energy-shield-equipment','energy-shield-equipment','energy-shield-equipment'";
    let kinds = "'energy-shield-equipment','battery-equipment','solar-panel-equipment'";
    for (row, pieces, worn, changes) in [
        ("shields", shields, "power-armor", true),
        ("kinds", kinds, "modular-armor", false),
    ] {
        reset(server, feed).await?;
        server
            .lua(&format!(
                "local e={E} e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
                 local g=e.get_inventory(defines.inventory.character_armor)[1].grid for _,p in ipairs({{{pieces}}}) do assert(g.put{{name=p}}) end \
                 local main=e.get_main_inventory() main.insert{{name='power-armor'}} main.insert{{name='solar-panel-equipment',count=10}} \
                 while main.count_empty_stacks()>1 do main.insert{{name='stone',count=50}} end rcon.print(1)"
            ))
            .await?;
        // (The idle put-on asks the same of the pack as `arm`.)
        if !changes {
            let put_on = modl(
                server,
                "rcon.print(tostring(mod('defense').wear_best(storage.engineers[0])))",
            )
            .await?;
            if put_on.trim() != "nil" {
                bad.push(format!("armoff {row}: put on by itself: {put_on}"));
            }
        }
        let done = tool(feed, "defense", json!({"action": "arm"})).await?;
        idle(server, feed, "armoff").await?;
        let state = modj(server, &format!(
            "local e={E} local worn=e.get_inventory(defines.inventory.character_armor)[1] local packed=0 local main=e.get_main_inventory() \
             for i=1,#main do local st=main[i] if st.valid_for_read and st.is_armor and st.grid then packed=packed+#st.grid.equipment end end \
             local shields=0 for _,q in ipairs(worn.grid.equipment) do if q.name=='energy-shield-equipment' then shields=shields+1 end end rcon.print(helpers.table_to_json({{worn=worn.name,shields=shields,in_worn=#worn.grid.equipment,packed=packed}}))"
        ))
        .await?;
        println!("armoff {row}: {state} / {done}");
        let key = if changes { "shields" } else { "in_worn" };
        if state["worn"] != json!(worn) || state[key] != json!(3) || state["packed"] != json!(0) {
            bad.push(format!("armoff {row}: wanted {worn} with 3 {key}: {state}"));
        }
        if !changes && !done["missing"].to_string().contains("stays in my pack") {
            bad.push(format!("armoff {row}: doesn't say why: {done}"));
        }
    }
    Ok(())
}

/// What it holds and what the chest `storage.lv` holds, by item.
async fn stock(server: &Server) -> R<Value> {
    let out = server
        .lua(&format!(
        "local out={{mine={{}},chest={{}}}} for _,s in ipairs(storage.lv.get_inventory(defines.inventory.chest).get_contents()) do out.chest[s.name]=(out.chest[s.name] or 0)+s.count end \
         local e={E} for _,i in ipairs({{defines.inventory.character_main,defines.inventory.character_guns,defines.inventory.character_ammo}}) do \
         for _,s in ipairs(e.get_inventory(i).get_contents()) do out.mine[s.name]=(out.mine[s.name] or 0)+s.count end end rcon.print(helpers.table_to_json(out))"
        ))
        .await?;
    serde_json::from_str(out.trim()).map_err(|e| format!("stock: {e}: {out}"))
}

fn n(state: &Value, of: &str, item: &str) -> f64 {
    state[of][item].as_f64().unwrap_or(0.0)
}

/// Arms (with `args`), waits, and says what was answered, what the job said and what is held after.
async fn arm(
    server: &Server,
    feed: &mut Feed,
    args: Value,
    case: &str,
) -> R<(Value, String, Value)> {
    feed.events.clear();
    let started = tool(feed, "defense", args).await?;
    idle(server, feed, case).await?;
    let (said, after) = (ends(feed), stock(server).await?);
    println!("{case}: {started} / {said} / {after}");
    Ok((started, said, after))
}

/// A second arming right after fetches nothing and gives nothing back.
async fn again(
    server: &Server,
    feed: &mut Feed,
    bad: &mut Vec<String>,
    args: Value,
    first: &Value,
    case: &str,
) -> R<()> {
    let (started, said, after) = arm(server, feed, args, &format!("{case} again")).await?;
    if !started["fetching"].is_null() || said.contains("to_put_back") || after != *first {
        bad.push(format!(
            "{case}: a second arming moved things: {first} then {after} ({started} / {said})"
        ));
    }
    Ok(())
}

/// A few of the best rounds don't stand in for plenty of good ones: the best as far as they go, then the good, and what it held stays.
async fn rounds(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    give(
        server,
        "{{'submachine-gun',1},{'piercing-rounds-magazine',10}}",
    )
    .await?;
    chest(
        server,
        "lv",
        10.5,
        0.5,
        "{{'uranium-rounds-magazine',3},{'piercing-rounds-magazine',400}}",
    )
    .await?;
    role(server, 10.5, 0.5, "kit").await?;
    let args = json!({"action": "arm"});
    let (_, _, after) = arm(server, feed, args.clone(), "armrounds").await?;
    if n(&after, "mine", "uranium-rounds-magazine") != 3.0
        || n(&after, "mine", "piercing-rounds-magazine") != 197.0
    {
        bad.push(format!(
            "armrounds: wanted 3 uranium and 197 piercing held: {after}"
        ));
    }
    again(server, feed, bad, args.clone(), &after, "armrounds").await?;

    // (Fifty short of two stacks of the good: the next best makes them up, once; with the fifty come by, they go back, once.)
    reset(server, feed).await?;
    give(
        server,
        "{{'submachine-gun',1},{'piercing-rounds-magazine',150}}",
    )
    .await?;
    chest(server, "lv", 10.5, 0.5, "{{'firearm-magazine',200}}").await?;
    role(server, 10.5, 0.5, "kit").await?;
    for (case, more, yellow) in [("armrounds short", 0, 50.0), ("armrounds come by", 50, 0.0)] {
        if more > 0 {
            give(
                server,
                &format!("{{{{'piercing-rounds-magazine',{more}}}}}"),
            )
            .await?;
        }
        let (_, _, after) = arm(server, feed, args.clone(), case).await?;
        if n(&after, "mine", "firearm-magazine") != yellow
            || n(&after, "chest", "firearm-magazine") != 200.0 - yellow
            || n(&after, "mine", "piercing-rounds-magazine") != 150.0 + f64::from(more)
        {
            bad.push(format!(
                "{case}: wanted {yellow} yellow held, the rest in the chest: {after}"
            ));
        }
        again(server, feed, bad, args.clone(), &after, case).await?;
    }
    Ok(())
}

/// Sent to a nest, the turrets' share is not what the guns take: with one uranium magazine for them, with the best only enough for the
/// gun, and with the chest emptied by it. Each gets its rounds of the next best, and none of it goes back in this arming.
async fn turrets(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    for (row, items) in [
        (
            "uranium",
            "{'gun-turret',12},{'uranium-rounds-magazine',1},{'piercing-rounds-magazine',600}",
        ),
        (
            "shared",
            "{'gun-turret',12},{'piercing-rounds-magazine',210},{'firearm-magazine',600}",
        ),
        (
            "emptied",
            "{'gun-turret',5},{'piercing-rounds-magazine',210},{'firearm-magazine',100}",
        ),
    ] {
        let case = format!("armturrets {row}");
        reset(server, feed).await?;
        give(
            server,
            "{{'submachine-gun',1},{'piercing-rounds-magazine',10}}",
        )
        .await?;
        chest(server, "lv", 10.5, 0.5, &format!("{{{items}}}")).await?;
        role(server, 10.5, 0.5, "kit").await?;
        server
            .lua("local s=game.surfaces[1] for i=-3,3 do for j=0,1 do assert(s.create_entity{name='biter-spawner',position={i*8,90+j*8},force='enemy'}) end end \
                  for i=-3,3,2 do assert(s.create_entity{name='behemoth-worm-turret',position={i*8,106},force='enemy'}) end rcon.print(1)")
            .await?;
        // (Armed for that nest, as after a `clear` at it.)
        modl(
            server,
            "storage.engineers[0].defense.clear_target={x=0,y=90,tick=game.tick} rcon.print(1)",
        )
        .await?;
        let args = json!({"action": "arm"});
        let (started, said, after) = arm(server, feed, args.clone(), &case).await?;
        // (How many and how much each, as the job sized them.)
        let sized = started["fetched_for_the_job"].to_string();
        let number =
            |s: Option<&str>| s.and_then(|s| s.trim_start_matches('x').parse::<f64>().ok());
        let turrets = number(
            sized
                .split("gun-turret ")
                .nth(1)
                .and_then(|s| s.split(' ').next()),
        );
        let each = number(
            sized
                .split(" each:")
                .next()
                .and_then(|s| s.rsplit(' ').next()),
        );
        // (The gun's own, two stacks or what the job sized, and the turrets' on top.)
        let gun = number(
            sized
                .split(" magazines with margin")
                .next()
                .and_then(|s| s.rsplit(' ').next()),
        );
        let magazines: f64 = [
            "uranium-rounds-magazine",
            "piercing-rounds-magazine",
            "firearm-magazine",
        ]
        .iter()
        .map(|m| n(&after, "mine", m))
        .sum();
        // (Emptied, what there is: all of it.)
        let wanted = match (turrets, each) {
            _ if row == "emptied" => 320.0,
            (Some(t), Some(e)) => gun.unwrap_or(0.0).max(200.0) + t * e,
            _ => f64::INFINITY,
        };
        if magazines < wanted || said.contains("to_put_back") {
            bad.push(format!("{case}: wanted {wanted} magazines kept, none given back: {magazines} held, {after}; {sized} / {said}"));
        }
        again(server, feed, bad, args, &after, &case).await?;
    }
    Ok(())
}

/// A full pack: the building items' chest makes room for the gun; with no such chest, or a slot short, what stayed for want of room is said.
async fn room(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    for (row, build, free) in [("chest", true, 0), ("none", false, 0), ("one", false, 5)] {
        let case = format!("armroom {row}");
        reset(server, feed).await?;
        chest(
            server,
            "lv",
            10.5,
            0.5,
            "{{'submachine-gun',1},{'piercing-rounds-magazine',400}}",
        )
        .await?;
        role(server, 10.5, 0.5, "kit").await?;
        if build {
            chest(server, "lv_build", -10.5, 0.5, "{}").await?;
            role(server, -10.5, 0.5, "build").await?;
            give(server, "{{'transport-belt',1000}}").await?;
        }
        server
            .lua(&format!(
                "local m={E}.get_main_inventory() while m.count_empty_stacks()>{free} do m.insert{{name='stone',count=50}} end rcon.print(1)"
            ))
            .await?;
        let args = json!({"action": "arm"});
        let (started, said, after) = arm(server, feed, args.clone(), &case).await?;
        let gun = n(&after, "mine", "submachine-gun");
        let all = format!("{started} {said}");
        if build {
            if gun != 1.0 || n(&after, "mine", "piercing-rounds-magazine") != 200.0 {
                bad.push(format!("{case}: wanted the gun and 200 magazines: {after}"));
            }
        } else {
            // (What doesn't fit is named: with no free slot the gun too, with one the magazines.)
            let left = if free == 0 {
                "submachine-gun"
            } else {
                "piercing-rounds-magazine"
            };
            let room = all
                .split("no room in my pack for ")
                .nth(1)
                .map(|s| s.split('"').next().unwrap_or(""));
            if !room.is_some_and(|r| r.contains(left)) || all.contains("nothing the loadout needs")
            {
                bad.push(format!(
                    "{case}: doesn't say {left} stayed for want of room: {all}"
                ));
            }
        }
        if free == 0 {
            again(server, feed, bad, args, &after, &case).await?;
        }
    }
    Ok(())
}

/// The server of arming's cases, when the run asks for one of them (Space Age for the railgun).
pub(super) async fn cases(session: &Session) -> R<()> {
    if [
        "armshort",
        "armslots",
        "armkeep",
        "armcut",
        "armoff",
        "armrounds",
        "armturrets",
        "armroom",
        "armwaits",
        "armurgent",
        "armheld",
        "armfull",
        "armrole",
        "armpays",
        "armparts",
        "armstray",
        "armorder",
        "armsecond",
        "armfluid",
        "armstand",
        "armbrings",
        "armtwice",
        "armagain",
        "armclaimed",
        "armworn",
        "armbetter",
        "armwithout",
        "withoutfight",
        "armsome",
        "armslow",
        "armready",
        "kitmade",
        "armmade",
        "armtwo",
        "armalone",
        "armholds",
        "armbomb",
    ]
    .iter()
    .any(|c| wanted(c))
    {
        let mut o = StartOptions::port(ports::DEFENSE_ARMCHESTS);
        o.space_age = true;
        session.server(o, levels).await?;
    }
    // (Its own world: it is saved in the middle of the wait and loaded again.)
    if wanted("armwaiting") {
        let mut o = StartOptions::port(ports::DEFENSE_ARMCHESTS);
        o.space_age = true;
        let save = crate::suites::util::OwnSave::new("armwaiting-save")?;
        session
            .server(o.clone(), async |server: &Server| {
                let mut feed = Feed::new(server.game("defense-levels"));
                start(server, &mut feed).await?;
                reset(server, &mut feed).await?;
                read::hand::waits(server).await?;
                server.keep_save(&save).await
            })
            .await?;
        o.save = Some(save.to_path_buf());
        session.server(o, read::hand::loaded).await?;
    }
    // (A mod's rifle that can't hit what is next to it: its own world.)
    if wanted("armfed") {
        let mut o = StartOptions::port(ports::DEFENSE_ARMCHESTS);
        o.space_age = true;
        o.fixture_mods = vec![read::hand::long_rifle()];
        session
            .server(o, async |server: &Server| {
                let mut feed = Feed::new(server.game("defense-levels"));
                start(server, &mut feed).await?;
                read::hand::fed(server, &mut feed).await
            })
            .await?;
    }
    read::tables(session).await
}

/// An atomic bomb left in the launcher's slot and three biters in a clump past its blast: the trigger holds, and the bomb goes back to
/// the pack.
async fn bomb(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    give(server, "{{'rocket-launcher',1},{'atomic-bomb',5}}").await?;
    server
        .lua("for _,p in ipairs{{45,0},{45,1.5},{46.5,0}} do local u=assert(game.surfaces[1].create_entity{name='small-biter',position=p,force='enemy'}) \
              u.commandable.set_command{type=defines.command.stop,distraction=defines.distraction.none} end rcon.print(1)")
        .await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    wait_ticks(server, 600).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let got = server
        .lua(&format!(
            "local e={E} local a=e.get_inventory(defines.inventory.character_ammo)[1] \
             rcon.print((a.valid_for_read and a.name or 'empty')..' '..e.get_main_inventory().get_item_count('atomic-bomb')..' '.. \
             game.surfaces[1].count_entities_filtered{{force='enemy',type='unit'}})"
        ))
        .await?;
    if got.trim() != "empty 5 3" {
        bad.push(format!(
            "armbomb: slot 1, bombs in the pack and biters alive are '{}', not 'empty 5 3'",
            got.trim()
        ));
    }
    Ok(())
}

/// The world of arming's cases: flat, all researched, peaceful, one engineer at the middle.
async fn start(server: &Server, feed: &mut Feed) -> R<()> {
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.surfaces[1].peaceful_mode=true rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    Ok(())
}

/// Arming's faults (`.local/clean-030/arm-levels.md`, section 7), one small case each on one world.
async fn levels(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-levels"));
    server.lua("rcon.print(1)").await?;
    start(server, &mut feed).await?;
    let mut bad = Vec::new();
    if wanted("armshort") {
        short(server, &mut feed, &mut bad).await?;
    }
    if wanted("armslots") {
        slots(server, &mut feed, &mut bad).await?;
    }
    if wanted("armkeep") {
        keep(server, &mut feed, &mut bad).await?;
    }
    if wanted("armcut") {
        cut(server, &mut feed, &mut bad).await?;
    }
    if wanted("armoff") {
        off(server, &mut feed, &mut bad).await?;
    }
    if wanted("armrounds") {
        rounds(server, &mut feed, &mut bad).await?;
    }
    if wanted("armturrets") {
        turrets(server, &mut feed, &mut bad).await?;
    }
    if wanted("armstand") {
        stand::scenes(server, &mut feed, &mut bad).await?;
    }
    if wanted("armroom") {
        room(server, &mut feed, &mut bad).await?;
    }
    if wanted("armbomb") {
        bomb(server, &mut feed, &mut bad).await?;
    }
    read::scenes(server, &mut feed, &mut bad).await?;
    check!("defense/armlevels", bad.is_empty(), "{}", bad.join("\n"));
    Ok(())
}
