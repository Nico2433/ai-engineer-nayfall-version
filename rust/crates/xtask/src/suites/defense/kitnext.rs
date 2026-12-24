use super::*;

/// A flat Space Age world of its own, everything researched, the standing kit off.
async fn world(server: &Server) -> R<Feed> {
    let mut feed = Feed::new(server.game("defense-test"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(200, true)).await?;
    server
        .lua("game.forces.player.research_all_technologies() game.speed=5 rcon.print(1)")
        .await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    set_kit(server, false).await?;
    Ok(feed)
}

/// `arm`, and its report: at once, or in the job_done of the job that fetched first.
async fn arm_report(server: &Server, feed: &mut Feed) -> R<Value> {
    feed.events.clear();
    let r = tool(feed, "defense", json!({"action": "arm"})).await?;
    if r["note"].is_string() {
        return Ok(r);
    }
    feed.until(server, "the arming", 120.0, |f| {
        f.count("job_done") + f.count("job_failed") > 0
    })
    .await?;
    Ok(feed
        .of("job_done")
        .first()
        .map_or(Value::Null, |d| d["data"]["result"].clone()))
}

/// Equipment is named as worth crafting only when the grid plan, given one, fits it and gains something by it.
pub(super) async fn grid_offer(server: &Server) -> R<()> {
    let case = "defense/gridoffer";
    let mut feed = world(server).await?;
    modl(
        server,
        &format!(
            "local e={E} e.clear_items_inside() e.insert{{name='power-armor'}} e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor'}} \
             e.get_main_inventory().remove{{name='power-armor',count=1}} \
             local g=e.get_inventory(defines.inventory.character_armor)[1].grid g.put{{name='fission-reactor-equipment'}} g.put{{name='personal-roboport-mk2-equipment'}} \
             e.insert{{name='construction-robot',count=20}} \
             local c=e.surface.create_entity{{name='steel-chest',position={{4.5,0.5}},force='player'}} c.insert{{name='personal-roboport-equipment'}} c.insert{{name='solar-panel-equipment'}} rcon.print(1)"
        ),
    )
    .await?;
    let r = arm_report(server, &mut feed).await?;
    let note = r["note"].as_str().unwrap_or("").to_string();
    println!("offers: {note}");
    check!(
        case,
        !note.contains("personal-roboport-equipment"),
        "a weaker second roboport is not named: {note}"
    );
    check!(
        case,
        !note.contains("solar-panel-equipment"),
        "a generator nothing draws on is not named: {note}"
    );
    check!(
        case,
        note.contains("shield") && note.contains("HP"),
        "a shield is named with what it brings: {note}"
    );
    let better = r["better"].to_string();
    check!(
        case,
        !better.contains("personal-roboport-equipment")
            && !better.contains("solar-panel-equipment"),
        "nor are stored ones the plan would not fit: {better}"
    );
    // And what is named goes in when it is had.
    modl(
        server,
        &format!("{E}.insert{{name='energy-shield-mk2-equipment'}} rcon.print(1)"),
    )
    .await?;
    arm_report(server, &mut feed).await?;
    let worn = modl(server, &format!("local g={E}.get_inventory(defines.inventory.character_armor)[1].grid rcon.print(g.count('energy-shield-mk2-equipment'))")).await?;
    check_eq!(case, worn.trim(), "1", "the named shield is fitted");
    Ok(())
}

/// The kit fetches the fuel with the most energy, and a seed only when nothing else burns.
pub(super) async fn kit_fuel(server: &Server) -> R<()> {
    let case = "defense/kitfuel";
    let _feed = world(server).await?;
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() \
             local c=s.create_entity{{name='steel-chest',position={{4.5,0.5}},force='player'}} \
             for _,i in ipairs({{{{'yumako-seed',50}},{{'wood',50}},{{'coal',50}},{{'solid-fuel',50}}}}) do c.insert{{name=i[1],count=i[2]}} end \
             mod('memory').designate(r,c,'kit',{{name='fuel'}}) storage.fuel_chest=c \
             s.create_entity{{name='tank',position={{-5,0}},force='player'}} rcon.print(1)"
        ),
    )
    .await?;
    let fuels = "local r=storage.engineers[0] local o={} for _,w in ipairs(mod('kit').fetch_plan(r)) do local p=prototypes.item[w.item] if p.fuel_value>0 then o[#o+1]=w.item end end table.sort(o) rcon.print(table.concat(o,','))";
    let best = modl(server, fuels).await?;
    check_eq!(
        case,
        best.trim(),
        "solid-fuel",
        "the fuel with the most energy"
    );
    modl(
        server,
        "storage.fuel_chest.remove_item{name='solid-fuel',count=50} storage.fuel_chest.remove_item{name='coal',count=50} rcon.print(1)",
    )
    .await?;
    let unplanted = modl(server, fuels).await?;
    check_eq!(
        case,
        unplanted.trim(),
        "wood",
        "not the seed, though it holds more energy"
    );
    modl(
        server,
        "storage.fuel_chest.remove_item{name='wood',count=50} rcon.print(1)",
    )
    .await?;
    let last = modl(server, fuels).await?;
    check_eq!(
        case,
        last.trim(),
        "yumako-seed",
        "the seed when nothing else burns"
    );
    Ok(())
}

/// Turrets full of a weak ammo get the better one that can be fetched and crafted, and `craft` of the weak one says so.
pub(super) async fn turret_ammo(server: &Server) -> R<()> {
    let case = "defense/turretammo";
    let feed = world(server).await?;
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() r.built=r.built or {{}} \
             local function own(c) r.built[c.unit_number]=c return c end \
             local c=own(s.create_entity{{name='steel-chest',position={{4.5,0.5}},force='player'}}) \
             for _,n in ipairs({{'iron-plate','copper-plate','steel-plate'}}) do c.insert{{name=n,count=400}} end \
             storage.weak={{}} for i,p in ipairs({{{{-4,3}},{{-4,-3}}}}) do local t=own(s.create_entity{{name='gun-turret',position=p,force='player'}}) t.insert{{name='firearm-magazine',count=11}} storage.weak[i]=t end rcon.print(1)"
        ),
    )
    .await?;
    let loaded = "local o={} for _,t in ipairs(storage.weak) do local s=t.get_inventory(defines.inventory.turret_ammo)[1] o[#o+1]=s.valid_for_read and s.name or 'none' end rcon.print(table.concat(o,','))";
    server
        .until("the better ammo in both turrets", 180.0, async || {
            Ok((modl(server, loaded).await?.trim()
                == "piercing-rounds-magazine,piercing-rounds-magazine")
                .then_some(()))
        })
        .await?;
    server
        .until("idle", 60.0, async || {
            Ok((modl(
                server,
                "rcon.print(storage.engineers[0].job == nil and storage.engineers[0].entity.crafting_queue_size == 0)",
            )
            .await?
            .trim()
                == "true")
                .then_some(()))
        })
        .await?;
    modl(
        server,
        &format!("{E}.insert{{name='iron-plate',count=20}} rcon.print(1)"),
    )
    .await?;
    let r = tool(
        &feed,
        "craft",
        json!({"recipe": "firearm-magazine", "count": 1}),
    )
    .await?;
    check!(
        case,
        r.to_string().contains("piercing-rounds-magazine"),
        "craft of the weaker ammo says a better one can be had: {r}"
    );
    Ok(())
}
