use super::*;
use std::time::Duration;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("gunsupplies") {
        let mut o = options();
        o.fixture_mods = vec![gears_fixture()];
        session.server(o, siege_supplies).await?;
    }
    if wanted("gunground") {
        session.server(options(), siege_ground).await?;
    }
    if wanted("gundry") {
        session.server(options(), siege_dry).await?;
    }
    if wanted("guntrees") {
        let mut o = options();
        o.fixture_mods = vec![stopped_fixture()];
        session.server(o, siege_trees).await?;
    }
    if wanted("gunbehind") {
        let mut o = options();
        // (Turrets can't be put near a nest, so only the siege is left.)
        o.fixture_mods = vec![long_fixture(), creep_fixture()];
        session.server(o, siege_behind).await?;
    }
    if wanted("guncreep") {
        let mut o = options();
        o.fixture_mods = vec![creep_fixture()];
        session.server(o, siege_creep).await?;
    }
    if wanted("gunswap") {
        let mut o = options();
        o.fixture_mods = vec![swap_fixture()];
        session.server(o, siege_swap).await?;
    }
    if wanted("gunagain") {
        session.server(options(), siege_again).await?;
    }
    if wanted("gunmany") {
        session.server(options(), siege_many).await?;
    }
    if wanted("gunfollow") {
        let mut o = options();
        o.fixture_mods = vec![creep_fixture()];
        session.server(o, siege_follow).await?;
    }
    Ok(())
}

/// Gears come from another recipe than their own, one the game doesn't queue by itself (as in packs with several).
fn gears_fixture() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"aie-gears","version":"0.0.1","title":"other gears fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local own = data.raw.recipe["iron-gear-wheel"]
local other = table.deepcopy(own)
own.enabled = false
other.name, other.enabled, other.allow_as_intermediate = "aie-gear", true, false
data:extend{other}"#;
    (
        "aie-gears".into(),
        vec![
            ("info.json".into(), info.into()),
            ("data.lua".into(), data.into()),
        ],
    )
}

/// A nest 60 tiles out, and an engineer with rounds for turrets but no turret: `items` is what else it holds, `chest` what lies
/// in the output of a furnace of its force's behind it.
async fn stage(server: &Server, items: &str, chest: &str) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface settings.global['ai-engineer-use-force-production']={{value=true}} mod('jobs').cancel(r) r.job=nil r.engage=nil r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 game.forces.enemy.set_evolution_factor(0,s) e.force.recipes['rocket-turret'].enabled=false e.force.recipes['railgun-turret'].enabled=false \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         for _,i in ipairs({{{{'firearm-magazine',100}},{items}}}) do e.insert{{name=i[1],count=i[2]}} end \
         local have={{{chest}}} if #have>0 then local c=s.create_entity{{name='steel-furnace',position={{-50,0}},force=e.force,raise_built=true}} \
         for _,i in ipairs(have) do assert(c.get_output_inventory().insert{{name=i[1],count=i[2]}}==i[2]) end end \
         for _,n in ipairs({{{{'biter-spawner',60,-6}},{{'biter-spawner',60,6}},{{'small-worm-turret',56,0}}}}) do \
         s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

async fn siege_supplies(server: &Server) -> R<()> {
    let case = "defense/gunsupplies";
    let mut feed = kitnext::world(server).await?;
    // The plates are in a furnace the base hasn't been looked through for yet: the job waits for that and goes on by itself. Then
    // there are no plates, only ore, coal and a furnace: smelted, as `craft` would.
    for (label, items, chest) in [
        (
            "plates in a furnace not yet looked at",
            "{'copper-plate',100},{'iron-gear-wheel',100}",
            "{'iron-plate',100}",
        ),
        (
            "ore and a furnace for the plates",
            "{'copper-plate',100},{'iron-gear-wheel',100},{'iron-ore',100},{'coal',30},{'stone-furnace',2}",
            "",
        ),
        (
            "plates for gears no recipe of their own makes",
            "{'copper-plate',100},{'iron-plate',100}",
            "",
        ),
    ] {
        stage(server, items, chest).await?;
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let asked = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
        check!(case, asked.ok, "{label}: not refused: {}", asked.error);
        server.lua("game.speed=10 rcon.print(1)").await?;
        feed.until(server, "the clear job", 600.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        check!(
            case,
            feed.count("job_failed") == failed,
            "{label}: cleared: {}",
            feed.of("job_failed")
                .last()
                .map_or(String::new(), |e| e["data"].to_string())
        );
    }
    // The plates are in the chest given for the kit, which only an order's craft may take from: a clear asked for is one.
    stage(server, "{'copper-plate',100},{'iron-gear-wheel',100}", "").await?;
    modl(server, "settings.global['ai-engineer-use-force-production']={value=false} local r=storage.engineers[0] local c=game.surfaces[1].create_entity{name='steel-chest',position={-10.5,0.5},force=r.entity.force,raise_built=true} c.insert{name='iron-plate',count=100} mod('memory').designate(r,c,'kit') rcon.print(1)").await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let asked = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    check!(case, asked.ok, "kit chest: not refused: {}", asked.error);
    server.lua("game.speed=10 rcon.print(1)").await?;
    feed.until(server, "the clear job", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    check!(
        case,
        feed.count("job_failed") == failed,
        "kit chest: cleared"
    );
    // The plates, then turrets ready made besides, are only in its own chest that an order had them put into: a clear leaves them,
    // what it counts and what it takes being one.
    for turrets in [0, 10] {
        stage(server, "{'copper-plate',100},{'iron-gear-wheel',100}", "").await?;
        modl(server, &format!("local r=storage.engineers[0] local c=game.surfaces[1].create_entity{{name='steel-chest',position={{-10.5,0.5}},force=r.entity.force,raise_built=true}} c.insert{{name='iron-plate',count=100}} if {turrets}>0 then c.insert{{name='gun-turret',count={turrets}}} end mod('core.built').add(r,c) mod('put_away').mark(r,c,'iron-plate') mod('put_away').mark(r,c,'gun-turret') storage.put=c rcon.print(1)")).await?;
        feed.poll().await?;
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let asked = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
        if asked.ok {
            server.lua("game.speed=10 rcon.print(1)").await?;
            feed.until(server, "the clear job", 600.0, |f| {
                f.count("job_done") > done || f.count("job_failed") > failed
            })
            .await?;
        }
        let left = modl(server, "local c=storage.put rcon.print(c.get_item_count('iron-plate')..' '..c.get_item_count('gun-turret'))").await?;
        println!(
            "gunsupplies, put away: {} left in the chest; {}",
            left.trim(),
            asked.error
        );
        check!(
            case,
            left.trim() == format!("100 {turrets}"),
            "what an order put away stays: {left}"
        );
    }
    // A dry rocket launcher whose rockets are only in the kit chest: the estimate of a clear somebody asked for counts them, as
    // its fetching takes them; a sally's doesn't.
    stage(server, "{'copper-plate',1}", "").await?;
    let got = modl(server, "settings.global['ai-engineer-use-force-production']={value=false} local r=storage.engineers[0] local e=r.entity local s=e.surface \
        for _,n in ipairs({'rocket','explosive-rocket','capture-robot-rocket','atomic-bomb'}) do if e.force.recipes[n] then e.force.recipes[n].enabled=false end end \
        e.clear_items_inside() e.get_inventory(defines.inventory.character_guns)[1].set_stack{name='rocket-launcher'} e.insert{name='firearm-magazine',count=100} \
        local c=s.create_entity{name='steel-chest',position={-10.5,0.5},force=e.force,raise_built=true} c.insert{name='rocket',count=100} mod('memory').designate(r,c,'kit') \
        for _,w in pairs(s.find_entities_filtered{force='enemy',type='turret'}) do w.destroy() end local nests=s.find_entities_filtered{force='enemy',type='unit-spawner'} \
        local function why(job) local _,w=mod('combat.clear_estimate').choose(r,job,nests) local said=w and mod('util').words(w) or 'taken' return (said:match('siege[^;]*') or said) end local function n(by) return (mod('supply').have(r,'gear',{by=by})('rocket',10)) end rcon.print(why({})..' | '..why({sally=true})..' | have '..n(r.owner)..' '..n(nil)..' owner '..tostring(r.owner)..' recipe '..tostring(e.force.recipes['rocket'].enabled)..' kit '..tostring(mod('base_supply').kit(r,c)))").await?;
    println!(
        "gunsupplies, rockets in the kit chest alone: {}",
        got.trim()
    );
    let mut parts = got.trim().split(" | ");
    let (ordered, sally) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    check!(
        case,
        ordered.contains("rocket-launcher") && sally.contains("no loaded gun"),
        "an ordered clear counts the kit chest's rockets, a sally doesn't: {got}"
    );
    // What is only short says first which way would do with it.
    stage(server, "{'copper-plate',1}", "").await?;
    // (Nothing to look through: the answer is at once.)
    modl(
        server,
        "settings.global['ai-engineer-use-force-production']={value=false} rcon.print(1)",
    )
    .await?;
    let asked = feed.game.tool("clear", json!({"x": 60, "y": 0})).await?;
    check!(
        case,
        !asked.ok
            && asked
                .error
                .contains("with gun-turret turrets I can, short ")
            && asked.error.find("with ") < asked.error.find("no loaded artillery"),
        "the way nearest to possible is said first: {}",
        asked.error
    );
    Ok(())
}

/// The nest of a siege 80 tiles out, water laid over `wet` (a Lua test of a tile's `x`, `y`), and turrets to hold the waves.
async fn flooded(server: &Server, wet: &str) -> R<()> {
    siege_guns::gear(server, 60, 100).await?;
    modl(server, &format!(
        "local e={E} local s=e.surface e.insert{{name='gun-turret',count=6}} e.insert{{name='piercing-rounds-magazine',count=100}} \
         local t={{}} for x=20,140 do for y=-60,60 do local dry=s.get_tile(x,y).name if dry~='water' then if {wet} then t[#t+1]={{name='water',position={{x,y}}}} end \
         end end end storage.dry={{}} for i,w in ipairs(t) do storage.dry[i]={{name=s.get_tile(w.position[1],w.position[2]).name,position=w.position}} end s.set_tiles(t) \
         for _,n in ipairs({{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}}}}) do \
         s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(#t)"
    ))
    .await?;
    Ok(())
}

async fn siege_ground(server: &Server) -> R<()> {
    let case = "defense/gunground";
    let mut feed = kitnext::world(server).await?;
    const DRY: &str = "game.surfaces[1].set_tiles(storage.dry) rcon.print(1)";
    // Water where the turrets would stand on the engineer's side: the siege is set up from another side.
    flooded(server, "x>=36 and x<=68 and y>=-16 and y<=16").await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    check_eq!(
        case,
        started["first"]["method"],
        json!("siege"),
        "a siege: {started}"
    );
    server.lua("game.speed=10 rcon.print(1)").await?;
    feed.until(server, "the clear job", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    check!(
        case,
        feed.count("job_failed") == failed,
        "cleared from another side: {}",
        feed.of("job_failed")
            .last()
            .map_or(String::new(), |e| e["data"].to_string())
    );
    modl(server, DRY).await?;
    // Water all round at that distance: known before setting out, so no siege is begun.
    flooded(server, "(x-80)^2+y^2<=48^2 and not (math.abs(x-80)<=2 and math.abs(y)<=2) and not (math.abs(x-84)<=3 and (math.abs(y-6)<=3 or math.abs(y+6)<=3))").await?;
    let asked = tool(&feed, "clear", json!({"x": 80, "y": 0})).await;
    check!(
        case,
        match &asked {
            Ok(v) => v["first"]["method"] != json!("siege"),
            Err(e) => e.to_string().contains("no turret can stand"),
        },
        "no siege where no turret can stand: {asked:?}"
    );
    modl(server, DRY).await?;
    Ok(())
}

async fn siege_dry(server: &Server) -> R<()> {
    let case = "defense/gundry";
    let mut feed = kitnext::world(server).await?;
    // The long gun has no rounds and the submachine gun doesn't reach: they are made and the siege is laid. With nothing to make
    // them of, the refusal names the gun that would do.
    for (items, makes) in [
        (
            "{'iron-plate',200},{'explosives',100},{'copper-plate',100}",
            true,
        ),
        ("{'copper-plate',1}", false),
    ] {
        siege_guns::gear(server, 1, 100).await?;
        modl(server, &format!(
            "local e={E} local s=e.surface e.get_inventory(defines.inventory.character_ammo)[2].clear() e.get_inventory(defines.inventory.character_armor).clear() \
             e.force.recipes['rocket-turret'].enabled=false e.force.recipes['railgun-turret'].enabled=false \
             for _,i in ipairs({{{{'gun-turret',6}},{{'piercing-rounds-magazine',100}},{items}}}) do e.insert{{name=i[1],count=i[2]}} end \
             for _,n in ipairs({{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}}}}) do \
             s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(1)"
        ))
        .await?;
        // (Too hurt for an assault's dash in, so that only the siege would do.)
        if !makes {
            modl(
                server,
                "storage.engineers[0].entity.health=30 rcon.print(1)",
            )
            .await?;
        }
        feed.poll().await?;
        let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
        let asked = feed.game.tool("clear", json!({"x": 80, "y": 0})).await?;
        if !makes {
            check!(
                case,
                !asked.ok
                    && asked.error.contains(
                        "with the rocket-launcher in a siege I could, but I have no rounds"
                    ),
                "the gun that would do is named: {} {}",
                asked.ok,
                asked.error
            );
            continue;
        }
        check!(
            case,
            asked.ok && asked.result["first"]["method"] == "siege",
            "a siege: {} {}",
            asked.result,
            asked.error
        );
        server.lua("game.speed=10 rcon.print(1)").await?;
        feed.until(server, "the clear job", 600.0, |f| {
            f.count("job_done") > done || f.count("job_failed") > failed
        })
        .await?;
        check!(
            case,
            feed.count("job_failed") == failed,
            "cleared with rounds made: {}",
            feed.of("job_failed")
                .last()
                .map_or(String::new(), |e| e["data"].to_string())
        );
    }
    Ok(())
}

/// The vanilla rocket with a body, as a mod's sniper round has: the first tree in its way takes it.
pub(super) fn stopped_fixture() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"aie-stopped","version":"0.0.1","title":"rockets trees stop fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local r = data.raw.projectile["rocket"]
r.collision_box, r.force_condition = {{-0.3, -0.5}, {0.3, 0.5}}, "not-same""#;
    (
        "aie-stopped".into(),
        vec![
            ("info.json".into(), info.into()),
            ("data.lua".into(), data.into()),
        ],
    )
}

/// `trees` planted, kept in storage.
async fn plant(server: &Server, trees: &str) -> R<()> {
    modl(server, &format!(
        "storage.trees={{}} for _,p in ipairs({{{trees}}}) do local t=game.surfaces[1].create_entity{{name='tree-01',position=p}} assert(t) storage.trees[#storage.trees+1]=t end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// Trees of storage.trees still standing whole.
async fn whole(server: &Server) -> R<String> {
    Ok(modl(
        server,
        "local n=0 for _,t in ipairs(storage.trees) do if t.valid and t.health>=t.max_health then n=n+1 end end rcon.print(n)",
    )
    .await?
    .trim()
    .to_string())
}

async fn siege_trees(server: &Server) -> R<()> {
    let case = "defense/guntrees";
    let mut feed = kitnext::world(server).await?;
    // A behemoth with a tree before it: the rocket would end in the tree, so the other gun fires.
    siege_guns::gear(server, 20, 50).await?;
    plant(server, "{8,0}").await?;
    modl(server, "local u=game.surfaces[1].create_entity{name='behemoth-biter',position={16,0},force='enemy'} u.disabled_by_script=true rcon.print(1)").await?;
    wait_ticks(server, 300).await?;
    let left = num(
        server,
        &format!("local e={E} rcon.print(e.get_item_count('rocket'))"),
    )
    .await?;
    check!(
        case,
        left == 20.0 && whole(server).await? == "1",
        "no rocket into the tree: {left} rockets, {} trees whole",
        whole(server).await?
    );
    // Trees in a siege's line from the engineer's side: it is laid where the line is clear, and no tree takes a rocket.
    siege_guns::gear(server, 60, 100).await?;
    modl(server, &format!(
        "local e={E} local s=e.surface e.get_inventory(defines.inventory.character_armor).clear() e.insert{{name='gun-turret',count=6}} e.insert{{name='piercing-rounds-magazine',count=100}} \
         for _,n in ipairs({{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}}}}) do s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(1)"
    ))
    .await?;
    plant(
        server,
        "{64,0},{64,1},{64,-1},{66,3},{66,-3},{68,4},{68,-4},{70,5},{70,-5}",
    )
    .await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    check_eq!(
        case,
        started["first"]["method"],
        json!("siege"),
        "a siege: {started}"
    );
    server.lua("game.speed=10 rcon.print(1)").await?;
    feed.until(server, "the clear job", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    check!(
        case,
        feed.count("job_failed") == failed && whole(server).await? == "9",
        "cleared past the trees: {} whole of 9, {}",
        whole(server).await?,
        feed.of("job_failed")
            .last()
            .map_or(String::new(), |e| e["data"].to_string())
    );
    Ok(())
}

/// The same line round, from a launcher that reaches past what the turrets' guard keeps it from.
fn long_fixture() -> (String, Vec<(String, String)>) {
    let (_, mut files) = stopped_fixture();
    files[0].1 = files[0].1.replace("aie-stopped", "aie-long");
    files[1]
        .1
        .push_str("\ndata.raw.gun[\"rocket-launcher\"].attack_parameters.range = 60");
    ("aie-long".into(), files)
}

/// A worm ringed by nests, with a gun whose round stops at what is in its way: what stands before the worm is shot first.
async fn siege_behind(server: &Server) -> R<()> {
    let case = "defense/gunbehind";
    let mut feed = kitnext::world(server).await?;
    siege_guns::gear(server, 80, 100).await?;
    modl(server, &format!(
        "local e={E} local s=e.surface e.get_inventory(defines.inventory.character_armor).clear() e.insert{{name='gun-turret',count=30}} e.insert{{name='piercing-rounds-magazine',count=1000}} \
         storage.nest={{}} for _,n in ipairs({{{{'small-worm-turret',80,0}},{{'biter-spawner',74,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}},{{'biter-spawner',90,0}}}}) do storage.nest[#storage.nest+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(1)"
    ))
    .await?;
    feed.poll().await?;
    let started = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    check_eq!(
        case,
        started["first"]["method"],
        json!("siege"),
        "a siege: {started}"
    );
    server.lua("game.speed=1 rcon.print(1)").await?;
    // What it has chosen, and whether another of them stands on the line before it.
    let look = "local r=storage.engineers[0] local e=r.entity local j=r.job local id=j and j.siege and j.siege.target \
        if not (id and j.stage=='siege_fire') then rcon.print('') return end local t for _,x in ipairs(storage.nest) do if x.valid and x.unit_number==id then t=x end end \
        if not t then rcon.print('') return end local G=mod('geometry') local d=G.distance(e.position,t.position) local before=0 \
        for _,o in ipairs(storage.nest) do if o.valid and o~=t and G.distance(e.position,o.position)<d and G.to_segment(o.position,e.position,t.position)<G.body_radius(o.prototype) then before=before+1 end end \
        rcon.print(t.name..' '..before)";
    let mut seen = String::new();
    let begin = std::time::Instant::now();
    while seen.is_empty() && begin.elapsed().as_secs() < 120 {
        seen = modl(server, look).await?.trim().to_string();
    }
    check_eq!(
        case,
        seen.split_whitespace().last(),
        Some("0"),
        "nothing stands before what it shoots at: {seen}"
    );
    Ok(())
}

/// A mod that takes away turrets built within 29 tiles of an enemy base, by the name and setting of the one that does.
pub(super) fn creep_fixture() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"aai-programmable-vehicles","version":"9.9.9","title":"turret creep guard fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let settings = r#"data:extend{{type = "int-setting", name = "deadzone-construction-denial-range", setting_type = "runtime-global", default_value = 29}}"#;
    let control = r#"script.on_event(defines.events.script_raised_built, function(event)
  local t = event.entity
  if t and t.valid and t.type == "ammo-turret" then for _, w in pairs(t.surface.find_entities_filtered{force = "enemy", type = {"unit-spawner", "turret"}}) do log("SGC " .. w.name .. " " .. math.sqrt((w.position.x - t.position.x) ^ 2 + (w.position.y - t.position.y) ^ 2)) end end
  if t and t.valid and t.type == "ammo-turret" and t.surface.count_entities_filtered{position = t.position, force = "enemy", type = {"unit-spawner", "turret"},
    radius = settings.global["deadzone-construction-denial-range"].value} > 0 then
    t.surface.create_entity{name = "item-on-ground", position = t.position, stack = {name = t.name, count = 1}}
    t.destroy()
    storage.taken = (storage.taken or 0) + 1
  end
end)
remote.add_interface("aie-creep", {taken = function() return storage.taken or 0 end})"#;
    (
        "aai-programmable-vehicles".into(),
        vec![
            ("info.json".into(), info.into()),
            ("settings.lua".into(), settings.into()),
            ("control.lua".into(), control.into()),
        ],
    )
}

async fn siege_creep(server: &Server) -> R<()> {
    let case = "defense/guncreep";
    let mut feed = kitnext::world(server).await?;
    // Turrets 29 tiles from the worm would be taken away: the siege stands farther off and is laid.
    siege_guns::gear(server, 60, 100).await?;
    modl(server, &format!(
        "local e={E} local s=e.surface e.get_inventory(defines.inventory.character_armor).clear() e.insert{{name='gun-turret',count=6}} e.insert{{name='piercing-rounds-magazine',count=100}} \
         for _,n in ipairs({{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}}}}) do s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end rcon.print(1)"
    ))
    .await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let started = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    check_eq!(
        case,
        started["first"]["method"],
        json!("siege"),
        "a siege: {started}"
    );
    server.lua("game.speed=10 rcon.print(1)").await?;
    feed.until(server, "the clear job", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let taken = num(server, "rcon.print(remote.call('aie-creep','taken'))").await?;
    check!(
        case,
        taken == 0.0,
        "no turret put down inside the guard: {taken}"
    );
    check!(
        case,
        feed.count("job_failed") == failed,
        "cleared from past the guard: {}",
        feed.of("job_failed")
            .last()
            .map_or(String::new(), |e| e["data"].to_string())
    );
    Ok(())
}

/// A mod that puts another entity, given by the same item, in the place of every turret a script builds (as the mortar mod
/// does with one that faces a diagonal).
fn swap_fixture() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"aie-swap-fixture","version":"1.0.0","title":"turret swap fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"local t = table.deepcopy(data.raw["ammo-turret"]["gun-turret"])
t.name, t.placeable_by, t.hidden = "swapped-gun-turret", {item = "gun-turret", count = 1}, true
data:extend{t}"#;
    let control = r#"script.on_event(defines.events.script_raised_built, function(event)
  local t = event.entity
  if not (t and t.valid and t.name == "gun-turret") then return end
  t.surface.create_entity{name = "swapped-gun-turret", position = t.position, direction = t.direction, quality = t.quality, force = t.force}
  t.destroy()
end)"#;
    (
        "aie-swap-fixture".into(),
        vec![
            ("info.json".into(), info.into()),
            ("data.lua".into(), data.into()),
            ("control.lua".into(), control.into()),
        ],
    )
}

/// A turret a mod swaps as it is built is the one the engineer put down: paid for, loaded, counted and taken back.
async fn siege_swap(server: &Server) -> R<()> {
    laid_siege(server, "defense/gunswap", false).await
}

/// One of its turrets destroyed and put up again where it stood, from the ghost it left and with a turret out of the pack (as
/// its own roboport's robots do), is the siege's again: loaded, counted and taken back.
async fn siege_again(server: &Server) -> R<()> {
    laid_siege(server, "defense/gunagain", true).await
}

/// A whole siege, and what became of the turrets it laid. `again`: one is destroyed while it fires and revived.
async fn laid_siege(server: &Server, case: &str, again: bool) -> R<()> {
    let mut feed = kitnext::world(server).await?;
    siege_guns::gear(server, 60, 100).await?;
    // (A siege long enough for one that stands again to be seen to while it fires.)
    let more = if again { 12 } else { 0 };
    modl(server, &format!(
        "local e={E} local s=e.surface e.insert{{name='gun-turret',count=6}} e.insert{{name='piercing-rounds-magazine',count=100}} \
         for _,n in ipairs({{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}}}}) do s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end \
         for i=1,{more} do s.create_entity{{name='biter-spawner',position={{86+5*(i%4),-14+8*math.floor(i/4)}},force='enemy'}} end \
         storage.swap={{had=e.get_item_count('gun-turret'),most={{}},laid=0,paid=0}} rcon.print(1)"
    ))
    .await?;
    feed.poll().await?;
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    server.lua("game.speed=2 rcon.print(1)").await?;
    let look = format!(
        "local e={E} local o=storage.swap local n=0 \
         for _,t in ipairs(e.surface.find_entities_filtered{{type='ammo-turret',force='player'}}) do n=n+1 local k=tostring(t.unit_number) \
           o.most[k]=math.max(o.most[k] or 0,t.get_inventory(defines.inventory.turret_ammo).get_item_count()) end \
         if n>o.laid then o.laid=n o.paid=o.had-e.get_item_count('gun-turret') end \
         local dry,all=0,0 for _,m in pairs(o.most) do all=all+1 if m==0 then dry=dry+1 end end \
         rcon.print(helpers.table_to_json{{laid=o.laid,paid=o.paid,had=o.had,all=all,dry=dry,standing=n,back=e.get_item_count('gun-turret')}})"
    );
    let begin = std::time::Instant::now();
    let mut got = json!(null);
    // (The one that falls, told where it stood; and the number of the one that stands there afterwards.)
    let (mut fell, mut back) = (again, json!(null));
    while begin.elapsed().as_secs() < 180 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, &look).await?.trim()).map_err(|e| e.to_string())?;
        if feed.count("job_done") > done || feed.count("job_failed") > failed {
            break;
        }
        if fell && got["laid"].as_u64() > Some(1) {
            let at = modl(server, &format!(
                "local e={E} local j=storage.engineers[0].job if not (j and j.stage=='siege_fire') then rcon.print('') return end \
                 local t=j.turrets[1] storage.fell={{x=t.position.x,y=t.position.y}} t.destroy() rcon.print('gone')"
            ))
            .await?;
            if at.trim() == "gone" {
                fell = false;
                tokio::time::sleep(std::time::Duration::from_millis(700)).await;
                back = serde_json::from_str(modl(server, &format!(
                    "local e={E} local g=e.surface.create_entity{{name='entity-ghost',inner_name='gun-turret',position=storage.fell,force=e.force}} \
                     local _,t=g.revive{{raise_revive=true}} e.remove_item{{name='gun-turret',count=1}} storage.again=t \
                     rcon.print(helpers.table_to_json{{unit=t.unit_number,rounds=0}})"
                ))
                .await?
                .trim())
                .map_err(|e| e.to_string())?;
            }
        }
        if back != json!(null) && back["rounds"] == json!(0) {
            let n = modl(server, "local t=storage.again rcon.print(t.valid and t.get_inventory(defines.inventory.turret_ammo).get_item_count() or 0)").await?;
            back["rounds"] = json!(n.trim().parse::<u64>().unwrap_or(0));
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    let end = feed.of("job_done")[done..]
        .last()
        .map_or(json!(null), |e| e["data"]["result"].clone());
    println!("{case}: {got} again {back} {end}");
    check!(
        case,
        !again || back["rounds"].as_u64().is_some_and(|n| n > 0),
        "the one put up again is loaded: {back} {got}"
    );
    check!(
        case,
        got["laid"].as_u64().is_some_and(|n| n > 0)
            && got["paid"] == got["laid"]
            && got["dry"] == json!(0),
        "what was laid is paid for and every one is loaded: {got}"
    );
    check!(
        case,
        end["turrets_placed"].as_u64() == got["laid"].as_u64().map(|n| n + u64::from(again))
            && end["turrets_recovered"] == got["laid"]
            && got["standing"] == json!(0)
            // (The one destroyed is gone; the one that stands again came out of the pack.)
            && got["back"].as_u64() == got["had"].as_u64().map(|n| n - u64::from(again))
            && end["turrets_lost"] == json!(u64::from(again)),
        "and it is counted and taken back: {got} {end}"
    );
    Ok(())
}

/// Waves that call for more than twelve turrets, half of them in a kit chest: all are fetched and laid, no row wider than
/// six, and none is seen empty while the siege fires.
async fn siege_many(server: &Server) -> R<()> {
    let case = "defense/gunmany";
    let mut feed = kitnext::world(server).await?;
    siege_guns::gear(server, 200, 200).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface game.forces.enemy.set_evolution_factor(0.9,s) \
         e.insert{{name='gun-turret',count=10}} e.insert{{name='piercing-rounds-magazine',count=200}} e.insert{{name='rocket',count=200}} \
         local c=s.create_entity{{name='steel-chest',position={{-6.5,0.5}},force=e.force,raise_built=true}} c.insert{{name='gun-turret',count=30}} c.insert{{name='piercing-rounds-magazine',count=1000}} mod('memory').designate(r,c,'kit') \
         storage.nest={{s.create_entity{{name='small-worm-turret',position={{80,0}},force='enemy'}}}} \
         for i=0,8 do storage.nest[#storage.nest+1]=s.create_entity{{name='biter-spawner',position={{86+6*(i%4),-18+7*math.floor(i/4)}},force='enemy'}} end \
         storage.many={{n=0,dry={{}},wide=0,far=0,why=''}} rcon.print(1)"
    ))
    .await?;
    feed.poll().await?;
    let plan = modl(server, "local p,why=mod('clear_estimate').choose(storage.engineers[0],{},storage.nest) rcon.print(p and (p.method..' '..tostring(p.n)) or mod('util').words(why))").await?;
    println!("{case}: asked first: {plan}");
    let done = feed.count("job_done");
    let failed = feed.count("job_failed");
    let started = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    println!("{case}: {started}");
    server.lua("game.speed=2 rcon.print(1)").await?;
    let look = format!(
        "local r=storage.engineers[0] local e={E} local o=storage.many local j=r.job \
         if j and j.stage=='siege_fire' and j.first and j.stand then \
           local dx,dy=j.first.x-j.stand.x,j.first.y-j.stand.y local d=math.sqrt(dx*dx+dy*dy) local n,far=0,0 \
           for _,t in ipairs(j.turrets) do if t.valid then n=n+1 \
             o.wide=math.max(o.wide,math.abs((t.position.x-j.stand.x)*dy-(t.position.y-j.stand.y)*dx)/d) \
             if mod('util').distance(t.position,j.stand)>e.reach_distance then far=far+1 end \
             if t.get_inventory(defines.inventory.turret_ammo).get_item_count()==0 then o.dry[tostring(t.unit_number)]=true end end end \
           if n>o.n then o.n,o.far=n,far end end \
         local dry=0 for _ in pairs(o.dry) do dry=dry+1 end \
         rcon.print(helpers.table_to_json{{n=o.n,dry=dry,wide=o.wide,far=o.far,stage=j and j.stage or 'none'}})"
    );
    let begin = std::time::Instant::now();
    let mut got = json!(null);
    while begin.elapsed().as_secs() < 240 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, &look).await?.trim()).map_err(|e| e.to_string())?;
        if feed.count("job_done") > done || feed.count("job_failed") > failed {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
    let end = feed.of("job_done")[done..]
        .last()
        .map_or(json!(null), |e| e["data"]["result"].clone());
    let why = feed.of("job_failed")[failed..]
        .last()
        .map_or(json!(null), |e| e["data"]["reason"].clone());
    println!("{case}: {got} {end} {why}");
    check!(
        case,
        got["n"].as_u64().is_some_and(|n| n > 12),
        "more than twelve go up when the waves call for them: {got} {why}"
    );
    check!(
        case,
        got["wide"].as_f64().is_some_and(|w| w < 7.0),
        "the front is no wider than with twelve: {got}"
    );
    check!(
        case,
        got["dry"] == json!(0) && end["turrets_recovered"] == end["turrets_placed"],
        "none runs dry, and all come back: {got} {end}"
    );
    Ok(())
}

/// A survivor beside a second nest, with no rounds left for it: they are made from the kit chest, as for the first. (With the turret-creep
/// guard, so that only a siege takes it.)
async fn siege_follow(server: &Server) -> R<()> {
    let case = "defense/gunfollow";
    let mut feed = kitnext::world(server).await?;
    siege_guns::gear(server, 60, 100).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface e.force.recipes['rocket-turret'].enabled=false e.force.recipes['railgun-turret'].enabled=false \
         e.insert{{name='gun-turret',count=6}} e.insert{{name='piercing-rounds-magazine',count=100}} \
         local c=s.create_entity{{name='steel-chest',position={{-10.5,0.5}},force=e.force,raise_built=true}} c.insert{{name='iron-plate',count=200}} c.insert{{name='explosives',count=100}} mod('memory').designate(r,c,'kit') \
         storage.first,storage.second={{}},{{}} for k,l in pairs({{first={{{{'small-worm-turret',80,0}},{{'biter-spawner',84,6}},{{'biter-spawner',84,-6}}}},second={{{{'biter-spawner',86,74}}}}}}) do \
         for _,n in ipairs(l) do storage[k][#storage[k]+1]=s.create_entity{{name=n[1],position={{n[2],n[3]}},force='enemy'}} end end rcon.print(1)"
    ))
    .await?;
    feed.poll().await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    let asked = tool(&feed, "clear", json!({"x": 80, "y": 0})).await?;
    check_eq!(
        case,
        asked["first"]["method"],
        json!("siege"),
        "a siege: {asked}"
    );
    server.lua("game.speed=2 rcon.print(1)").await?;
    // The first nest down: the rockets and the other gun are gone, and a biter of it stands beside the second.
    // (Looked for and done in one call, the game run ten ticks at a time however loaded the host is: once it has set off for the second, rockets gone are a siege run dry.)
    let first = format!(
        "for _,t in ipairs(storage.first) do if t.valid then rcon.print('') return end end \
         local r=storage.engineers[0] local e={E} e.get_inventory(defines.inventory.character_ammo)[2].clear() e.remove_item{{name='rocket',count=1000}} e.get_inventory(defines.inventory.character_guns)[1].clear() \
         local u=e.surface.create_entity{{name='small-biter',position={{80,48}},force='enemy'}} u.disabled_by_script=true rcon.print(tostring(r.job and r.job.stage))"
    );
    let mut stage = String::new();
    for _ in 0..1800 {
        stage = modl(server, &first).await?;
        if !stage.trim().is_empty() {
            break;
        }
        modl(
            server,
            "game.tick_paused=true game.ticks_to_run=10 rcon.print(1)",
        )
        .await?;
        server
            .until_every(
                "ten ticks run",
                60.0,
                Duration::from_millis(5),
                async || {
                    Ok(
                        (server.lua("rcon.print(game.ticks_to_run)").await?.trim() == "0")
                            .then_some(()),
                    )
                },
            )
            .await?;
    }
    modl(server, "game.tick_paused=false rcon.print(1)").await?;
    println!("{case}: the rockets gone in stage {}", stage.trim());
    check!(
        case,
        !stage.trim().is_empty()
            && !stage.starts_with("siege_muster")
            && !stage.starts_with("siege_approach"),
        "gone before it sets off for the second: {stage}"
    );
    server.lua("game.speed=10 rcon.print(1)").await?;
    feed.until(server, "the clear job", 600.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let made = modl(server, "local c=game.surfaces[1].find_entity('steel-chest',{-10.5,0.5}) rcon.print(100-c.get_item_count('explosives'))").await?;
    let last = feed
        .of("job_done")
        .last()
        .map_or(String::new(), |e| e["data"].to_string());
    check!(
        case,
        made.trim() != "0" && !last.contains("\"fled_to\""),
        "rockets made from the kit chest for the nest the survivor ran to, and it is taken on: {} explosives used, {last}",
        made.trim()
    );
    Ok(())
}
