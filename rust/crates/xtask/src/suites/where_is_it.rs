//! Where is it: one item in each place it can be, asked for by each part that looks for items. One table, one scene a cell: a clean
//! field, the item put in the place, the asker's order, and what was held, made, left in the place and said once it is over.
//! Each cell's answer is one word (`word`), and a rule says which word is right for the place (`right`). `where_is_it.txt` holds the
//! faults known today, a line each (asker, place, word). The suite fails when a cell that isn't there is a fault (it got worse), when a
//! fault has another word, and when a cell that is there is right: a mended cell's line is taken out by hand, in the same change.
//! WHO=<askers> and WHERE=<places>, each by semicolon (places have commas), narrow it: `WHO=give` is the table's one column that asks
//! everything rightly, half a minute. The row of another quality is played with TEST_SPACE_AGE=1, and that run plays nothing else.
//! Every cell is a line of the log, tab separated: `cell`, asker, item, place, may, word, had, left, held, ticks, x, pack, said, ends,
//! did, job, status, queued, res.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::{space_age, wait_ticks};
use crate::{R, case, check};
use serde_json::Value;

const BASE: &str = concat!(
    "local s=game.surfaces[1] s.peaceful_mode=true s.request_to_generate_chunks({150,0},12) s.force_generate_chunk_requests() ",
    "for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{340,60}}}) do if e.type~='character' then e.destroy() end end ",
    // (Nothing to dig anywhere: what isn't in a place can't be had.)
    "for _,e in pairs(s.find_entities_filtered{type='resource'}) do e.destroy() end ",
    "local t={} for x=-60,340 do for y=-60,60 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "local f=game.forces.player for _,n in ipairs({'automation','electronics','logistics','steam-power','military','automobilism','railway'}) do local q=f.technologies[n] ",
    "for _,p in pairs(q.prerequisites) do p.researched=true end q.researched=true end f.chart(s,{{-60,-60},{340,60}}) ",
    "rcon.print('ok')",
);

const PRE: &str = concat!(
    "__ai-engineer-nayfall__ local s,f=game.surfaces[1],game.forces.player local rec,Z,Mate=storage.engineers[0],storage.engineers[2],storage.engineers[3] local e=rec.entity ",
    "local B,J,M,S,TL=mod('base_supply'),mod('jobs'),mod('memory'),mod('supply'),mod('tools') ",
    "local function put(name,x,y,dir) local b=s.create_entity{name=name,position={x,y},direction=dir,force=f} assert(b,name) return b end ",
    "local function own(r,m) r.built[m.unit_number]=m return m end ",
    "local function chest(x,y,item,n,q) local c=put('steel-chest',x,y) if n then c.insert{name=item,count=n,quality=q} end return c end ",
    "local function ping(x,y) storage.request_points[0]={{x=x,y=y,surface=s.name,tick=game.tick,by='message',index=rec.owner}} rec.given_view=nil end ",
    "local function tool(name,args) local ok,r=pcall(TL.run,0,name,args) if ok then RES=helpers.table_to_json(r) SAID='' else RES='' SAID=(type(r)=='table' and r.message or tostring(r)) end end ",
    "local function has(m) return function() return m.valid and m.get_item_count(IT) or -1 end end ",
    "local function recipe() return prototypes.recipe[IT] end ",
    "local function machine(o,n) local r=recipe() if not r then NA=true return nil end local smelt=IT=='iron-plate' local m=smelt and put('stone-furnace',12,0) or put('assembling-machine-1',12.5,0.5) if o then own(rec,m) end ",
    "if not smelt then m.set_recipe(IT) end if n then m.get_output_inventory().insert{name=IT,count=n} end SRC=function() return m.valid and m.get_output_inventory().get_item_count(IT) or -1 end return m,smelt end ",
    // (A machine at work on it with nothing ready when the order comes: its output is emptied in the order's own tick.)
    "local function making(o) local m,smelt=machine(o) if not m then return end local r=recipe() if smelt then m.insert{name='coal',count=20} else put('small-electric-pole',12.5,2.5) put('electric-energy-interface',15,4) end ",
    "for _,i in ipairs(r.ingredients) do m.insert{name=i.name,count=i.amount*40} end LATE=function() m.get_output_inventory().clear() end end ",
    "local function fed(x,y) put('transport-belt',x-2,y) put('burner-inserter',x-1,y,defines.direction.west) end ",
    "local function parts() local A=mod('autopilot') local ok,a,why=pcall(A.nested,rec,function() return A.H.get_items(rec,A.survey(rec),{{IT,5}},'test') end) ",
    "if not ok then T.over,SAID=true,'error: '..tostring(type(a)=='table' and a.message or a) return end ",
    "if not a then T.over,SAID=true,tostring(why) return end T.rounds=(T.rounds or 0)+1 T.did=(T.did or '')..tostring(a.describe)..'; ' ",
    "if T.rounds>8 then T.over,SAID=true,'still asking after 8 rounds: '..T.did return end ",
    "local ok2,err=pcall(J.start,rec,a.kind,a.args) if not ok2 then T.over,SAID=true,'start failed: '..tostring(type(err)=='table' and err.message or err) end end ",
);

const QUALITY: &str = "own chest, other quality";

const CLEAN: &str = concat!(
    "for _,r in ipairs({rec,Z,Mate}) do pcall(J.cancel,r) end ",
    "for _,x in pairs(s.find_entities_filtered{area={{-60,-60},{340,60}}}) do if x.type~='character' then x.destroy() end end ",
    "for _,r in ipairs({rec,Z,Mate}) do r.built={} for _,k in ipairs({'built_index','built_info','memory','job','crafts','starter','held_order','given_view','own_view','auto','shown','marked'}) do r[k]=nil end ",
    "r.entity.clear_items_inside() if r.entity.crafting_queue_size>0 then r.entity.cancel_crafting{index=1,count=1000000} r.entity.clear_items_inside() end end ",
    "storage.base_supply=nil storage.pads=nil storage.standing=nil storage.keep_busy={} storage.goals={} storage.drill_fed=nil storage.sources_seen=nil storage.events={} storage.pings=nil storage.request_points={} storage.find_index=nil ",
    "SAID='' RES='' NA=nil LATE=nil T={} SRC=function() return 0 end DONE=function() return false end ",
    "for _,r in ipairs({rec,Z,Mate}) do r.defense={kit_on=false} end e.teleport({0,0}) Z.entity.teleport({3,20}) Mate.entity.teleport({2,3}) ",
);

/// A place: its name, whether the engineer may take from it ("yes", "no", "wait": it comes by itself), "Take from the force's production",
/// and the Lua that puts `N` of `IT` there and sets `SRC` (what is left there).
const PLACES: &[(&str, &str, bool, &str)] = &[
    ("nowhere", "none", false, ""),
    ("pack", "yes", false, "e.insert{name=IT,count=N}"),
    (
        "hand queue",
        "wait",
        false,
        "local r=recipe() if not r or not mod('handcraft').can(e,IT) then NA=true else LATE=function() local k=math.ceil(N/r.products[1].amount) for _,i in ipairs(r.ingredients) do e.insert{name=i.name,count=i.amount*k} end tool('craft',{recipe=IT,count=k}) T.queued=SAID..RES SAID='' RES='' end end",
    ),
    (
        "ground",
        "yes",
        false,
        "s.spill_item_stack{position={12,0},stack={name=IT,count=N},force=f} SRC=function() local n=0 for _,x in pairs(s.find_entities_filtered{type='item-entity',position={12,0},radius=8}) do if x.stack.name==IT then n=n+x.stack.count end end return n end",
    ),
    (
        "own belt",
        "yes",
        false,
        "local bs={} for x=10,15 do bs[#bs+1]=own(rec,put('transport-belt',x+0.5,0.5,defines.direction.east)) end local n=0 for _,b in ipairs(bs) do for l=1,2 do local line=b.get_transport_line(l) for _=1,4 do if n<N and line.insert_at_back({name=IT,count=1}) then n=n+1 end end end end SRC=function() local c=0 for _,b in ipairs(bs) do if b.valid then c=c+b.get_item_count(IT) end end return c end",
    ),
    (
        "own chest near",
        "yes",
        false,
        "SRC=has(own(rec,chest(12.5,0.5,IT,N)))",
    ),
    (
        "own chest 80 off",
        "yes",
        false,
        "SRC=has(own(rec,chest(80.5,0.5,IT,N)))",
    ),
    (
        "own chest 300 off",
        "yes",
        false,
        "SRC=has(own(rec,chest(300.5,0.5,IT,N)))",
    ),
    // (The order: what is held before a chest, a near chest before a far one. SRC: what the one that must stay untouched lost.)
    (
        "pack, and own chest near",
        "pack",
        false,
        "e.insert{name=IT,count=N} SRC=has(own(rec,chest(12.5,0.5,IT,N)))",
    ),
    (
        "own chest near, and one 300 off",
        "near",
        false,
        "own(rec,chest(12.5,0.5,IT,N)) SRC=has(own(rec,chest(300.5,0.5,IT,N)))",
    ),
    ("own machine, output ready", "yes", false, "machine(true,N)"),
    ("own machine, making it", "wait", false, "making(true)"),
    (
        "own machine, stopped with 2",
        "yes",
        false,
        "machine(true,2)",
    ),
    (
        "chest given to build from",
        "yes",
        false,
        "local c=chest(12.5,0.5,IT,N) M.designate(rec,c,'build') SRC=has(c)",
    ),
    (
        "chest pinged",
        "yes",
        false,
        "local c=chest(12.5,0.5,IT,N) ping(12.5,0.5) SRC=has(c)",
    ),
    (
        "chest in a remembered place",
        "yes",
        false,
        "local c=chest(12.5,0.5,IT,N) M.set_place(rec,'depot',{x=12.5,y=0.5},s.name,rec.owner,6) SRC=has(c)",
    ),
    (
        "player's chest, nothing said",
        "no",
        false,
        "SRC=has(chest(12.5,0.5,IT,N))",
    ),
    (
        "player's chest, production on",
        "no",
        true,
        "SRC=has(chest(12.5,0.5,IT,N))",
    ),
    (
        "fed chest, production off",
        "no",
        false,
        "fed(12.5,0.5) SRC=has(chest(12.5,0.5,IT,N))",
    ),
    (
        "fed chest, production on",
        "yes",
        true,
        "fed(12.5,0.5) SRC=has(chest(12.5,0.5,IT,N))",
    ),
    (
        "player's machine, production off",
        "no",
        false,
        "machine(false,N)",
    ),
    (
        "player's machine, production on",
        "yes",
        true,
        "machine(false,N)",
    ),
    (
        "landing pad, production off",
        "no",
        false,
        "local p=put('cargo-landing-pad',20,0) p.insert{name=IT,count=N} SRC=has(p)",
    ),
    (
        "landing pad, production on",
        "yes",
        true,
        "local p=put('cargo-landing-pad',20,0) p.insert{name=IT,count=N} SRC=has(p)",
    ),
    (
        "another engineer's chest",
        "no",
        false,
        "SRC=has(own(Z,chest(12.5,0.5,IT,N)))",
    ),
    (
        "own car",
        "yes",
        false,
        "local c=own(rec,put('car',12,0)) c.get_inventory(defines.inventory.car_trunk).insert{name=IT,count=N} SRC=has(c)",
    ),
    (
        "cargo wagon",
        "no",
        false,
        "for x=7,19,2 do put('straight-rail',x,1,defines.direction.east) end local w=put('cargo-wagon',13,1,defines.direction.east) w.insert{name=IT,count=N} SRC=has(w)",
    ),
    (
        "own chest, other quality",
        "no",
        false,
        "if prototypes.quality.uncommon then SRC=has(own(rec,chest(12.5,0.5,IT,N,'uncommon'))) else NA=true end",
    ),
    (
        "own chest marked to be removed",
        "yes",
        false,
        "local c=own(rec,chest(12.5,0.5,IT,N)) c.order_deconstruction(f) SRC=has(c)",
    ),
];

/// An asker: its name, the item, what it is given first, the order, what goes on every 30 ticks, and when it has what it asked for.
const ASKERS: &[(&str, &str, &str, &str, &str, &str)] = &[
    (
        "craft",
        "transport-belt",
        "e.insert{name='iron-plate',count=10}",
        "tool('craft',{recipe='underground-belt',count=1})",
        "",
        "e.get_item_count('underground-belt')>=2",
    ),
    (
        "craft raw",
        "iron-plate",
        "",
        "tool('craft',{recipe='iron-gear-wheel',count=5})",
        "",
        "e.get_item_count('iron-gear-wheel')>=5",
    ),
    (
        "insert",
        "transport-belt",
        "TGT=own(rec,put('wooden-chest',4.5,6.5))",
        "tool('insert',{item=IT,count=5,x=4.5,y=6.5})",
        "",
        "TGT.valid and TGT.get_item_count(IT)>=5",
    ),
    (
        "give",
        "transport-belt",
        "",
        "tool('give',{item=IT,count=5,engineer='Mate'})",
        "",
        "Mate.entity.get_item_count(IT)>=5",
    ),
    (
        "place",
        "transport-belt",
        "",
        "tool('place',{item=IT,x=6.5,y=-5.5})",
        "",
        "s.find_entity(IT,{6.5,-5.5})~=nil",
    ),
    (
        "ghosts",
        "transport-belt",
        "for x=4,8 do s.create_entity{name='entity-ghost',inner_name=IT,position={x+0.5,-8.5},force=f} end",
        "tool('build_ghosts',{x=6,y=-8,radius=5})",
        "",
        "s.count_entities_filtered{name=IT,area={{3,-10},{10,-7}}}>=5",
    ),
    (
        "parts",
        "transport-belt",
        "",
        "parts()",
        "if not T.over and rec.job==nil and e.crafting_queue_size==0 then if e.get_item_count(IT)>=5 then T.over=true else parts() end end",
        "e.get_item_count(IT)>=5",
    ),
    (
        "fuel",
        "coal",
        "",
        "parts()",
        "if not T.over and rec.job==nil and e.crafting_queue_size==0 then if e.get_item_count(IT)>=5 then T.over=true else parts() end end",
        "e.get_item_count(IT)>=5",
    ),
    (
        "kit",
        "firearm-magazine",
        "e.get_inventory(defines.inventory.character_guns).insert{name='submachine-gun'}",
        "tool('defense',{action='arm'})",
        "",
        "e.get_item_count(IT)>=5",
    ),
    (
        "find",
        "transport-belt",
        "",
        "tool('find',{name=IT}) T.over=true",
        "",
        "RES:find(IT,1,true)~=nil",
    ),
    (
        "observe",
        "transport-belt",
        "",
        "tool('observe',{radius=40}) T.over=true",
        "",
        "RES:find(IT,1,true)~=nil",
    ),
];

/// The cells that are right by more than the rule, and why.
const ALSO_RIGHT: &[(&str, &str, &str, &str)] = &[
    (
        "craft",
        "own machine, stopped with 2",
        "told",
        "two belts don't make one underground belt: it says where they are and takes none",
    ),
    (
        "kit",
        "pack, and own chest near",
        "took",
        "arming carries two stacks of ammo, and the pack has twenty rounds",
    ),
    (
        "craft raw",
        "own chest 300 off",
        "told",
        "the chooser was asked, and ten plates aren't worth 300 tiles by its rule",
    ),
    (
        "fuel",
        "own chest 300 off",
        "dug",
        "digging beside it costs less than the walk",
    ),
];

/// What `name` asks for of `all`, by semicolon (a place's name has commas); everything when it isn't set.
fn picked(name: &str, all: &[&str]) -> R<Option<Vec<String>>> {
    let Some(value) = case::selector(name) else {
        return Ok(None);
    };
    let asked: Vec<String> = value
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    match asked.iter().find(|a| !all.contains(&a.as_str())) {
        Some(bad) => Err(format!(
            "{name}={bad}: there is no such name; there are {}",
            all.join("; ")
        )),
        None => Ok(Some(asked)),
    }
}

/// A cell's answer in a word. `got`: it has what it asked for (a reader: it shows it). `dug`: it has it, and not from the place.
/// `told`: not fetched, and the reply names the place. `not`: nothing of it. Where it may not take: `named` (the reply says where it
/// is), `silent`, `took`. `took` as well for the place an order row wants left alone. `na`: the cell can't be played or told.
#[allow(clippy::too_many_arguments)]
fn word(
    asker: &str,
    item: &str,
    place: &str,
    may: &str,
    state: &str,
    took: bool,
    named: bool,
    emptied: bool,
    denied: bool,
) -> &'static str {
    let reads = asker == "find" || asker == "observe";
    match (state, may) {
        ("n/a", _) => "na",
        ("setup failed", _) => "setup failed",
        // (Belts lying on a belt of belts can't be told apart in a reader's reply; observe looks 40 tiles round.)
        _ if reads && place == "own belt" && item == "transport-belt" => "na",
        _ if asker == "observe"
            && (place == "own chest 80 off" || place == "own chest 300 off") =>
        {
            "na"
        }
        ("got", _) if reads => "got",
        (_, _) if reads => "not",
        ("got", "none") => "dug",
        (_, "none") => "not",
        (_, "no") if took => "took",
        ("got", "no") => "dug",
        (_, "no") if named => "named",
        (_, "no") => "silent",
        (_, "pack" | "near") if took => "took",
        ("got", "pack" | "near") => "got",
        (_, "pack" | "near") => "not",
        // (Its own queue brings the item by itself: an answer that it can't be had is the cell's.)
        ("got", _) if place == "hand queue" && denied => "not",
        ("got", _) if took || may == "wait" || place == "pack" => "got",
        ("got", _) => "dug",
        // (All there was is all it could bring.)
        _ if emptied => "got",
        _ if named => "told",
        _ => "not",
    }
}

/// Whether `word` is the right answer of a cell whose place it `may` take from.
fn right(asker: &str, place: &str, may: &str, word: &str) -> bool {
    let reads = asker == "find" || asker == "observe";
    let rule = match may {
        "none" => word == "not" || word == "dug",
        "no" if reads => word == "got",
        "no" => word == "named" || word == "dug",
        _ => word == "got",
    };
    rule || ALSO_RIGHT
        .iter()
        .any(|r| (r.0, r.1, r.2) == (asker, place, word))
}

/// The faults kept: (asker, place, word).
fn kept() -> Vec<(&'static str, &'static str, &'static str)> {
    include_str!("where_is_it.txt")
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut f = l.split('\t');
            (
                f.next().unwrap_or(""),
                f.next().unwrap_or(""),
                f.next().unwrap_or(""),
            )
        })
        .collect()
}

pub async fn run() -> R<()> {
    let options = StartOptions {
        space_age: space_age(),
        ..StartOptions::port(ports::WHERE_IS_IT)
    };
    with_server("where-is-it", options, body).await
}

async fn ready(server: &Server) -> R<()> {
    for _ in 0..40 {
        wait_ticks(server, 30).await?;
        let ready = server
            .lua(&format!("{PRE} rcon.print(tostring(B.ready(rec)))"))
            .await?;
        if ready.trim() == "true" {
            break;
        }
    }
    Ok(())
}

async fn cell(
    server: &Server,
    place: &(&str, &str, bool, &str),
    asker: &(&str, &str, &str, &str, &str, &str),
) -> R<Value> {
    let (_, _, on, setup) = place;
    let (_, item, prep, act, meanwhile, done) = asker;
    let made: Value = server
        .lua_json(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value={on}}} IT='{item}' N=20 \
             local ok,err=pcall(function() {setup} end) local ok2,err2=pcall(function() {prep} DONE=function() return {done} end end) \
             B.ready(rec) rcon.print(helpers.table_to_json({{ok=ok and ok2,err=tostring(err or err2),na=NA==true,had=SRC()}}))"
        ))
        .await?;
    if made["ok"] != Value::Bool(true) || made["na"] == Value::Bool(true) {
        return Ok(made);
    }
    ready(server).await?;
    let from = server.lua("rcon.print(game.tick)").await?;
    server
        .lua(&format!(
            "{PRE} local ok,err=pcall(function() if LATE then LATE() end {act} end) if not ok then SAID='asker error: '..tostring(type(err)=='table' and err.message or err) T.over=true end rcon.print(1)"
        ))
        .await?;
    for i in 0..300 {
        wait_ticks(server, 30).await?;
        let busy = server
            .lua(&format!(
                "{PRE} pcall(function() {meanwhile} end) rcon.print(tostring(not T.over and (rec.job~=nil or e.crafting_queue_size>0 or {})))",
                if meanwhile.is_empty() { "false" } else { "true" }
            ))
            .await?;
        if (i >= 3 || act.contains("T.over=true")) && busy.trim() == "false" {
            break;
        }
    }
    let mut now: Value = server
        .lua_json(&format!(
            "{PRE} local why=SAID local ends={{}} for _,x in ipairs(storage.events) do if x.kind=='job_done' or x.kind=='job_failed' then ends[#ends+1]=x.kind..' '..helpers.table_to_json(x.data) end end \
             local okd,d=pcall(DONE) local pack={{}} for _,c in ipairs(e.get_main_inventory().get_contents()) do pack[#pack+1]=c.count..' '..c.name..(c.quality~='normal' and ('/'..c.quality) or '') end \
             local a=rec.auto or {{}} \
             rcon.print(helpers.table_to_json({{ok=true,na=false,done=okd and d==true,held=e.get_item_count(IT),left=SRC(),said=why,ends=table.concat(ends,' || '),res=RES,did=T.did,queued=T.queued,\
             job=rec.job and tostring(rec.job.describe) or nil,status=a.status,pack=table.concat(pack,', '),x=math.floor(e.position.x),tick=game.tick}}))"
        ))
        .await?;
    now["had"] = made["had"].clone();
    now["ticks"] =
        Value::from(now["tick"].as_i64().unwrap_or(0) - from.trim().parse::<i64>().unwrap_or(0));
    Ok(now)
}

fn one_line(v: &Value) -> String {
    match v {
        Value::String(s) => s.replace(['\t', '\n'], " "),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

async fn body(server: &Server) -> R<()> {
    server.lua("rcon.print(\"ok\")").await?;
    server.lua(BASE).await?;
    let game = server.game("test-app");
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.lua("game.speed=20").await?;
    let owner = server
        .lua("__ai-engineer-nayfall__ rcon.print(storage.engineers[0].owner)")
        .await?;
    let owner: i64 = owner.trim().parse().unwrap_or(1);
    game.test_engineer(5, 2, Some("Zed"), Some((3.0, 20.0)))
        .await?;
    game.test_engineer(owner, 3, Some("Mate"), Some((2.0, 3.0)))
        .await?;
    let places: Vec<&str> = PLACES.iter().map(|p| p.0).collect();
    let askers: Vec<&str> = ASKERS.iter().map(|a| a.0).collect();
    let who =
        picked("WHO", &askers)?.unwrap_or_else(|| askers.iter().map(|a| a.to_string()).collect());
    // (Another quality is there with Space Age only: that run plays its row, the plain one the rest.)
    let wher = match picked("WHERE", &places)? {
        Some(asked) => asked,
        None if space_age() => vec![QUALITY.to_string()],
        None => {
            case::skip("where-is-it: other quality", "needs TEST_SPACE_AGE=1");
            places
                .iter()
                .filter(|p| **p != QUALITY)
                .map(|p| p.to_string())
                .collect()
        }
    };
    let mut cells: Vec<(&str, &str, &str, &str)> = vec![];
    // (What in a reply says where the item is: the scenes' spots, and the words for the places that are no spot.)
    let names = regex::Regex::new(
        r#"12\.5|300\.5|\(20,|x = 12|x = 20|at \(1[0-5]|\(12, 0|Not taken|uncommon|"better"|on the ground|on (a|the|its|my) belt|being crafted|crafting queue|in the car|trunk"#,
    )
    .map_err(|e| e.to_string())?;
    let denies = regex::Regex::new(r"needs (\d+ )?iron").map_err(|e| e.to_string())?;
    for asker in ASKERS.iter().filter(|a| who.iter().any(|w| w == a.0)) {
        for place in PLACES.iter().filter(|p| wher.iter().any(|w| w == p.0)) {
            let v = cell(server, place, asker).await?;
            let state = if v["na"] == Value::Bool(true) {
                "n/a"
            } else if v["ok"] != Value::Bool(true) {
                "setup failed"
            } else if v["done"] == Value::Bool(true) {
                "got"
            } else {
                "not"
            };
            let said: String = ["said", "ends", "res", "status", "did"]
                .iter()
                .map(|k| one_line(&v[*k]))
                .collect::<Vec<_>>()
                .join(" ");
            let named = names.is_match(&said);
            let (had, left) = (v["had"].as_i64(), v["left"].as_i64());
            let took = left.zip(had).is_some_and(|(l, h)| l >= 0 && l < h);
            let emptied = place.0 == "own machine, stopped with 2" && left == Some(0);
            let code = word(
                asker.0,
                asker.1,
                place.0,
                place.1,
                state,
                took,
                named,
                emptied,
                denies.is_match(&said),
            );
            cells.push((asker.0, place.0, place.1, code));
            let row = [
                asker.0.to_string(),
                asker.1.to_string(),
                place.0.to_string(),
                place.1.to_string(),
                code.to_string(),
                one_line(&v["had"]),
                one_line(&v["left"]),
                one_line(&v["held"]),
                one_line(&v["ticks"]),
                one_line(&v["x"]),
                one_line(&v["pack"]),
                if state == "setup failed" {
                    one_line(&v["err"])
                } else {
                    one_line(&v["said"])
                },
                one_line(&v["ends"]),
                one_line(&v["did"]),
                one_line(&v["job"]),
                one_line(&v["status"]),
                one_line(&v["queued"]),
                one_line(&v["res"]).chars().take(1500).collect(),
            ]
            .join("\t");
            println!("cell\t{row}");
        }
    }
    let kept = kept();
    let mut wrong = vec![];
    for (asker, place, _) in &kept {
        if !askers.contains(asker)
            || !places.contains(place)
            || kept
                .iter()
                .filter(|k| (k.0, k.1) == (*asker, *place))
                .count()
                != 1
        {
            wrong.push(format!(
                "{asker} | {place}: a line of where_is_it.txt for no cell, or twice"
            ));
        }
    }
    for (asker, place, may, code) in &cells {
        let was = kept
            .iter()
            .find(|k| (k.0, k.1) == (*asker, *place))
            .map(|k| k.2);
        // (Asked for by name without the game that has it: nothing to hold against its lines.)
        let absent = *code == "na" && *place == QUALITY && !space_age();
        match was {
            _ if absent => {}
            _ if *code == "setup failed" => {
                wrong.push(format!("{asker} | {place}: its scene could not be made"))
            }
            None if *code == "na" || right(asker, place, may, code) => {}
            None => wrong.push(format!(
                "{asker} | {place}: `{code}`, a fault that isn't in where_is_it.txt: it got worse"
            )),
            Some(_) if right(asker, place, may, code) => wrong.push(format!(
                "{asker} | {place}: `{code}`, right now: take its line out of where_is_it.txt"
            )),
            Some(w) if w != *code => wrong.push(format!(
                "{asker} | {place}: `{code}`, the kept fault is `{w}`"
            )),
            Some(_) => {}
        }
    }
    check!(
        "where-is-it/table",
        wrong.is_empty(),
        "{} of {} cells aren't as kept: {wrong:#?}",
        wrong.len(),
        cells.len()
    );
    Ok(())
}
