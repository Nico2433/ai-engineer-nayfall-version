use super::*;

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
    let only = std::env::var("VA").ok();
    let want = |n: &str| only.as_deref().is_none_or(|v| v.split(',').any(|c| c == n));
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
            "spidertron",
            &items,
            false,
            &[],
            false,
            false,
            false,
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
            "spidertron",
            &[("rocket", 5)],
            false,
            &[("explosive-rocket", 200)],
            false,
            false,
            false,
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
                vehicle,
                &items,
                false,
                &[],
                true,
                false,
                false,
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
    if only.is_some() && want("spider-owner") {
        // The owner's report (conversation 6fe5ff4d): what the estimate says to 119 spawners and 9 behemoth worms against a spidertron with
        // a fitted grid and 200 plain or 200 explosive rockets, then the same fight forced (`wreck_limit` high), three times each.
        OWNER_NEST.store(true, std::sync::atomic::Ordering::SeqCst);
        let only_ammo = std::env::var("VA_AMMO").ok();
        let forced_runs: u32 = std::env::var("VA_RUNS")
            .ok()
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
                    "spidertron",
                    &[],
                    false,
                    &trunk,
                    false,
                    false,
                    false,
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
    if only.is_some() && want("huge-spider") {
        let f = fight(
            server,
            &mut feed,
            "spidertron",
            &[("rocket", 400)],
            false,
            &[],
            false,
            true,
            false,
        )
        .await?;
        println!("huge: {} left, ended {}", f.left, f.ended);
    }
    if want("spider-unusable") {
        // Only explosive rockets, and a wall of ours beside the spidertron: nothing it may fire. It says what it holds and why not.
        let f = fight(
            server,
            &mut feed,
            "spidertron",
            &[("explosive-rocket", 60)],
            true,
            &[],
            false,
            false,
            false,
        )
        .await?;
        check!(
            "defense/vehammo",
            f.refused.contains("explosive-rocket") && f.refused.contains("stone-wall"),
            "only unusable ammo: the refusal names what it holds and what it would hit: {}",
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
            if f.name == "foot-behemoth" {
                check!(
                    "defense/vehammo",
                    p < 0.0
                        && m.contains("damage over")
                        && m.contains("what would make it possible"),
                    "a worm it can't survive is refused with the numbers: {m}"
                );
            } else if real >= 0.0 && std::env::var("FOOT_FUDGE").is_err() {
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
    if only.is_some() && want("foot-300") {
        foot_cost(server).await?;
    }
    if want("adopt") {
        adopt(server, &mut feed).await?;
    }
    if want("atomic-slot2") {
        atomic_slot2(server, &mut feed).await?;
    }
    if want("tank-home") {
        // The vehicle comes home with the engineer: after the clear, and after a retreat (its shells taken away a while into the fight).
        for (what, drain) in [("after the clear", false), ("after a retreat", true)] {
            let f = fight(
                server,
                &mut feed,
                "tank",
                &[("cannon-shell", 10), ("explosive-cannon-shell", 80)],
                false,
                &[],
                false,
                false,
                drain,
            )
            .await?;
            check!(
                "defense/vehammo",
                f.home <= 25.0 && f.seated < 0.5 && f.beside <= 10.0,
                "tank {what}: it is back where it started with the engineer out beside it (vehicle {:.0} tiles from there, engineer {:.0} from it, seated {}): {}",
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
            "tank",
            &[("cannon-shell", 10), ("explosive-cannon-shell", 80)],
            false,
            &[],
            false,
            false,
            false,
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

/// One on-foot fight (clear with `on_foot`), health and shield measured every tick against what the estimate predicted.
struct Foot {
    name: &'static str,
    armor: &'static str,
    shields: u32,
    guns: &'static str,
    targets: &'static str,
}

async fn foot_fight(server: &Server, feed: &mut Feed, f: &Foot) -> R<(f64, f64, Value, String)> {
    println!("== foot {}", f.name);
    revive(server).await?;
    let power = f.armor == "power-armor";
    server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             game.forces.enemy.set_evolution_factor(0.2,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 \
             e.get_inventory(defines.inventory.character_armor).insert{{name='{armor}'}} \
             if {power} then local g=e.get_inventory(defines.inventory.character_armor)[1].grid for i=1,{shields} do g.put{{name='energy-shield-equipment'}} end for i=1,4 do g.put{{name='solar-panel-equipment'}} end for i=1,2 do g.put{{name='battery-equipment'}} end for _,q in ipairs(g.equipment) do if q.max_energy>0 then q.energy=q.max_energy end if q.max_shield>0 then q.shield=q.max_shield end end end \
             local gs=e.get_inventory(defines.inventory.character_guns) local am=e.get_inventory(defines.inventory.character_ammo) \
             for i,g in ipairs({{{guns}}}) do gs[i].set_stack{{name=g[1]}} am[i].set_stack{{name=g[2],count=g[3]}} end \
             storage.nest={{}} for _,n in ipairs({{{targets}}}) do storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(#storage.nest)",
            armor = f.armor,
            power = power,
            shields = f.shields,
            guns = f.guns,
            targets = f.targets
        ))
        .await?;
    println!(
        "foot {} grid: {}",
        f.name,
        server.lua(&format!("local c={E} local g=c.grid rcon.print(g and (g.shield..' of '..g.max_shield) or 'no grid')")).await?
    );
    println!(
        "foot {} the mod's engineer grid: {}",
        f.name,
        server.mod_lua("local e=storage.engineers[0].entity local g=e.grid rcon.print(tostring(g and g.max_shield)..' '..tostring(e.get_inventory(defines.inventory.character_armor)[1].name)..' same '..tostring(e==game.surfaces[1].find_entities_filtered{type='character'}[1]))").await?
    );
    server
        .lua("storage.ft={lost=0,low=1e9,hp=nil,t=0,dead=false} script.on_nth_tick(1,function() local a=storage.ft local c=game.surfaces[1].find_entities_filtered{type='character'}[1] \
              if not c then a.dead=true return end local sh=0 if c.grid then sh=c.grid.shield end local hp=c.health+sh if a.hp and hp<a.hp then a.lost=a.lost+(a.hp-hp) end a.hp=hp a.t=a.t+1 \
              local mh=c.max_health+(c.grid and c.grid.max_shield or 0) if hp/mh<a.low then a.low=hp/mh end end) rcon.print(1)")
        .await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    // (`FOOT_FUDGE=1` measures the model alone, whatever it would refuse: the table in the report; the shipped factor is the default.)
    let fudge = crate::suites::util::env_num("FOOT_FUDGE", 2.5);
    println!(
        "foot fudge {fudge}: {}",
        modl(server, &format!("mod('clear_estimate').tune.foot_fudge={fudge} rcon.print(mod('clear_estimate').tune.foot_fudge)")).await?
    );
    let started = feed
        .game
        .tool(
            "clear",
            json!({"x": 60, "y": 0, "radius": 60, "on_foot": true}),
        )
        .await?;
    println!("foot {} grid after the start: {}", f.name, server.lua(&format!("local c={E} local g=c.grid rcon.print(g and (g.shield..' of '..g.max_shield..' equip '..#g.equipment) or 'no grid')")).await?);
    let predicted = started.result["first"]["estimate"]["expected_damage"]
        .as_f64()
        .unwrap_or(-1.0);
    println!(
        "foot {} started: ok {} {} predicted {} {}",
        f.name, started.ok, started.error, predicted, started.result["first"]["estimate"]
    );
    if !started.ok {
        server
            .lua("script.on_nth_tick(1,nil) rcon.print(1)")
            .await?;
        return Ok((predicted, -1.0, Value::Null, started.error));
    }
    server.lua("game.speed=5 rcon.print(1)").await?;
    let _ = feed
        .until(server, "the foot clear", 300.0, |x| {
            x.count("job_done") > done || x.count("job_failed") > failed
        })
        .await;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let out = if feed.count("job_failed") > failed {
        feed.of("job_failed").last().map(|e| e["data"].clone())
    } else {
        feed.of("job_done").last().map(|e| e["data"].clone())
    }
    .unwrap_or_default();
    let m = server.lua("script.on_nth_tick(1,nil) local a=storage.ft local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(math.floor(a.lost)..' '..math.floor(a.low*100)..' '..tostring(a.dead)..' '..n..' '..a.t)").await?;
    let nums: Vec<&str> = m.split_whitespace().collect();
    let lost: f64 = nums.first().and_then(|v| v.parse().ok()).unwrap_or(-1.0);
    println!(
        "foot {}: predicted {predicted:.0}, real damage taken {lost:.0}, lowest {}% of health and shield, died {}, {} left, {} ticks; ended {out}",
        f.name,
        nums.get(1).unwrap_or(&"?"),
        nums.get(2).unwrap_or(&"?"),
        nums.get(3).unwrap_or(&"?"),
        nums.get(4).unwrap_or(&"?")
    );
    Ok((predicted, lost, out, m))
}

const SMG: &str = "{'submachine-gun','piercing-rounds-magazine',200}";
const SETUPS: &[Foot] = &[
    Foot {
        name: "foot-small",
        armor: "heavy-armor",
        shields: 0,
        guns: SMG,
        targets: "{'small-worm-turret',60,0}",
    },
    Foot {
        name: "foot-medium",
        armor: "heavy-armor",
        shields: 0,
        guns: SMG,
        targets: "{'medium-worm-turret',60,0}",
    },
    Foot {
        name: "foot-medium-shield",
        armor: "power-armor",
        shields: 3,
        guns: SMG,
        targets: "{'medium-worm-turret',60,0}",
    },
    Foot {
        name: "foot-big-shield",
        armor: "power-armor",
        shields: 4,
        guns: SMG,
        targets: "{'big-worm-turret',60,0}",
    },
    Foot {
        name: "foot-nest",
        armor: "heavy-armor",
        shields: 0,
        guns: SMG,
        targets: "{'biter-spawner',60,0},{'small-worm-turret',56,6},{'small-worm-turret',66,-6}",
    },
    Foot {
        name: "foot-two-medium",
        armor: "power-armor",
        shields: 3,
        guns: SMG,
        targets: "{'medium-worm-turret',60,-10},{'medium-worm-turret',60,10},{'biter-spawner',70,0}",
    },
    Foot {
        name: "foot-explosive",
        armor: "heavy-armor",
        shields: 0,
        guns: "{'rocket-launcher','explosive-rocket',60},{'submachine-gun','piercing-rounds-magazine',100}",
        targets: "{'medium-worm-turret',60,0},{'biter-spawner',68,6}",
    },
    Foot {
        name: "foot-behemoth",
        armor: "power-armor",
        shields: 4,
        guns: SMG,
        targets: "{'behemoth-worm-turret',60,0}",
    },
];

/// What the on-foot estimate costs for a group of about 300 nests and worms: `choose` with `foot_only`, timed. `CASE=vehammo VA=foot-300`.
async fn foot_cost(server: &Server) -> R<()> {
    server.lua(&format!("local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
        e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} local g=e.get_inventory(defines.inventory.character_guns) local a=e.get_inventory(defines.inventory.character_ammo) g[1].set_stack{{name='submachine-gun'}} a[1].set_stack{{name='piercing-rounds-magazine',count=200}} \
        storage.nest={{}} for i=0,299 do local n=(i%3==0) and 'biter-spawner' or ((i%3==1) and 'small-worm-turret' or 'medium-worm-turret') storage.nest[#storage.nest+1]=s.create_entity{{name=n,position={{60+(i%20)*9,-80+math.floor(i/20)*11}},force='enemy'}} end rcon.print(#storage.nest)")).await?;
    let out = modl(
        server,
        "local est=mod('clear_estimate') local rec=storage.engineers[0] local group={} for _,t in ipairs(rec.entity.surface.find_entities_filtered{force='enemy',type={'unit-spawner','turret'}}) do group[#group+1]=t end \
         local p=helpers.create_profiler() local plan,why=est.choose(rec,{foot_only=true,groups={group},all=group},group) p.stop() rcon.print({'',tostring(#group),' targets: ',p,' ',tostring(plan and 'plan' or string.sub(tostring(why),1,160))})",
    )
    .await?;
    println!("foot-300: {out}");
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
    let started = feed
        .game
        .tool("clear", json!({"x": 150, "y": 0, "radius": 20}))
        .await?;
    println!(
        "adopt started: ok {} {} {}",
        started.ok, started.error, started.result
    );
    if !started.ok {
        check!(
            "defense/vehammo",
            false,
            "a narrowed job whose way is blocked starts (or says why): {}",
            started.error
        );
        return Ok(());
    }
    server.lua("game.speed=5 rcon.print(1)").await?;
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
        left == 0.0,
        "the blockers are taken first and everything falls ({left} left): {out:?}"
    );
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
    if std::env::var("AT_HACK").is_ok() {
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
    if !started.ok {
        return Ok(());
    }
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

struct Fight {
    ended: Value,
    refused: String,
    left: f64,
    low: f64,
    mind: f64,
    hull_ticks: f64,
    home: f64,
    seated: f64,
    beside: f64,
    before: Value,
    after: Value,
}

impl Fight {
    /// How many of `name` were spent (slots, trunk and pack together).
    fn used(&self, name: &str) -> f64 {
        self.before[name].as_f64().unwrap_or(0.0) - self.after[name].as_f64().unwrap_or(0.0)
    }
}

/// Buildings of ours on the way to a wide group, out of every worm's reach (only the vehicle can hurt them): walls, a chest, a turret. What a vehicle takes of their health is measured.
const OWN: &str = "storage.own={} for _,n in ipairs({{'stone-wall',14,-9},{'stone-wall',14,9},{'stone-wall',20,0},{'wooden-chest',10,-14},{'gun-turret',8,14},{'stone-wall',24,10}}) do storage.own[#storage.own+1]=s.create_entity{name=n[1],position={n[2],n[3]},force='player'} end";
/// Forty spawners in a grid (14 tiles apart) and three medium worms: a group nobody finishes quickly.
const HUGE: &str = "(function() local t={} for i=0,5 do for j=0,6 do if (i+j)%7~=3 or j==0 then t[#t+1]={'biter-spawner',60+i*14,-42+j*14} end end end t[#t+1]={'medium-worm-turret',54,0} t[#t+1]={'medium-worm-turret',100,-30} t[#t+1]={'medium-worm-turret',100,30} return t end)()";
const BIG: &str = "{{'biter-spawner',60,-8},{'biter-spawner',60,8},{'biter-spawner',68,0},{'spitter-spawner',52,0},{'medium-worm-turret',56,-12},{'medium-worm-turret',56,12},{'medium-worm-turret',72,6}}";
/// Nine spawners and six medium worms over 45 tiles by 45.
const WIDE: &str = "{{'biter-spawner',62,-18},{'biter-spawner',62,-6},{'biter-spawner',62,6},{'biter-spawner',62,18},{'biter-spawner',78,-12},{'biter-spawner',78,0},{'biter-spawner',78,12},{'spitter-spawner',94,-6},{'biter-spawner',94,6},\
    {'medium-worm-turret',56,-22},{'medium-worm-turret',56,0},{'medium-worm-turret',56,22},{'medium-worm-turret',86,-20},{'medium-worm-turret',86,20},{'medium-worm-turret',100,0}}";

/// What the engineer and its vehicle hold of each ammo: slots, trunk and pack.
const HELD: &str = "local e=game.surfaces[1].find_entities_filtered{type='character'}[1] local v=game.surfaces[1].find_entities_filtered{type={'car','spider-vehicle'}}[1] \
    local t={} for _,n in ipairs{'rocket','explosive-rocket','cannon-shell','explosive-cannon-shell'} do t[n]=e.get_item_count(n)+(v and v.get_item_count(n) or 0) end \
    for k,vv in pairs(t) do if vv==0 then t[k]=nil end end rcon.print(helpers.table_to_json(t))";

/// A big nest 60 tiles off (four spawners, three medium worms), the engineer with `vehicle` beside it and `items`, `clear` to the end.
/// `wall`: a wall of ours beside the vehicle, within an explosive round's blast.
async fn fight(
    server: &Server,
    feed: &mut Feed,
    vehicle: &str,
    items: &[(&str, u32)],
    wall: bool,
    trunk: &[(&str, u32)],
    wide: bool,
    huge: bool,
    drain: bool,
) -> R<Fight> {
    let give: String = items
        .iter()
        .map(|(n, c)| format!("{{'{n}',{c}}}"))
        .collect::<Vec<_>>()
        .join(",");
    let owner = OWNER_NEST.load(std::sync::atomic::Ordering::SeqCst);
    println!("== {vehicle} with {items:?}");
    server.lua("game.speed=1 rcon.print(1)").await?;
    let setup = server
        .lua(&format!(
            "local s=game.surfaces[1] local e={E} for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
             for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
             storage.own=nil game.forces.enemy.set_evolution_factor(0.4,s) e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
             e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} e.insert{{name='coal',count=50}} for _,i in ipairs({{{give}}}) do e.insert{{name=i[1],count=i[2]}} end \
             s.create_entity{{name='{vehicle}',position={{4,6}},force='player'}} {wall} {own} \
             storage.nest={{}} for _,n in ipairs({layout}) do \
             storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end \
             for i=1,12 do s.create_entity{{name=(i%2==0) and 'medium-biter' or 'small-biter',position={{58+i%4*3,-10+i*2}},force='enemy'}} end rcon.print(#storage.nest)",
            layout = if owner { OWNER_LAYOUT } else if huge { HUGE } else if wide { WIDE } else { BIG },
            own = if wide { OWN } else { "" },
            wall = if owner { OWNER_CHEST } else if wall { "s.create_entity{name='stone-wall',position={8,8},force='player'}" } else { "" }
        ))
        .await?;
    if owner {
        println!("setup: {setup}");
        check_eq!(
            "defense/vehammo",
            setup.trim(),
            "128",
            "the owner's nest was made (119 spawners and 9 worms): {setup}"
        );
        let chest = server.mod_lua("local c=game.surfaces[1].find_entities_filtered{name='steel-chest'}[1] mod('memory').designate(storage.engineers[0], c, 'kit') rcon.print(c.get_item_count('exoskeleton-equipment'))").await?;
        check_eq!(
            "defense/vehammo",
            chest.trim(),
            "19",
            "the equipment is in the kit chest: {chest}"
        );
        // A spawner made by script has no defenders; a real one holds up to 7 (119 x 7 = the 833 units the estimate counts): put them round each.
        let units = server
            .lua("local s=game.surfaces[1] local n=0 for _,t in ipairs(storage.nest) do if t.valid and t.type=='unit-spawner' then for k=1,7 do if s.create_entity{name='medium-biter',position={t.position.x+3+(k%3),t.position.y+3+math.floor(k/3)},force='enemy'} then n=n+1 end end end end rcon.print(n)")
            .await?;
        println!("owner units: {units}");
        check_eq!(
            "defense/vehammo",
            units.trim(),
            "833",
            "the spawners' defenders were put round them: {units}"
        );
    }
    for (n, c) in trunk {
        server.lua(&format!("game.surfaces[1].find_entities_filtered{{type={{'car','spider-vehicle'}}}}[1].insert{{name='{n}',count={c}}} rcon.print(1)")).await?;
    }
    if owner {
        // The grid is fitted by arm itself from the chest (equipment, 19 of each kind), as in the game; what it ended with is printed.
        let done = feed.count("job_done");
        let arm = feed.game.tool("defense", json!({"action": "arm"})).await?;
        println!("owner arm: {} {}", arm.ok, arm.error);
        feed.until(server, "the arm", 300.0, |f| f.count("job_done") > done)
            .await
            .ok();
        let grid = server.lua("local v=game.surfaces[1].find_entities_filtered{type='spider-vehicle'}[1] local t={} for _,q in ipairs(v.grid.equipment) do t[q.name]=(t[q.name] or 0)+1 end local o={} for k,n in pairs(t) do o[#o+1]=k..' x'..n end table.sort(o) rcon.print(table.concat(o,', '))").await?;
        println!("owner grid: {grid}");
        check!(
            "defense/vehammo",
            !grid.trim().is_empty(),
            "arm fitted the spidertron's grid from the chest: {grid}"
        );
    }
    let before = server.lua_json(HELD).await?;
    server
        .lua(
            "storage.low=1 storage.mind=1e9 storage.hull_ticks=0 storage.fight_ticks=0 storage.hull=nil storage.slow=0 storage.stops=0 storage.was_stopped=false \
             local function cross(o,a,b) return (a.x-o.x)*(b.y-o.y)-(a.y-o.y)*(b.x-o.x) end \
             local function hull(pts) table.sort(pts,function(a,b) if a.x~=b.x then return a.x<b.x end return a.y<b.y end) local h={} \
             for _,p in ipairs(pts) do while #h>=2 and cross(h[#h-1],h[#h],p)<=0 do h[#h]=nil end h[#h+1]=p end local t=#h+1 \
             for i=#pts-1,1,-1 do local p=pts[i] while #h>=t and cross(h[#h-1],h[#h],p)<=0 do h[#h]=nil end h[#h+1]=p end h[#h]=nil return h end \
             script.on_nth_tick(1,function() local v=game.surfaces[1].find_entities_filtered{type={'car','spider-vehicle'}}[1] if not (v and v.valid and v.get_driver()) then return end \
             storage.low=math.min(storage.low,v.health/v.max_health) local p=v.position local pts={} local near=1e9 \
             for _,t in ipairs(storage.nest) do if t.valid then pts[#pts+1]={x=t.position.x,y=t.position.y} local d=math.sqrt((t.position.x-p.x)^2+(t.position.y-p.y)^2) if d<near then near=d end end end \
             if game.tick%90==0 and #pts==0 then storage.path=storage.path or {} storage.path[#storage.path+1]=string.format('%d (%d,%d) home sp %.2f',game.tick,p.x,p.y,v.speed) end if #pts==0 then return end storage.fight_ticks=storage.fight_ticks+1 local sp=math.abs(v.speed) if sp<0.07 then storage.slow=storage.slow+1 end if sp<0.02 and not storage.was_stopped then storage.stops=storage.stops+1 storage.was_stopped=true elseif sp>=0.04 then storage.was_stopped=false end if near<storage.mind then storage.mind=near end if near<8 and game.tick%20==0 then storage.close=storage.close or {} if #storage.close<30 then storage.close[#storage.close+1]=string.format('%d (%d,%d) %.1f sp %.2f n=%d',game.tick,p.x,p.y,near,v.speed,#pts) end end if game.tick%90==0 then storage.path=storage.path or {} storage.path[#storage.path+1]=string.format('%d (%d,%d) %.1f sp %.2f',game.tick,p.x,p.y,near,v.speed) end \
             if game.tick%30==0 or not storage.hull then storage.hull=#pts>=3 and hull(pts) or {} end local h=storage.hull local inside=#h>=3 \
             for i=1,#h do local a,b=h[i],h[i%#h+1] if cross(a,b,p)<0 then inside=false break end end if inside then storage.hull_ticks=storage.hull_ticks+1 end end) rcon.print(1)",
        )
        .await?;
    if drain {
        server
            .lua("storage.drain_at=game.tick+900 script.on_nth_tick(60,function() if game.tick>=storage.drain_at then script.on_nth_tick(60,nil) \
                  local v=game.surfaces[1].find_entities_filtered{type={'car','spider-vehicle'}}[1] local c=v.get_driver() if c and c.object_name=='LuaPlayer' then c=c.character end if not c then local ch=game.surfaces[1].find_entities_filtered{type='character'}[1] c=ch end \
                  for _,n in ipairs{'cannon-shell','explosive-cannon-shell'} do if c then c.remove_item{name=n,count=1000} end v.remove_item{name=n,count=1000} end end end) rcon.print(1)")
            .await?;
    }
    if wide {
        // Who hurts our buildings: the hook for a vehicle's impacts is wrapped (calls and damage), and each building's health drop is put
        // to the vehicle when it is within 7 tiles of it, else to the enemies.
        modl(server, "local D=mod('defense') storage.vh={list={}} if not D.vh_wrapped then D.vh_wrapped=true local f=D.vehicle_hit D.vehicle_hit=function(en,ev) local l=storage.vh.list l[#l+1]='tank-impact '..en.name..' '..math.floor(ev.final_damage_amount or 0) return f(en,ev) end \
            local g=D.note_attack D.note_attack=function(en,...) local l=storage.vh.list if #l<80 then l[#l+1]='enemy-attack '..en.name end return g(en,...) end end rcon.print(1)").await?;
    }
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = feed
        .game
        .tool("clear", json!({"x": if owner { 175 } else { 75 }, "y": 0, "radius": if owner { 100 } else { 60 }}))
        .await?;
    println!(
        "clear: ok {} {} {}",
        started.ok, started.error, started.result
    );
    let mut ended = Value::Null;
    if started.ok {
        server.lua("game.speed=5 rcon.print(1)").await?;
        let waited = feed
            .until(server, "the clear job", 500.0, |f| {
                f.count("job_done") > done || f.count("job_failed") > failed
            })
            .await;
        server.lua("game.speed=1 rcon.print(1)").await?;
        if waited.is_err() {
            println!(
                "the job at the timeout: {}",
                server
                    .mod_lua("local r=storage.engineers[0] local j=r.job rcon.print(j and (j.kind..' stage '..tostring(j.stage)..' since '..tostring(j.since)..' now '..game.tick..' alive '..#(j.group or {})..' desc '..tostring(j.describe)) or 'no job')")
                    .await?
            );
        }
        waited?;
        ended = if feed.count("job_failed") > failed {
            feed.of("job_failed")
                .last()
                .map(|e| e["data"].clone())
                .unwrap_or_default()
        } else {
            feed.of("job_done")
                .last()
                .map(|e| e["data"].clone())
                .unwrap_or_default()
        };
    }
    println!("ended: {ended}");
    server
        .lua("script.on_nth_tick(1,nil) rcon.print(1)")
        .await?;
    let after = server.lua_json(HELD).await?;
    let left = num(
        server,
        "local n=0 for _,t in ipairs(storage.nest) do if t.valid then n=n+1 end end rcon.print(n)",
    )
    .await?;
    let low = num(server, "rcon.print(storage.low)").await?;
    let trace = server.lua("local lost=0 for _,t in ipairs(storage.own or {}) do lost=lost+(t.valid and (t.max_health-t.health) or 1e4) end local gone={} for i,t in ipairs(storage.own or {}) do if not t.valid then gone[#gone+1]=i end end print('destroyed own #'..table.concat(gone,',')) rcon.print(math.floor(storage.mind*10)/10 ..' '..storage.hull_ticks..' '..storage.fight_ticks..' '..storage.slow..' '..storage.stops..' '..math.floor(lost))").await?;
    if std::env::var("VA_TRACE").is_ok() {
        println!(
            "close: {}",
            server
                .lua("rcon.print(table.concat(storage.close or {},' | ')) storage.close=nil")
                .await?
        );
        println!(
            "path: {}",
            server
                .lua("rcon.print(table.concat(storage.path or {},' | ')) storage.path=nil")
                .await?
        );
    }
    if wide {
        println!("blame: {}", modl(server, "local t={} for _,x in ipairs(storage.vh.list) do t[x]=(t[x] or 0)+1 end local o={} for k,n in pairs(t) do o[#o+1]=k..' x'..n end table.sort(o) local gone={} for i,t in ipairs(storage.own or {}) do if not t.valid then gone[#gone+1]=i end end rcon.print(table.concat(o,'; ')..' | destroyed own #'..table.concat(gone,','))").await?);
    }
    let homed: Vec<f64> = server
        .lua("local s=game.surfaces[1] local v=s.find_entities_filtered{type={'car','spider-vehicle'}}[1] local c=s.find_entities_filtered{type='character'}[1] \
              if not (v and c) then rcon.print('1e9 1 1e9') return end local function d(a,b) return math.sqrt((a.x-b.x)^2+(a.y-b.y)^2) end \
              rcon.print(d(v.position,{x=4,y=6})..' '..(c.vehicle and 1 or 0)..' '..d(c.position,v.position))")
        .await?
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    println!("own: {}", server.lua("local gone={} for i,t in ipairs(storage.own or {}) do gone[#gone+1]=i..(t.valid and ('=ok '..math.floor(t.health)) or '=destroyed') end rcon.print(table.concat(gone,' '))").await?);
    let nums: Vec<f64> = trace
        .split_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    println!(
        "left {left}, lowest vehicle health {low:.2}, closest to a living nest or worm / ticks inside the hull / ticks fighting / ticks under 30% of top speed / stops / own structure health lost: {trace}, held before {before}, after {after}"
    );
    Ok(Fight {
        ended,
        refused: if started.ok {
            String::new()
        } else {
            started.error
        },
        left,
        low,
        mind: nums.first().copied().unwrap_or(0.0),
        hull_ticks: nums.get(1).copied().unwrap_or(0.0),
        home: homed.first().copied().unwrap_or(1e9),
        seated: homed.get(1).copied().unwrap_or(1.0),
        beside: homed.get(2).copied().unwrap_or(1e9),
        before,
        after,
    })
}
