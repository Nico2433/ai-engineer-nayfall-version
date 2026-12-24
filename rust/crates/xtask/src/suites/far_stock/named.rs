//! Which chest is named as holding something elsewhere: not a farm's fuel chest, nor one a goal reserves.
use crate::server::Server;
use crate::{R, check_eq};
use serde_json::{Value, json};

const NAMED: &str = concat!(
    "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=false} ",
    "local s=game.surfaces[1] local rec=storage.engineers[0] local e=rec.entity ",
    "for _,x in pairs(s.find_entities_filtered{area={{-200,-100},{200,100}}}) do if x.type~='character' then x.destroy() end end ",
    "rec.memory=nil rec.given_view=nil rec.own_view=nil e.clear_items_inside() ",
    "local function chest(x,n) local c=s.create_entity{name='iron-chest',position={x,20.5},force=e.force} c.insert{name='iron-gear-wheel',count=n} return c end ",
    "local fuel,held=chest(60.5,500),chest(70.5,400) chest(80.5,100) ",
    "local had=storage.goals storage.goals={[rec.id]={list={{status='ACTIVE',surface=s.name,farm={loop={parts={{fuel=true,position=fuel.position}}}},",
    "block={area={{held.position.x-0.4,held.position.y-0.4},{held.position.x+0.4,held.position.y+0.4}}}}}}} ",
    "mod('base_supply').reservations(s,true) local got=mod('supply').stocked(rec,'iron-gear-wheel') ",
    "storage.goals=had mod('base_supply').reservations(s,true) rcon.print(helpers.table_to_json({n=got.n,more=got.more}))",
);

pub(super) async fn cases(server: &Server) -> R<()> {
    server.game("test-app").tool("stop", json!({})).await?;
    let got: Value = server.lua_json(NAMED).await?;
    check_eq!("far-stock/named", got, json!({"n": 100, "more": false}), "the chest named");
    Ok(())
}
