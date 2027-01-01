//! Where a siege's stand goes, asked of the plan with no fight played: how far from the nests, and which way round.
//! Part of `CASE=siegeleap`.

use super::*;

/// A gun of 70 keeps its distance from the nearest nest of any group, at its first stand and at each one after, not only from
/// the nest it was measured from.
pub(super) async fn keeps_off(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    siege_guns::gear(server, 200, 0).await?;
    let got = modl(server, "local e=storage.engineers[0].entity local s=e.surface e.teleport({0,0}) \
        s.request_to_generate_chunks({60,0},6) s.force_generate_chunk_requests() \
        for _,v in pairs(s.find_entities_filtered{area={{-60,-140},{200,140}}}) do if v~=e then v.destroy() end end \
        local tiles={} for x=-60,200 do for y=-140,140 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) \
        local S,D=mod('clear_siege_spot'),mod('util').distance \
        local function nest(x,y) local n=s.create_entity{name='biter-spawner',position={x,y},force='enemy'} n.disabled_by_script=true return n end \
        local a,b=nest(100,0),nest(33,55) \
        local p=S.positions(e,{a},{proto='gun-turret',range=70,leap=true}) \
        local first=math.min(D(p.stand,a.position),D(p.stand,b.position)) local reaches=D(p.stand,a.position)<=69 \
        a.destroy() b.destroy() a,b=nest(112,0),nest(75,56) \
        local to=S.leap_spot(e,{a},{x=33,y=0},'gun-turret',70,28,3) \
        local leap=to and math.min(D(to.stand,a.position),D(to.stand,b.position)) \
        a.destroy() b.destroy() a,b=nest(112,0),nest(70,48) \
        local too=S.leap_spot(e,{a},{x=33,y=0},'gun-turret',70,28,3) \
        local floor=too and math.min(D(too.stand,a.position),D(too.stand,b.position)) \
        a.destroy() b.destroy() a=nest(118,0) \
        local list=S.stands_of({a},{stand={x=33,y=0},first=a},70,28) \
        local after=list[2] and D(list[2].at,a.position) \
        rcon.print(helpers.table_to_json{first=first,reaches=reaches,leap=leap,floor=floor,after=after})").await?;
    let v: Value = serde_json::from_str(got.trim()).map_err(|e| format!("{e}: {got}"))?;
    println!("{case}: keeps off {v}");
    check!(
        case,
        v["first"].as_f64() >= Some(66.5) && v["reaches"] == true,
        "the first stand is as far from every nest as from the one it shoots: {v}"
    );
    // (A leap may come 10 tiles nearer than the first stand's 67, and no more.)
    let within = |k: &str| v[k].as_f64().is_some_and(|d| (56.5..66.5).contains(&d));
    check!(
        case,
        within("leap") && v["floor"].as_f64() >= Some(56.5),
        "a leap comes up to 10 tiles nearer another nest than the first stand, and no nearer: {v}"
    );
    check!(
        case,
        within("after"),
        "so does the estimate's next stand: {v}"
    );
    Ok(())
}

/// The far spot on its way took no turret, and that way is taken again, shallower: the near stand it gives doesn't beat a far
/// one another way round.
pub(super) async fn not_back_near(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    let got = modl(server, "local e=storage.engineers[0].entity local s=e.surface e.teleport({0,0}) \
        s.request_to_generate_chunks({60,0},6) s.force_generate_chunk_requests() \
        for _,v in pairs(s.find_entities_filtered{area={{-60,-140},{200,140}}}) do if v~=e then v.destroy() end end \
        local tiles={} for x=-60,200 do for y=-140,140 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) \
        local n=s.create_entity{name='biter-spawner',position={100,0},force='enemy'} n.disabled_by_script=true \
        local p=mod('clear_siege_spot').positions(e,{n},{proto='gun-turret',range=70,leap=true,again={x=-1,y=0},bad={{x=35,y=0}}}) \
        rcon.print(helpers.table_to_json{far=mod('util').distance(p.stand,n.position),reached=p.reached})").await?;
    let v: Value = serde_json::from_str(got.trim()).map_err(|e| format!("{e}: {got}"))?;
    println!("{case}: taken again {v}");
    check!(
        case,
        v["far"].as_f64() >= Some(66.5) && v["reached"] == true,
        "a way taken again, near, doesn't beat a far one: {v}"
    );
    Ok(())
}

/// Trees stand in the way at the gun's distance on every side, and water leaves one side only a stand far nearer with a clear
/// line: it keeps its distance and shoots its way through.
pub(super) async fn through_trees(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    siege_guns::gear(server, 200, 0).await?;
    let got = modl(server, "local e=storage.engineers[0].entity local s=e.surface e.teleport({0,0}) \
        s.request_to_generate_chunks({60,0},6) s.force_generate_chunk_requests() \
        for _,v in pairs(s.find_entities_filtered{area={{-60,-140},{200,140}}}) do if v~=e then v.destroy() end end \
        local tiles={} for x=-60,200 do for y=-140,140 do local wet=x>=20 and x<70 and math.abs(y)<=4 \
          tiles[#tiles+1]={name=wet and 'water' or 'grass-1',position={x,y}} end end s.set_tiles(tiles) \
        local n=s.create_entity{name='biter-spawner',position={100,0},force='enemy'} n.disabled_by_script=true \
        for i=0,719 do local a=math.rad(i/2) s.create_entity{name='tree-01',position={100+50*math.cos(a),50*math.sin(a)}} end \
        local p=mod('clear_siege_spot').positions(e,{n},{proto='gun-turret',range=70,leap=true,ammo='rocket',gun='rocket-launcher'}) \
        local q=mod('clear_siege_spot').positions(e,{n},{proto='gun-turret',range=70,leap=true,ammo='rocket',gun='rocket-launcher',rounds_spare=0}) \
        rcon.print(helpers.table_to_json{far=mod('util').distance(p.stand,n.position),blocked=p.blocked,reached=p.reached,dry=q.blocked})").await?;
    let v: Value = serde_json::from_str(got.trim()).map_err(|e| format!("{e}: {got}"))?;
    println!("{case}: through trees {v}");
    check!(
        case,
        v["far"].as_f64() >= Some(66.5)
            && v["reached"] == true
            && v["blocked"].as_i64() > Some(0)
            && v["dry"] == 0,
        "it keeps the gun's distance with rounds in the way, and doesn't take a near stand for its clear line: {v}"
    );
    Ok(())
}

/// A gun that reaches 70 and a support turret that reaches `reach` (no nearer than `least`): other gear, by figures alone. (Its
/// dart is weak, so it is never the front one.)
/// `damage` of its dart, and `times` what the dart lengthens its reach by. A `stub-turret` comes with it: the same, reaching 40.
pub(super) fn gear_mod(
    reach: u32,
    least: u32,
    damage: u32,
    times: f64,
) -> (String, Vec<(String, String)>) {
    let info = r#"{"name": "other-gear-fixture", "version": "1.0.0", "title": "Other gear", "author": "test", "factorio_version": "2.1", "dependencies": ["base", "space-age"]}"#;
    let data = format!(
        r#"data.raw.gun['rocket-launcher'].attack_parameters.range = 70
data.raw.gun['rocket-launcher'].attack_parameters.cooldown = 600
local t = table.deepcopy(data.raw['ammo-turret']['gun-turret'])
t.name, t.minable.result = 'dart-turret', 'dart-turret'
local a = t.attack_parameters
a.range, a.min_range, a.cooldown, a.ammo_category = {reach}, {least}, 30, 'dart'
local d = table.deepcopy(data.raw.ammo['firearm-magazine'])
d.name, d.ammo_category = 'dart', 'dart'
d.ammo_type = {{action = {{type = 'direct', action_delivery = {{type = 'instant', target_effects = {{type = 'damage', damage = {{amount = {damage}, type = 'explosion'}}}}}}}}}}
d.ammo_type.range_modifier = {times}
local stub = table.deepcopy(t)
stub.name, stub.minable.result, stub.attack_parameters.range = 'stub-turret', 'stub-turret', 40
local j = table.deepcopy(data.raw.item['gun-turret'])
j.name, j.place_result = 'stub-turret', 'stub-turret'
local i = table.deepcopy(data.raw.item['gun-turret'])
i.name, i.place_result = 'dart-turret', 'dart-turret'
data:extend{{{{type = 'ammo-category', name = 'dart'}}, t, d, i, stub, j}}"#
    );
    (
        "other-gear-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data),
        ],
    )
}

/// What the plan says with `held` support turrets against nests and `worm`s: how far off the stand is from them and what is laid.
async fn asked(server: &Server, held: u32, stubs: u32) -> R<Value> {
    modl(server, &format!("local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.defense={{kit_on=false}} r.memory=nil \
        for _,x in pairs(s.find_entities_filtered{{force='enemy'}}) do x.destroy() end \
        for _,x in pairs(s.find_entities_filtered{{force='player'}}) do if x.valid and x.type~='character' then x.destroy() end end \
        e.clear_items_inside() e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() e.teleport({{0,0}}) \
        s.request_to_generate_chunks({{60,0}},5) s.force_generate_chunk_requests() \
        for _,i in ipairs({{{{'rocket-launcher',1}},{{'rocket',600}},{{'gun-turret',12}},{{'piercing-rounds-magazine',400}}}}) do e.insert{{name=i[1],count=i[2]}} end \
        if {held}>0 then e.insert{{name='dart-turret',count={held}}} e.insert{{name='dart',count=200}} end if {stubs}>0 then e.insert{{name='stub-turret',count={stubs}}} end storage.nest={{}} \
        for _,p in ipairs({{{{100,0}},{{104,10}}}}) do table.insert(storage.nest,s.create_entity{{name='medium-worm-turret',position=p,force='enemy'}}) end \
        for _,p in ipairs({{{{112,-4}},{{116,6}},{{118,-14}},{{108,-10}},{{122,0}},{{110,16}}}}) do table.insert(storage.nest,s.create_entity{{name='biter-spawner',position=p,force='enemy'}}) end rcon.print(1)")).await?;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let said = modl(server, "local r=storage.engineers[0] local plan,why=mod('clear_estimate').choose(r,{},storage.nest) local s=plan and plan.support \
        rcon.print(helpers.table_to_json{method=plan and plan.method,hold=plan and plan.hold,front=plan and plan.turret,support=s and s.item or 'none',n=s and s.n or 0,note=plan and plan.support_note,why=why})").await?;
    serde_json::from_str(said.trim()).map_err(|e| format!("{e}: {said}"))
}

/// The stand is at the shorter of the two arms' reach, whatever they are: a support that reaches less than the gun brings it
/// in, one that reaches as far leaves it to the gun, and one that won't be laid moves nothing and is said.
pub(super) async fn by_reach(session: &Session, options: StartOptions) -> R<()> {
    let case = "defense/siegeleap";
    for (reach, least, damage, times) in [
        (50, 0, 40, 1.0),
        (90, 0, 40, 1.0),
        (90, 80, 40, 1.0),
        (27, 0, 40, 1.0),
        (40, 0, 40, 1.6),
        (50, 0, 1, 1.0),
    ] {
        let mut o = options.clone();
        o.fixture_mods = vec![gear_mod(reach, least, damage, times)];
        o.space_age = true;
        session
            .server(o, async |server| {
                let _feed = kitnext::world(server).await?;
                let five = asked(server, 5, 0).await?;
                println!("{case}: support {reach}/{least}, five held {five}");
                check!(case, five["method"] == "siege", "a siege: {five}");
                if times > 1.0 {
                    // (The round makes it a 64-tile turret: the reach is what `range_with` says.)
                    check!(
                        case,
                        five["hold"] == 61 && five["support"] == "dart-turret",
                        "a round that lengthens its reach counts: {five}"
                    );
                } else if damage == 1 {
                    check!(
                        case,
                        five["hold"] == 67 && five["support"] == "none" && five["note"].as_str().is_some_and(|n| n.contains("save")),
                        "a support too weak to be worth coming in for stays out, and the stand at the gun's reach: {five}"
                    );
                } else if (reach, least) == (50, 0) {
                    check!(
                        case,
                        five["hold"] == 47 && five["support"] == "dart-turret",
                        "a support that reaches less than the gun brings the stand in to it: {five}"
                    );
                    let two = asked(server, 2, 0).await?;
                    let none = asked(server, 0, 0).await?;
                    println!("{case}: two {two} none {none}");
                    check!(case, two["n"] == 2 && two["hold"] == 47, "few of it held: those are laid: {two}");
                    check!(case, none["hold"] == 67 && none["support"] == "none", "none held: the gun's distance: {none}");
                } else if reach == 27 {
                    check!(
                        case,
                        five["hold"] == 67 && five["support"] == "none" && five["note"].is_null(),
                        "a turret too short to stand out of the nests' notice is no support: the gun's distance, and nothing said: {five}"
                    );
                } else if least == 0 {
                    check!(
                        case,
                        five["hold"] == 67 && five["support"] == "dart-turret",
                        "a support that outreaches the gun: the gun sets the distance: {five}"
                    );
                    let mixed = asked(server, 2, 10).await?;
                    check!(
                        case,
                        mixed["support"] == "dart-turret" && mixed["n"] == 2,
                        "few of the kind that reaches: those are laid, none of one that doesn't: {mixed}"
                    );
                } else {
                    check!(
                        case,
                        five["hold"] == 67 && five["support"] == "none",
                        "a support that can't fire so near is left out: {five}"
                    );
                }
                Ok(())
            })
            .await?;
    }
    Ok(())
}

/// Before a leap the support that goes along is taken up, and only then what stays is filled, at every stand in reach: none that
/// stays is left dry for rounds poured into one that doesn't. And the next stand is asked from the last one, wherever it stands.
pub(super) async fn leaves_loaded(server: &Server) -> R<()> {
    let case = "defense/siegeleap";
    let _feed = kitnext::world(server).await?;
    let got = modl(server, "local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.job=nil r.defense={kit_on=false} e.teleport({0,0}) \
        s.request_to_generate_chunks({100,0},8) s.force_generate_chunk_requests() \
        for _,v in pairs(s.find_entities_filtered{area={{-60,-200},{260,60}}}) do if v~=e then v.destroy() end end \
        local tiles={} for x=-60,260 do for y=-200,60 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) \
        local nest=s.create_entity{name='biter-spawner',position={74,0},force='enemy'} \
        local AMMO='piercing-rounds-magazine' local L=mod('clear_siege_leap') \
        local function filled(pack) \
          for _,t in pairs(s.find_entities_filtered{name='gun-turret'}) do t.destroy() end \
          e.clear_items_inside() e.insert{name='gun-turret',count=5} e.insert{name=AMMO,count=pack} \
          local job={turrets={},loads={},recovered=0,placed=0,describe='x',stand={x=0,y=0}} \
          local function put(x,y) local t=s.create_entity{name='gun-turret',position={x,y},force=e.force} \
            job.turrets[#job.turrets+1]=t job.loads[t.unit_number]={ammo=AMMO,each=10} return t end \
          local older,goes,stays=put(0,8),put(-8,0),put(0,-8) \
          job.plan={turret='gun-turret',proto='gun-turret',tammo=AMMO,n=3,each=10,range=70,support={range=78}} \
          job.siege={leaps=true,support={goes,stays},stands={{at={x=0,y=8},turrets={older}},{at={x=0,y=0},turrets={goes,stays}}}} \
          local to=L.ready(r,job,{nest},false) \
          local function n(t) return t.valid and t.get_inventory(defines.inventory.turret_ammo).get_item_count() or -1 end \
          return {leaps=to~=nil,goes=goes.valid,stays=n(stays),older=n(older)} end \
        local little,enough=filled(10),filled(30) \
        for _,t in pairs(s.find_entities_filtered{name='gun-turret'}) do t.destroy() end \
        e.clear_items_inside() e.insert{name='gun-turret',count=3} e.insert{name=AMMO,count=40} e.insert{name='rocket',count=100} e.teleport({74,-120}) \
        local job={group={nest},describe='x',stand={x=8,y=0},turrets={},placed=0, \
          plan={turret='gun-turret',proto='gun-turret',tammo=AMMO,ammo='rocket',gun_name='rocket-launcher',n=3,each=10,mags=1,range=70,rounds=1,blocked=0}, \
          siege={moves=1,leaps=true}} \
        mod('clear_walk').stages.siege_prepare(r,job) \
        local at=job.siege.at \
        rcon.print(helpers.table_to_json{little=little,enough=enough,at=at})").await?;
    let v: Value = serde_json::from_str(got.trim()).map_err(|e| format!("{e}: {got}"))?;
    println!("{case}: before a leap {v}");
    check!(
        case,
        v["little"]["goes"] == false && v["little"]["stays"] == 10,
        "what goes along is taken up first, and its rounds are for the one that stays: {v}"
    );
    check!(
        case,
        v["enough"]["leaps"] == true && v["enough"]["stays"] == 10 && v["enough"]["older"] == 10,
        "a stand behind the last is filled too, as far as its hands reach: {v}"
    );
    let at = |k: &str| v["at"][k].as_f64().unwrap_or(1e9);
    check!(
        case,
        at("x") < 40.0 && at("y").abs() < 30.0,
        "the next stand is asked from the last one (west of the nest), not from where it went for turrets (north): {v}"
    );
    Ok(())
}

/// Where either would do (two nests, no worm, turrets and a gun that reaches past them) the siege is taken first only when its
/// gun reaches far enough past them to go by leaps (`far`: 70); with one of 30 or the game's own 36, which stands at 33, just out
/// of a biter's sight, it is the assault, as ever. `CASE=siegefirst`.
pub(super) async fn siege_first(server: &Server, far: bool) -> R<()> {
    let case = "defense/siegefirst";
    let _feed = kitnext::world(server).await?;
    let got = modl(server, "local s=game.surfaces[1] local r=storage.engineers[0] local e=r.entity mod('jobs').cancel(r) r.job=nil r.defense={kit_on=false} e.teleport({0,0}) \
        s.request_to_generate_chunks({60,0},6) s.force_generate_chunk_requests() \
        for _,v in pairs(s.find_entities_filtered{area={{-60,-60},{160,60}}}) do if v~=e then v.destroy() end end \
        local tiles={} for x=-60,160 do for y=-60,60 do tiles[#tiles+1]={name='grass-1',position={x,y}} end end s.set_tiles(tiles) \
        e.clear_items_inside() for _,i in ipairs({{'rocket-launcher',1},{'rocket',200},{'gun-turret',10},{'piercing-rounds-magazine',200}}) do e.insert{name=i[1],count=i[2]} end \
        local nest={s.create_entity{name='biter-spawner',position={100,0},force='enemy'},s.create_entity{name='biter-spawner',position={108,6},force='enemy'}} \
        local function ask() local plan,why=mod('clear_estimate').choose(r,{},nest) return {method=plan and plan.method or 'none',estimate=plan and plan.estimate,why=why} end \
        local can=ask() \
        e.get_inventory(defines.inventory.character_guns).clear() e.get_inventory(defines.inventory.character_ammo).clear() e.remove_item{name='rocket-launcher',count=1} \
        rcon.print(helpers.table_to_json{can=can,cannot=ask()})").await?;
    let v: Value = serde_json::from_str(got.trim()).map_err(|e| format!("{e}: {got}"))?;
    println!("{case}: {v}");
    let first = if far { "siege" } else { "turrets" };
    check!(
        case,
        v["can"]["method"] == first,
        "{first} comes first with this gun: {v}"
    );
    check!(
        case,
        v["cannot"]["method"] == "turrets",
        "with no gun for a siege, the assault: {v}"
    );
    Ok(())
}

pub(super) fn short_gun_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name": "short-gun-fixture", "version": "1.0.0", "title": "Short gun", "author": "test", "factorio_version": "2.1", "dependencies": ["base"]}"#;
    let data = "data.raw.gun['rocket-launcher'].attack_parameters.range = 30";
    (
        "short-gun-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}
