//! A given chest's items at another quality: a blueprint's bill counts the uncommon inserters in it, and the ghosts are built
//! with them.
use crate::server::Server;
use crate::{R, check_eq};
use serde_json::{Value, json};
use std::time::Duration;

const SETUP: &str = concat!(
    "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=false} ",
    "local s=game.surfaces[1] local rec=storage.engineers[0] local e=rec.entity ",
    "for _,x in pairs(s.find_entities_filtered{area={{-200,-100},{200,100}}}) do if x.type~='character' then x.destroy() end end ",
    "rec.memory=nil rec.job=nil rec.starter=nil rec.crafts=nil rec.given_view=nil rec.own_view=nil ",
    "if rec.auto then rec.auto.stash=nil rec.auto.fetched=nil end e.clear_items_inside() e.teleport({0,45}) ",
    "local c=s.create_entity{name='iron-chest',position={6.5,45.5},force=e.force} ",
    "c.insert{name='inserter',count=3,quality='uncommon'} mod('memory').designate(rec,c,'build') ",
    "for x=0,2 do s.create_entity{name='entity-ghost',inner_name='inserter',quality='uncommon',position={x+0.5,40.5},force=e.force} end ",
    "local short,cannot=mod('blueprint_place').bill(rec,{{name='inserter',quality='uncommon',count=3}}) ",
    "mod('jobs').start(rec,'ghosts',{x=1,y=40,radius=8,drills_ready=true}) ",
    "rcon.print(helpers.table_to_json({bill=cannot and cannot[1].why or short and 'short' or 'held'}))",
);

const BUILT: &str = concat!(
    "local n=0 for _,x in pairs(game.surfaces[1].find_entities_filtered{name='inserter'}) do ",
    "if x.quality.name=='uncommon' then n=n+1 end end rcon.print(n)",
);

pub(super) async fn cases(server: &Server) -> R<()> {
    server.game("test-app").tool("stop", json!({})).await?;
    let got: Value = server.lua_json(SETUP).await?;
    check_eq!(
        "far-stock/quality",
        got,
        json!({"bill": "held"}),
        "the bill"
    );
    let mut built = server.lua(BUILT).await?;
    for _ in 0..30 {
        if built.trim() == "3" {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        built = server.lua(BUILT).await?;
    }
    check_eq!(
        "far-stock/quality",
        built.trim(),
        "3",
        "built from the chest"
    );
    Ok(())
}
