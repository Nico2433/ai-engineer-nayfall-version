//! What fighting on foot costs.
use super::*;

/// One on-foot fight (clear with `on_foot`), health and shield measured every tick against what the estimate predicted.
pub(super) struct Foot {
    pub(super) name: &'static str,
    pub(super) armor: &'static str,
    pub(super) shields: u32,
    pub(super) guns: &'static str,
    pub(super) targets: &'static str,
}

pub(super) async fn foot_fight(
    server: &Server,
    feed: &mut Feed,
    f: &Foot,
) -> R<(f64, f64, Value, String)> {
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

pub(super) const SMG: &str = "{'submachine-gun','piercing-rounds-magazine',200}";
pub(super) const SETUPS: &[Foot] = &[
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
pub(super) async fn foot_cost(server: &Server) -> R<()> {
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
