//! People in the blast: every kind of shot (shotgun line, rocket, grenade, poison capsule, artillery, atomic rocket) with a player's
//! body, another engineer and a player of a friendly force where it lands. Each shot also goes off with nobody there, so a held one
//! is held for them. `CASE=bystanders`.
use super::*;

const WHO: &[&str] = &["player", "engineer", "friend"];

/// The ground bare, the engineer at 0,0 with `gear` ({{item, count}, ...}) and its legs held still; the second engineer far off.
async fn scene(server: &Server, gear: &str) -> R<()> {
    modl(server, &format!(
        "game.speed=1 local r=storage.engineers[0] local e=r.entity local s=e.surface local o=storage.engineers[1] mod('jobs').cancel(r) r.job=nil \
         if not (o.entity and o.entity.valid) then o.entity=s.create_entity{{name='character',position={{-150,150}},force='player'}} end \
         for _,q in ipairs{{r,o}} do q.defense={{kit_on=false}} q.shooting=nil q.aim=nil q.engage=nil q.capsule_next=nil q.history=nil q.velocity=nil q.capsule_clouds=nil \
           q.entity.shooting_state={{state=defines.shooting.not_shooting}} q.entity.walking_state={{walking=false}} q.entity.clear_items_inside() q.entity.health=q.entity.max_health \
           q.entity.character_running_speed_modifier=-1 end \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x.valid and x~=e and x~=o.entity then x.destroy() end end \
         e.teleport({{0,0}}) o.entity.teleport({{-150,150}}) storage.by=nil storage.units={{}} \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} for _,i in ipairs({{{gear}}}) do e.insert{{name=i[1],count=i[2]}} end e.selected_gun_index=1 rcon.print(1)"
    ))
    .await?;
    // (Projectiles and clouds of the last scene are gone with it; a tick for the game to see the new one.)
    wait_ticks(server, 2).await
}

/// Puts `who` at `x,y` as `storage.by`.
async fn put(server: &Server, who: &str, x: f64, y: f64) -> R<()> {
    let body = match who {
        "engineer" => {
            format!("storage.by=storage.engineers[1].entity storage.by.teleport({{{x},{y}}})")
        }
        "friend" => format!(
            "if not game.forces.friends then game.create_force('friends') end local f,p=game.forces.friends,game.forces.player \
             f.set_friend(p,true) p.set_friend(f,true) f.set_cease_fire(p,true) p.set_cease_fire(f,true) \
             storage.by=game.surfaces[1].create_entity{{name='character',position={{{x},{y}}},force=f}}"
        ),
        _ => format!(
            "storage.by=game.surfaces[1].create_entity{{name='character',position={{{x},{y}}},force='player'}}"
        ),
    };
    modl(server, &format!("{body} rcon.print(1)")).await?;
    Ok(())
}

/// What a shot fired by the engineer's own defence did: the enemies' health lost, the rounds or capsules left, the bystander's health.
async fn fired(server: &Server, ammo: &str) -> R<Value> {
    wait_ticks(server, 180).await?;
    modj(server, &format!(
        "local e=storage.engineers[0].entity local lost=0 for _,u in ipairs(storage.units) do lost=lost+(u.valid and u.max_health-u.health or 1000) end \
         local by=storage.by rcon.print(helpers.table_to_json({{lost=lost,left=e.get_item_count('{ammo}'),by=by and (by.valid and by.health/by.max_health or 0) or nil}}))"
    ))
    .await
}

/// (name, gear, what is counted, the enemies, where the bystander stands)
type OwnShot = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    (f64, f64),
);
/// The shots the engineer's defence makes by itself: its gun, or what it throws.
const OWN_SHOTS: &[OwnShot] = &[
    (
        "shotgun",
        "{'shotgun',1},{'shotgun-shell',20}",
        "shotgun-shell",
        "{'big-biter',11,0}",
        (6.0, 0.0),
    ),
    (
        "rocket",
        "{'rocket-launcher',1},{'explosive-rocket',20}",
        "explosive-rocket",
        "{'big-biter',20,0}",
        (20.0, 4.0),
    ),
    (
        "grenade",
        "{'grenade',5}",
        "grenade",
        "{'medium-biter',12,-1},{'medium-biter',13,0},{'medium-biter',14,-1},{'medium-biter',12,0}",
        (12.0, 4.0),
    ),
    (
        "poison",
        "{'poison-capsule',5}",
        "poison-capsule",
        "{'medium-biter',20,-1},{'medium-biter',21,0},{'medium-biter',22,-1},{'medium-biter',20,0}",
        (20.0, 4.0),
    ),
];

async fn own_shot(
    server: &Server,
    (name, gear, ammo, units, at): OwnShot,
    who: Option<&str>,
) -> R<()> {
    scene(server, gear).await?;
    if let Some(who) = who {
        put(server, who, at.0, at.1).await?;
    }
    let had = num_mod(
        server,
        &format!("rcon.print(storage.engineers[0].entity.get_item_count('{ammo}'))"),
    )
    .await?;
    modl(server, &format!(
        "local s=game.surfaces[1] for _,n in ipairs({{{units}}}) do local u=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} u.disabled_by_script=true storage.units[#storage.units+1]=u end rcon.print(1)"
    ))
    .await?;
    let got = fired(server, ammo).await?;
    let lost = number(&got["lost"].to_string());
    let left = number(&got["left"].to_string());
    println!("bystanders {name} {}: {got}", who.unwrap_or("nobody"));
    match who {
        None => check!(
            "defense/bystanders",
            lost > 0.0,
            "{name} with nobody there goes off: {got}"
        ),
        // (A shot that lands: the rounds gone, or for a magazine that isn't used up yet, the enemies hurt.)
        Some(who) => check!(
            "defense/bystanders",
            lost == 0.0 && left == had && number(&got["by"].to_string()) == 1.0,
            "no {name} with a {who} in it: {got}, {had} carried"
        ),
    }
    Ok(())
}

/// The artillery fired by the tool at a nest 200 tiles off.
async fn artillery_shot(server: &Server, feed: &mut Feed, who: Option<&str>) -> R<()> {
    scene(server, "").await?;
    if let Some(who) = who {
        put(server, who, 200.0, 5.0).await?;
    }
    modl(server, "local s=game.surfaces[1] local g=s.create_entity{name='artillery-turret',position={-10,0},force='player'} g.insert{name='artillery-shell',count=10} g.artillery_auto_targeting=false \
        storage.gun=g storage.units={s.create_entity{name='biter-spawner',position={200,0},force='enemy'}} game.forces.player.chart(s,{{150,-50},{250,50}}) rcon.print(1)").await?;
    let r = feed
        .game
        .tool(
            "defense",
            json!({"action": "artillery", "mode": "fire", "x": 200, "y": 0, "force": true}),
        )
        .await?;
    println!(
        "bystanders artillery {}: ok {} {}",
        who.unwrap_or("nobody"),
        r.ok,
        r.error
    );
    let state = "local g,u,by=storage.gun,storage.units[1],storage.by rcon.print(helpers.table_to_json({shells=g.get_item_count('artillery-shell'),hit=not u.valid or u.health<u.max_health,by=by and (by.valid and by.health/by.max_health or 0) or nil}))";
    match who {
        None => {
            check!(
                "defense/bystanders",
                r.ok,
                "the artillery fires with nobody there: {}",
                r.error
            );
            server.lua("game.speed=5 rcon.print(1)").await?;
            server
                .until("the shell landing", 90.0, async || {
                    Ok((modj(server, state).await?["hit"] == true).then_some(()))
                })
                .await?;
        }
        Some(who) => {
            server.lua("game.speed=5 rcon.print(1)").await?;
            wait_ticks(server, 900).await?;
            let got = modj(server, state).await?;
            check!(
                "defense/bystanders",
                !r.ok
                    && r.error.contains("character")
                    && got["shells"] == 10
                    && number(&got["by"].to_string()) == 1.0,
                "no shell on a {who}: ok {} \"{}\" {got}",
                r.ok,
                r.error
            );
        }
    }
    feed.game.tool("stop", json!({})).await?;
    feed.poll().await?;
    Ok(())
}

/// The atomic rocket's plan for a cluster of nests: taken on with nobody there, refused with somebody inside its blast. (Only the
/// plan: what walks in later is `CASE=lateblast`'s.)
async fn atomic_shot(server: &Server, feed: &mut Feed, who: Option<&str>) -> R<()> {
    scene(server, "{'rocket-launcher',1},{'atomic-bomb',1}").await?;
    if let Some(who) = who {
        put(server, who, 150.0, 16.0).await?;
    }
    modl(server, "local e=storage.engineers[0].entity local s=e.surface e.character_running_speed_modifier=2 game.forces.enemy.set_evolution_factor(0.3,s) \
        local a=e.get_inventory(defines.inventory.character_armor)[1] a.set_stack{name='power-armor'} for i=1,4 do a.grid.put{name='exoskeleton-equipment'} end for i=1,3 do a.grid.put{name='battery-equipment'} end \
        for _,q in ipairs(a.grid.equipment) do q.energy=q.max_energy end \
        for _,n in ipairs({{'biter-spawner',150,0},{'biter-spawner',156,6},{'biter-spawner',146,-7},{'biter-spawner',158,-4},{'medium-worm-turret',152,3}}) do \
          storage.units[#storage.units+1]=s.create_entity{name=n[1],position={n[2],n[3]},force='enemy'} end rcon.print(1)").await?;
    let r = feed.game.tool("clear", json!({"x": 152, "y": 0})).await?;
    println!(
        "bystanders atomic {}: ok {} {}",
        who.unwrap_or("nobody"),
        r.ok,
        r.error
    );
    feed.game.tool("stop", json!({})).await?;
    feed.poll().await?;
    match who {
        None => check!(
            "defense/bystanders",
            r.ok,
            "the atomic clear starts with nobody there: {}",
            r.error
        ),
        Some(who) => check!(
            "defense/bystanders",
            !r.ok && r.error.contains("character") && r.error.contains("inside the blast"),
            "no atomic rocket on a {who}: ok {} \"{}\"",
            r.ok,
            r.error
        ),
    }
    Ok(())
}

pub(super) async fn bystanders(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-bystanders"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(260, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.game
        .test_engineer(1, 1, Some("Second"), Some((-150.0, 150.0)))
        .await?;
    feed.poll().await?;
    // (Every shot and every bystander is tried and every failure told: one red doesn't hide the next.)
    let mut red = Vec::new();
    for who in std::iter::once(None).chain(WHO.iter().map(|w| Some(*w))) {
        for shot in OWN_SHOTS {
            red.extend(own_shot(server, *shot, who).await.err());
        }
        red.extend(artillery_shot(server, &mut feed, who).await.err());
        red.extend(atomic_shot(server, &mut feed, who).await.err());
    }
    red.extend(standing_rival(server).await.err());
    red.extend(still_biter(server).await.err());
    check!("defense/bystanders", red.is_empty(), "{}", red.join("\n"));
    Ok(())
}

/// An unarmed player of a force not at peace with ours, standing in the gun's reach and doing nothing: not shot at by itself.
async fn standing_rival(server: &Server) -> R<()> {
    scene(server, "{'submachine-gun',1},{'firearm-magazine',40}").await?;
    modl(server, "if not game.forces.rivals then game.create_force('rivals') end \
        storage.by=game.surfaces[1].create_entity{name='character',position={17,0},force='rivals'} rcon.print(1)").await?;
    wait_ticks(server, 900).await?;
    let after = modl(server, "local r=storage.engineers[0] local by=storage.by rcon.print((by.valid and by.health==by.max_health and 'unhurt' or 'shot')..' '..(r.job and r.job.kind or 'idle'))").await?;
    check_eq!(
        "defense/bystanders",
        after.trim(),
        "unhurt idle",
        "a rival's player who only stands there"
    );
    Ok(())
}

/// A still biter 13 tiles off doesn't stop an unarmed engineer's belts: it is no reason to leave the work while it doesn't come.
async fn still_biter(server: &Server) -> R<()> {
    scene(server, "{'transport-belt',40}").await?;
    modl(server, "local e=storage.engineers[0].entity local s=e.surface e.character_running_speed_modifier=0 \
        for i=-10,9 do s.create_entity{name='entity-ghost',inner_name='transport-belt',position={-2.5,i+0.5},force=e.force} end \
        s.create_entity{name='small-biter',position={11,0},force='enemy'}.disabled_by_script=true \
        mod('tools').run(0,'build_ghosts',{x=-2,y=0,radius=16,by_hand=true}) rcon.print(1)").await?;
    let mut now = String::new();
    for _ in 0..60 {
        wait_ticks(server, 60).await?;
        now = modl(server, "local r=storage.engineers[0] local s=r.entity.surface rcon.print(s.count_entities_filtered{name='transport-belt'}..' '..(r.job and r.job.kind or 'idle'))").await?;
        if now.starts_with("20 ") || now.contains("evade") {
            break;
        }
    }
    check!(
        "defense/bystanders",
        now.starts_with("20 "),
        "a biter that stands 13 tiles off doesn't stop the belts: belts and job {}",
        now.trim()
    );
    Ok(())
}
