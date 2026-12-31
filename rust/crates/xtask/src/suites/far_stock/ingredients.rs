//! What a build is made of comes from the chests the engineer was given, as its parts do: each case asks `get_items` for an
//! assembling-machine-2 with everything but its steel in the pack, and reads what it would take from the chest.
use crate::server::Server;
use crate::{R, check};
use serde_json::{Value, json};

// (A fresh chest and a fresh memory each time, and no building of its own left from another stage: what it holds would be fetched. `take` asks as the build order does and lists the takes from chests.)
const PRE: &str = concat!(
    "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=false} ",
    "local f=game.forces.player for _,n in ipairs({'automation-2','steel-processing'}) do local q=f.technologies[n] for _,p in pairs(q.prerequisites) do p.researched=true end q.researched=true end ",
    "local s=game.surfaces[1] local rec=storage.engineers[0] local e=rec.entity ",
    "for _,g in ipairs(mod('goals').list(rec.id)) do if g.status~='CANCELLED' then mod('goals').cancel(rec.id,g) end end ",
    "for _,x in pairs(s.find_entities_filtered{area={{-30,36},{40,60}}}) do if x.type~='character' then x.destroy() end end ",
    "local function fresh(r) r.memory=nil r.job=nil r.crafts=nil r.given_view=nil r.own_view=nil r.built=nil if r.production then r.production.stash=nil end r.entity.clear_items_inside() end ",
    "local function pack(r,items) for n,c in pairs(items) do r.entity.insert{name=n,count=c} end end ",
    "local AM2={['assembling-machine-1']=1,['electronic-circuit']=3,['iron-gear-wheel']=5} ",
    "local function chest(items,at) local c=s.create_entity{name='iron-chest',position=at or {20.5,40.5},force=e.force} for n,k in pairs(items) do c.insert{name=n,count=k} end return c end ",
    "local function give(r,c) mod('memory').designate(r,c,'build') end ",
    "local function ask(r,n) local ap=mod('autopilot') r.crafts=nil return ap.H.get_items(r, ap.survey(r), {{'assembling-machine-2',n or 1}}, 'case') end ",
    "local function takes(a) local o={} for _,t in ipairs(a and a.args and a.args.steps or {}) do if t.action=='take' then o[#o+1]=t.item..'='..t.count end end table.sort(o) return table.concat(o,',') end ",
    "fresh(rec) e.teleport({0,45}) "
);

async fn case(server: &Server, name: &str, body: &str, want: Value) -> R<()> {
    // (Caught here: a command that ends in one of the mod's own errors, a table, crashes the game instead of answering.)
    let got = server
        .lua_json(&format!(
            "{PRE}local ok,err=pcall(function() {body} end) if not ok then rcon.print(helpers.table_to_json({{error=serpent.line(err)}})) end"
        ))
        .await?;
    println!("{name}: {got}");
    check!(
        "far-stock/ingredients",
        got == want,
        "{name}: expected {want}, got {got}"
    );
    Ok(())
}

pub(super) async fn cases(server: &Server) -> R<()> {
    case(
        server,
        "steel in a given chest",
        "pack(rec,AM2) give(rec,chest{['steel-plate']=20}) rcon.print(helpers.table_to_json({takes=takes(ask(rec))}))",
        json!({"takes": "steel-plate=2"}),
    )
    .await?;
    // Half the steel is there: it and the plates for the other one in one trip, then what smelting them takes. (No ore here.)
    case(
        server,
        "a mix that covers half",
        "pack(rec,AM2) give(rec,chest{['steel-plate']=1,['iron-plate']=40,['stone-furnace']=1,coal=20}) local first=takes(ask(rec)) e.insert{name='steel-plate',count=1} e.insert{name='iron-plate',count=5} local c=s.find_entity('iron-chest',{20.5,40.5}) c.remove_item{name='steel-plate',count=1} c.remove_item{name='iron-plate',count=5} rcon.print(helpers.table_to_json({first=first,then_=takes(ask(rec))}))",
        json!({"first": "iron-plate=5,steel-plate=1", "then_": "coal=1,stone-furnace=1"}),
    )
    .await?;
    // What the pack can make is made: no walk to a chest for the gears it has the plates for.
    case(
        server,
        "gears it can make itself",
        "pack(rec,{['assembling-machine-1']=1,['electronic-circuit']=3,['steel-plate']=2,['iron-plate']=10}) give(rec,chest{['iron-gear-wheel']=50}) rcon.print(helpers.table_to_json({takes=takes(ask(rec))}))",
        json!({"takes": ""}),
    )
    .await?;
    case(
        server,
        "a chest that isn't given",
        "pack(rec,AM2) chest{['steel-plate']=20} rcon.print(helpers.table_to_json({takes=takes(ask(rec))}))",
        json!({"takes": ""}),
    )
    .await?;
    // An inserter takes from it into a machine making engine units (steel): the steel stays; what that machine doesn't use goes.
    case(
        server,
        "a chest that feeds a machine",
        "game.forces.player.recipes['engine-unit'].enabled=true pack(rec,{['assembling-machine-1']=1,['iron-gear-wheel']=5}) give(rec,chest{['steel-plate']=20,['electronic-circuit']=50}) s.create_entity{name='inserter',position={21.5,40.5},direction=defines.direction.west,force=e.force} local m=s.create_entity{name='assembling-machine-1',position={23.5,40.5},force=e.force} m.set_recipe('iron-gear-wheel') m.set_recipe('engine-unit') rcon.print(helpers.table_to_json({takes=takes(ask(rec)),recipe=m.get_recipe().name}))",
        json!({"takes": "electronic-circuit=3", "recipe": "engine-unit"}),
    )
    .await?;
    // A build chest an inserter empties onto a belt still gives the part itself; what parts are made of stays.
    case(
        server,
        "a chest that feeds a belt",
        "pack(rec,AM2) give(rec,chest{['assembling-machine-2']=1,['steel-plate']=20}) s.create_entity{name='inserter',position={21.5,40.5},direction=defines.direction.west,force=e.force} s.create_entity{name='transport-belt',position={22.5,40.5},force=e.force} rcon.print(helpers.table_to_json({takes=takes(ask(rec,2))}))",
        json!({"takes": "assembling-machine-2=1"}),
    )
    .await?;
    case(
        server,
        "a chest that feeds a machine the part",
        "game.forces.player.recipes['assembling-machine-3'].enabled=true give(rec,chest{['assembling-machine-2']=1}) s.create_entity{name='inserter',position={21.5,40.5},direction=defines.direction.west,force=e.force} local m=s.create_entity{name='assembling-machine-2',position={23.5,40.5},force=e.force} m.set_recipe('assembling-machine-3') rcon.print(helpers.table_to_json({takes=takes(ask(rec)),held=mod('poles').stock(rec)('assembling-machine-2'),recipe=m.get_recipe().name}))",
        json!({"takes": "", "held": 0, "recipe": "assembling-machine-3"}),
    )
    .await?;
    // Another engineer, given the same chest, is on its way to the only two plates.
    case(
        server,
        "two engineers",
        "local E=mod('engineer') local b=storage.engineers[770] or E.create(77,s,e.force,{x=2,y=45},{1,1,1},'Second',770) fresh(b) pack(b,AM2) pack(rec,AM2) local c=chest{['steel-plate']=2} give(rec,c) give(b,c) local a=ask(b) mod('jobs').start(b,a.kind,a.args) local mine=takes(ask(rec)) local theirs=takes(a) b.job=nil rcon.print(helpers.table_to_json({first=theirs,second=mine}))",
        json!({"first": "steel-plate=2", "second": ""}),
    )
    .await?;
    // Crafting stopped (the stop tool) isn't silent: what needs a craft waits and says so, instead of starting without it.
    case(
        server,
        "crafting stopped",
        "pack(rec,{['iron-plate']=10}) mod('crafts').stop(rec) local ap=mod('autopilot') local a,why,busy=ap.H.get_items(rec, ap.survey(rec), {{'iron-gear-wheel',2}}, 'case') mod('crafts').resume(rec) rcon.print(helpers.table_to_json({busy=busy==true,says=why and mod('words.init').say(why) or ''}))",
        json!({"busy": true, "says": "case: hand crafting is stopped until you ask me for something again"}),
    )
    .await?;
    // A chest another engineer put up, given to this one by a role: the owner's word, so every way of supplying sees it.
    case(
        server,
        "a sibling's chest given by role",
        "local E=mod('engineer') local b=storage.engineers[770] or E.create(77,s,e.force,{x=2,y=45},{1,1,1},'Second',770) fresh(b) local c=chest{['iron-plate']=10} b.built={[c.unit_number]=c} local S=mod('supply') local before=S.find(rec,'iron-plate','normal',1) give(rec,c) rec.given_view=nil local m=S.find(rec,'iron-plate','normal',1) local d=chest({['iron-plate']=10},{1.5,45.5}) b.built[d.unit_number]=d give(rec,d) local O=mod('obtain') local j={item='iron-plate'} O.start(rec,j,{item='iron-plate',need=10}) for _=1,4 do if j.obtain then O.tick(rec,j) end end b.built=nil rcon.print(helpers.table_to_json({not_given=before~=nil,given=m~=nil and m.unit==c.unit_number,fetched=e.get_item_count('iron-plate')}))",
        json!({"not_given": false, "given": true, "fetched": 10}),
    )
    .await?;
    // A ping on the ground or the bus some tiles from another engineer's mall chest names nothing of theirs; one on the chest does.
    case(
        server,
        "a ping near a sibling's chest",
        "local E=mod('engineer') local b=storage.engineers[770] or E.create(77,s,e.force,{x=2,y=45},{1,1,1},'Second',770) fresh(b) pack(rec,AM2) local c=chest{['steel-plate']=20} b.built={[c.unit_number]=c} s.create_entity{name='transport-belt',position={23.5,40.5},force=e.force} local function ask_at(x) storage.pings=storage.pings or {} storage.pings[0]={{x=x,y=40.5,surface=s.name,tick=game.tick+1,by='owner',force='player',index=rec.owner}} rec.given_view=nil return takes(ask(rec)) end local near=ask_at(23.5) local on=ask_at(20.7) b.built=nil local nobodys=ask_at(23.5) storage.pings[0]=nil rcon.print(helpers.table_to_json({near=near,on=on,nobodys=nobodys}))",
        json!({"near": "", "on": "steel-plate=2", "nobodys": "steel-plate=2"}),
    )
    .await?;
    // A chest marked for a direct pickup is named, another engineer's too; what else stays refused is said for what it is.
    case(
        server,
        "a mark on a sibling's chest",
        "local E=mod('engineer') local b=storage.engineers[770] or E.create(77,s,e.force,{x=2,y=45},{1,1,1},'Second',770) fresh(b) local c=chest({['iron-plate']=10},{1.5,45.5}) b.built={[c.unit_number]=c} local F=mod('jobs_shared').facade local pl={index=rec.owner,name='owner',force=e.force} local function mark(job,at) rec.job=job local r=F.direct_supply(rec,pl,at.x,at.y,s.name) rec.job=nil return r end local function give() return {kind='give',item='iron-plate',count=10} end local sibling=mark(give(),c.position) local dest=mark({kind='insert',item='iron-plate',count=10,target=c},c.position) local x=s.create_entity{name='iron-chest',position={3.5,45.5},force='enemy'} local foe=mark(give(),x.position) local none=mark(give(),{x=5.5,y=45.5}) b.built=nil rcon.print(helpers.table_to_json({sibling=sibling,destination=dest,enemy=foe,none=none}))",
        json!({"sibling": "One pickup of iron-plate from the marked chest for this order.", "destination": "That chest is where the items go: mark another one.", "enemy": "That chest is another force's.", "none": "There's no chest there: mark one."}),
    )
    .await?;
    // A yard of chests in a remembered place: what one ask costs.
    let ms = server
        .lua(&format!("{PRE}for x=0,19 do for y=0,9 do chest({{['iron-plate']=50}},{{-18.5+x*2,37.5+y*2}}) end end mod('memory').set_place(rec,'yard',{{x=0,y=47}},s.name,nil,30) pack(rec,AM2) rec.given_view=nil local f=helpers.create_profiler() ask(rec) f.stop() local p=helpers.create_profiler() ask(rec) p.stop() rcon.print({{'','chests in a remembered place: ',#mod('supply_given').list(rec),', ask with the list made ',p,', making it too ',f}})"))
        .await?;
    println!("{ms}");
    Ok(())
}
