//! Which arm, chest and pole an electric goal's column is made of: chosen from what can be had where it stands, never by name.
use super::*;
use crate::harness::with_server;

/// The gear goal's parts, and which of them can't be had here: "arm,long,chest,pole|missing,...".
const PARTS: &str = "__ai-engineer-nayfall__ local r=storage.engineers[0] local e=r.entity local g=mod('goals').add(r,'iron-gear-wheel',30,'PLAYER') \
    local k=g.kit local ctx=mod('reach').context(e.force,e.surface,e.position) local no={} \
    for _,n in ipairs({k.inserter,k.long,k.chest,k.pole}) do if e.get_item_count(n)==0 and not mod('reach').makeable(ctx,n) then no[#no+1]=n end end \
    rcon.print(k.inserter..','..tostring(k.long)..','..k.chest..','..k.pole..'|'..table.concat(no,',')) g.status='CANCELLED'";

const VANILLA: &str = "inserter,long-handed-inserter,wooden-chest,small-electric-pole|";

/// Each on a server of its own.
pub(super) async fn run() -> R<()> {
    with_server(
        "goals-parts",
        StartOptions {
            space_age: true,
            port: Some(ports::GOALS),
            ..Default::default()
        },
        parts,
    )
    .await?;
    with_server(
        "goals-parts-taken",
        StartOptions {
            port: Some(ports::GOALS),
            fixture_mods: vec![no_wooden_chest_mod()],
            ..Default::default()
        },
        taken,
    )
    .await?;
    with_server(
        "goals-parts-lacking",
        StartOptions {
            space_age: true,
            port: Some(ports::GOALS),
            fixture_mods: vec![no_medium_pole_mod()],
            ..Default::default()
        },
        lacking,
    )
    .await?;
    with_server(
        "goals-parts-sorter",
        StartOptions {
            space_age: true,
            port: Some(ports::GOALS),
            fixture_mods: vec![no_inserter_mod()],
            ..Default::default()
        },
        sorter,
    )
    .await?;
    Ok(())
}

async fn ready(server: &Server) -> R<()> {
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    game.test_spawn(None, None, None).await?;
    server
        .lua("game.forces.player.research_all_technologies() rcon.print(1)")
        .await?;
    Ok(())
}

pub(super) async fn parts(server: &Server) -> R<()> {
    let case = "goals/parts";
    ready(server).await?;
    let nauvis = server.lua(PARTS).await?;
    check_eq!(
        case,
        nauvis.trim(),
        VANILLA,
        "on Nauvis the parts are the ones it always used"
    );
    server
        .lua(
            "__ai-engineer-nayfall__ local s=game.planets['vulcanus'].create_surface() s.request_to_generate_chunks({0,0},3) s.force_generate_chunk_requests() \
             local r=storage.engineers[0] local e=r.entity e.clear_items_inside() e.teleport(s.find_non_colliding_position('character',{0,0},40,1),s) rcon.print(1)",
        )
        .await?;
    let vulcanus = server.lua(PARTS).await?;
    check!(
        case,
        vulcanus.trim().ends_with('|')
            && !vulcanus.contains("wooden-chest")
            && !vulcanus.contains("small-electric-pole"),
        "on Vulcanus with empty hands every part can be had there: {vulcanus}"
    );
    Ok(())
}

/// A mod that takes the wooden chest away: another chest is used.
pub(super) fn no_wooden_chest_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"no-wooden-chest-fixture","version":"0.0.1","title":"no wooden chest","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"data.raw.recipe["wooden-chest"].enabled = false
data.raw.recipe["wooden-chest"].hidden = true
"#;
    (
        "no-wooden-chest-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

pub(super) async fn taken(server: &Server) -> R<()> {
    let case = "goals/parts-taken";
    ready(server).await?;
    let kit = server.lua(PARTS).await?;
    check!(
        case,
        kit.trim().ends_with('|') && !kit.contains("wooden-chest"),
        "a chest that can be made is used: {kit}"
    );
    Ok(())
}

/// A mod that takes the medium pole away, on Vulcanus: the only pole for a column is made of wood, which isn't there.
pub(super) fn no_medium_pole_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"no-medium-pole-fixture","version":"0.0.1","title":"no medium pole","author":"test","factorio_version":"2.1","dependencies":["base","space-age"]}"#;
    let data = r#"data.raw.recipe["medium-electric-pole"].enabled = false
data.raw.recipe["medium-electric-pole"].hidden = true
"#;
    (
        "no-medium-pole-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data-final-fixes.lua".to_string(), data.to_string()),
        ],
    )
}

pub(super) async fn lacking(server: &Server) -> R<()> {
    let case = "goals/parts-lacking";
    ready(server).await?;
    server
        .lua(
            "__ai-engineer-nayfall__ local s=game.planets['vulcanus'].create_surface() s.request_to_generate_chunks({0,0},3) s.force_generate_chunk_requests() \
             local r=storage.engineers[0] local e=r.entity e.clear_items_inside() e.teleport(s.find_non_colliding_position('character',{0,0},40,1),s) rcon.print(1)",
        )
        .await?;
    let said = server
        .lua(
            "__ai-engineer-nayfall__ local g=mod('goals').add(storage.engineers[0],'iron-gear-wheel',30,'PLAYER') local k={} \
             for _,b in ipairs(g.blockers or {}) do k[#k+1]=b.code end rcon.print(g.status..' '..table.concat(k,',')..' | '..tostring(g.reason))",
        )
        .await?;
    check!(
        case,
        said.starts_with("BLOCKED")
            && said.contains("NEEDS_IMPORT")
            && said.contains("small-electric-pole"),
        "the goal says which part can't be had there: {said}"
    );
    // The same asked right after a load, the poles lying in a chest of the force's farther off than a first look goes (64):
    // nobody is asked to bring what the base isn't read for yet, and the goal plans again once it is.
    server
        .lua(
            "__ai-engineer-nayfall__ local r=storage.engineers[0] local e=r.entity local s,f=e.surface,e.force local G=mod('goals') \
             for _,g in ipairs(G.list(r.id)) do G.cancel(r.id,g) end local x,y=math.floor(e.position.x)+100,math.floor(e.position.y)+0.5 \
             s.request_to_generate_chunks({x,y},1) s.force_generate_chunk_requests() for _,m in pairs(s.find_entities_filtered{area={{x-3,y-1},{x+1,y+1}}}) do m.destroy() end \
             local t={} for i=-3,1 do for j=-1,0 do t[#t+1]={name='volcanic-soil-dark',position={x+i,math.floor(y)+j}} end end s.set_tiles(t) \
             local function put(n,px,dir) return assert(s.create_entity{name=n,position={px,y},direction=dir,force=f},n) end put('transport-belt',x-1.5) put('burner-inserter',x-0.5,defines.direction.west) \
             put('steel-chest',x+0.5).insert{name='small-electric-pole',count=200} settings.global['ai-engineer-use-force-production']={value=true} storage.base_supply=nil r.own_view=nil \
             local g=G.add(r,'iron-gear-wheel',30,'PLAYER') storage.asked=g.id storage.said=tostring(g.reason) rcon.print(1)",
        )
        .await?;
    let asks = "__ai-engineer-nayfall__ local g=mod('goals').get(0,storage.asked) local k='' for _,b in ipairs(g.blockers or {}) do if b.code=='NEEDS_IMPORT' and b.item=='small-electric-pole' then k=b.text end end";
    let first = server
        .lua(&format!("{asks} rcon.print(storage.said)"))
        .await?;
    crate::suites::util::wait_ticks(server, 900).await?;
    let later = server
        .lua(&format!(
            "{asks} rcon.print(g.status..' '..tostring(g.reason))"
        ))
        .await?;
    check!(
        case,
        !first.contains("bring") && first.contains("looking through the base"),
        "asked before the base is read, it says it is looking, not what to bring: {first}"
    );
    check!(
        case,
        !later.contains("looking through") && !later.contains("small-electric-pole"),
        "read, the goal is planned again with the poles that lie there: {later}"
    );
    Ok(())
}

/// A mod that takes the plain inserter away, on Fulgora: the sorting cell is built of another one that filters.
pub(super) fn no_inserter_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"no-inserter-fixture","version":"0.0.1","title":"no inserter","author":"test","factorio_version":"2.1","dependencies":["base","space-age"]}"#;
    let data = r#"data.raw.recipe["inserter"].enabled = false
data.raw.recipe["inserter"].hidden = true
"#;
    (
        "no-inserter-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data-final-fixes.lua".to_string(), data.to_string()),
        ],
    )
}

pub(super) async fn sorter(server: &Server) -> R<()> {
    let case = "goals/parts-sorter";
    ready(server).await?;
    server
        .lua(
            "__ai-engineer-nayfall__ local s=game.planets['fulgora'].create_surface() s.request_to_generate_chunks({0,0},3) s.force_generate_chunk_requests() \
             local r=storage.engineers[0] local e=r.entity e.clear_items_inside() e.teleport(s.find_non_colliding_position('character',{0,0},40,1),s) \
             for x=8,14 do for y=8,14 do s.create_entity{name='scrap',position={e.position.x+x,e.position.y+y},amount=1000} end end rcon.print(1)",
        )
        .await?;
    let said = server
        .lua(
            "__ai-engineer-nayfall__ local g=mod('goals').add(storage.engineers[0],'copper-plate',5,'PLAYER') \
             rcon.print(g.kind..' '..g.status..' '..tostring(g.recycle and g.recycle.sort and g.recycle.sort.inserter)..' | '..tostring(g.reason))",
        )
        .await?;
    check!(
        case,
        said.contains("fast-inserter"),
        "the cell sorts with an inserter that can be had: {said}"
    );
    Ok(())
}
