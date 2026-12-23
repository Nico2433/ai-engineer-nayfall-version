//! Before the engineer digs or fells anything by hand it asks the force's stock on the whole surface: a fed chest of wood a
//! hundred tiles off is used instead of the trees beside it, a stock at a time; with the force's production off the trees are.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("far-stock", StartOptions::port(ports::FAR_STOCK), body).await
}

const BASE: &str = concat!(
    "local s=game.surfaces[1] s.peaceful_mode=true s.request_to_generate_chunks({0,0},6) s.force_generate_chunk_requests() ",
    "for _,e in pairs(s.find_entities_filtered{area={{-130,-70},{130,70}}}) do e.destroy() end ",
    "local t={} for x=-130,130 do for y=-70,70 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "local f=game.forces.player for _,n in ipairs({'automation','electronics','steam-power'}) do local q=f.technologies[n] ",
    "for _,p in pairs(q.prerequisites) do p.researched=true end q.researched=true end ",
    "local function put(name,x,y,dir) local e=s.create_entity{name=name,position={x,y},direction=dir,force=f} assert(e,name) return e end ",
    "put('electric-energy-interface',-4,2) put('small-electric-pole',-1.5,2.5) ",
    // (An inserter's direction is the side it picks from: the belt west of it.)
    "put('transport-belt',98.5,0.5) put('burner-inserter',99.5,0.5,defines.direction.west) ",
    "put('steel-chest',100.5,0.5).insert{name='wood',count=500} ",
    "for i=0,19 do s.create_entity{name='tree-01',position={8+2*(i%5),-12+2*math.floor(i/5)}} end ",
    "rcon.print('ok')",
);

// (No poles and no chest: wood is wanted to build the goal's machines, as on a base where they're the only use for it.)
const KIT: &str = "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=true} local rec=storage.engineers[0] rec.adopted=true local e=rec.entity for _,i in ipairs({{'assembling-machine-1',4},{'inserter',8},{'copper-cable',100},{'iron-plate',600}}) do e.insert{name=i[1],count=i[2]} end mod('goals').add(rec,'iron-gear-wheel',6,'PLAYER') rcon.print(1)";

const LOOK: &str = "__ai-engineer-nayfall__ local rec=storage.engineers[0] local s=rec.entity.surface local o={} o.trees=s.count_entities_filtered{type='tree',area={{-130,-70},{130,70}}} o.chest=s.find_entity('steel-chest',{100.5,0.5}).get_item_count('wood') o.doing=tostring(rec.job and rec.job.describe) o.why=tostring(rec.auto and rec.auto.status) rcon.print(helpers.table_to_json(o))";

async fn look(server: &Server) -> R<Value> {
    server.lua_json(LOOK).await
}

/// Looks until `done` or `seconds` (game speed 10) have passed; the last look.
async fn until(server: &Server, seconds: u64, done: impl Fn(&Value) -> bool) -> R<Value> {
    let mut v = look(server).await?;
    for _ in 0..seconds {
        if done(&v) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        v = look(server).await?;
    }
    Ok(v)
}

async fn body(server: &Server) -> R<()> {
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server.lua(BASE).await?;
    let game = server.game("test-app");
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.lua("game.speed=10").await?;
    server.lua(KIT).await?;

    // The chest, not the trees, and enough at once that five minutes later it hasn't been back.
    let first = until(server, 90, |v| {
        v["chest"].as_u64() < Some(500) || v["trees"].as_u64() < Some(20)
    })
    .await?;
    println!("first wood: {first}");
    check!(
        "far-stock/chest",
        first["chest"].as_u64() < Some(500) && first["trees"] == json!(20),
        "the far chest is used and the trees stand ({first})"
    );
    tokio::time::sleep(Duration::from_secs(30)).await;
    let later = look(server).await?;
    println!("five minutes on: {later}");
    check!(
        "far-stock/stock",
        later["chest"] == first["chest"] && later["trees"] == json!(20),
        "it took a stock: not back for wood in five minutes ({first} then {later})"
    );

    // A `craft` request finds the same chest (the one owner of where things come from), also while the base round the
    // engineer isn't looked through yet: walking on autopilot's business, or just arrived somewhere. One ask, one job.
    server
        .lua("__ai-engineer-nayfall__ local rec=storage.engineers[0] for _,g in ipairs(mod('goals').list(rec.id)) do g.status='CANCELLED' end rcon.print(1)")
        .await?;
    let ready = "__ai-engineer-nayfall__ local rec=storage.engineers[0] for _,n in ipairs({'wood','wooden-chest'}) do rec.entity.remove_item{name=n,count=10000} end rec.entity.insert{name='wood',count=8} ";
    let made = "__ai-engineer-nayfall__ rcon.print(storage.engineers[0].entity.get_item_count('wooden-chest'))";
    for (label, spot) in [
        (
            "walking",
            "mod('jobs').start(rec,'walk',{x=40,y=30},{label='walking'}) rcon.print(1)",
        ),
        (
            "just arrived",
            "rec.entity.teleport({-30,25}) rcon.print(1)",
        ),
    ] {
        game.tool("stop", json!({})).await?;
        server.lua(&format!("{ready}{spot}")).await?;
        let asked = game
            .tool("craft", json!({"recipe":"wooden-chest","count":30}))
            .await?;
        println!(
            "craft ({label}): {} {} {}",
            asked.ok, asked.result, asked.error
        );
        check!(
            "far-stock/craft",
            asked.ok && asked.result["crafting"].is_null(),
            "{label}: one job that fetches, not the few it could make ({} {})",
            asked.result,
            asked.error
        );
        let mut chests = server.lua(made).await?;
        for _ in 0..60 {
            if chests.trim() == "30" {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            chests = server.lua(made).await?;
        }
        let crafted = look(server).await?;
        check!(
            "far-stock/craft",
            chests.trim() == "30" && crafted["trees"] == json!(20),
            "{label}: all thirty made with wood from the chest, the trees standing ({chests} chests, {crafted})"
        );
    }
    // More than the base has, asked before the look is done: it crafts what it can and says what ran out, or with
    // nothing to craft from says nothing near has more, and no single chest farther off has that much. (The chest is emptied after the first of them.)
    for (label, wood, spot, said_so) in [
        ("part", 8, "{35,-30}", "short of wood"),
        (
            "some",
            8,
            "{-35,-30}",
            "Crafted 4 of 200, short 392 wood: nothing near has more, and no single chest farther off has that much",
        ),
        (
            "none",
            0,
            "{-40,-20}",
            "Can't craft wooden-chest, short 400 wood: nothing near has more, and no single chest farther off has that much",
        ),
    ] {
        game.tool("stop", json!({})).await?;
        let emptied = if label == "part" {
            ""
        } else {
            "game.surfaces[1].find_entity('steel-chest',{100.5,0.5}).clear_items_inside() "
        };
        server
            .lua(&format!("{ready}{emptied}rec.entity.remove_item{{name='wood',count=8-{wood}}} storage.events={{}} rec.entity.teleport({spot}) rcon.print(1)"))
            .await?;
        game.tool_ok("craft", json!({"recipe":"wooden-chest","count":200}))
            .await?;
        let ended = "__ai-engineer-nayfall__ local r=storage.engineers[0] rcon.print(tostring(r.job==nil)..' '..serpent.line(storage.events))";
        let mut said = server.lua(ended).await?;
        for _ in 0..90 {
            if said.starts_with("true") && said.contains(said_so) {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            said = server.lua(ended).await?;
        }
        check!(
            "far-stock/craft",
            said.starts_with("true") && said.contains(said_so),
            "short of more than the base has ({label}), expected \"{said_so}\": {said}"
        );
    }
    // A job of somebody's running: it is told so, as when what to fetch is known, and nothing is made.
    game.tool("stop", json!({})).await?;
    server.lua(&format!("{ready}game.surfaces[1].find_entity('steel-chest',{{100.5,0.5}}).insert{{name='wood',count=500}} rcon.print(1)")).await?;
    game.tool_ok("walk_to", json!({"x":40,"y":30})).await?;
    let busy = game
        .tool("craft", json!({"recipe":"wooden-chest","count":30}))
        .await?;
    check!(
        "far-stock/craft",
        !busy.ok && busy.error.contains("A job is running"),
        "with a job running it says to ask again after it ({} {})",
        busy.result,
        busy.error
    );
    // The pack covers it: at once, as ever.
    let covered = game
        .tool("craft", json!({"recipe":"wooden-chest","count":4}))
        .await?;
    check!(
        "far-stock/craft",
        covered.ok && covered.result["crafting"] == json!(4),
        "what the pack covers is crafted at once ({} {})",
        covered.result,
        covered.error
    );
    game.tool("stop", json!({})).await?;

    // A chest that isn't fed is nobody's output: left alone, and said so.
    let said = server
        .lua("__ai-engineer-nayfall__ local s=game.surfaces[1] local c=s.create_entity{name='steel-chest',position={-100.5,0.5},force='player'} c.insert{name='coal',count=300} local rec=storage.engineers[0] local B=mod('base_supply') local r,why=B.far(rec,'coal',20,function() return false end) rcon.print(tostring(r==nil)..' '..tostring(why~=nil)..' '..tostring(B.tell_due(rec,'coal'))..' '..tostring(B.tell_due(rec,'coal')))")
        .await?;
    check!(
        "far-stock/refused",
        said.trim() == "true true true false",
        "an unfed chest is refused and reported, once in a while ({said})"
    );

    // How long one look takes with thousands of chests standing: a hit and a miss.
    let ms = server
        .lua("__ai-engineer-nayfall__ local s=game.surfaces[1] local n=0 for x=-128,127,2 do for y=20,66,2 do local c=s.create_entity{name='wooden-chest',position={x+0.5,y+0.5},force='player'} if c then n=n+1 c.insert{name='iron-plate',count=50} end end end local rec=storage.engineers[0] local B=mod('base_supply') local function none() return false end local miss=helpers.create_profiler() B.far(rec,'uranium-ore',20,none) miss.stop() local hit=helpers.create_profiler() B.far(rec,'iron-plate',20,none) hit.stop() rcon.print({'',n,' chests; nothing holds it: ',miss,'; all hold it, none fed: ',hit})")
        .await?;
    println!("far look: {ms}");

    // Off: by hand, as before.
    server
        .lua("__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=false} local rec=storage.engineers[0] local e=rec.entity for _,n in ipairs({'wood','small-electric-pole','wooden-chest'}) do e.remove_item{name=n,count=10000} end for _,g in ipairs(mod('goals').list(rec.id)) do g.status='CANCELLED' end for _,i in ipairs({{'assembling-machine-1',4},{'inserter',8},{'iron-plate',600},{'copper-plate',100}}) do e.insert{name=i[1],count=i[2]} end mod('goals').add(rec,'copper-cable',6,'PLAYER') rcon.print(1)")
        .await?;
    let before = look(server).await?;
    let off = until(server, 90, |v| {
        v["trees"].as_u64() < before["trees"].as_u64()
    })
    .await?;
    println!("production off: {off}");
    check!(
        "far-stock/off",
        off["trees"].as_u64() < before["trees"].as_u64() && off["chest"] == before["chest"],
        "with the setting off it fells trees and leaves the chest ({before} then {off})"
    );
    println!("FAR STOCK TEST PASSED");
    Ok(())
}
