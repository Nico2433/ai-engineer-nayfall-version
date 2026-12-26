//! Which chest is named as holding something elsewhere: for an order the nearest with enough, else the fullest (not a farm's fuel chest, nor one a goal reserves), and which hold a
//! goal's output.
use crate::server::Server;
use crate::{R, check_eq};
use serde_json::{Value, json};

const NAMED: &str = concat!(
    "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=false} ",
    "local s=game.surfaces[1] local rec=storage.engineers[0] local e=rec.entity ",
    "for _,x in pairs(s.find_entities_filtered{area={{-200,-100},{200,100}}}) do if x.type~='character' then x.destroy() end end ",
    "e.teleport({0,20}) rec.memory=nil rec.given_view=nil rec.own_view=nil e.clear_items_inside() ",
    "local function chest(x,n) local c=s.create_entity{name='iron-chest',position={x,20.5},force=e.force} c.insert{name='iron-gear-wheel',count=n} return c end ",
    "local fuel,held=chest(60.5,500),chest(70.5,400) chest(80.5,100) ",
    // (Nearer, one with too little for an order of fifty, and one with enough.)
    "chest(20.5,10) chest(30.5,60) ",
    "local had=storage.goals storage.goals={[rec.id]={list={{status='ACTIVE',surface=s.name,farm={loop={parts={{fuel=true,position=fuel.position}}}},",
    "block={area={{held.position.x-0.4,held.position.y-0.4},{held.position.x+0.4,held.position.y+0.4}}}}}}} ",
    "mod('base_supply').reservations(s,true) local left=mod('supply').left local got,near,all=left(rec,'iron-gear-wheel'),left(rec,'iron-gear-wheel',50),left(rec,'iron-gear-wheel',200) ",
    // (A drill-and-furnace line's plates lie in its units' chests: they are a goal's output too.)
    "storage.goals={[rec.id]={list={{id='g1',item='iron-plate',status='COMPLETE',surface=s.name,block={outputs={},direct={units={{chest={x=90.5,y=20.5}}}}}}}}} ",
    "local lines=(mod('goals').suppliers(s.name,rec.id)['iron-plate'] or {}) ",
    "storage.goals=had mod('base_supply').reservations(s,true) rcon.print(helpers.table_to_json({n=got.n,more=got.more,near=near.n,all=all.n,line=#lines}))",
);

pub(super) async fn cases(server: &Server) -> R<()> {
    server.game("test-app").tool("stop", json!({})).await?;
    let got: Value = server.lua_json(NAMED).await?;
    check_eq!(
        "far-stock/named",
        got,
        json!({"n": 100, "more": true, "near": 60, "all": 100, "line": 1}),
        "the fullest chest, the nearest with the fifty asked for, the fullest when none has enough, the line's chests"
    );
    Ok(())
}
