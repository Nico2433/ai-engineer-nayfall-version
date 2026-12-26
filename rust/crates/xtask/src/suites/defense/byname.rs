use super::*;

/// A mod whose recipes don't carry their item's name (gun turret, magazine, wooden chest), as modpacks' often don't.
pub(super) fn renamed_recipes_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"renamed-recipes-fixture","version":"0.0.1","title":"renamed recipes fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"for _, name in ipairs({"gun-turret", "firearm-magazine", "wooden-chest", "lab"}) do
  local r = data.raw.recipe[name]
  data.raw.recipe[name] = nil
  r.name = "fixture-" .. name
  data:extend{r}
  for _, t in pairs(data.raw.technology) do
    for _, effect in pairs(t.effects or {}) do
      if effect.recipe == name then effect.recipe = r.name end
    end
  end
end
data.raw.resource["iron-ore"].minable = {mining_time = 1, results = {{type = "item", name = "iron-ore", amount = 3}}}
"#;
    (
        "renamed-recipes-fixture".to_string(),
        vec![
            ("info.json".to_string(), info.to_string()),
            ("data.lua".to_string(), data.to_string()),
        ],
    )
}

/// An item made by a recipe of another name is researched, counted and crafted like any other.
pub(super) async fn byname(server: &Server) -> R<()> {
    let mut feed = Feed::new(server.game("defense-byname"));
    server.lua("rcon.print(1)").await?;
    server.lua(&flat(60, true)).await?;
    feed.game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    feed.poll().await?;
    let got = modl(
        server,
        "local r=storage.engineers[0] local e=r.entity local f=e.force e.clear_items_inside() f.technologies['gun-turret'].researched=true \
         for n,c in pairs{['iron-plate']=100,['iron-gear-wheel']=50,['copper-plate']=50,wood=20} do e.insert{name=n,count=c} end \
         local turret=mod('knowledge.arms').available(f,'ammo-turret',function(n) return e.get_item_count(n) end) \
         local chests=mod('core.handcraft').count(e,'wooden-chest') local _,started=mod('crew.crafts').order(r,{recipe='gun-turret',count=1,by='request'}) \
         rcon.print(helpers.table_to_json{turret=turret,chests=chests>0,started=started or 0})",
    )
    .await?;
    // A lab is one the force can make, whatever its recipe is called.
    let lab = modl(
        server,
        "local e=storage.engineers[0].entity local f=e.force f.recipes['fixture-lab'].enabled=true \
         local name=mod('core.labs').lab_to_make(f,e.surface) rcon.print(tostring(name))",
    )
    .await?;
    check_eq!(
        "defense/byname",
        lab.trim(),
        "lab",
        "the renamed lab recipe counts"
    );
    println!("byname: {got}");
    check_eq!(
        "defense/byname",
        serde_json::from_str::<Value>(got.trim()).map_err(|e| format!("{e}: {got}"))?,
        json!({"turret": true, "chests": true, "started": 1}),
        "{got}"
    );
    // A drill on an ore that gives three a time, with the force's mining bonus: all of it counts in what it digs.
    modl(
        server,
        "local e=storage.engineers[0].entity local s=e.surface e.force.mining_drill_productivity_bonus=0.5 \
         s.create_entity{name='iron-ore',position={10.5,10.5},amount=1000} \
         storage.drill=s.create_entity{name='burner-mining-drill',position={11,11},force=e.force} storage.drill.insert{name='coal',count=5} rcon.print(1)",
    )
    .await?;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let dug = modl(
        server,
        "local name,rate=mod('production.index').mined(storage.drill) storage.drill.destroy() storage.drill=nil \
         rcon.print(tostring(name)..' '..string.format('%.3f',rate or 0))",
    )
    .await?;
    check_eq!(
        "defense/drill-digs",
        dug.trim(),
        "iron-ore 1.125",
        "a drill's ore and items a second"
    );
    Ok(())
}
