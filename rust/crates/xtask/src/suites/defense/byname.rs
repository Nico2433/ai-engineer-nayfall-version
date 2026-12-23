use super::*;

/// A mod whose recipes don't carry their item's name (gun turret, magazine, wooden chest), as modpacks' often don't.
pub(super) fn renamed_recipes_mod() -> (String, Vec<(String, String)>) {
    let info = r#"{"name":"renamed-recipes-fixture","version":"0.0.1","title":"renamed recipes fixture","author":"test","factorio_version":"2.1","dependencies":["base"]}"#;
    let data = r#"for _, name in ipairs({"gun-turret", "firearm-magazine", "wooden-chest"}) do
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
         local turret=mod('combat.arms').available(f,'ammo-turret',function(n) return e.get_item_count(n) end) \
         local chests=mod('core.handcraft').count(e,'wooden-chest') local _,started=mod('job.crafts').order(r,{recipe='gun-turret',count=1,by='request'}) \
         rcon.print(helpers.table_to_json{turret=turret,chests=chests>0,started=started or 0})",
    )
    .await?;
    println!("byname: {got}");
    check_eq!(
        "defense/byname",
        serde_json::from_str::<Value>(got.trim()).map_err(|e| format!("{e}: {got}"))?,
        json!({"turret": true, "chests": true, "started": 1}),
        "{got}"
    );
    Ok(())
}
