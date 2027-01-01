//! Which walks to a turret are its reload, and which an errand judged on the way.
use super::*;

/// What a walk to a turret came to: the engineer's lowest health, how near a behemoth that moves it came, the turrets' rounds and
/// how often upkeep set out.
async fn reload_watch(server: &Server, looks: usize) -> R<(i64, i64, String, i64)> {
    const AT: &str = "local s=game.surfaces[1] local e=storage.engineers[0].entity local o={} for _,t in ipairs(storage.turrets) do local x=t.get_inventory(defines.inventory.turret_ammo)[1] o[#o+1]=x.valid_for_read and (x.name:match('^%a+')..':'..x.count) or 'none:0' end local n=0 for _,l in ipairs(storage.job_log or {}) do if l:find(' start upkeep ') then n=n+1 end end if not (e and e.valid) then rcon.print('0 0 '..n..' '..table.concat(o,',')) return end local near=999 for _,b in pairs(storage.way or {}) do if b.valid then near=math.min(near,((e.position.x-b.position.x)^2+(e.position.y-b.position.y)^2)^0.5) end end rcon.print(math.floor(e.health)..' '..math.floor(near)..' '..n..' '..table.concat(o,','))";
    let (mut health, mut near, mut rounds, mut starts) = (9999, 999, String::new(), 0);
    for _ in 0..looks {
        let at = modl(server, AT).await?;
        let words: Vec<&str> = at.split_whitespace().collect();
        health = health.min(words.first().and_then(|x| x.parse().ok()).unwrap_or(0));
        near = near.min(words.get(1).and_then(|x| x.parse().ok()).unwrap_or(0));
        starts = words.get(2).and_then(|x| x.parse().ok()).unwrap_or(0);
        rounds = words.get(3).unwrap_or(&"").to_string();
        wait_ticks(server, 30).await?;
    }
    Ok((health, near, rounds, starts))
}

/// The engineer, its pack and the turrets of its own at `at`, each with `loaded` rounds; `enemies`: what stands where (Lua).
async fn reload_scene(server: &Server, pack: &str, at: &str, loaded: u32, enemies: &str) -> R<()> {
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() r.rests=nil r.built=r.built or {{}} r.defense={{kit_on=false}} storage.job_log=nil \
             s.request_to_generate_chunks({{0,0}},5) s.force_generate_chunk_requests() game.forces.player.chart(s,{{{{-128,-128}},{{128,128}}}}) {pack} \
             storage.turrets={{}} for i,p in ipairs({{{at}}}) do local t=s.create_entity{{name='gun-turret',position=p,force='player'}} t.destructible=false if {loaded}>0 then t.insert{{name='firearm-magazine',count={loaded}}} end r.built[t.unit_number]=t storage.turrets[i]=t end \
             storage.way={{}} {enemies} rcon.print(1)"
        ),
    )
    .await?;
    Ok(())
}

/// A low turret with nothing near it, behemoths on the way there: no reload of one that is fighting, so the way is judged as any
/// errand's, and nobody goes.
pub(super) async fn reload_quiet(server: &Server) -> R<()> {
    let case = "defense/reloadquiet";
    let _feed = world(server).await?;
    reload_scene(
        server,
        "e.insert{name='firearm-magazine',count=100}",
        "{110,0}",
        0,
        "for i=1,4 do local b=s.create_entity{name='behemoth-biter',position={58+i,6},force='enemy'} b.commandable.set_command{type=defines.command.stop,distraction=defines.distraction.by_enemy} storage.way[i]=b end",
    )
    .await?;
    let (health, near, rounds, starts) = reload_watch(server, 80).await?;
    println!(
        "reload quiet: health {health}, nearest {near}, rounds {rounds}, upkeep set out {starts} times"
    );
    check!(
        case,
        health >= 250 && near >= 25,
        "it doesn't walk in among them for a quiet turret: health {health}, {near} tiles"
    );
    Ok(())
}

/// A turret under fire and out of rounds still gets its reload past what attacks it.
pub(super) async fn reload_fire(server: &Server) -> R<()> {
    let case = "defense/reloadfire";
    let _feed = world(server).await?;
    reload_scene(
        server,
        "e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'} e.get_inventory(defines.inventory.character_ammo).insert{name='firearm-magazine',count=50} e.insert{name='firearm-magazine',count=100}",
        "{30,0}",
        0,
        "for i=1,3 do local b=s.create_entity{name='small-biter',position={36,i-3},force='enemy'} b.commandable.set_command{type=defines.command.attack,target=storage.turrets[1],distraction=defines.distraction.none} end",
    )
    .await?;
    let (health, _, rounds, starts) = reload_watch(server, 40).await?;
    println!("reload fire: health {health}, rounds {rounds}, upkeep set out {starts} times");
    check!(
        case,
        rounds != "none:0" && health > 0,
        "the turret they attack is loaded: {rounds}, health {health}"
    );
    Ok(())
}

/// Better rounds: the turret the loaded ones can't hold is loaded from its far side; the quiet one, behemoths on the way to it, is
/// not walked to.
pub(super) async fn reload_better(server: &Server) -> R<()> {
    let case = "defense/reloadbetter";
    let _feed = world(server).await?;
    reload_scene(
        server,
        "e.get_inventory(defines.inventory.character_armor).insert{name='power-armor-mk2'} e.insert{name='piercing-rounds-magazine',count=100}",
        "{-4,-25},{0,58}",
        11,
        "for _,t in ipairs(storage.turrets) do t.disabled_by_script=true end local u=s.create_entity{name='behemoth-biter',position={-7,-25},force='enemy'} u.disabled_by_script=true \
         for i=1,8 do local w=s.create_entity{name='behemoth-biter',position={5+i,20},force='enemy'} w.disabled_by_script=true storage.way[i]=w end r.defense.next_better=0",
    )
    .await?;
    let (health, near, rounds, starts) = reload_watch(server, 80).await?;
    println!(
        "reload better: health {health}, nearest {near}, rounds {rounds}, upkeep set out {starts} times"
    );
    check!(
        case,
        near >= 15,
        "it doesn't walk in among them for the quiet turret: health {health}, {near} tiles, {rounds}"
    );
    check!(
        case,
        rounds.starts_with("piercing:"),
        "the turret under fire got the better rounds: {rounds}"
    );
    Ok(())
}
