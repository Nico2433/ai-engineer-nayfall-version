//! Where is it: one item in each place it can be, asked for by each part that looks for items. One table, one scene a cell: a clean
//! field, the item put in the place, the asker's order, and what was held, made, left in the place and said once it is over.
//! Each cell's answer is one word (`word`), and a rule says which word is right for the place (`right`). `where_is_it.txt` holds the
//! faults known today, a line each (asker, place, word). The suite fails when a cell that isn't there is a fault (it got worse), when a
//! fault has another word, and when a cell that is there is right: a mended cell's line is taken out by hand, in the same change.
//! WHO=<askers> and WHERE=<places>, each by semicolon (places have commas), narrow it: `WHO=give` is the table's one column that asks
//! everything rightly, half a minute. The row of another quality is played with TEST_SPACE_AGE=1, and that run plays nothing else.
//! Every cell is a line of the log, tab separated: `cell`, asker, item, place, may, word, had, left, held, ticks, x, pack, said, ends,
//! did, job, status, queued, res.
mod alone;
mod askers;
mod places;

use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::{space_age, wait_ticks_every};
use crate::{R, case, check};
use askers::{ALSO_RIGHT, ASKERS, COUNTS, ONLY};
use places::{PLACES, QUALITY};
use serde_json::Value;
use std::time::Duration;

/// Waits `n` game ticks, asking every 30 ms: a cell is a handful of short waits, and at the usual 300 ms they are most of its time.
async fn wait_ticks(server: &Server, n: i64) -> R<()> {
    wait_ticks_every(server, n, Duration::from_millis(30)).await
}

const BASE: &str = concat!(
    "local s=game.surfaces[1] s.peaceful_mode=true s.request_to_generate_chunks({150,0},12) s.force_generate_chunk_requests() ",
    "for _,e in pairs(s.find_entities_filtered{area={{-60,-60},{340,60}}}) do if e.type~='character' then e.destroy() end end ",
    // (Nothing to dig anywhere: what isn't in a place can't be had.)
    "for _,e in pairs(s.find_entities_filtered{type='resource'}) do e.destroy() end ",
    "local t={} for x=-60,340 do for y=-60,60 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "local f=game.forces.player for _,n in ipairs({'automation-science-pack','automation','electronics','logistics','steam-power','military','automobilism','railway'}) do local q=f.technologies[n] ",
    "for _,p in pairs(q.prerequisites) do p.researched=true end q.researched=true end f.chart(s,{{-60,-60},{340,60}}) ",
    // (The two that some askers would craft: on for the scenes of the one that asks for it.)
    "f.recipes['repair-pack'].enabled=false f.recipes['piercing-rounds-magazine'].enabled=false ",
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
    // (At the other end of an arm out of the chest at 12.5: a machine that uses the item, and whether one is known.)
    "local function uses() local function at(name,x,y,r) local m=put(name,x,y) if r then m.set_recipe(r) end return true end ",
    "if IT=='transport-belt' then return at('assembling-machine-1',15.5,0.5,'underground-belt') ",
    "elseif IT=='iron-plate' then return at('assembling-machine-1',15.5,0.5,'iron-gear-wheel') ",
    "elseif IT=='coal' then return at('stone-furnace',15,1) ",
    "elseif IT=='firearm-magazine' or IT=='piercing-rounds-magazine' then return at('gun-turret',15,1) ",
    "elseif IT=='automation-science-pack' then return at('lab',15.5,0.5) ",
    "elseif IT=='fast-transport-belt' then return at('assembling-machine-2',15.5,0.5,'express-transport-belt') end return false end ",
    "local function parts() local A=mod('autopilot') local ok,a,why=pcall(A.nested,rec,function() return A.H.get_items(rec,A.survey(rec),{{IT,5}},'test') end) ",
    "if not ok then T.over,SAID=true,'error: '..tostring(type(a)=='table' and a.message or a) return end ",
    "if not a then T.over,SAID=true,tostring(why and mod('words.init').say(why)) return end T.rounds=(T.rounds or 0)+1 T.did=(T.did or '')..tostring(a.describe)..'; ' ",
    "if T.rounds>8 then T.over,SAID=true,'still asking after 8 rounds: '..T.did return end ",
    "local ok2,err=pcall(J.start,rec,a.kind,a.args) if not ok2 then T.over,SAID=true,'start failed: '..tostring(type(err)=='table' and err.message or err) end end ",
);

const CLEAN: &str = concat!(
    "for _,r in ipairs({rec,Z,Mate}) do pcall(J.cancel,r) end ",
    "for _,x in pairs(s.find_entities_filtered{area={{-60,-60},{340,60}}}) do if x.type~='character' then x.destroy() end end ",
    "for _,r in ipairs({rec,Z,Mate}) do r.built={} for _,k in ipairs({'built_index','built_info','memory','job','crafts','starter','held_order','given_view','own_view','auto','shown','marked','put_away','refused','outside_chests','own_research','keep_at'}) do r[k]=nil end ",
    "r.entity.clear_items_inside() if r.entity.crafting_queue_size>0 then r.entity.cancel_crafting{index=1,count=1000000} r.entity.clear_items_inside() end end ",
    "storage.base_supply=nil storage.pads=nil storage.guard=nil storage.standing=nil storage.keep_busy={} storage.goals={} storage.drill_fed=nil storage.sources_seen=nil storage.events={} storage.pings=nil storage.request_points={} storage.find_index=nil storage.fuel_for=nil storage.fuel_items=nil ",
    "SAID='' RES='' NA=nil LATE=nil T={} SRC=function() return 0 end DONE=function() return false end ",
    "f.research_queue={} f.recipes['repair-pack'].enabled=false f.recipes['piercing-rounds-magazine'].enabled=false ",
    // (Researched by BASE, a prerequisite of the railway's; two askers want it not to be.)
    "f.recipes['fast-transport-belt'].enabled=true ",
    "for _,r in ipairs({rec,Z,Mate}) do r.defense={kit_on=false} end e.teleport({0,0}) Z.entity.teleport({3,20}) Mate.entity.teleport({2,3}) ",
);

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

/// Whether `asker` may take from a place whose answer depends on who asks: "yes" or "no" for those, the place's own word else.
fn may<'a>(asker: &str, may: &'a str) -> &'a str {
    match ONLY.iter().find(|o| o.0 == may) {
        Some((_, who)) if who.contains(&asker) => "yes",
        Some(_) => "no",
        None => may,
    }
}

/// A cell's answer in a word. `got`: it has what it asked for (a reader: it shows it). `dug`: it has it, and not from the place.
/// `told`: not fetched, and the reply names the place. `not`: nothing of it. Where it may not take: `named` (the reply says where it
/// is), `silent`, `took`. `took` as well for the place an order row wants left alone. `na`: the cell can't be played or told.
/// One that only counts says `got` or `not`.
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
    let counts = COUNTS.contains(&asker);
    match (state, may) {
        ("n/a", _) => "na",
        ("setup failed", _) => "setup failed",
        // (What comes by itself isn't there to be counted yet.)
        (_, "wait") if counts => "na",
        ("got", _) if counts => "got",
        (_, _) if counts => "not",
        // (Belts lying on a belt of belts can't be told apart in a reader's reply; observe looks 40 tiles round.)
        _ if reads && place == "own belt" && item == "transport-belt" => "na",
        _ if asker == "observe"
            && (place == "own chest 80 off"
                || place == "own chest 300 off"
                || place == "given chest 300 off") =>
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
        "no" if COUNTS.contains(&asker) => word == "not",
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
             if IT=='repair-pack' or IT=='piercing-rounds-magazine' then f.recipes[IT].enabled=true end \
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
    for i in 0..1000 {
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
        r#"12\.5|300\.5|\(20,|x = 12|x = 20\b|at \(1[0-5]|\(12, 0|Not taken|uncommon|"better"|on the ground|on (a|the|its|my) belt|being crafted|crafting queue|in the car|trunk"#,
    )
    .map_err(|e| e.to_string())?;
    let denies = regex::Regex::new(r"needs (\d+ )?iron").map_err(|e| e.to_string())?;
    for asker in ASKERS.iter().filter(|a| who.iter().any(|w| w == a.0)) {
        for place in PLACES.iter().filter(|p| wher.iter().any(|w| w == p.0)) {
            let v = cell(server, place, asker)
                .await
                .map_err(|e| format!("{} | {}: {e}", asker.0, place.0))?;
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
            let may = may(asker.0, place.1);
            let code = word(
                asker.0,
                asker.1,
                place.0,
                may,
                state,
                took,
                named,
                emptied,
                denies.is_match(&said),
            );
            cells.push((asker.0, place.0, may, code));
            let row = [
                asker.0.to_string(),
                asker.1.to_string(),
                place.0.to_string(),
                may.to_string(),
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
    // (The whole table only: a narrowed run asks for cells.)
    if case::selector("WHO").is_none() && case::selector("WHERE").is_none() {
        alone::run(server).await?;
    }
    Ok(())
}
