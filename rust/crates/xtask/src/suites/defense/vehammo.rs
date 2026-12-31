use super::*;

mod from_vehicle;
mod on_foot;
use from_vehicle::{BESIDE, BY_NEST, Scene, fight};
use on_foot::{SETUPS, foot_cost, foot_fight};

/// The fights on foot the estimate refuses with the kit they give; every other one is fought.
const MAY_REFUSE: [&str; 4] = [
    "foot-big-shield",
    "foot-nest",
    "foot-two-medium",
    "foot-behemoth",
];

/// What `VA` takes: the vehicle cases and the fights on foot.
pub(crate) fn names() -> Vec<&'static str> {
    let vehicles = [
        "spider-few-plain",
        "spider-few-explosive",
        "spider-trunk",
        "wide-spider",
        "wide-tank",
        "spider-owner",
        "huge-spider",
        "spider-unusable",
        "foot-300",
        "adopt",
        "dead-group",
        "atomic-slot2",
        "tank-home",
        "tank-mixed",
    ];
    vehicles
        .into_iter()
        .chain(SETUPS.iter().map(|f| f.name))
        .collect()
}

/// What a vehicle's guns do with the several ammos the engineer holds (0.2.79): a big nest against a spidertron with a few plain
/// rockets and many explosive ones (and the reverse), ammo that can't be used (the refusal names it and why), and a tank with mixed
/// shells. `CASE=vehammo`, `VA=<name,name>` runs some.
/// The owner's nest of 0.2.80 (119 spawners, 9 behemoth worms) and the spidertron's grid: set by `VA=spider-owner` for `fight`.
static OWNER_NEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const OWNER_LAYOUT: &str = "(function() local t={} for i=0,10 do for j=0,10 do if not ((i==0 and j==0) or (i==5 and j==5)) then t[#t+1]={(j%2==0) and 'biter-spawner' or 'spitter-spawner',130+i*9,-45+j*9} end end end \
    for k=1,9 do t[#t+1]={'behemoth-worm-turret',130+(k%3)*40+4,-48+math.floor(k/3)*48} end return t end)()";
const OWNER_CHEST: &str = "local c=s.create_entity{name='steel-chest',position={-4.5,4.5},force='player'} for _,n in ipairs({'battery-mk2-equipment','belt-immunity-equipment','energy-shield-mk2-equipment','exoskeleton-equipment','fission-reactor-equipment','night-vision-equipment','personal-laser-defense-equipment','solar-panel-equipment'}) do c.insert{name=n,count=19} end";
pub(super) async fn vehammo(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-vehammo"));
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("local f=game.forces.player f.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    // (`VA=a,b`: only those; spider-owner, huge-spider and foot-300 only that way.)
    let va = filter("VA", &names())?;
    let want = |n: &str| va.picks(n);
    // (arms.pick judges the plain rocket the better one against this nest, so it goes first; the explosive ones carry on when it is
    // spent. In the reverse stock the few explosive ones stay: the best kind at each refill is what is fired.)
    for (name, items, must) in [
        (
            "spider-few-plain",
            [("rocket", 12), ("explosive-rocket", 200)],
            // (0.2.80: the dense group gets the explosive rockets, the plain ones stay loaded in the launcher kept on them for what comes close.)
            vec!["explosive-rocket"],
        ),
        (
            "spider-few-explosive",
            [("explosive-rocket", 12), ("rocket", 200)],
            vec!["rocket"],
        ),
    ] {
        if !want(name) {
            continue;
        }
        let f = fight(
            server,
            &mut feed,
            Scene {
                vehicle: "spidertron",
                items: &items,
                ..Scene::default()
            },
        )
        .await?;
        check!(
            "defense/vehammo",
            f.left == 0.0,
            "{name}: the nest falls ({} left): {}",
            f.left,
            f.ended
        );
        for kind in must {
            check!(
                "defense/vehammo",
                f.used(kind) > 0.0,
                "{name}: {kind} is fired ({})",
                f.used(kind)
            );
        }
        check!(
            "defense/vehammo",
            f.low > 0.4,
            "{name}: it comes out with health ({:.0}% at the lowest)",
            f.low * 100.0
        );
    }
    if want("spider-trunk") {
        // Rockets put into the spidertron itself (its trunk), none left in the pack: the guns are fed from there.
        let f = fight(
            server,
            &mut feed,
            Scene {
                vehicle: "spidertron",
                items: &[("rocket", 5)],
                trunk: &[("explosive-rocket", 200)],
                ..Scene::default()
            },
        )
        .await?;
        check!(
            "defense/vehammo",
            f.left == 0.0,
            "trunk: the nest falls ({} left): {}",
            f.left,
            f.ended
        );
        check!(
            "defense/vehammo",
            f.used("explosive-rocket") > 0.0,
            "trunk: its explosive rockets are fired ({})",
            f.used("explosive-rocket")
        );
    }
    for (name, vehicle, items) in [
        ("wide-spider", "spidertron", vec![("rocket", 200)]),
        ("wide-tank", "tank", vec![("cannon-shell", 250)]),
    ] {
        if want(name) {
            let f = fight(
                server,
                &mut feed,
                Scene {
                    vehicle,
                    items: &items,
                    wide: true,
                    ..Scene::default()
                },
            )
            .await?;
            check!(
                "defense/vehammo",
                f.left == 0.0,
                "{name}: the wide nest falls ({} left): {}",
                f.left,
                f.ended
            );
            // Worked from the outside in: (before: the spidertron came within 12.6 tiles of a worm or spawner, the tank spent 470-1010 of
            // 3600-3900 ticks inside the group's hull, came within 1.7-4.3 tiles and went down to 49-79% health).
            check!(
                "defense/vehammo",
                f.hull_ticks <= 150.0
                    && f.low > 0.6
                    && f.mind >= if vehicle == "spidertron" { 20.0 } else { 1.0 },
                "{name}: it stays outside (closest {:.1}, {} ticks inside the hull, lowest health {:.0}%)",
                f.mind,
                f.hull_ticks,
                f.low * 100.0
            );
        }
    }
    if va.names("spider-owner") {
        // The owner's report (conversation 6fe5ff4d): what the estimate says to 119 spawners and 9 behemoth worms against a spidertron with
        // a fitted grid and 200 plain or 200 explosive rockets, then the same fight forced (`wreck_limit` high), three times each.
        OWNER_NEST.store(true, std::sync::atomic::Ordering::SeqCst);
        let only_ammo = crate::case::selector("VA_AMMO");
        let forced_runs: u32 = crate::case::selector("VA_RUNS")
            .and_then(|v| v.parse().ok())
            .unwrap_or(2);
        let kinds: [(&str, [(&str, u32); 2]); 3] = [
            ("rocket", [("rocket", 2000), ("explosive-rocket", 0)]),
            (
                "explosive-rocket",
                [("explosive-rocket", 2000), ("rocket", 0)],
            ),
            ("both", [("rocket", 1000), ("explosive-rocket", 1000)]),
        ];
        for (ammo, trunk) in kinds {
            if only_ammo.as_deref().is_some_and(|a| a != ammo) {
                continue;
            }
            let trunk: Vec<(&str, u32)> = trunk.iter().copied().filter(|(_, n)| *n > 0).collect();
            // Run 0: the estimate as it is. Then the same fight forced (`wreck_limit` high), the rockets in the trunk.
            for run in 0..=forced_runs {
                let forced = run > 0;
                modl(
                    server,
                    &format!(
                        "mod('clear_estimate').tune.wreck_limit={} rcon.print(1)",
                        if forced { "1e9" } else { "0.6" }
                    ),
                )
                .await?;
                let f = fight(
                    server,
                    &mut feed,
                    Scene {
                        vehicle: "spidertron",
                        trunk: &trunk,
                        ..Scene::default()
                    },
                )
                .await?;
                let fired: f64 = trunk.iter().map(|(n, _)| f.used(n)).sum();
                println!(
                    "SPIDER-OWNER {ammo} forced={forced} run={run}: refused='{}' left={} lowest_health={:.2} closest={:.1} hull_ticks={} fired={fired} ended={}",
                    f.refused, f.left, f.low, f.mind, f.hull_ticks, f.ended
                );
                if forced {
                    check!(
                        "defense/vehammo",
                        f.refused.is_empty() && fired > 0.0,
                        "{ammo} run {run}: the forced fight was fought (it fired {fired}): {}",
                        f.refused
                    );
                }
            }
        }
        modl(
            server,
            "mod('clear_estimate').tune.wreck_limit=0.6 rcon.print(1)",
        )
        .await?;
        OWNER_NEST.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    if va.names("huge-spider") {
        let f = fight(
            server,
            &mut feed,
            Scene {
                vehicle: "spidertron",
                items: &[("rocket", 400)],
                huge: true,
                ..Scene::default()
            },
        )
        .await?;
        println!("huge: {} left, ended {}", f.left, f.ended);
    }
    if want("spider-unusable") {
        // Only explosive rockets, and a wall of ours by the nest, in their blast: nothing it may fire. It says what it holds and why not.
        let f = fight(
            server,
            &mut feed,
            Scene {
                vehicle: "spidertron",
                items: &[("explosive-rocket", 60)],
                wall: Some(BY_NEST),
                ..Scene::default()
            },
        )
        .await?;
        check!(
            "defense/vehammo",
            f.refused.contains("explosive-rocket") && f.refused.contains("stone-wall"),
            "only unusable ammo: the refusal names what it holds and what it would hit: {}",
            f.refused
        );
        // The wall beside the spidertron instead: not in the blast of what it shoots, so the fight is fought, by the trigger (its own aim
        // is off while the wall is near), and the wall isn't touched. (Each launcher is judged by its own share: 240 for the four.)
        let f = fight(
            server,
            &mut feed,
            Scene {
                vehicle: "spidertron",
                items: &[("explosive-rocket", 240)],
                wall: Some(BESIDE),
                ..Scene::default()
            },
        )
        .await?;
        let fired = f.used("explosive-rocket");
        let wall = server
            .lua("local w=storage.wall rcon.print(w.valid and w.health==w.max_health and 'whole' or 'hurt')")
            .await?;
        check!(
            "defense/vehammo",
            f.refused.is_empty() && f.left == 0.0 && fired > 0.0 && wall.trim() == "whole",
            "a wall beside the spidertron: the far nest is cleared (fired {fired}, left {}) and the wall is {}: {}",
            f.left,
            wall.trim(),
            f.refused
        );
    }
    for f in SETUPS {
        if want(f.name) {
            let (p, real, out, m) = foot_fight(server, &mut feed, f).await?;
            println!(
                "footrow| {} | {p:.0} | {real:.0} | {m} | {}",
                f.name,
                out.to_string().chars().take(160).collect::<String>()
            );
            // (Only the fights too hard for this kit may be refused: a refusal of any other is the fight not fought.)
            check!(
                "defense/vehammo",
                real >= 0.0 || MAY_REFUSE.contains(&f.name),
                "{}: the fight was fought, not refused: {m}",
                f.name
            );
            if f.name == "foot-behemoth" {
                check!(
                    "defense/vehammo",
                    p < 0.0
                        && m.contains("damage over")
                        && m.contains("what would make it possible"),
                    "a worm it can't survive is refused with the numbers: {m}"
                );
            } else if real >= 0.0 && crate::case::selector("FOOT_FUDGE").is_none() {
                // (Never optimistic: the prediction is at least what the fight took.)
                check!(
                    "defense/vehammo",
                    p >= real,
                    "{}: predicted {p:.0} damage, the fight took {real:.0}",
                    f.name
                );
            }
        }
    }
    if va.names("foot-300") {
        foot_cost(server).await?;
    }
    if want("adopt") {
        adopt(server, &mut feed).await?;
    }
    if want("dead-group") {
        dead_group(server, &mut feed).await?;
    }
    if want("atomic-slot2") {
        atomic_slot2(server, &mut feed).await?;
    }
    if want("tank-home") {
        // The vehicle comes home with the engineer: after the clear, and after a retreat (its shells taken away a while into the fight).
        // (And one that passes home at speed, away from it: biters had it driving off.)
        for (what, drain, passing) in [
            ("after the clear", false, false),
            ("after a retreat", true, false),
            ("passing home at speed", false, true),
        ] {
            let f = fight(
                server,
                &mut feed,
                Scene {
                    vehicle: "tank",
                    items: &[("cannon-shell", 10), ("explosive-cannon-shell", 80)],
                    drain,
                    passing,
                    ..Scene::default()
                },
            )
            .await?;
            check!(
                "defense/vehammo",
                f.refused.is_empty() && f.home <= 25.0 && f.seated < 0.5 && f.beside <= 10.0,
                "tank {what}{}: the clear ran, it is back where it started with the engineer out beside it (vehicle {:.0} tiles from there, engineer {:.0} from it, seated {}): {}",
                if f.refused.is_empty() {
                    String::new()
                } else {
                    format!(" (refused: {})", f.refused)
                },
                f.home,
                f.beside,
                f.seated,
                f.ended
            );
        }
    }
    if want("tank-mixed") {
        let f = fight(
            server,
            &mut feed,
            Scene {
                vehicle: "tank",
                items: &[("cannon-shell", 10), ("explosive-cannon-shell", 80)],
                ..Scene::default()
            },
        )
        .await?;
        check!(
            "defense/vehammo",
            f.left == 0.0,
            "tank: the nest falls ({} left): {}",
            f.left,
            f.ended
        );
        check!(
            "defense/vehammo",
            f.used("cannon-shell") + f.used("explosive-cannon-shell") > 10.0,
            "tank: it goes on with the other shells ({} {})",
            f.used("cannon-shell"),
            f.used("explosive-cannon-shell")
        );
    }
    Ok(())
}

/// A job narrowed to a point whose way in runs between two other clusters (their worms' reach covers it, no way round): the job takes
/// the blockers first by itself and everything falls, instead of refusing with "clear it first" for the owner to chase in circles.
async fn adopt(server: &Server, feed: &mut Feed) -> R<()> {
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{{'gun-turret',12}},{{'piercing-rounds-magazine',400}},{{'submachine-gun',1}},{{'firearm-magazine',50}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             storage.nest={{}} for _,n in ipairs({{{{'biter-spawner',150,0}},{{'small-worm-turret',146,5}},{{'biter-spawner',100,30}},{{'small-worm-turret',96,26}},{{'biter-spawner',100,-30}},{{'small-worm-turret',96,-26}}}}) do \
               storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(#storage.nest)"
        ))
        .await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    // (The job's own worm dies before its first walk meets a blocker: the dead one stays in what the job holds, which adopting reads.)
    server.lua("game.tick_paused=true rcon.print(1)").await?;
    let started = feed
        .game
        .tool("clear", json!({"x": 150, "y": 0, "radius": 20}))
        .await?;
    println!(
        "adopt started: ok {} {} {}",
        started.ok, started.error, started.result
    );
    if !started.ok {
        server.lua("game.tick_paused=false rcon.print(1)").await?;
        check!(
            "defense/vehammo",
            false,
            "a narrowed job whose way is blocked starts (or says why): {}",
            started.error
        );
        return Ok(());
    }
    server
        .lua("storage.nest[2].destroy() game.tick_paused=false game.speed=5 rcon.print(1)")
        .await?;
    let _ = feed
        .until(server, "the adopting clear", 400.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let left = num(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    let out = if feed.count("job_failed") > failed {
        feed.of("job_failed").last().map(|e| e["data"].clone())
    } else {
        feed.of("job_done").last().map(|e| e["data"].clone())
    };
    println!("adopt ended ({left} left): {out:?}");
    check!(
        "defense/vehammo",
        left == 0.0 && feed.count("job_failed") == failed,
        "the blockers are taken first and everything falls, with a nest of the job already dead ({left} left): {out:?}"
    );
    Ok(())
}

/// A clear keeps its group from choosing it to placing the turrets: nests die in between (here while the turrets are crafted). One
/// dead is left out; all dead, it goes on to what is next.
async fn dead_group(server: &Server, feed: &mut Feed) -> R<()> {
    for (what, kill) in [
        ("one of the group", "storage.nest[2].destroy()"),
        (
            "all of the group",
            "for _,t in ipairs(storage.nest) do t.destroy() end",
        ),
    ] {
        server
            .lua(&format!(
                "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
                 for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
                 game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 \
                 e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{{'iron-plate',300}},{{'copper-plate',200}},{{'iron-gear-wheel',200}},{{'piercing-rounds-magazine',400}},{{'submachine-gun',1}},{{'firearm-magazine',50}}}}) do e.insert{{name=i[1],count=i[2]}} end \
                 storage.nest={{}} for _,n in ipairs({{{{'biter-spawner',60,0}},{{'small-worm-turret',56,5}}}}) do \
                   storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(#storage.nest)"
            ))
            .await?;
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let started = feed
            .game
            .tool("clear", json!({"x": 60, "y": 0, "radius": 20}))
            .await?;
        println!(
            "dead-group ({what}) started: ok {} {} {}",
            started.ok, started.error, started.result
        );
        let mut crafting = 0.0;
        for _ in 0..100 {
            crafting = num(server, &format!("rcon.print({E}.crafting_queue_size)")).await?;
            if crafting > 0.0 {
                break;
            }
            wait_ticks(server, 2).await?;
        }
        server
            .lua(&format!("{kill} game.speed=5 rcon.print(1)"))
            .await?;
        let _ = feed
            .until(server, "the clear with a dead group", 400.0, |f| {
                f.count("job_done") > done || f.count("job_failed") > failed
            })
            .await;
        server.lua("game.speed=1 rcon.print(1)").await?;
        let left = num(
            server,
            "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
        )
        .await?;
        let out = if feed.count("job_failed") > failed {
            feed.of("job_failed").last().map(|e| e["data"].clone())
        } else {
            feed.of("job_done").last().map(|e| e["data"].clone())
        };
        println!("dead-group ({what}) ended ({left} left, crafting {crafting}): {out:?}");
        check!(
            "defense/vehammo",
            crafting > 0.0
                && left == 0.0
                && feed.count("job_done") > done
                && feed.count("job_failed") == failed,
            "a nest dies while the turrets for it are crafted ({what}; crafting {crafting}): the clear ends done ({left} left): {out:?}"
        );
    }
    Ok(())
}

/// The atomic rocket from the second gun slot, a submachine gun in the first and hostile units about (the owner's live case, where
/// "the atomic rocket wasn't fired" four times): `AT_HACK=1` widens the blast like the siege case does, `AT_UNITS=0` leaves the units out.
async fn atomic_slot2(server: &Server, feed: &mut Feed) -> R<()> {
    let units = crate::suites::util::env_num("AT_UNITS", 1.0) > 0.0;
    let near = crate::suites::util::env_num("AT_NEAR", 1.0) > 0.0;
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0.3,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             local g=e.get_inventory(defines.inventory.character_guns) g[1].set_stack{{name='submachine-gun'}} g[2].set_stack{{name='rocket-launcher'}} \
             e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='piercing-rounds-magazine',count=50}} e.insert{{name='atomic-bomb',count=2}} e.character_running_speed_modifier=2 \
             e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor'}} local q=e.get_inventory(defines.inventory.character_armor)[1].grid \
             for i=1,4 do q.put{{name='exoskeleton-equipment'}} end for i=1,3 do q.put{{name='battery-equipment'}} end for _,x in ipairs(q.equipment) do x.energy=x.max_energy end \
             storage.nest={{}} for _,n in ipairs({{{{'biter-spawner',150,0}},{{'biter-spawner',156,6}},{{'biter-spawner',146,-7}},{{'biter-spawner',158,-4}},{{'medium-worm-turret',152,3}}}}) do \
               storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end \
             if {units} then for i=1,10 do local u=s.create_entity{{name='medium-biter',position={{120+(i%4)*3,-20+(i%3)*4}},force='enemy'}} u.disabled_by_script=true end end \
             if {near} then for i=1,3 do local u=s.create_entity{{name='medium-biter',position={{93+i*2,-3+i*3}},force='enemy'}} u.disabled_by_script=true end end rcon.print(#storage.nest)"
        ))
        .await?;
    // (The standing kit on, as in the live game: its gun choice runs beside the job.)
    set_kit(server, true).await?;
    if crate::case::selector("AT_HACK").is_some() {
        modl(
            server,
            "mod('threat').ammo('atomic-bomb').own=70 rcon.print(1)",
        )
        .await?;
    }
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    println!(
        "atomic-slot2 started: ok {} {} {}",
        started.ok, started.error, started.result
    );
    check!(
        "defense/vehammo",
        started.ok,
        "atomic-slot2: the clear is started ({})",
        started.error
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    let _ = feed
        .until(server, "the atomic clear", 300.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let out = if feed.count("job_failed") > failed {
        feed.of("job_failed").last().map(|e| e["data"].clone())
    } else {
        feed.of("job_done").last().map(|e| e["data"].clone())
    };
    println!("atomic-slot2 ended: {out:?}");
    check!(
        "defense/vehammo",
        out.as_ref()
            .is_some_and(|o| o["result"]["atomic"]["used"] == json!(true)),
        "the atomic rocket from the second gun slot, the kit on and hostile units close, is fired: {out:?}"
    );
    println!(
        "atomic-slot2 state: {}",
        server
            .lua("local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local a=e.get_inventory(defines.inventory.character_ammo) local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end \
                  rcon.print('nests left '..n..' pos '..math.floor(e.position.x)..','..math.floor(e.position.y)..' gun '..e.selected_gun_index..' ammo2 '..(a[2].valid_for_read and (a[2].name..a[2].count) or 'none')..' pack atomic '..e.get_item_count('atomic-bomb'))")
            .await?
    );
    Ok(())
}
