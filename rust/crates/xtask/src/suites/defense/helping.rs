//! Helping who it follows: whose hits on a nest or a worm say that they are attacking (knowledge/struck). `CASE=struck`.
use super::*;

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

pub(super) async fn struck(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-struck"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(120, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.game
        .test_engineer(1, 1, Some("Second"), Some((0.0, 4.0)))
        .await?;
    feed.poll().await?;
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
