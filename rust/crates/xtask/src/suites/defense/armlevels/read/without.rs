//! `defense arm` without and with: what it is told not to use comes off into the kit chest and stays there until given back.
use super::*;

/// What is worn, in the grid, loaded, in the pack and in the kit chest, one line.
const HAS: &str = "local r=storage.engineers[0] local e=r.entity local c=mod('memory').chests(r,'kit')[1] local o={} \
    local w=e.get_inventory(defines.inventory.character_armor)[1] o[#o+1]='worn '..(w.valid_for_read and w.name or '-') \
    for _,q in ipairs(w.valid_for_read and w.grid and w.grid.equipment or {}) do o[#o+1]='grid '..q.name end \
    local a=e.get_inventory(defines.inventory.character_ammo) for i=1,#a do if a[i].valid_for_read then o[#o+1]='loaded '..a[i].name end end \
    for _,n in ipairs({'piercing-rounds-magazine','firearm-magazine','gun-turret','heavy-armor','battery-equipment'}) do \
    o[#o+1]=n..' pack '..e.get_main_inventory().get_item_count(n)..' chest '..c.get_item_count(n) end rcon.print(table.concat(o,'; '))";

/// `CASE=armwithout`.
pub(super) async fn without(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    chest(
        server,
        "kit",
        5.5,
        0.5,
        "{{'firearm-magazine',200},{'modular-armor',1}}",
    )
    .await?;
    role(server, 5.5, 0.5, "kit").await?;
    give(
        server,
        "{{'piercing-rounds-magazine',100},{'gun-turret',5}}",
    )
    .await?;
    server
        .lua(&format!(
            "local e={E} e.get_inventory(defines.inventory.character_armor)[1].set_stack{{name='heavy-armor'}} \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} \
             e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='piercing-rounds-magazine',count=100}} rcon.print(1)"
        ))
        .await?;
    modl(server, "storage.engineers[0].defense={} rcon.print(1)").await?;
    let barred = json!(["piercing-rounds-magazine", "gun-turret", "heavy-armor"]);
    let answer = tool(feed, "defense", json!({"action": "arm", "without": barred})).await?;
    idle(server, feed, "armwithout").await?;
    let ended = ends(feed);
    // (The kit's own passes after it: none of it comes back.)
    server.lua("game.speed=20 rcon.print(1)").await?;
    wait_ticks(server, 3600).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let got = modl(server, HAS).await?;
    let got = got.trim();
    println!("read\tarmwithout\t{got} | {answer} | {ended}");
    for part in [
        "worn modular-armor",
        "loaded firearm-magazine",
        "piercing-rounds-magazine pack 0 chest 200",
        "gun-turret pack 0 chest 5",
        "heavy-armor pack 0 chest 1",
    ] {
        if !got.contains(part) {
            bad.push(format!("armwithout: no '{part}' in {got}"));
        }
    }
    if got.contains("loaded piercing-rounds-magazine") {
        bad.push(format!("armwithout: barred rounds are loaded: {got}"));
    }
    let status = tool(feed, "defense", json!({"action": "status"})).await?;
    let listed = "piercing-rounds-magazine";
    if !status["without"].to_string().contains(listed)
        || !answer["without"].to_string().contains(listed)
    {
        bad.push(format!(
            "armwithout: the list isn't said: {status} | {answer}"
        ));
    }
    // (Nothing left to load it with: said as such.)
    let none = tool(
        feed,
        "defense",
        json!({"action": "arm", "without": ["firearm-magazine"]}),
    )
    .await?;
    idle(server, feed, "armwithout none").await?;
    let text = format!("{none}{}", ends(feed));
    println!(
        "read\tarmwithout\tnone left: {} | {text}",
        modl(server, HAS).await?.trim()
    );
    if !text.contains("that I may use") {
        bad.push(format!(
            "armwithout: a gun left with no rounds isn't said: {text}"
        ));
    }
    let back = tool(
        feed,
        "defense",
        json!({"action": "arm", "with": ["piercing-rounds-magazine", "firearm-magazine", "gun-turret", "heavy-armor"]}),
    )
    .await?;
    idle(server, feed, "armwithout with").await?;
    let got = modl(server, HAS).await?;
    println!("read\tarmwithout\twith: {} | {back}", got.trim());
    if !got.contains("loaded piercing-rounds-magazine") || !back["without"].is_null() {
        bad.push(format!(
            "armwithout: not used again: {} | {back}",
            got.trim()
        ));
    }
    Ok(())
}
