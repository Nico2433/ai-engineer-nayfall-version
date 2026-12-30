use super::*;

/// Better turret ammo waits while something else needs doing, its plates are set smelting and not stood at, and it comes first
/// against what the loaded rounds can't hurt.
pub(super) async fn upgrade_waits(server: &Server) -> R<()> {
    let case = "defense/upgradewaits";
    let _feed = world(server).await?;
    // A radar with no power (an owner's goal keeps upkeep running, so it is one to be seen to), weak turrets, everything for the better
    // rounds but their steel.
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() r.built=r.built or {{}} \
             local function own(c) r.built[c.unit_number]=c return c end \
             local c=own(s.create_entity{{name='steel-chest',position={{4.5,0.5}},force='player'}}) \
             for _,n in ipairs({{'iron-plate','copper-plate','coal'}}) do c.insert{{name=n,count=400}} end c.insert{{name='stone-furnace',count=2}} \
             e.insert{{name='iron-plate',count=400}} e.insert{{name='copper-plate',count=200}} e.insert{{name='coal',count=20}} \
             storage.dark=own(s.create_entity{{name='radar',position={{-12,0}},force='player'}}) own(s.create_entity{{name='small-electric-pole',position={{-9.5,0.5}},force='player'}}) \
             local weak=own(s.create_entity{{name='electric-energy-interface',position={{-9,-1}},force='player'}}) weak.power_usage=0 weak.power_production=500 weak.electric_buffer_size=10000 weak.energy=0 \
             storage.goals=storage.goals or {{}} storage.goals[0]=storage.goals[0] or {{list={{}}}} table.insert(storage.goals[0].list,{{id='g999',status='COMPLETE',surface=s.name,item='x',origin='PLAYER',tasks={{}},trace={{}},evaluated=game.tick+10000000}}) \
             storage.weak={{}} for i,p in ipairs({{{{-4,3}},{{-4,-3}}}}) do local t=own(s.create_entity{{name='gun-turret',position=p,force='player'}}) t.insert{{name='firearm-magazine',count=11}} storage.weak[i]=t end r.auto=r.auto or {{}} r.auto.ammo_at=0 r.defense=r.defense or {{}} r.defense.next_better=game.tick+60 rcon.print(1)"
        ),
    )
    .await?;
    let busy = "local r=storage.engineers[0] local d=mod('jobs').describe(r) local q=r.entity.crafting_queue_size>0 and r.entity.crafting_queue[1].recipe or '' rcon.print((r.job and tostring(r.job.describe):find('turret') and tostring(r.job.describe)..' / '..tostring(d and d.doing) or '')..(q=='piercing-rounds-magazine' and ' crafting' or ''))";
    for _ in 0..10 {
        let now = modl(server, busy).await?;
        check!(
            case,
            now.trim().is_empty(),
            "it waits while power is down: {now}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    // A behemoth at the turrets, which yellow rounds do nothing to: now, drill or not.
    modl(
        server,
        "local u=game.surfaces[1].create_entity{name='behemoth-biter',position={-30,-8},force='enemy'} u.disabled_by_script=true storage.foe=u rcon.print(1)",
    )
    .await?;
    server
        .until("it starts for the attack", 60.0, async || {
            Ok((!modl(server, busy).await?.trim().is_empty()).then_some(()))
        })
        .await?;
    modl(server, "storage.dark.destroy() rcon.print(1)").await?;
    // Short of iron for all that was planned, with enough for a turret at a time: made by shares, the turret nearest the behemoth
    // first. Waited for in game ticks: it is minutes of smelting and hand-crafting.
    let mut stood = String::new();
    let mut first = String::new();
    server.lua("game.speed=20 rcon.print(1)").await?;
    let deadline = tick(server).await? + 90_000;
    server
        .until("the better ammo in both turrets", 1200.0, async || {
            let now = modl(server, busy).await?;
            if now.contains("from the stone-furnace") {
                stood = now;
            }
            let loaded = modl(server, "local o={} for _,t in ipairs(storage.weak) do local s=t.get_inventory(defines.inventory.turret_ammo)[1] o[#o+1]=s.valid_for_read and s.name or 'none' end rcon.print(table.concat(o,','))").await?.trim().to_string();
            if first.is_empty() && loaded.contains("piercing") {
                first = loaded.clone();
            }
            if tick(server).await? > deadline {
                return Err(format!("not both loaded in 90000 ticks: {loaded}"));
            }
            Ok((loaded == "piercing-rounds-magazine,piercing-rounds-magazine").then_some(()))
        })
        .await?;
    // (Both shares may go in on one trip, between two looks of this test.)
    check!(
        case,
        first != "piercing-rounds-magazine,firearm-magazine",
        "the turret nearest the behemoth no later than the other: {first}"
    );
    check!(
        case,
        stood.is_empty(),
        "it never stands at a furnace: {stood}"
    );
    // A turret with a behemoth at it is loaded only from where nothing reaches, else not at all: the other is served.
    modl(server, &format!("game.speed=1 local r=storage.engineers[0] local e={E} local s=e.surface mod('jobs').cancel(r) storage.foe.destroy() \
        while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end r.crafts=nil \
        for i,p in ipairs({{{{-4,25}},{{-4,-25}}}}) do storage.weak[i].destroy() local t=s.create_entity{{name='gun-turret',position=p,force='player'}} t.insert{{name='firearm-magazine',count=11}} t.disabled_by_script=true r.built[t.unit_number]=t storage.weak[i]=t end \
        e.teleport({{0,0}}) e.clear_items_inside() e.insert{{name='piercing-rounds-magazine',count=60}} \
        storage.foes={{}} for i,p in ipairs({{{{-7,-25}},{{5,-25}}}}) do local u=s.create_entity{{name='behemoth-biter',position=p,force='enemy'}} u.disabled_by_script=true storage.foes[i]=u end \
        r.defense.choice,r.defense.next_better=nil,0 rcon.print(1)")).await?;
    let near = "local e=storage.engineers[0].entity local m=1000 for _,u in ipairs(storage.foes) do if u.valid then local p,q=e.position,u.position m=math.min(m,math.sqrt((p.x-q.x)^2+(p.y-q.y)^2)) end end local o={} for _,t in ipairs(storage.weak) do local s=t.get_inventory(defines.inventory.turret_ammo)[1] o[#o+1]=s.valid_for_read and s.name:match('^%a+') or 'none' end rcon.print(math.floor(m)..' '..table.concat(o,','))";
    let mut closest = 1000;
    // (The behemoth left by the second turret would cost a body on its far side more than work takes on: no walk there is begun, look after
    // look. Gone, it is loaded; and so it is with one there again and armour on that it does the body little through.)
    for (want, gone, ticks) in [
        ("piercing,firearm", "", 0),
        (
            "piercing,firearm",
            "storage.foes[2].destroy() storage.engineers[0].defense.next_better=0 ",
            1800,
        ),
        (
            "piercing,piercing",
            "storage.foes[1].destroy() storage.engineers[0].defense.next_better=0 ",
            0,
        ),
        (
            "piercing,piercing",
            "local t=storage.weak[2] local v=t.get_inventory(defines.inventory.turret_ammo) v.clear() v.insert{name='firearm-magazine',count=11} \
             local u=game.surfaces[1].create_entity{name='behemoth-biter',position={-7,-25},force='enemy'} u.disabled_by_script=true storage.foes[1]=u \
             local r=storage.engineers[0] r.entity.teleport({0,0}) r.entity.get_inventory(defines.inventory.character_armor).insert{name='power-armor-mk2'} \
             r.entity.insert{name='piercing-rounds-magazine',count=40} r.defense.next_better=0 ",
            0,
        ),
    ] {
        modl(server, &format!("{gone}rcon.print(1)")).await?;
        let until = tick(server).await? + ticks;
        let mut walked = String::new();
        server
            .until(want, 120.0, async || {
                let now = modl(server, near).await?;
                let (d, loaded) = now.trim().split_once(' ').ok_or("no reading")?;
                closest = closest.min(d.parse::<i32>().map_err(|e| e.to_string())?);
                if ticks > 0 {
                    let job = modl(server, "local j=storage.engineers[0].job local s=j and j.steps and j.steps[1] rcon.print(s and s.action=='walk_to' and serpent.line(s) or '')").await?;
                    walked.push_str(job.trim());
                }
                Ok((loaded == want && tick(server).await? >= until).then_some(()))
            })
            .await?;
        check!(
            case,
            walked.is_empty(),
            "a walk to the far side by the behemoth: {walked}"
        );
    }
    check!(
        case,
        closest >= 9,
        "never within a behemoth's reach: {closest} tiles"
    );
    Ok(())
}

/// With other work to do, better rounds are made only when the group the polluting nests send would beat the turrets on its side by
/// the time they are ready; rounds the base already has are taken whenever.
pub(super) async fn upgrade_ahead(server: &Server) -> R<()> {
    let case = "defense/upgradeahead";
    let _feed = world(server).await?;
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() r.built=r.built or {{}} \
             local function own(c) r.built[c.unit_number]=c return c end \
             storage.stock=own(s.create_entity{{name='steel-chest',position={{4.5,0.5}},force='player'}}) \
             e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor-mk2'}} \
             e.insert{{name='iron-plate',count=400}} e.insert{{name='copper-plate',count=200}} e.insert{{name='coal',count=20}} e.insert{{name='stone-furnace',count=2}} \
             storage.weak={{}} for i,p in ipairs({{{{-4,3}},{{-4,-3}}}}) do local t=own(s.create_entity{{name='gun-turret',position=p,force='player'}}) t.insert{{name='firearm-magazine',count=11}} storage.weak[i]=t end \
             local n=s.create_entity{{name='biter-spawner',position={{-70,0}},force='enemy'}} s.pollute(n.position,2000) e.force.set_ammo_damage_modifier('bullet',0) e.force.set_turret_attack_modifier('gun-turret',0) rcon.print(1)"
        ),
    )
    .await?;
    // One look of the upkeep's, with keep-busy at other work; what it started, undone again.
    let look = async |evolution: f64| {
        modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e=r.entity game.forces.enemy.set_evolution_factor({evolution},e.surface) \
                 mod('jobs').cancel(r) storage.keep_busy=storage.keep_busy or {{}} storage.keep_busy[0]=true r.auto={{}} \
                 local d=r.defense d.next_better=0 d.smelting_till=nil d.evo_mark=nil d.choice=nil \
                 local up=mod('combat.ammo_upgrade') up.upgrade(r,e,storage.weak) for _=1,2 do if d.choice then d.next_better=0 up.upgrade(r,e,storage.weak) end end \
                 local out=r.job and tostring(r.job.describe) or (e.crafting_queue_size>0 and 'crafting') or 'nothing' \
                 mod('jobs').cancel(r) while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end r.crafts=nil \
                 storage.keep_busy[0]=nil r.auto=nil rcon.print(out)"
            ),
        )
        .await
    };
    let small = look(0.05).await?;
    check!(
        case,
        small.starts_with("nothing"),
        "yellow rounds hold the small biters: other work goes first: {small}"
    );
    let medium = look(0.6).await?;
    check!(
        case,
        !medium.starts_with("nothing"),
        "they won't hold the medium ones: started ahead of the attack: {medium}"
    );
    // A turret destroyed or mined between the choice's looks - either of the two - raises nothing, and the one left is still weighed.
    // (The upkeep's own list of turrets is fresh at every look: only the choice's is old.)
    for gone in [2, 1] {
        let out = modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e=r.entity game.forces.enemy.set_evolution_factor(0.6,e.surface) \
                 mod('jobs').cancel(r) storage.keep_busy=storage.keep_busy or {{}} storage.keep_busy[0]=true r.auto={{}} \
                 local d=r.defense d.next_better=0 d.smelting_till=nil d.evo_mark=nil d.choice=nil \
                 local up=mod('combat.ammo_upgrade') up.upgrade(r,e,storage.weak) d.next_better=0 up.upgrade(r,e,storage.weak) \
                 local planned=d.choice and d.choice.plan and d.choice.plan.name \
                 local t=storage.weak[{gone}] local at=t.position t.destroy() d.next_better=0 \
                 local left={{storage.weak[3-{gone}]}} local ok,err=pcall(up.upgrade,r,e,left) \
                 for _=1,2 do if ok and d.choice then d.next_better=0 ok,err=pcall(up.upgrade,r,e,left) end end \
                 local out=r.job and tostring(r.job.describe) or (e.crafting_queue_size>0 and 'crafting') or 'nothing' \
                 mod('jobs').cancel(r) while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end r.crafts=nil d.choice=nil \
                 storage.keep_busy[0]=nil r.auto=nil \
                 local n=e.surface.create_entity{{name='gun-turret',position=at,force='player'}} n.insert{{name='firearm-magazine',count=11}} storage.weak[{gone}]=n \
                 rcon.print(tostring(planned)..' | '..tostring(ok)..' | '..(ok and out or tostring(err)))"
            ),
        )
        .await?;
        check!(
            case,
            out.starts_with("piercing-rounds-magazine | true | ")
                && !out.trim().ends_with("| nothing"),
            "turret {gone} of the choice gone: no error, and the other still gets better rounds: {out}"
        );
    }
    modl(
        server,
        "storage.stock.insert{name='piercing-rounds-magazine',count=50} rcon.print(1)",
    )
    .await?;
    let made = look(0.05).await?;
    check!(
        case,
        made.contains("fetching piercing-rounds-magazine"),
        "rounds the base has are taken whenever: {made}"
    );
    Ok(())
}
