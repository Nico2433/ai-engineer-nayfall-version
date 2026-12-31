use super::*;

/// Several chests of one role (memory.lua is the one place that chooses): arming visits the fewest chests and takes from each what it
/// holds; spare gear goes to the chest that has room (a full one passes it on) and, with every one full, is said and stays on the engineer.
pub(super) async fn kit_chests(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/kitchests";
    set_kit(server, false).await?;
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface r.memory=nil r.job=nil e.clear_items_inside() e.teleport({{-120,-120}}) \
         e.get_inventory(defines.inventory.character_armor).clear() e.get_inventory(defines.inventory.character_guns).clear() \
         local m=mod('memory') local function chest(n,x,items,role,name) local c=s.create_entity{{name=n,position={{x+0.5,-119.5}},force='player'}} for _,i in ipairs(items) do c.insert{{name=i[1],count=i[2]}} end m.designate(r,c,role,{{name=name}}) storage[name]=c end \
         chest('steel-chest',-114,{{{{'submachine-gun',1}},{{'firearm-magazine',100}}}},'kit','kitA') \
         chest('steel-chest',-126,{{{{'heavy-armor',1}},{{'firearm-magazine',100}}}},'kit','kitB') rcon.print(1)"
    )).await?;
    // The plan visits both, each only for what it holds: no third stop, nothing taken twice.
    let plan = modj(server, "local r=storage.engineers[0] do local B=mod('base_supply') B.ready(r) for _=1,200 do if storage.base_supply then B.build_views(storage.base_supply) end end end local o={} local seen={} for _,w in ipairs(mod('kit').fetch_plan(r)) do o[#o+1]={item=w.item,count=w.count,x=w.x} seen[w.x]=true end local n=0 for _ in pairs(seen) do n=n+1 end rcon.print(helpers.table_to_json({stops=n,wants=o}))").await?;
    let wants = plan["wants"].as_array().cloned().unwrap_or_default();
    let from = |item: &str| {
        wants
            .iter()
            .find(|w| w["item"] == item)
            .map(|w| w["x"].clone())
    };
    check!(
        case,
        plan["stops"].as_i64().is_some_and(|n| n <= 2),
        "no more than two stops: {plan}"
    );
    check_eq!(
        case,
        from("heavy-armor"),
        Some(json!(-125.5)),
        "the armor from the chest that has it: {plan}"
    );
    check!(
        case,
        from("submachine-gun") == Some(json!(-113.5)),
        "the gun from the other: {plan}"
    );
    tool(feed, "defense", json!({"action": "arm"})).await?;
    // (Waited for by what it claims: any job's end is not the arming's.)
    let armed = format!(
        "local e={E} local a=e.get_inventory(defines.inventory.character_armor)[1] local g=e.get_inventory(defines.inventory.character_guns) local gun=false for i=1,#g do if g[i].valid_for_read and g[i].name=='submachine-gun' then gun=true end end rcon.print(tostring(gun and a.valid_for_read and a.name=='heavy-armor'))"
    );
    // (What is missing after the limit is said by the checks below.)
    let _ = server
        .until("arming from two kit chests", 180.0, async || {
            Ok((modl(server, &armed).await?.trim() == "true").then_some(()))
        })
        .await;
    let held = modj(server, &format!("local e={E} local a=e.get_inventory(defines.inventory.character_armor)[1] local g=e.get_inventory(defines.inventory.character_guns) local guns={{}} for i=1,#g do if g[i].valid_for_read then guns[#guns+1]=g[i].name end end rcon.print(helpers.table_to_json({{armor=a.valid_for_read and a.name or 'none',guns=guns}}))")).await?;
    check_eq!(
        case,
        held["armor"],
        json!("heavy-armor"),
        "wearing the armor from the second chest: {held}"
    );
    check!(
        case,
        held["guns"]
            .as_array()
            .is_some_and(|g| g.iter().any(|n| n == "submachine-gun")),
        "and the gun from the first: {held}"
    );

    // Spare gear: the nearest storage chest is full, so it goes to the next; with all full it stays and says so.
    modl(server, &format!(
        "storage.pings={{}} storage.request_points={{}} local r=storage.engineers[0] local e={E} local s=e.surface local m=mod('memory') for _,n in ipairs({{'kitA','kitB'}}) do m.forget(r,nil,n) storage[n].destroy() end \
         e.clear_items_inside() e.teleport({{-120,-120}}) \
         local function store(x,name) local c=s.create_entity{{name='wooden-chest',position={{x+0.5,-119.5}},force='player'}} m.designate(r,c,'storage',{{name=name}}) storage[name]=c return c end \
         local full=store(-116,'storeA') full.insert{{name='stone',count=800}} store(-130,'storeB') \
         e.insert{{name='battery-equipment',count=3}} e.insert{{name='solar-panel-equipment',count=4}} rcon.print(1)"
    )).await?;
    feed.poll().await?;
    let done = feed.count("job_done");
    let stow = tool(feed, "defense", json!({"action": "stow"})).await?;
    check!(case, stow["full"].is_null(), "something takes it: {stow}");
    let stowed = "local function n(c) return c.get_item_count('battery-equipment') + c.get_item_count('solar-panel-equipment') end rcon.print(helpers.table_to_json({a=n(storage.storeA),b=n(storage.storeB)}))";
    let _ = server
        .until("the stowing", 120.0, async || {
            Ok((modj(server, stowed).await?["b"] == json!(7)).then_some(()))
        })
        .await;
    let where_ = modj(server, stowed).await?;
    check_eq!(
        case,
        where_,
        json!({"a": 0, "b": 7}),
        "the full chest passed it to the next: {where_}"
    );
    feed.until(server, "the stowing's end", 60.0, |f| {
        f.count("job_done") > done
    })
    .await?;
    let said = feed
        .of("job_done")
        .last()
        .map(|e| e["data"]["result"].clone());
    let said = said.unwrap_or_default();
    check!(
        case,
        said["put_away"] == json!(7)
            && said.get("turrets_loaded").is_none()
            && said.get("ammo_put_in").is_none(),
        "it says what was asked, not turrets loaded: {said}"
    );
    modl(server, &format!(
        "local e={E} storage.storeB.insert{{name='battery-equipment',count=1000}} e.insert{{name='battery-equipment',count=3}} rcon.print(1)"
    )).await?;
    let none = tool(feed, "defense", json!({"action": "stow"})).await?;
    check!(
        case,
        none["full"].as_str().is_some_and(|t| t.contains("full")),
        "every chest full: it says so and stores nothing: {none}"
    );
    let kept = num(
        server,
        &format!("rcon.print({E}.get_item_count('battery-equipment'))"),
    )
    .await?;
    check_eq!(case, kept, 3.0, "the gear stays on the engineer");
    modl(server, "local r=storage.engineers[0] for _,n in ipairs({'storeA','storeB'}) do storage[n].destroy() end r.memory=nil rcon.print(1)").await?;
    Ok(())
}

/// Gear it puts away on its own goes to the chest it came from or a kit chest, never into one a loader or an arm works on; with no kit
/// chest it stays on it, said once. A chest pointed at exactly is one chest, and a planet's twelve are refused by name.
pub(super) async fn gear_back(server: &Server, feed: &mut Feed) -> R<()> {
    let case = "defense/gearback";
    set_kit(server, false).await?;
    // A storage chest and a build chest, each between two arms (one putting in, one taking out), and a plain kit chest not yet given.
    modl(server, &format!(
        "local r=storage.engineers[0] local e={E} local s=e.surface r.memory=nil r.job=nil r.defense={{kit_on=false}} storage.pings={{}} storage.request_points={{}} e.clear_items_inside() e.teleport({{-120,-120}}) \
         local function at(n,x,y,dir) local c=assert(s.create_entity{{name=n,position={{x,y}},direction=dir,force='player'}},n) return c end \
         local function worked(x) local c=at('steel-chest',x,-117.5) at('inserter',x,-116.5,defines.direction.north) at('inserter',x,-118.5,defines.direction.south) return c end \
         storage.bus=worked(-116.5) storage.bus2=worked(-110.5) storage.kit=at('steel-chest',-124.5,-117.5) \
         local m=mod('memory') m.designate(r,storage.bus,'storage') m.designate(r,storage.bus2,'build') \
         e.insert{{name='battery-equipment',count=3}} e.insert{{name='stone-furnace',count=4}} rcon.print(1)"
    )).await?;
    const GIVE: &str = "local r=storage.engineers[0] local K=mod('kit') local steps,left=K.give_back(r,{{item='battery-equipment',count=3}},{},'return') \
        local to={} for i,st in ipairs(steps) do to[i]=st.x end local swap={} for i,st in ipairs(K.swap_steps(r)) do swap[i]=st.x end \
        rcon.print(helpers.table_to_json({to=to,left=#left,swap=swap}))";
    let none = modj(server, GIVE).await?;
    println!("gearback no kit chest: {none}");
    check!(
        case,
        none["left"] == json!(1)
            && none["to"].as_array().is_none_or(Vec::is_empty)
            && none["swap"].as_array().is_none_or(Vec::is_empty),
        "no kit chest: it stays on it, and nothing goes into a worked build chest: {none}"
    );
    let first = tool(feed, "defense", json!({"action": "stow"})).await?;
    println!("gearback stow: {first}");
    check!(
        case,
        first["full"]
            .as_str()
            .is_some_and(|t| t.contains("kit chest")),
        "asked to stow, it asks for a kit chest: {first}"
    );
    let held = num(
        server,
        &format!("rcon.print({E}.get_item_count('battery-equipment'))"),
    )
    .await?;
    check_eq!(case, held, 3.0, "the gear stays on the engineer");
    // Said once.
    let twice = modl(server, "local r=storage.engineers[0] local K=mod('kit') local m=mod('memory') rcon.print(tostring(m.full_said(r,true,K.keeping_words(r))~=nil)..' '..tostring(m.full_said(r,true,K.keeping_words(r))~=nil))").await?;
    check_eq!(case, twice.trim(), "true false", "said once: {twice}");
    // With a kit chest it goes there; with that full it stays, the storage chest or not.
    modl(
        server,
        "mod('memory').designate(storage.engineers[0],storage.kit,'kit') rcon.print(1)",
    )
    .await?;
    let kit = modj(server, GIVE).await?;
    check!(
        case,
        kit["to"] == json!([-124.5]),
        "into the kit chest: {kit}"
    );
    modl(
        server,
        "storage.kit.insert{name='stone',count=10000} rcon.print(1)",
    )
    .await?;
    let full = modj(server, GIVE).await?;
    check!(
        case,
        full["left"] == json!(1) && full["to"].as_array().is_none_or(Vec::is_empty),
        "a full kit chest: it stays on it: {full}"
    );
    modl(server, "local r=storage.engineers[0] storage.plain=assert(r.entity.surface.create_entity{name='steel-chest',position={-122.5,-117.5},force='player'}) mod('memory').designate(r,storage.plain,'storage') rcon.print(1)").await?;
    let own = modj(server, GIVE).await?;
    check!(
        case,
        own["left"] == json!(1) && own["to"].as_array().is_none_or(Vec::is_empty),
        "nor into a plain storage chest on its own: {own}"
    );
    let asked = tool(feed, "defense", json!({"action": "stow"})).await?;
    let _ = server
        .until("the stowing", 60.0, async || {
            Ok((modl(
                server,
                "rcon.print(storage.plain.get_item_count('battery-equipment'))",
            )
            .await?
            .trim()
                == "3")
                .then_some(()))
        })
        .await;
    let in_plain: f64 = modl(
        server,
        "rcon.print(storage.plain.get_item_count('battery-equipment'))",
    )
    .await?
    .trim()
    .parse()
    .unwrap_or(-1.0);
    check_eq!(
        case,
        in_plain,
        3.0,
        "asked, a plain storage chest takes what the kit chest can't: {asked}"
    );

    // A row of five: the exact spot of one is that one; with no room left on the planet the call is refused by name.
    modl(server, "local r=storage.engineers[0] r.memory=nil r.job=nil storage.row={} for i=0,4 do storage.row[i+1]=assert(r.entity.surface.create_entity{name='steel-chest',position={-128.5+i*3,-113.5},force='player'}) end rcon.print(1)").await?;
    let one = tool(
        feed,
        "memory",
        json!({"action": "chest", "x": -122.5, "y": -113.5, "role": "storage"}),
    )
    .await?;
    let count: f64 = modl(server, "rcon.print(#storage.engineers[0].memory.chests)")
        .await?
        .trim()
        .parse()
        .unwrap_or(-1.0);
    check_eq!(case, count, 1.0, "that chest alone: {one}");
    modl(server, "local r=storage.engineers[0] local m=mod('memory') for i=0,10 do m.designate(r,assert(r.entity.surface.create_entity{name='wooden-chest',position={-128.5+i,-109.5},force='player'}),'storage') end rcon.print(1)").await?;
    let refused = feed
        .game
        .tool(
            "memory",
            json!({"action": "chest", "x": -116.5, "y": -113.5, "role": "kit"}),
        )
        .await?;
    check!(
        case,
        !refused.ok
            && refused.error.contains("NOT remembered")
            && refused.error.contains("memory action=forget"),
        "refused by name: {}",
        refused.error
    );
    let role = {
        modl(
            server,
            "local r=storage.engineers[0] r.memory=nil rcon.print(1)",
        )
        .await?;
        tool(
            feed,
            "memory",
            json!({"action": "chest", "x": -116.5, "y": -117.5, "role": "build"}),
        )
        .await?
    };
    check!(
        case,
        role["note"]
            .as_str()
            .is_some_and(|t| t.contains("won't put")),
        "a worked chest is told as such: {role}"
    );
    modl(server, "local r=storage.engineers[0] r.memory=nil r.job=nil for _,c in pairs(r.entity.surface.find_entities_filtered{area={{-132,-120},{-104,-106}},type={'container','inserter'}}) do c.destroy() end r.entity.clear_items_inside() rcon.print(1)").await?;
    Ok(())
}
