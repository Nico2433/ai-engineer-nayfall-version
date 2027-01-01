//! What an arming takes from the engineer's own machines and hands: what a machine that is making a thing is counted for, ready rounds
//! beside better ones being made, and no second order of what its hands are at.
use super::hand::{crafted, settled};
use super::*;

// The engineer's own assembler at 8.5,0.5 set to `recipe`, on a network that gives `power` J a tick.
const PLANT: &str = "local r=storage.engineers[0] local s=r.entity.surface \
        local function put(name,x,y) return assert(s.create_entity{name=name,position={x,y},force='player'},name) end \
        put('substation',9,4) local p=put('electric-energy-interface',13,4) p.power_usage=0 p.electric_buffer_size=POWER p.power_production=POWER \
        local m=put('assembling-machine-1',8.5,0.5) m.set_recipe('RECIPE') r.built=r.built or {} r.built[m.unit_number]=m storage.brings_at=m rcon.print(1)";
const CLEAR: &str = "for _,x in pairs(game.surfaces[1].find_entities_filtered{area={{-4,-4},{16,12}},type={'assembling-machine','inserter','electric-pole','electric-energy-interface','car'}}) do x.destroy() end rcon.print(1)";

/// What an arming counts on from a machine that is making a thing: one in a brownout gives at the speed its power allows, and an
/// assembler between crafts with its next on the way is waited at. `CASE=armbrings`.
pub(super) async fn brings(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    let plant = |recipe: &str, power: u32| {
        PLANT
            .replace("RECIPE", recipe)
            .replace("POWER", &power.to_string())
    };

    // A brownout: 500 J a tick for an assembler that draws 1292.
    reset(server, feed).await?;
    modl(server, &plant("iron-gear-wheel", 500)).await?;
    modl(
        server,
        "assert(storage.brings_at.insert{name='iron-plate',count=200}>0) rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 120).await?;
    let read = modl(server, "local m=storage.brings_at local f=m.electric_network.parent_network.flow_last_tick \
        storage.brings_made=m.products_finished \
        rcon.print(mod('jobs_machines').brings_by(m,'iron-gear-wheel',1000,game.tick+1200)..' '..m.products_finished..' '..string.format('%.2f',f.consumption_satisfaction))").await?;
    server.lua("game.speed=10 rcon.print(1)").await?;
    wait_ticks(server, 1200).await?;
    let made = modl(
        server,
        "rcon.print(storage.brings_at.products_finished-storage.brings_made)",
    )
    .await?;
    let made: f64 = made.trim().parse().unwrap_or(-1.0);
    server.lua("game.speed=1 rcon.print(1)").await?;
    let counted: f64 = read
        .split(' ')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(-1.0);
    println!(
        "read\tarmbrings\tbrownout: counted {read} (count, made before, satisfaction), made {made} in 1200 ticks and a few"
    );
    // (What it counts on is there by then, and it isn't much less than what comes.)
    if !(counted >= 1.0 && counted <= made && counted >= made - 2.0) {
        bad.push(format!(
            "armbrings brownout: counted {counted} of {made} made"
        ));
    }
    modl(server, CLEAR).await?;

    // Between crafts: its plates are in an arm's hand. An arming with a gun and no rounds waits there.
    reset(server, feed).await?;
    modl(server, &plant("firearm-magazine", 5000)).await?;
    modl(server, "local s=game.surfaces[1] local i=assert(s.create_entity{name='inserter',position={6.5,0.5},direction=defines.direction.west,force='player'}) \
        i.disabled_by_script=true assert(i.held_stack.set_stack{name='iron-plate',count=1}) storage.brings_arm=i \
        storage.engineers[0].entity.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    // (A still arm has no `drop_target`: the mod finds what feeds a machine by where its arms put down.)
    let drop = modl(server, "local m=storage.brings_at local fed=false for _,a in ipairs((mod('feeders').giving(m,m.force))) do fed=fed or a==storage.brings_arm end rcon.print(tostring(fed))").await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    wait_ticks(server, 180).await?;
    let waiting = modl(
        server,
        "rcon.print(tostring(mod('jobs').arming(storage.engineers[0])~=nil))",
    )
    .await?;
    modl(server, "storage.brings_arm.held_stack.clear() assert(storage.brings_at.insert{name='iron-plate',count=4}==4) rcon.print(1)").await?;
    let slots = settled(server).await?;
    println!(
        "read\tarmbrings\tbetween: arm feeds it {}, arming {}, {slots} | {}",
        drop.trim(),
        waiting.trim(),
        answer["missing"]
    );
    if drop.trim() != "true" || !slots.contains("submachine-gun(firearm-magazine)") {
        bad.push(format!("armbrings between: {slots} | {answer}"));
    }
    modl(server, CLEAR).await?;
    Ok(())
}

/// Better rounds being made don't crowd out the ready ones for a turret or a vehicle: those are fetched as if none were being made, so
/// a wait cut short never leaves less. `CASE=armready`.
pub(super) async fn ready(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    for scene in ["turret", "vehicle"] {
        reset(server, feed).await?;
        modl(
            server,
            &PLANT
                .replace("RECIPE", "piercing-rounds-magazine")
                .replace("POWER", "100000")
                .replace("assembling-machine-1", "assembling-machine-3"),
        )
        .await?;
        modl(server, "local m=storage.brings_at for _,i in ipairs(m.get_recipe().ingredients) do assert(m.insert{name=i.name,count=i.amount*30}>0) end rcon.print(1)").await?;
        chest(server, "lv", -10.5, 0.5, "{{'firearm-magazine',800}}").await?;
        role(server, -10.5, 0.5, "kit").await?;
        if scene == "turret" {
            give(server, "{{'gun-turret',8}}").await?;
        } else {
            modl(server, "assert(game.surfaces[1].create_entity{name='tank',position={0.5,8.5},force='player'}) rcon.print(1)").await?;
        }
        wait_ticks(server, 60).await?;
        let got = modl(server, "local r=storage.engineers[0] do local B=mod('base_supply') B.ready(r) for _=1,200 do if storage.base_supply then B.build_views(storage.base_supply) end end end \
            local plain,better=0,0 for _,w in ipairs(mod('kit').fetch_plan(r)) do if w.item=='firearm-magazine' then plain=plain+w.count elseif w.item=='piercing-rounds-magazine' then better=better+w.count end end \
            local t=mod('kit').targets(r) rcon.print(plain..' '..better..' '..(t.turrets*t.turret_ammo))").await?;
        let n: Vec<f64> = got
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        println!(
            "read\tarmready\t{scene}: plain, better, turrets' want: {}",
            got.trim()
        );
        // (All that a turret set takes, or the twenty a vehicle's gun is given, in ready rounds; and the better ones being made too.)
        let want = if scene == "turret" {
            n.get(2).copied().unwrap_or(-1.0)
        } else {
            20.0
        };
        if n.len() != 3 || n[0] < want || n[1] < 1.0 {
            bad.push(format!("armready {scene}: {}", got.trim()));
        }
        modl(server, CLEAR).await?;
    }
    Ok(())
}

/// What an arming's first dressing has put in the hands isn't ordered again by its last equip. `CASE=armtwice`.
pub(super) async fn twice(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    const HELD: &str = "local r=storage.engineers[0] rcon.print(mod('crafts').queued(r,'heavy-armor')..' '..r.entity.get_item_count('heavy-armor'))";
    reset(server, feed).await?;
    modl(
        server,
        &PLANT
            .replace("RECIPE", "firearm-magazine")
            .replace("POWER", "100000"),
    )
    .await?;
    // (Plates for three heavy armors in the pack, a gun with no rounds, and the magazines still to be made. Slow hands: the wait at the
    // machine is some twenty seconds and an armor eighty, so the armor the first dressing orders is still being made at the last equip.)
    modl(server, "local r=storage.engineers[0] local e=r.entity assert(storage.brings_at.insert{name='iron-plate',count=40}==40) \
        for _,i in ipairs(prototypes.recipe['heavy-armor'].ingredients) do assert(e.insert{name=i.name,count=i.amount*3}==i.amount*3) end \
        e.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} e.character_crafting_speed_modifier=-0.9 rcon.print(1)").await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    wait_ticks(server, 120).await?;
    let first = modl(server, HELD).await?;
    idle(server, feed, "armtwice").await?;
    let last = modl(server, HELD).await?;
    crafted(server, feed, "armtwice").await?;
    let got = modl(server, HELD).await?;
    let slots = modl(server, SLOTS).await?;
    modl(
        server,
        "storage.engineers[0].entity.character_crafting_speed_modifier=0 rcon.print(1)",
    )
    .await?;
    println!(
        "read\tarmtwice\t(armor queued, held) after the first dressing {}, after the arming {}, in the end {} | {} | {}",
        first.trim(),
        last.trim(),
        got.trim(),
        slots.trim(),
        answer["fetching"]
    );
    if !first.starts_with('1') || last.starts_with('2') || got.trim() != "0 1" {
        bad.push(format!(
            "armtwice: {} then {} then {} | {answer}",
            first.trim(),
            last.trim(),
            got.trim()
        ));
    }
    modl(server, CLEAR).await?;
    Ok(())
}

/// `arm` asked again while what the first asked for is still being made orders it once. `CASE=armagain`.
pub(super) async fn again(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    const HELD: &str = "local r=storage.engineers[0] rcon.print(mod('crafts').queued(r,'heavy-armor')..' '..r.entity.get_item_count('heavy-armor'))";
    reset(server, feed).await?;
    modl(server, "local e=storage.engineers[0].entity for _,i in ipairs(prototypes.recipe['heavy-armor'].ingredients) do assert(e.insert{name=i.name,count=i.amount*3}==i.amount*3) end \
        e.character_crafting_speed_modifier=-0.9 rcon.print(1)").await?;
    tool(feed, "defense", json!({"action": "arm"})).await?;
    wait_ticks(server, 60).await?;
    let first = modl(server, HELD).await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    wait_ticks(server, 60).await?;
    let second = modl(server, HELD).await?;
    modl(
        server,
        "storage.engineers[0].entity.character_crafting_speed_modifier=0 rcon.print(1)",
    )
    .await?;
    crafted(server, feed, "armagain").await?;
    let got = modl(server, HELD).await?;
    println!(
        "read\tarmagain\t(armor queued, held) after one arm {}, after two {}, in the end {} | {answer}",
        first.trim(),
        second.trim(),
        got.trim()
    );
    if !first.starts_with('1') || !second.starts_with('1') || got.trim() != "0 1" {
        bad.push(format!(
            "armagain: {} then {} then {} | {answer}",
            first.trim(),
            second.trim(),
            got.trim()
        ));
    }
    modl(server, CLEAR).await?;
    Ok(())
}

/// A craft of the piece already queued for a goal's step is that step's: arming, and the standing kit's pass, order their own.
/// `CASE=armclaimed`.
pub(super) async fn claimed(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    const HELD: &str =
        "local r=storage.engineers[0] rcon.print(mod('crafts').queued(r,'heavy-armor'))";
    for kit in [false, true] {
        reset(server, feed).await?;
        // (In one command: between two, the engineer's own care queued the armor first, and the step's order wasn't the goal's.)
        let step = modl(server, "local e=storage.engineers[0].entity for _,i in ipairs(prototypes.recipe['heavy-armor'].ingredients) do assert(e.insert{name=i.name,count=i.amount*10}==i.amount*10) end \
            e.character_crafting_speed_modifier=-0.9 \
            local r=storage.engineers[0] local A=mod('autopilot') A.get_items(r,A.survey(r),{{'heavy-armor',1}},'armclaimed') rcon.print(mod('crafts').queued(r,'heavy-armor'))").await?;
        let answer = if kit {
            String::new()
        } else {
            tool(feed, "defense", json!({"action": "arm"}))
                .await?
                .to_string()
        };
        // (`arm` may look the base over first: its order comes when it has. The kit's pass comes round again, as it does in play.)
        let _ = server
            .until("armclaimed", 15.0, async || {
                if kit {
                    modl(server, "local r=storage.engineers[0] mod('defense').arm(r,{surplus=true,quiet=true,unread=true}) rcon.print(1)").await?;
                }
                Ok((modl(server, HELD).await?.trim() == "2").then_some(()))
            })
            .await;
        let got = modl(server, HELD).await?;
        println!(
            "read\tarmclaimed\tkit {kit}: armors queued for the step {}, after {}",
            step.trim(),
            got.trim()
        );
        if step.trim() != "1" || got.trim() != "2" {
            // (What the kit's pass asks before it orders.)
            let why = modl(server, "local r=storage.engineers[0] local D,C=mod('defense'),mod('crafts') rcon.print(serpent.line({plates=D.plates_for_rounds(r),low=r.defense.low,swap=r.swap,coming=C.coming(r,'heavy-armor'),spare=C.spare(r,'heavy-armor',2),trip=r.crafts and r.crafts.trip,pack=r.entity.get_main_inventory().get_contents()},{maxlevel=4}))").await?;
            bad.push(format!(
                "armclaimed kit {kit}: {} then {} | {answer} | {why}",
                step.trim(),
                got.trim()
            ));
        }
        modl(server, "local r=storage.engineers[0] mod('crafts').cancel(r,'all') r.entity.character_crafting_speed_modifier=0 rcon.print(1)").await?;
    }
    Ok(())
}

/// An assembler between crafts with some ready: those are taken and the next one is waited for. `CASE=armsome`.
pub(super) async fn some(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    modl(
        server,
        &PLANT
            .replace("RECIPE", "firearm-magazine")
            .replace("POWER", "5000"),
    )
    .await?;
    modl(server, "local s=game.surfaces[1] local i=assert(s.create_entity{name='inserter',position={6.5,0.5},direction=defines.direction.west,force='player'}) \
        i.disabled_by_script=true assert(i.held_stack.set_stack{name='iron-plate',count=1}) storage.brings_arm=i \
        assert(storage.brings_at.get_output_inventory().insert{name='firearm-magazine',count=3}==3) \
        storage.engineers[0].entity.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    wait_ticks(server, 300).await?;
    let waiting = modl(server, "local r=storage.engineers[0] rcon.print(tostring(mod('jobs').arming(r)~=nil)..' '..(r.job and r.job.current and r.job.current.describe or '-')..' '..r.entity.get_item_count('firearm-magazine'))").await?;
    modl(server, "storage.brings_arm.held_stack.clear() assert(storage.brings_at.insert{name='iron-plate',count=4}==4) rcon.print(1)").await?;
    settled(server).await?;
    let got = modl(
        server,
        "rcon.print(storage.engineers[0].entity.get_item_count('firearm-magazine'))",
    )
    .await?;
    println!(
        "read\tarmsome\twaiting {}, magazines {} | {}",
        waiting.trim(),
        got.trim(),
        answer["fetching"]
    );
    if got.trim() != "4" {
        bad.push(format!(
            "armsome: {} then {} | {answer}",
            waiting.trim(),
            got.trim()
        ));
    }
    modl(server, CLEAR).await?;
    Ok(())
}

/// A craft that takes over 30 s only for a brownout is waited for; with the power gone the wait ends, said once. `CASE=armslow`.
pub(super) async fn slow(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    for lost in [false, true] {
        reset(server, feed).await?;
        // (60 J a tick for an assembler that draws some 1300: one magazine takes some 45 s.)
        modl(
            server,
            &PLANT
                .replace("RECIPE", "firearm-magazine")
                .replace("POWER", "60"),
        )
        .await?;
        modl(server, "assert(storage.brings_at.insert{name='iron-plate',count=40}==40) \
            storage.engineers[0].entity.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} rcon.print(1)").await?;
        wait_ticks(server, 120).await?;
        // (The craft begins with the order: none of it done yet.)
        modl(
            server,
            "storage.brings_at.crafting_progress=0 rcon.print(1)",
        )
        .await?;
        let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
        let from = modl(server, "rcon.print(game.tick)").await?;
        wait_ticks(server, 600).await?;
        if lost {
            modl(server, "for _,p in ipairs(game.surfaces[1].find_entities_filtered{name='electric-energy-interface'}) do p.power_production=0 p.energy=0 end rcon.print(1)").await?;
        }
        idle(server, feed, "armslow").await?;
        let got = modl(server, &format!(
            "local r=storage.engineers[0] rcon.print((game.tick-{})..' '..r.entity.get_item_count('firearm-magazine'))",
            from.trim()
        ))
        .await?;
        let said = ends(feed);
        let times = said.matches("no power").count();
        println!(
            "read\tarmslow\tpower lost {lost}: (ticks, magazines) {}, no power said {times} | {} | {said}",
            got.trim(),
            answer["fetching"]
        );
        let magazines = got.split_whitespace().nth(1).unwrap_or("-");
        let ticks: u64 = got
            .split_whitespace()
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        // (It ends there and then, not at the end of the minute.)
        let fine = if lost {
            magazines == "0" && times == 1 && ticks < 1200
        } else {
            magazines != "0"
        };
        if !fine {
            bad.push(format!("armslow lost {lost}: {} | {said}", got.trim()));
        }
        modl(server, CLEAR).await?;
    }
    // A `take` with a count stays at it once: nothing sends it back.
    reset(server, feed).await?;
    modl(
        server,
        &PLANT
            .replace("RECIPE", "firearm-magazine")
            .replace("POWER", "60"),
    )
    .await?;
    modl(
        server,
        "assert(storage.brings_at.insert{name='iron-plate',count=40}==40) rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 120).await?;
    modl(
        server,
        "storage.brings_at.crafting_progress=0 rcon.print(1)",
    )
    .await?;
    tool(
        feed,
        "take",
        json!({"x": 8.5, "y": 0.5, "item": "firearm-magazine", "count": 1}),
    )
    .await?;
    idle(server, feed, "armslow take").await?;
    let got = modl(
        server,
        "rcon.print(storage.engineers[0].entity.get_item_count('firearm-magazine'))",
    )
    .await?;
    let said = ends(feed);
    println!("read\tarmslow\ttake: magazines {} | {said}", got.trim());
    if got.trim() != "1" {
        bad.push(format!("armslow take: {} | {said}", got.trim()));
    }
    modl(server, CLEAR).await?;
    Ok(())
}

/// What it wears is used before the pack's plates make another one, where asked (`craft`'s `worn`, and an arming's own making).
/// `CASE=armworn`.
pub(super) async fn worn(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    // (The pack holds what a mech armor takes and what a new power armor mk2 would; it wears a mk2 with a battery in its grid.)
    const MECH: &str = "local e=storage.engineers[0].entity e.get_inventory(defines.inventory.character_armor)[1].set_stack{name='power-armor-mk2'} \
        assert(e.grid.put{name='battery-equipment'}) \
        for _,r in ipairs({'mech-armor','power-armor-mk2'}) do for _,i in ipairs(prototypes.recipe[r].ingredients) do \
        if i.name~='power-armor-mk2' then assert(e.insert{name=i.name,count=i.amount}==i.amount,i.name) end end end \
        e.force.recipes['mech-armor'].enabled=true e.character_crafting_speed_modifier=100 rcon.print(1)";
    // (Worn armor, all mk2 it has, low density structures - a new mk2 spends 30 -, the battery in the grid.)
    const HELD: &str = "local e=storage.engineers[0].entity local a=e.get_inventory(defines.inventory.character_armor)[1] \
        rcon.print(a.name..' '..e.get_item_count('power-armor-mk2')..' '..e.get_item_count('low-density-structure')..' '..e.get_item_count('mech-armor')..' '..(a.grid and a.grid.get_contents()[1] and a.grid.get_contents()[1].name or '-'))";
    for (case, args, biter, want) in [
        (
            "asked",
            json!({"recipe": "mech-armor", "worn": true}),
            false,
            "mech-armor 0 30 1 battery-equipment",
        ),
        ("not given", json!({"recipe": "mech-armor"}), false, "1 0 1"),
        (
            "kept on",
            json!({"recipe": "mech-armor", "worn": false}),
            false,
            "1 0 1",
        ),
        (
            "enemies near",
            json!({"recipe": "mech-armor", "worn": true}),
            true,
            "1 0 1",
        ),
        (
            "arm",
            Value::Null,
            false,
            "mech-armor 0 30 1 battery-equipment",
        ),
    ] {
        reset(server, feed).await?;
        modl(server, MECH).await?;
        if biter {
            modl(server, "local x=assert(game.surfaces[1].create_entity{name='medium-biter',position={14,0},force='enemy'}) x.disabled_by_script=true rcon.print(1)").await?;
        }
        let answer = if args.is_null() {
            tool(feed, "defense", json!({"action": "arm"})).await?
        } else {
            tool(feed, "craft", args).await?
        };
        idle(server, feed, "armworn").await?;
        crafted(server, feed, "armworn").await?;
        let got = modl(server, HELD).await?;
        // (Where the old one stays, idle care may put the new one on: what was spent and held is what counts.)
        println!("read\tarmworn\t{case}: {} | {answer}", got.trim());
        if !got.trim().contains(want)
            || (biter && !answer.to_string().contains("enemies"))
            || answer["better"].to_string().contains("power-armor")
        {
            bad.push(format!("armworn {case}: {} | {answer}", got.trim()));
        }
        modl(server, "local r=storage.engineers[0] mod('crafts').cancel(r,'all') r.entity.character_crafting_speed_modifier=0 rcon.print(1)").await?;
        modl(server, CLEAR).await?;
    }
    // Two steps down: a worn battery goes into the mk2s a mk3 is made of.
    reset(server, feed).await?;
    modl(server, "local e=storage.engineers[0].entity e.get_inventory(defines.inventory.character_armor)[1].set_stack{name='power-armor-mk2'} \
        assert(e.grid.put{name='battery-equipment'}) e.force.recipes['battery-mk3-equipment'].enabled=true \
        local function give(r,times,but) for _,i in ipairs(prototypes.recipe[r].ingredients) do if i.name~=but then assert(e.insert{name=i.name,count=i.amount*times}==i.amount*times,i.name) end end end \
        give('battery-mk3-equipment',1,'battery-mk2-equipment') give('battery-mk2-equipment',5,'battery-equipment') give('battery-equipment',50) \
        e.character_crafting_speed_modifier=100 rcon.print(1)").await?;
    let answer = tool(
        feed,
        "craft",
        json!({"recipe": "battery-mk3-equipment", "worn": true}),
    )
    .await?;
    idle(server, feed, "armworn").await?;
    crafted(server, feed, "armworn").await?;
    let got = modl(server, "local e=storage.engineers[0].entity local g=e.grid.get_contents() \
        rcon.print(e.get_item_count('battery')..' '..e.get_item_count('battery-mk3-equipment')..' '..#g..' '..(g[1] and g[1].name or '-'))").await?;
    println!(
        "read\tarmworn\ttwo down: (batteries left, mk3 in the pack, grid) {} | {answer}",
        got.trim()
    );
    if got.trim() != "5 0 1 battery-mk3-equipment" {
        bad.push(format!("armworn two down: {} | {answer}", got.trim()));
    }
    modl(
        server,
        "storage.engineers[0].entity.character_crafting_speed_modifier=0 rcon.print(1)",
    )
    .await?;
    Ok(())
}

/// What `arm` says of a better armor whose parts are spread over machines: its `craft` call, as written, gives it. `CASE=armbetter`.
pub(super) async fn better(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface e.force.recipes['power-armor'].enabled=true \
        e.get_inventory(defines.inventory.character_armor)[1].set_stack{name='heavy-armor'} r.built=r.built or {} \
        local n=0 \
        for _,w in ipairs({{'electric-engine-unit',4},{'electric-engine-unit',4},{'electric-engine-unit',4},{'electric-engine-unit',4},{'electric-engine-unit',4},{'processing-unit',20},{'processing-unit',20},{'steel-plate',40}}) do \
        n=n+1 local plate=w[1]=='steel-plate' local m=assert(s.create_entity{name=plate and 'steel-chest' or 'assembling-machine-3',position={-14.5+4*n,8.5},force='player'}) r.built[m.unit_number]=m \
        if not plate then e.force.recipes[w[1]].enabled=true m.set_recipe(w[1]) end \
        assert((plate and m.get_inventory(defines.inventory.chest) or m.get_output_inventory()).insert{name=w[1],count=w[2]}==w[2],w[1]) end e.character_crafting_speed_modifier=100 \
        local q=assert(s.create_entity{name='requester-chest',position={-14.5,11.5},force='player'}) q.insert{name='power-armor-mk2'} rcon.print(1)").await?;
    let answer = tool(feed, "defense", json!({"action": "arm"})).await?;
    idle(server, feed, "armbetter").await?;
    let text = format!("{}{}", answer, ends(feed));
    let line = text
        .split("power-armor: ")
        .nth(1)
        .unwrap_or("")
        .split('"')
        .next()
        .unwrap_or("");
    println!("read\tarmbetter\t{line} | {text}");
    let mut call = json!({"recipe": "power-armor"});
    if line.contains("worn=true") {
        call["worn"] = json!(true);
    }
    let made = tool(feed, "craft", call).await?;
    idle(server, feed, "armbetter craft").await?;
    crafted(server, feed, "armbetter").await?;
    let got = modl(
        server,
        "rcon.print(storage.engineers[0].entity.get_item_count('power-armor'))",
    )
    .await?;
    println!("read\tarmbetter\tcraft gave {} | {made}", got.trim());
    // (The better armor in a requester chest was asked for there: it isn't offered.)
    if text.contains("requester-chest")
        || !line.contains("craft recipe=power-armor")
        || line.contains("take it from there")
        || got.trim() != "1"
    {
        bad.push(format!("armbetter: {line} -> {} | {made}", got.trim()));
    }
    modl(
        server,
        "storage.engineers[0].entity.character_crafting_speed_modifier=0 rcon.print(1)",
    )
    .await?;
    modl(server, "for _,x in pairs(game.surfaces[1].find_entities_filtered{type={'assembling-machine','container','logistic-container'}}) do x.destroy() end rcon.print(1)").await?;
    Ok(())
}
