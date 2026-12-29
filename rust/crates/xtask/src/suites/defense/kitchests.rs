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
