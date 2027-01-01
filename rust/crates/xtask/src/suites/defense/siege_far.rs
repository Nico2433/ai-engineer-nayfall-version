//! What a clear sets off for: its arming goes far only for what the fight lacks (`CASE=armfarchest`), and a siege doesn't
//! take a base not read yet for one with nothing in it (`CASE=siegeunread`, with the owner's mods: vanilla has no siege gun).

use super::kitnext::world;
use super::*;

pub(super) async fn run(session: &Session) -> R<()> {
    if wanted("armfarchest") {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        session.server(o, arm_far_chest).await?;
    }
    if wanted("turretdry") {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        session.server(o, turret_dry).await?;
    }
    if wanted("armmortar") {
        if std::env::var_os("FACTORIO_MODS").is_some() {
            let o = super::super::combat_dump::combat_options("nauvis", ports::DEFENSE_SIEGE)?;
            session.server(o, arm_mortar).await?;
        } else {
            no_mods("armmortar");
        }
    }
    if wanted("clearunread") {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        session.server(o, clear_unread).await?;
    }
    if wanted("siegeunread") {
        if std::env::var_os("FACTORIO_MODS").is_some() {
            let o = super::super::combat_dump::combat_options("nauvis", ports::DEFENSE_SIEGE)?;
            session.server(o, siege_unread).await?;
        } else {
            no_mods("siegeunread");
        }
    }
    Ok(())
}

/// The engineer at 0,0 with a gun and its rounds and no turret, a kit chest beside it, a storage chest and a provider 200
/// tiles off with top-ups; `near` gun turrets in the kit chest and `far` in the storage chest, with rounds where there are
/// turrets. `about`: run with the scene. (What was read of the scene before's chests is dropped: a reading is kept for ten
/// seconds, and that one says these hold nothing.)
fn chests(near: u32, far: u32, about: &str) -> String {
    format!(
        "local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.defense={{kit_on=false}} r.memory=nil \
         for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
         for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
         storage.base_supply,storage.find_index,storage.standing=nil,nil,nil \
         settings.global['ai-engineer-use-force-production']={{value=true}} e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         e.insert{{name='submachine-gun'}} e.insert{{name='piercing-rounds-magazine',count=200}} \
         local function chest(name,x,y) return s.create_entity{{name=name,position={{x,y}},force='player'}} end \
         local kit=chest('steel-chest',-9.5,0.5) mod('memory').designate(r,kit,'kit') \
         local stor=chest('storage-chest',-199.5,0.5) local prov=chest('passive-provider-chest',-199.5,6.5) \
         for c,n in pairs({{[kit]={near},[stor]={far}}}) do if n>0 then c.insert{{name='gun-turret',count=n}} c.insert{{name='piercing-rounds-magazine',count=400}} end end {about} \
         stor.insert{{name='repair-pack',count=50}} prov.insert{{name='raw-fish',count=20}} prov.insert{{name='grenade',count=40}} \
         for _,p in ipairs({{{{100,0}},{{104,10}}}}) do s.create_entity{{name='small-worm-turret',position=p,force='enemy'}} end \
         for _,p in ipairs({{{{112,-4}},{{116,6}}}}) do s.create_entity{{name='biter-spawner',position=p,force='enemy'}} end \
         pcall(mod('supply').count,r,{{row='gear',exclude={{}}}}) rcon.print(1)"
    )
}

/// The job it has, and each place its steps go to take from: `item@x`.
const STEPS: &str = "local j=storage.engineers[0].job local out={} for _,st in ipairs(j and j.steps or {}) do local at=st.from or st \
    if at.x then out[#out+1]=(st.item or st.action)..'@'..math.floor(at.x) end end rcon.print(tostring(j and j.kind)..' '..table.concat(out,' '))";

async fn ordered(server: &Server, feed: &Feed, name: &str, args: Value) -> R<String> {
    tool(feed, name, args).await?;
    let got = modl(server, STEPS).await?.trim().to_string();
    modl(
        server,
        "mod('jobs').cancel(storage.engineers[0]) rcon.print(1)",
    )
    .await?;
    Ok(got)
}

/// Until the base about it is read.
async fn base_read(server: &Server) -> R<()> {
    server
        .until("the base read", 30.0, async || {
            let ready = "rcon.print(tostring(mod('supply').ready(storage.engineers[0])))";
            Ok((modl(server, ready).await?.trim() == "true").then_some(()))
        })
        .await
}

pub(super) async fn arm_far_chest(server: &Server) -> R<()> {
    let case = "defense/armfarchest";
    let mut feed = world(server).await?;
    let mut got = Vec::new();
    // (A better kind, far off only.)
    let rockets = "stor.insert{name='rocket-turret',count=10} stor.insert{name='rocket',count=200}";
    for (near, far, about, name, args) in [
        (20, 0, rockets, "clear", json!({"x": 105, "y": 0})),
        (0, 20, "", "clear", json!({"x": 105, "y": 0})),
        (20, 0, "", "defense", json!({"action": "arm"})),
    ] {
        modl(server, &chests(near, far, about)).await?;
        base_read(server).await?;
        got.push(ordered(server, &feed, name, args).await?);
    }
    println!(
        "{case}: near {}\n{case}: far {}\n{case}: arm {}",
        got[0], got[1], got[2]
    );
    check!(
        case,
        got[0].contains("gun-turret@-10")
            && !got[0].contains("@-200")
            && !got[0].contains("rocket"),
        "a clear takes its turrets from the kit chest and walks nowhere far for top-ups: {}",
        got[0]
    );
    check!(
        case,
        got[1].contains("gun-turret@-200"),
        "what the fight lacks is gone for however far: {}",
        got[1]
    );
    check!(
        case,
        got[2].contains("repair-pack@-200"),
        "an `arm` the player orders still goes far for its top-ups: {}",
        got[2]
    );
    // Too few near: it arms with what is near, judges, and goes for the rest; nothing else comes from there.
    modl(server, &chests(1, 20, "")).await?;
    base_read(server).await?;
    tool(&feed, "clear", json!({"x": 105, "y": 0})).await?;
    let first = modl(server, STEPS).await?.trim().to_string();
    let begin = std::time::Instant::now();
    let mut then = String::new();
    while begin.elapsed().as_secs() < 60 && !then.contains("@-200") {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        then = modl(server, STEPS).await?.trim().to_string();
    }
    feed.poll().await?;
    let ended = format!(
        "{:?} {:?}",
        feed.of("job_done").last().map(|e| e["data"].to_string()),
        feed.of("job_failed").last().map(|e| e["data"].to_string())
    );
    println!("{case}: too few near {first}\n{case}: then {then}\n{case}: ended {ended}");
    check!(
        case,
        first.contains("gun-turret@-10")
            && !first.contains("@-200")
            && then.contains("gun-turret@-200")
            && !["repair-pack", "raw-fish", "grenade"]
                .iter()
                .any(|n| then.contains(n)),
        "the missing turrets are gone for, and no top-up with them: {first} then {then}"
    );
    Ok(())
}

/// A clear with a mortar in the pack and its bombs in a chest nobody gave it, the base's chests not to be read for `ticks`
/// (supply's clock runs out after 600). `about`: run with the scene.
async fn siege(server: &Server, feed: &mut Feed, ticks: u64, about: &str) -> R<Value> {
    let set = format!(
        "local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.defense={{kit_on=false}} r.memory=nil \
         for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
         for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
         settings.global['ai-engineer-use-force-production']={{value=true}} game.forces.enemy.set_evolution_factor(0.3,s) \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         for _,i in ipairs({{{{'sniper-rifle',1}},{{'sniper-magazine-1',150}},{{'gun-turret',8}},{{'piercing-rounds-magazine',200}},{{'stone-wall',20}},{{'mortar-turret',5}}}}) do e.insert{{name=i[1],count=i[2]}} end \
         local c=s.create_entity{{name='steel-chest',position={{20.5,12.5}},force='player'}} c.insert{{name='mortar-bomb',count=20}} \
         for _,p in ipairs({{{{100,0}},{{104,10}}}}) do s.create_entity{{name='medium-worm-turret',position=p,force='enemy'}} end \
         for _,p in ipairs({{{{112,-4}},{{116,6}},{{118,-14}}}}) do s.create_entity{{name='biter-spawner',position=p,force='enemy'}} end \
         {about} local B=mod('base_supply') local S=mod('supply') HOLDERS=HOLDERS or B.holders LOOK=LOOK or S.look_over \
         local asked=game.tick local till=asked+{ticks} \
         S.look_over=function(rec) if game.tick<till then return game.tick>asked+600 end return LOOK(rec) end \
         B.holders=function(...) if game.tick<till then return {{}},true end return HOLDERS(...) end \
         storage.sup={{asked=game.tick,fetched=false,planned='none'}} rcon.print(1)"
    );
    modl(server, &set).await?;
    let (done, failed, notes) = (
        feed.count("job_done"),
        feed.count("job_failed"),
        feed.count("goal_note"),
    );
    tool(feed, "clear", json!({"x": 105, "y": 0})).await?;
    server.lua("game.speed=2 rcon.print(1)").await?;
    let look = "local j=storage.engineers[0].job local o=storage.sup \
        if j and j.stage=='siege_fetch' then o.fetched=true end \
        if j and j.plan and j.plan.support then o.planned=j.plan.support.item end \
        if j and j.stage and j.stage:find('^siege') and not o.left then o.left=game.tick-o.asked end \
        rcon.print(helpers.table_to_json(o))";
    let mut got = json!(null);
    let begin = std::time::Instant::now();
    while begin.elapsed().as_secs() < 240 {
        feed.poll().await?;
        got = serde_json::from_str(modl(server, look).await?.trim()).map_err(|e| e.to_string())?;
        if feed.count("job_done") > done || feed.count("job_failed") > failed {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    server.lua("game.speed=1 rcon.print(1)").await?;
    modl(
        server,
        "mod('base_supply').holders=HOLDERS mod('supply').look_over=LOOK rcon.print(1)",
    )
    .await?;
    got["cleared"] = json!(feed.count("job_done") > done);
    got["why"] = json!(
        feed.of("job_failed")[failed..]
            .last()
            .map(|e| e["data"]["reason"].to_string())
    );
    got["said"] = json!(
        feed.of("goal_note")[notes..]
            .iter()
            .map(|e| e["data"]["result"].to_string())
            .collect::<Vec<_>>()
    );
    Ok(got)
}

pub(super) async fn siege_unread(server: &Server) -> R<()> {
    let case = "defense/siegeunread";
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    let mut feed = Feed::new(server.game("defense-siegeunread"));
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    let late = siege(server, &mut feed, 180, "").await?;
    let never = siege(server, &mut feed, 1_000_000, "").await?;
    // (A biter 30 tiles off, held where it is: chased, it waits for nothing.)
    let chased = siege(server, &mut feed, 1_000_000, "s.create_entity{name='small-biter',position={-30,0},force='enemy'}.disabled_by_script=true").await?;
    println!("{case}: read late {late}\n{case}: never read {never}\n{case}: chased {chased}");
    let unread = |v: &Value| v["said"].to_string().contains("still isn't read");
    check!(
        case,
        late["fetched"] == json!(true)
            && late["planned"] == json!("mortar-turret")
            && !unread(&late)
            && late["cleared"] == json!(true),
        "read after three seconds, the mortar's rounds are fetched: {late}"
    );
    check!(
        case,
        never["fetched"] == json!(false)
            && never["left"]
                .as_u64()
                .is_some_and(|t| (600..900).contains(&t))
            && unread(&never)
            && never["cleared"] == json!(true),
        "never read, it leaves after ten seconds and says what it goes without: {never}"
    );
    check!(
        case,
        chased["left"].as_u64().is_some_and(|t| t < 300),
        "with a biter about there is no wait: {chased}"
    );
    Ok(())
}

/// Gun turrets with their rounds held, beside every other kind of turret with none: the fight is planned round one that has them.
pub(super) async fn turret_dry(server: &Server) -> R<()> {
    let case = "defense/turretdry";
    let feed = world(server).await?;
    modl(server, "local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity r.defense={kit_on=false} \
         e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} \
         e.insert{name='submachine-gun'} e.insert{name='piercing-rounds-magazine',count=200} e.insert{name='gun-turret',count=12} \
         for name,p in pairs(prototypes.get_entity_filtered{{filter='type',type='ammo-turret'}}) do local it=name~='gun-turret' and p.items_to_place_this if it and it[1] then e.insert{name=it[1].name,count=5} end end \
         for _,p in ipairs({{100,0},{104,10}}) do s.create_entity{name='small-worm-turret',position=p,force='enemy'} end \
         for _,p in ipairs({{112,-4},{116,6}}) do s.create_entity{name='biter-spawner',position=p,force='enemy'} end rcon.print(1)").await?;
    let picked = modl(server, "local e=storage.engineers[0].entity local arms=mod('arms') \
         local nest=e.surface.find_entities_filtered{force='enemy'} local T=mod('threat') local foes={} for _,x in ipairs(nest) do foes[#foes+1]=T.entry(x.prototype,1) end \
         local t=arms.item_for(e.force,'ammo-turret',function(n) return e.get_item_count(n) end,e,nil,{enemies=foes}) \
         local fits=arms.categories(mod('gun_proto').attack(prototypes.item[t].place_result))[prototypes.item['piercing-rounds-magazine'].ammo_category.name] \
         rcon.print(t..' '..tostring(fits==true))").await?.trim().to_string();
    let ordered = tool(&feed, "clear", json!({"x": 105, "y": 0}))
        .await
        .map(|v| v.to_string());
    println!("{case}: picked {picked}\n{case}: clear {ordered:?}");
    check!(
        case,
        picked.ends_with(" true"),
        "the turret picked is one it has rounds for: {picked}"
    );
    check!(
        case,
        ordered.is_ok(),
        "and the nest is taken on with what is held: {ordered:?}"
    );
    Ok(())
}

/// Mortars in the pack and no gun turret held or near: they hold no front, so the base's gun turrets are still gone for.
pub(super) async fn arm_mortar(server: &Server) -> R<()> {
    let case = "defense/armmortar";
    let feed = world(server).await?;
    modl(
        server,
        &chests(0, 20, "e.insert{name='mortar-turret',count=5}"),
    )
    .await?;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let ordered = tool(&feed, "clear", json!({"x": 105, "y": 0}))
        .await
        .map(|v| v.to_string());
    let steps = modl(server, STEPS).await?.trim().to_string();
    println!("{case}: clear {ordered:?}\n{case}: steps {steps}");
    check!(
        case,
        ordered.is_ok() && steps.contains("gun-turret@-200"),
        "it fetches them and sets off: {ordered:?} {steps}"
    );
    Ok(())
}

/// A clear under way that chooses again with the base not read for `ticks` (supply's clock runs out after 600): how many ticks it
/// took to choose, and how often it said the base wasn't read. `about`: run in the same tick.
async fn chosen(server: &Server, feed: &mut Feed, ticks: u64, about: &str) -> R<(u64, usize)> {
    modl(server, "local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.defense={kit_on=false} \
         for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
         for _,x in pairs(s.find_entities_filtered{force='player'}) do if x.valid and x.type~='character' then x.destroy() end end \
         settings.global['ai-engineer-use-force-production']={value=true} e.clear_items_inside() e.teleport({0,0}) e.health=e.max_health \
         e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} e.insert{name='submachine-gun'} \
         e.insert{name='piercing-rounds-magazine',count=200} e.insert{name='gun-turret',count=12} \
         for _,p in ipairs({{100,0},{104,10}}) do s.create_entity{name='small-worm-turret',position=p,force='enemy'} end \
         for _,p in ipairs({{112,-4},{116,6}}) do s.create_entity{name='biter-spawner',position=p,force='enemy'} end rcon.print(1)").await?;
    let notes = feed.count("goal_note");
    tool(feed, "clear", json!({"x": 105, "y": 0})).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local s=r.entity.surface {about} local S=mod('supply') READY=READY or S.ready LOOK=LOOK or S.look_over \
         local asked=game.tick local till=asked+{ticks} \
         S.ready=function(rec) if game.tick<till then return false end return READY(rec) end \
         S.look_over=function(rec) if game.tick<till then return game.tick>asked+600 end return LOOK(rec) end \
         r.job.stage='pick' r.job.look_at=nil storage.chose={{asked=asked}} rcon.print(1)"
    ))
    .await?;
    let look = "local j=storage.engineers[0].job local o=storage.chose if not o.after and (not j or j.stage~='pick') then o.after=game.tick-o.asked end rcon.print(o.after or -1)";
    let begin = std::time::Instant::now();
    let mut after = -1;
    while begin.elapsed().as_secs() < 60 && after < 0 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        after = modl(server, look)
            .await?
            .trim()
            .parse::<i64>()
            .unwrap_or(-1);
    }
    feed.poll().await?;
    modl(server, "local S=mod('supply') S.ready=READY S.look_over=LOOK mod('jobs').cancel(storage.engineers[0]) rcon.print(1)").await?;
    let said = feed.of("goal_note")[notes..]
        .iter()
        .filter(|e| e["data"]["result"].to_string().contains("haven't read"))
        .count();
    Ok((after.max(0) as u64, said))
}

pub(super) async fn clear_unread(server: &Server) -> R<()> {
    let case = "defense/clearunread";
    let mut feed = world(server).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let late = chosen(server, &mut feed, 180, "").await?;
    let never = chosen(server, &mut feed, 1_000_000, "").await?;
    let chased = chosen(server, &mut feed, 1_000_000, "s.create_entity{name='small-biter',position={-30,0},force='enemy'}.disabled_by_script=true").await?;
    let up = chosen(server, &mut feed, 1_000_000, "r.job.placed=1").await?;
    println!(
        "{case}: (ticks to choose, times said) read late {late:?} never {never:?} chased {chased:?} turret up {up:?}"
    );
    check!(
        case,
        late.0 >= 180 && late.1 == 0,
        "it chooses with the base read: {late:?}"
    );
    check!(
        case,
        never.0 >= 600 && never.1 == 1,
        "never read, it goes on after ten seconds and says so: {never:?}"
    );
    check!(
        case,
        chased.0 < 120 && chased.1 == 1,
        "chased, it doesn't wait and says so: {chased:?}"
    );
    check!(
        case,
        up.0 < 120 && up.1 == 1,
        "with a turret up it doesn't wait and says so: {up:?}"
    );
    Ok(())
}
