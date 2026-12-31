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
    "for _,g in ipairs(mod('goals').list(rec.id)) do if g.status~='CANCELLED' then mod('goals').cancel(rec.id,g) end end ",
    "for _,x in pairs(s.find_entities_filtered{force=f}) do if x.type~='character' then x.destroy() end end ",
    "for _,x in pairs(s.find_entities_filtered{type={'tree','resource'}}) do x.destroy() end ",
    // (The same column goes up on the same spot scene after scene: not one that doesn't stay, knowledge/churn.lua.)
    "rec.placed=nil ",
    "rec.memory=nil rec.job=nil rec.crafts=nil rec.given_view=nil rec.own_view=nil rec.auto=nil storage.base_supply=nil storage.find_index=nil storage.keep_busy={} e.clear_items_inside() e.teleport({0,0}) ",
    "local function put(name,x,y,dir) local b=s.create_entity{name=name,position={x,y},direction=dir,force=f} assert(b,name) return b end ",
    "put('electric-energy-interface',-4,2) put('small-electric-pole',-1.5,2.5) ",
    "for i,item in ipairs({'copper-plate','iron-plate'}) do if item~='FURNACES' then local y=20.5+4*i put('transport-belt',38.5,y) put('burner-inserter',39.5,y,defines.direction.west) put('steel-chest',40.5,y).insert{name=item,count=2000} end end ",
    "local furnaces={} for i=0,23 do furnaces[#furnaces+1]=put('stone-furnace',30+(i%2)*5,-34+2*math.floor(i/2)) end ",
    // (Full from the start: a look begun before the first refill would see one furnace's copper.)
    "if 'FURNACES'=='copper-plate' then for _,x in ipairs(furnaces) do x.get_output_inventory().insert{name='copper-plate',count=4} end end ",
    "for n,c in pairs({['assembling-machine-1']=8,inserter=16,['small-electric-pole']=20,['wooden-chest']=6,['transport-belt']=50}) do e.insert{name=n,count=c} end ",
    // (Whatever the cases before this one switched on: the goal's machines are the ones in the pack.)
    "BETTER=BETTER or {} for _,n in ipairs({'assembling-machine-2','assembling-machine-3'}) do local q=f.recipes[n] if BETTER[n]==nil then BETTER[n]=q.enabled end q.enabled=false end ",
    "local g=mod('goals').add(rec,'electronic-circuit',15,'PLAYER') WALKS={trips={},from=game.tick,goal=g,furnaces=furnaces,seen=storage.seq or 0} ",
    "local jobs=mod('job/jobs') local tick=WALKS_TICK or jobs.tick WALKS_TICK=tick ",
    "jobs.tick=function(ev) tick(ev) local w=WALKS local r=storage.engineers[0] local j=r and r.job ",
    "if j~=w.job then w.job=j local n,item=tostring(j and j.describe):match('taking (%d+) (%S+) from the base') if n then w.trips[#w.trips+1]={item=item,n=tonumber(n),at=game.tick-w.from,early=not w.first} else local got={} for _,st in ipairs(j and j.steps or {}) do if (st.action=='collect' or st.action=='take') and (st.item=='copper-plate' or st.item=='iron-plate') then got[st.item]=(got[st.item] or 0)+(st.count or 0) end end for k,c in pairs(got) do w.trips[#w.trips+1]={item=k,n=c,at=game.tick-w.from,early=not w.first} end end end ",
    "if j and j.supply and j.supply.item=='copper-plate' and not w.round then w.round=j.supply end ",
    "if not w.hit and r and r.entity.get_item_count('copper-plate')>=9 then w.hit=true w.jobs={} local s,e=game.surfaces[1],r.entity HALFWAY end ",
    "if w.hit and j~=w.last then w.last=j w.jobs[#w.jobs+1]=j and j.describe or nil end ",
    "if r and r.auto and next(r.auto.fails or {}) then w.failed=serpent.line(r.auto.fails) end ",
    "for _,x in ipairs(storage.events) do if x.kind=='job_failed' and x.id>w.seen then w.seen=x.id w.failed=serpent.line(x.data) end end ",
    "if game.tick%60==0 and 'FURNACES'=='copper-plate' and not w.dry then for _,x in ipairs(w.furnaces) do local o=x.valid and x.get_output_inventory() if o and o.get_item_count()<4 then o.insert{name='copper-plate',count=4-o.get_item_count()} end end end ",
    "if game.tick%10==0 then local made=0 for _,m in pairs(game.surfaces[1].find_entities_filtered{type='assembling-machine'}) do local p=m.get_recipe() if p and p.name=='electronic-circuit' then made=made+m.products_finished end end ",
    "w.made=made if made>0 and not w.first then w.first=game.tick-w.from end if made>=60 and not w.sixty then w.sixty=game.tick-w.from end ",
    "if w.goal.status=='COMPLETE' and not w.steady then w.steady=game.tick-w.from end end end rcon.print('ok')",
);

const LOOK: &str = "__ai-engineer-nayfall__ local w=WALKS rcon.print(helpers.table_to_json({trips=w.trips,round=w.round and {sources=w.round.trips,taken=w.round.taken,changed=w.round.changed},jobs=w.jobs,failed=w.failed,hit=w.hit,first=w.first,sixty=w.sixty,steady=w.steady,made=w.made,status=w.goal.status,doing=tostring(storage.engineers[0].auto and storage.engineers[0].auto.status)}))";

pub(super) async fn cases(server: &Server) -> R<()> {
    // (The second: only furnaces that belts empty hold the copper, four plates each: one round of them, not a trip for each.)
    for (label, furnaces) in [("chests", "none"), ("furnaces", "copper-plate")] {
        server
            .lua(&SETUP.replace("FURNACES", furnaces).replace("HALFWAY", ""))
            .await?;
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
    half_way(server).await?;
    server
        .lua("__ai-engineer-nayfall__ settings.global['ai-engineer-teleport-when-stuck']={value=true} game.surfaces[1].peaceful_mode=true for n,on in pairs(BETTER) do game.forces.player.recipes[n].enabled=on end mod('job/jobs').tick=WALKS_TICK for _,g in ipairs(mod('goals').list(0)) do if g.status~='CANCELLED' then mod('goals').cancel(0,g) end end rcon.print('ok')")
        .await?;
    Ok(())
}

/// What stops a round of the furnaces when nine plates are in the pack: it goes on with what it has, and no job fails.
async fn half_way(server: &Server) -> R<()> {
    let drained =
        "w.dry=true for _,x in ipairs(w.furnaces) do x.get_output_inventory().clear() end ";
    // (The one left stands on an island in a lake, and it may not be moved there by script.)
    let island = "settings.global['ai-engineer-teleport-when-stuck']={value=false} w.dry=true for _,x in ipairs(w.furnaces) do x.destroy() end w.furnaces={} ";
    let biters = "s.peaceful_mode=false for i=1,10 do s.create_entity{name='small-biter',position={e.position.x+14,e.position.y+2*i},force='enemy'}.commandable.set_command{type=defines.command.attack,target=e} end ";
    for (label, before, event) in [
        ("a player takes the rest", "", drained),
        (
            "no way to the next",
            "local t={} for x=60,84 do for y=-60,-36 do t[#t+1]={name=(math.abs(x-72)<3 and math.abs(y+48)<3) and 'grass-1' or 'water',position={x,y}} end end s.set_tiles(t) put('stone-furnace',72,-48).get_output_inventory().insert{name='copper-plate',count=50} ",
            island,
        ),
        (
            "biters come",
            "e.insert{name='submachine-gun',count=1} e.insert{name='firearm-magazine',count=50} e.insert{name='heavy-armor',count=1} ",
            biters,
        ),
    ] {
        server
            .lua(
                &SETUP
                    .replace("FURNACES", "copper-plate")
                    .replace("HALFWAY", event)
                    .replace(
                        "local g=mod('goals').add(",
                        &format!("{before}local g=mod('goals').add("),
                    ),
            )
            .await?;
        let mut seen = Value::Null;
        for _ in 0..12 {
            wait_ticks(server, 600).await?;
            seen = server.lua_json(LOOK).await?;
            if seen["first"].is_number() {
                break;
            }
        }
        println!("half way, {label}: {seen}");
        check!(
            "far-stock/half-way",
            seen["first"].is_number()
                && seen["failed"].is_null()
                && seen["hit"] == true,
            "{label}: the machines get what it has, no job fails: {seen}"
        );
    }
    // A pack with one free slot: the round ends when that is full, not after a walk to every other source.
    server
        .lua(&SETUP.replace("FURNACES", "copper-plate").replace("HALFWAY", "").replace(
            "local g=mod('goals').add(",
            "for _,x in ipairs(furnaces) do x.get_output_inventory().insert{name='copper-plate',count=50} end e.insert{name='wood',count=100000} e.get_main_inventory()[1].clear() local g=mod('goals').add(",
        ))
        .await?;
    server
        .lua("__ai-engineer-nayfall__ mod('goals').cancel(storage.engineers[0].id,WALKS.goal) WALKS.round=nil mod('jobs').start(storage.engineers[0],'supply',{item='copper-plate',count=150}) rcon.print('ok')")
        .await?;
    wait_ticks(server, 1800).await?;
    let seen = server.lua_json(LOOK).await?;
    println!("half way, the pack is full: {seen}");
    check!(
        "far-stock/half-way",
        seen["round"]["taken"] == 100
            && seen["round"]["sources"].as_u64() <= Some(3)
            && seen["failed"].is_null(),
        "it stops at a full pack and says so: {seen}"
    );
    Ok(())
}
