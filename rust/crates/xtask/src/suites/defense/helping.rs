//! Helping who it follows: whose hits on a nest or a worm say that they are attacking (knowledge/struck). `CASE=struck`.
use super::*;

mod audit;
mod step;
use step::{firing, hold, wait_ticks};

/// Engineer 0 follows engineer 1, a worm and a nest side by side and a nest far off; each look starts with nothing remembered.
const SCENE: &str = "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local s=e.surface mod('jobs').cancel(r) r.job=nil \
  local function enemy(n,x) local u=s.create_entity{name=n,position={x,30},force='enemy'} u.disabled_by_script=true return u end \
  storage.worm,storage.nest,storage.far=enemy('small-worm-turret',30),enemy('biter-spawner',45),enemy('biter-spawner',100) \
  mod('jobs').start(r,'follow',{engineer='1'}) rcon.print(r.job and r.job.kind or 'no job')";

/// What `body` is told after `hit` was done: the names of the group, sorted, or "none".
fn look(hit: &str, body: &str) -> String {
    format!(
        "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local worm,K=storage.worm,mod('struck') storage.struck=nil \
         {hit} local g=K.by({body},600) local out={{}} for _,u in ipairs(g or {{}}) do out[#out+1]=u.name end table.sort(out) \
         rcon.print(g and table.concat(out,',') or 'none')"
    )
}

async fn struck(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-struck"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.game
        .test_engineer(1, 1, Some("Second"), Some((0.0, 4.0)))
        .await?;
    feed.poll().await?;
    hold(server).await?;
    let job = modl(server, SCENE).await?;
    check_eq!(
        "defense/struck",
        job.trim(),
        "follow",
        "it follows the other"
    );
    let both = "biter-spawner,small-worm-turret";
    let turret = "K.note(worm,{valid=true,type='ammo-turret',last_user={index=7}})";
    let player = "{unit_number=f.unit_number,player={index=7},surface=f.surface,force=f.force}";
    for (what, hit, body, want) in [
        (
            "the followed one hits the worm: it and the nest by it, not the far one",
            "worm.damage(1,'player','physical',f,f)",
            "f",
            both,
        ),
        (
            "its own hit is not the followed one's",
            "worm.damage(1,'player','physical',e,e)",
            "f",
            "none",
        ),
        ("a turret of their player's", turret, player, both),
        ("a turret of nobody's that is theirs", turret, "f", "none"),
        (
            "the vehicle they are in",
            "local car=e.surface.create_entity{name='car',position={-8,4},force='player'} car.set_driver(f) worm.damage(1,'player','physical',car,car) car.destroy()",
            "f",
            both,
        ),
    ] {
        let got = modl(server, &look(hit, body)).await?;
        check_eq!("defense/struck", got.trim(), want, "{what}");
    }
    let got = modl(server, &look("worm.damage(1,'player','physical',f,f)", "f")).await?;
    check_eq!("defense/struck", got.trim(), both, "hit again");
    // A hit on what was hit already counts from now, in the reading made before it too.
    wait_ticks(server, 30).await?;
    let got = modl(server, "local f=storage.engineers[1].entity storage.worm.damage(1,'player','physical',f,f) rcon.print(mod('struck').by(f,10) and 'some' or 'none')").await?;
    check_eq!(
        "defense/struck",
        got.trim(),
        "some",
        "hit again within one reading"
    );
    wait_ticks(server, 601).await?;
    let got = modl(server, "local o=storage.engineers[1] rcon.print(mod('struck').by(o.entity,600) and 'some' or 'none')").await?;
    check_eq!(
        "defense/struck",
        got.trim(),
        "none",
        "601 ticks without a hit of theirs"
    );
    // A worm they are still at stays in the group when an older hit beside it has run out.
    let got = modl(server, "local f=storage.engineers[1].entity storage.struck=nil storage.worm.damage(1,'player','physical',f,f) rcon.print(1)").await?;
    check_eq!("defense/struck", got.trim(), "1", "the first of the two");
    wait_ticks(server, 400).await?;
    let second = "local f=storage.engineers[1].entity storage.nest.damage(1,'player','physical',f,f) local n={} for _,u in ipairs(mod('struck').by(f,600) or {}) do n[#n+1]=u.name end table.sort(n) rcon.print(table.concat(n,','))";
    let got = modl(server, second).await?;
    check_eq!("defense/struck", got.trim(), both, "both hit");
    wait_ticks(server, 300).await?;
    let got = modl(server, second).await?;
    check_eq!(
        "defense/struck",
        got.trim(),
        both,
        "the older hit ran out, the newer goes on"
    );
    wait_ticks(server, 601).await?;
    // Who hit nothing for that long is let go of, his reading with him, where another's new hit is told.
    let got = modl(server, "local e,f=storage.engineers[0].entity,storage.engineers[1].entity storage.far.damage(1,'player','physical',e,e) \
        local k='body:'..f.unit_number rcon.print((storage.struck.hits[k] or storage.struck.read[k]) and 'kept' or 'gone')").await?;
    check_eq!(
        "defense/struck",
        got.trim(),
        "gone",
        "stale hits of another"
    );
    let got = modl(server, "local r,o=storage.engineers[0],storage.engineers[1] mod('jobs').cancel(r) r.job=nil \
        storage.worm.damage(1,'player','physical',o.entity,o.entity) rcon.print(storage.struck and 'kept' or 'nothing')").await?;
    check_eq!(
        "defense/struck",
        got.trim(),
        "nothing",
        "with nobody following anybody"
    );
    Ok(())
}

/// Engineer 0, a rocket launcher and a submachine gun, follows engineer 1 (no gun) up to a medium worm with a nest behind it. Both
/// stand still on their own (disabled): only what the engineer does moves their health, and the followed one's hits are told by hand.
const HELP: &str = "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local s=e.surface mod('jobs').cancel(r) r.job=nil r.defense={kit_on=false} \
  e.teleport({-10,0}) f.teleport({6,0}) e.clear_items_inside() f.clear_items_inside() e.health=e.max_health \
  e.insert{name='heavy-armor'} e.insert{name='rocket-launcher'} e.insert{name='submachine-gun'} e.insert{name='rocket',count=40} e.insert{name='firearm-magazine',count=50} \
  local function enemy(n,x,y) local u=s.create_entity{name=n,position={x,y},force='enemy'} u.disabled_by_script=true return u end \
  storage.worm,storage.nest=enemy('medium-worm-turret',36,0),enemy('biter-spawner',33,9) storage.near=99 \
  mod('jobs').start(r,'follow',{engineer='1'}) rcon.print(1)";

/// What stands: health of the worm and the nest (0 gone), rounds left, how near the engineer has come to the worm, and to the other.
const STATE: &str = "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local U=mod('util') \
  local function hp(x) return x.valid and x.health or 0 end if storage.worm.valid then storage.near=math.min(storage.near,U.distance(e.position,storage.worm.position)) end \
  local mags=0 for _,i in ipairs{e.get_main_inventory(),e.get_inventory(defines.inventory.character_ammo)} do for k=1,#i do local s=i[k] if s.valid_for_read and s.name=='firearm-magazine' then mags=mags+(s.count-1)*10+s.ammo end end end \
  local far={} for _,u in ipairs(s_biters()) do far[#far+1]=math.floor(U.distance(e.position,u.position)) end \
  rcon.print(helpers.table_to_json{x=e.position.x,worm=hp(storage.worm),nest=hp(storage.nest),rockets=e.get_item_count('rocket'),bullets=mags,near=storage.near,off=U.distance(e.position,f.position),biters=#s_biters(),gun=e.selected_gun_index,at=e.shooting_state.position,shoot=e.shooting_state.state,far=far})";

async fn state(server: &Server) -> R<Value> {
    let lua = STATE.replace(
        "s_biters()",
        "e.surface.find_entities_filtered{type='unit',force='enemy'}",
    );
    modj(server, &lua).await
}

/// The followed one's hit on whatever of the two still stands, the worm first: their being at it.
const THEY_HIT: &str = "local f=storage.engineers[1].entity local t=storage.worm.valid and storage.worm or storage.nest \
  if t.valid then t.damage(1,'player','physical',f,f) end rcon.print(1)";

async fn helping(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-helping"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.game
        .test_engineer(1, 1, Some("Second"), Some((6.0, 0.0)))
        .await?;
    feed.poll().await?;
    hold(server).await?;
    modl(server, HELP).await?;
    // Nobody has hit anything: it follows, and fires at neither.
    wait_ticks(server, 240).await?;
    let quiet = state(server).await?;
    check!(
        "defense/helping",
        quiet["worm"].as_f64() >= Some(500.0)
            && quiet["nest"].as_f64() >= Some(350.0)
            && quiet["rockets"] == json!(40),
        "not a shot at a nest nobody hit: {quiet}"
    );
    // They hit: the worm, then the nest, with the rockets, from outside the worm's reach (30).
    let mut at_worm = Value::Null;
    let mut now = quiet;
    for _ in 0..90 {
        modl(server, THEY_HIT).await?;
        wait_ticks(server, 30).await?;
        now = state(server).await?;
        if now["worm"] == json!(0) && at_worm.is_null() {
            at_worm = now.clone();
        }
        if now["nest"] == json!(0) {
            break;
        }
    }
    check!(
        "defense/helping",
        now["worm"] == json!(0)
            && now["nest"] == json!(0)
            && at_worm["nest"].as_f64() >= Some(340.0)
            && now["near"].as_f64() > Some(30.0)
            && now["rockets"].as_f64() < Some(40.0),
        "worm first ({at_worm}), then nest, never in reach: {now}"
    );
    // A second worm and biters near: the biters get the other gun, the rockets wait.
    modl(server, "local e=storage.engineers[0].entity local s=e.surface storage.worm=s.create_entity{name='medium-worm-turret',position={36,0},force='enemy'} storage.worm.disabled_by_script=true storage.near=99 \
      for i=1,5 do local u=s.create_entity{name='medium-biter',position={e.position.x+6,e.position.y+i*2-6},force='enemy'} u.disabled_by_script=true end rcon.print(1)").await?;
    let before = state(server).await?;
    let mut with_biters = before.clone();
    for _ in 0..30 {
        modl(server, THEY_HIT).await?;
        wait_ticks(server, 15).await?;
        let s = state(server).await?;
        if s["biters"] == json!(0) {
            break;
        }
        println!("biters: {s}");
        with_biters = s;
    }
    check!(
        "defense/helping",
        with_biters["rockets"] == before["rockets"]
            && with_biters["bullets"].as_f64() < before["bullets"].as_f64(),
        "biters with the other gun: {before} then {with_biters}"
    );
    // They hit the nest and run back 40 tiles with biters at their heels, their hits still fresh: it comes away with them and shoots
    // the biters with the other gun. (The nest it may still shoot on the way: biters on them are no reason to leave it.)
    modl(server, "local e,f=storage.engineers[0].entity,storage.engineers[1].entity local s=e.surface \
      for _,u in pairs(s.find_entities_filtered{type={'unit','turret','unit-spawner'},force='enemy'}) do u.destroy() end \
      local function enemy(n,x,y) local u=s.create_entity{name=n,position={x,y},force='enemy'} u.disabled_by_script=true return u end \
      storage.worm,storage.nest=enemy('medium-worm-turret',36,0),enemy('biter-spawner',33,9) storage.near=99 \
      storage.nest.damage(1,'player','physical',f,f) f.teleport({-34,0}) for i=1,5 do enemy('small-biter',-28,i*2-6) end rcon.print(1)").await?;
    let before = state(server).await?;
    wait_ticks(server, 540).await?;
    let ran = state(server).await?;
    check!(
        "defense/helping",
        ran["off"].as_f64() < Some(8.0)
            && ran["biters"] == json!(0)
            && ran["bullets"].as_f64() < before["bullets"].as_f64(),
        "came away with them, biters with the other gun: {before} then {ran}"
    );
    modl(
        server,
        "storage.engineers[1].entity.teleport({6,0}) rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 600).await?;
    // A spitter that reaches it from well off comes before the worm: the other gun, the rockets wait.
    modl(server, "local e=storage.engineers[0].entity local s=e.surface for _,u in pairs(s.find_entities_filtered{type='unit',force='enemy'}) do u.destroy() end \
      if not storage.worm.valid then storage.worm=s.create_entity{name='medium-worm-turret',position={36,0},force='enemy'} storage.worm.disabled_by_script=true end \
      local u=s.create_entity{name='medium-spitter',position={e.position.x-17,e.position.y},force='enemy'} u.disabled_by_script=true rcon.print(1)").await?;
    let before = state(server).await?;
    for _ in 0..4 {
        modl(server, THEY_HIT).await?;
        wait_ticks(server, 30).await?;
    }
    let spat = state(server).await?;
    check!(
        "defense/helping",
        spat["rockets"] == before["rockets"],
        "a spitter that can bite comes first: {before} then {spat}"
    );
    // (What bites it also sends it off to keep its distance: the spitter gone, and the worm that would hold that escape up, it
    // comes back to following.)
    modl(server, "for _,u in pairs(game.surfaces[1].find_entities_filtered{type={'unit','turret'},force='enemy'}) do u.destroy() end rcon.print(1)").await?;
    wait_ticks(server, 600).await?;
    // Few rockets left: they are its own, and it says so.
    modl(server, "local e=storage.engineers[0].entity for _,u in pairs(e.surface.find_entities_filtered{type='unit',force='enemy'}) do u.destroy() end if not storage.worm.valid then storage.worm=e.surface.create_entity{name='medium-worm-turret',position={36,0},force='enemy'} storage.worm.disabled_by_script=true end e.remove_item{name='rocket',count=e.get_item_count('rocket')-5} rcon.print(1)").await?;
    modl(server, THEY_HIT).await?;
    wait_ticks(server, 60).await?;
    let said = modl(
        server,
        "rcon.print(tostring(storage.engineers[0].job.helping_said))",
    )
    .await?;
    check_eq!("defense/helping", said.trim(), "true", "few rockets, told");
    // They walk away: it stops helping and follows.
    modl(server, "if storage.worm.valid then storage.worm.destroy() end storage.worm=game.surfaces[1].create_entity{name='medium-worm-turret',position={36,0},force='enemy'} storage.worm.disabled_by_script=true \
      for _,u in pairs(game.surfaces[1].find_entities_filtered{type='unit',force='enemy'}) do u.destroy() end storage.engineers[1].entity.teleport({-50,0}) rcon.print(1)").await?;
    wait_ticks(server, 660).await?;
    let left = state(server).await?;
    wait_ticks(server, 180).await?;
    let still = state(server).await?;
    check!(
        "defense/helping",
        still["off"].as_f64() < Some(6.0)
            && still["worm"].as_f64() >= Some(500.0)
            && still["rockets"] == left["rockets"],
        "it went after them and lets the nest be: {still}"
    );
    Ok(())
}

/// Engineer 0, a submachine gun, stands 34 tiles from a medium worm (reach 30). `biters`: what is put round it.
async fn evading(server: &Server, biters: &str) -> R<Feed> {
    let mut feed = Feed::new(server.game("defense-evadeworm"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    hold(server).await?;
    modl(server, &format!("local r=storage.engineers[0] local e=r.entity local s=e.surface r.defense={{kit_on=false}} e.teleport({{2,0}}) e.clear_items_inside() \
      e.insert{{name='heavy-armor'}} e.insert{{name='submachine-gun'}} e.insert{{name='firearm-magazine',count=200}} \
      local function enemy(n,x,y) local u=s.create_entity{{name=n,position={{x,y}},force='enemy'}} u.disabled_by_script=true return u end \
      storage.worm=enemy('medium-worm-turret',36,0) {biters} rcon.print(1)")).await?;
    Ok(feed)
}

/// Where it is, how far from the worm, and whether it is getting away.
async fn whereabouts(server: &Server) -> R<Value> {
    modj(server, "local r=storage.engineers[0] local e=r.entity rcon.print(helpers.table_to_json{x=e.position.x,y=e.position.y, \
      worm=mod('util').distance(e.position,storage.worm.position),evading=r.job~=nil and r.job.kind=='evade'})").await
}

/// A spitter in reach behind it: it keeps its distance, and not by going where the worm reaches.
async fn evadeworm(server: &Server) -> R<()> {
    let _feed = evading(server, "enemy('medium-spitter',-4,0)").await?;
    let (mut nearest, mut evaded) = (99.0_f64, false);
    for _ in 0..60 {
        wait_ticks(server, 10).await?;
        let at = whereabouts(server).await?;
        nearest = nearest.min(at["worm"].as_f64().unwrap_or(0.0));
        evaded |= at["evading"] == json!(true);
    }
    check!(
        "defense/evadeworm",
        evaded && nearest > 30.0,
        "keeps its distance outside the worm's reach: evaded {evaded}, nearest {nearest}"
    );
    Ok(())
}

/// A crowd behind it in a passage whose only other end goes under the worm: it goes through all the same.
async fn evadethrough(server: &Server) -> R<()> {
    let _feed = evading(server, "for x=-20,30 do s.create_entity{name='stone-wall',position={x,1.5},force='player'} s.create_entity{name='stone-wall',position={x,-1.5},force='player'} end \
      for i=1,10 do enemy('small-biter',-3-i*0.8,(i%2)*0.6-0.3) end e.health=30").await?;
    wait_ticks(server, 420).await?;
    let at = whereabouts(server).await?;
    check!(
        "defense/evadethrough",
        at["x"].as_f64() > Some(12.0),
        "gets away from the crowd through the worm's edge: {at}"
    );
    Ok(())
}

async fn job_of_first(server: &Server) -> R<String> {
    let got = modl(
        server,
        "local j=storage.engineers[0].job rcon.print(j and j.kind or 'none')",
    )
    .await?;
    Ok(got.trim().to_string())
}

/// `HELP`'s two, the followed one at (6,0) unless `they` says else, `more` done after.
async fn helped(server: &Server, name: &str, more: &str) -> R<Feed> {
    let mut feed = Feed::new(server.game(name));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.game
        .test_engineer(1, 1, Some("Second"), Some((6.0, 0.0)))
        .await?;
    feed.poll().await?;
    hold(server).await?;
    modl(server, HELP).await?;
    // (The follow has looked at who it follows before anything else is put there: else the first tick is no helping yet.)
    wait_ticks(server, 2).await?;
    modl(server, more).await?;
    Ok(feed)
}

/// While it helps, only what can bite IT sends it off or holds its escape: a biter at the followed one's side does neither.
async fn helpevade(server: &Server) -> R<()> {
    // Legs that outrun a big biter, so it would keep its distance from one. The one at its side is farther than it gets to in
    // two seconds: no reason to leave the worm.
    let _feed = helped(server, "defense-helpevade", "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local s=e.surface e.get_inventory(defines.inventory.character_armor).clear() \
      e.insert{name='power-armor-mk2'} local g=e.get_inventory(defines.inventory.character_armor)[1].grid for i=1,2 do g.put{name='exoskeleton-equipment'} end local p=g.put{name='fission-reactor-equipment'} \
      for _,q in pairs(g.equipment) do q.energy=q.max_energy end f.teleport({0,0}) storage.biter=s.create_entity{name='big-biter',position={14,-60},force='enemy'} storage.biter.disabled_by_script=true storage.worm.destroy() storage.nest.destroy() storage.worm=s.create_entity{name='medium-worm-turret',position={48,0},force='enemy'} storage.worm.disabled_by_script=true storage.worm.damage(1,'player','physical',f,f) rcon.print(1)").await?;
    // (Put 31 tiles off where the follow has brought it: farther than a big biter gets to in two seconds.)
    wait_ticks(server, 60).await?;
    modl(server, "local e=storage.engineers[0].entity storage.biter.teleport({e.position.x,e.position.y-31}) rcon.print(1)").await?;
    let mut jobs = Vec::new();
    for _ in 0..20 {
        modl(server, THEY_HIT).await?;
        wait_ticks(server, 15).await?;
        // (A rifle that reaches it would be aimed at it: the look before the trigger, asked as `jobs.look` does.)
        modl(
            server,
            "mod('defense').engaged(storage.engineers[0],storage.biter) rcon.print(1)",
        )
        .await?;
        jobs.push(job_of_first(server).await?);
    }
    check!(
        "defense/helpevade",
        jobs.iter().all(|j| j == "follow"),
        "it goes on helping: {jobs:?}"
    );
    // A hit always starts it; it is over once nothing that can bite it is left, whoever is still about.
    // (One it can't hurt: shot, it would turn on the engineer and count from two seconds off.)
    modl(server, "local e=storage.engineers[0].entity storage.biter.destructible=false e.damage(1,'enemy','physical',storage.biter) rcon.print(1)").await?;
    check_eq!(
        "defense/helpevade",
        job_of_first(server).await?,
        "evade",
        "a hit"
    );
    // (Three quiet seconds and a little: not long enough to get 40 tiles off the biter first.)
    for _ in 0..14 {
        modl(server, THEY_HIT).await?;
        wait_ticks(server, 15).await?;
    }
    check_eq!(
        "defense/helpevade",
        job_of_first(server).await?,
        "follow",
        "back to helping"
    );
    Ok(())
}

/// A gun that reaches past what it looks round for: nothing that near, nothing to leave for.
async fn helpfar(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helpfar", "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local s=e.surface mod('jobs').cancel(r) r.job=nil \
      for _,u in pairs(s.find_entities_filtered{type={'turret','unit-spawner'},force='enemy'}) do u.destroy() end f.teleport({-10,80}) e.remove_item{name='submachine-gun',count=1} \
      e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() e.clear_items_inside() \
      e.insert{name='heavy-armor'} e.insert{name='rocket-launcher'} e.insert{name='rocket',count=40} \
      local u=s.create_entity{name='behemoth-biter',position={e.position.x+34,e.position.y},force='enemy'} u.disabled_by_script=true rcon.print(1)").await?;
    let mut jobs = Vec::new();
    for _ in 0..12 {
        wait_ticks(server, 10).await?;
        jobs.push(job_of_first(server).await?);
    }
    let left = modl(
        server,
        "rcon.print(storage.engineers[0].entity.get_item_count('rocket'))",
    )
    .await?;
    check!(
        "defense/helpfar",
        jobs.iter().all(|j| j == "none") && left.trim() != "40",
        "it shoots from where it stands: {jobs:?}, rockets {left}"
    );
    Ok(())
}

/// Biters on who it follows are no reason to leave the nest, until they are under half health.
async fn helphurt(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helphurt", "local f=storage.engineers[1].entity local s=f.surface f.teleport({20,0}) storage.biter=s.create_entity{name='big-biter',position={22,-6},force='enemy'} storage.biter.disabled_by_script=true storage.worm.damage(1,'player','physical',f,f) rcon.print(1)").await?;
    const SEEN: &str = "local e=storage.engineers[0].entity local w,n,b=storage.worm,storage.nest,storage.biter rcon.print(helpers.table_to_json{nest=(w.valid and w.health or 0)+(n.valid and n.health or 0),biter=b.valid and b.health or 0,x=e.position.x})";
    let theirs = |share: f64| {
        format!("local f=storage.engineers[1].entity f.health=f.max_health*{share} {THEY_HIT}")
    };
    let before = modj(server, SEEN).await?;
    let mut well = before.clone();
    for _ in 0..40 {
        modl(server, &theirs(0.6)).await?;
        wait_ticks(server, 15).await?;
        well = modj(server, SEEN).await?;
        if well["nest"].as_f64() < before["nest"].as_f64().map(|x| x - 50.0) {
            break;
        }
    }
    check!(
        "defense/helphurt",
        well["nest"].as_f64() < before["nest"].as_f64().map(|x| x - 50.0)
            && well["biter"] == before["biter"],
        "at the nest, the biter on them let be: {before} then {well}"
    );
    modl(server, &theirs(0.4)).await?;
    wait_ticks(server, 30).await?;
    let turned = modj(server, SEEN).await?;
    for _ in 0..8 {
        modl(server, &theirs(0.4)).await?;
        wait_ticks(server, 15).await?;
    }
    let hurt = modj(server, SEEN).await?;
    check!(
        "defense/helphurt",
        hurt["biter"].as_f64() < turned["biter"].as_f64(),
        "they are badly hurt: their biter is shot: {turned} then {hurt}"
    );
    // (No gun reaches the worm from here, the submachine gun does reach the biter: theirs still.)
    modl(server, "local e=storage.engineers[0].entity e.remove_item{name='rocket-launcher'} e.remove_item{name='rocket',count=40} if storage.biter.valid then storage.biter.destroy() end storage.biter=e.surface.create_entity{name='big-biter',position={e.position.x+16.5,e.position.y},force='enemy'} storage.biter.disabled_by_script=true storage.biter.destructible=false storage.engineers[1].entity.teleport({e.position.x+18,e.position.y}) rcon.print(1)").await?;
    modl(server, &theirs(0.4)).await?;
    let got = firing(server, 20).await?;
    check!(
        "defense/helphurt",
        got["shoot"].as_i64() != Some(0),
        "the worm out of reach, they badly hurt: {got}"
    );
    Ok(())
}

/// Helping, its escape puts no turrets down (it carries them, and would for a biter that outruns it) until something bites it.
async fn helpnoturrets(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helpnoturrets", "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local s=e.surface e.insert{name='gun-turret',count=6} e.insert{name='firearm-magazine',count=40} \
      f.teleport({0,0}) storage.worm.damage(1,'player','physical',f,f) rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity storage.biter=e.surface.create_entity{name='big-biter',position={e.position.x,e.position.y-10},force='enemy'} storage.biter.disabled_by_script=true storage.biter.destructible=false mod('defense').engaged(r,storage.biter) rcon.print(1)").await?;
    check_eq!(
        "defense/helpnoturrets",
        job_of_first(server).await?,
        "follow",
        "it outruns it and its turrets stay with it: it helps from where it stands"
    );
    for _ in 0..8 {
        modl(server, THEY_HIT).await?;
        wait_ticks(server, 15).await?;
    }
    let turrets = modl(server, "local e=storage.engineers[0].entity rcon.print(#e.surface.find_entities_filtered{name='gun-turret'}..' '..e.get_item_count('gun-turret'))").await?;
    check_eq!(
        "defense/helpnoturrets",
        turrets.trim(),
        "0 6",
        "turrets down, turrets carried"
    );
    // (Bitten, it is its own life.)
    modl(server, "local e=storage.engineers[0].entity e.damage(1,'enemy','physical',storage.biter) rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    let turrets = modl(server, "local e=storage.engineers[0].entity rcon.print(#e.surface.find_entities_filtered{name='gun-turret'}..' '..e.get_item_count('gun-turret'))").await?;
    check_eq!(
        "defense/helpnoturrets",
        turrets.trim(),
        "2 4",
        "once bitten"
    );
    Ok(())
}

/// Helping that begins during an escape nobody has bitten puts no turrets down from then on; during a bitten one they go down.
async fn helplate(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helplate", "local r=storage.engineers[0] local e=r.entity e.insert{name='gun-turret',count=6} e.insert{name='firearm-magazine',count=40} rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    for (bitten, want) in [
        ("", "0 6"),
        ("e.damage(1,'enemy','physical',storage.biter) ", "2 4"),
    ] {
        let got = modl(server, &format!("local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity \
          storage.biter=e.surface.create_entity{{name='big-biter',position={{e.position.x,e.position.y-10}},force='enemy'}} storage.biter.disabled_by_script=true storage.biter.destructible=false \
          storage.struck=nil mod('defense').engaged(r,storage.biter) local began=r.job.kind {bitten}\
          storage.worm.damage(1,'player','physical',f,f) rcon.print(began)")).await?;
        check_eq!(
            "defense/helplate",
            got.trim(),
            "evade",
            "it begins before they hit"
        );
        for _ in 0..4 {
            modl(server, THEY_HIT).await?;
            wait_ticks(server, 15).await?;
        }
        let turrets = modl(server, "local e=storage.engineers[0].entity rcon.print(#e.surface.find_entities_filtered{name='gun-turret'}..' '..e.get_item_count('gun-turret'))").await?;
        check_eq!(
            "defense/helplate",
            turrets.trim(),
            want,
            "down and carried, '{bitten}'"
        );
        modl(server, "local r=storage.engineers[0] storage.biter.destroy() mod('jobs').cancel(r) r.job=nil r.defense.calm_until=0 r.defense.hit=nil r.entity.health=r.entity.max_health \
          mod('jobs').start(r,'follow',{engineer='1'}) rcon.print(1)").await?;
        wait_ticks(server, 60).await?;
    }
    Ok(())
}

/// Helping, a biter that could bite it only in the second second counts when it is the engineer it is after.
async fn helpafter(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helpafter", "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local s=e.surface local t=s.create_entity{name='gun-turret',position={e.position.x-40,0},force='player'} t.insert{name='firearm-magazine',count=10} \
      f.teleport({0,0}) storage.worm.damage(1,'player','physical',f,f) rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    modl(server, "local e=storage.engineers[0].entity storage.biter=e.surface.create_entity{name='big-biter',position={e.position.x,e.position.y-20},force='enemy'} storage.biter.disabled_by_script=true rcon.print(1)").await?;
    for (whom, job) in [
        (None, "follow"),
        (Some("storage.engineers[1].entity"), "follow"),
        (Some("storage.engineers[0].entity"), "evade"),
    ] {
        if let Some(whom) = whom {
            modl(server, &format!("storage.biter.commandable.set_command{{type=defines.command.attack,target={whom},distraction=defines.distraction.none}} rcon.print(1)")).await?;
        }
        modl(
            server,
            "mod('defense').engaged(storage.engineers[0],storage.biter) rcon.print(1)",
        )
        .await?;
        check_eq!(
            "defense/helpafter",
            job_of_first(server).await?,
            job,
            "after {whom:?}"
        );
    }
    Ok(())
}

/// Helping, on its way up to the group's reach it fires only at what can bite it within a second (a gun held down slows its walk).
async fn helpcreep(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helpcreep", "local e,f=storage.engineers[0].entity,storage.engineers[1].entity e.remove_item{name='rocket-launcher'} e.remove_item{name='rocket',count=40} storage.worm.damage(1,'player','physical',f,f) rcon.print(1)").await?;
    // (On its way up: it gets there in 80 ticks. 15: in the gun's 18 as it walks away, no bite within a second.)
    wait_ticks(server, 20).await?;
    modl(server, "local e=storage.engineers[0].entity storage.biter=e.surface.create_entity{name='big-biter',position={e.position.x-17,e.position.y},force='enemy'} storage.biter.disabled_by_script=true rcon.print(1)").await?;
    for (off, fires) in [(15, false), (8, true)] {
        modl(server, &format!("local e=storage.engineers[0].entity storage.biter.teleport({{e.position.x-{off},e.position.y}}) rcon.print(1)")).await?;
        modl(server, THEY_HIT).await?;
        let got = firing(server, 20).await?;
        check!(
            "defense/helpcreep",
            (got["shoot"].as_i64() != Some(0)) == fires,
            "a big biter {off} off, the worm out of reach: {got}"
        );
    }
    Ok(())
}

/// At the edge with no gun that reaches the group it defends: a biter at the followed one's side is shot, though it can't bite it yet.
async fn helpstand(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helpstand", "local e,f=storage.engineers[0].entity,storage.engineers[1].entity e.remove_item{name='rocket-launcher'} e.remove_item{name='rocket',count=40} f.teleport({16,0}) storage.worm.damage(1,'player','physical',f,f) rcon.print(1)").await?;
    wait_ticks(server, 240).await?;
    modl(server, "local e=storage.engineers[0].entity storage.biter=e.surface.create_entity{name='big-biter',position={e.position.x+17,e.position.y},force='enemy'} storage.biter.disabled_by_script=true storage.biter.destructible=false rcon.print(1)").await?;
    modl(server, THEY_HIT).await?;
    // (Its edge swings 4 tiles every 30 ticks and the biter is in the gun's range at one end: two swings and more.)
    let got = firing(server, 90).await?;
    check!(
        "defense/helpstand",
        got["shoot"].as_i64() != Some(0) && got["near"].as_f64() > Some(30.0),
        "a big biter 17 off, by who it follows: {got}"
    );
    Ok(())
}

/// An escape begun while helping keeps that count when the followed one stops hitting: a biter 30 off doesn't hold it.
async fn helplapse(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helplapse", "local f=storage.engineers[1].entity storage.worm.damage(1,'player','physical',f,f) rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    modl(server, "local e=storage.engineers[0].entity storage.biter=e.surface.create_entity{name='big-biter',position={e.position.x,e.position.y-8},force='enemy'} storage.biter.disabled_by_script=true storage.biter.destructible=false e.damage(1,'enemy','physical',storage.biter) rcon.print(1)").await?;
    check_eq!(
        "defense/helplapse",
        job_of_first(server).await?,
        "evade",
        "a hit"
    );
    // (Kept at its heels for longer than a hit of theirs counts as attacking.)
    for _ in 0..48 {
        modl(server, "local e=storage.engineers[0].entity storage.biter.teleport({e.position.x,e.position.y-8}) rcon.print(1)").await?;
        wait_ticks(server, 15).await?;
    }
    check_eq!(
        "defense/helplapse",
        job_of_first(server).await?,
        "evade",
        "it is at its heels"
    );
    modl(server, "local e=storage.engineers[0].entity storage.biter.teleport({e.position.x,e.position.y-30}) rcon.print(1)").await?;
    wait_ticks(server, 260).await?;
    check_eq!(
        "defense/helplapse",
        job_of_first(server).await?,
        "follow",
        "30 off and not after it"
    );
    Ok(())
}

/// Their hits over, it stays at the edge for as long as the spot behind them is in reach: of a worm, or of a biter at their side.
async fn helpedge(server: &Server) -> R<()> {
    // (In the worm's reach, 20 off it; the one hit, and nothing more for longer than a hit of theirs counts as attacking.)
    let _feed = helped(server, "defense-helpedge", "local f=storage.engineers[1].entity f.teleport({16,0}) storage.worm.damage(1,'player','physical',f,f) storage.worm.destructible=false storage.nest.destructible=false rcon.print(1)").await?;
    wait_ticks(server, 840).await?;
    let got = state(server).await?;
    check!(
        "defense/helpedge",
        got["near"].as_f64() > Some(30.0) && got["off"].as_f64() > Some(10.0),
        "not up to them in the worm's reach: {got}"
    );
    // They come out of it with a biter at their side, one it can't hurt: as near as it can't bite it within a second.
    modl(server, "local e,f=storage.engineers[0].entity,storage.engineers[1].entity f.teleport({-60,0}) storage.biter=e.surface.create_entity{name='medium-biter',position={-62,0},force='enemy'} storage.biter.disabled_by_script=true storage.biter.destructible=false rcon.print(1)").await?;
    wait_ticks(server, 420).await?;
    let got = state(server).await?;
    check!(
        "defense/helpedge",
        got["off"].as_f64() > Some(10.0),
        "not up to them beside the biter: {got}"
    );
    // The biter gone, it goes up to them.
    modl(server, "storage.biter.destroy() rcon.print(1)").await?;
    wait_ticks(server, 420).await?;
    let got = state(server).await?;
    let edge = modl(
        server,
        "rcon.print(tostring(storage.engineers[0].job.edge))",
    )
    .await?;
    check!(
        "defense/helpedge",
        got["off"].as_f64() < Some(6.0) && edge.trim() == "nil",
        "up to them, the edge over ({}): {got}",
        edge.trim()
    );
    Ok(())
}

/// Escaping, with nothing that can bite it within a second: who it follows under half health, what bites them is shot first.
async fn helpflee(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helpflee", "local e,f=storage.engineers[0].entity,storage.engineers[1].entity e.remove_item{name='rocket-launcher'} e.remove_item{name='rocket',count=40} storage.worm.damage(1,'player','physical',f,f) rcon.print(1)").await?;
    wait_ticks(server, 60).await?;
    // (A hit, its biter gone: three quiet seconds of escape. Then one of theirs a shade farther than one about, both on a side each.)
    modl(server, "local e=storage.engineers[0].entity local b=e.surface.create_entity{name='big-biter',position={e.position.x,e.position.y-8},force='enemy'} b.disabled_by_script=true e.damage(1,'enemy','physical',b) b.destroy() rcon.print(1)").await?;
    check_eq!(
        "defense/helpflee",
        job_of_first(server).await?,
        "evade",
        "a hit"
    );
    wait_ticks(server, 60).await?;
    modl(server, "local e,f=storage.engineers[0].entity,storage.engineers[1].entity local p=e.position local function big(x) local b=e.surface.create_entity{name='big-biter',position={p.x+x,p.y},force='enemy'} b.disabled_by_script=true b.destructible=false return b end \
      big(-15.8) big(16.8) f.teleport({p.x+18.3,p.y}) f.health=f.max_health*0.4 rcon.print(1)").await?;
    modl(server, THEY_HIT).await?;
    let got = firing(server, 30).await?;
    check!(
        "defense/helpflee",
        job_of_first(server).await? == "evade"
            && got["shoot"].as_i64() != Some(0)
            && got["at"]["x"].as_f64() > got["x"].as_f64(),
        "theirs is on the right: {got}"
    );
    Ok(())
}

pub(super) async fn cases(session: &Session) -> R<()> {
    audit::cases(session).await?;
    if wanted("helpevade") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpevade)
            .await?;
    }
    if wanted("helpfar") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpfar)
            .await?;
    }
    if wanted("helphurt") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helphurt)
            .await?;
    }
    if wanted("helpnoturrets") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpnoturrets)
            .await?;
    }
    if wanted("helplate") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helplate)
            .await?;
    }
    if wanted("helpafter") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpafter)
            .await?;
    }
    if wanted("helpcreep") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpcreep)
            .await?;
    }
    if wanted("helpstand") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpstand)
            .await?;
    }
    if wanted("helplapse") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helplapse)
            .await?;
    }
    if wanted("helpedge") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpedge)
            .await?;
    }
    if wanted("helpflee") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpflee)
            .await?;
    }
    if wanted("helping") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helping)
            .await?;
    }
    if wanted("struck") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), struck)
            .await?;
    }
    if wanted("evadeworm") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), evadeworm)
            .await?;
    }
    if wanted("evadethrough") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), evadethrough)
            .await?;
    }
    Ok(())
}
