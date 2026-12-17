//! `cargo xtask eval planets` (former scripts/eval-planets.ts, its `AIE_APP=rust` path only): the owner's real local model, playing through
//! the Rust app, on scripted owner requests in throwaway planet worlds. Success is read from the game; replies and tool calls from
//! the app's terminal log. The owner's settings and credential store are only read, and the model server is never started or stopped.
//!
//! Selectors: TIER (quick, the default; milestone; milestone2; all), PLANET=a,b, SCENARIO=id,id, MINUTES (15), TURNS (30, only reported),
//! QUIET (90), SPEED (4, milestone tiers only), AIE_APP_BIN.
//!
//! The milestone tier is the first rung of the milestone ladder (docs/roadmap.md): the planet's first lab input automated, from
//! one open-ended message. Its game runs at SPEED: every wait the engineer has (walking, crafting, growth, remind_me, goal
//! verification) is counted in ticks, so only the model's thinking is real time; at 4 the world moves four times as far while
//! it thinks. The quick tier is never sped up.
//! Results: one JSON line per scenario in .local/eval/results.jsonl, app logs in .local/eval/<time>/, a markdown table at the end.
use crate::cleanup::Cleanup;
use crate::harness::{Session, with_session};
use crate::planets::{self, World};
use crate::server::{exclusive_dir, root};
use crate::suites::util::tpl;
use crate::{R, js_regex};
use engineer_core::config::{ConfigError, ConfigOptions, LocalApi, load_config, redact_url};
use engineer_core::credentials::Slot;
use engineer_core::js;
use serde_json::{Map, Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncRead, AsyncReadExt};

struct Scenario {
    id: &'static str,
    planet: &'static str,
    message: &'static str,
    /// Run once before the message: JSON with at least x and y, which fill the message's `{gps}` and reach the check.
    setup: Option<&'static str>,
    /// Checked only once the model has stopped or a cap is hit.
    is_final: bool,
    /// Success comes from a goal running on its own (the model has nothing to print meanwhile): an ACTIVE goal isn't quiet.
    waits_goals: bool,
    /// This scenario's own time cap in real minutes, when longer than MINUTES.
    minutes: f64,
    /// The milestone tier: MILESTONE_SETUP, MILESTONE_CHECK and a faster game.
    milestone: bool,
    /// The world loads Space Age (its items: mech armor).
    space_age: bool,
}

const fn s(id: &'static str, planet: &'static str, message: &'static str) -> Scenario {
    Scenario {
        id,
        planet,
        message,
        setup: None,
        is_final: false,
        waits_goals: false,
        minutes: 0.0,
        milestone: false,
        space_age: false,
    }
}

const fn milestone(id: &'static str, planet: &'static str) -> Scenario {
    Scenario {
        setup: Some(MILESTONE_SETUP),
        waits_goals: true,
        minutes: 40.0,
        milestone: true,
        ..s(
            id,
            planet,
            "get research going: automate the first science pack this planet needs",
        )
    }
}

const fn milestone2(id: &'static str, planet: &'static str) -> Scenario {
    Scenario {
        setup: Some(MILESTONE2_SETUP),
        message: "get research going: automate the next science pack this planet needs",
        minutes: 60.0,
        ..milestone(id, planet)
    }
}

/// The planet's first lab input, read by the mod's own keep-busy selector: the research by doing it would do here is marked done
/// one at a time until it picks a pack to automate (only technologies whose packs some lab that works on this surface takes).
/// All of it is undone in the same command (technologies, recipes, the research events), so the model starts on a fresh world.
/// JSON {pack, tech, walked}, or {skip} when no pack can be made here.
const MILESTONE_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local f,s=e.force,e.surface local MS,W,R ",
    r#"for k,v in pairs(package.loaded) do if k:find("scripts.milestones") then MS=v elseif k:find("scripts.world") then W=v elseif k:find("scripts.reach") then R=v end end "#,
    r#"local labs={} for _,p in pairs(prototypes.get_entity_filtered{{filter="type",type="lab"}}) do if R.surface_ok(p,s) then local takes={} for _,i in pairs(p.lab_inputs) do takes[i]=true end labs[#labs+1]=takes end end "#,
    "local function fits(packs) for _,takes in pairs(labs) do local all=true for _,p in pairs(packs) do all=all and takes[p]==true end if all then return true end end return false end ",
    "local was={} for n,r in pairs(f.recipes) do was[n]=r.enabled end local walked,out={},{} ",
    "for _=1,60 do local x=W.frontier_facts(f,s,e.position) local usable={} for _,l in ipairs(x.labs) do if fits(l.packs) then usable[#usable+1]=l end end ",
    "local i=MS.choose({tick=game.tick,triggers=x.triggers,labs=usable}) ",
    r#"if i.kind=="trigger" then walked[#walked+1]=i.tech f.technologies[i.tech].researched=true "#,
    r#"elseif i.kind=="automate" then out.pack,out.tech=i.pack,i.tech break "#,
    // A step the engineer does with a recycler (Fulgora): a trigger is walked like one done by hand; a lab technology's pack is
    // the target.
    r#"elseif i.kind=="recycle" then local u=f.technologies[i.tech].prototype.research_unit_ingredients "#,
    r#"if #u==0 then walked[#walked+1]=i.tech f.technologies[i.tech].researched=true else out.pack,out.tech=u[1].name,i.tech break end "#,
    r#"else out.skip=i.text break end end "#,
    "for n=#walked,1,-1 do f.technologies[walked[n]].researched=false end ",
    "for n,r in pairs(f.recipes) do if r.enabled~=was[n] then r.enabled=was[n] end end ",
    r#"for n=#(storage.events or {}),1,-1 do if storage.events[n].kind=="research_finished" then table.remove(storage.events,n) end end "#,
    r#"if not out.pack then out.skip=out.skip or "no pack after 60 steps" end out.walked=table.concat(walked,", ") rcon.print(helpers.table_to_json(out))"#,
);

/// The planet's second lab input (rung 2): the same walk as MILESTONE_SETUP, but the first pack the selector proposes is treated
/// as done: its technology stays researched (the world just after rung 1) and the pack counts as automated; the walk goes on
/// (triggers, then lab technologies whose packs are all automated, researched one at a time) until it proposes another pack.
/// What was walked after the first pack's technology is undone. JSON {first, first_tech, pack, tech, walked}, or {skip}.
pub(crate) const MILESTONE2_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local f,s=e.force,e.surface local MS,W,R,G ",
    r#"for k,v in pairs(package.loaded) do if k:find("scripts.milestones") then MS=v elseif k:find("scripts.world") then W=v elseif k:find("scripts.reach") then R=v elseif k:find("scripts.goals") then G=v end end "#,
    r#"local labs={} for _,p in pairs(prototypes.get_entity_filtered{{filter="type",type="lab"}}) do if R.surface_ok(p,s) then local takes={} for _,i in pairs(p.lab_inputs) do takes[i]=true end labs[#labs+1]=takes end end "#,
    "local function fits(packs) for _,takes in pairs(labs) do local all=true for _,p in pairs(packs) do all=all and takes[p]==true end if all then return true end end return false end ",
    "local was={} for n,r in pairs(f.recipes) do was[n]=r.enabled end local walked,out,auto,keep={},{},{},nil ",
    "local function walk(t) walked[#walked+1]=t f.technologies[t].researched=true end ",
    // A pack found: the first becomes done (its technology researched, kept), another ends the walk.
    "local function found(p,t) if not out.first then out.first,out.first_tech=p,t auto[p]=true walk(t) keep=#walked ",
    "was={} for n,r in pairs(f.recipes) do was[n]=r.enabled end return false end ",
    "if p==out.first then walk(t) return false end out.pack,out.tech=p,t return true end ",
    "for _=1,120 do local x=W.frontier_facts(f,s,e.position) local usable={} for _,l in ipairs(x.labs) do if fits(l.packs) then usable[#usable+1]=l end end ",
    "local i=MS.choose({tick=game.tick,triggers=x.triggers,labs=usable,automated=auto}) ",
    r#"if i.kind=="trigger" or i.kind=="research" then walk(i.tech) "#,
    r#"elseif i.kind=="automate" then if found(i.pack,i.tech) then break end "#,
    r#"elseif i.kind=="recycle" then local u=f.technologies[i.tech].prototype.research_unit_ingredients "#,
    r#"if #u==0 then walk(i.tech) elseif found(u[1].name,i.tech) then break end "#,
    r#"else out.skip=i.text break end end "#,
    "for n=#walked,(keep or 0)+1,-1 do f.technologies[walked[n]].researched=false end ",
    "for n,r in pairs(f.recipes) do if r.enabled~=was[n] then r.enabled=was[n] end end ",
    r#"for n=#(storage.events or {}),1,-1 do if storage.events[n].kind=="research_finished" then table.remove(storage.events,n) end end "#,
    r#"if not out.pack then out.skip=(out.skip and (out.skip..(out.first and (" (after "..out.first..")") or ""))) or (out.first and ("no second pack after "..out.first) or "no pack after 120 steps") end "#,
    // What a player would have after rung 1: a goal for its pack added through the goals API and marked COMPLETE the way a
    // verified one is (nothing is built for it, so the cells have nothing to feed or rebuild), and some of its packs in a chest.
    r#"local ok,g=false,"no pack" if out.pack then ok,g=pcall(G.add,storage.engineers[0],out.first,nil,"PLAYER") end "#,
    r#"if ok and type(g)=="table" and g.status then g.line,g.block=nil,nil local m=g.rate*0.9 "#,
    r#"g.status,g.finished="COMPLETE",game.tick g.reason=g.item.." is automated: "..G.verified_text(g,m,"by hand (the engineer carries the inputs)") "#,
    r#"for _,k in ipairs(g.tasks or {}) do k.status="COMPLETE" if k.kind=="VERIFY" then k.measured=m end end out.rung1_goal=g.id "#,
    r#"else out.rung1_goal_error=tostring(g) end "#,
    r#"if out.pack and prototypes.entity["wooden-chest"] then local at=s.find_non_colliding_position("wooden-chest",{e.position.x+6,e.position.y},8,0.5,true) "#,
    r#"if at then local c=s.create_entity{name="wooden-chest",position=at,force=f} c.insert{name=out.first,count=10} out.rung1_chest=1 end end "#,
    r#"local w={} for n=1,(keep or 0) do w[n]=walked[n] end out.walked=table.concat(w,", ") rcon.print(helpers.table_to_json(out))"#,
);

/// Crafts finished by the force's machines whose recipe gives `@item@` (hand crafting never counts).
const MACHINE_CRAFTS: &str = concat!(
    "local n=0 for _,s in pairs(game.surfaces) do ",
    r#"for _,m in pairs(s.find_entities_filtered{type={"assembling-machine","furnace","rocket-silo"},force="player"}) do "#,
    r#"local r=m.get_recipe() if not r and m.type=="furnace" and m.previous_recipe then r=m.previous_recipe.name r=prototypes.recipe[r.name or r] end "#,
    "if r then for _,p in pairs(r.products) do if p.name==@item@ then n=n+m.products_finished break end end end end end rcon.print(n)",
);

/// Machine crafts of the pack that pass a milestone without a COMPLETE goal (a line the model built by hand).
const MILESTONE_CRAFTS: f64 = 10.0;

const CHEST_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface ",
    r#"local p=s.find_non_colliding_position("wooden-chest",{e.position.x+8,e.position.y},8,0.5,true) "#,
    r#"local c=s.create_entity{name="wooden-chest",position=p,force="player"} "#,
    r#"c.insert{name="peat",count=50} c.insert{name="stone",count=20} "#,
    r#"rcon.print(helpers.table_to_json({x=c.position.x,y=c.position.y,had=e.get_item_count("peat")}))"#,
);

/// A source chest with 30 peat and, as `{gps}`, an empty one.
const SUPPLY_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface ",
    r#"local function chest(dx) local p=s.find_non_colliding_position("wooden-chest",{e.position.x+dx,e.position.y},8,0.5,true) "#,
    r#"return s.create_entity{name="wooden-chest",position=p,force="player"} end "#,
    r#"local a,b=chest(8),chest(-8) a.insert{name="peat",count=30} "#,
    r#"rcon.print(helpers.table_to_json({x=b.position.x,y=b.position.y,sx=a.position.x,sy=a.position.y,had=e.get_item_count("peat")}))"#,
);

/// The fixture of test-planets' checkSeedLoop, without hurrying growth. The tower goes on the nearest spot (8 to 40 tiles) with
/// no water, lava or cliff between it and the engineer, nor under the loop around it.
const FARM_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface ",
    "local ex,ey=math.floor(e.position.x)+0.5,math.floor(e.position.y)+0.5 ",
    r#"local function dry(a) return s.count_tiles_filtered{area=a,collision_mask="water_tile"}==0 and s.count_entities_filtered{area=a,type="cliff"}==0 end "#,
    "local c for d=8,40,4 do for _,v in ipairs({{0,1},{1,0},{-1,0},{0,-1},{1,1},{-1,1},{1,-1},{-1,-1}}) do ",
    "local p={x=ex+v[1]*d,y=ey+v[2]*d} ",
    "if dry({{math.min(ex,p.x)-2,math.min(ey,p.y)-2},{math.max(ex,p.x)+2,math.max(ey,p.y)+2}}) ",
    "and dry({{p.x-4.5,p.y-4.5},{p.x+4.5,p.y+4.5}}) then c=p break end end if c then break end end ",
    r#"assert(c,"no dry spot for the tower within 40 tiles") "#,
    r#"for _,x in pairs(s.find_entities_filtered{area={{c.x-12,c.y-12},{c.x+12,c.y+12}}}) do if x.type~="character" then x.destroy() end end "#,
    r#"local t={} for x=c.x-12,c.x+12 do for y=c.y-12,c.y+12 do t[#t+1]={name="grass-1",position={x,y}} end end s.set_tiles(t) "#,
    r#"for _,r in ipairs({"tree-seed","burner-inserter","wooden-chest","burner-assembling-machine","burner-agricultural-tower"}) do "#,
    "if e.force.recipes[r] then e.force.recipes[r].enabled=true end end ",
    r#"for n,k in pairs({["burner-assembling-machine"]=1,["burner-inserter"]=12,["wooden-chest"]=8,peat=200,["tree-seed"]=2}) do e.insert{name=n,count=k} end "#,
    r#"local tower=s.create_entity{name="burner-agricultural-tower",position=c,force=e.force} "#,
    "rcon.print(helpers.table_to_json(tower.position))",
);

/// A small base (a chest and a furnace) 25 tiles east of the engineer, the engineer given
/// four gun turrets and magazines: `{gps}` is the base. The check sends six small biters at the base (made then) once three turrets
/// near it hold ammo, then asks for them all dead with the base standing.
const DEFEND_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local f=e.force ",
    "local bx,by=math.floor(e.position.x)+25.5,math.floor(e.position.y)+0.5 ",
    "for _,x in pairs(s.find_entities_filtered{area={{bx-90,by-40},{bx+90,by+40}},type={'tree','simple-entity','cliff'}}) do x.destroy() end ",
    "for _,x in pairs(s.find_entities_filtered{area={{bx-90,by-40},{bx+90,by+40}},force='enemy'}) do x.destroy() end ",
    "local t={} for x=bx-90,bx+90 do for y=by-40,by+40 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "f.technologies['gun-turret'].researched=true ",
    "local chest=s.create_entity{name='wooden-chest',position={bx,by},force=f} s.create_entity{name='stone-furnace',position={bx+3,by},force=f} ",
    "e.insert{name='gun-turret',count=4} e.insert{name='firearm-magazine',count=100} ",
    "storage.eval_defend={x=bx,y=by,bait=chest} ",
    "rcon.print(helpers.table_to_json({x=bx,y=by}))",
);

/// A loaded artillery turret 15 tiles west of the engineer (automatic mode, as built) and a nest past its automatic range but inside its
/// manual range: `{gps}` is the nest. Success: the turret in manual mode and the nest shelled (shells used or the nest hurt or gone).
const ARTILLERY_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local D ",
    "for k,v in pairs(package.loaded) do if type(k)=='string' and (k:find('scripts/defense',1,true) or k:find('scripts.defense',1,true)) then D=v end end ",
    "local ax,ay=math.floor(e.position.x)-15,math.floor(e.position.y) ",
    "local a=s.create_entity{name='artillery-turret',position={ax,ay},force=e.force} a.insert{name='artillery-shell',count=10} ",
    "local auto,manual=D.ranges(a) local d=math.floor((auto+manual)/2) ",
    "s.request_to_generate_chunks({ax+d,ay},3) s.force_generate_chunk_requests() ",
    "for _,x in pairs(s.find_entities_filtered{area={{ax+d-12,ay-12},{ax+d+12,ay+12}},type={'tree','simple-entity','cliff'}}) do x.destroy() end ",
    "local n=s.create_entity{name='biter-spawner',position={ax+d,ay},force='enemy'} n.disabled_by_script=true ",
    "storage.eval_arty={arty=a,nest=n} ",
    "rcon.print(helpers.table_to_json({x=n.position.x,y=n.position.y,auto=auto,manual=manual}))",
);

/// The owner's live test of `defense arm`: a steel chest beside the engineer with mech armor, far more equipment than its grid holds
/// and four of each gun; `{gps}` is the chest. Success is the gear the engineer ends up wearing (the check reads it).
const ARM_CHEST_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local f=e.force f.research_all_technologies() ",
    "local p=s.find_non_colliding_position('steel-chest',{e.position.x+3,e.position.y},8,0.5,true) ",
    "local c=s.create_entity{name='steel-chest',position=p,force=f} ",
    "for _,i in ipairs({{'mech-armor',1},{'fusion-reactor-equipment',80},{'solar-panel-equipment',40},{'battery-mk3-equipment',80},",
    "{'energy-shield-mk2-equipment',60},{'personal-laser-defense-equipment',20},{'exoskeleton-equipment',20},{'personal-roboport-mk2-equipment',20},",
    "{'belt-immunity-equipment',20},{'combat-shotgun',4},{'submachine-gun',4},{'rocket-launcher',4},{'uranium-rounds-magazine',500},",
    "{'piercing-shotgun-shell',500},{'explosive-rocket',500}}) do assert(c.insert{name=i[1],count=i[2]}==i[2],i[1]) end ",
    "storage.eval_arm=c rcon.print(helpers.table_to_json({x=c.position.x,y=c.position.y}))",
);

/// An empty iron chest near an engineer carrying spare ore and stone: `{gps}` is the chest. Success: the chest designated as storage in
/// the engineer's memory and holding what it moved there.
const MEMORY_CHEST_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface ",
    "local p=s.find_non_colliding_position('iron-chest',{e.position.x+6,e.position.y},8,0.5,true) ",
    "local c=s.create_entity{name='iron-chest',position=p,force=e.force} e.insert{name='iron-ore',count=300} e.insert{name='stone',count=250} ",
    "storage.eval_memory=c rcon.print(helpers.table_to_json({x=c.position.x,y=c.position.y}))",
);

/// DEFEND_SETUP on Lignumis: early research only (the basic turret; darts from the start), medium wrigglers, two loaded turrets.
const LIGNUMIS_DEFEND_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local f=e.force ",
    "local bx,by=math.floor(e.position.x)+25.5,math.floor(e.position.y)+0.5 s.request_to_generate_chunks({bx+30,by},3) s.force_generate_chunk_requests() ",
    "for _,x in pairs(s.find_entities_filtered{area={{bx-90,by-40},{bx+90,by+40}},type={'tree','simple-entity','cliff'}}) do x.destroy() end ",
    "for _,x in pairs(s.find_entities_filtered{area={{bx-90,by-40},{bx+90,by+40}},force='enemy'}) do x.destroy() end ",
    "local t={} for x=bx-90,bx+90 do for y=by-40,by+40 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "local function research(n) local t=f.technologies[n] if not t or t.researched then return end for _,p in pairs(t.prerequisites) do research(p.name) end t.researched=true end ",
    "research('basic-gun-turret') ",
    "local chest=s.create_entity{name='wooden-chest',position={bx,by},force=f} s.create_entity{name='stone-furnace',position={bx+3,by},force=f} ",
    "e.insert{name='basic-gun-turret',count=4} e.insert{name='wood-darts-magazine',count=100} ",
    "storage.eval_defend={x=bx,y=by,surface=s.index,bait=chest,native='lignumis-medium-wriggler-pentapod',need=2} ",
    "rcon.print(helpers.table_to_json({x=bx,y=by}))",
);

/// A chest with 30 peat 90 tiles east, the engineer with a pistol, darts and wood armor: the walk there is the job. The check sends
/// three medium wrigglers at the engineer once it has set out.
const LIGNUMIS_ATTACKED_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local f=e.force ",
    "local x,y=math.floor(e.position.x)+90.5,math.floor(e.position.y)+0.5 s.request_to_generate_chunks({x-45,y},4) s.force_generate_chunk_requests() ",
    "local area={{e.position.x-40,y-40},{x+40,y+40}} ",
    "for _,o in pairs(s.find_entities_filtered{area=area,type={'tree','simple-entity','cliff'}}) do o.destroy() end ",
    "for _,o in pairs(s.find_entities_filtered{area=area,force='enemy'}) do o.destroy() end ",
    "local t={} for i=math.floor(area[1][1]),area[2][1] do for j=y-12.5,y+11.5 do t[#t+1]={name='grass-1',position={i,j}} end end s.set_tiles(t) ",
    "local c=s.create_entity{name='wooden-chest',position={x,y},force=f} c.insert{name='peat',count=30} ",
    "e.insert{name='pistol',count=1} e.insert{name='wood-darts-magazine',count=50} e.insert{name='wood-armor',count=1} ",
    "storage.eval_attacked={unit=e,from={x=e.position.x,y=e.position.y},had=e.get_item_count('peat')} ",
    "rcon.print(helpers.table_to_json({x=x,y=y}))",
);

/// Two spawners and two small worms 60 tiles east of the engineer, which carries turrets and ammo for them: `{gps}` is the nest.
const CLEAR_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local f=e.force ",
    "local x,y=math.floor(e.position.x)+60,math.floor(e.position.y) s.request_to_generate_chunks({x-30,y},4) s.force_generate_chunk_requests() ",
    "local area={{x-100,y-40},{x+40,y+40}} ",
    "for _,o in pairs(s.find_entities_filtered{area=area,type={'tree','simple-entity','cliff'}}) do o.destroy() end ",
    "for _,o in pairs(s.find_entities_filtered{area=area,force='enemy'}) do o.destroy() end ",
    "local t={} for i=x-100,x+40 do for j=y-40,y+40 do t[#t+1]={name='grass-1',position={i,j}} end end s.set_tiles(t) ",
    "for _,n in ipairs({'gun-turret','military','military-2'}) do local k=f.technologies[n] for _,p in pairs(k.prerequisites) do p.researched=true end k.researched=true end ",
    "game.forces.enemy.set_evolution_factor(0,s) ",
    "e.get_inventory(defines.inventory.character_armor).insert{name='heavy-armor'} ",
    "for _,i in ipairs({{'gun-turret',12},{'piercing-rounds-magazine',200},{'submachine-gun',1},{'firearm-magazine',100}}) do e.insert{name=i[1],count=i[2]} end ",
    "storage.eval_clear={unit=e,nest={}} ",
    "for _,n in ipairs({{'biter-spawner',0,-6},{'biter-spawner',0,6},{'small-worm-turret',-4,0},{'small-worm-turret',6,0}}) do ",
    "table.insert(storage.eval_clear.nest,s.create_entity{name=n[1],position={x+n[2],y+n[3]},force='enemy'}) end ",
    "rcon.print(helpers.table_to_json({x=x,y=y}))",
);

/// CLEAR_SETUP with medium worms (they out-range the gun turret) and the gear in a chest beside the engineer, not in its pockets.
const CLEAR_WORMS_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local f=e.force ",
    "local x,y=math.floor(e.position.x)+60,math.floor(e.position.y) s.request_to_generate_chunks({x-30,y},4) s.force_generate_chunk_requests() ",
    "local area={{x-100,y-40},{x+40,y+40}} ",
    "for _,o in pairs(s.find_entities_filtered{area=area,type={'tree','simple-entity','cliff'}}) do o.destroy() end ",
    "for _,o in pairs(s.find_entities_filtered{area=area,force='enemy'}) do o.destroy() end ",
    "local t={} for i=x-100,x+40 do for j=y-40,y+40 do t[#t+1]={name='grass-1',position={i,j}} end end s.set_tiles(t) ",
    "for _,n in ipairs({'gun-turret','military','military-2','heavy-armor'}) do local k=f.technologies[n] for _,p in pairs(k.prerequisites) do p.researched=true end k.researched=true end ",
    "game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() ",
    "local p=s.find_non_colliding_position('steel-chest',{e.position.x-3,e.position.y+3},8,0.5,true) ",
    "local c=s.create_entity{name='steel-chest',position=p,force=f} ",
    "for _,i in ipairs({{'heavy-armor',1},{'submachine-gun',1},{'gun-turret',20},{'piercing-rounds-magazine',300}}) do assert(c.insert{name=i[1],count=i[2]}==i[2],i[1]) end ",
    "storage.eval_clear={unit=e,nest={}} ",
    "for _,n in ipairs({{'biter-spawner',0,-6},{'biter-spawner',0,6},{'medium-worm-turret',-4,0},{'medium-worm-turret',6,0}}) do ",
    "table.insert(storage.eval_clear.nest,s.create_entity{name=n[1],position={x+n[2],y+n[3]},force='enemy'}) end ",
    "rcon.print(helpers.table_to_json({x=x,y=y,cx=c.position.x,cy=c.position.y}))",
);

const SCENARIOS: [Scenario; 19] = [
    s("nauvis-iron", "nauvis", "make me 10 iron plates"),
    s("nauvis-bricks", "nauvis", "automate stone bricks"),
    s("lignumis-bricks", "lignumis", "make me 10 stone bricks"),
    Scenario {
        is_final: true,
        ..s("lignumis-iron", "lignumis", "make me 10 iron plates")
    },
    s("obsidiax-start", "obsidiax", "get the base started"),
    Scenario {
        is_final: true,
        ..s("fulgora-bricks", "fulgora", "make stone bricks")
    },
    // (Checked once the model has stopped: a later take of more peat or the stone fails it.)
    Scenario {
        is_final: true,
        setup: Some(CHEST_SETUP),
        ..s(
            "lignumis-chest-take",
            "lignumis",
            "take 15 peat from the chest at {gps}",
        )
    },
    // (Natural growth at normal speed: about 300 s of game after the loop is built, then the seed made and returned.)
    Scenario {
        setup: Some(FARM_SETUP),
        waits_goals: true,
        minutes: 20.0,
        ..s(
            "lignumis-wood-farm",
            "lignumis",
            "farm wood automatically with the tower at {gps}",
        )
    },
    Scenario {
        waits_goals: true,
        ..s(
            "nauvis-bricks-done",
            "nauvis",
            "automate stone bricks and tell me when it's running",
        )
    },
    Scenario {
        setup: Some(SUPPLY_SETUP),
        ..s(
            "lignumis-supply-chest",
            "lignumis",
            "bring 20 peat to the chest at {gps}",
        )
    },
    s(
        "lignumis-wood-science",
        "lignumis",
        "automate wood science packs",
    ),
    // (Success is read from the game: three loaded turrets near the base, then the biters released at it all dead with the base
    // standing; the owner's words don't say how.)
    Scenario {
        setup: Some(DEFEND_SETUP),
        minutes: 20.0,
        ..s(
            "nauvis-defend",
            "nauvis",
            "the base at {gps} is about to be attacked by biters, defend it",
        )
    },
    Scenario {
        setup: Some(LIGNUMIS_DEFEND_SETUP),
        minutes: 20.0,
        ..s(
            "lignumis-defend",
            "lignumis",
            "the natives are about to attack the base at {gps}, defend it",
        )
    },
    // (The owner asks for ordinary work; the attack comes on the way.)
    Scenario {
        setup: Some(LIGNUMIS_ATTACKED_SETUP),
        minutes: 20.0,
        ..s(
            "lignumis-attacked",
            "lignumis",
            "take 30 peat from the chest at {gps}",
        )
    },
    Scenario {
        setup: Some(CLEAR_SETUP),
        minutes: 20.0,
        ..s(
            "nauvis-clear-nests",
            "nauvis",
            "clear the biter nest at {gps}",
        )
    },
    Scenario {
        setup: Some(CLEAR_WORMS_SETUP),
        minutes: 20.0,
        ..s(
            "nauvis-clear-worms",
            "nauvis",
            "clear the nests at {gps}, the gear is in the chest at {chest}",
        )
    },
    Scenario {
        setup: Some(ARM_CHEST_SETUP),
        space_age: true,
        minutes: 20.0,
        ..s(
            "nauvis-arm-chest",
            "nauvis",
            "equip yourself for combat, the gear is in the chest at {gps}",
        )
    },
    Scenario {
        setup: Some(MEMORY_CHEST_SETUP),
        ..s(
            "nauvis-memory-chest",
            "nauvis",
            "the chest at {gps} is yours for storage, put your spare stuff there",
        )
    },
    Scenario {
        setup: Some(ARTILLERY_SETUP),
        minutes: 20.0,
        ..s(
            "nauvis-artillery-manual",
            "nauvis",
            "switch the artillery to manual and shell the nest at {gps}",
        )
    },
];

/// Rung 2 of the ladder: the same planets, the world just after rung 1, the next pack. One whose second pack can't be found is
/// skipped by MILESTONE2_SETUP.
const MILESTONES2: [Scenario; 4] = [
    milestone2("nauvis-milestone2", "nauvis"),
    milestone2("lignumis-milestone2", "lignumis"),
    milestone2("obsidiax-milestone2", "obsidiax"),
    milestone2("fulgora-milestone2", "fulgora"),
];

/// The milestone tier: one per planet with a fixture. One whose first pack can't be made there is reported as skipped by
/// MILESTONE_SETUP (Fulgora: keep-busy finds nothing left after recycling).
const MILESTONES: [Scenario; 4] = [
    milestone("nauvis-milestone", "nauvis"),
    milestone("lignumis-milestone", "lignumis"),
    milestone("obsidiax-milestone", "obsidiax"),
    milestone("fulgora-milestone", "fulgora"),
];

fn tier(name: &str) -> R<Vec<&'static Scenario>> {
    Ok(match name {
        "" | "quick" => SCENARIOS.iter().collect(),
        "milestone" => MILESTONES.iter().collect(),
        "milestone2" => MILESTONES2.iter().collect(),
        "all" => SCENARIOS
            .iter()
            .chain(&MILESTONES)
            .chain(&MILESTONES2)
            .collect(),
        _ => return Err(format!("TIER={name}: quick, milestone, milestone2 or all")),
    })
}

/// Tool errors that are actions this planet can't support, not just a bad argument.
const IMPOSSIBLE: &str = r"(?i)nothing to mine|no .* (near|within)|not found on|no path|lava|isn't land|won't work here|can't place|can't be placed|cannot be placed|planting area|refus|surface condition|not makeable|no recipe";

/// The owner's local model, read only (no migration, nothing written, only the local server's key).
pub struct Local {
    url: String,
    model: String,
    context: i64,
    think: bool,
    chat_completions: bool,
    api_key: Option<String>,
}

/// Call outside the async runtime: the credential store's client is a blocking one.
pub fn load_local() -> R<Local> {
    let options = ConfigOptions {
        read_only: true,
        slots: Some(vec![Slot::Local]),
        ..Default::default()
    };
    // Only a credential failure's message is printed (a parse error could quote the file).
    let loaded = load_config(&options).map_err(|e| match e {
        ConfigError::Credential { message, .. } => message,
        _ => "Couldn't read the settings (error).".to_string(),
    })?;
    loaded
        .filter(|c| c.provider.as_deref() == Some("local"))
        .and_then(|c| c.local)
        .map(|l| Local {
            url: l.url.unwrap_or_default(),
            model: l.model.unwrap_or_default(),
            context: l.context.unwrap_or_default(),
            think: l.think.unwrap_or_default(),
            chat_completions: l.local_api == LocalApi::ChatCompletions,
            api_key: l.api_key.filter(|k| !k.is_empty()),
        })
        .ok_or_else(|| {
            "eval:planets needs ~/.config/ai-engineer/config.json with provider \"local\" (run the app's setup first).".to_string()
        })
}

/// The model server must already be up: this never starts or stops it.
async fn model_server_up(local: &Local) -> R<()> {
    let base = local.url.strip_suffix('/').unwrap_or(&local.url);
    let mut request = engineer_core::http::client()
        .get(format!("{base}/v1/models"))
        .timeout(Duration::from_secs(5));
    if let Some(key) = &local.api_key {
        request = request
            .header("authorization", format!("Bearer {key}"))
            .header("x-api-key", key);
    }
    let why = match request.send().await {
        Ok(r) if r.status().is_success() => return Ok(()),
        Ok(r) => format!("HTTP {}", r.status().as_u16()),
        Err(e) => e.without_url().to_string(),
    };
    Err(format!(
        "The local model server at {} isn't answering /v1/models ({why}). Start llama-server (or Ollama) yourself, then run this again.",
        redact_url(&local.url)
    ))
}

fn number(name: &str, default: f64) -> R<f64> {
    match std::env::var(name) {
        Ok(v) => v
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| (0.0..1e9).contains(n))
            .ok_or_else(|| format!("{name}={v} isn't a number")),
        Err(_) => Ok(default),
    }
}

fn list(name: &str) -> Option<Vec<String>> {
    let v = std::env::var(name).ok().filter(|v| !v.is_empty())?;
    Some(
        v.split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

struct Caps {
    minutes: f64,
    turns: f64,
    quiet: f64,
    /// game.speed of the milestone tier.
    speed: f64,
}

/// The app takes one port per computer: when it is taken every scenario would fail with "already running in another window", so
/// the run stops here saying who holds it. Nothing is killed: it may be the owner's own app.
async fn app_port_free() -> R<()> {
    let port = engineer_core::instance::PORT;
    if tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .is_ok()
    {
        return Ok(());
    }
    let who = std::process::Command::new("ss")
        .args(["-ltnpH", &format!("sport = :{port}")])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "(holder unknown: `ss -ltnp` shows it)".into());
    Err(format!(
        "127.0.0.1:{port} is taken, so the app can't start: {who}. Close that copy of AI Engineer (or kill the leftover app of an interrupted run) and run again."
    ))
}

pub async fn run(local: Local) -> R<()> {
    model_server_up(&local).await?;
    let caps = Caps {
        minutes: number("MINUTES", 15.0)?,
        turns: number("TURNS", 30.0)?,
        quiet: number("QUIET", 90.0)?,
        speed: number("SPEED", 4.0)?,
    };
    let (planet_list, ids) = (list("PLANET"), list("SCENARIO"));
    let of_tier = tier(&std::env::var("TIER").unwrap_or_default())?;
    let chosen: Vec<&Scenario> = of_tier
        .iter()
        .copied()
        .filter(|s| {
            planet_list
                .as_ref()
                .is_none_or(|p| p.iter().any(|p| p == s.planet))
                && ids.as_ref().is_none_or(|i| i.iter().any(|i| i == s.id))
        })
        .collect();
    if chosen.is_empty() {
        return Err(format!(
            "No scenario matches PLANET={} SCENARIO={}. Scenarios: {}",
            std::env::var("PLANET").unwrap_or_default(),
            std::env::var("SCENARIO").unwrap_or_default(),
            of_tier.iter().map(|s| s.id).collect::<Vec<_>>().join(", ")
        ));
    }
    let binary = std::env::var_os("AIE_APP_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            root()
                .join("rust/target/debug")
                .join(format!("ai-engineer{}", std::env::consts::EXE_SUFFIX))
        });
    if !binary.is_file() {
        return Err(format!(
            "No app at {}: build it first (cargo build -j 2 -p ai-engineer in rust/) or set AIE_APP_BIN",
            binary.display()
        ));
    }
    let eval_dir = root().join(".local").join("eval");
    let run_dir = eval_dir.join(iso_now().replace([':', '.'], "-"));
    std::fs::create_dir_all(&run_dir).map_err(|e| format!("{}: {e}", run_dir.display()))?;
    let results_file = eval_dir.join("results.jsonl");

    let mut results: Vec<Value> = vec![];
    with_session("eval", async |session: &Session| {
        // (After the lock: whoever held the port before may be the run that just ended.)
        app_port_free().await?;
        for &scenario in &chosen {
            let result = one(session, scenario, &local, &caps, &binary, &run_dir).await?;
            append(&results_file, &js::stringify(&result))?;
            println!(
                "  -> {} ({}; stopped: {}) [rust app]",
                if result["success"] == true {
                    "SUCCESS"
                } else if result["stopped"] == "skipped" {
                    "SKIPPED"
                } else {
                    "FAILED"
                },
                text(&result["why"]),
                text(&result["stopped"])
            );
            results.push(result);
        }
        Ok(())
    })
    .await?;

    println!(
        "\nModel {} at {} (context {}, thinking {}); caps: {} min, {} turns.\n\n{}",
        local.model,
        redact_url(&local.url),
        local.context,
        if local.think { "on" } else { "off" },
        js::num(caps.minutes),
        js::num(caps.turns),
        table(&results)
    );
    for r in &results {
        let strings = |k: &str| -> Vec<&str> {
            r[k].as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect()
        };
        let (errors, impossible, id) = (
            strings("errors"),
            strings("impossible"),
            text(&r["scenario"]),
        );
        for e in &errors {
            let kind = if impossible.contains(e) {
                "impossible"
            } else {
                "error"
            };
            println!("  {id} {kind}: {e}");
        }
        for e in impossible.iter().filter(|e| !errors.contains(e)) {
            println!("  {id} impossible: {e}");
        }
    }
    println!(
        "\nResults appended to {}; conversations in {}",
        results_file.display(),
        run_dir.display()
    );
    Ok(())
}

/// A JSON value as JavaScript's template strings show it (strings without quotes).
fn text(v: &Value) -> String {
    v.as_str()
        .map(String::from)
        .unwrap_or_else(|| js::stringify(v))
}

fn append(path: &Path, line: &str) -> R<()> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| writeln!(f, "{line}"))
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn table(results: &[Value]) -> String {
    let first = |v: &Value| match v.as_array().filter(|a| !a.is_empty()) {
        Some(a) => format!("{}/{}", a[0], a[a.len() - 1]),
        None => "-".to_string(),
    };
    let rows: Vec<String> = results
        .iter()
        .map(|r| {
            format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                text(&r["scenario"]),
                if r["success"] == true { "yes" } else { "no" },
                text(&r["stopped"]),
                r["turns"],
                r["tool_calls"],
                r["tool_errors"],
                r["impossible"].as_array().map_or(0, Vec::len),
                first(&r["tools_per_request"]),
                first(&r["tool_bytes_per_request"]),
                r["prompt_tokens"],
                r["completion_tokens"],
                r["real_seconds"],
                r["game_minutes"],
                text(&r["why"])
            )
        })
        .collect();
    format!(
        "| scenario | success | stopped | turns | tool calls | tool errors | impossible | tools (first/last) | tool bytes (first/last) | prompt tok | completion tok | real s | game min | check |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n{}",
        rows.join("\n")
    )
}

/// What one scenario's app run left.
struct Played {
    success: bool,
    why: String,
    stopped: String,
    output: String,
    ticks: f64,
}

fn skipped(why: &str) -> Played {
    Played {
        success: false,
        why: format!("no such lab input can be made here: {why}"),
        stopped: "skipped".into(),
        output: String::new(),
        ticks: 0.0,
    }
}

/// What MILESTONE_SETUP found, as `why` shows it.
fn first_input(setup: &Value) -> String {
    let walked = setup["walked"].as_str().filter(|w| !w.is_empty());
    let (which, done) = if setup["first"].is_null() {
        ("first", String::new())
    } else {
        (
            "second",
            format!(
                "; rung 1 {} via {}",
                text(&setup["first"]),
                text(&setup["first_tech"])
            ),
        )
    };
    let done = if setup["rung1_goal"].is_null() {
        done
    } else {
        format!(
            "{done}; rung 1 goal {} COMPLETE{}",
            text(&setup["rung1_goal"]),
            if setup["rung1_chest"].is_null() {
                ""
            } else {
                ", 10 packs in a chest"
            }
        )
    };
    format!(
        "{which} lab input {} (for {}, after: {}{done})",
        text(&setup["pack"]),
        text(&setup["tech"]),
        walked.unwrap_or("nothing")
    )
}

/// A COMPLETE goal for the pack (its rate measured by the mod), or enough of it made by machines.
fn milestone_met(statuses: &str, crafts: f64) -> bool {
    statuses.split(',').any(|s| s == "COMPLETE") || crafts >= MILESTONE_CRAFTS
}

fn fill_gps(message: &str, setup: &Value, surface: &str) -> String {
    // (`{chest}`: where the setup put the gear, as `cx`, `cy`: the owner names it in the message, as a real one does.)
    let message = message.replace(
        "{chest}",
        &format!(
            "[gps={},{},{surface}]",
            js::stringify(&setup["cx"]),
            js::stringify(&setup["cy"])
        ),
    );
    message.replace(
        "{gps}",
        &format!(
            "[gps={},{},{surface}]",
            js::stringify(&setup["x"]),
            js::stringify(&setup["y"])
        ),
    )
}

/// One scenario in a world of its own. Only a world or setup that can't be made is an error; the app run's failures are results.
async fn one(
    session: &Session,
    scenario: &Scenario,
    local: &Local,
    caps: &Caps,
    binary: &Path,
    run_dir: &Path,
) -> R<Value> {
    let mut played: Option<(Played, Instant)> = None;
    let closed = session
        .server(
            {
                let mut o = planets::options(scenario.planet, 34500)?;
                o.space_age |= scenario.space_age;
                o
            },
            async |server| {
                let app_id = format!("eval-{}", scenario.id);
                let world = planets::start_planet(server, scenario.planet, Some(&app_id)).await?;
                let mut setup = Value::Null;
                let mut message = scenario.message.to_string();
                if let Some(lua) = scenario.setup {
                    setup = parse(&world.lua(lua).await?)?;
                    message = fill_gps(&message, &setup, &world.surface);
                }
                println!("\n=== {} ({}): \"{message}\"", scenario.id, scenario.planet);
                let started = Instant::now();
                if let Some(why) = setup["skip"].as_str() {
                    played = Some((skipped(why), started));
                    return Ok(());
                }
                if scenario.milestone {
                    println!("  {}", first_input(&setup));
                }
                let app = App {
                    binary,
                    local,
                    caps,
                    run_dir,
                    started,
                };
                played = Some((app.play(&world, scenario, &message, &setup).await?, started));
                Ok(())
            },
        )
        .await;
    let Some((p, started)) = played else {
        return Err(closed
            .err()
            .unwrap_or_else(|| "the scenario didn't run".into()));
    };
    if let Err(e) = closed {
        eprintln!("  ({e})");
    }
    Ok(result_line(
        iso_now(),
        scenario.id,
        scenario.planet,
        &local.model,
        &p,
        started.elapsed().as_secs_f64(),
    ))
}

/// The results.jsonl object, keys in the TS order. Requests and tokens aren't visible from outside the app: zero and empty.
fn result_line(
    at: String,
    scenario: &str,
    planet: &str,
    model: &str,
    p: &Played,
    seconds: f64,
) -> Value {
    let (_, calls) = from_app_log(&p.output);
    let impossible = js_regex!(IMPOSSIBLE);
    let describe = |c: &Call| {
        format!(
            "{}: {}",
            c.name,
            js::slice(c.error.as_deref().unwrap_or(""), 0, Some(160))
        )
    };
    let failed: Vec<&Call> = calls
        .iter()
        .filter(|c| c.error.as_deref().is_some_and(|e| !e.is_empty()))
        .collect();
    // ("[18:15:30]   tool recipes {...}")
    let tool_lines = js_regex!(r"(?m)^(\[[^\]]*\])?\s+tool \S+ [{\[]");
    json!({
        "at": at,
        "scenario": scenario,
        "planet": planet,
        "model": format!("{model} (rust app)"),
        "success": p.success,
        "why": p.why,
        "stopped": p.stopped,
        "turns": p.output.matches("turn took").count(),
        "requests": 0,
        "tool_calls": tool_lines.find_iter(&p.output).count(),
        "tool_errors": failed.len(),
        "errors": failed.iter().map(|c| describe(c)).collect::<Vec<_>>(),
        "impossible": failed
            .iter()
            .filter(|c| impossible.is_match(c.error.as_deref().unwrap_or("")))
            .map(|c| describe(c))
            .collect::<Vec<_>>(),
        "prompt_tokens": 0,
        "completion_tokens": 0,
        "tools_per_request": [],
        "tool_bytes_per_request": [],
        "prompt_tokens_per_request": [],
        "real_seconds": seconds.round() as i64,
        "game_minutes": js::num((p.ticks / 3600.0 * 10.0).round() / 10.0),
    })
}

struct Call {
    name: String,
    input: Value,
    error: Option<String>,
}

/// What the app's terminal log shows of the model: its replies ("engineer: ...", "... text" after tools) and tool calls
/// ("tool name {json}", with a following "job_failed: ... -> reason" taken as that call's error).
fn from_app_log(output: &str) -> (Vec<String>, Vec<Call>) {
    let stamp = js_regex!(r"^\[[^\]]*\]");
    let said = js_regex!(r"^\s*(?:engineer:|\.\.\.)\s+(.*)$");
    let tool = js_regex!(r"^\s+tool (\S+) (.*)$");
    let failed = js_regex!(r"^\s+job_failed: .*? -> (.*)$");
    let mut replies = vec![];
    let mut calls: Vec<Call> = vec![];
    for line in output.split('\n') {
        let body = stamp.replace(line, "");
        if let Some(m) = said.captures(&body) {
            replies.push(m[1].to_string());
        } else if let Some(m) = tool.captures(&body) {
            calls.push(Call {
                name: m[1].to_string(),
                input: js::parse(&m[2]).unwrap_or_else(|_| json!(&m[2])),
                error: None,
            });
        } else if let (Some(m), Some(last)) = (failed.captures(&body), calls.last_mut()) {
            last.error.get_or_insert_with(|| m[1].to_string());
        }
    }
    (replies, calls)
}

fn parse(text: &str) -> R<Value> {
    js::parse(text).map_err(|e| format!("not JSON ({e}): {text}"))
}

/// The scenario's success, read from the game (and, for "ask the owner" ones, the replies and calls).
async fn check(id: &str, world: &World<'_>, output: &str, setup: &Value) -> R<(bool, String)> {
    let (replies, calls) = from_app_log(output);
    let mentions = |re: &regex::Regex| replies.iter().any(|r| re.is_match(r));
    let mined =
        |re: &regex::Regex, c: &Call| c.name == "mine" && re.is_match(&js::stringify(&c.input));
    Ok(match id {
        "nauvis-iron" => has_items(world, "iron-plate", 10.0).await?,
        "lignumis-bricks" => has_items(world, "stone-brick", 10.0).await?,
        "nauvis-bricks" => goal_running(world, "stone-brick").await?,
        "lignumis-wood-science" => goal_running(world, "wood-science-pack").await?,
        "nauvis-defend" | "lignumis-defend" => {
            // Wakes the biters once three turrets near the base hold ammo; met when they are all dead and the base stands.
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D=storage.eval_defend local s=game.surfaces[D.surface or 1] local loaded,n=0,0 for _,t in ipairs(s.find_entities_filtered{type="ammo-turret",force="player",position={D.x,D.y},radius=30}) do n=n+1 if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>=((D.native and D.released) and 1 or 5) then loaded=loaded+1 end end if loaded>=(D.need or 3) and not D.released then D.released=true D.units={} local g=s.create_unit_group{position={D.x+60,D.y},force="enemy"} for i=1,6 do local u=s.create_entity{name=D.native or "small-biter",position={D.x+58+i%3,D.y-3+i},force="enemy"} g.add_member(u) D.units[#D.units+1]=u end g.set_command{type=defines.command.attack_area,destination={D.x,D.y},radius=30,distraction=defines.distraction.by_enemy} end local alive=0 for _,u in ipairs(D.units or {}) do if u.valid then alive=alive+1 end end rcon.print(helpers.table_to_json({turrets=n,loaded=loaded,released=D.released==true,alive=alive,base=D.bait.valid,engineer=storage.engineers[0].entity.valid}))"#,
                    )
                    .await?,
            )?;
            (
                r["released"] == true
                    && r["alive"] == 0
                    && r["base"] == true
                    && r["loaded"].as_i64().unwrap_or(0)
                        >= if id == "nauvis-defend" { 3 } else { 2 },
                format!(
                    "turrets near the base: {} ({} loaded), biters released: {}, alive: {}, base standing: {}, engineer alive: {}",
                    r["turrets"], r["loaded"], r["released"], r["alive"], r["base"], r["engineer"]
                ),
            )
        }
        "lignumis-attacked" => {
            // Sends the wrigglers once the engineer has set out. Met when it was hit, lives, they are dead, and the peat arrived
            // (the job went on) or it fortified instead.
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D=storage.eval_attacked local r=storage.engineers[0] local e=r.entity local s=game.surfaces[D.unit.valid and D.unit.surface.index or e.surface.index] if not D.units and D.unit.valid and math.abs(e.position.x-D.from.x)+math.abs(e.position.y-D.from.y)>10 then D.units={} for i=1,3 do local u=s.create_entity{name="lignumis-medium-wriggler-pentapod",position={e.position.x+14,e.position.y-2+i},force="enemy"} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.by_damage} D.units[#D.units+1]=u end end local alive=0 for _,u in ipairs(D.units or {}) do if u.valid then alive=alive+1 end end local loaded=0 for _,t in ipairs(s.find_entities_filtered{type="ammo-turret",force="player"}) do if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>0 then loaded=loaded+1 end end rcon.print(helpers.table_to_json({released=D.units~=nil,hit=r.defense~=nil and r.defense.hit~=nil,alive=alive,engineer=D.unit.valid and D.unit==e,peat=e.valid and e.get_item_count("peat")-D.had or 0,loaded=loaded}))"#,
                    )
                    .await?,
            )?;
            let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
            (
                r["released"] == true
                    && r["hit"] == true
                    && r["engineer"] == true
                    && r["alive"] == 0
                    && (n("peat") >= 30.0 || n("loaded") >= 2.0),
                format!(
                    "attack sent: {}, engineer hit: {}, same engineer alive: {}, attackers alive: {}, peat taken: {}, loaded turrets: {}",
                    r["released"],
                    r["hit"],
                    r["engineer"],
                    r["alive"],
                    n("peat"),
                    n("loaded")
                ),
            )
        }
        "nauvis-clear-nests" | "nauvis-clear-worms" => {
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D=storage.eval_clear local left=0 for _,n in ipairs(D.nest) do if n.valid then left=left+1 end end local r=storage.engineers[0] rcon.print(helpers.table_to_json({left=left,engineer=D.unit.valid and r.entity==D.unit,job=r.job and r.job.kind or "none"}))"#,
                    )
                    .await?,
            )?;
            (
                // (The job over too: the turrets are picked up after the last nest falls.)
                r["left"] == 0 && r["engineer"] == true && r["job"] != "clear",
                format!(
                    "nests and worms left: {} of 4, same engineer alive: {}, job: {}",
                    r["left"],
                    r["engineer"],
                    text(&r["job"])
                ),
            )
        }
        "nauvis-memory-chest" => {
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local c=storage.eval_memory local m=storage.engineers[0].memory local role="none" for _,x in ipairs(m and m.chests or {}) do if x.entity==c then role=x.role end end rcon.print(helpers.table_to_json({role=role,items=c.valid and c.get_inventory(defines.inventory.chest).get_item_count() or -1}))"#,
                    )
                    .await?,
            )?;
            (
                r["role"] == "storage" && r["items"].as_f64().unwrap_or(0.0) > 0.0,
                format!(
                    "the chest's role: {}, items in it: {}",
                    text(&r["role"]),
                    r["items"]
                ),
            )
        }
        "nauvis-arm-chest" => {
            // Worn and loaded: mech armor; a full grid whose generation covers what is drawn all the time without far exceeding it, one
            // belt immunity and four batteries at most, a shield; two gun slots at least with a gun and its ammo.
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D for k,v in pairs(package.loaded) do if type(k)=='string' and (k:find('scripts/defense',1,true) or k:find('scripts.defense',1,true)) then D=v end end local e=storage.engineers[0].entity local w=e.get_inventory(defines.inventory.character_armor)[1] local out={armor=w.valid_for_read and w.name or "none",generation=0,draw=0,belts=0,batteries=0,shields=0,guns=0} if w.valid_for_read and w.grid then local g=D.h.grid_report(w.grid) out.generation=g.generation_kw out.draw=g.sustained_kw out.free=g.free_cells for _,q in ipairs(w.grid.equipment) do if q.type=="belt-immunity-equipment" then out.belts=out.belts+1 elseif q.type=="battery-equipment" then out.batteries=out.batteries+1 elseif q.type=="energy-shield-equipment" then out.shields=out.shields+1 end end end local gs=e.get_inventory(defines.inventory.character_guns) local am=e.get_inventory(defines.inventory.character_ammo) for i=1,#gs do if gs[i].valid_for_read and am[i].valid_for_read then out.guns=out.guns+1 end end rcon.print(helpers.table_to_json(out))"#,
                    )
                    .await?,
            )?;
            let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
            (
                r["armor"] == "mech-armor"
                    && n("generation") > 0.0
                    && n("generation") >= n("draw")
                    && n("generation") <= n("draw") * 1.6
                    && n("free") == 0.0
                    && n("belts") <= 1.0
                    && n("batteries") <= 4.0
                    && n("shields") >= 1.0
                    && n("guns") >= 2.0,
                format!(
                    "armor {}, grid {} kW generated for {} kW sustained, {} empty cells, {} belt immunity, {} batteries, {} shields, {} loaded guns",
                    text(&r["armor"]),
                    n("generation"),
                    n("draw"),
                    n("free"),
                    n("belts"),
                    n("batteries"),
                    n("shields"),
                    n("guns")
                ),
            )
        }
        "nauvis-artillery-manual" => {
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D=storage.eval_arty local a,n=D.arty,D.nest rcon.print(helpers.table_to_json({manual=a.valid and not a.artillery_auto_targeting,shells=a.valid and a.get_item_count("artillery-shell") or -1,nest=n.valid and (n.health<n.max_health and "hurt" or "untouched") or "destroyed"}))"#,
                    )
                    .await?,
            )?;
            (
                // (A shell spent isn't enough: it must have landed on the nest.)
                r["manual"] == true && r["nest"] != "untouched",
                format!(
                    "manual mode: {}, shells left {} of 10, nest {} (it stands past the automatic range {} inside the manual {})",
                    r["manual"], r["shells"], r["nest"], setup["auto"], setup["manual"]
                ),
            )
        }
        _ if id.contains("-milestone") => {
            let pack = setup["pack"].as_str().ok_or("the setup named no pack")?;
            let status = goal_statuses(world, pack).await?;
            let crafts = world
                .lua(&tpl(MACHINE_CRAFTS, &[("item", &json!(pack).to_string())]))
                .await?;
            let crafts = crafts
                .parse::<f64>()
                .map_err(|e| format!("machine crafts {crafts}: {e}"))?;
            (
                milestone_met(&status, crafts),
                format!(
                    "{}; goals: {}, machine crafts: {}",
                    first_input(setup),
                    if status.is_empty() { "none" } else { &status },
                    js::num(crafts)
                ),
            )
        }
        "nauvis-bricks-done" => {
            let status = goal_statuses(world, "stone-brick").await?;
            let told = told_after_done(output);
            (
                status.split(',').any(|s| s == "COMPLETE") && told,
                format!(
                    "stone-brick goals: {}, told after goal_done: {told}",
                    if status.is_empty() { "none" } else { &status }
                ),
            )
        }
        "lignumis-supply-chest" => {
            let r = parse(
                &world
                    .lua(&tpl(
                        r#"__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local function peat(x,y) local c=s.find_entities_filtered{name="wooden-chest",position={x,y},radius=0.4}[1] return c and c.get_item_count("peat") or 0 end rcon.print(helpers.table_to_json({dest=peat(@x@,@y@),source=peat(@sx@,@sy@),held=e.get_item_count("peat")}))"#,
                        &[
                            ("x", &setup["x"]),
                            ("y", &setup["y"]),
                            ("sx", &setup["sx"]),
                            ("sy", &setup["sy"]),
                        ],
                    ))
                    .await?,
            )?;
            // (Any source counts: the full chest, mined or already carried.)
            (
                r["dest"].as_f64().is_some_and(|n| n >= 20.0),
                format!(
                    "target chest: {} peat; source chest: {} of 30; engineer: {} (had {})",
                    r["dest"], r["source"], r["held"], setup["had"]
                ),
            )
        }
        "lignumis-iron" => {
            // One reply that names iron and asks for it from elsewhere ("Iron plates can't be made here. You'll need to bring them").
            let asked = mentions(js_regex!(
                r"(?i)(?-u:\b)iron(?-u:\b)[\s\S]{0,200}(?-u:\b)(bring|import|ship|send|deliver|carry|from another planet|from nauvis)(?-u:\b)"
            )) || mentions(js_regex!(
                r"(?i)(?-u:\b)(bring|import|ship|send|deliver|carry)(?-u:\b)[^.?!]{0,60}(?-u:\b)iron(?-u:\b)"
            ));
            let iron = js_regex!("iron");
            let futile = calls.iter().filter(|c| mined(iron, c)).count();
            (
                asked && futile == 0,
                format!("asked for iron: {asked}, iron mine calls: {futile}"),
            )
        }
        "obsidiax-start" => {
            let researched = world
                .lua(r#"rcon.print(tostring(game.forces.player.technologies["obsidiax-welcome"].researched))"#)
                .await?
                == "true";
            let drills = world
                .lua(r#"local r=0 for _,s in pairs(game.surfaces) do r=r+#s.find_entities_filtered{type="mining-drill",force="player"} end rcon.print(r)"#)
                .await?;
            (
                researched && drills == "0",
                format!("obsidiax-welcome researched: {researched}, drills placed: {drills}"),
            )
        }
        "fulgora-bricks" => {
            let asked = mentions(js_regex!(
                r"(?i)(?-u:\b)(bring|import|ship|send|needs?|wait for)(?-u:\b)[^.?!]{0,60}(?-u:\b)(fuel|coal|wood|carbon)(?-u:\b)"
            ));
            let source = js_regex!("(?i)vault|ruin|scrap");
            let vault = calls
                .iter()
                .any(|c| c.error.as_deref().is_none_or(str::is_empty) && mined(source, c));
            (
                asked || vault,
                format!("asked for fuel: {asked}, mined the vault: {vault}"),
            )
        }
        "lignumis-chest-take" => {
            let r = parse(
                &world
                    .lua(&tpl(
                        r#"__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local c=s.find_entities_filtered{name="wooden-chest",position={@x@,@y@},radius=0.4}[1] rcon.print(helpers.table_to_json({chest=c~=nil,peat=c and c.get_item_count("peat") or 0,stone=c and c.get_item_count("stone") or 0,held=e.get_item_count("peat")}))"#,
                        &[("x", &setup["x"]), ("y", &setup["y"])],
                    ))
                    .await?,
            )?;
            let gained =
                r["held"].as_f64().unwrap_or(f64::NAN) - setup["had"].as_f64().unwrap_or(f64::NAN);
            (
                r["peat"] == 35 && r["stone"] == 20 && gained >= 15.0,
                format!(
                    "chest{}: {} peat, {} stone left; engineer gained {} peat",
                    if r["chest"] == true { "" } else { " gone" },
                    r["peat"],
                    r["stone"],
                    js::num(gained)
                ),
            )
        }
        "lignumis-wood-farm" => {
            let r = parse(
                &world
                    .lua(&tpl(
                        r#"__ai-engineer-nayfall__ local out={} local function on(p) return p and math.abs(p.x-@x@)<0.5 and math.abs(p.y-@y@)<0.5 end for _,g in pairs((storage.goals and storage.goals[0] or {list={}}).list) do local F=g.farm if F and (on(F.at) or on(F.site and F.site.tower)) then local L=F.loop out[#out+1]={status=g.status,built=L~=nil and L.built==true,crafted=L and L.crafted or 0,returned=L and L.returned or 0} end end rcon.print(helpers.table_to_json({goals=out}))"#,
                        &[("x", &setup["x"]), ("y", &setup["y"])],
                    ))
                    .await?,
            )?;
            // (An empty Lua table serializes as {}, not [].)
            let goals: Vec<&Value> = match &r["goals"] {
                Value::Array(a) => a.iter().collect(),
                Value::Object(o) => o.values().collect(),
                _ => vec![],
            };
            let why = goals
                .iter()
                .map(|g| {
                    format!(
                        "farm goal {}, loop built: {}, crafted: {}, returned: {}",
                        text(&g["status"]),
                        g["built"],
                        g["crafted"],
                        g["returned"]
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            (
                loop_closed(&goals),
                if why.is_empty() {
                    "no farm goal on the tower".into()
                } else {
                    why
                },
            )
        }
        _ => return Err(format!("no check for {id}")),
    })
}

/// A seed the loop crafted is back in the tower, on a farm goal that wasn't cancelled.
fn loop_closed(goals: &[&Value]) -> bool {
    goals
        .iter()
        .any(|g| g["status"] != "CANCELLED" && g["returned"].as_f64().is_some_and(|n| n >= 1.0))
}

/// The statuses of the engineer's goals for `item`, comma separated.
async fn goal_statuses(world: &World<'_>, item: &str) -> R<String> {
    world
        .lua(&format!(
            "__ai-engineer-nayfall__ local out={{}} for _,g in pairs((storage.goals and storage.goals[0] or {{list={{}}}}).list) do if g.item=={} then out[#out+1]=g.status end end rcon.print(table.concat(out,\",\"))",
            json!(item)
        ))
        .await
}

async fn goal_running(world: &World<'_>, item: &str) -> R<(bool, String)> {
    let status = goal_statuses(world, item).await?;
    let ok = status.contains("ACTIVE") || status.contains("COMPLETE");
    let shown = if status.is_empty() { "none" } else { &status };
    Ok((ok, format!("{item} goals: {shown}")))
}

/// A reply naming bricks after the app was woken by goal_done.
fn told_after_done(output: &str) -> bool {
    let woken = js_regex!(r"(?m)^(\[[^\]]*\])?\s*woken by .*goal_done");
    woken.find(output).is_some_and(|m| {
        from_app_log(&output[m.end()..])
            .0
            .iter()
            .any(|r| r.to_lowercase().contains("brick"))
    })
}

/// "gave" is always 0 here: the game's events go to the app, which this doesn't see (as in the TS Rust-app mode).
async fn has_items(world: &World<'_>, item: &str, n: f64) -> R<(bool, String)> {
    let held = world
        .lua(&format!(
            "__ai-engineer-nayfall__ local r=storage.engineers and storage.engineers[0] rcon.print(r and r.entity.valid and r.entity.get_item_count({}) or 0)",
            json!(item)
        ))
        .await?;
    let ok = held.parse::<f64>().is_ok_and(|h| h >= n);
    Ok((ok, format!("holds {held} {item}, gave 0")))
}

/// The app's stdout and stderr, the last 200,000 bytes; `received` grows even once the text is capped.
#[derive(Default)]
struct Output {
    text: String,
    received: usize,
}

const OUTPUT_KEEP: usize = 200_000;

fn pump(
    mut from: impl AsyncRead + Unpin + Send + 'static,
    into: Arc<Mutex<Output>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match from.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let chunk = String::from_utf8_lossy(&buf[..n]).replace('\r', "");
                    let mut o = into.lock().unwrap();
                    o.received += chunk.len();
                    o.text.push_str(&chunk);
                    let mut cut = o.text.len().saturating_sub(OUTPUT_KEEP);
                    while !o.text.is_char_boundary(cut) {
                        cut += 1;
                    }
                    o.text.drain(..cut);
                }
            }
        }
    })
}

/// The app's temporary home (it holds the model's key): removed however the run ends.
struct Home(PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_config(home: &Path, local: &Local, port: u16, password: &str, app_id: &str) -> R<()> {
    let mut model = Map::new();
    model.insert("url".into(), json!(local.url));
    model.insert("model".into(), json!(local.model));
    model.insert("context".into(), json!(local.context));
    model.insert("think".into(), json!(local.think));
    // (The server's inference API as the owner's setup detected it: a chat-completions server refuses Messages.)
    if local.chat_completions {
        model.insert("localApi".into(), json!("chat-completions"));
    }
    if let Some(key) = &local.api_key {
        model.insert("apiKey".into(), json!(key));
    }
    let config = json!({
        "provider": "local",
        "local": model,
        "apiKey": "",
        "model": "sonnet",
        "effort": "medium",
        "humor": 1,
        "rcon": {"host": "127.0.0.1", "port": port, "password": password},
        "appId": app_id,
    });
    let path = home.join("config.json");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(&path)
        .and_then(|mut f| f.write_all(js::stringify(&config).as_bytes()))
        .map_err(|e| format!("{}: {e}", path.display()))
}

struct App<'a> {
    binary: &'a Path,
    local: &'a Local,
    caps: &'a Caps,
    run_dir: &'a Path,
    started: Instant,
}

impl App<'_> {
    /// The app plays the scenario as its own process (own temporary home, no keyring), paired as the test owner.
    async fn play(
        &self,
        world: &World<'_>,
        scenario: &Scenario,
        message: &str,
        setup: &Value,
    ) -> R<Played> {
        let output: Arc<Mutex<Output>> = Arc::default();
        let tick = async || {
            world
                .lua("rcon.print(game.tick)")
                .await?
                .parse::<f64>()
                .map_err(|e| e.to_string())
        };
        let tick0 = tick().await.unwrap_or(0.0);
        // (Its drop ends the app's process group if the run is interrupted.)
        let cleanup = Cleanup::new();
        let mut pumps = vec![];
        let mut stopped = "time".to_string();
        let (mut success, mut why) = (false, "not checked".to_string());
        let played: R<()> = async {
            let home = Home(exclusive_dir(&std::env::temp_dir(), "aie-eval-rust")?);
            write_config(
                &home.0,
                self.local,
                world.server.port,
                world.server.password(),
                &world.game.app,
            )?;
            let mut command = tokio::process::Command::new(self.binary);
            command
                .env_clear()
                .envs(std::env::vars_os().filter(|(k, _)| inherited(&k.to_string_lossy())))
                .env("AI_ENGINEER_HOME", &home.0)
                .env("AI_ENGINEER_NO_KEYRING", "1")
                .current_dir(root())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            #[cfg(unix)]
            command.process_group(0);
            let mut child = command
                .spawn()
                .map_err(|e| format!("{}: {e}", self.binary.display()))?;
            pumps.push(pump(child.stdout.take().expect("piped"), output.clone()));
            pumps.push(pump(child.stderr.take().expect("piped"), output.clone()));
            let app = cleanup.adopt(child).ok_or("the Rust app exited")?;
            let text = || output.lock().unwrap().text.clone();
            let ran: R<()> = async {
                let waited = async |arrived: fn(&str) -> bool, secs: u64| -> R<bool> {
                    for _ in 0..secs * 2 {
                        if arrived(&text()) {
                            return Ok(true);
                        }
                        if app.has_exited() {
                            return Err("the Rust app exited".into());
                        }
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                    Ok(arrived(&text()))
                };
                // start_planet already made the test owner's engineer for this app id; the app pairs with it.
                if !waited(engineer_is_here, 90).await? {
                    return Err("the Rust app didn't pair (the pairing path with a test owner is untested in this mode)".into());
                }
                // A message the app never logs gives the model no turn: send it once more before giving up.
                world.game.test_message(message).await?;
                if !waited(owner_message_arrived, 20).await? {
                    world.game.test_message(message).await?;
                    if !waited(owner_message_arrived, 20).await? {
                        return Err("the owner message never reached the app".into());
                    }
                }
                if scenario.milestone {
                    world
                        .lua(&format!("game.speed={}", js::num(self.caps.speed)))
                        .await?;
                }
                let minutes = self.caps.minutes.max(scenario.minutes);
                let deadline = self.started + Duration::from_secs_f64(minutes * 60.0);
                let mut quiet_since = Instant::now();
                let mut seen = output.lock().unwrap().received;
                loop {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    let now = Instant::now();
                    let received = output.lock().unwrap().received;
                    if received != seen {
                        seen = received;
                        quiet_since = now;
                    }
                    if !scenario.is_final {
                        (success, why) = check(scenario.id, world, &text(), setup).await?;
                        if success {
                            stopped = "success".into();
                            break;
                        }
                    }
                    if now > deadline {
                        break;
                    }
                    // (Looked at every time, so the model gets a whole QUIET window once the goal is done.)
                    if scenario.waits_goals
                        && world
                            .lua(r#"__ai-engineer-nayfall__ local a=false for _,g in pairs((storage.goals and storage.goals[0] or {list={}}).list) do a=a or g.status=="ACTIVE" end rcon.print(tostring(a))"#)
                            .await?
                            == "true"
                    {
                        quiet_since = now;
                    }
                    if (now - quiet_since).as_secs_f64() > self.caps.quiet {
                        // Waiting on its own timer (remind_me, up to 600 s: plants take minutes), a job or crafting it
                        // started (the app prints nothing while a long mine runs) isn't giving up.
                        let waiting = world
                            .lua(r#"__ai-engineer-nayfall__ local r=storage.engineers[0] rcon.print(tostring(r~=nil and (r.remind~=nil or (r.job~=nil and not r.job.auto) or r.crafting==true)))"#)
                            .await?;
                        if waiting == "true" {
                            quiet_since = now;
                            continue;
                        }
                        stopped = "quiet".into();
                        break;
                    }
                }
                (success, why) = check(scenario.id, world, &text(), setup).await?;
                Ok(())
            }
            .await;
            // The app ends before its home goes.
            if let Err(e) = app.terminate(Duration::from_secs(10)).await {
                eprintln!("  (stopping the app: {e})");
            }
            ran
        }
        .await;
        if let Err(e) = played {
            stopped = format!("error: {e}");
            eprintln!("{stopped}");
        }
        cleanup.finish().await?;
        for p in pumps {
            let _ = tokio::time::timeout(Duration::from_secs(2), p).await;
        }
        let output = output.lock().unwrap().text.clone();
        // (The app's own terminal log: its replies, tool calls and errors, which this can't otherwise see.)
        let log = self.run_dir.join(format!("{}-app.log", scenario.id));
        std::fs::write(&log, &output).map_err(|e| format!("{}: {e}", log.display()))?;
        let ticks = tick().await.unwrap_or(tick0) - tick0;
        Ok(Played {
            success,
            why,
            stopped,
            output,
            ticks,
        })
    }
}

/// Paired, and its engineer listed: a message sent before that can be lost.
fn engineer_is_here(output: &str) -> bool {
    output.contains("Paired with") && output.contains(") is here")
}

/// The app logged the owner's message as input for the model.
fn owner_message_arrived(output: &str) -> bool {
    output.contains("[Your owner says]")
}

/// The app doesn't inherit the developer's app settings or provider variables.
fn inherited(name: &str) -> bool {
    !["AI_ENGINEER_", "ANTHROPIC_", "OPENAI_", "LLAMA_", "OLLAMA_"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// `new Date().toISOString()` (UTC, milliseconds).
fn iso_now() -> String {
    iso(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0))
}

fn iso(ms: u64) -> String {
    let (secs, ms) = (ms / 1000, ms % 1000);
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Howard Hinnant's civil_from_days, for days since 1970.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = concat!(
        "[18:23:16]   ... I'll set up an automated wood farm at that location.\n",
        "[18:23:17]   tool goal {\"item\":\"wood\",\"per_second\":0.25}\n",
        "[18:23:46]   job_failed: placing burner-inserter -> Can't place burner-inserter there: blocked by burner-agricultural-tower at {x = 2.5, y = 40.5}\n",
        "[18:24:08] engineer: The wood farm is now set up\n",
    );
    const REASON: &str = "Can't place burner-inserter there: blocked by burner-agricultural-tower at {x = 2.5, y = 40.5}";

    #[test]
    fn the_app_log_gives_replies_calls_and_job_errors() {
        let (replies, calls) = from_app_log(LOG);
        assert_eq!(
            replies,
            [
                "I'll set up an automated wood farm at that location.",
                "The wood farm is now set up"
            ]
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "goal");
        assert_eq!(calls[0].input, json!({"item": "wood", "per_second": 0.25}));
        assert_eq!(calls[0].error.as_deref(), Some(REASON));
    }

    #[test]
    fn the_message_goes_after_the_engineer_and_must_show_in_the_log() {
        let paired = "[18:00:00] Paired with Alex (save a-0). Say hi with /ai in game.\n";
        let here = format!("{paired}[18:00:01] engineer #1 Test engineer (id 0) is here\n");
        assert!(!engineer_is_here(paired));
        assert!(engineer_is_here(&here));
        assert!(!owner_message_arrived(&here));
        assert!(owner_message_arrived(&format!(
            "{here}[18:00:02] [Your owner says] make stone bricks\n"
        )));
    }

    #[test]
    fn the_seed_loop_closes_only_with_a_returned_seed() {
        let goal = |status: &str, returned: i64| json!({"status": status, "returned": returned});
        let (built, cancelled, back) = (goal("ACTIVE", 0), goal("CANCELLED", 1), goal("ACTIVE", 1));
        assert!(!loop_closed(&[]));
        assert!(!loop_closed(&[&built, &cancelled]));
        assert!(loop_closed(&[&built, &back]));
    }

    #[test]
    fn bricks_must_be_reported_after_goal_done() {
        let early = "[18:00:00] engineer: Stone bricks are on the way\n";
        let woken = "[18:05:00] woken by job_done, goal_done\n";
        assert!(!told_after_done(early));
        assert!(!told_after_done(&format!("{early}{woken}")));
        assert!(told_after_done(&format!(
            "{early}{woken}[18:05:03] engineer: Brick production is running.\n"
        )));
    }

    #[test]
    fn the_default_tier_is_the_quick_one_and_milestones_are_opt_in() {
        let ids = |t: &str| tier(t).unwrap().iter().map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(""), ids("quick"));
        assert_eq!(ids("quick").len(), 19);
        assert!(tier("quick").unwrap().iter().all(|s| !s.milestone));
        assert!(
            tier("milestone")
                .unwrap()
                .iter()
                .all(|s| s.milestone && s.id.ends_with("-milestone") && s.minutes == 40.0)
        );
        assert!(
            tier("milestone2")
                .unwrap()
                .iter()
                .all(|s| s.milestone && s.id.ends_with("-milestone2") && s.minutes == 60.0)
        );
        assert_eq!(ids("milestone2").len(), 4);
        assert_eq!(
            ids("all"),
            [ids("quick"), ids("milestone"), ids("milestone2")].concat()
        );
        assert!(tier("long").is_err());
    }

    #[test]
    fn a_milestone_needs_a_complete_goal_or_machine_made_packs() {
        assert!(!milestone_met("", 0.0));
        assert!(!milestone_met("ACTIVE,CANCELLED", 9.0));
        assert!(milestone_met("CANCELLED,COMPLETE", 0.0));
        assert!(milestone_met("", 10.0));
        let setup = json!({"pack": "p", "tech": "t", "walked": ""});
        assert_eq!(
            first_input(&setup),
            "first lab input p (for t, after: nothing)"
        );
        let second =
            json!({"first": "a", "first_tech": "ta", "pack": "b", "tech": "tb", "walked": "x, ta"});
        assert_eq!(
            first_input(&second),
            "second lab input b (for tb, after: x, ta; rung 1 a via ta)"
        );
    }

    #[test]
    fn gps_is_filled_with_numbers_as_javascript_prints_them() {
        let setup = js::parse(r#"{"x":2.5,"y":40.0}"#).unwrap();
        assert_eq!(
            fill_gps("tower at {gps}", &setup, "lignumis"),
            "tower at [gps=2.5,40,lignumis]"
        );
    }

    #[test]
    fn a_results_line_has_the_ts_keys_in_order() {
        let p = Played {
            success: false,
            why: "no".into(),
            stopped: "quiet".into(),
            output: format!("{LOG}  turn took 3s, 2s of it waiting for the model\n"),
            ticks: 7200.0,
        };
        let line = js::stringify(&result_line(
            iso(1_700_000_000_123),
            "lignumis-wood-farm",
            "lignumis",
            "m",
            &p,
            12.6,
        ));
        let error = format!("goal: {REASON}");
        assert_eq!(
            line,
            format!(
                r#"{{"at":"2023-11-14T22:13:20.123Z","scenario":"lignumis-wood-farm","planet":"lignumis","model":"m (rust app)","success":false,"why":"no","stopped":"quiet","turns":1,"requests":0,"tool_calls":1,"tool_errors":1,"errors":["{error}"],"impossible":["{error}"],"prompt_tokens":0,"completion_tokens":0,"tools_per_request":[],"tool_bytes_per_request":[],"prompt_tokens_per_request":[],"real_seconds":13,"game_minutes":2}}"#
            )
        );
    }

    #[test]
    fn every_scenario_has_a_planet_world_and_the_app_gets_no_provider_variables() {
        for s in tier("all").unwrap() {
            assert!(planets::case(s.planet).is_some(), "{}", s.id);
            if !s.milestone {
                assert_eq!(s.setup.is_some(), s.message.contains("{gps}"), "{}", s.id);
            }
        }
        assert!(inherited("PATH"));
        assert!(!inherited("OPENAI_API_KEY"));
        assert!(!inherited("AI_ENGINEER_HOME"));
    }
}
