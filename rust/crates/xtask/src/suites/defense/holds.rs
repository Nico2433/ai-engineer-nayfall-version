//! What a fight holds is left to it: the kit, the upkeep and the capsules ask before they change it.
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    let options = || {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        o
    };
    if wanted("holdammo") {
        session.server(options(), ammo).await?;
    }
    Ok(())
}

/// An empty field with the engineer at its middle, in heavy armor, with `items`.
pub(super) async fn field(server: &Server, items: &str) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface mod('jobs').cancel(r) r.job=nil r.engage=nil r.capsule_clouds=nil r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health e.destructible=false \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         for _,i in ipairs({{{items}}}) do e.insert{{name=i[1],count=i[2]}} end rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// The kit's pass during a fight on foot, with better rounds in the pack than the plan's: the planned ones stay in the gun.
async fn ammo(server: &Server) -> R<()> {
    let case = "defense/holdammo";
    let feed = kitnext::world(server).await?;
    field(server, "{'piercing-rounds-magazine',100}").await?;
    modl(server, &format!(
        "local e={E} e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} \
         local x=e.surface.create_entity{{name='biter-spawner',position={{40,0}},force='enemy'}} x.destructible=false rcon.print(1)"
    ))
    .await?;
    let started = feed.game.tool("clear", json!({"x": 40, "y": 0})).await?;
    check!(case, started.ok, "clear: {}", started.error);
    wait_ticks(server, 200).await?;
    const SLOT: &str = "local e=storage.engineers[0].entity local a=e.get_inventory(defines.inventory.character_ammo)[1] local j=storage.engineers[0].job rcon.print((a.valid_for_read and a.name or 'empty')..' '..tostring(j and j.kind))";
    let before = modl(server, SLOT).await?;
    modl(
        server,
        "storage.engineers[0].entity.insert{name='uranium-rounds-magazine',count=50} rcon.print(1)",
    )
    .await?;
    wait_ticks(server, 400).await?;
    let after = modl(server, SLOT).await?;
    check!(
        case,
        before.trim() == "piercing-rounds-magazine clear" && after == before,
        "the planned rounds stay in the gun: {before} then {after}"
    );
    Ok(())
}
