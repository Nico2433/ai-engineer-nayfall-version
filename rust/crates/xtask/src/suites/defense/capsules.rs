use super::*;

/// `capprobe`: what `LuaItemStack.use_capsule(character, position)` does for a player-less character: a grenade thrown at a spot and a raw
/// fish used on itself. Prints whether each call worked, the item count and health before and after, and the cooldown on a second throw.
pub(super) async fn capsule_probe(server: &Server) -> R<()> {
    let out = server.lua(&format!(r#"
local e = {E} local inv = e.get_main_inventory()
e.teleport({{0, 0}}) inv.clear()
e.insert{{name = "grenade", count = 3}} e.insert{{name = "raw-fish", count = 3}}
local r = {{}}
local g = inv.find_item_stack("grenade")
local before = e.get_item_count("grenade")
local ok, res = pcall(function() return g.use_capsule(e, {{x = 8, y = 0}}) end)
local n_proj = #e.surface.find_entities_filtered{{type = "projectile", position = {{4, 0}}, radius = 8}}
r.grenade = {{ok = ok, res = serpent.line(res), proj = n_proj, before = before, after = e.get_item_count("grenade")}}
local ok2, res2 = pcall(function() local g2 = inv.find_item_stack("grenade") return g2 and g2.use_capsule(e, {{x = 8, y = 1}}) end)
r.grenade_again = {{ok = ok2, res = tostring(res2), after = e.get_item_count("grenade")}}
e.health = 50
local f = inv.find_item_stack("raw-fish")
local fb = e.get_item_count("raw-fish")
local ok3, res3 = pcall(function() return f.use_capsule(e, e.position) end)
r.fish = {{ok = ok3, res = tostring(res3), before = fb, after = e.get_item_count("raw-fish"), health = e.health}}
e.health = e.max_health
rcon.print(helpers.table_to_json(r))"#)).await?;
    println!("capprobe: {out}");
    let r: Value = serde_json::from_str(&out).map_err(|e| format!("not JSON: {out}: {e}"))?;
    check!(
        "defense/capsule-use",
        r["grenade"]["ok"] == true
            && r["grenade"]["proj"] == 1
            && r["grenade"]["after"] == 2
            && r["fish"]["ok"] == true
            && r["fish"]["after"] == 2
            && number(&r["fish"]["health"].to_string()) > 120.0,
        "use_capsule on a player-less character throws (one projectile, one item used) and heals: {r}"
    );
    Ok(())
}

/// One shotgun burst at a biter with own walls beside the line of fire and one on it: what the pellets hit.
pub(super) async fn shotgun(server: &Server) -> R<()> {
    let at = (-150.0, -150.0);
    stage(server, at, "{'shotgun',1},{'shotgun-shell',20}").await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} storage.walls={{}} for _,p in ipairs({{{{5,2.5}},{{5,-2.5}},{{6,0}}}}) do local w=s.create_entity{{name='stone-wall',position={{e.position.x+p[1],e.position.y+p[2]}},force='player'}} storage.walls[#storage.walls+1]=w end \
             local u=s.create_entity{{name='big-biter',position={{e.position.x+11,e.position.y}},force='enemy'}} u.disabled_by_script=true storage.target=u rcon.print(1)"
        ))
        .await?;
    // Ten bursts straight at the biter, fired by the character itself (no guard in the way).
    server
        .lua(&format!("local e={E} e.selected_gun_index=1 e.shooting_state={{state=defines.shooting.shooting_enemies,position=storage.target.position}} rcon.print(1)"))
        .await?;
    for _ in 0..20 {
        server
            .lua(&format!("local e={E} if storage.target.valid then e.shooting_state={{state=defines.shooting.shooting_selected,position=storage.target.position}} end rcon.print(1)"))
            .await?;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    let got = server
        .lua(&format!("local e={E} local o={{}} for i,w in ipairs(storage.walls) do o[i]=w.valid and (w.max_health-w.health) or -1 end rcon.print(o[1]..' '..o[2]..' '..o[3]..' shells '..e.get_item_count('shotgun-shell')..' biter '..(storage.target.valid and storage.target.health or 0))"))
        .await?;
    println!(
        "shotgun next to own walls (damage to the two beside the line, to the one on it): {}",
        got.trim()
    );
    // What the guard says: not with a wall in the line of fire, yes with walls only to the sides, and a plain bullet always.
    stage(server, at, "{'shotgun',1},{'shotgun-shell',20}").await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,p in ipairs({{{{5,3}},{{5,-3}}}}) do s.create_entity{{name='stone-wall',position={{e.position.x+p[1],e.position.y+p[2]}},force='player'}} end rcon.print(1)"
        ))
        .await?;
    let guard = "local E=mod('engineer') local r=storage.engineers[0] local p={x=r.entity.position.x+11,y=r.entity.position.y} rcon.print(tostring(E.shoot_guard(r,'shotgun-shell',p))..' '..tostring(E.shoot_guard(r,'firearm-magazine',p)))";
    let sides = modl(server, guard).await?;
    check_eq!(
        "defense/line-of-fire",
        sides.trim(),
        "true true",
        "walls to the sides don't stop it"
    );
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} s.create_entity{{name='stone-wall',position={{e.position.x+6,e.position.y}},force='player'}} rcon.print(1)"
        ))
        .await?;
    let ahead = modl(server, guard).await?;
    check_eq!(
        "defense/line-of-fire",
        ahead.trim(),
        "false true",
        "a wall in the line of fire stops the shotgun, not a bullet"
    );
    // A game with friendly fire off: nothing of ours is hurt, so the wall ahead holds nothing back.
    server
        .lua("game.forces.player.friendly_fire=false rcon.print(1)")
        .await?;
    let off = modl(server, guard).await?;
    server
        .lua("game.forces.player.friendly_fire=true rcon.print(1)")
        .await?;
    check_eq!(
        "defense/line-of-fire",
        off.trim(),
        "true true",
        "with friendly fire off a wall holds no shot"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    Ok(())
}

/// What holds the engineer's shot: a wall in the line of pellets does, not robots in the air, and not a wall when the rounds spare
/// their own force (Krastorio 2's rifle rounds: it stood beside a biter eating a belt and never fired).
pub(super) async fn fire_line(server: &Server) -> R<()> {
    let at = (-30.0, -30.0);
    let held = "local E=mod('engineer') local r=storage.engineers[0] local p={x=r.entity.position.x+11,y=r.entity.position.y} local o={} for i,a in ipairs{'shotgun-shell','c79-plain-magazine','c79-sparing-magazine'} do o[i]=tostring(E.shoot_guard(r,a,p)) end rcon.print(table.concat(o,' '))";
    stage(server, at, "{'shotgun',1},{'shotgun-shell',20}").await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} s.create_entity{{name='stone-wall',position={{e.position.x+6,e.position.y}},force='player'}} rcon.print(1)"
        ))
        .await?;
    let wall = modl(server, held).await?;
    check_eq!(
        "defense/c79-line",
        wall.trim(),
        "false false true",
        "rounds that can't hurt our own things aren't held back for a wall"
    );
    stage(server, at, "{'shotgun',1},{'shotgun-shell',20}").await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for i=3,8 do s.create_entity{{name='construction-robot',position={{e.position.x+i,e.position.y}},force='player'}} end rcon.print(1)"
        ))
        .await?;
    let robots = modl(server, held).await?;
    check_eq!(
        "defense/c79-line",
        robots.trim(),
        "true true true",
        "robots in the air don't hold any shot"
    );
    Ok(())
}

/// Thrown capsules, decided from the prototypes: poison skipped against a target that resists it and allowed beside own walls
/// (its cloud hurts what breathes, not buildings) while the engineer stays out of it; a grenade held back beside walls; a slowdown
/// for a faster group chasing and not again while its sticker holds; combat robots thrown into a fight; grenades at a dense group.
pub(super) async fn capsules(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-capsules"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // (The engineer's own throwing in a fight is off: these cases decide and throw by hand, and a throw of its own between two steps would race them.)
    modl(server, "mod('capsule').auto=false rcon.print(1)").await?;
    const CAP: &str =
        "local C = mod('capsule') local r=storage.engineers[0] local e=r.entity local s=e.surface ";
    // The arena: the engineer at the middle with the capsules, `n` medium biters standing 3 tiles apart round (x, 0).
    let arena = |x: i32, n: i32, spread: i32| {
        format!(
            "{CAP}for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end for _,w in pairs(s.find_entities_filtered{{force='player',type={{'wall','combat-robot'}}}}) do w.destroy() end \
             e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health r.job=nil r.capsule_next=nil r.capsule_sent=nil r.history=nil r.velocity=nil r.capsule_clouds=nil \
             for _,i in ipairs({{{{'poison-capsule',5}},{{'slowdown-capsule',5}},{{'destroyer-capsule',5}},{{'grenade',5}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.units={{}} for i=1,{n} do local u=s.create_entity{{name='medium-biter',position={{{x}+(i%3)*{spread},(i%2)*{spread}-1}},force='enemy'}} u.disabled_by_script=true storage.units[#storage.units+1]=u end rcon.print(1)"
        )
    };
    let choose = |only: &str, resist: &str| {
        format!(
            "{CAP}local only='{only}' for _,i in ipairs({{'poison-capsule','slowdown-capsule','destroyer-capsule','grenade'}}) do e.remove_item{{name=i,count=100}} end e.insert{{name=only,count=5}} \
             local c,why=C.choose(r,storage.units,{resist}) rcon.print(helpers.table_to_json({{item=c and c.cap.name or false,why=why or false}}))"
        )
    };
    // Poison: gets through, then skipped against a target resisting it fully.
    server.mod_lua(&arena(22, 4, 1)).await?;
    let a: Value = modj(server, &choose("poison-capsule", "nil")).await?;
    server.mod_lua(&arena(22, 4, 1)).await?;
    let c: Value = modj(
        server,
        &choose("poison-capsule", "{poison={decrease=0,percent=1}}"),
    )
    .await?;
    println!("capsules poison: {a} / resisting: {c}");
    check!(
        "defense/capsules",
        a["item"] == json!("poison-capsule"),
        "poison is thrown at a group: {a}"
    );
    check!(
        "defense/capsules",
        c["item"] == json!(false) && c["why"].as_str().is_some_and(|w| w.contains("resist")),
        "poison is not thrown at what resists it: {c}"
    );
    // Beside own walls: the cloud spares buildings, so poison is allowed; a grenade is held back.
    server.mod_lua(&arena(20, 4, 1)).await?;
    server
        .mod_lua(&format!("{CAP}for i=-3,3 do s.create_entity{{name='stone-wall',position={{20+i,4}},force='player'}} end rcon.print(1)"))
        .await?;
    let poison: Value = modj(server, &choose("poison-capsule", "nil")).await?;
    server.mod_lua(&arena(13, 4, 1)).await?;
    server
        .mod_lua(&format!("{CAP}for i=-3,3 do s.create_entity{{name='stone-wall',position={{13+i,4}},force='player'}} end rcon.print(1)"))
        .await?;
    let grenade: Value = modj(server, &choose("grenade", "nil")).await?;
    println!("capsules walls: poison {poison} / grenade {grenade}");
    check!(
        "defense/capsules",
        poison["item"] == json!("poison-capsule"),
        "poison beside own walls: {poison}"
    );
    check!(
        "defense/capsules",
        grenade["item"] == json!(false)
            && grenade["why"].as_str().is_some_and(|w| w.contains("wall")),
        "a grenade beside own walls is held back: {grenade}"
    );
    // The engineer stays out of the cloud: a group too close for it is not poisoned.
    server.mod_lua(&arena(8, 4, 1)).await?;
    let close: Value = modj(server, &choose("poison-capsule", "nil")).await?;
    check!(
        "defense/capsules",
        close["item"] == json!(false)
            && close["why"]
                .as_str()
                .is_some_and(|w| w.contains("reach me")),
        "no poison on a group whose cloud would reach the engineer: {close}"
    );
    // A dense group in the open: a grenade.
    server.mod_lua(&arena(13, 5, 1)).await?;
    let dense: Value = modj(server, &choose("grenade", "nil")).await?;
    check!(
        "defense/capsules",
        dense["item"] == json!("grenade"),
        "grenades at a dense group: {dense}"
    );

    // Slowdown: thrown at a faster group, the units get the sticker, and not again until it is about to end.
    server.mod_lua(&arena(22, 5, 2)).await?;
    server.mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.defense.kit_on=false rcon.print(1)").await?;
    let first: Value = modj(server, &choose("slowdown-capsule", "nil")).await?;
    check!(
        "defense/capsules",
        first["item"] == json!("slowdown-capsule"),
        "slowdown for a faster group: {first}"
    );
    let thrown = server
        .mod_lua(&format!(
            "{CAP}local c,why=C.choose(r,storage.units) local ok=c and C.throw(r,c) local o={{}} for _,u in ipairs(storage.units) do o[#o+1]=string.format('%.1f,%.1f',u.position.x,u.position.y) end rcon.print(tostring(ok)..' '..tostring(why)..' '..serpent.line(c and c.point)..' units '..table.concat(o,' '))"
        ))
        .await?;
    println!("capsules throw: {thrown}");
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    let stuck = num_mod(server, "local n=0 for _,u in ipairs(storage.units) do if u.valid and u.stickers and #u.stickers>0 then n=n+1 end end rcon.print(n)").await?;
    check!(
        "defense/capsules",
        stuck >= 3.0,
        "the slowdown sticks to the group: {stuck} of 5"
    );
    server
        .mod_lua("local r=storage.engineers[0] r.capsule_next=nil rcon.print(1)")
        .await?;
    let again: Value = modj(server, &choose("slowdown-capsule", "nil")).await?;
    check!(
        "defense/capsules",
        again["item"] == json!(false)
            && again["why"]
                .as_str()
                .is_some_and(|w| w.contains("already slowed")),
        "no second slowdown while the first holds: {again}"
    );
    server
        .mod_lua("storage.engineers[0].capsule_sent=nil for _,u in ipairs(storage.units) do for _,st in ipairs(u.stickers or {}) do st.time_to_live=60 end end rcon.print(1)")
        .await?;
    let late: Value = modj(server, &choose("slowdown-capsule", "nil")).await?;
    check!(
        "defense/capsules",
        late["item"] == json!("slowdown-capsule"),
        "rethrown when the sticker is about to end: {late}"
    );

    // Combat robots into a fight.
    server.mod_lua(&arena(20, 4, 2)).await?;
    server
        .mod_lua(&format!("{CAP}for _,i in ipairs({{'poison-capsule','slowdown-capsule','grenade'}}) do e.remove_item{{name=i,count=100}} end local c=C.choose(r,storage.units) rcon.print(tostring(c and c.cap.name)) if c then C.throw(r,c) end"))
        .await?;
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let robots = num(
        server,
        "rcon.print(#game.surfaces[1].find_entities_filtered{type='combat-robot',force='player'})",
    )
    .await?;
    check!(
        "defense/capsules",
        robots >= 1.0,
        "destroyer capsules put combat robots out: {robots}"
    );

    // Robots by the threat and the research: each capsule's robots as the force's research (damage and shooting speed of the robot's own
    // ammo category, the number allowed to follow) and the enemies' resistances make them worth; a faster group on the engineer's heels
    // gets the capsule whose robots soak the most.
    let robots = modj(
        server,
        "local T=mod('threat') local C=mod('capsule') local e=storage.engineers[0].entity local F=e.force local names={'defender-capsule','distractor-capsule','destroyer-capsule'} \
         local function best(ctx) local b,bv,all=nil,-1,{} for _,n in ipairs(names) do local cap=T.capsule(n) if cap and cap.robots then local d=T.robot_worth(cap,ctx) all[n]=math.floor(d) if d>bv then b,bv=n,d end end end return {best=b,worth=all} end \
         local cats={} for _,n in ipairs(names) do local cap=T.capsule(n) if cap and cap.robot then local ok,ap=pcall(function() return prototypes.entity[cap.robot].attack_parameters end) local c=ok and ap and ap.ammo_category cats[n]=type(c)=='string' and c or (c and c.name) end end \
         local function set(b,l) for _,c in ipairs({'bullet','laser'}) do F.set_ammo_damage_modifier(c,0) F.set_gun_speed_modifier(c,0) end F.set_ammo_damage_modifier('bullet',b) F.set_ammo_damage_modifier('laser',l) end \
         set(0,0) local flat=best(T.robot_context(e)) set(30,0) local bullet=best(T.robot_context(e)) set(0,30) local laser=best(T.robot_context(e)) set(0,0) \
         local armoured=T.robot_context(e) armoured.enemies={{name='armoured',resist={physical={decrease=50,percent=90},impact={decrease=50,percent=90}},attack=T.attack(prototypes.entity['medium-biter']),weight=5,health=400,range=0}} local arm=best(armoured) \
         local keep=F.maximum_following_robot_count F.maximum_following_robot_count=1 local none=best(T.robot_context(e)) F.maximum_following_robot_count=keep \
         rcon.print(helpers.table_to_json({cats=cats,flat=flat,bullet=bullet,laser=laser,armoured=arm,none=none}))",
    )
    .await?;
    println!("robots by the threat: {robots}");
    let b = |k: &str| robots[k]["best"].as_str().unwrap_or("").to_string();
    check!(
        "defense/capsules",
        b("bullet") != b("laser")
            && robots["none"]["worth"]["destroyer-capsule"].as_i64()
                < robots["flat"]["worth"]["destroyer-capsule"].as_i64(),
        "research flips the robots chosen (bullet damage researched: {}; laser: {}) and a following limit of one counts one robot: {robots}",
        b("bullet"),
        b("laser")
    );
    check!(
        "defense/capsules",
        b("armoured") != "" && robots["armoured"]["worth"] != robots["flat"]["worth"],
        "enemies that resist change what the robots are worth: {}",
        robots["armoured"]
    );
    let flee = modj(
        server,
        &format!(
            "{CAP}local T=mod('threat') for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end e.clear_items_inside() e.teleport({{0,0}}) \
             for _,i in ipairs({{'defender-capsule','distractor-capsule','destroyer-capsule'}}) do e.insert{{name=i,count=5}} end \
             storage.units={{}} for i=1,4 do local u=s.create_entity{{name='medium-biter',position={{20+(i%3)*2,(i%2)*2-1}},force='enemy'}} u.disabled_by_script=true storage.units[#storage.units+1]=u end \
             local ctx=T.robot_context(e) local dmg,soak,bd,bs=nil,nil,-1,-1 for _,n in ipairs({{'defender-capsule','distractor-capsule','destroyer-capsule'}}) do local d,sk=T.robot_worth(T.capsule(n),ctx) if d>bd then dmg,bd=n,d end if sk>bs then soak,bs=n,sk end end \
             r.capsule_next=nil local fleeing=C.choose(r,storage.units) \
             e.character_running_speed_modifier=5 r.capsule_next=nil local fighting=C.choose(r,storage.units) e.character_running_speed_modifier=0 \
             rcon.print(helpers.table_to_json({{expect_soak=soak,expect_damage=dmg,fleeing=fleeing and fleeing.cap.name or false,fighting=fighting and fighting.cap.name or false}}))"
        ),
    )
    .await?;
    println!("robots, fleeing and fighting: {flee}");
    check!(
        "defense/capsules",
        flee["fleeing"] == flee["expect_soak"] && flee["fighting"] == flee["expect_damage"],
        "chased by a faster group the robots that soak most are thrown, else the ones that do most: {flee}"
    );

    // Area rockets are refused point-blank from a seated engineer (the blast reaches its own vehicle), allowed far off.
    let guard = server
        .mod_lua("local E = mod('engineer') \
             local r=storage.engineers[0] local e=r.entity local s=e.surface e.clear_items_inside() e.teleport({0,0}) for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end \
             local v=s.create_entity{name='spidertron',position={4,4},force='player'} v.set_driver(e) \
             local near=E.shoot_guard(r,'explosive-rocket',{x=v.position.x+4,y=v.position.y}) local far=E.shoot_guard(r,'explosive-rocket',{x=v.position.x+60,y=v.position.y}) \
             v.set_driver(nil) v.destroy() rcon.print(tostring(near)..' '..tostring(far))")
        .await?;
    check_eq!(
        "defense/capsules",
        guard.trim(),
        "false true",
        "rockets at point-blank from the vehicle are refused, far ones allowed"
    );

    // On foot, an area gun is never fired at what is inside its own blast: a biter close up gets the SMG and the engineer comes out
    // unhurt; a cluster at range gets the rocket.
    let fight = |x: i32, n: i32| {
        format!(
            "{CAP}for _,u in pairs(s.find_entities_filtered{{force='enemy'}}) do u.destroy() end for _,w in pairs(s.find_entities_filtered{{force='player',type={{'wall','combat-robot'}}}}) do w.destroy() end e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health r.job=nil \
             local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) \
             g[1].set_stack{{name='submachine-gun'}} g[2].set_stack{{name='rocket-launcher'}} a[1].set_stack{{name='firearm-magazine',count=50}} a[2].set_stack{{name='explosive-rocket',count=20}} \
             for i=1,{n} do local u=s.create_entity{{name='medium-biter',position={{{x}+(i%2),(i%3)-1}},force='enemy'}} u.disabled_by_script=true end rcon.print(1)"
        )
    };
    let setup = server.mod_lua(&fight(3, 1)).await?;
    check!(
        "defense/capsules",
        setup.trim() == "1",
        "the fight is set up: {setup}"
    );
    server.lua("game.speed=1 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    let close = server
        .mod_lua("local e=storage.engineers[0].entity local a=e.get_inventory(defines.inventory.character_ammo) rcon.print(helpers.table_to_json({health=e.health,max=e.max_health,rockets=a[2].valid_for_read and a[2].count or 0,mags=a[1].valid_for_read and a[1].count or 0}))")
        .await?;
    println!("own blast close: {close}");
    let c: Value = serde_json::from_str(close.trim()).map_err(|e| format!("{e}: {close}"))?;
    check!(
        "defense/capsules",
        c["rockets"] == json!(20)
            && c["mags"].as_i64().unwrap_or(50) < 50
            && c["health"].as_f64() >= c["max"].as_f64().map(|m| m - 1.0),
        "a biter close up: no rocket fired, the SMG used, the engineer unhurt by its own explosions: {c}"
    );
    server.mod_lua(&fight(15, 3)).await?;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    let far = num_mod(server, "local a=storage.engineers[0].entity.get_inventory(defines.inventory.character_ammo) rcon.print(a[2].valid_for_read and a[2].count or 0)").await?;
    check!(
        "defense/capsules",
        far < 20.0,
        "a cluster at 15 tiles gets the rocket: {far} rockets left of 20"
    );
    // A grenade at a point-blank target is refused as well.
    server.mod_lua(&arena(3, 3, 1)).await?;
    let blank: Value = modj(server, &choose("grenade", "nil")).await?;
    check!(
        "defense/capsules",
        blank["item"] == json!(false)
            && blank["why"]
                .as_str()
                .is_some_and(|w| w.contains("reach me")),
        "no grenade at a group right by the engineer: {blank}"
    );

    // Every role is upgraded from the chest: pistol and shotgun in the slots, a kit chest with an SMG, a combat shotgun and a rocket
    // launcher: arm leaves the better guns in the slots and the old ones in the chest.
    server
        .mod_lua("local M = mod('memory') local r=storage.engineers[0] local e=r.entity local s=e.surface for _,x in pairs(s.find_entities_filtered{force='player',type={'container','wall','combat-robot'}}) do x.destroy() end  for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end e.clear_items_inside() e.teleport({0,0}) r.job=nil r.memory=nil  local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo)  g[1].set_stack{name='pistol'} g[2].set_stack{name='shotgun'} a[1].set_stack{name='firearm-magazine',count=10} a[2].set_stack{name='shotgun-shell',count=10}  local k=s.create_entity{name='steel-chest',position={6.5,6.5},force='player'}  for _,i in ipairs({{'submachine-gun',1},{'combat-shotgun',1},{'rocket-launcher',1},{'firearm-magazine',100},{'piercing-shotgun-shell',50},{'explosive-rocket',20}}) do k.insert{name=i[1],count=i[2]} end  M.designate(r,k,'kit') storage.gunchest=k rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let started = tool(&feed, "defense", json!({"action": "arm"})).await?;
    println!("upgrade arm: {started}");
    server.lua("game.speed=5 rcon.print(1)").await?;
    if started["fetching"].is_array() {
        feed.until(server, "the upgrade arm job", 120.0, |f| {
            f.count("job_done") > done
        })
        .await?;
    }
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    let slots = server
        .mod_lua("local e=storage.engineers[0].entity local g=e.get_inventory(defines.inventory.character_guns) local o={} for i=1,#g do if g[i].valid_for_read then o[#o+1]=g[i].name end end table.sort(o) local c=storage.gunchest rcon.print(helpers.table_to_json({slots=o,chest_pistol=c.get_item_count('pistol'),chest_shotgun=c.get_item_count('shotgun')}))")
        .await?;
    println!("upgrade: {slots}");
    let u: Value = serde_json::from_str(slots.trim()).map_err(|e| format!("{e}: {slots}"))?;
    check!(
        "defense/capsules",
        // (The combat shotgun is the general gun and the launcher the area one; the SMG is a backup only if it earns its slot.)
        u["slots"]
            .as_array()
            .is_some_and(|l| l.contains(&json!("combat-shotgun"))
                && l.contains(&json!("rocket-launcher"))
                && !l.contains(&json!("pistol"))
                && !l.contains(&json!("shotgun")))
            && u["chest_pistol"] == json!(1)
            && u["chest_shotgun"] == json!(1),
        "better guns in the slots, the old ones in the chest: {u}"
    );
    // With a launcher and its rockets at hand, damage grenades are no longer thrown.
    server.mod_lua(&arena(13, 5, 1)).await?;
    server
        .mod_lua("local e=storage.engineers[0].entity local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) g[1].set_stack{name='rocket-launcher'} a[1].set_stack{name='explosive-rocket',count=20} rcon.print(1)")
        .await?;
    let held: Value = modj(server, &choose("grenade", "nil")).await?;
    check!(
        "defense/capsules",
        held["item"] == json!(false)
            && held["why"]
                .as_str()
                .is_some_and(|w| w.contains("better area gun")),
        "no grenade while a better area gun is loaded: {held}"
    );

    // The swap through remembered chests: before arming the building items go into the `build` chest and the gear comes from the
    // `kit` chest; once it is quiet the kit goes back and the building items are taken out again.
    let set = server
        .mod_lua("local M = mod('memory') \
             local r=storage.engineers[0] local e=r.entity local s=e.surface for _,u in pairs(s.find_entities_filtered{force='enemy'}) do u.destroy() end for _,u in pairs(s.find_entities_filtered{force='player',type={'container','logistic-container'}}) do u.destroy() end e.clear_items_inside() e.teleport({0,0}) \
             local k=s.create_entity{name='steel-chest',position={6.5,6.5},force='player'} local b=s.create_entity{name='steel-chest',position={-6.5,6.5},force='player'} \
             k.insert{name='submachine-gun'} k.insert{name='firearm-magazine',count=200} \
             M.designate(r,k,'kit') M.designate(r,b,'build') storage.swap={k=k,b=b} \
             e.insert{name='transport-belt',count=200} e.insert{name='stone-furnace',count=10} e.insert{name='iron-plate',count=50} rcon.print(1)")
        .await?;
    println!("swap set: {set}");
    check!(
        "defense/capsules",
        set.trim() == "1",
        "the chests are remembered: {set}"
    );
    let done = feed.count("job_done");
    tool(&feed, "defense", json!({"action": "arm"})).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 120.0, |f| f.count("job_done") > done)
        .await?;
    let state = server
        .mod_lua("local e=storage.engineers[0].entity local g=e.get_inventory(defines.inventory.character_guns) rcon.print(helpers.table_to_json({gun=(function() for i=1,#g do if g[i].valid_for_read and g[i].name=='submachine-gun' then return 'submachine-gun' end end return g[1].valid_for_read and g[1].name or 'none' end)(), belts=e.get_item_count('transport-belt'), plates=e.get_item_count('iron-plate'), chest_belts=storage.swap.b.get_item_count('transport-belt'), chest_furnaces=storage.swap.b.get_item_count('stone-furnace')}))")
        .await?;
    println!(
        "swap before: {state} / {}",
        feed.of("job_done")
            .last()
            .map(|e| e["data"]["result"].to_string())
            .unwrap_or_default()
    );
    let st: Value = serde_json::from_str(state.trim()).map_err(|e| format!("{e}: {state}"))?;
    check!(
        "defense/capsules",
        st["gun"] == json!("submachine-gun")
            && st["belts"] == json!(0)
            && st["chest_belts"] == json!(200)
            && st["chest_furnaces"] == json!(10),
        "gear from the kit chest, building items into the build chest: {st}"
    );
    set_kit(server, true).await?;
    server
        .mod_lua("storage.engineers[0].defense.swapped.tick=game.tick-4000 storage.engineers[0].defense.kit_next=0 rcon.print(1)")
        .await?;
    server
        .until("the building items back", 90.0, async || {
            let n = num_mod(
                server,
                "rcon.print(storage.engineers[0].entity.get_item_count('transport-belt'))",
            )
            .await?;
            Ok((n == 200.0).then_some(()))
        })
        .await?;
    set_kit(server, false).await?;
    Ok(())
}

/// Where a slowdown lands on a group that runs at the engineer, faster than it: the same fight (the engineer with a gun and a loaded
/// turret to run to, 8 medium biters 20 tiles off) `RUNS` times with the aim ahead of the group and, as a comparison, `RUNS` times at where
/// the group is. A run is a hit when at least half the group carries the sticker.
pub(super) async fn aim(server: &Server) -> R<()> {
    aim_with(server, "slowdown-capsule", "carry the sticker").await?;
    Ok(())
}

pub(super) async fn aim_with(server: &Server, item: &str, what: &str) -> R<()> {
    const RUNS: usize = 8;
    let mut feed = Feed::new(server.game("defense-aim"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    let sticker = item == "slowdown-capsule";
    let mut hits = [0usize; 2];
    let mut sums = [0.0f64; 2];
    for run in 0..RUNS * 2 {
        // (Alternating, so a drift in the world doesn't favour one.)
        let lead = run % 2 == 0;
        modl(server, &format!("mod('capsule').lead={lead} rcon.print(1)")).await?;
        // (A slowdown is judged with its gun and the turret it runs to; a grenade by what it does alone: nothing else hurts them.)
        let gun = if sticker {
            format!("{SMG},")
        } else {
            String::new()
        };
        stage(server, at, &format!("{gun}{{'{item}',6}}")).await?;
        server
            .mod_lua(&format!("local s=game.surfaces[1] local r=storage.engineers[0] r.built=r.built or {{}} if {sticker} then local t=s.create_entity{{name='gun-turret',position={{-168,-150}},force='player'}} t.insert{{name='piercing-rounds-magazine',count=20}} r.built[t.unit_number]=t end r.capsule_sent=nil r.capsule_next=nil r.capsule_thrown=0 r.history=nil r.capsule_last=nil rcon.print(1)"))
            .await?;
        num_mod(
            server,
            "local s=game.surfaces[1] local e=s.find_entities_filtered{type='character'}[1] storage.units={} for i=1,8 do local u=s.create_entity{name='medium-biter',position={e.position.x+20+(i%3)*1.2,e.position.y+math.floor(i/3)*1.2-2},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} storage.units[#storage.units+1]=u end rcon.print(#storage.units)",
        )
        .await?;
        let (mut stuck, mut thrown_at) = (0.0f64, None);
        for step in 0..60 {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            let s = modj(server, &format!("local r=storage.engineers[0] local n,left=0,0 for _,u in ipairs(storage.units) do if u.valid then left=left+1 if ({sticker} and u.stickers and #u.stickers>0) or (not {sticker} and u.health<u.max_health) then n=n+1 end end end rcon.print(helpers.table_to_json({{thrown=r.capsule_thrown or 0,stuck=n,left=left}}))")).await?;
            if s["thrown"].as_f64().unwrap_or(0.0) > 0.0 && thrown_at.is_none() {
                thrown_at = Some(step);
            }
            stuck = stuck.max(s["stuck"].as_f64().unwrap_or(0.0));
            // (Read before the first landing's effects are told from the engineer's own: a grenade is judged 2.5 s after the throw.)
            if s["left"].as_f64() == Some(0.0)
                || thrown_at.is_some_and(|t| step > t + if sticker { 24 } else { 10 })
            {
                break;
            }
        }
        let k = if lead { 0 } else { 1 };
        sums[k] += stuck;
        if stuck >= 4.0 {
            hits[k] += 1;
        }
        println!(
            "aim {item} run {run} ({}): thrown {}, {stuck} of 8 {what}",
            if lead { "ahead" } else { "at the group" },
            thrown_at.is_some()
        );
    }
    println!(
        "aim {item}: ahead of the group {}/{RUNS} runs hit (mean {:.1} of 8 {what}); at the group {}/{RUNS} (mean {:.1})",
        hits[0],
        sums[0] / RUNS as f64,
        hits[1],
        sums[1] / RUNS as f64
    );
    modl(server, "mod('capsule').lead=true rcon.print(1)").await?;
    check!(
        "defense/aim",
        hits[0] >= 6,
        "aimed ahead, a slowdown slows at least half the group in {} of {RUNS} runs (at least 6 wanted; where it stands: {})",
        hits[0],
        hits[1]
    );
    check!(
        "defense/aim",
        sums[0] > sums[1] + RUNS as f64,
        "and it slows more of the group than aiming at where it stands: {:.1} against {:.1} of 8",
        sums[0] / RUNS as f64,
        sums[1] / RUNS as f64
    );
    Ok(())
}

/// Grenades and poison thrown at a group of 8 medium biters running at the engineer from 30 tiles, with the throw timed and led by the
/// prediction (`lead_damage`) and, alternating, at the group where it is: how many were hurt (grenade) or the unit-seconds spent in the
/// cloud (poison), the engineer's lowest health, and for each led throw why the ones before it were held back.
pub(super) async fn grenades(server: &Server) -> R<()> {
    const RUNS: usize = 8;
    let mut feed = Feed::new(server.game("defense-grenades"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let at = (-150.0, -150.0);
    let mut verdict = vec![];
    for item in ["grenade"] {
        let cloud = item == "poison-capsule";
        let (mut sums, mut lost, mut full) = ([0.0f64; 2], [0.0f64; 2], [0usize; 2]);
        for run in 0..RUNS * 2 {
            let led = run % 2 == 0;
            revive(server).await?;
            server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] if e then e.disabled_by_script=false end rcon.print(1)").await?;
            // (A cloud works slowly and the group kills a gunless engineer meanwhile: poison is judged with a gun in hand, the same both ways.)
            let gun = if cloud {
                format!("{SMG},")
            } else {
                String::new()
            };
            stage(server, at, &format!("{gun}{{'{item}',6}}")).await?;
            server
                .mod_lua("local r=storage.engineers[0] r.capsule_sent=nil r.capsule_next=nil r.capsule_thrown=0 r.history=nil r.capsule_last=nil rcon.print(1)")
                .await?;
            modl(
                server,
                &format!("mod('capsule').lead_damage={led} rcon.print(1)"),
            )
            .await?;
            // (The engineer stands where it is: where it runs to when it retreats - toward its home, so toward the group - is another question
            // and in the way of measuring the throw.)
            server.lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] e.disabled_by_script=true rcon.print(1)").await?;
            num_mod(
                server,
                "local s=game.surfaces[1] local e=s.find_entities_filtered{type='character'}[1] storage.units={} for i=1,8 do local u=s.create_entity{name='medium-biter',position={e.position.x+30+(i%3)*1.2,e.position.y+math.floor(i/3)*1.2-2},force='enemy'} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.none} storage.units[#storage.units+1]=u end rcon.print(#storage.units)",
            )
            .await?;
            let (mut metric, mut low, mut thrown_at) = (0.0f64, 250.0f64, None);
            for step in 0..120 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                let s = modj(server, &format!("local r=storage.engineers[0] local e=game.surfaces[1].find_entities_filtered{{type='character'}}[1] local l=r.capsule_last local rad=mod('threat').capsule('{item}') rad=math.max(rad.info.radius,rad.cloud and rad.cloud.radius or 0) local n,left=0,0 for _,u in ipairs(storage.units) do if u.valid then left=left+1 if ({cloud} and l and math.sqrt((u.position.x-l.at.x)^2+(u.position.y-l.at.y)^2)<=rad) or (not {cloud} and u.health<u.max_health) then n=n+1 end end end rcon.print(helpers.table_to_json({{thrown=r.capsule_thrown or 0,n=n,left=left,health=e and e.health or 0}}))")).await?;
                if s["thrown"].as_f64().unwrap_or(0.0) > 0.0 && thrown_at.is_none() {
                    thrown_at = Some(step);
                }
                low = low.min(s["health"].as_f64().unwrap_or(0.0));
                if cloud {
                    if thrown_at.is_some() {
                        metric += s["n"].as_f64().unwrap_or(0.0) * 0.25;
                    }
                } else {
                    metric = metric.max(s["n"].as_f64().unwrap_or(0.0));
                }
                let window = if cloud { 80 } else { 10 };
                if s["left"].as_f64() == Some(0.0)
                    || s["health"].as_f64().unwrap_or(0.0) <= 0.0
                    || thrown_at.is_some_and(|t| step > t + window)
                {
                    break;
                }
            }
            let k = if led { 0 } else { 1 };
            sums[k] += metric;
            lost[k] += 250.0 - low;
            if (cloud && metric >= 12.0) || (!cloud && metric >= 6.0) {
                full[k] += 1;
            }
            println!(
                "grenades {item} run {run} ({}): {metric:.1}, engineer lowest {low:.0}; thrown {}",
                if led { "led" } else { "old" },
                thrown_at.is_some()
            );
        }
        println!(
            "grenades {item}: led mean {:.1} ({} good runs, engineer lost {:.0}); at the group mean {:.1} ({} good, lost {:.0})",
            sums[0] / RUNS as f64,
            full[0],
            lost[0] / RUNS as f64,
            sums[1] / RUNS as f64,
            full[1],
            lost[1] / RUNS as f64
        );
        verdict.push((item, sums, lost, full));
    }
    modl(server, "mod('capsule').lead_damage=true rcon.print(1)")
        .await
        .ok();
    for (item, sums, _lost, full) in verdict {
        check!(
            "defense/grenades",
            if item == "grenade" {
                full[0] >= 7 && sums[0] > sums[1] * 1.2
            } else {
                sums[0] >= sums[1] * 0.9
            },
            "{item} thrown early and led beats throwing at the group: led mean {:.1} with {} good runs against {:.1} with {}",
            sums[0] / RUNS as f64,
            full[0],
            sums[1] / RUNS as f64,
            full[1]
        );
    }
    Ok(())
}

/// Probe: can a script character fire the discharge defense (its remote is an equipment-remote capsule)?
pub(super) async fn discharge(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-discharge"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let out = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local o={{}} e.clear_items_inside() \
             local names={{}} for n,p in pairs(prototypes.get_item_filtered{{{{filter='type',type='capsule'}}}}) do local ok,ca=pcall(function() return p.capsule_action end) if ok and ca and ca.type=='equipment-remote' then names[#names+1]=n..'->'..tostring(ca.equipment) end end \
             o[#o+1]='remotes: '..table.concat(names,',') \
             local arm=e.get_inventory(defines.inventory.character_armor) arm.insert{{name='power-armor-mk2'}} local grid=arm[1].grid \
             local dd=grid.put{{name='discharge-defense-equipment'}} grid.put{{name='battery-mk2-equipment'}} \
             o[#o+1]='dd '..tostring(dd and dd.name)..' energy '..tostring(dd and dd.energy)..'/'..tostring(dd and dd.max_energy) \
             for _,eq in ipairs(grid.equipment) do if eq.energy then eq.energy=eq.max_energy end end \
             for i=1,6 do s.create_entity{{name='medium-biter',position={{e.position.x+3+i*0.5,e.position.y}},force='enemy'}} end \
             rcon.print(table.concat(o,' | '))"
        ))
        .await?;
    println!("discharge probe: {out}");
    // The plan: with no remote the discharge defense stays out of the grid; with the remote in hand it goes in.
    let plan = |held: bool| {
        format!(
            "local H=mod('defense').h local pool={{}} H.pool_add(pool,'discharge-defense-equipment','normal',5) H.pool_add(pool,'personal-laser-defense-equipment','normal',5) H.pool_add(pool,'battery-mk2-equipment','normal',2) H.pool_add(pool,'solar-panel-equipment','normal',20) \
             local plan=H.plan_grid(10,10,{{'armor'}},{{}},pool,0,function() return false end,function(n) return {held} and H.remote_for(n)~=nil end) local c={{}} for _,p in ipairs(plan) do c[p.c.item]=(c[p.c.item] or 0)+1 end rcon.print(helpers.table_to_json(c))"
        )
    };
    let without = modj(server, &plan(false)).await?;
    let with = modj(server, &plan(true)).await?;
    println!("discharge plan: without the remote {without}; with it {with}");
    check!(
        "defense/discharge",
        without["discharge-defense-equipment"].is_null()
            && without["personal-laser-defense-equipment"]
                .as_f64()
                .unwrap_or(0.0)
                > 0.0,
        "without its remote the discharge defense isn't fitted, the lasers are: {without}"
    );
    check!(
        "defense/discharge",
        with["discharge-defense-equipment"].as_f64().unwrap_or(0.0) > 0.0,
        "with the remote in hand it is fitted: {with}"
    );
    // The engineer fires it when enough enemies are in reach: the real remote, used from its hand by script.
    let remote = server.lua("local n for k,p in pairs(prototypes.get_item_filtered{{filter='type',type='capsule'}}) do local ok,ca=pcall(function() return p.capsule_action end) if ok and ca and ca.type=='equipment-remote' then n=k end end rcon.print(tostring(n))").await?;
    server
        .lua(&format!(
            "local e={E} e.insert{{name='{}',count=1}} rcon.print(1)",
            remote.trim()
        ))
        .await?;
    let hp0 = num(server, "local hp=0 for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy',type='unit'}) do hp=hp+u.health end rcon.print(hp)").await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    let hp1 = num(server, "local hp=0 for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy',type='unit'}) do hp=hp+u.health end rcon.print(hp)").await?;
    let fired = num_mod(server, "rcon.print(storage.engineers[0].discharged or 0)").await?;
    println!("discharge fired by the mod: {fired} time(s); enemy hp {hp0} -> {hp1}");
    check!(
        "defense/discharge",
        fired >= 1.0 && hp1 < hp0 * 0.2,
        "six medium biters in reach: it fires the discharge and they die ({fired} firing, hp {hp0} -> {hp1})"
    );
    Ok(())
}
