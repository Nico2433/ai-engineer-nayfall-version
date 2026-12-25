use super::*;

/// A flat Space Age world of its own, everything researched, the standing kit off.
pub(super) async fn world(server: &Server) -> R<Feed> {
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

/// `arm` and what tops the slots up after it load one amount: the kit's, by research.
pub(super) async fn slot_amount(server: &Server) -> R<()> {
    let case = "defense/slotamount";
    let mut feed = world(server).await?;
    modl(
        server,
        &format!(
            "game.forces.player.reset_technologies() storage.goals={{}} storage.engineers[0].defense={{}} local e={E} e.clear_items_inside() \
             e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} \
             e.get_main_inventory().insert{{name='firearm-magazine',count=200}} rcon.print(1)"
        ),
    )
    .await?;
    let wanted = modl(
        server,
        "rcon.print(mod('kit').targets(storage.engineers[0]).ammo)",
    )
    .await?;
    check!(
        case,
        wanted.trim() != "40",
        "research changes the amount: {wanted}"
    );
    let slot = format!(
        "local a={E}.get_inventory(defines.inventory.character_ammo)[1] rcon.print(a.valid_for_read and a.count or 0)"
    );
    arm_report(server, &mut feed).await?;
    let armed = modl(server, &slot).await?;
    check_eq!(
        case,
        armed.trim(),
        wanted.trim(),
        "what arm leaves in the slot"
    );
    modl(
        server,
        &format!("mod('kit').fill_guns(storage.engineers[0], {E}) rcon.print(1)"),
    )
    .await?;
    let topped = modl(server, &slot).await?;
    check_eq!(case, topped.trim(), wanted.trim(), "and after topping up");
    Ok(())
}

/// Fuel of a higher quality in the pack goes into an empty vehicle like any other.
pub(super) async fn vehicle_fuel(server: &Server) -> R<()> {
    let case = "defense/vehfuel";
    let mut feed = world(server).await?;
    modl(
        server,
        &format!(
            "local e={E} e.clear_items_inside() e.insert{{name='coal',count=30,quality='uncommon'}} \
             storage.car=e.surface.create_entity{{name='car',position={{3,0}},force='player'}} rcon.print(1)"
        ),
    )
    .await?;
    let answered = tool(&feed, "drive", json!({"x": 40, "y": 0})).await?;
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the drive", 60.0, |f| {
        f.count("job_done") + f.count("job_failed") > 0
    })
    .await?;
    let left = modl(
        server,
        "rcon.print(storage.car.get_fuel_inventory().get_item_count{name='coal',quality='uncommon'}+storage.car.burner.remaining_burning_fuel)",
    )
    .await?;
    check!(case, left.trim() != "0", "the car is fuelled: {answered}");
    server.lua("game.speed=1 rcon.print(1)").await?;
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
             e.insert{{name='piercing-rounds-magazine',count=5}} \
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

/// `craft` and where its materials come from: the kit chest for the owner's order (not for a craft of its own), several far
/// chests that only together hold enough, and a chest it may not take from, named with why.
pub(super) async fn craft_sources(server: &Server) -> R<()> {
    let case = "defense/craftsources";
    let mut feed = world(server).await?;
    modl(
        server,
        &format!(
            "settings.global['ai-engineer-use-force-production']={{value=true}} local r=storage.engineers[0] r.adopted=true local e={E} e.clear_items_inside() \
             local c=e.surface.create_entity{{name='steel-chest',position={{4.5,0.5}},force='player'}} c.insert{{name='wood',count=100}} \
             mod('memory').designate(r,c,'kit',{{name='materials'}}) storage.kit_chest=c rcon.print(1)"
        ),
    )
    .await?;
    let own = modl(server, "local r=storage.engineers[0] local steps=mod('craft_gather').plan(r, r.entity.force.recipes['wooden-chest'], 20, true) rcon.print(tostring(steps==nil))").await?;
    check_eq!(
        case,
        own.trim(),
        "true",
        "a craft nobody asked for leaves the kit chest"
    );
    let done = craft_done(server, &mut feed, 20).await?;
    check!(
        case,
        done.contains("40 wood from the kit chest"),
        "the owner's craft takes from the kit chest and says so: {done}"
    );
    // Two fed chests a hundred tiles off, neither holding enough alone.
    modl(
        server,
        &format!(
            "storage.kit_chest.destroy() local r=storage.engineers[0] r.memory=nil local e={E} e.clear_items_inside() local s=e.surface \
             storage.far={{}} for i,y in ipairs({{0.5,12.5}}) do s.create_entity{{name='transport-belt',position={{98.5,y}},force='player'}} \
             s.create_entity{{name='burner-inserter',position={{99.5,y}},direction=defines.direction.west,force='player'}} \
             local c=s.create_entity{{name='steel-chest',position={{100.5,y}},force='player'}} c.insert{{name='wood',count=150}} storage.far[i]=c end rcon.print(1)"
        ),
    )
    .await?;
    let done = craft_done(server, &mut feed, 100).await?;
    let made = num(
        server,
        &format!("rcon.print({E}.get_item_count('wooden-chest'))"),
    )
    .await?;
    check!(
        case,
        made == 100.0 && done.contains("2 far chests"),
        "all made from the two far chests, said: {made} made, {done}"
    );
    // A hand-filled chest of nobody's role: left alone, and the answer says where it is and why.
    modl(
        server,
        &format!(
            "local e={E} e.clear_items_inside() for _,c in ipairs(storage.far) do c.destroy() end \
             local c=e.surface.create_entity{{name='steel-chest',position={{-100.5,0.5}},force='player'}} c.insert{{name='wood',count=500}} rcon.print(1)"
        ),
    )
    .await?;
    let done = craft_done(server, &mut feed, 30).await?;
    check!(
        case,
        done.contains("-100") && done.contains("nothing of the base"),
        "the refusal names the chest and why: {done}"
    );
    Ok(())
}

/// `craft` of `count` wooden chests, and all it said: the answer, and the event its job ended with.
async fn craft_done(server: &Server, feed: &mut Feed, count: u32) -> R<String> {
    feed.events.clear();
    let asked = feed
        .game
        .tool("craft", json!({"recipe": "wooden-chest", "count": count}))
        .await?;
    let mut said = format!("{} {}", asked.result, asked.error);
    if asked.ok && asked.result["started"].is_string() {
        feed.until(server, "the craft", 180.0, |f| {
            f.count("job_done") + f.count("job_failed") > 0
        })
        .await?;
        for kind in ["job_done", "job_failed"] {
            for event in feed.of(kind) {
                said.push_str(&format!(" {}", event["data"]));
            }
        }
    }
    Ok(said)
}

/// What a craft takes as an ingredient is taken from the gun and ammo slots too, where the game itself puts it.
pub(super) async fn craft_slots(server: &Server) -> R<()> {
    let case = "defense/craftslots";
    let mut feed = world(server).await?;
    modl(
        server,
        &format!(
            "local e={E} e.clear_items_inside() e.get_inventory(defines.inventory.character_guns)[1].set_stack{{name='submachine-gun'}} \
             e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=5}} \
             for _,i in ipairs(e.force.recipes['piercing-rounds-magazine'].ingredients) do if i.name~='firearm-magazine' then e.get_main_inventory().insert{{name=i.name,count=i.amount*2}} end end rcon.print(1)"
        ),
    )
    .await?;
    feed.events.clear();
    let r = tool(
        &feed,
        "craft",
        json!({"recipe": "piercing-rounds-magazine", "count": 2}),
    )
    .await?;
    println!("craft from the slot: {r}");
    let made = format!("rcon.print({E}.get_item_count('piercing-rounds-magazine'))");
    server
        .until("two piercing magazines", 120.0, async || {
            Ok((num(server, &made).await? == 2.0).then_some(()))
        })
        .await?;
    // (Two crafts, each taking what the recipe says out of the five.)
    let left = num(server, &format!("local n=0 for _,i in ipairs(game.forces.player.recipes['piercing-rounds-magazine'].ingredients) do if i.name=='firearm-magazine' then n=i.amount end end rcon.print({E}.get_item_count('firearm-magazine')-(5-2*n))")).await?;
    check_eq!(case, left, 0.0, "made of the magazines in the slot");
    Ok(())
}

/// Arming from a chest the owner gave a role leaves it that role: it does not become the kit chest, and nothing says it did.
pub(super) async fn kit_role(server: &Server) -> R<()> {
    let case = "defense/kitrole";
    let feed = world(server).await?;
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} e.clear_items_inside() for i=1,5 do e.get_inventory(defines.inventory.character_guns)[1].clear() end \
             local c=e.surface.create_entity{{name='steel-chest',position={{8.5,0.5}},force='player'}} c.insert{{name='iron-plate',count=900}} \
             c.insert{{name='submachine-gun',count=1}} c.insert{{name='firearm-magazine',count=40}} mod('memory').designate(r,c,'storage') storage.role_chest=c rcon.print(1)"
        ),
    )
    .await?;
    let r = tool(&feed, "defense", json!({"action": "arm"})).await?;
    println!("arm from a storage chest: {r}");
    let role = modl(
        server,
        "local r=storage.engineers[0] rcon.print(mod('memory').role_of(r, storage.role_chest))",
    )
    .await?;
    check_eq!(
        case,
        role.trim(),
        "storage",
        "the chest keeps its role: {r}"
    );
    check!(
        case,
        !r.to_string().contains("my kit chest"),
        "and nothing says it is the kit chest now: {r}"
    );
    Ok(())
}

/// Where `arm` arms for when nothing is within 150 tiles: the group farther off is looked for once a minute, not at every arm; what is
/// within 150 tiles is read fresh.
pub(super) async fn arm_far(server: &Server) -> R<()> {
    let case = "defense/armfar";
    let _feed = world(server).await?;
    let place = |x: f64| {
        format!(
            "game.surfaces[1].create_entity{{name='biter-spawner',position={{{x},0.5}},force='enemy'}} rcon.print(1)"
        )
    };
    let target = "local at,why=mod('defense').arm_target(storage.engineers[0], {}) rcon.print(math.floor(at.x)..' '..why)";
    modl(server, "game.surfaces[1].always_day=true for _,n in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do n.destroy() end rcon.print(1)").await?;
    modl(server, &place(400.5)).await?;
    let first = modl(server, target).await?;
    check_eq!(
        case,
        first.trim(),
        "400 the nearest enemies",
        "the group far off"
    );
    modl(server, &place(250.5)).await?;
    let again = modl(server, target).await?;
    check_eq!(
        case,
        again.trim(),
        first.trim(),
        "not looked for again within the minute"
    );
    modl(server, "storage.engineers[0].defense=nil for _,m in pairs(storage.arm_far or {}) do m.tick=m.tick-3600 end rcon.print(1)").await?;
    let later = modl(server, target).await?;
    // (The nest's units stand a few tiles round it.)
    let x: f64 = later.split(' ').next().unwrap_or("").parse().unwrap_or(0.0);
    check!(
        case,
        (240.0..=260.0).contains(&x),
        "looked for again after it: {later}"
    );
    modl(server, &place(100.5)).await?;
    let near = modl(server, target).await?;
    check!(
        case,
        near.contains("the enemies near me"),
        "what is near is read fresh: {near}"
    );
    // An attack is remembered as long for arming as for fortifying: half an hour.
    modl(server, "for _,n in pairs(game.surfaces[1].find_entities_filtered{force='enemy'}) do n.destroy() end storage.arm_far=nil \
        storage.engineers[0].defense={last={position={x=5.5,y=5.5},tick=game.tick-25*3600}} rcon.print(1)").await?;
    let attacked = modl(server, target).await?;
    check_eq!(
        case,
        attacked.trim(),
        "5 where I was last attacked",
        "25 minutes ago"
    );
    Ok(())
}

/// Which gun arm takes counts what a shot can do to who is there: a rocket is wasted on a small biter.
pub(super) async fn gun_overkill(server: &Server) -> R<()> {
    let case = "defense/gunvalue";
    let feed = world(server).await?;
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} e.clear_items_inside() for i=1,3 do e.get_inventory(defines.inventory.character_guns)[i].clear() end \
             e.insert{{name='rocket-launcher'}} e.insert{{name='rocket',count=30}} e.insert{{name='submachine-gun'}} e.insert{{name='piercing-rounds-magazine',count=30}} \
             e.surface.create_entity{{name='small-biter',position={{60.5,0.5}},force='enemy'}}.disabled_by_script=true rcon.print(1)"
        ),
    )
    .await?;
    let r = tool(&feed, "defense", json!({"action": "arm"})).await?;
    let first = modl(server, &format!("local g={E}.get_inventory(defines.inventory.character_guns)[1] rcon.print(g.valid_for_read and g.name or 'none')")).await?;
    check_eq!(
        case,
        first.trim(),
        "submachine-gun",
        "the general gun against small biters: {r}"
    );
    Ok(())
}

/// Better turret ammo waits while something else needs doing, its plates are set smelting and not stood at, and it comes first
/// against what the loaded rounds can't hurt.
pub(super) async fn upgrade_waits(server: &Server) -> R<()> {
    let case = "defense/upgradewaits";
    let _feed = world(server).await?;
    // An unfuelled drill, weak turrets, everything for the better rounds but their steel.
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() r.built=r.built or {{}} \
             local function own(c) r.built[c.unit_number]=c return c end \
             local c=own(s.create_entity{{name='steel-chest',position={{4.5,0.5}},force='player'}}) \
             for _,n in ipairs({{'iron-plate','copper-plate','coal'}}) do c.insert{{name=n,count=400}} end c.insert{{name='stone-furnace',count=2}} \
             e.insert{{name='iron-plate',count=400}} e.insert{{name='copper-plate',count=200}} e.insert{{name='coal',count=20}} \
             storage.drill=own(s.create_entity{{name='burner-mining-drill',position={{-12,0}},force='player'}}) \
             storage.weak={{}} for i,p in ipairs({{{{-4,3}},{{-4,-3}}}}) do local t=own(s.create_entity{{name='gun-turret',position=p,force='player'}}) t.insert{{name='firearm-magazine',count=11}} storage.weak[i]=t end r.auto=r.auto or {{}} r.auto.ammo_at=0 r.defense=r.defense or {{}} r.defense.next_better=game.tick+60 rcon.print(1)"
        ),
    )
    .await?;
    let busy = "local r=storage.engineers[0] local d=mod('jobs').describe(r) local q=r.entity.crafting_queue_size>0 and r.entity.crafting_queue[1].recipe or '' rcon.print((r.job and tostring(r.job.describe):find('turret') and tostring(r.job.describe)..' / '..tostring(d and d.doing) or '')..(q=='piercing-rounds-magazine' and ' crafting' or ''))";
    for _ in 0..10 {
        let now = modl(server, busy).await?;
        check!(
            case,
            now.trim().is_empty(),
            "it waits while power or fuel is down: {now}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    // A behemoth at the turrets, which yellow rounds do nothing to: now, drill or not.
    modl(
        server,
        "local u=game.surfaces[1].create_entity{name='behemoth-biter',position={-30,0},force='enemy'} u.disabled_by_script=true storage.foe=u rcon.print(1)",
    )
    .await?;
    server
        .until("it starts for the attack", 60.0, async || {
            Ok((!modl(server, busy).await?.trim().is_empty()).then_some(()))
        })
        .await?;
    modl(
        server,
        "storage.foe.destroy() storage.drill.destroy() rcon.print(1)",
    )
    .await?;
    let mut stood = String::new();
    server
        .until("the better ammo in both turrets", 300.0, async || {
            let now = modl(server, busy).await?;
            if now.contains("from the stone-furnace") {
                stood = now;
            }
            let loaded = modl(server, "local o={} for _,t in ipairs(storage.weak) do local s=t.get_inventory(defines.inventory.turret_ammo)[1] o[#o+1]=s.valid_for_read and s.name or 'none' end rcon.print(table.concat(o,','))").await?;
            Ok((loaded.trim() == "piercing-rounds-magazine,piercing-rounds-magazine").then_some(()))
        })
        .await?;
    check!(
        case,
        stood.is_empty(),
        "it never stands at a furnace: {stood}"
    );
    Ok(())
}

/// A damaged building with no repair pack held and none researched: no repair job is started to fail.
pub(super) async fn no_packs(server: &Server) -> R<()> {
    let case = "defense/nopacks";
    let mut feed = world(server).await?;
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} e.clear_items_inside() for _,x in pairs(e.force.recipes) do if x.name=='repair-pack' then x.enabled=false end end \
             local w=e.surface.create_entity{{name='stone-wall',position={{6,0}},force='player'}} w.health=10 r.defense=r.defense or {{}} r.defense.repairs={{[w.unit_number]=w}} rcon.print(1)"
        ),
    )
    .await?;
    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
    feed.poll().await?;
    let failed = format!("{:?}", feed.of("job_failed"));
    let log = modl(server, "local r=storage.engineers[0] rcon.print(tostring(r.job and r.job.kind)..' '..tostring(r.defense.next_repair)..' '..tostring(r.defense.repairs~=nil))").await?;
    check!(
        case,
        !failed.contains("repair") && log.trim() == "nil nil true",
        "no repair is tried while no pack can be had, and the wall stays remembered: {log} {failed}"
    );
    Ok(())
}

/// With other work to do, better rounds are made only when the group the polluting nests send would beat the turrets on its side by
/// the time they are ready; rounds the base already has are taken whenever.
pub(super) async fn upgrade_ahead(server: &Server) -> R<()> {
    let case = "defense/upgradeahead";
    let _feed = world(server).await?;
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface e.clear_items_inside() r.built=r.built or {{}} \
             local function own(c) r.built[c.unit_number]=c return c end \
             storage.stock=own(s.create_entity{{name='steel-chest',position={{4.5,0.5}},force='player'}}) \
             e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor-mk2'}} \
             e.insert{{name='iron-plate',count=400}} e.insert{{name='copper-plate',count=200}} e.insert{{name='coal',count=20}} e.insert{{name='stone-furnace',count=2}} \
             storage.weak={{}} for i,p in ipairs({{{{-4,3}},{{-4,-3}}}}) do local t=own(s.create_entity{{name='gun-turret',position=p,force='player'}}) t.insert{{name='firearm-magazine',count=11}} storage.weak[i]=t end \
             local n=s.create_entity{{name='biter-spawner',position={{-70,0}},force='enemy'}} s.pollute(n.position,2000) e.force.set_ammo_damage_modifier('bullet',0) e.force.set_turret_attack_modifier('gun-turret',0) rcon.print(1)"
        ),
    )
    .await?;
    // One look of the upkeep's, with keep-busy at other work; what it started, undone again.
    let look = async |evolution: f64| {
        modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e=r.entity game.forces.enemy.set_evolution_factor({evolution},e.surface) \
                 mod('jobs').cancel(r) storage.keep_busy=storage.keep_busy or {{}} storage.keep_busy[0]=true r.auto={{}} \
                 local d=r.defense d.next_better=0 d.smelting_till=nil d.evo_mark=nil d.choice=nil \
                 local up=mod('combat.ammo_upgrade') up.upgrade(r,e,storage.weak) for _=1,2 do if d.choice then d.next_better=0 up.upgrade(r,e,storage.weak) end end \
                 local out=r.job and tostring(r.job.describe) or (e.crafting_queue_size>0 and 'crafting') or 'nothing' \
                 mod('jobs').cancel(r) while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end r.crafts=nil \
                 storage.keep_busy[0]=nil r.auto=nil rcon.print(out)"
            ),
        )
        .await
    };
    let small = look(0.05).await?;
    check!(
        case,
        small.starts_with("nothing"),
        "yellow rounds hold the small biters: other work goes first: {small}"
    );
    let medium = look(0.6).await?;
    check!(
        case,
        !medium.starts_with("nothing"),
        "they won't hold the medium ones: started ahead of the attack: {medium}"
    );
    // A turret destroyed or mined between the choice's looks - either of the two - raises nothing, and the one left is still weighed.
    // (The upkeep's own list of turrets is fresh at every look: only the choice's is old.)
    for gone in [2, 1] {
        let out = modl(
            server,
            &format!(
                "local r=storage.engineers[0] local e=r.entity game.forces.enemy.set_evolution_factor(0.6,e.surface) \
                 mod('jobs').cancel(r) storage.keep_busy=storage.keep_busy or {{}} storage.keep_busy[0]=true r.auto={{}} \
                 local d=r.defense d.next_better=0 d.smelting_till=nil d.evo_mark=nil d.choice=nil \
                 local up=mod('combat.ammo_upgrade') up.upgrade(r,e,storage.weak) d.next_better=0 up.upgrade(r,e,storage.weak) \
                 local planned=d.choice and d.choice.plan and d.choice.plan.name \
                 local t=storage.weak[{gone}] local at=t.position t.destroy() d.next_better=0 \
                 local left={{storage.weak[3-{gone}]}} local ok,err=pcall(up.upgrade,r,e,left) \
                 for _=1,2 do if ok and d.choice then d.next_better=0 ok,err=pcall(up.upgrade,r,e,left) end end \
                 local out=r.job and tostring(r.job.describe) or (e.crafting_queue_size>0 and 'crafting') or 'nothing' \
                 mod('jobs').cancel(r) while e.crafting_queue_size>0 do e.cancel_crafting{{index=1,count=1000}} end r.crafts=nil d.choice=nil \
                 storage.keep_busy[0]=nil r.auto=nil \
                 local n=e.surface.create_entity{{name='gun-turret',position=at,force='player'}} n.insert{{name='firearm-magazine',count=11}} storage.weak[{gone}]=n \
                 rcon.print(tostring(planned)..' | '..tostring(ok)..' | '..(ok and out or tostring(err)))"
            ),
        )
        .await?;
        check!(
            case,
            out.starts_with("piercing-rounds-magazine | true | ")
                && !out.trim().ends_with("| nothing"),
            "turret {gone} of the choice gone: no error, and the other still gets better rounds: {out}"
        );
    }
    modl(
        server,
        "storage.stock.insert{name='piercing-rounds-magazine',count=50} rcon.print(1)",
    )
    .await?;
    let made = look(0.05).await?;
    check!(
        case,
        made.contains("fetching piercing-rounds-magazine"),
        "rounds the base has are taken whenever: {made}"
    );
    Ok(())
}

/// Turrets put down and loaded from what the engineer carries leave its own gun its magazines, wherever they come from.
pub(super) async fn gun_part(server: &Server) -> R<()> {
    let case = "defense/gunpart";
    let mut feed = world(server).await?;
    // Every magazine it has is in the gun; an evade's turrets are loaded out of that, one drop after another.
    let out = modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} e.clear_items_inside() e.get_inventory(defines.inventory.character_armor).insert{{name='power-armor-mk2'}} \
             e.insert{{name='submachine-gun'}} e.get_inventory(defines.inventory.character_ammo)[1].set_stack{{name='firearm-magazine',count=8}} e.insert{{name='gun-turret',count=4}} \
             r.defense=r.defense or {{}} for _=1,4 do mod('defense').h.drop_turrets(r,{{x=20,y=0}},true) end \
             local n,in_turrets=0,0 for _,t in ipairs(e.surface.find_entities_filtered{{name='gun-turret'}}) do n=n+1 in_turrets=in_turrets+t.get_item_count('firearm-magazine') end \
             local slot=e.get_inventory(defines.inventory.character_ammo)[1] rcon.print((slot.valid_for_read and slot.count or 0)..' '..in_turrets..' '..n)"
        ),
    )
    .await?;
    check_eq!(
        case,
        out.trim(),
        "5 3 1",
        "the gun keeps its part, and no turret goes down empty (in the gun, in the turrets, turrets down)"
    );

    // The same inside a clear: an evade cuts it before its turrets are down, with 8 magazines left, all in the gun. The evade's
    // turrets take what is over the gun's part; the clear then makes what it lacks and takes the nest.
    modl(
        server,
        &format!(
            "local r=storage.engineers[0] local e={E} local s=e.surface for _,x in pairs(s.find_entities_filtered{{name='gun-turret'}}) do x.destroy() end \
             e.clear_items_inside() e.teleport({{0,0}}) e.get_inventory(defines.inventory.character_armor).insert{{name='heavy-armor'}} \
             for _,i in ipairs({{{{'submachine-gun',1}},{{'gun-turret',12}},{{'firearm-magazine',200}}}}) do e.insert{{name=i[1],count=i[2]}} end \
             local c=s.create_entity{{name='steel-chest',position={{0.5,-5.5}},force='player'}} c.insert{{name='iron-plate',count=900}} c.insert{{name='copper-plate',count=300}} \
             mod('memory').designate(r,c,'storage') r.own_view=nil \
             storage.nest=s.create_entity{{name='biter-spawner',position={{60,0}},force='enemy'}} rcon.print(1)"
        ),
    )
    .await?;
    let (done, failed) = (feed.count("job_done"), feed.count("job_failed"));
    server.lua("game.speed=0.5 rcon.print(1)").await?;
    tool(&feed, "clear", json!({"x": 60, "y": 0})).await?;
    let cut = format!(
        "local r=storage.engineers[0] local e={E} local j=r.job if not (j and j.kind=='clear' and j.stage=='muster') then rcon.print(j and tostring(j.stage) or 'no job') return end \
         local slot=e.get_inventory(defines.inventory.character_ammo)[1] e.get_main_inventory().remove{{name='firearm-magazine',count=100000}} slot.set_stack{{name='firearm-magazine',count=8}} \
         local b=e.surface.create_entity{{name='small-biter',position={{e.position.x-30,e.position.y}},force='enemy'}} b.disabled_by_script=true storage.biter=b \
         mod('jobs').over(r,'evade',{{kind='evade',defense='evade',started=game.tick,last_seen=game.tick,stance='to turrets',keep='to turrets'}}) rcon.print('cut')"
    );
    let mut at = String::new();
    for _ in 0..400 {
        at = modl(server, &cut).await?.trim().to_string();
        if at == "cut" {
            break;
        }
    }
    check_eq!(case, at.as_str(), "cut", "the clear was cut on its way in");
    let read = format!(
        "local r=storage.engineers[0] local e={E} local j=r.job if not (j and j.kind=='evade' and j.dropped) then rcon.print('') return end \
         local slot=e.get_inventory(defines.inventory.character_ammo)[1] local n=0 for _,t in ipairs(e.surface.find_entities_filtered{{name='gun-turret'}}) do n=n+t.get_item_count('firearm-magazine') end \
         rcon.print((slot.valid_for_read and slot.count or 0)..' '..n) if storage.biter.valid then storage.biter.destroy() end"
    );
    let mut dropped = String::new();
    for _ in 0..400 {
        dropped = modl(server, &read).await?.trim().to_string();
        if !dropped.is_empty() {
            break;
        }
    }
    let gun: u32 = dropped
        .split(' ')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    check!(
        case,
        gun >= 4,
        "after the evade's turrets the gun still has its part (in the gun, in the turrets): {dropped}"
    );
    server.lua("game.speed=5 rcon.print(1)").await?;
    feed.until(server, "the clear job", 400.0, |f| {
        f.count("job_done") > done || f.count("job_failed") > failed
    })
    .await?;
    let left = modl(server, "rcon.print(tostring(storage.nest.valid))").await?;
    println!("gunpart: after the evade's drop, in the gun and in the turrets: {dropped}");
    check_eq!(
        case,
        left.trim(),
        "false",
        "the nest is taken afterwards: {:?}",
        feed.of("job_done").last().map(|e| e["data"].clone())
    );
    Ok(())
}
