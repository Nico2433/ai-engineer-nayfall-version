use super::*;
use std::time::Duration;

/// The engineer at home with a gun and magazines, four empty turrets of its own 50 tiles off.
async fn scene(server: &Server) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface e.force.reset() mod('jobs').cancel(r) r.job=nil r.built=r.built or {{}} r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 game.forces.enemy.set_evolution_factor(0.3,s) \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} e.insert{{name='submachine-gun'}} e.insert{{name='piercing-rounds-magazine',count=300}} \
         storage.t={{}} for i=1,4 do local t=s.create_entity{{name='gun-turret',position={{50,(i-1)*3}},force='player'}} r.built[t.unit_number]=t storage.t[i]=t end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// `n` biters of `kind` at the turrets; `still`: they stand and bite nothing.
async fn biters(server: &Server, kind: &str, n: i32, x: i32, still: bool) -> R<()> {
    modl(server, &format!(
        "storage.b={{}} for i=1,{n} do local u=game.surfaces[1].create_entity{{name='{kind}',position={{{x},i*2-9}},force='enemy'}} u.disabled_by_script={still} u.commandable.set_command{{type=defines.command.attack,target=storage.t[1+i%4],distraction=defines.distraction.by_enemy}} storage.b[i]=u end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// "x alive loaded turrets biters".
async fn state(server: &Server) -> R<(i64, bool, i64, i64, i64)> {
    let out = modl(server, "local e=storage.engineers[0].entity local alive=e and e.valid local l,t,b=0,0,0 for _,x in ipairs(storage.t) do if x.valid then t=t+1 if x.get_item_count('piercing-rounds-magazine')>0 then l=l+1 end end end for _,u in ipairs(storage.b or {}) do if u.valid then b=b+1 end end rcon.print((alive and math.floor(e.position.x) or -1)..' '..tostring(alive and 1 or 0)..' '..l..' '..t..' '..b)").await?;
    let v: Vec<i64> = out
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    match v[..] {
        [x, a, l, t, b] => Ok((x, a == 1, l, t, b)),
        _ => Err(format!("no reading: {out}")),
    }
}

/// How many of the turrets hold some of `ammo`.
async fn state_of(server: &Server, ammo: &str) -> R<i64> {
    let out = modl(server, &format!("local n=0 for _,t in ipairs(storage.t) do if t.valid and t.get_item_count('{ammo}')>0 then n=n+1 end end rcon.print(n)")).await?;
    out.trim().parse().map_err(|_| format!("no reading: {out}"))
}

/// A turret reload is a walk asked about: not into what neither the engineer nor its turrets come through.
pub(super) async fn overrun(server: &Server) -> R<()> {
    let case = "defense/overrun";
    let mut feed = kitnext::world(server).await?;

    // Three big biters at the turrets: it stays, says so once, and loads them once the biters are gone.
    scene(server).await?;
    biters(server, "big-biter", 3, 57, true).await?;
    feed.poll().await?;
    let told = feed.count("defense_ammo_short");
    wait_ticks(server, 900).await?;
    let (x, alive, loaded, ..) = state(server).await?;
    feed.poll().await?;
    check!(
        case,
        alive && x < 10 && loaded == 0,
        "it stays home: at x {x}, alive {alive}, {loaded} loaded"
    );
    check_eq!(
        case,
        feed.count("defense_ammo_short") - told,
        1,
        "said once"
    );
    modl(
        server,
        "for _,u in ipairs(storage.b) do u.destroy() end rcon.print(1)",
    )
    .await?;
    server
        .until(case, 120.0, async || {
            Ok((state(server).await?.2 == 4).then_some(()))
        })
        .await?;

    // Eight medium ones at four turrets, which may fall before it gets there: it lives, as one that never set out does (the same
    // scene with turrets that aren't its own).
    for owned in [false, true] {
        scene(server).await?;
        if !owned {
            modl(server, "storage.engineers[0].built={} rcon.print(1)").await?;
        }
        biters(server, "medium-biter", 8, 74, false).await?;
        let until = tick(server).await? + 2400;
        server
            .until(case, 120.0, async || {
                let (_, alive, _, turrets, b) = state(server).await?;
                Ok(
                    (!alive || b == 0 || turrets == 0 && tick(server).await? >= until)
                        .then_some(()),
                )
            })
            .await?;
        check!(
            case,
            state(server).await?.1,
            "alive at 8 medium biters, its own turrets: {owned}"
        );
    }

    // The answer turns while it walks: it turns back.
    scene(server).await?;
    server
        .until_every(case, 60.0, Duration::from_millis(50), async || {
            Ok((state(server).await?.0 >= 8).then_some(()))
        })
        .await?;
    biters(server, "big-biter", 3, 57, true).await?;
    let mut far = 0;
    let until = tick(server).await? + 900;
    server
        .until(case, 120.0, async || {
            far = far.max(state(server).await?.0);
            Ok((tick(server).await? >= until).then_some(()))
        })
        .await?;
    let (_, alive, loaded, ..) = state(server).await?;
    let job = modl(
        server,
        "local j=storage.engineers[0].job rcon.print(tostring(j and j.describe))",
    )
    .await?;
    check!(
        case,
        alive && far < 40 && loaded == 0 && !job.contains("turret"),
        "it turned back: farthest x {far}, alive {alive}, {loaded} loaded, job {job}"
    );

    // Turrets dry, nothing left to make rounds from in the pack: the plates are in its own chest, then steel lies finished in a
    // furnace of its own.
    scene(server).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() storage.b={{}} \
         local function own(n,x,y) local c=s.create_entity{{name=n,position={{x,y}},force='player'}} r.built[c.unit_number]=c return c end \
         for i,t in ipairs(storage.t) do if i<3 then t.teleport({{8,i*6-9}}) else t.destroy() end end \
         storage.box=own('steel-chest',-4.5,0.5) storage.box.insert{{name='iron-plate',count=400}} rcon.print(1)"
    ))
    .await?;
    server
        .until("rounds from the plates in its chest", 120.0, async || {
            Ok((state_of(server, "firearm-magazine").await? == 2).then_some(()))
        })
        .await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface e.force.recipes['piercing-rounds-magazine'].enabled=true \
         storage.box.insert{{name='copper-plate',count=400}} local f=s.create_entity{{name='stone-furnace',position={{-4,6}},force='player'}} r.built[f.unit_number]=f \
         f.get_output_inventory().insert{{name='steel-plate',count=50}} e.clear_items_inside() for _,t in ipairs(storage.t) do if t.valid then t.get_inventory(defines.inventory.turret_ammo).clear() end end rcon.print(1)"
    ))
    .await?;
    server
        .until("better rounds with the finished steel", 120.0, async || {
            Ok((state_of(server, "piercing-rounds-magazine").await? >= 1).then_some(()))
        })
        .await?;
    Ok(())
}
