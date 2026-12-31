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
