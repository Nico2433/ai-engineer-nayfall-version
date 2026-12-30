//! Scenes that play what was only read in the code (`.local/clean-030/arm-build-0-2.md`, step 0). They print what came out,
//! tab-separated after `read`, and fail only when a scene can't be made; the step that mends a fault makes its case assert.
use super::*;

pub(super) mod hand;

/// The foes at (0, 70) a table is read against; "nobody" has none.
const FOES: [(&str, &str, u32); 3] = [
    ("nobody", "", 0),
    ("small", "small-biter", 20),
    ("behemoth", "behemoth-biter", 5),
];

/// `reset`, the remembered toughest enemy forgotten, the foes placed and the place to arm for named (none for nobody).
async fn scene(server: &Server, feed: &mut Feed, (foe, name, count): (&str, &str, u32)) -> R<()> {
    reset(server, feed).await?;
    modl(server, "storage.arm_priority=nil rcon.print(1)").await?;
    if count > 0 {
        server
            .lua(&format!(
                "local s=game.surfaces[1] for i=0,{count}-1 do local p=assert(s.find_non_colliding_position('{name}',{{x=i%5*2-4,y=68+math.floor(i/5)*2}},20,0.5)) \
                 assert(s.create_entity{{name='{name}',position=p,force='enemy'}}) end rcon.print(1)"
            ))
            .await?;
        modl(
            server,
            "storage.engineers[0].defense.clear_target={x=0,y=70,tick=game.tick} rcon.print(1)",
        )
        .await?;
    }
    // (The scene is made only when the mod itself sees them where it arms for.)
    let seen = num(server, "rcon.print(game.surfaces[1].count_entities_filtered{force='enemy',type='unit',position={0,70},radius=60})")
    .await?;
    let read = modl(server, "local r=storage.engineers[0] local e=r.entity local n=0 for _,en in ipairs(mod('threat').enemies(e.surface,e.force,mod('defense').arm_target(r),150)) do n=n+en.weight end rcon.print(n)").await?;
    // (A mod pack's foes don't all live to be counted: there it is enough that some do.)
    let short = if modded().is_some() {
        count > 0 && (seen == 0.0 || read.trim() == "0")
    } else {
        seen != f64::from(count) || read.trim() != count.to_string()
    };
    if short {
        return Err(format!(
            "{foe}: {count} foes wanted, {seen} stand there, the mod sees {read}"
        ));
    }
    Ok(())
}

/// `{gun = {{name, count}, ...}}`: of every hand gun, two stacks of each kind of ammo it fires, plainest first.
async fn gun_ammo(server: &Server) -> R<Value> {
    modj(server, "local arms,proto=mod('arms'),mod('gun_proto') local out={} \
         for _,g in ipairs(arms.hand_guns()) do local cats=arms.categories(proto.attack(prototypes.item[g])) local list={} \
         for a,p in pairs(prototypes.get_item_filtered{{filter='type',type='ammo'}}) do if cats[p.ammo_category.name] and not p.hidden then list[#list+1]=a end end \
         table.sort(list,function(a,b) local x,y=arms.rank(a),arms.rank(b) if x~=y then return x<y end return a<b end) \
         local items={} for _,n in ipairs(list) do items[#items+1]={name=n,count=2*prototypes.item[n].stack_size} end \
         if items[1] then out[g]=items end end rcon.print(helpers.table_to_json(out))")
    .await
}

/// The items `{{name, count}, ...}` as a Lua list.
fn lua_list<'a>(items: impl IntoIterator<Item = (&'a str, u64)>) -> String {
    let each: Vec<String> = items
        .into_iter()
        .map(|(n, c)| format!("{{'{n}',{c}}}"))
        .collect();
    format!("{{{}}}", each.join(","))
}

/// `(name, count)` of `gun_ammo`'s list for one gun.
fn ammo_of(all: &Value, gun: &str) -> Vec<(String, u64)> {
    all[gun]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            (
                a["name"].as_str().unwrap_or("").to_string(),
                a["count"].as_u64().unwrap_or(0),
            )
        })
        .collect()
}

/// The hand guns of the base game and Space Age.
const BASE: [&str; 8] = [
    "combat-shotgun",
    "flamethrower",
    "pistol",
    "railgun",
    "rocket-launcher",
    "shotgun",
    "submachine-gun",
    "teslagun",
];

/// Every pair with a gun of `BASE` in it, then about 200 of the rest at a fixed step.
fn sample<'a>(pairs: Vec<(&'a String, &'a String)>) -> Vec<(&'a String, &'a String)> {
    let base = |g: &String| BASE.contains(&g.as_str());
    let (mut out, rest): (Vec<_>, Vec<_>) =
        pairs.into_iter().partition(|(a, b)| base(a) || base(b));
    let n = rest.len().min(200);
    out.extend((0..n).map(|i| rest[i * rest.len() / n]));
    out
}

/// For every ordered pair of hand guns, A in slot 1 and B in the pack: is the gun that lands in slot 1 the one called general?
async fn main_gun(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    let all = gun_ammo(server).await?;
    let guns: Vec<String> = all
        .as_object()
        .ok_or("armmain: no hand guns")?
        .keys()
        .cloned()
        .collect();
    println!("read\tarmmain\tguns\t{}\t{}", guns.len(), guns.join(","));
    let pairs: Vec<(&String, &String)> = guns
        .iter()
        .flat_map(|a| guns.iter().filter(move |b| *b != a).map(move |b| (a, b)))
        .collect();
    let total = pairs.len();
    // (The base's rows were the same against all three sets of foes: a mod pack is played against the first only, and sampled.)
    let (pairs, foes) = if modded().is_some() {
        (sample(pairs), &FOES[..1])
    } else {
        (pairs, &FOES[..])
    };
    println!("read\tarmmain\tpairs\t{}\tof\t{total}", pairs.len());
    let (mut rows, mut differ) = (0, 0);
    // (By what the answer calls the gun in slot 1.)
    let mut calls = std::collections::BTreeMap::<String, u32>::new();
    for &foe in foes {
        for &(a, b) in &pairs {
            scene(server, feed, foe).await?;
            let own = ammo_of(&all, a);
            let mut pack: Vec<(String, u64)> = own.clone();
            for x in ammo_of(&all, b) {
                if !pack.iter().any(|p| p.0 == x.0) {
                    pack.push(x);
                }
            }
            let pack = lua_list(pack.iter().map(|(n, c)| (n.as_str(), *c)));
            // (A in slot 1 with a stack of its plainest ammo loaded; B and the rest in the pack.)
            server
                    .lua(&format!(
                        "local e={E} assert(e.insert{{name='{a}'}}==1) assert(e.insert{{name='{ammo}',count={n}}}>0) \
                         local m=e.get_main_inventory() m.insert{{name='{b}'}} for _,i in ipairs({pack}) do m.insert{{name=i[1],count=i[2]}} end rcon.print(1)",
                        ammo = own[0].0,
                        n = own[0].1 / 2,
                    ))
                    .await?;
            let started = tool(feed, "defense", json!({"action": "arm"})).await?;
            if !started["fetching"].is_null() {
                idle(server, feed, "armmain").await?;
            }
            let got = modj(server, "local r=storage.engineers[0] local g=r.entity.get_inventory(defines.inventory.character_guns)[1] \
                     local plan=mod('gear').roles(r.entity,function(n) return r.entity.get_item_count(n) end,mod('defense').foes(r)) local gen=plan.general or plan.area \
                     local all,at=r.entity.get_inventory(defines.inventory.character_guns),'-' \
                     if gen then at='pack' for i=#all,1,-1 do if all[i].valid_for_read and all[i].name==gen.name then at=tostring(i) end end end \
                     rcon.print(helpers.table_to_json({slot=g.valid_for_read and g.name or 'none',planned=gen and gen.name or 'none',at=at,bulk=plan.general~=nil}))")
                    .await?;
            let slot = got["slot"].as_str().unwrap_or("none");
            let planned = got["planned"].as_str().unwrap_or("none");
            let said = started["equipped"]["roles"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["gun"] == got["slot"])
                .and_then(|r| r["role"].as_str())
                .unwrap_or("-");
            let verdict = if slot == planned { "same" } else { "differ" };
            rows += 1;
            differ += u32::from(slot != planned);
            if slot != planned {
                bad.push(format!(
                    "armmain {a} {b} {}: slot 1 holds {slot}, the plan's gun is {planned}",
                    foe.0
                ));
            }
            let told = started["note"]
                .as_str()
                .is_some_and(|n| n.contains("no gun for the bulk"));
            if got["bulk"] == json!(false) && planned != "none" && !told {
                bad.push(format!(
                    "armmain {a} {b} {}: no gun for the bulk, and the answer doesn't say so: {}",
                    foe.0, started["note"]
                ));
            }
            *calls.entry(said.to_string()).or_default() += 1;
            println!(
                "read\tarmmain\t{a}\t{b}\t{}\t{slot}\t{said}\t{planned}\t{verdict}\tgeneral in {}",
                foe.0,
                got["at"].as_str().unwrap_or("-")
            );
        }
    }
    println!("read\tarmmain\trows\t{rows}\tdiffer\t{differ}");
    for (role, n) in &calls {
        println!("read\tarmmain\tslot 1 called\t{role}\t{n}");
    }
    Ok(())
}

/// For every hand gun: is the ammo the plan fetches the ammo the hand loads? And the turrets' row.
async fn kind(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    let all = gun_ammo(server).await?;
    let guns: Vec<String> = all
        .as_object()
        .ok_or("armkind: no hand guns")?
        .keys()
        .cloned()
        .collect();
    let every = if modded().is_some() {
        guns.len().div_ceil(60).max(1)
    } else {
        1
    };
    println!(
        "read\tarmkind\tguns\t{}\tplayed\t{}",
        guns.len(),
        guns.len().div_ceil(every)
    );
    let (mut rows, mut differ) = (0, 0);
    for foe in FOES {
        for gun in guns.iter().step_by(every) {
            scene(server, feed, foe).await?;
            let ammo = ammo_of(&all, gun);
            let items = lua_list(
                std::iter::once((gun.as_str(), 1u64))
                    .chain(ammo.iter().map(|(n, c)| (n.as_str(), *c))),
            );
            chest(server, "lv", 10.5, 0.5, &items).await?;
            role(server, 10.5, 0.5, "kit").await?;
            let in_chest = num(
                server,
                "rcon.print(#storage.lv.get_inventory(defines.inventory.chest).get_contents())",
            )
            .await?;
            if (in_chest as usize) < ammo.len() + 1 {
                bad.push(format!(
                    "armkind {gun}: the chest holds {in_chest} kinds of {}",
                    ammo.len() + 1
                ));
            }
            let plan = modj(server, "local r=storage.engineers[0] do local B=mod('base_supply') B.ready(r) for _=1,200 do if storage.base_supply then B.build_views(storage.base_supply) end end end local p=mod('kit').fetch_plan(r) local kinds={} \
                 for _,w in ipairs(p) do if prototypes.item[w.item].type=='ammo' then kinds[#kinds+1]=w.item..' x'..w.count end end \
                 rcon.print(helpers.table_to_json({kinds=kinds,considered=p.guns_considered}))")
                .await?;
            // (All of the chest into the pack, the chest gone: an arming with nothing to fetch loads what it would.)
            modl(server, "local r=storage.engineers[0] local chest=game.surfaces[1].find_entities_filtered{name='steel-chest',position={10.5,0.5}}[1] local c=chest.get_inventory(defines.inventory.chest) local m=r.entity.get_main_inventory() \
                 for i=1,#c do if c[i].valid_for_read then m.insert(c[i]) end end chest.destroy() r.memory=nil r.built=nil storage.arm_priority=nil rcon.print(1)")
                .await?;
            let started = tool(feed, "defense", json!({"action": "arm"})).await?;
            if !started["fetching"].is_null() {
                idle(server, feed, "armkind").await?;
            }
            let loaded = modl(server, &format!(
                "local e=storage.engineers[0].entity local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
                 local out='none' for i=1,#g do if g[i].valid_for_read and g[i].name=='{gun}' then out=a[i].valid_for_read and a[i].name or 'unloaded' end end rcon.print(out)"
            ))
            .await?;
            let loaded = loaded.trim();
            let bomb = modl(server, &format!(
                "rcon.print(tostring(prototypes.item['{loaded}']~=nil and mod('threat').bomb('{loaded}')))"
            ))
            .await?;
            if bomb.trim() == "true" {
                bad.push(format!("armkind {gun} {}: loaded {loaded}, a bomb", foe.0));
            }
            let planned: Vec<String> = plan["kinds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|k| k.as_str().map(String::from))
                .collect();
            // (The first kind of the plan is the best: the next only makes up what it lacks. But a gun alone holds both roles and is fed
            // both, the bulk's first, and the hand loads its area ammo: there that one is meant.)
            let mut first = planned
                .first()
                .and_then(|k| k.split(" x").next())
                .unwrap_or("none")
                .to_string();
            for kind in &planned {
                let name = kind.split(" x").next().unwrap_or("none");
                let hits = modl(
                    server,
                    &format!("rcon.print(tostring(mod('threat').hits_area('{name}')))"),
                )
                .await?;
                if hits.trim() == "true" {
                    first = name.to_string();
                    break;
                }
            }
            // (A gun with nothing but a bomb: the plan fetches none and the hand leaves it unloaded.)
            let same = first == loaded || (first == "none" && loaded == "unloaded");
            rows += 1;
            differ += u32::from(!same);
            if !same {
                bad.push(format!(
                    "armkind {gun} {}: the plan fetches {first}, the hand loads {loaded}",
                    foe.0
                ));
            }
            println!(
                "read\tarmkind\t{gun}\t{}\t{}\t{loaded}\t{}",
                foe.0,
                if planned.is_empty() {
                    "none".to_string()
                } else {
                    planned.join(" + ")
                },
                if same { "same" } else { "differ" }
            );
            if !same {
                println!(
                    "read\tarmkind\tconsidered\t{gun}\t{}\t{}",
                    foe.0, plan["considered"]
                );
            }
        }
    }
    println!("read\tarmkind\trows\t{rows}\tdiffer\t{differ}");
    turret_kind(server, feed, bad).await
}

/// The kinds of bullets an arming holds for its turrets, and what of them it would give back when idle.
async fn turret_kind(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    let bullets = modj(server, "local arms,proto=mod('arms'),mod('gun_proto') local cats=arms.categories(proto.attack(prototypes.item['gun-turret'].place_result)) local out={} \
         for a,p in pairs(prototypes.get_item_filtered{{filter='type',type='ammo'}}) do if cats[p.ammo_category.name] and not p.hidden then out[#out+1]={name=a,count=2*p.stack_size} end end table.sort(out,function(a,b) return a.name<b.name end) \
         rcon.print(helpers.table_to_json(out))")
    .await?;
    let bullets: Vec<(String, u64)> = ammo_of(&json!({"t": bullets}), "t");
    let names: Vec<String> = bullets.iter().map(|b| format!("'{}'", b.0)).collect();
    let names = names.join(",");
    for foe in FOES {
        scene(server, feed, foe).await?;
        server
            .lua("assert(game.surfaces[1].create_entity{name='biter-spawner',position={0,70},force='enemy'}) rcon.print(1)")
            .await?;
        modl(
            server,
            "storage.engineers[0].defense.clear_target={x=0,y=70,tick=game.tick} rcon.print(1)",
        )
        .await?;
        let items = lua_list(
            std::iter::once(("gun-turret", 12u64))
                .chain(bullets.iter().map(|(n, c)| (n.as_str(), *c))),
        );
        chest(server, "lv", 10.5, 0.5, &items).await?;
        role(server, 10.5, 0.5, "kit").await?;
        let started = tool(feed, "defense", json!({"action": "arm"})).await?;
        idle(server, feed, "armkind turrets").await?;
        let got = modj(server, &format!(
            "local r=storage.engineers[0] local e=r.entity local held,back={{}},{{}} local names={{{names}}} \
             for _,n in ipairs(names) do local c=e.get_item_count(n) if c>0 then held[#held+1]={{n,c}} end end \
             for _,st in ipairs(mod('kit').hoard(r)) do for _,n in ipairs(names) do if st.item==n then back[#back+1]={{n,st.count}} end end end \
             rcon.print(helpers.table_to_json({{held=held,back=back,turrets=e.get_item_count('gun-turret')}}))"
        ))
        .await?;
        if got["turrets"].as_u64() == Some(0) {
            bad.push(format!(
                "armkind turrets {}: fetched no turret: {started}",
                foe.0
            ));
        }
        let pairs = |v: &Value| -> Vec<(String, u64)> {
            v.as_array()
                .into_iter()
                .flatten()
                .map(|p| {
                    (
                        p[0].as_str().unwrap_or("").to_string(),
                        p[1].as_u64().unwrap_or(0),
                    )
                })
                .collect()
        };
        let (held, back) = (pairs(&got["held"]), pairs(&got["back"]));
        let show = |v: &[(String, u64)]| -> String {
            if v.is_empty() {
                return "none".into();
            }
            let each: Vec<String> = v.iter().map(|(n, c)| format!("{n} x{c}")).collect();
            each.join(" + ")
        };
        // (Differs when a kind it holds would all go back: kept against another enemy than fetched for.)
        let gone = held
            .iter()
            .any(|h| back.iter().any(|b| b.0 == h.0 && b.1 >= h.1));
        println!(
            "read\tarmkind\tgun-turret\t{}\theld {}\tback {}\t{}",
            foe.0,
            show(&held),
            show(&back),
            if gone { "differ" } else { "same" }
        );
        if gone {
            bad.push(format!(
                "armkind turrets {}: a kind fetched would all go back",
                foe.0
            ));
        }
    }
    Ok(())
}

/// An order waits for a refuelling trip and "arm yourself" comes: what it says of the chests it never looked at.
async fn waits(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    chest(
        server,
        "lv",
        10.5,
        0.5,
        "{{'submachine-gun',1},{'firearm-magazine',200}}",
    )
    .await?;
    role(server, 10.5, 0.5, "kit").await?;
    let walk = tool(feed, "walk_to", json!({"x": 150, "y": 0})).await?;
    let held_order = modl(server, "local r=storage.engineers[0] local ok=r.job and r.job.kind if ok then mod('jobs').hold_order(r) end rcon.print(tostring(ok))").await?;
    if held_order.trim() == "nil" {
        bad.push(format!("armwaits: no walk to set aside: {walk}"));
        return Ok(());
    }
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    let after = stock(server).await?;
    println!(
        "read\tarmwaits\tchests_looked_at {}\tfetching {}\tmine {}\tchest {}",
        answer["chests_looked_at"], answer["fetching"], after["mine"], after["chest"]
    );
    if !answer["chests_looked_at"].is_null()
        || !answer["not_fetched"]
            .as_str()
            .is_some_and(|s| s.contains("waits while I refuel"))
    {
        bad.push(format!("armwaits: {answer}"));
    }
    modl(
        server,
        "mod('jobs').take_back(storage.engineers[0]) rcon.print(1)",
    )
    .await?;
    feed.game.tool("stop", json!({})).await?;
    Ok(())
}

/// What is in the three gun slots, as `gun(ammo)`.
const SLOTS: &str = "local e=storage.engineers[0].entity local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
    local out={} for i=1,#g do out[i]=g[i].valid_for_read and (g[i].name..'('..(a[i].valid_for_read and a[i].name or 'empty')..')') or 'empty' end rcon.print(table.concat(out,' '))";

/// `fortify urgent` with a launcher and turrets in the pack: the launcher is in a slot and loaded when the tool answers.
async fn urgent(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    give(server, "{{'submachine-gun',1},{'firearm-magazine',100}}").await?;
    server
        .lua(&format!(
            "local m={E}.get_main_inventory() for _,i in ipairs({{{{'rocket-launcher',1}},{{'rocket',20}},{{'gun-turret',4}},{{'firearm-magazine',200}}}}) do \
             assert(m.insert{{name=i[1],count=i[2]}}==i[2]) end rcon.print(1)"
        ))
        .await?;
    let answer = tool(feed, "fortify", json!({"x": 20, "y": 0, "urgent": true})).await?;
    let slots = modl(server, SLOTS).await?;
    println!(
        "read\tarmurgent\tslots {}\tarmed {}\tarm_missing {}",
        slots.trim(),
        answer["armed"],
        answer["arm_missing"]
    );
    if !slots.contains("rocket-launcher(rocket)") {
        bad.push(format!("armurgent: {}", slots.trim()));
    }
    feed.game.tool("stop", json!({})).await?;
    Ok(())
}

/// No gun, the parts for one in the pack, the kit off: where the made gun ends up.
async fn made(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    give(server, "{{'iron-plate',80},{'copper-plate',5}}").await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    let empty = server
        .until("armmade: the craft done", 60.0, async || {
            let n = num(server, &format!("rcon.print({E}.crafting_queue_size)")).await?;
            Ok((n == 0.0).then_some(()))
        })
        .await;
    wait_ticks(server, 600).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let slots = modl(server, SLOTS).await?;
    let packed = num(
        server,
        &format!("rcon.print({E}.get_main_inventory().get_item_count('submachine-gun'))"),
    )
    .await?;
    println!(
        "read\tarmmade\tnote {}\tqueue_empty {}\tslots {}\tgun_in_pack {packed}",
        answer["note"],
        empty.is_ok(),
        slots.trim()
    );
    if !slots.contains("submachine-gun(firearm-magazine)") {
        bad.push(format!("armmade: {} | {}", slots.trim(), answer["note"]));
    }
    Ok(())
}

/// Two tanks, one grid's worth of pieces, none named: what arming does with them, and then a clear.
async fn two(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    server
        .lua("local s=game.surfaces[1] for k,y in pairs{lv_t1=-3.5,lv_t2=3.5} do local t=assert(s.create_entity{name='tank',position={4,y},force='player'}) \
              t.insert{name='solid-fuel',count=50} t.insert{name='cannon-shell',count=50} t.insert{name='firearm-magazine',count=100} storage[k]=t end rcon.print(1)")
        .await?;
    let grid = num(
        server,
        "rcon.print(storage.lv_t1.grid and storage.lv_t1.grid.width or 0)",
    )
    .await?;
    if grid == 0.0 {
        bad.push("armtwo: the tank has no grid".to_string());
        return Ok(());
    }
    server
        .lua(&format!(
            "local m={E}.get_main_inventory() for _,i in ipairs({{{{'fission-reactor-equipment',1}},{{'energy-shield-mk2-equipment',2}},\
             {{'battery-mk2-equipment',1}},{{'personal-laser-defense-equipment',1}}}}) do assert(m.insert{{name=i[1],count=i[2]}}==i[2]) end rcon.print(1)"
        ))
        .await?;
    let grids = "rcon.print(#storage.lv_t1.grid.equipment..' and '..#storage.lv_t2.grid.equipment)";
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    idle(server, feed, "armtwo arm").await?;
    let after_arm = server.lua(grids).await?;
    println!(
        "read\tarmtwo\tarm\tgrid pieces {}\tanswer {answer}",
        after_arm.trim()
    );
    server
        .lua("assert(game.surfaces[1].create_entity{name='biter-spawner',position={0,90},force='enemy'}) rcon.print(1)")
        .await?;
    let cleared = feed.game.tool("clear", json!({"x": 0, "y": 90})).await?;
    server.lua("game.speed=3 rcon.print(1)").await?;
    // (The handles are the scenario's: the mod is asked for the unit number.)
    let first = num(server, "rcon.print(storage.lv_t1.unit_number)").await?;
    let sat = server
        .until("armtwo: in a tank", 60.0, async || {
            let n = modl(
                server,
                "local v=storage.engineers[0].entity.vehicle rcon.print(v and v.unit_number or 0)",
            )
            .await?;
            let n: f64 = n.trim().parse().map_err(|e| format!("armtwo: {e}: {n}"))?;
            Ok((n > 0.0).then_some(if n == first {
                "the first tank"
            } else {
                "the second tank"
            }))
        })
        .await;
    let after = server.lua(grids).await?;
    println!(
        "read\tarmtwo\tclear\tin {}\tgrid pieces {}\tok {}\tanswer {}",
        sat.unwrap_or("none"),
        after.trim(),
        cleared.ok,
        if cleared.ok {
            cleared.result.to_string()
        } else {
            cleared.error
        }
    );
    server.lua("game.speed=1 rcon.print(1)").await?;
    feed.game.tool("stop", json!({})).await?;
    server
        .lua("for _,k in ipairs({'lv_t1','lv_t2'}) do if storage[k].valid then storage[k].set_driver(nil) storage[k].destroy() end end rcon.print(1)")
        .await?;
    Ok(())
}

/// The kit on and nothing to do, a gun, ammo and armor 20 tiles away: two minutes later.
async fn alone(server: &Server, feed: &mut Feed) -> R<()> {
    reset(server, feed).await?;
    chest(
        server,
        "lv",
        20.5,
        0.5,
        "{{'submachine-gun',1},{'firearm-magazine',200},{'heavy-armor',1}}",
    )
    .await?;
    role(server, 20.5, 0.5, "kit").await?;
    set_kit(server, true).await?;
    server.lua("game.speed=10 rcon.print(1)").await?;
    wait_ticks(server, 2 * 3600).await?;
    set_kit(server, false).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let after = stock(server).await?;
    let worn = modl(server, "local a=storage.engineers[0].entity.get_inventory(defines.inventory.character_armor)[1] rcon.print(a.valid_for_read and a.name or 'none')").await?;
    println!(
        "read\tarmalone\tmine {}\tworn {}\tchest {}",
        after["mine"],
        worn.trim(),
        after["chest"]
    );
    Ok(())
}

/// The eleven scenes, run with the other cases of `armlevels`.
pub(super) async fn scenes(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    if wanted("armwaits") {
        waits(server, feed, bad).await?;
    }
    if wanted("armurgent") {
        urgent(server, feed, bad).await?;
    }
    if wanted("armheld") {
        hand::held(server, feed, bad).await?;
    }
    if wanted("armfull") {
        hand::full(server, feed, bad).await?;
    }
    if wanted("armrole") {
        hand::said_roles(server, feed, bad).await?;
    }
    if wanted("armpays") {
        hand::pays(server, feed, bad).await?;
    }
    if wanted("armstray") {
        hand::stray(server, feed, bad).await?;
    }
    if wanted("kitmade") {
        hand::made_once(server, feed, bad).await?;
    }
    if wanted("armmade") {
        made(server, feed, bad).await?;
    }
    if wanted("armparts") {
        hand::parts(server, feed, bad).await?;
    }
    if wanted("armtwo") {
        two(server, feed, bad).await?;
    }
    if wanted("armalone") {
        alone(server, feed).await?;
    }
    Ok(())
}

/// The owner's three guns (arm-build-3, section 1), the anti-materiel rifle in slot 1, four grades of rounds, three sets of foes: the
/// rifle, a support gun, leaves the first slot and is the priority gun, and a second arming moves nothing.
async fn support(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    const SNIPER: &str = "kr-anti-materiel-rifle";
    const HELD: &str = "local r=storage.engineers[0] local out={} for _,k in ipairs({'character_guns','character_ammo'}) do local i=r.entity.get_inventory(defines.inventory[k]) \
         local t={} for n=1,#i do t[n]=i[n].valid_for_read and i[n].name or '-' end out[k]=t end rcon.print(helpers.table_to_json(out))";
    for (rounds, heavy) in [
        ("kr-rifle-magazine", "kr-anti-materiel-rifle-magazine"),
        (
            "kr-armor-piercing-rifle-magazine",
            "kr-armor-piercing-anti-materiel-rifle-magazine",
        ),
        (
            "kr-uranium-rifle-magazine",
            "kr-uranium-anti-materiel-rifle-magazine",
        ),
        (
            "uranium-rounds-magazine",
            "kr-uranium-anti-materiel-rifle-magazine",
        ),
    ] {
        for foe in FOES {
            scene(server, feed, foe).await?;
            server
                .lua(&format!(
                    "local e={E} assert(e.insert{{name='{SNIPER}'}}==1) assert(e.insert{{name='{heavy}',count=50}}>0) local m=e.get_main_inventory() \
                     for _,i in ipairs({{{{'submachine-gun',1}},{{'shotgun',1}},{{'{rounds}',200}},{{'{heavy}',50}},{{'shotgun-shell',200}}}}) do assert(m.insert{{name=i[1],count=i[2]}}>0,i[1]) end rcon.print(1)"
                ))
                .await?;
            let started = tool(feed, "defense", json!({"action": "arm"})).await?;
            if !started["fetching"].is_null() {
                idle(server, feed, "armsupport").await?;
            }
            let first = modj(server, HELD).await?;
            let roles = started["equipped"]["roles"].clone();
            let priority = roles
                .as_array()
                .into_iter()
                .flatten()
                .find(|r| r["role"] == "priority")
                .is_some_and(|r| r["gun"] == SNIPER);
            let again = tool(feed, "defense", json!({"action": "arm"})).await?;
            if !again["fetching"].is_null() {
                idle(server, feed, "armsupport again").await?;
            }
            let second = modj(server, HELD).await?;
            println!("read\tarmsupport\t{rounds}\t{}\t{first}\t{roles}", foe.0);
            if first["character_guns"][0] == SNIPER
                || !priority
                || !again["fetching"].is_null()
                || second != first
            {
                bad.push(format!(
                    "armsupport {rounds} {}: {first} then {second}, {roles}",
                    foe.0
                ));
            }
        }
    }
    Ok(())
}

/// Whether this run reads the tables with the owner's whole mods folder: only when it names one of them and `FACTORIO_MODS` is set
/// (never by the default run: 280 mods).
fn modded() -> Option<std::ffi::OsString> {
    let named = ["armmain", "armkind", "armsupport"]
        .iter()
        .any(|c| opt_in(c));
    std::env::var_os("FACTORIO_MODS").filter(|_| named)
}

/// The two tables' server.
pub(super) async fn tables(session: &Session) -> R<()> {
    let support = wanted("armsupport") && modded().is_some();
    if wanted("armsupport") && !support {
        super::super::no_mods("armsupport");
    }
    if !(wanted("armmain") || wanted("armkind") || support) {
        return Ok(());
    }
    let mut o = StartOptions::port(ports::DEFENSE_ARMCHESTS);
    o.space_age = true;
    if let Some(from) = modded() {
        o.mods_from = Some(from.into());
        o.ready_timeout = Some(std::time::Duration::from_secs(600));
        o.create_timeout = Some(std::time::Duration::from_secs(900));
    }
    session.server(o, read).await?;
    Ok(())
}

/// `start` for a big mod pack, where one command takes longer than the usual wait: smaller ground, and the research in slices.
async fn start_modded(server: &Server, feed: &mut Feed) -> R<()> {
    let mut rcon = server.connect_rcon().await?;
    let mut run = async |code: String| -> R<String> {
        let out = rcon
            .command_patiently(&format!("/sc {code}"))
            .await
            .map_err(|e| e.to_string())?;
        if out.contains("Cannot execute command") {
            return Err(out);
        }
        Ok(out)
    };
    run(flat(100, true)).await?;
    // (Sliced by position: an infinite technology stays unresearched, so what is left never runs out.)
    let mut from = 0;
    loop {
        let all = run(format!(
            "local i=0 for _,t in pairs(game.forces.player.technologies) do i=i+1 if i>{from} and i<={from}+100 and t.enabled then t.researched=true end end rcon.print(i)"
        ))
        .await?;
        from += 100;
        println!("read\tmodded\tresearched\t{from}\tof\t{}", all.trim());
        if f64::from(from) >= crate::case::number(&all) {
            break;
        }
    }
    run("game.surfaces[1].peaceful_mode=true rcon.print(1)".to_string()).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    Ok(())
}

async fn read(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-read"));
    server.lua("rcon.print(1)").await?;
    if modded().is_some() {
        start_modded(server, &mut feed).await?;
    } else {
        start(server, &mut feed).await?;
    }
    let wide = modl(server, "local arms,proto,threat=mod('arms'),mod('gun_proto'),mod('threat') local out={} \
         local ammos=prototypes.get_item_filtered{{filter='type',type='ammo'}} local names={} for a in pairs(ammos) do names[#names+1]=a end table.sort(names) \
         for _,a in ipairs(names) do local r=threat.blast(a) if r>8 then local guns={} local c=ammos[a].ammo_category.name \
         for _,g in ipairs(arms.hand_guns()) do if arms.categories(proto.attack(prototypes.item[g]))[c] then \
         local other={} for _,b in ipairs(names) do local cats=arms.categories(proto.attack(prototypes.item[g])) if cats[ammos[b].ammo_category.name] and not ammos[b].hidden and threat.blast(b)<=8 then other[#other+1]=b end end \
         guns[#guns+1]=g..' (else '..(other[1] and table.concat(other,' ') or 'NOTHING')..')' end end \
         out[#out+1]=a..'\\t'..string.format('%.1f',r)..'\\t'..c..(ammos[a].hidden and ' hidden' or '')..(threat.too_big(a) and ' too_big' or '')..'\\t'..(guns[1] and table.concat(guns,'; ') or 'no hand gun') end end \
         rcon.print(table.concat(out,'\\n'))").await?;
    for line in wide.lines() {
        println!("read\twide\t{line}");
    }
    let mut bad = Vec::new();
    if wanted("armmain") {
        main_gun(server, &mut feed, &mut bad).await?;
    }
    if wanted("armkind") {
        kind(server, &mut feed, &mut bad).await?;
    }
    if wanted("armsupport") && modded().is_some() {
        support(server, &mut feed, &mut bad).await?;
    }
    check!(
        "defense/armlevels/read",
        bad.is_empty(),
        "{}",
        bad.join("\n")
    );
    Ok(())
}
