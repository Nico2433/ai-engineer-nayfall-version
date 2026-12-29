use super::*;

/// A tiny mod standing in for Modular Turrets' diagonal turrets (not installed here): a gun turret with a narrow arc (a fifth of the
/// circle, so a threat at 45 degrees is outside the arc of one facing north) and `building-direction-16-way`.
pub(super) fn narrow_turret_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"narrow-turret-fixture","version":"0.0.1","title":"narrow turret fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local t = table.deepcopy(data.raw["ammo-turret"]["gun-turret"])
t.name = "narrow-gun-turret"
t.minable = {mining_time = 0.5, result = "narrow-gun-turret"}
t.flags = {"placeable-player", "player-creation", "building-direction-16-way"}
t.attack_parameters.turn_range = 0.2
t.circuit_connector = nil
t.circuit_wire_max_distance = nil
local item = table.deepcopy(data.raw["item"]["gun-turret"])
item.name = "narrow-gun-turret"
item.place_result = "narrow-gun-turret"
data:extend{t, item}
-- A turret that out-reaches a mother worm, and the worm (range 70, like Krastorio2's), as the owner's modpack has them.
local long = table.deepcopy(data.raw["ammo-turret"]["gun-turret"])
long.name = "long-gun-turret"
long.minable = {mining_time = 0.5, result = "long-gun-turret"}
long.attack_parameters.range = 80
local long_item = table.deepcopy(data.raw["item"]["gun-turret"])
long_item.name = "long-gun-turret"
long_item.place_result = "long-gun-turret"
local worm = table.deepcopy(data.raw["turret"]["big-worm-turret"])
worm.name = "fixture-mother-worm"
worm.autoplace = nil
worm.attack_parameters.range = 70
worm.prepare_range = 75
data:extend{long, long_item, worm}
"#;
    (
        "narrow-turret-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// The owner's report of 2026-12-17: the whole group of chests at a ping (and at a kit chest) is the source, a clear's fetch is sized to the
/// job, a player with no character can be given items, and a narrow-arc turret with diagonal directions faces a diagonal threat.
pub(super) async fn combatfix(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-combatfix"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(100, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;

    // 1. A row of eight chests; a ping at the first names them all, a kit chest in the middle brings the row, a lone chest 12 tiles off isn't.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) \
             for i=0,7 do local c=s.create_entity{{name='steel-chest',position={{20.5+i,40.5}},force='player'}} c.insert{{name='firearm-magazine',count=10+i}} end \
             s.create_entity{{name='steel-chest',position={{40.5,40.5}},force='player'}} \
             s.find_entities_filtered{{position={{27.5,40.5}},radius=0.4,name='steel-chest'}}[1].insert{{name='gun-turret',count=10}} rcon.print(1)"
        ))
        .await?;
    ping_at(server, 20.6, 40.9).await?;
    let group = modl(server, "local r=storage.engineers[0] local cs=mod('jobs').allowed_chests(r) local far=false for _,c in ipairs(cs) do if c.position.x>30 then far=true end end rcon.print(#cs..' '..tostring(far))").await?;
    println!("combatfix chest group at a ping: {group}");
    check_eq!(
        "defense/combatfix",
        group.trim(),
        "8 false",
        "a ping names the whole row of eight touching chests and not the lone one: {group}"
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;
    let none = modl(
        server,
        "local r=storage.engineers[0] rcon.print(#mod('jobs').allowed_chests(r))",
    )
    .await?;
    check_eq!(
        "defense/combatfix",
        none.trim(),
        "0",
        "without a ping or a kit chest there are none: {none}"
    );
    // An owner's ping of an earlier request (the request moved on: pings after `request_since` are the new ones) still names the chests.
    server
        .mod_lua("storage.request_since={[0]=game.tick+600} storage.pings[0]={{x=20.6,y=40.9,force='player',surface=game.surfaces[1].name,tick=game.tick-3600,by='owner',index=0}} rcon.print(1)")
        .await?;
    let recalled = modl(server, "local r=storage.engineers[0] storage.pings[0][1].index=r.owner rcon.print(#mod('jobs').allowed_chests(r, nil, nil, true)..' '..#mod('marks').current(0))").await?;
    println!("combatfix earlier ping: {recalled}");
    check_eq!(
        "defense/combatfix",
        recalled.trim(),
        "8 0",
        "an earlier ping of the owner's names its chests (none in the current request): {recalled}"
    );
    let engine = modl(server, "local r=storage.engineers[0] local a=mod('supply').where(r,{item='firearm-magazine',need=5,row='supplies',anyway=true}) rcon.print(tostring(a.lines[1]~=nil))").await?;
    check_eq!(
        "defense/combatfix",
        engine.trim(),
        "true",
        "a mend's, a gun's and a vehicle's supplies are had from a chest of an earlier ping: {engine}"
    );
    let plain = modl(
        server,
        "local r=storage.engineers[0] rcon.print(#mod('jobs').allowed_chests(r))",
    )
    .await?;
    check_eq!(
        "defense/combatfix",
        plain.trim(),
        "0",
        "an insert or give never recalls an earlier ping: {plain}"
    );
    let stale = modl(server, "local r=storage.engineers[0] storage.pings[0][1].tick=game.tick-20*3600 rcon.print(#mod('jobs').allowed_chests(r, nil, nil, true))").await?;
    check_eq!(
        "defense/combatfix",
        stale.trim(),
        "0",
        "a ping older than five minutes doesn't: {stale}"
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;
    let kit = modl(server, "local r=storage.engineers[0] local s=game.surfaces[1] mod('memory').designate(r, s.find_entities_filtered{position={23.5,40.5},radius=0.4,name='steel-chest'}[1], 'kit') rcon.print(#mod('jobs').allowed_chests(r))").await?;
    println!("combatfix kit chest group: {kit}");
    check_eq!(
        "defense/combatfix",
        kit.trim(),
        "8",
        "a kit chest in memory brings its adjacent group: {kit}"
    );
    // The arm fetch draws from the far end of the row (outside the old 4-tile ping radius) and says which chests it used.
    let wants = modj(server, "local r=storage.engineers[0] do local B=mod('base_supply') B.ready(r) for _=1,200 do if storage.base_supply then B.build_views(storage.base_supply) end end end local w=mod('kit').fetch_plan(r) local o={} for _,x in ipairs(w) do o[#o+1]={item=x.item,x=x.x} end rcon.print(helpers.table_to_json(o))").await?;
    println!("combatfix fetch plan: {wants}");
    check!(
        "defense/combatfix",
        wants.as_array().is_some_and(|a| a
            .iter()
            .any(|w| w["item"] == "gun-turret" && w["x"].as_f64() == Some(27.5))),
        "the turrets in the eighth chest are fetched: {wants}"
    );
    let started = tool(&feed, "defense", json!({"action": "arm"})).await?;
    println!("combatfix arm: {started}");
    check!(
        "defense/combatfix",
        started["from_chests"]
            .as_array()
            .is_some_and(|a| !a.is_empty()),
        "arm says which chests it takes from: {started}"
    );
    let done = feed.count("job_done");
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
        .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;

    // 2. give: a player with no character (remote view, the map editor) is the receiver itself, and has no `type`.
    let given = modl(server, "local U=mod('util') local e=storage.engineers[0].entity e.insert{name='iron-plate',count=50} local inv=game.create_inventory(10) local fake={object_name='LuaPlayer', get_main_inventory=function() return inv end} local n=U.move_from(e, fake, 'iron-plate', nil, 30) rcon.print(n..' '..inv.get_item_count('iron-plate')) inv.destroy()").await?;
    println!("combatfix give to a player: {given}");
    check_eq!(
        "defense/combatfix",
        given.trim(),
        "30 30",
        "items move into a character-less player's inventory: {given}"
    );

    // 2b. A gun is equipped in a role only with its ammo in hand: a rocket launcher whose rockets stayed in a chest stays in the pack.
    let guns = |ammo: u32| {
        format!(
            "local e={E} e.clear_items_inside() local m=e.get_main_inventory() m.insert{{name='rocket-launcher',count=1}} m.insert{{name='submachine-gun',count=1}} m.insert{{name='piercing-rounds-magazine',count=50}} {} \
             mod('kit').fill_guns(storage.engineers[0], e, {{ammo=50}}) local g=e.get_inventory(defines.inventory.character_guns) local o={{}} for i=1,#g do if g[i].valid_for_read then o[#o+1]=g[i].name end end table.sort(o) rcon.print(table.concat(o,','))",
            if ammo > 0 {
                format!("m.insert{{name='rocket',count={ammo}}}")
            } else {
                String::new()
            }
        )
    };
    let without = modl(server, &guns(0)).await?;
    let with = modl(server, &guns(20)).await?;
    println!("combatfix guns without/with rockets: {without} / {with}");
    check!(
        "defense/combatfix",
        !without.contains("rocket-launcher") && with.contains("rocket-launcher"),
        "the rocket launcher is equipped only with rockets in hand: {without} / {with}"
    );
    // 2c. Held ammo goes into the gun: poor ammo left in the slot (5 darts) makes way for better held ammo; an area gun's ammo kept out next to
    // our buildings is said, not "no ammo".
    let swapped = modl(server, "local e=storage.engineers[0].entity e.clear_items_inside() e.teleport({0,0}) local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) g[1].set_stack{name='submachine-gun'} a[1].set_stack{name='firearm-magazine',count=5} e.get_main_inventory().insert{name='piercing-rounds-magazine',count=50} mod('kit').fill_guns(storage.engineers[0], e, {ammo=50}) rcon.print(a[1].name..' '..a[1].count)").await?;
    println!("combatfix slot ammo: {swapped}");
    check!(
        "defense/combatfix",
        swapped.starts_with("piercing-rounds-magazine"),
        "five poor rounds in the slot make way for the held better ammo: {swapped}"
    );
    let text = modl(server, "local e=storage.engineers[0].entity e.clear_items_inside() e.teleport({20.5,38.5}) local g=e.get_inventory(defines.inventory.character_guns) g[1].set_stack{name='rocket-launcher'} e.get_main_inventory().insert{name='explosive-rocket',count=20} mod('kit').fill_guns(storage.engineers[0], e, {ammo=50}) local a=e.get_inventory(defines.inventory.character_ammo) local slot='no launcher' for i=1,#g do if g[i].valid_for_read and g[i].name=='rocket-launcher' then slot=a[i].valid_for_read and a[i].name or 'empty' end end rcon.print(slot..' | '..table.concat(mod('defense').h.weapons_text(e),'; '))").await?;
    println!("combatfix unloaded area gun: {text}");
    check!(
        "defense/combatfix",
        text.starts_with("empty | ")
            && text.contains("explosive-rocket x20 held, kept out because your "),
        "an area gun isn't loaded next to our chests, and says why: {text}"
    );
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.teleport({{0,0}}) rcon.print(1)"
        ))
        .await?;

    // 2d. No flip-flop: with two ammos held and nobody to shoot, arm and the kit's fill (both run while idle) change a gun's ammo at most once.
    let flips = modl(server, "local r=storage.engineers[0] local e=r.entity e.clear_items_inside() e.teleport({0,0}) local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) g[1].set_stack{name='submachine-gun'} a[1].set_stack{name='firearm-magazine',count=40} local m=e.get_main_inventory() m.insert{name='piercing-rounds-magazine',count=100} m.insert{name='firearm-magazine',count=100} local last=a[1].name local n=0 for i=1,40 do mod('defense').arm(r,{surplus=true,quiet=true}) mod('kit').fill_guns(r,e,{ammo=40}) if a[1].valid_for_read and a[1].name~=last then n=n+1 last=a[1].name end end rcon.print(n..' '..last)").await?;
    println!("combatfix ammo changes over 40 idle passes: {flips}");
    let n: u32 = flips
        .split_whitespace()
        .next()
        .and_then(|x| x.parse().ok())
        .unwrap_or(99);
    check!(
        "defense/combatfix",
        n <= 1,
        "a gun's ammo changes at most once while idle: {flips}"
    );
    server
        .lua(&format!("local e={E} e.clear_items_inside() rcon.print(1)"))
        .await?;

    // 2e. After arm, what the new loadout replaced goes back to a chest: the old armor into the chest the better one came out of.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() e.teleport({{0,0}}) e.get_inventory(defines.inventory.character_armor)[1].set_stack{{name='light-armor'}} \
             e.get_main_inventory().insert{{name='pistol',count=1}} \
             s.find_entities_filtered{{position={{20.5,40.5}},radius=0.4,name='steel-chest'}}[1].insert{{name='heavy-armor',count=1}} rcon.print(1)"
        ))
        .await?;
    ping_at(server, 20.6, 40.9).await?;
    let done = feed.count("job_done");
    let armed = tool(&feed, "defense", json!({"action": "arm"})).await?;
    println!("combatfix arm replacing the armor: {armed}");
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the arm job", 240.0, |f| f.count("job_done") > done)
        .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    feed.until(server, "the put-back", 120.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let back = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} local n=0 for _,c in ipairs(s.find_entities_filtered{{position={{24,40.5}},radius=6,name='steel-chest'}}) do n=n+c.get_item_count('light-armor') end rcon.print(e.get_inventory(defines.inventory.character_armor)[1].name..' '..e.get_item_count('light-armor')..' '..n)"
        ))
        .await?;
    println!("combatfix armor worn / light-armor held / light-armor in the chests: {back}");
    check!(
        "defense/combatfix",
        back.trim() == "heavy-armor 0 1",
        "the better armor is worn and the old one went back to a chest: {back}"
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;

    // 3. The fetch is sized to the job: six nests and four worms of a late evolution, a pack of everything in the chests.
    server
        .lua("local s=game.surfaces[1] game.forces.enemy.set_evolution_factor(0.9, s) \
             for i=0,5 do s.create_entity{name='biter-spawner',position={60+i*6,0},force='enemy'} end \
             for i=0,3 do s.create_entity{name='behemoth-worm-turret',position={62+i*9,14},force='enemy'} end \
             local c=s.find_entities_filtered{position={20.5,40.5},radius=0.4,name='steel-chest'}[1] \
             c.insert{name='piercing-rounds-magazine',count=2000} c.insert{name='firearm-magazine',count=2000} c.insert{name='repair-pack',count=60} c.insert{name='grenade',count=100} c.insert{name='submachine-gun',count=1} rcon.print(1)")
        .await?;
    ping_at(server, 20.6, 40.9).await?;
    let sized = modj(server, "local r=storage.engineers[0] do local B=mod('base_supply') B.ready(r) for _=1,200 do if storage.base_supply then B.build_views(storage.base_supply) end end end local K=mod('kit') local at={x=80,y=0} local sz=mod('defense').job_sizer(r, at) local base=K.fetch_plan(r, {turrets=12,turret_ammo=10}) local big=K.fetch_plan(r, {turrets=12,turret_ammo=10,sizer=sz}) local function by(w) local o={} for _,x in ipairs(w) do o[x.item]=(o[x.item] or 0)+x.count end return o end rcon.print(helpers.table_to_json({base=by(base), sized=by(big), why=big.sized or {}, health=sz and sz.health, units=sz and sz.units}))").await?;
    println!("combatfix sized fetch: {sized}");
    let packs = |v: &Value| v["repair-pack"].as_f64().unwrap_or(0.0);
    let rounds = |v: &Value| {
        ["firearm-magazine", "piercing-rounds-magazine"]
            .iter()
            .map(|k| v[*k].as_f64().unwrap_or(0.0))
            .sum::<f64>()
    };
    check!(
        "defense/combatfix",
        sized["why"].as_array().is_some_and(|a| !a.is_empty())
            && sized["health"].as_f64().unwrap_or(0.0) > 5000.0,
        "the fetch says what it sized and why: {sized}"
    );
    check!(
        "defense/combatfix",
        packs(&sized["sized"]) > packs(&sized["base"])
            || rounds(&sized["sized"]) > rounds(&sized["base"]),
        "a big job fetches more than the fixed floors (repair packs {} -> {}, magazines {} -> {}): {sized}",
        packs(&sized["base"]),
        packs(&sized["sized"]),
        rounds(&sized["base"]),
        rounds(&sized["sized"])
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;

    // The repair packs are counted from the pack's real durability (LuaItemPrototype.get_durability), not a fallback: 3000 damage with the
    // margin of 1.5 over a pack of 300 is 15.
    let packs = modl(server, "local sz=mod('defense').job_sizer(storage.engineers[0], {x=80,y=0}) or mod('clear').sizer(storage.engineers[0], game.surfaces[1].find_entities_filtered{force='enemy'}) local n=sz.packs('repair-pack',2,3000) rcon.print(n..' '..tostring(sz.durability_unknown)..' '..prototypes.item['repair-pack'].get_durability())").await?;
    println!("combatfix repair packs from durability: {packs}");
    check_eq!(
        "defense/combatfix",
        packs.trim(),
        "15 nil 300",
        "the count comes from the real durability, not the fallback: {packs}"
    );
    // 3b. A worm that out-ranges the gun turret held (range 70 against 18): the fetch takes the turret that out-reaches it from the chests.
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.insert{{name='gun-turret',count=5}} \
             s.create_entity{{name='fixture-mother-worm',position={{80,40}},force='enemy'}} \
             s.find_entities_filtered{{position={{22.5,40.5}},radius=0.4,name='steel-chest'}}[1].insert{{name='long-gun-turret',count=10}} rcon.print(1)"
        ))
        .await?;
    ping_at(server, 20.6, 40.9).await?;
    let long = modj(server, "local r=storage.engineers[0] do local B=mod('base_supply') B.ready(r) for _=1,200 do if storage.base_supply then B.build_views(storage.base_supply) end end end local K=mod('kit') local sz=mod('defense').job_sizer(r, {x=80,y=40}) local w=K.fetch_plan(r, {turrets=12,turret_ammo=10,sizer=sz}) local o={} for _,x in ipairs(w) do if x.item:find('turret') then o[#o+1]=x.item end end rcon.print(helpers.table_to_json({turrets=o, why=w.sized or {}}))").await?;
    println!("combatfix out-ranging worm: {long}");
    check!(
        "defense/combatfix",
        long["turrets"]
            .as_array()
            .is_some_and(|a| a.iter().any(|t| t == "long-gun-turret")),
        "the turret that out-ranges the worm is fetched: {long}"
    );
    server.mod_lua("storage.pings[0]={} rcon.print(1)").await?;
    server.lua("for _,u in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do u.destroy() end rcon.print(1)").await?;

    // 3c. A way past a worm: the walk is taken round its reach by a waypoint, not refused.
    let via = modl(server, "local r=storage.engineers[0] local e=r.entity e.teleport({0,0}) local s=game.surfaces[1] local w=s.create_entity{name='big-worm-turret',position={50,3},force='enemy'} local v=mod('clear').detour_via(r, {}, {x=100,y=0}, false) local reach=math.max(w.prototype.attack_parameters.range,16)+2 if not v then rcon.print('none') else rcon.print(string.format('%.0f %.0f %.0f', v.x, v.y, (math.sqrt((v.x-50)^2+(v.y-3)^2)-reach))) end w.destroy()").await?;
    println!("combatfix detour round a worm: {via}");
    check!(
        "defense/combatfix",
        via.trim() != "none"
            && via
                .split_whitespace()
                .nth(2)
                .and_then(|x| x.parse::<f64>().ok())
                .is_some_and(|m| m >= 5.0),
        "a waypoint outside the worm's reach (plus a margin) takes the way round it: {via}"
    );

    // 4. A narrow-arc turret with diagonal directions faces a diagonal threat: the nearest of its 16 directions, not of the 4.
    let facing = modl(server, "local U=mod('util') local p=prototypes.entity['narrow-gun-turret'] rcon.print(U.direction_count(p)..' '..U.facing(p,10,-10)..' '..U.facing(p,10,-4)..' '..U.facing(prototypes.entity['gun-turret'],10,-8))").await?;
    println!("combatfix facing (count, NE, ENE-ish, a 4-way turret): {facing}");
    check_eq!(
        "defense/combatfix",
        facing.trim(),
        "16 2 3 4",
        "16 ways: northeast is 2, an east-north-east angle is 3; a 4-way turret turns to east (4): {facing}"
    );
    let fired = modl(server, "local s=game.surfaces[1] local U=mod('util') local P=prototypes.entity['narrow-gun-turret'] \
        local function try(at, dir) local t=s.create_entity{name='narrow-gun-turret',position=at,force='player',direction=dir} t.insert{name='firearm-magazine',count=10} \
          local u=s.create_entity{name='medium-biter',position={at[1]+10,at[2]-10},force='enemy'} u.disabled_by_script=true return t,u end \
        local face=U.facing(P, 10, -10) local a,ua=try({-60,-60}, face) local b,ub=try({-60,60}, defines.direction.north) \
        rcon.print(a.direction..' '..b.direction)").await?;
    println!("combatfix narrow turrets placed: {fired}");
    check_eq!(
        "defense/combatfix",
        fired.trim(),
        "2 0",
        "the narrow turret stands facing northeast, the control north: {fired}"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    server
        .until("the narrow turret's shots", 90.0, async || {
            let r = server
                .lua("local s=game.surfaces[1] local a=s.find_entities_filtered{position={-50,-70},radius=2,name='medium-biter'}[1] local b=s.find_entities_filtered{position={-50,50},radius=2,name='medium-biter'}[1] rcon.print((a and a.health or 0)..' '..(b and b.health or 0))")
                .await?;
            let h: Vec<f64> = r.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            Ok((h.len() == 2 && h[0] < 75.0).then_some(h))
        })
        .await
        .map(|h| println!("combatfix biter health (facing the threat, control): {h:?}"))?;
    let control = server
        .lua("local b=game.surfaces[1].find_entities_filtered{position={-50,50},radius=2,name='medium-biter'}[1] rcon.print(b and b.health or 0)")
        .await?;
    check!(
        "defense/combatfix",
        number(&control) >= 74.0,
        "the turret facing north does not shoot the northeast threat outside its arc (health {control})"
    );
    Ok(())
}
