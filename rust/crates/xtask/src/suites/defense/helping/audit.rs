//! Helping who it follows, what a reading of the code found (`CASE=helpinside,helpfew,helpwalks`).
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    if wanted("helpinside") {
        for second in [false, true] {
            session
                .server(
                    StartOptions::port(ports::DEFENSE_BYSTANDERS),
                    async |s: &Server| helpinside(s, second).await,
                )
                .await?;
        }
    }
    if wanted("helpfew") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpfew)
            .await?;
    }
    if wanted("helpwalks") {
        session
            .server(StartOptions::port(ports::DEFENSE_BYSTANDERS), helpwalks)
            .await?;
    }
    Ok(())
}

/// Who it follows hits them once more; whole again first, so that what is fired at them never ends the scene.
async fn they_hit(server: &Server) -> R<()> {
    modl(server, "for _,x in ipairs{storage.worm,storage.nest} do if x.valid then x.health=x.max_health end end rcon.print(1)").await?;
    modl(server, THEY_HIT).await?;
    let helping = modl(
        server,
        "rcon.print(tostring(mod('struck').helping(storage.engineers[0])~=nil))",
    )
    .await?;
    check_eq!(
        "defense/helpaudit",
        helping.trim(),
        "true",
        "it is helping them"
    );
    Ok(())
}

/// Helping begins with it inside the worm's reach, behind them: it walks out of it. `second`: another worm stands where the
/// straight way out leads, and it doesn't step into that one.
async fn helpinside(server: &Server, second: bool) -> R<()> {
    let more = format!(
        "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity local s=e.surface \
         e.remove_item{{name='rocket-launcher'}} e.remove_item{{name='rocket',count=40}} f.teleport({{21,0}}) e.teleport({{18.5,0}}) \
         storage.nest.destroy() storage.nest=storage.worm \
         if {second} then storage.two=s.create_entity{{name='small-worm-turret',position={{2,-20}},force='enemy'}} storage.two.disabled_by_script=true end \
         rcon.print(1)"
    );
    let _feed = helped(server, "defense-helpinside", &more).await?;
    const AWAY: &str = "local e,U=storage.engineers[0].entity,mod('util') local w,t=storage.worm,storage.two \
        rcon.print(helpers.table_to_json{one=U.distance(e.position,w.position),reach=w.prototype.attack_parameters.range, \
        two=t and U.distance(e.position,t.position) or 999,two_reach=t and t.prototype.attack_parameters.range or 0})";
    let mut nearest_two = f64::MAX;
    for _ in 0..24 {
        they_hit(server).await?;
        wait_ticks(server, 15).await?;
        let got = modj(server, AWAY).await?;
        nearest_two = nearest_two
            .min(got["two"].as_f64().unwrap_or(0.0) - got["two_reach"].as_f64().unwrap_or(0.0));
    }
    let got = modj(server, AWAY).await?;
    println!("helpinside second={second}: {got} nearest to the second's range {nearest_two:.1}");
    check!(
        "defense/helpinside",
        got["one"].as_f64() > got["reach"].as_f64(),
        "out of the worm's reach (second {second}): {got}"
    );
    check!(
        "defense/helpinside",
        nearest_two > 0.0,
        "never into the other's reach: {nearest_two}"
    );
    Ok(())
}

/// With ten rockets in the launcher and forty in the pack it goes on firing at the nest and never has few: the game fills a
/// character's slot from the pack at its first shot, so the rounds in the gun are all it has (`shot::kept` counts those).
async fn helpfew(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helpfew", "local r,o=storage.engineers[0],storage.engineers[1] local e,f=r.entity,o.entity \
        e.clear_items_inside() e.insert{name='heavy-armor'} e.insert{name='rocket-launcher'} e.insert{name='submachine-gun'} e.insert{name='firearm-magazine',count=20} \
        local a=e.get_inventory(defines.inventory.character_ammo) local g=e.get_inventory(defines.inventory.character_guns) \
        for i=1,#g do if g[i].valid_for_read and g[i].name=='rocket-launcher' then a[i].set_stack{name='rocket',count=10} end end e.get_main_inventory().insert{name='rocket',count=40} \
        f.teleport({3,0}) e.teleport({1,0}) rcon.print(1)").await?;
    for _ in 0..10 {
        they_hit(server).await?;
        wait_ticks(server, 60).await?;
        println!("DBG {}", modl(server, "local r=storage.engineers[0] local e=r.entity local i=e.selected_gun_index local a=e.get_inventory(defines.inventory.character_ammo) local out={} for k=1,#a do out[#out+1]=a[k].valid_for_read and (a[k].name..' '..a[k].count) or '-' end rcon.print(string.format('sel %d shoot %d rockets %d slots %s few %s', i, e.shooting_state.state, e.get_item_count('rocket'), table.concat(out,' | '), tostring(r.job.few)))").await?);
    }
    let got = modj(server, "local r=storage.engineers[0] local a=r.entity.get_inventory(defines.inventory.character_ammo) local n=0 for k=1,#a do if a[k].valid_for_read and a[k].name=='rocket' then n=a[k].count end end rcon.print(helpers.table_to_json{rockets=r.entity.get_item_count('rocket'),slot=n,few=r.job.few or false})").await?;
    println!("helpfew: {got}");
    check!(
        "defense/helpfew",
        got["rockets"].as_i64() <= Some(45)
            && got["slot"] == got["rockets"]
            && got["few"] == json!(false),
        "fifty rockets are not few: {got}"
    );
    Ok(())
}

/// On the way to the edge, from far off and off the eight directions, it keeps to a walk while the edge moves little (7 walks
/// here; 18 with one for every look).
async fn helpwalks(server: &Server) -> R<()> {
    let _feed = helped(server, "defense-helpwalks", "local e,f=storage.engineers[0].entity,storage.engineers[1].entity f.teleport({16,0}) e.teleport({-47,-31}) \
        storage.walks=0 rcon.print(1)").await?;
    const LOOK: &str = "local r=storage.engineers[0] local w=r.job and r.job.walk if w and w~=storage.last then storage.walks=storage.walks+1 storage.last=w end \
        local edge=r.job and r.job.edge local U=mod('util') \
        rcon.print(helpers.table_to_json{walks=storage.walks,left=edge and edge.spot and U.distance(r.entity.position,edge.spot) or 999})";
    let mut got = json!(null);
    for i in 0..120 {
        if i % 10 == 0 {
            they_hit(server).await?;
        }
        wait_ticks(server, 5).await?;
        got = modj(server, LOOK).await?;
        if got["left"].as_f64() < Some(1.5) {
            break;
        }
    }
    println!("helpwalks: {got}");
    check!(
        "defense/helpwalks",
        got["left"].as_f64() < Some(1.5) && got["walks"].as_i64() <= Some(9),
        "there, on few walks: {got}"
    );
    Ok(())
}
