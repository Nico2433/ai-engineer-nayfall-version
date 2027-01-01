//! Capsule robots, blasts, gun sets, layouts and ammo.
use super::*;

/// Item 1: the kit fetches the best construction robot by what it does (not the first by name), as many as the roboports keep, and the
/// roboport that keeps most; repair packs come with them.
pub(super) async fn c79_robots(server: &Server) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] \
             e.get_inventory(defines.inventory.character_armor).insert{{name='modular-armor'}} \
             local c=s.create_entity{{name='steel-chest',position={{20.5,0.5}},force='player'}} \
             for _,i in ipairs({{{{'aaa-slow-construction-robot',50}},{{'zzz-fast-construction-robot',50}},{{'personal-roboport-equipment',1}},{{'c79-big-roboport-equipment',1}}, \
             {{'solar-panel-equipment',6}},{{'battery-equipment',2}},{{'repair-pack',30}},{{'submachine-gun',1}},{{'firearm-magazine',100}}}}) do c.insert{{name=i[1],count=i[2]}} end \
             mod('memory').designate(r, c, 'kit') rcon.print(1)"
        ))
        .await?;
    let plan = modj(
        server,
        "local r=storage.engineers[0] do local B=mod('base_supply') B.ready(r) for _=1,200 do if storage.base_supply then B.build_views(storage.base_supply) end end end local w=mod('kit').fetch_plan(r) local o={} for _,x in ipairs(w) do o[x.item]=(o[x.item] or 0)+x.count end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    println!("c79 robots, the fetch: {plan}");
    check!(
        "defense/c79-robots",
        plan["zzz-fast-construction-robot"].as_i64().unwrap_or(0) >= 40,
        "the robot that does most, as many as the roboport keeps: {plan}"
    );
    check!(
        "defense/c79-robots",
        plan.get("aaa-slow-construction-robot").is_none(),
        "not the first robot by name: {plan}"
    );
    check!(
        "defense/c79-robots",
        plan.get("c79-big-roboport-equipment").is_some()
            && plan.get("personal-roboport-equipment").is_none(),
        "the roboport that keeps the most robots: {plan}"
    );
    check!(
        "defense/c79-robots",
        plan["repair-pack"].as_i64().unwrap_or(0) >= 3,
        "repair packs come with the robots: {plan}"
    );
    // Holding the weak robots doesn't make them the kit's choice either.
    server
        .mod_lua(&format!(
            "local e={E} e.insert{{name='aaa-slow-construction-robot',count=5}} rcon.print(1)"
        ))
        .await?;
    let kit = modl(
        server,
        "local r=storage.engineers[0] local k=mod('kit').summary(r) local t={} for _,x in ipairs(k.missing or {}) do t[#t+1]=x end rcon.print(table.concat(t,';'))",
    )
    .await?;
    println!("c79 robots, missing: {kit}");
    check!(
        "defense/c79-robots",
        !kit.contains("aaa-slow-construction-robot"),
        "what is held doesn't beat what is better: {kit}"
    );
    Ok(())
}

/// Item 2: area ammo whose blast doesn't fit where the turret stands is never chosen, kept, or loaded: a standing rocket turret with the
/// huge ammo loaded gets it taken out and the small one put in.
pub(super) async fn c79_blast(server: &Server, _feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    let room = modl(
        server,
        "local A=mod('arms') local p=prototypes.entity['c79-rocket-turret'] \
         local own=A.blast_room(p) local near=A.blast_room(p,{x=0,y=0},{{x=10,y=0,r=0.7}}) local band=A.blast_room(p,{x=0,y=0},{{x=40,y=0,r=0.7}}) \
         local plain=A.blast_room(prototypes.entity['gun-turret']) \
         rcon.print(string.format('%.1f %.1f %.1f %.1f %.1f %.1f', own, near, band, plain, mod('threat').blast('c79-small-blast'), mod('threat').blast('c79-huge-blast')))",
    )
    .await?;
    println!("c79 blast room: {room}");
    let v: Vec<f64> = room
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    check!(
        "defense/c79-blast",
        v.len() == 6
            && v[0] > 28.0
            && (v[1] - 19.3).abs() < 0.1
            && v[2] == 0.0
            && v[3] < 1.0
            && v[4] >= 3.0
            && v[5] >= 20.0,
        "the room is the dead zone's edge, less a neighbour inside it, nothing with one in the firing band, little for a plain turret: {room}"
    );
    // The choice: both held, the huge one does five times the damage and wins while its blast (and the margin) fits, never where it doesn't.
    let pick = modl(
        server,
        "local A=mod('arms') local T=mod('threat') local p=prototypes.entity['c79-rocket-turret'] local e=storage.engineers[0].entity \
         local bs,bh=T.blast('c79-small-blast')+A.BLAST_MARGIN,T.blast('c79-huge-blast')+A.BLAST_MARGIN \
         local function pick(room) return tostring((A.pick{cats=A.categories(p.attack_parameters),holder={get_item_count=function() return 100 end},force=e.force,ap=p.attack_parameters,enemies={},turret=p.name,room=room})) end \
         rcon.print(pick(bs-0.1)..' '..pick(bs)..' '..pick(bh-0.1)..' '..pick(bh))",
    )
    .await?;
    println!("c79 blast pick: {pick}");
    let picks: Vec<&str> = pick.split_whitespace().collect();
    check!(
        "defense/c79-blast",
        picks
            == [
                "nil",
                "c79-small-blast",
                "c79-small-blast",
                "c79-huge-blast"
            ],
        "no ammo fits below the small blast and the margin, only the small one below the huge one's, the huge one (five times the damage) once it fits: {pick}"
    );
    // A standing rocket turret, 14 tiles from another one and a wall: loaded with the huge ammo, the upkeep takes it out and loads the small.
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() \
             local t=s.create_entity{{name='c79-rocket-turret',position={{0,20}},force='player'}} local n=s.create_entity{{name='c79-rocket-turret',position={{14,20}},force='player'}} \
             t.insert{{name='c79-huge-blast',count=12}} n.insert{{name='c79-small-blast',count=12}} r.built=r.built or {{}} r.built[t.unit_number]=t r.built[n.unit_number]=n \
             e.insert{{name='c79-small-blast',count=100}} e.insert{{name='c79-huge-blast',count=100}} r.defense=r.defense or {{}} r.defense.next_upkeep=0 storage.c79_t=t rcon.print(1)"
        ))
        .await?;
    server
        .until("the huge ammo out of the turret", 60.0, async || {
            let loaded = server
                .mod_lua("local t=storage.c79_t local i=t.get_inventory(defines.inventory.turret_ammo) rcon.print(i[1].valid_for_read and i[1].name or '-')")
                .await?;
            Ok((loaded.trim() == "c79-small-blast").then_some(()))
        })
        .await?;
    Ok(())
}

/// Items 3 and 4: the turrets of a fortification cover [0, the longest reach]: a gun turret in front, the rocket turret (a dead zone of 30)
/// behind it, loaded with the small blast; the artillery's real ranges decide whether the long reach is needed.
pub(super) async fn c79_set(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='gun-turret',count=3}} e.insert{{name='c79-rocket-turret',count=3}} \
             e.insert{{name='firearm-magazine',count=200}} e.insert{{name='c79-small-blast',count=100}} e.insert{{name='c79-huge-blast',count=100}} \
             e.insert{{name='submachine-gun'}} rcon.print(1)"
        ))
        .await?;
    let set = modj(
        server,
        "local r=storage.engineers[0] local e=r.entity local A=mod('arms') local set,_,gap=A.turret_set(e.force,function(n) return e.get_item_count(n) end,e,{x=0,y=0},{enemies={}}) \
         local o={} for _,x in ipairs(set) do o[#o+1]={item=x.item,role=x.role,min=x.min,range=x.range} end rcon.print(helpers.table_to_json({set=o,gap=gap or false}))",
    )
    .await?;
    println!("c79 set: {set}");
    let roles: Vec<String> = set["set"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|x| {
            format!(
                "{}={}",
                x["item"].as_str().unwrap_or(""),
                x["role"].as_str().unwrap_or("")
            )
        })
        .collect();
    check!(
        "defense/c79-set",
        roles.len() == 2
            && roles.iter().any(|r| r.ends_with("=inner"))
            && roles.iter().any(|r| r == "c79-rocket-turret=outer"),
        "an inner turret with no dead zone and the rocket turret as the outer one: {roles:?}"
    );
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 12, "turrets": 6, "walls": false, "layout": "ring"}),
    )
    .await?;
    println!("c79 fortify: {}", fort["coverage"]);
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let placed = modj(
        server,
        "local o={} for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do o[#o+1]={n=t.name,d=math.sqrt(t.position.x^2+t.position.y^2),ammo=t.get_inventory(defines.inventory.turret_ammo)[1].valid_for_read and t.get_inventory(defines.inventory.turret_ammo)[1].name or '-'} end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let list = placed.as_array().cloned().unwrap_or_default();
    println!("c79 placed: {placed}");
    let rockets: Vec<&Value> = list
        .iter()
        .filter(|t| t["n"] == "c79-rocket-turret")
        .collect();
    let guns: Vec<&Value> = list
        .iter()
        .filter(|t| t["n"] != "c79-rocket-turret")
        .collect();
    check!(
        "defense/c79-set",
        !rockets.is_empty() && !guns.is_empty(),
        "both roles stand: {placed}"
    );
    check!(
        "defense/c79-set",
        rockets
            .iter()
            .all(|t| t["d"].as_f64().unwrap_or(99.0) < 10.0)
            && guns
                .iter()
                .all(|t| (t["d"].as_f64().unwrap_or(0.0) - 12.0).abs() <= 1.6),
        "the ones with a dead zone behind (inside the ring), the others on it: {placed}"
    );
    check!(
        "defense/c79-set",
        rockets.iter().all(|t| t["ammo"] == "c79-small-blast"),
        "the rocket turrets load the ammo whose blast fits, never the huge one: {placed}"
    );
    // The artillery's automatic range covers the outer band: no long turret is added. In manual mode it doesn't, whatever its manual range.
    for (mode, expect_rocket) in [("auto", false), ("manual", true)] {
        tidy(server).await?;
        server
            .lua(&format!(
                "local e={E} local s=game.surfaces[1] e.clear_items_inside() e.insert{{name='gun-turret',count=3}} e.insert{{name='c79-rocket-turret',count=3}} \
                 e.insert{{name='firearm-magazine',count=200}} e.insert{{name='c79-small-blast',count=100}} e.insert{{name='submachine-gun'}} \
                 local a=s.create_entity{{name='artillery-turret',position={{0,-95}},force='player'}} a.insert{{name='artillery-shell',count=5}} a.artillery_auto_targeting={} rcon.print(1)",
                mode == "auto"
            ))
            .await?;
        let done = feed.count("job_done");
        let fort = tool(
            feed,
            "fortify",
            json!({"x": 0, "y": 0, "radius": 12, "turrets": 4, "walls": false, "layout": "ring"}),
        )
        .await?;
        println!(
            "c79 fortify with {mode} artillery: {} {}",
            fort["coverage"], fort["artillery"]
        );
        feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
            .await?;
        let n = num(
            server,
            "rcon.print(game.surfaces[1].count_entities_filtered{name='c79-rocket-turret',force='player'})",
        )
        .await?;
        check!(
            "defense/c79-set",
            (n > 0.0) == expect_rocket,
            "with the artillery in {mode} mode the long-range turret is {}: {n} stand ({})",
            if expect_rocket { "added" } else { "left out" },
            fort["artillery"]
        );
        let a = &fort["artillery"][0];
        check!(
            "defense/c79-set",
            a["auto_range"].as_i64().unwrap_or(0) > 0
                && a["manual_range"].as_i64().unwrap_or(0) >= a["auto_range"].as_i64().unwrap_or(0)
                && a["mode"] == mode,
            "the result gives the artillery's own ranges and its mode: {}",
            fort["artillery"]
        );
    }
    Ok(())
}

/// Items 5 and 6: the wall closes all the way round (a gap only for a gate that can't be had), and the shape follows the ground and
/// the asked layout: a square on its perimeter, a line across the threat's way, a line chosen by itself when water closes the back.
pub(super) async fn c79_layout(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    // 1. A ring with plenty of walls: every direction has a wall, none of the tiles stands inside the turrets' ring.
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='gun-turret',count=4}} e.insert{{name='firearm-magazine',count=200}} e.insert{{name='stone-wall',count=200}} e.insert{{name='submachine-gun'}} rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 4, "walls": true}),
    )
    .await?;
    println!("c79 ring: {} {}", fort["layout"], fort["walls"]);
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let geo = modj(
        server,
        "local o={} for _,w in ipairs(game.surfaces[1].find_entities_filtered{type='wall',force='player'}) do o[#o+1]={x=w.position.x,y=w.position.y} end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let walls = geo.as_array().cloned().unwrap_or_default();
    let mut gaps = 0;
    for deg in 0..72 {
        let a = (deg as f64) * 5.0f64.to_radians();
        let has = walls.iter().any(|w| {
            let (x, y) = (
                w["x"].as_f64().unwrap_or(0.0),
                w["y"].as_f64().unwrap_or(0.0),
            );
            let wa = y.atan2(x);
            let diff = ((wa - a + std::f64::consts::PI).rem_euclid(2.0 * std::f64::consts::PI))
                - std::f64::consts::PI;
            diff.abs() < 4.0f64.to_radians()
        });
        if !has {
            gaps += 1;
        }
    }
    println!(
        "c79 ring walls: {} tiles, {gaps} of 72 directions without a wall",
        walls.len()
    );
    check!(
        "defense/c79-wall",
        walls.len() >= 60 && gaps <= 2,
        "the wall closes all the way round (only the gate's tile may be open): {} walls, {gaps} directions open",
        walls.len()
    );
    check!(
        "defense/c79-wall",
        fort["walls"]["closes"] == "all the way round" && fort["layout"]["shape"] == "ring",
        "the result says it: {} {}",
        fort["walls"],
        fort["layout"]
    );

    // 2. A square: the turrets on the perimeter of half-side 10, the walls on the one 3 tiles out.
    tidy(server).await?;
    server
        .lua(&format!(
            "local e={E} e.clear_items_inside() e.insert{{name='gun-turret',count=4}} e.insert{{name='firearm-magazine',count=200}} e.insert{{name='stone-wall',count=200}} e.insert{{name='submachine-gun'}} rcon.print(1)"
        ))
        .await?;
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 10, "turrets": 4, "walls": true, "layout": "square"}),
    )
    .await?;
    println!("c79 square: {}", fort["layout"]);
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let sq = modj(
        server,
        "local o={t={},w={}} for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do o.t[#o.t+1]=math.max(math.abs(t.position.x),math.abs(t.position.y)) end \
         for _,w in ipairs(game.surfaces[1].find_entities_filtered{type='wall',force='player'}) do o.w[#o.w+1]=math.max(math.abs(w.position.x),math.abs(w.position.y)) end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let ok_t = each(list(&sq["t"]), |d| {
        (d.as_f64().unwrap_or(0.0) - 10.0).abs() <= 1.6
    });
    let ok_w = each(list(&sq["w"]), |d| {
        (d.as_f64().unwrap_or(0.0) - 13.0).abs() <= 1.0
    });
    check!(
        "defense/c79-layout",
        ok_t && ok_w
            && fort["layout"]["shape"] == "square"
            && sq["w"].as_array().map_or(0, |a| a.len()) >= 50,
        "a square: turrets on its perimeter, walls 3 tiles outside: {sq}"
    );

    // 3. Water on the back of a known threat: the shape is chosen by itself, a line across the way.
    tidy(server).await?;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} e.clear_items_inside() local t={{}} for x=-40,-6 do for y=-40,40 do t[#t+1]={{name='water',position={{x,y}}}} end end s.set_tiles(t) \
             e.insert{{name='gun-turret',count=4}} e.insert{{name='firearm-magazine',count=200}} e.insert{{name='stone-wall',count=100}} e.insert{{name='submachine-gun'}} rcon.print(1)"
        ))
        .await?;
    server
        .mod_lua("local r=storage.engineers[0] r.defense=r.defense or {} r.defense.last={position={x=60,y=0},tick=game.tick,what='medium-biter'} rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 4, "walls": true}),
    )
    .await?;
    println!("c79 line: {} {}", fort["layout"], fort["turrets"]["spots"]);
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let ys = modj(
        server,
        "local o={} for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do o[#o+1]={x=t.position.x,y=t.position.y} end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let pts = ys.as_array().cloned().unwrap_or_default();
    let xs: Vec<f64> = pts.iter().filter_map(|p| p["x"].as_f64()).collect();
    let spread_y = pts
        .iter()
        .filter_map(|p| p["y"].as_f64())
        .fold((99.0f64, -99.0f64), |a, y| (a.0.min(y), a.1.max(y)));
    check!(
        "defense/c79-layout",
        fort["layout"]["shape"] == "line"
            && xs.iter().all(|x| (x - 8.0).abs() <= 1.6)
            && spread_y.1 - spread_y.0 >= 8.0,
        "water behind, the threat east: a line across (x = 8, spread over y): {} {ys}",
        fort["layout"]
    );
    Ok(())
}

/// Item 7: a fortify takes the turrets' ammo from the kit chest when the pack has none, loads each for the wave that attacked (not the
/// floor), and a fight tops up the engineer's guns and the turrets within its reach from the pack.
/// The same with the behemoths by the chest: nothing goes there, the job's end says the turrets stand empty and why, and they are
/// loaded once the way is free. `production`: the chest is no kit chest but one of the force's, its production open to it.
async fn barred(server: &Server, feed: &mut Feed, production: bool) -> R<()> {
    let case = "defense/c79-ammo";
    tidy(server).await?;
    let (chest, role) = if production {
        (
            "storage-chest",
            "storage.base_supply,storage.find_index,storage.standing=nil,nil,nil settings.global['ai-engineer-use-force-production']={value=true}",
        )
    } else {
        ("steel-chest", "mod('memory').designate(r, c, 'kit')")
    };
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.insert{{name='gun-turret',count=4}} e.insert{{name='submachine-gun'}} \
             local c=s.create_entity{{name='{chest}',position={{60.5,0.5}},force='player'}} c.destructible=false s.request_to_generate_chunks({{64,0}},2) s.force_generate_chunk_requests() game.forces.player.chart(s,{{{{-64,-64}},{{96,64}}}}) c.insert{{name='firearm-magazine',count=400}} {role} \
             r.rests=nil r.defense=r.defense or {{}} r.defense.last={{position={{x=40,y=0}},tick=game.tick,what='medium-biter',attackers=80}} \
             for i=1,4 do s.create_entity{{name='behemoth-biter',position={{60+i,6}},force='enemy'}} end rcon.print(1)"
        ))
        .await?;
    base_read(server).await?;
    let done = feed.count("job_done");
    let answer = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 4, "walls": false}),
    )
    .await?;
    let first = answer.to_string();
    println!("c79 ammo, barred (production {production}), first answer: {first}");
    feed.until(server, "the barred fortify", 240.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let said = serde_json::to_string(&feed.events.last()).unwrap_or_default();
    // (They are alive: who comes within their sight is bitten. Watched for 20 s: how near it came, its health, what is left in the chest.)
    const AT: &str = "local s=game.surfaces[1] local e=storage.engineers[0].entity if not (e and e.valid) then rcon.print('0 0 0') return end local near=999 for _,b in pairs(s.find_entities_filtered{name='behemoth-biter'}) do near=math.min(near,((e.position.x-b.position.x)^2+(e.position.y-b.position.y)^2)^0.5) end rcon.print(math.floor(near)..' '..math.floor(e.health)..' '..s.find_entities_filtered{name={'steel-chest','storage-chest'}}[1].get_item_count())";
    let (mut nearest, mut health, mut left) = (999, 9999, String::new());
    for _ in 0..40 {
        let at = modl(server, AT).await?;
        let mut words = at.split_whitespace();
        nearest = nearest.min(words.next().and_then(|x| x.parse().ok()).unwrap_or(0));
        health = health.min(words.next().and_then(|x| x.parse().ok()).unwrap_or(0));
        left = words.next().unwrap_or("").to_string();
        wait_ticks(server, 30).await?;
    }
    const STARTS: &str = "local n=0 for _,l in ipairs(storage.job_log or {}) do if l:find(' start upkeep ') then n=n+1 end end rcon.print(n)";
    let starts = modl(server, STARTS).await?;
    println!(
        "c79 ammo, barred: nearest {nearest}, health {health}, in the chest {left}, upkeep set out {} times; {said}",
        starts.trim()
    );
    check!(
        case,
        health >= 250 && nearest >= 35 && left == "400",
        "nobody goes to the chest by itself while they stand there: {nearest} tiles, health {health}, {left} left"
    );
    check!(
        case,
        first.contains("stand empty")
            && first.contains("(60.5, 0.5)")
            && first.contains("behemoth-biter"),
        "the first answer says they will stand empty, where the rounds are and what stands there: {first}"
    );
    check!(
        case,
        said.contains("stand empty")
            && said.contains("(60.5, 0.5)")
            && said.contains("behemoth-biter"),
        "the end says they are empty and why: {said}"
    );
    server
        .lua("for _,b in pairs(game.surfaces[1].find_entities_filtered{name='behemoth-biter'}) do b.destroy() end game.speed=5 rcon.print(1)")
        .await?;
    const LOADED: &str = "local n=0 for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>10 then n=n+1 end end rcon.print(n)";
    server
        .until(
            &format!("{case}: loaded once the way is free"),
            60.0,
            async || Ok((modl(server, LOADED).await?.trim() == "4").then_some(())),
        )
        .await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    modl(
        server,
        "settings.global['ai-engineer-use-force-production']={value=false} rcon.print(1)",
    )
    .await?;
    Ok(())
}

/// Until the base about it is read.
async fn base_read(server: &Server) -> R<()> {
    server
        .until("the base read", 30.0, async || {
            let ready = "rcon.print(tostring(mod('supply').ready(storage.engineers[0])))";
            Ok((modl(server, ready).await?.trim() == "true").then_some(()))
        })
        .await
}

/// The rounds in a chest of the force's nobody gave it, its production open to it: they are fetched from there like any other.
async fn from_production(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/c79-ammo";
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.insert{{name='gun-turret',count=4}} e.insert{{name='submachine-gun'}} \
             storage.base_supply,storage.find_index,storage.standing=nil,nil,nil settings.global['ai-engineer-use-force-production']={{value=true}} \
             local c=s.create_entity{{name='storage-chest',position={{30.5,0.5}},force='player'}} c.insert{{name='firearm-magazine',count=400}} storage.from=c \
             r.defense=r.defense or {{}} r.defense.last=nil mod('supply').ready(r) rcon.print(1)"
        ))
        .await?;
    base_read(server).await?;
    let done = feed.count("job_done");
    let first = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 4, "walls": false}),
    )
    .await?;
    feed.until(server, "the fortify out of production", 240.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let end = modl(server, "local n=0 for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>0 then n=n+1 end end \
        rcon.print(n..' '..tostring(storage.from.get_item_count()<400)) settings.global['ai-engineer-use-force-production']={value=false} storage.from.destroy()").await?;
    println!("c79 ammo, out of production: {} ; {first}", end.trim());
    check_eq!(
        case,
        end.trim(),
        "4 true",
        "four loaded out of the force's chest"
    );
    Ok(())
}

pub(super) async fn c79_ammo(server: &Server, feed: &mut Feed) -> R<()> {
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.insert{{name='gun-turret',count=4}} e.insert{{name='submachine-gun'}} \
             local c=s.create_entity{{name='steel-chest',position={{30.5,0.5}},force='player'}} c.insert{{name='firearm-magazine',count=400}} mod('memory').designate(r, c, 'kit') \
             r.defense=r.defense or {{}} r.defense.last={{position={{x=40,y=0}},tick=game.tick,what='medium-biter',attackers=80}} rcon.print(1)"
        ))
        .await?;
    // Four behemoths stand near; 80 attackers came in the attack that sent it here.
    server
        .lua("local s=game.surfaces[1] for i=1,4 do local b=s.create_entity{name='behemoth-biter',position={-30-i,6},force='enemy'} b.disabled_by_script=true end rcon.print(1)")
        .await?;
    let done = feed.count("job_done");
    let fort = tool(
        feed,
        "fortify",
        json!({"x": 0, "y": 0, "radius": 8, "turrets": 4, "walls": false}),
    )
    .await?;
    println!("c79 ammo: {}", fort["turrets"]);
    check!(
        "defense/c79-ammo",
        fort["turrets"]["ammo_each"].as_i64().unwrap_or(0) > 10,
        "loaded for the wave that attacked (80 attackers of the kind near), not the floor of 10: {}",
        fort["turrets"]
    );
    feed.until(server, "the fortify", 240.0, |f| f.count("job_done") > done)
        .await?;
    let loaded = modj(
        server,
        "local o={} for _,t in ipairs(game.surfaces[1].find_entities_filtered{type='ammo-turret',force='player'}) do o[#o+1]=t.get_inventory(defines.inventory.turret_ammo).get_item_count() end rcon.print(helpers.table_to_json(o))",
    )
    .await?;
    let list: Vec<i64> = loaded
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_i64())
        .collect();
    println!("c79 ammo, loaded: {list:?}");
    check!(
        "defense/c79-ammo",
        list.len() == 4 && list.iter().all(|n| *n > 10),
        "the ammo came from the kit chest: every turret loaded well past the floor: {list:?}"
    );

    barred(server, feed, false).await?;
    barred(server, feed, true).await?;
    from_production(server, feed).await?;

    // The engineer's guns and the turrets in its reach, topped up from the pack in a fight.
    tidy(server).await?;
    server
        .mod_lua(&format!(
            "local e={E} local s=game.surfaces[1] local r=storage.engineers[0] e.clear_items_inside() e.insert{{name='submachine-gun'}} \
             e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=3}} e.insert{{name='firearm-magazine',count=300}} \
             local b=s.create_entity{{name='medium-biter',position={{20,0}},force='enemy'}} b.disabled_by_script=true \
             local t=s.create_entity{{name='gun-turret',position={{4,3}},force='player'}} t.insert{{name='firearm-magazine',count=1}} r.built=r.built or {{}} r.built[t.unit_number]=t storage.c79_t=t rcon.print(1)"
        ))
        .await?;
    let n: f64 = modl(
        server,
        &format!("mod('defense').guns_and_kit() rcon.print({E}.get_inventory(defines.inventory.character_ammo)[1].count)"),
    )
    .await?
    .trim()
    .parse()
    .unwrap_or(0.0);
    check!(
        "defense/c79-ammo",
        n >= 30.0,
        "enemies near: the gun's slot is topped up from the pack (3 -> {n})"
    );
    let topped = modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local t=storage.c79_t local H=mod('defense').h local ai=t.get_inventory(defines.inventory.turret_ammo) ai.clear() ai.insert{name='firearm-magazine',count=1} \
         local given=H.fight_topup(e,{{t=t,n=1,fill=25}}) local nm,hv=H.reload_ammo(e,t,1) rcon.print(given..' '..t.get_inventory(defines.inventory.turret_ammo).get_item_count()..' dbg '..tostring(nm)..' '..tostring(hv)..' reach='..e.reach_distance..' d='..math.floor(((e.position.x-t.position.x)^2+(e.position.y-t.position.y)^2)^0.5)..' hostile='..#mod('defense').hostile_near(t,35))",
    )
    .await?;
    println!("c79 ammo, turret in reach: {topped}");
    check!(
        "defense/c79-ammo",
        topped.trim().starts_with("1 ")
            && topped
                .trim()
                .split(' ')
                .nth(1)
                .and_then(|x| x.parse::<i64>().ok())
                .unwrap_or(0)
                >= 20,
        "a turret in reach, nearly dry in a fight, is loaded from the pack at once: {topped}"
    );
    Ok(())
}
