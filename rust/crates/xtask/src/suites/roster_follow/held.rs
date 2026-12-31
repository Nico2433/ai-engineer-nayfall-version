//! The hold of a slow gun on a run to its turrets, on a follow that goes on after it.

use super::*;

/// A leg turned back beside its own loaded turrets is run with a slow gun held. The walk over, the follow fires again (a
/// biter comes at it), and turned back a second time it holds again.
pub(super) async fn fires_after_turn_back(server: &Server) -> R<()> {
    raw_ok(
        server,
        "test_engineer",
        json!({"owner": 181, "id": 196, "name": "Eve Far", "position": {"x": -90, "y": 0}}),
    )
    .await?;
    lua(server, "local e = storage.engineers[191].entity e.clear_items_inside() e.health = e.max_health storage.engineers[191].defense = {kit_on = false} storage.engineers[196].entity.clear_items_inside() e.teleport({0, 0}) \
        e.get_inventory(defines.inventory.character_guns).insert{name = 'submachine-gun'} e.get_inventory(defines.inventory.character_ammo).insert{name = 'firearm-magazine', count = 5} e.selected_gun_index = 1 rcon.print('{}')").await?;
    const TURRETS: &str = "local e = storage.engineers[191].entity for i = 0, 7 do local t = e.surface.create_entity{name = 'gun-turret', position = {-8 * i, 6}, force = e.force} t.insert{name = 'firearm-magazine', count = 20} end rcon.print('{}')";
    const CLEAR: &str = "local e = storage.engineers[191].entity for _, t in pairs(e.surface.find_entities_filtered{name = 'gun-turret'}) do t.destroy() end rcon.print('{}')";
    let called_back = |what: &'static str| async move {
        lua(server, TURRETS).await?;
        to(server, 196, -90.0, 0.0).await?;
        waits_tick(server, 120).await?;
        crowd(server, -90, 0).await?;
        server
            .until(what, 40.0, async || {
                let got = lua(server, "local j = storage.engineers[191].job rcon.print(helpers.table_to_json({held = j.turned ~= nil and (j.fires == false or (j.held_till or 0) > game.tick)}))").await?;
                Ok((got["held"] == json!(true)).then_some(()))
            })
            .await
    };
    ok_call(server, 191, "follow_me", json!({"engineer": "196"})).await?;
    called_back("turned back to its turrets, the gun held").await?;
    server
        .until("the walk back to be over", 60.0, async || {
            let got = lua(server, "rcon.print(helpers.table_to_json({over = storage.engineers[191].job.turned == nil}))").await?;
            Ok((got["over"] == json!(true)).then_some(()))
        })
        .await?;
    lua(server, CLEAR).await?;
    no_crowd(server).await?;
    waits_tick(server, 90).await?;
    lua(server, "local e = storage.engineers[191].entity local am = e.get_inventory(defines.inventory.character_ammo)[1] am.set_stack{name = 'firearm-magazine', count = 5} \
        local u = e.surface.create_entity{name = 'small-biter', position = {e.position.x, e.position.y - 6}, force = 'enemy'} u.disabled_by_script = true storage.follow_biter = u rcon.print('{}')").await?;
    waits_tick(server, 180).await?;
    let got = lua(server, "local u = storage.follow_biter local e = storage.engineers[191].entity rcon.print(helpers.table_to_json({hurt = not u.valid or u.health < u.max_health, job = storage.engineers[191].job.kind, \
        fires = storage.engineers[191].job.fires, held_till = storage.engineers[191].job.held_till, tick = game.tick, rounds = e.get_inventory(defines.inventory.character_ammo)[1].valid_for_read and e.get_inventory(defines.inventory.character_ammo)[1].count or 0}))").await?;
    check!(
        T,
        got["hurt"] == json!(true),
        "it fires once the walk is over: {got}"
    );
    check_eq!(T, got["job"].clone(), json!("follow"), "and still follows");
    no_crowd(server).await?;
    waits(server, "to catch up again", 191, 196, 5.0).await?;
    waits_tick(server, 120).await?;
    to(server, 191, 0.0, 0.0).await?;
    called_back("turned back a second time, held again").await?;
    lua(server, CLEAR).await?;
    no_crowd(server).await?;
    Ok(())
}
