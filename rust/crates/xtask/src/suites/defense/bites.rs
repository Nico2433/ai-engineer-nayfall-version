use super::*;

/// What an enemy does a second to a character that stands in it (its hit, the pool it leaves, what sticks), measured on the game,
/// against the mod's one reading of an attack (`threat.unit_dps`).
pub(super) async fn bites(server: &Server) -> R<()> {
    server.lua("rcon.print(1)").await?;
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(60, true)).await?;
    server
        .lua(
            "game.speed=10 storage.hits={} script.on_event(defines.events.on_entity_damaged,function(ev) if ev.entity==storage.dummy then \
             storage.hits[#storage.hits+1]={t=ev.tick,a=ev.final_damage_amount,o=ev.original_damage_amount,k=ev.damage_type.name} ev.entity.health=ev.entity.max_health end end) rcon.print(1)",
        )
        .await?;
    let mut wrong = Vec::new();
    for (enemy, distance, armor) in [
        ("small-biter", 2, ""),
        ("medium-biter", 2, "heavy-armor"),
        ("small-spitter", 10, ""),
        ("medium-spitter", 10, ""),
        ("medium-spitter", 10, "heavy-armor"),
        ("medium-worm-turret", 18, ""),
        ("big-worm-turret", 20, "heavy-armor"),
    ] {
        server
            .lua(&format!(
                "local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{{area={{{{-60,-60}},{{60,60}}}}}}) do if x.valid and x.type~='character' then x.destroy() end end \
                 if storage.dummy and storage.dummy.valid then storage.dummy.destroy() end local d=s.create_entity{{name='character',position={{0,0}},force='player'}} \
                 if '{armor}'~='' then d.get_inventory(defines.inventory.character_armor).insert{{name='{armor}'}} end storage.dummy=d storage.hits={{}} \
                 local u=s.create_entity{{name='{enemy}',position={{{distance},0}},force='enemy'}} if u.commandable then u.commandable.set_command{{type=defines.command.attack,target=d,distraction=defines.distraction.none}} end rcon.print(1)"
            ))
            .await?;
        tokio::time::sleep(std::time::Duration::from_secs(8)).await;
        let got = server
            .lua("local h=storage.hits local sum,kinds=0,{} if #h==0 then rcon.print('0 0 none') return end local from=h[1].t+900 for _,x in ipairs(h) do if x.t>=from then sum=sum+x.a end local k=x.k..' '..string.format('%.2f of %.2f',x.a,x.o) kinds[k]=(kinds[k] or 0)+1 end \
                  local o={} for k,n in pairs(kinds) do o[#o+1]=k..' x'..n end table.sort(o) local secs=(game.tick-from)/60 rcon.print(string.format('%.2f %.0f ',sum/secs,secs)..table.concat(o,'; '))")
            .await?;
        let mut words = got.trim().splitn(3, ' ');
        let measured: f64 = words.next().unwrap_or("0").parse().unwrap_or(0.0);
        let computed = num_mod(
            server,
            &format!(
                "local T=mod('threat') local r='{armor}'~='' and T.resistances(prototypes.item['{armor}']) or {{}} rcon.print(T.unit_dps(prototypes.entity['{enemy}'],r,true))"
            ),
        )
        .await?;
        println!("bites {enemy} {armor}: measured {measured:.2} a second, read {computed:.2}; {got}");
        // (A worm's spits come at uneven times that no prototype field tells: a wider margin for it.)
        let margin = if enemy.contains("worm") { 0.3 } else { 0.2 };
        if measured <= 0.0 || (computed - measured).abs() > margin * measured {
            wrong.push(format!("{enemy} {armor}: measured {measured:.1}, read {computed:.1}"));
        }
    }
    check!("defense/bites", wrong.is_empty(), "{wrong:?}");
    // The modifier goes in before the resistances: a medium spit (1 x 24) on a flat 3 and 20% lands as (24 - 3) x 0.8.
    let flat_hit = num_mod(
        server,
        "local T=mod('threat') rcon.print(T.per_shot(T.bite(prototypes.entity['medium-spitter']),T.resistances(prototypes.entity['artillery-turret'])))",
    )
    .await?;
    check!(
        "defense/bites",
        (flat_hit - 16.8).abs() < 0.01,
        "a flat resistance bites the hit after the modifier: {flat_hit}"
    );
    // The one that matters most of a small biter and a medium spitter, as near each, is the spitter.
    let first = modl(
        server,
        "local T=mod('threat') local s=game.surfaces[1] for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
         local l={s.create_entity{name='small-biter',position={8,0},force='enemy'},s.create_entity{name='medium-spitter',position={-8,0},force='enemy'}} \
         local best=T.priority(l,{x=0,y=0},{}) rcon.print(best.name)",
    )
    .await?;
    check_eq!("defense/bites", first.trim(), "medium-spitter", "the target picked");
    Ok(())
}
