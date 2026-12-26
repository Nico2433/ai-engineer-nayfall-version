use super::*;

/// The vanilla stand-ins: a submachine gun for the bulk and a rocket launcher as the long, heavy gun.
async fn gear(server: &Server, rockets: i32, smg_rounds: i32) -> R<()> {
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface mod('jobs').cancel(r) r.job=nil r.engage=nil r.defense={{kit_on=false}} \
         for _,x in pairs(s.find_entities_filtered{{}}) do if x~=e and x.valid then x.destroy() end end \
         e.clear_items_inside() e.teleport({{0,0}}) e.health=e.max_health game.speed=1 game.forces.enemy.set_evolution_factor(0.3,s) \
         e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
         local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) \
         g[1].set_stack{{name='submachine-gun'}} g[2].set_stack{{name='rocket-launcher'}} \
         if {smg_rounds}>0 then a[1].set_stack{{name='piercing-rounds-magazine',count={smg_rounds}}} end a[2].set_stack{{name='rocket',count={rockets}}} rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// A biter that stands and bites nothing.
async fn biter(server: &Server, kind: &str, x: f64) -> R<()> {
    modl(server, &format!(
        "local u=game.surfaces[1].create_entity{{name='{kind}',position={{{x},0}},force='enemy'}} u.disabled_by_script=true rcon.print(1)"
    ))
    .await?;
    Ok(())
}

/// Rockets left, in the slot and the pack.
async fn rockets(server: &Server) -> R<f64> {
    num(
        server,
        &format!("local e={E} rcon.print(e.get_item_count('rocket'))"),
    )
    .await
}

pub(super) async fn siege_guns(server: &Server) -> R<()> {
    let case = "defense/gunsiege";
    let mut feed = kitnext::world(server).await?;

    // A small biter past the submachine gun's reach: not worth a rocket. The gun is in hand and waits.
    gear(server, 20, 50).await?;
    biter(server, "small-biter", 28.0).await?;
    wait_ticks(server, 300).await?;
    let hand = modl(server, &format!("local e={E} rcon.print(e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index].name)")).await?;
    check!(
        case,
        rockets(server).await? == 20.0 && hand.trim() == "submachine-gun",
        "a small biter out of the gun's reach is waited for: {} rockets, {hand} in hand",
        rockets(server).await?
    );
    // One the submachine gun hardly scratches: that is what the rockets are for.
    gear(server, 20, 50).await?;
    biter(server, "behemoth-biter", 28.0).await?;
    wait_ticks(server, 300).await?;
    check!(
        case,
        rockets(server).await? < 20.0,
        "a behemoth, which the gun hardly scratches, gets rockets"
    );
    // Nothing else with rounds: the rockets go.
    gear(server, 20, 0).await?;
    biter(server, "small-biter", 28.0).await?;
    wait_ticks(server, 300).await?;
    check!(
        case,
        rockets(server).await? < 20.0,
        "with no other gun loaded the rockets are used"
    );
    // While a siege is planned, its rockets are its own: a behemoth on the way gets one only past what the plan counts on, or
    // when the engineer is badly hurt.
    gear(server, 8, 50).await?;
    biter(server, "behemoth-biter", 28.0).await?;
    let asked = modl(server, "local r=storage.engineers[0] local e=r.entity local K=mod('defense').kit \
        r.job={kind='clear',stage='siege_muster',plan={method='siege',gun=2,ammo='rocket',mags=10}} \
        local function gun() r.engage=nil local x=K.engage(r) return x and x.gun or 'none' end \
        local out=gun() e.get_inventory(defines.inventory.character_ammo)[2].count=15 out=out..' '..gun() \
        e.get_inventory(defines.inventory.character_ammo)[2].count=8 e.health=e.max_health*0.3 out=out..' '..gun() \
        r.job=nil r.engage=nil e.health=e.max_health rcon.print(out)").await?;
    check_eq!(
        case,
        asked.trim(),
        "none rocket-launcher rocket-launcher",
        "reserved, spare, and to save its life"
    );

    Ok(())
}
