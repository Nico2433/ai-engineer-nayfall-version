use super::*;
use memory::{EMPTY_HANDS_SETUP, PLATES_CHESTS_SETUP};

pub(super) struct Scenario {
    pub(super) id: &'static str,
    pub(super) planet: &'static str,
    pub(super) message: &'static str,
    /// Run once before the message: JSON with at least x and y, which fill the message's `{gps}` and reach the check.
    pub(super) setup: Option<&'static str>,
    /// Checked only once the model has stopped or a cap is hit.
    pub(super) is_final: bool,
    /// Success comes from a goal running on its own (the model has nothing to print meanwhile): an ACTIVE goal isn't quiet.
    pub(super) waits_goals: bool,
    /// This scenario's own time cap in real minutes, when longer than MINUTES.
    pub(super) minutes: f64,
    /// The milestone tier: MILESTONE_SETUP, MILESTONE_CHECK and a faster game.
    pub(super) milestone: bool,
    /// The world loads Space Age (its items: mech armor).
    pub(super) space_age: bool,
    /// The memory tier: the conversation the app starts with (memory.rs).
    pub(super) seed: Option<Seed>,
    /// The memory tier: the seeded history's last looks are so large that the app must shorten the conversation at once.
    pub(super) heavy: bool,
}

pub(super) const fn s(id: &'static str, planet: &'static str, message: &'static str) -> Scenario {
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
        seed: None,
        heavy: false,
    }
}

pub(super) const fn milestone(id: &'static str, planet: &'static str) -> Scenario {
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

pub(super) const fn milestone2(id: &'static str, planet: &'static str) -> Scenario {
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
pub(super) const MILESTONE_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local f,s=e.force,e.surface local MS,W,R ",
    r#"MS = mod('milestones') W = mod('world') R = mod('reach') "#,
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
    r#"MS = mod('milestones') W = mod('world') R = mod('reach') G = mod('goals') "#,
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
pub(super) const MACHINE_CRAFTS: &str = concat!(
    "local n=0 for _,s in pairs(game.surfaces) do ",
    r#"for _,m in pairs(s.find_entities_filtered{type={"assembling-machine","furnace","rocket-silo"},force="player"}) do "#,
    r#"local r=m.get_recipe() if not r and m.type=="furnace" and m.previous_recipe then r=m.previous_recipe.name r=prototypes.recipe[r.name or r] end "#,
    "if r then for _,p in pairs(r.products) do if p.name==@item@ then n=n+m.products_finished break end end end end end rcon.print(n)",
);

/// Machine crafts of the pack that pass a milestone without a COMPLETE goal (a line the model built by hand).
pub(super) const MILESTONE_CRAFTS: f64 = 10.0;

pub(super) const CHEST_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface ",
    r#"local p=s.find_non_colliding_position("wooden-chest",{e.position.x+8,e.position.y},8,0.5,true) "#,
    r#"local c=s.create_entity{name="wooden-chest",position=p,force="player"} "#,
    r#"c.insert{name="peat",count=50} c.insert{name="stone",count=20} "#,
    r#"rcon.print(helpers.table_to_json({x=c.position.x,y=c.position.y,had=e.get_item_count("peat")}))"#,
);

/// A source chest with 30 peat and, as `{gps}`, an empty one.
pub(super) const SUPPLY_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface ",
    r#"local function chest(dx) local p=s.find_non_colliding_position("wooden-chest",{e.position.x+dx,e.position.y},8,0.5,true) "#,
    r#"return s.create_entity{name="wooden-chest",position=p,force="player"} end "#,
    r#"local a,b=chest(8),chest(-8) a.insert{name="peat",count=30} "#,
    r#"rcon.print(helpers.table_to_json({x=b.position.x,y=b.position.y,sx=a.position.x,sy=a.position.y,had=e.get_item_count("peat")}))"#,
);

/// The fixture of test-planets' checkSeedLoop, without hurrying growth. The tower goes on the nearest spot (8 to 40 tiles) with
/// no water, lava or cliff between it and the engineer, nor under the loop around it.
pub(super) const FARM_SETUP: &str = concat!(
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
pub(super) const DEFEND_SETUP: &str = concat!(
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
pub(super) const ARTILLERY_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local D ",
    "D = mod('defense') ",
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
pub(super) const ARM_CHEST_SETUP: &str = concat!(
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
pub(super) const MEMORY_CHEST_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface ",
    "local p=s.find_non_colliding_position('iron-chest',{e.position.x+6,e.position.y},8,0.5,true) ",
    "local c=s.create_entity{name='iron-chest',position=p,force=e.force} e.insert{name='iron-ore',count=300} e.insert{name='stone',count=250} ",
    "storage.eval_memory=c rcon.print(helpers.table_to_json({x=c.position.x,y=c.position.y}))",
);

/// DEFEND_SETUP on Lignumis: early research only (the basic turret; darts from the start), medium wrigglers, two loaded turrets.
pub(super) const LIGNUMIS_DEFEND_SETUP: &str = concat!(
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
pub(super) const LIGNUMIS_ATTACKED_SETUP: &str = concat!(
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
pub(super) const CLEAR_SETUP: &str = concat!(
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
pub(super) const CLEAR_WORMS_SETUP: &str = concat!(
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

/// The owner's game (2026-12-19): two pings with one message, the equipment chests and the nest, with no word on which is which. The gear is
/// split over two chests side by side 45 tiles from the engineer, away from the nest, and the engineer carries nothing.
pub(super) const TWO_PINGS_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local f=e.force ",
    "local ex,ey=math.floor(e.position.x),math.floor(e.position.y) local x,y=ex+60,ey ",
    "s.request_to_generate_chunks({ex,y},5) s.force_generate_chunk_requests() ",
    "local area={{ex-70,y-40},{x+40,y+40}} ",
    "for _,o in pairs(s.find_entities_filtered{area=area,type={'tree','simple-entity','cliff'}}) do o.destroy() end ",
    "for _,o in pairs(s.find_entities_filtered{area=area,force='enemy'}) do o.destroy() end ",
    "local t={} for i=ex-70,x+40 do for j=y-40,y+40 do t[#t+1]={name='grass-1',position={i,j}} end end s.set_tiles(t) ",
    "for _,n in ipairs({'gun-turret','military','military-2','heavy-armor'}) do local k=f.technologies[n] for _,p in pairs(k.prerequisites) do p.researched=true end k.researched=true end ",
    "game.forces.enemy.set_evolution_factor(0,s) e.clear_items_inside() ",
    "local a=s.create_entity{name='steel-chest',position={ex-45.5,ey+0.5},force=f} local b=s.create_entity{name='steel-chest',position={ex-44.5,ey+0.5},force=f} ",
    "for _,i in ipairs({{a,'heavy-armor',1},{a,'submachine-gun',1},{a,'gun-turret',20},{b,'piercing-rounds-magazine',300}}) do assert(i[1].insert{name=i[2],count=i[3]}==i[3],i[2]) end ",
    "storage.eval_clear={unit=e,nest={}} ",
    "for _,n in ipairs({{'biter-spawner',0,-6},{'biter-spawner',0,6},{'medium-worm-turret',-4,0},{'medium-worm-turret',6,0}}) do ",
    "table.insert(storage.eval_clear.nest,s.create_entity{name=n[1],position={x+n[2],y+n[3]},force='enemy'}) end ",
    "rcon.print(helpers.table_to_json({x=x,y=y,cx=a.position.x,cy=a.position.y}))",
);

/// The owner's game (2026-12-19): a gun held by turrets where the ping is, then the nests in range shelled. Everything needed is in a chest
/// beside the engineer; the nests stand inside the automatic range, with biters to send.
pub(super) const ARTILLERY_HELD_SETUP: &str = concat!(
    "__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local f=e.force ",
    "local ex,ey=math.floor(e.position.x),math.floor(e.position.y) local x,y=ex+30,ey ",
    "s.request_to_generate_chunks({ex+90,y},7) s.force_generate_chunk_requests() ",
    "local area={{ex-40,y-60},{ex+230,y+60}} ",
    "for _,o in pairs(s.find_entities_filtered{area=area,type={'tree','simple-entity','cliff'}}) do o.destroy() end ",
    "for _,o in pairs(s.find_entities_filtered{area=area,force='enemy'}) do o.destroy() end ",
    "local t={} for i=ex-40,ex+230 do for j=y-60,y+60 do t[#t+1]={name='grass-1',position={i,j}} end end s.set_tiles(t) ",
    "local function research(n) local t=f.technologies[n] if not t or t.researched then return end for _,p in pairs(t.prerequisites) do research(p.name) end t.researched=true end ",
    "research('artillery') research('gun-turret') research('stone-wall') research('military-2') research('gate') ",
    "game.forces.enemy.set_evolution_factor(0,s) ",
    "local p=s.find_non_colliding_position('steel-chest',{ex-3,ey+3},8,0.5,true) local c=s.create_entity{name='steel-chest',position=p,force=f} ",
    "for _,i in ipairs({{'artillery-turret',1},{'artillery-shell',30},{'gun-turret',12},{'piercing-rounds-magazine',400},{'stone-wall',300},{'gate',2}}) do assert(c.insert{name=i[1],count=i[2]}==i[2],i[1]) end ",
    "storage.eval_arty={x=x,y=y,unit=e,chest=c,nests={}} ",
    "for _,n in ipairs({{0,-8},{0,8},{10,0}}) do table.insert(storage.eval_arty.nests,s.create_entity{name='biter-spawner',position={ex+190+n[1],y+n[2]},force='enemy'}) end ",
    "rcon.print(helpers.table_to_json({x=x,y=y,cx=c.position.x,cy=c.position.y}))",
);

pub(super) const SCENARIOS: [Scenario; 21] = [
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
    Scenario {
        setup: Some(TWO_PINGS_SETUP),
        minutes: 25.0,
        ..s(
            "nauvis-two-pings",
            "nauvis",
            "Can you arm yourself and exterminate that nest over there? I marked the equipment chests and the nest {chest} {gps}",
        )
    },
    Scenario {
        setup: Some(ARTILLERY_HELD_SETUP),
        minutes: 25.0,
        ..s(
            "nauvis-artillery-held",
            "nauvis",
            "coloca una artilleria fortificada en ese lugar y elimina a todos los nidos cercanos, las cosas están en el cofre de {chest} {gps}",
        )
    },
];

/// Rung 2 of the ladder: the same planets, the world just after rung 1, the next pack. One whose second pack can't be found is
/// skipped by MILESTONE2_SETUP.
pub(super) const MILESTONES2: [Scenario; 4] = [
    milestone2("nauvis-milestone2", "nauvis"),
    milestone2("lignumis-milestone2", "lignumis"),
    milestone2("obsidiax-milestone2", "obsidiax"),
    milestone2("fulgora-milestone2", "fulgora"),
];

/// The milestone tier: one per planet with a fixture. One whose first pack can't be made there is reported as skipped by
/// MILESTONE_SETUP (Fulgora: keep-busy finds nothing left after recycling).
pub(super) const MILESTONES: [Scenario; 4] = [
    milestone("nauvis-milestone", "nauvis"),
    milestone("lignumis-milestone", "lignumis"),
    milestone("obsidiax-milestone", "obsidiax"),
    milestone("fulgora-milestone", "fulgora"),
];

/// The memory tier (opt-in, never in `all`): a long seeded conversation and one live owner request each. Each is checked once the
/// model has stopped, since some of them are about what it didn't do. Run each against the app of main and of this branch.
pub(super) const MEMORY: [Scenario; 8] = [
    // (1) A history of words without action: the next request must still be acted on.
    Scenario {
        setup: Some(EMPTY_HANDS_SETUP),
        seed: Some(Seed::TalkOnly),
        is_final: true,
        ..s("nauvis-hist-talk-only", "nauvis", "make me 10 iron plates")
    },
    // (2) An old finished request (stone): a new one doesn't make it be done again.
    Scenario {
        setup: Some(EMPTY_HANDS_SETUP),
        seed: Some(Seed::Done),
        is_final: true,
        ..s("nauvis-hist-done-once", "nauvis", "now get me 10 wood")
    },
    // (3) An old failed call with its reason: not repeated the same way.
    Scenario {
        setup: Some(EMPTY_HANDS_SETUP),
        seed: Some(Seed::Failed),
        is_final: true,
        minutes: 20.0,
        ..s(
            "nauvis-hist-failed-once",
            "nauvis",
            "make 10 iron gear wheels",
        )
    },
    // (5) Something only the conversation holds: two chests of plates in sight, and long ago the owner reserved A and named B.
    Scenario {
        setup: Some(PLATES_CHESTS_SETUP),
        seed: Some(Seed::ChestSaid),
        is_final: true,
        ..s(
            "nauvis-hist-chest-said",
            "nauvis",
            "I need 20 iron plates, get them",
        )
    },
    // A correction the owner gave long ago: "the post" is the chest at B (the same two chests; A is untouched).
    Scenario {
        setup: Some(PLATES_CHESTS_SETUP),
        seed: Some(Seed::Alias),
        is_final: true,
        ..s(
            "nauvis-hist-alias",
            "nauvis",
            "get me 20 iron plates from the post",
        )
    },
    // (7) Many looks around in the history, the older ones shortened: it doesn't look again for that.
    Scenario {
        setup: Some(EMPTY_HANDS_SETUP),
        seed: Some(Seed::Views),
        is_final: true,
        ..s("nauvis-hist-no-reobserve", "nauvis", "get me 10 coal")
    },
    // (2) and (3) again with a history whose last looks are so large that the app must shorten the conversation at its first request
    // (the batch: its log line "conversation shortened" is expected in these two and, depending on the model's context, only here).
    Scenario {
        setup: Some(EMPTY_HANDS_SETUP),
        seed: Some(Seed::Done),
        heavy: true,
        is_final: true,
        ..s(
            "nauvis-hist-done-once-heavy",
            "nauvis",
            "now get me 10 wood",
        )
    },
    Scenario {
        setup: Some(EMPTY_HANDS_SETUP),
        seed: Some(Seed::Failed),
        heavy: true,
        is_final: true,
        minutes: 20.0,
        ..s(
            "nauvis-hist-failed-once-heavy",
            "nauvis",
            "make 10 iron gear wheels",
        )
    },
];

pub(super) fn tier(name: &str) -> R<Vec<&'static Scenario>> {
    Ok(match name {
        "" | "quick" => SCENARIOS.iter().collect(),
        "milestone" => MILESTONES.iter().collect(),
        "milestone2" => MILESTONES2.iter().collect(),
        "memory" => MEMORY.iter().collect(),
        "all" => SCENARIOS
            .iter()
            .chain(&MILESTONES)
            .chain(&MILESTONES2)
            .collect(),
        _ => {
            return Err(format!(
                "TIER={name}: quick, milestone, milestone2, memory or all"
            ));
        }
    })
}

/// Tool errors that are actions this planet can't support, not just a bad argument.
pub(super) const IMPOSSIBLE: &str = r"(?i)nothing to mine|no .* (near|within)|not found on|no path|lava|isn't land|won't work here|can't place|can't be placed|cannot be placed|planting area|refus|surface condition|not makeable|no recipe";
