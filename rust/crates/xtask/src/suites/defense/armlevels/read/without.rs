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
    // A grid piece it is told not to use comes off the grid.
    server
        .lua(&format!(
            "local e={E} assert(e.get_inventory(defines.inventory.character_armor)[1].grid.put{{name='battery-equipment'}}) rcon.print(1)"
        ))
        .await?;
    tool(
        feed,
        "defense",
        json!({"action": "arm", "without": ["battery-equipment"]}),
    )
    .await?;
    idle(server, feed, "armwithout grid").await?;
    let got = modl(server, HAS).await?;
    println!("read\tarmwithout\tgrid: {}", got.trim());
    if got.contains("grid battery-equipment") || !got.contains("battery-equipment pack 0 chest 1") {
        bad.push(format!("armwithout: the grid piece stays: {}", got.trim()));
    }
    // A second engineer, not told: what the first gave back to the kit chest is there for it.
    tool(
        feed,
        "defense",
        json!({"action": "arm", "without": ["piercing-rounds-magazine"]}),
    )
    .await?;
    idle(server, feed, "armwithout again").await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity \
        local o=mod('engineer').create(77, e.surface, e.force, {x=8, y=4}, {1,1,1}, 'Other', 771) \
        o.entity.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} \
        mod('memory').designate(o, mod('memory').chests(r,'kit')[1], 'kit') o.defense={} mod('defense').arm_up(o, {quiet=true}) rcon.print(1)").await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    wait_ticks(server, 900).await?;
    server.lua("game.speed=1 rcon.print(1)").await?;
    let got = modl(server, "local a=storage.engineers[771].entity.get_inventory(defines.inventory.character_ammo)[1] \
        rcon.print((a.valid_for_read and a.name or 'empty')..' first has '..storage.engineers[0].entity.get_item_count('piercing-rounds-magazine'))").await?;
    println!("read\tarmwithout\tsecond engineer loaded: {}", got.trim());
    if got.trim() != "piercing-rounds-magazine first has 0" {
        bad.push(format!("armwithout: the second engineer: {}", got.trim()));
    }
    modl(server, "mod('roster').remove_engineer(771) rcon.print(1)").await?;
    Ok(())
}

/// Biters on two engineers far apart, both with turrets, grenades and better rounds in the pack; only the first is told not to use
/// them. `CASE=withoutfight`.
pub(super) async fn fight(server: &Server, feed: &mut Feed, bad: &mut Vec<String>) -> R<()> {
    reset(server, feed).await?;
    modl(server, "local r=storage.engineers[0] local e=r.entity local s=e.surface \
        local o=mod('engineer').create(77, s, e.force, {x=0, y=150}, {1,1,1}, 'Other', 771) \
        r.defense={without={['piercing-rounds-magazine']=true,['gun-turret']=true,['grenade']=true,['poison-capsule']=true}} o.defense={} \
        for _,x in ipairs({r,o}) do local c=x.entity c.character_health_bonus=3000 c.health=c.max_health \
        c.get_inventory(defines.inventory.character_armor)[1].set_stack{name='heavy-armor'} \
        c.get_inventory(defines.inventory.character_guns)[1].set_stack{name='submachine-gun'} \
        c.get_inventory(defines.inventory.character_ammo)[1].set_stack{name='firearm-magazine',count=30} \
        for _,i in ipairs({{'piercing-rounds-magazine',100},{'gun-turret',4},{'grenade',5},{'poison-capsule',5}}) do c.insert{name=i[1],count=i[2]} end \
        local at=c.position for n=1,14 do local u=s.create_entity{name='medium-biter',position={at.x+16+(n%3)*2, at.y-7+n},force='enemy'} \
        u.commandable.set_command{type=defines.command.attack,target=c,distraction=defines.distraction.none} end end rcon.print(1)").await?;
    let look = "local o={} for _,id in ipairs({0,771}) do local r=storage.engineers[id] local e=r.entity \
        o[#o+1]=table.concat({e.get_item_count('piercing-rounds-magazine'), e.get_item_count('grenade')+e.get_item_count('poison-capsule'), \
        e.get_item_count('gun-turret'), e.surface.count_entities_filtered{name='gun-turret',position=e.position,radius=40}, r.capsule_thrown or 0, \
        e.surface.count_entities_filtered{force='enemy',type='unit',position=e.position,radius=60}}, ' ') end rcon.print(table.concat(o,' '))";
    // Per engineer: most turrets standing by it, fewest better rounds it had, most thrown.
    let (mut laid, mut rounds, mut thrown, mut last) =
        ([0i64; 2], [1000i64; 2], [0i64; 2], String::new());
    server.lua("game.speed=2 rcon.print(1)").await?;
    for _ in 0..90 {
        wait_ticks(server, 20).await?;
        last = modl(server, look).await?;
        let n: Vec<i64> = last
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        if n.len() != 12 {
            return Err(format!("withoutfight: {last}").into());
        }
        for who in 0..2 {
            let at = who * 6;
            rounds[who] = rounds[who].min(n[at]);
            laid[who] = laid[who].max(n[at + 3]);
            thrown[who] = thrown[who].max(n[at + 4]);
        }
        if n[5] == 0 && n[11] == 0 {
            break;
        }
    }
    server.lua("game.speed=1 rcon.print(1)").await?;
    let told = format!(
        "turrets laid {}, better rounds {}, thrown {}",
        laid[0], rounds[0], thrown[0]
    );
    let free = format!(
        "turrets laid {}, better rounds {}, thrown {}",
        laid[1], rounds[1], thrown[1]
    );
    println!("read\twithoutfight\ttold: {told} | not told: {free} | end {last}");
    if laid[0] != 0 || rounds[0] != 100 || thrown[0] != 0 {
        bad.push(format!(
            "withoutfight: the one told used them: {told} | {last}"
        ));
    }
    if laid[1] == 0 || rounds[1] == 100 || thrown[1] == 0 {
        bad.push(format!(
            "withoutfight: the scene doesn't make the other one use all three: {free} | {last}"
        ));
    }
    modl(server, "mod('roster').remove_engineer(771) storage.engineers[0].entity.character_health_bonus=0 rcon.print(1)").await?;
    Ok(())
}
