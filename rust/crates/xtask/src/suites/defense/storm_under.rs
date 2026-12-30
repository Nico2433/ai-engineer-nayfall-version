use super::*;

/// Every spot of its ring refused, as among ruins, an attractor goes up from the search beside the body: the game puts one two tiles
/// wide half a tile off the free spot found (here the one spot of a 3x3 patch of ground), and it must not be onto the body. A long turret turned sideways is judged as it will lie.
pub(super) async fn storm_under(server: &Server) -> R<()> {
    let case = "defense/stormunder";
    planets::start_planet(server, "fulgora", Some("defense-stormunder")).await?;
    let got = server
        .mod_lua(
            "local r=storage.engineers[0] local e=r.entity local s=e.surface mod('jobs').cancel(r) r.job,r.storm=nil,nil \
             local x,y=math.floor(e.position.x),math.floor(e.position.y) s.request_to_generate_chunks({x,y},2) s.force_generate_chunk_requests() \
             for _,o in pairs(s.find_entities_filtered{area={{x-14,y-14},{x+14,y+14}}}) do if o~=e then o.destroy() end end \
             local t={} for dx=-14,14 do for dy=-14,14 do local land=dx>=-2 and dx<=0 and dy>=-1 and dy<=1 t[#t+1]={name=land and 'fulgoran-rock' or 'water',position={x+dx,y+dy}} end end s.set_tiles(t) e.teleport({x+0.5,y+0.3}) \
             e.clear_items_inside() e.insert{name='lightning-collector',count=1} \
             local U=mod('util') local real=U.can_build U.can_build=function(surface,force,name,p,...) \
               if math.max(math.abs(math.floor(p.x)-x),math.abs(math.floor(p.y)-y))>=2 then return false end return real(surface,force,name,p,...) end \
             local ok,up=pcall(mod('storm').put_rod,r) U.can_build=real \
             rcon.print(tostring(ok and up)..' '..s.count_entities_filtered{type='lightning-attractor',area=e.bounding_box}..' '..s.count_entities_filtered{name='lightning-collector'})",
        )
        .await?;
    check_eq!(
        case,
        got.trim(),
        "true 0 1",
        "put up, attractors on the body, collectors standing"
    );
    // (Three by five, two tiles east: facing north it covers nobody, turned east it would lie over the body.)
    let got = server
        .mod_lua(
            "local e=storage.engineers[0].entity local U=mod('util') local p={x=math.floor(e.position.x)+2.5,y=math.floor(e.position.y)+0.5} \
             local function takes(f) return U.off_bodies(e.surface,e.force,'railgun-turret',p,f)~=nil end \
             rcon.print(tostring(takes())..' '..tostring(takes(function() return defines.direction.east end)))",
        )
        .await?;
    check_eq!(
        case,
        got.trim(),
        "true false",
        "a railgun turret there facing north, facing east"
    );
    Ok(())
}
