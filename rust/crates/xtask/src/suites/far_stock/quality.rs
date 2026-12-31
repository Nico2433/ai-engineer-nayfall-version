//! A given chest's items at another quality: a blueprint's bill counts the uncommon inserters in it, and the ghosts are built
//! with them. And a thing of another quality in the base's chests stops nobody from arming.
use super::scenes::{CLEAN, PRE, Scene, ready, run};
use crate::server::Server;
use crate::suites::util::wait_ticks;
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::time::Duration;

const SETUP: &str = concat!(
    "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=false} ",
    "local s=game.surfaces[1] local rec=storage.engineers[0] local e=rec.entity ",
    "for _,x in pairs(s.find_entities_filtered{area={{-200,-100},{200,100}}}) do if x.type~='character' then x.destroy() end end ",
    "rec.memory=nil rec.job=nil rec.starter=nil rec.crafts=nil rec.given_view=nil rec.own_view=nil ",
    "rec.crafts=nil if rec.production then rec.production.stash=nil end e.clear_items_inside() e.teleport({0,45}) ",
    "local c=s.create_entity{name='iron-chest',position={6.5,45.5},force=e.force} ",
    "c.insert{name='inserter',count=3,quality='uncommon'} mod('memory').designate(rec,c,'build') ",
    "for x=0,2 do s.create_entity{name='entity-ghost',inner_name='inserter',quality='uncommon',position={x+0.5,40.5},force=e.force} end ",
    "local short,cannot=mod('blueprint_place').bill(rec,{{name='inserter',quality='uncommon',count=3}}) ",
    "mod('jobs').start(rec,'ghosts',{x=1,y=40,radius=8,drills_ready=true}) ",
    "rcon.print(helpers.table_to_json({bill=cannot and cannot[1].why or short and 'short' or 'held'}))",
);

// (The base's production: a machine nobody gave it, holding what it made.)
const BASE: &str = concat!(
    "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=true} ",
    "local s=game.surfaces[1] local rec=storage.engineers[0] local e=rec.entity ",
    "for _,x in pairs(s.find_entities_filtered{area={{-200,-100},{200,100}}}) do if x.type~='character' then x.destroy() end end ",
    "rec.memory=nil rec.job=nil rec.built=nil rec.given_view=nil rec.own_view=nil e.clear_items_inside() e.teleport({0,45}) ",
    "local m=s.create_entity{name='assembling-machine-3',position={8.5,45.5},force=e.force} e.force.technologies['automation-3'].researched=true ",
    "m.set_recipe('inserter','uncommon') m.get_output_inventory().insert{name='inserter',count=10,quality='uncommon'} ",
    "for x=0,2 do s.create_entity{name='entity-ghost',inner_name='inserter',quality='uncommon',position={x+0.5,40.5},force=e.force} end ",
    "mod('jobs').start(rec,'ghosts',{x=1,y=40,radius=8,drills_ready=true}) rcon.print(1)",
);

const BUILT: &str = concat!(
    "local n=0 for _,x in pairs(game.surfaces[1].find_entities_filtered{name='inserter'}) do ",
    "if x.quality.name=='uncommon' then n=n+1 end end rcon.print(n)",
);

// (The base's chest: normal turrets, and uncommon ones beside them.)
macro_rules! mixed {
    () => {
        "fed(20.5,0.5,'gun-turret',5).insert{name='gun-turret',count=30,quality='uncommon'} "
    };
}

const SCENES: &[Scene] = &[
    Scene {
        name: "a lost rare part is put back rare when the one rare is in its own chest",
        on: true,
        setup: "own(rec,chest(6.5,0.5)).insert{name='inserter',count=1,quality='rare'}",
        act: "T.q=mod('block_parts').quality_for(rec,'inserter','rare') T.none=mod('block_parts').quality_for(rec,'inserter','epic')",
        meanwhile: "",
        want: &["T.q=='rare' or T.q", "T.none=='rare' or T.none"],
    },
    // (The mend pass of a block right after a load: the index stands in for the base not yet read. Farther off than a look
    // goes, a rare one isn't found read or not.)
    Scene {
        name: "a mend right after a load puts the rare part back rare, the rare one in a chest 20 tiles off",
        on: true,
        setup: "fed(20.5,4.5,'transport-belt',1) thing(20.5,4.5).clear_items_inside() thing(20.5,4.5).insert{name='inserter',count=40,quality='rare'}",
        act: "T.g={id='gq',surface='nauvis'} local P=mod('parts') local m=s.create_entity{name='inserter',position={6.5,6.5},force=f,quality='rare'} P.bind(rec.id,T.g,m) P.died(m) m.destroy() T.b={id='bq',goal='iron-plate',goal_id='gq',todo={{name='inserter',position={x=6.5,y=6.5},dir=0}}} storage.base_supply=nil rec.own_view=nil mod('block_parts').mend(T.b,rec,T.g)",
        meanwhile: "if T.b.mend==nil or not T.b.mend.ghosts then mod('block_parts').mend(T.b,rec,T.g) end if T.b.mend and T.b.mend.ghosts and not T.q then T.q=T.b.mend.ghosts[1].valid and T.b.mend.ghosts[1].quality.name or nil end",
        want: &["T.q=='rare' or tostring(T.q)"],
    },
    Scene {
        name: "observe names item and quality apart",
        on: true,
        setup: mixed!(),
        act: "",
        meanwhile: "local r=mod('tools').run(0,'observe',{radius=8}) T.s=helpers.table_to_json(r.base_surplus)",
        want: &[
            "T.s:find('gun-turret/',1,true)==nil",
            "T.s:find('\"quality\":\"uncommon\"',1,true)~=nil",
        ],
    },
    Scene {
        name: "find counts each quality apart",
        on: true,
        setup: concat!(
            mixed!(),
            "fed(20.5,8.5,'iron-plate',7,'steel-chest') thing(20.5,8.5).clear_items_inside() thing(20.5,8.5).insert{name='iron-plate',count=9,quality='uncommon'}"
        ),
        act: "",
        meanwhile: "T.t=helpers.table_to_json(mod('tools').run(0,'find',{name='gun-turret'})) T.p=helpers.table_to_json(mod('tools').run(0,'find',{name='iron-plate'}))",
        want: &[
            "T.t:find('35 gun-turret',1,true)==nil",
            "T.t:find('5 gun-turret',1,true)~=nil",
            "T.t:find('30 uncommon',1,true)~=nil",
            "T.p:find('9 uncommon iron-plate',1,true)~=nil",
            "T.p:find('you may take',1,true)==nil",
            "T.p:find('I fetch the normal quality only',1,true)~=nil",
        ],
    },
    Scene {
        name: "stow carries the quality",
        on: false,
        setup: "M.designate(rec,chest(6.5,0.5,nil,nil,'iron-chest'),'storage') local p=e.get_main_inventory() p.insert{name='pistol',count=2,quality='uncommon'} p.insert{name='pistol',count=1}",
        act: "tool('defense',{action='stow'})",
        meanwhile: "",
        want: &[
            "e.get_main_inventory().get_item_count({name='pistol',quality='uncommon'})==0",
            "thing(6.5,0.5).get_item_count({name='pistol',quality='uncommon'})==2",
            "thing(6.5,0.5).get_item_count('pistol')==1",
        ],
    },
    Scene {
        name: "arm with turrets of another quality in the base's chest",
        on: true,
        setup: "fed(20.5,0.5,'gun-turret',60).insert{name='gun-turret',count=30,quality='uncommon'} fed(20.5,4.5,'firearm-magazine',150) e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'}",
        act: "T.uncommon=0 for _,x in ipairs(B.surplus(rec,1000) or {}) do if x.quality=='uncommon' then T.uncommon=x.count end end tool('defense',{action='arm'})",
        meanwhile: "",
        want: &[
            "T.uncommon>0",
            "e.get_item_count('firearm-magazine')>=100",
            "e.get_item_count({name='gun-turret',quality='uncommon'})==0",
            "said:find('submachine-gun with',1,true)~=nil",
            "said:find('attempt to',1,true)==nil",
            "said:find(T.uncommon..' uncommon gun-turret',1,true)~=nil",
            "said:find('I fetch the normal quality only',1,true)~=nil",
        ],
    },
    Scene {
        name: "arm says what of a better quality a gear chest keeps",
        on: false,
        setup: "local c=chest(6.5,0.5,nil,nil,'iron-chest') M.designate(rec,c,'kit') c.insert{name='submachine-gun',count=1,quality='uncommon'}",
        act: "SAID=helpers.table_to_json(mod('tools').run(0,'defense',{action='arm'}))",
        meanwhile: "",
        want: &[
            "thing(6.5,0.5).get_item_count({name='submachine-gun',quality='uncommon'})==1",
            "said:find('1 uncommon submachine-gun',1,true)~=nil",
            "said:find('I fetch the normal quality only',1,true)~=nil",
        ],
    },
    // Asked for at a quality, it is counted and taken at that quality: the normal ones beside them stay.
    Scene {
        name: "a take of another quality, out of its own chest",
        on: false,
        setup: "own(rec,chest(12.5,0.5,'iron-gear-wheel',3)).insert{name='iron-gear-wheel',count=10,quality='uncommon'}",
        act: "local st={} T.have=S.have(rec,'gear')('iron-gear-wheel',5,'uncommon') S.take_steps(rec,'iron-gear-wheel',5,st,{row='gear',quality='uncommon'}) J.start(rec,'steps',{steps=st})",
        meanwhile: "",
        want: &[
            "T.have==5",
            "e.get_item_count({name='iron-gear-wheel',quality='uncommon'})==5",
            "e.get_item_count('iron-gear-wheel')==0",
            "at(12.5,0.5,'iron-gear-wheel')==3",
        ],
    },
    Scene {
        name: "a take of another quality, out of the base's chest",
        on: true,
        setup: "fed(20.5,0.5,'iron-gear-wheel',5).insert{name='iron-gear-wheel',count=30,quality='uncommon'}",
        act: "local st={} T.have=S.have(rec,'gear')('iron-gear-wheel',4,'uncommon') S.take_steps(rec,'iron-gear-wheel',4,st,{row='gear',quality='uncommon'}) J.start(rec,'steps',{steps=st})",
        meanwhile: "",
        want: &[
            "T.have==4",
            "e.get_item_count({name='iron-gear-wheel',quality='uncommon'})==4",
            "e.get_item_count('iron-gear-wheel')==0",
        ],
    },
    Scene {
        name: "a take of another quality, out of the kit chest",
        on: false,
        setup: "local c=chest(6.5,0.5,nil,nil,'iron-chest') M.designate(rec,c,'kit') c.insert{name='iron-gear-wheel',count=8,quality='uncommon'}",
        act: "local st={} S.take_steps(rec,'iron-gear-wheel',5,st,{row='craft_order',quality='uncommon',by=rec.owner}) J.start(rec,'steps',{steps=st})",
        meanwhile: "",
        want: &["e.get_item_count({name='iron-gear-wheel',quality='uncommon'})==5"],
    },
    Scene {
        name: "a take of another quality that falls short is asked again at that quality",
        on: false,
        setup: "own(rec,chest(12.5,0.5)).insert{name='iron-gear-wheel',count=5,quality='uncommon'} own(rec,chest(16.5,0.5,'iron-gear-wheel',9)).insert{name='iron-gear-wheel',count=5,quality='uncommon'}",
        act: "local st={} S.take_steps(rec,'iron-gear-wheel',5,st,{row='gear',quality='uncommon'}) J.start(rec,'steps',{steps=st}) thing(12.5,0.5).clear_items_inside()",
        meanwhile: "",
        want: &[
            "e.get_item_count({name='iron-gear-wheel',quality='uncommon'})==5",
            "e.get_item_count('iron-gear-wheel')==0",
            "at(16.5,0.5,'iron-gear-wheel')==9",
        ],
    },
    // (A ghost of a quality is built with it: what is said of the normal ones may not claim I fetch those alone.)
    Scene {
        name: "a normal ghost beside uncommon stock says what it takes",
        on: false,
        setup: "own(rec,chest(12.5,0.5)).insert{name='gun-turret',count=30,quality='uncommon'} s.create_entity{name='entity-ghost',inner_name='gun-turret',position={6,6},force=f}",
        act: "J.start(rec,'ghosts',{x=6,y=6,radius=8,drills_ready=true})",
        meanwhile: "",
        want: &[
            "said:find('30 uncommon gun-turret',1,true)~=nil",
            "said:find('this takes normal quality, not uncommon',1,true)~=nil",
            "said:find('I fetch the normal quality only',1,true)==nil",
        ],
    },
    // (A thrown capsule of another quality only: the one chosen is the one that leaves the pack.)
    Scene {
        name: "an uncommon grenade is thrown",
        on: false,
        setup: "for i=0,4 do local u=s.create_entity{name='medium-biter',position={e.position.x+13+(i%3),e.position.y+(i%2)-1},force='enemy'} u.disabled_by_script=true end",
        act: "local C=mod('capsule') local was=C.auto C.auto=false e.clear_items_inside() e.insert{name='grenade',count=5,quality='uncommon'} local u=s.find_entities_filtered{type='unit'} local c,why=C.choose(rec,u) T.ok=tostring(c and C.throw(rec,c))..' '..tostring(why) C.auto=was for _,x in pairs(u) do x.destroy() end",
        meanwhile: "",
        want: &[
            "T.ok=='true nil'",
            "e.get_item_count({name='grenade',quality='uncommon'})==4",
        ],
    },
    // (The supplies' own takes: a mend, shells, a vehicle's fuel.)
    Scene {
        name: "a vehicle's fuel of another quality that falls short is asked again",
        on: false,
        setup: "own(rec,chest(12.5,0.5)).insert{name='coal',count=5,quality='uncommon'} own(rec,chest(16.5,0.5,'coal',9)).insert{name='coal',count=5,quality='uncommon'}",
        act: "local D,st=mod('defense'),{} D.supply_takes(rec,D.supplies(rec,'coal',5,'uncommon'),'coal',5,st,'gear','uncommon') J.start(rec,'steps',{steps=st}) thing(12.5,0.5).clear_items_inside()",
        meanwhile: "",
        want: &[
            "e.get_item_count({name='coal',quality='uncommon'})==5",
            "at(16.5,0.5,'coal')==9",
            "said:find('\"you_now_have\":5',1,true)~=nil",
        ],
    },
];

/// The idle give-back of gear beyond the loadout: it runs by itself, so the case waits for it.
async fn give_back(server: &Server) -> R<()> {
    server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=false}} M.designate(rec,chest(6.5,0.5,nil,nil,'iron-chest'),'kit') \
             e.get_main_inventory().insert{{name='pistol',count=2,quality='uncommon'}} rec.defense={{kit_on=true}} rcon.print(1)"
        ))
        .await?;
    ready(server).await?;
    let held = format!(
        "{PRE} rcon.print(e.get_main_inventory().get_item_count({{name='pistol',quality='uncommon'}})..' '..thing(6.5,0.5).get_item_count({{name='pistol',quality='uncommon'}}))"
    );
    let mut now = server.lua(&held).await?;
    for _ in 0..80 {
        if now.starts_with("0 ") && now.trim() != "0 0" {
            break;
        }
        wait_ticks(server, 60).await?;
        now = server.lua(&held).await?;
    }
    check!(
        "far-stock/quality",
        now.starts_with("0 ") && now.trim() != "0 0",
        "the idle give-back puts the uncommon pistol it doesn't wear in the kit chest: in pack, in chest = {now}"
    );
    Ok(())
}

pub(super) async fn arms(server: &Server) -> R<()> {
    run(server, "far-stock/quality", SCENES).await?;
    give_back(server).await
}

pub(super) async fn cases(server: &Server) -> R<()> {
    super::halt(server).await?;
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
    // And from the base's production, through the supply engine.
    super::halt(server).await?;
    server.lua(BASE).await?;
    let mut built = server.lua(BUILT).await?;
    for _ in 0..60 {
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
        "built from the base's production"
    );
    arms(server).await
}
