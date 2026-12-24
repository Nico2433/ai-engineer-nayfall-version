//! A goal's machines fed by hand from plates that lie ready: the engineer brings what they need in a trip or two, not three crafts'
//! worth again and again until the first product. What no store holds is still gathered a few crafts at a time, so that comes early.
use super::super::util::wait_ticks;
use crate::server::Server;
use crate::{R, check};
use serde_json::Value;

/// Two fed chests forty tiles off, the parts of a circuit goal in the pack, and a count of the trips by item kept in `WALKS`.
const SETUP: &str = concat!(
    "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=true} ",
    "local s=game.surfaces[1] local f=game.forces.player local rec=storage.engineers[0] local e=rec.entity ",
    "for _,g in ipairs(mod('goals').list(rec.id)) do g.status='CANCELLED' end ",
    "for _,x in pairs(s.find_entities_filtered{force=f}) do if x.type~='character' then x.destroy() end end ",
    "for _,x in pairs(s.find_entities_filtered{type={'tree','resource'}}) do x.destroy() end ",
    "rec.memory=nil rec.job=nil rec.crafts=nil rec.given_view=nil rec.own_view=nil rec.auto=nil storage.base_supply=nil storage.keep_busy={} e.clear_items_inside() e.teleport({0,0}) ",
    "local function put(name,x,y,dir) local b=s.create_entity{name=name,position={x,y},direction=dir,force=f} assert(b,name) return b end ",
    "put('electric-energy-interface',-4,2) put('small-electric-pole',-1.5,2.5) ",
    "for i,item in ipairs({'copper-plate','iron-plate'}) do if item~='FURNACES' then local y=20.5+4*i put('transport-belt',38.5,y) put('burner-inserter',39.5,y,defines.direction.west) put('steel-chest',40.5,y).insert{name=item,count=2000} end end ",
    "local furnaces={} for i=0,23 do furnaces[#furnaces+1]=put('stone-furnace',30+(i%2)*5,-34+2*math.floor(i/2)) end ",
    "for n,c in pairs({['assembling-machine-1']=8,inserter=16,['small-electric-pole']=20,['wooden-chest']=6,['transport-belt']=50}) do e.insert{name=n,count=c} end ",
    // (Whatever the cases before this one switched on: the goal's machines are the ones in the pack.)
    "BETTER=BETTER or {} for _,n in ipairs({'assembling-machine-2','assembling-machine-3'}) do local q=f.recipes[n] if BETTER[n]==nil then BETTER[n]=q.enabled end q.enabled=false end ",
    "local g=mod('goals').add(rec,'electronic-circuit',15,'PLAYER') WALKS={trips={},from=game.tick,goal=g,furnaces=furnaces} ",
    "local jobs=mod('job/jobs') local tick=WALKS_TICK or jobs.tick WALKS_TICK=tick ",
    "jobs.tick=function(ev) tick(ev) local w=WALKS local r=storage.engineers[0] local j=r and r.job ",
    "if j~=w.job then w.job=j local n,item=tostring(j and j.describe):match('taking (%d+) (%S+) from the base') if n then w.trips[#w.trips+1]={item=item,n=tonumber(n),at=game.tick-w.from,early=not w.first} end end ",
    "if game.tick%60==0 and 'FURNACES'=='copper-plate' then for _,x in ipairs(w.furnaces) do local o=x.get_output_inventory() if o.get_item_count()<4 then o.insert{name='copper-plate',count=4-o.get_item_count()} end end end ",
    "if game.tick%10==0 then local made=0 for _,m in pairs(game.surfaces[1].find_entities_filtered{type='assembling-machine'}) do local p=m.get_recipe() if p and p.name=='electronic-circuit' then made=made+m.products_finished end end ",
    "w.made=made if made>0 and not w.first then w.first=game.tick-w.from end if made>=60 and not w.sixty then w.sixty=game.tick-w.from end ",
    "if w.goal.status=='COMPLETE' and not w.steady then w.steady=game.tick-w.from end end end rcon.print('ok')",
);

const LOOK: &str = "__ai-engineer-nayfall__ local w=WALKS rcon.print(helpers.table_to_json({trips=w.trips,first=w.first,sixty=w.sixty,steady=w.steady,made=w.made,status=w.goal.status,doing=tostring(storage.engineers[0].auto and storage.engineers[0].auto.status)}))";

pub(super) async fn cases(server: &Server) -> R<()> {
    // (The second: only furnaces that belts empty hold the copper, four plates each: one round of them, not a trip for each.)
    for (label, furnaces) in [("chests", "none"), ("furnaces", "copper-plate")] {
        server.lua(&SETUP.replace("FURNACES", furnaces)).await?;
        let mut seen = Value::Null;
        for _ in 0..60 {
            wait_ticks(server, 600).await?;
            seen = server.lua_json(LOOK).await?;
            if seen["sixty"].is_number() {
                break;
            }
        }
        println!("walks {label}: {seen}");
        let copper = |early: bool| {
            let trips = seen["trips"].as_array().into_iter().flatten();
            trips
                .filter(|t| t["item"] == "copper-plate" && (!early || t["early"] == true))
                .count()
        };
        check!(
            "far-stock/walks",
            seen["sixty"].is_number() && (1..=2).contains(&copper(true)) && copper(false) <= 20,
            "{label}: a trip or two of plates before the first circuit, twenty at most for sixty: {seen}"
        );
    }
    server
        .lua("__ai-engineer-nayfall__ for n,on in pairs(BETTER) do game.forces.player.recipes[n].enabled=on end mod('job/jobs').tick=WALKS_TICK for _,g in ipairs(mod('goals').list(0)) do g.status='CANCELLED' end rcon.print('ok')")
        .await?;
    Ok(())
}
