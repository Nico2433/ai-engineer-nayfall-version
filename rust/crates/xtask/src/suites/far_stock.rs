//! Before the engineer digs or fells anything by hand it asks the force's stock on the whole surface: a fed chest of wood a
//! hundred tiles off is used instead of the trees beside it, a stock at a time; with the force's production off the trees are.
mod asked;
mod chests;
mod choice;
mod coal;
mod farther;
mod gate;
mod getting;
mod ghosts;
mod gone;
mod ingredients;
mod look;
mod named;
mod orders;
mod ore;
mod prep;
mod put;
mod quality;
mod resumed;
mod said;
mod scenes;
mod second;
mod theirs;
mod trips;
mod unread;
mod walks;
mod working;
mod works;

use crate::game::Game;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::{space_age, wait_ticks};
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    // (TEST_SPACE_AGE=1: with the quality mod, for the case that needs it.)
    let options = StartOptions {
        space_age: space_age(),
        // (A chest the game lets no automation take from, for the order that names one.)
        fixture_mods: vec![crate::suites::tasks::hold_mod()],
        ..StartOptions::port(ports::FAR_STOCK)
    };
    with_server("far-stock", options, body).await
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

/// The name of the job a `craft` short of materials takes while the base round the engineer isn't looked through.
const LOOKING: &str = "looking through the base for what wooden-chest lacks";

/// Ends whatever goes on between two scenes. A Stop holds work on goals until the next message or tool call: a scene that adds its goal
/// from inside goes through neither, so it is let go of here.
pub(super) async fn halt(server: &Server) -> R<()> {
    server.game("test-app").tool("stop", json!({})).await?;
    server
        .lua("__ai-engineer-nayfall__ storage.engineers[0].still=nil rcon.print(1)")
        .await?;
    Ok(())
}

/// Asks for 30 chests at a spot whose base isn't looked through, with the game paused so the look can't end first.
async fn ask_unread(server: &Server, game: &Game, ready: &str, setup: &str) -> R<()> {
    halt(server).await?;
    server
        .lua(&format!("{ready}{setup} storage.base_supply=nil storage.events={{}} game.tick_paused=true rcon.print(1)"))
        .await?;
    let asked = game
        .tool_ok("craft", json!({"recipe":"wooden-chest","count":30}))
        .await?;
    check_eq!(
        "far-stock/craft",
        asked["started"],
        json!(LOOKING),
        "the base is unread"
    );
    Ok(())
}

/// The two ways such a look ends besides its answer: `stop`, and its time running out.
async fn craft_while_looking(server: &Server, game: &Game, ready: &str) -> R<()> {
    let left = "__ai-engineer-nayfall__ local r=storage.engineers[0] rcon.print(tostring(r.job and r.job.describe)..' '..r.entity.get_item_count('wooden-chest')..' '..game.surfaces[1].find_entity('steel-chest',{100.5,0.5}).get_item_count('wood'))";
    ask_unread(server, game, ready, "game.surfaces[1].find_entity('steel-chest',{100.5,0.5}).insert{name='wood',count=500} rec.entity.teleport({30,25})").await?;
    game.tool_ok("stop", json!({})).await?;
    server.lua("game.tick_paused=false rcon.print(1)").await?;
    // (Past the look's 600 ticks.)
    wait_ticks(server, 900).await?;
    check_eq!(
        "far-stock/craft",
        server.lua(left).await?.trim(),
        "nil 0 500",
        "stopped during the look: no job, nothing made, the chest's wood where it was"
    );

    ask_unread(server, game, ready, "game.surfaces[1].find_entity('steel-chest',{100.5,0.5}).clear_items_inside() rec.entity.teleport({30,-25})").await?;
    // (As if its 600 ticks had passed with the base still unread.)
    server
        .lua("__ai-engineer-nayfall__ local r=storage.engineers[0] storage.base_supply.views[r.entity.unit_number].began=game.tick-601 game.tick_paused=false rcon.print(1)")
        .await?;
    wait_ticks(server, 600).await?;
    let said = server
        .lua("__ai-engineer-nayfall__ local r=storage.engineers[0] rcon.print(tostring(r.job==nil)..' '..serpent.line(storage.events))")
        .await?;
    check!(
        "far-stock/craft",
        said.starts_with("true")
            && said.contains(
                "Crafted 4 of 30, short 52 wood: the base was still being looked through"
            ),
        "out of time: it makes what it can and says the base was still unread: {said}"
    );
    Ok(())
}

async fn body(server: &Server) -> R<()> {
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server.lua(BASE).await?;
    let game = server.game("test-app");
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    server.lua("game.speed=10").await?;
    server.lua(KIT).await?;
    // (CASE=asked: only what is asked before drills go up.)
    if crate::case::selector("CASE").is_some_and(|c| c == "asked") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        asked::cases(server).await?;
        println!("FAR STOCK TEST PASSED: asked only");
        return Ok(());
    }

    if crate::case::selector("CASE").is_some_and(|c| c == "chests") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        chests::cases(server).await?;
        println!("FAR STOCK TEST PASSED: chests only");
        return Ok(());
    }

    if crate::case::selector("CASE").is_some_and(|c| c == "said") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        said::cases(server).await?;
        println!("FAR STOCK TEST PASSED: said only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "farther") {
        farther::cases(server).await?;
        println!("FAR STOCK TEST PASSED: farther only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "resumed") {
        resumed::cases(server).await?;
        println!("FAR STOCK TEST PASSED: resumed only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "gone") {
        gone::cases(server).await?;
        println!("FAR STOCK TEST PASSED: a chest gone only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "prep") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        prep::cases(server).await?;
        println!("FAR STOCK TEST PASSED: prep only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "getting") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        getting::cases(server).await?;
        println!("FAR STOCK TEST PASSED: getting only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "unread") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        unread::cases(server).await?;
        println!("FAR STOCK TEST PASSED: unread only");
        return Ok(());
    }
    // (CASE=quality: things of another quality only; TEST_SPACE_AGE=1.)
    if crate::case::selector("CASE").is_some_and(|c| c == "quality") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        quality::arms(server).await?;
        println!("FAR STOCK TEST PASSED: quality only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "ghosts") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        ghosts::cases(server).await?;
        println!("FAR STOCK TEST PASSED: ghosts only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "put") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        put::cases(server).await?;
        println!("FAR STOCK TEST PASSED: put away only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "second") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        second::cases(server).await?;
        println!("FAR STOCK TEST PASSED: second only");
        return Ok(());
    }
    if crate::case::selector("CASE").is_some_and(|c| c == "look") {
        game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
            .await?;
        if space_age() {
            quality::arms(server).await?;
        }
        look::cases(server).await?;
        println!("FAR STOCK TEST PASSED: the look only");
        return Ok(());
    }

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
        .lua("__ai-engineer-nayfall__ local rec=storage.engineers[0] for _,g in ipairs(mod('goals').list(rec.id)) do if g.status~='CANCELLED' then mod('goals').cancel(rec.id,g) end end rcon.print(1)")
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
        halt(server).await?;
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
        check_eq!(
            "far-stock/craft",
            asked.result["started"],
            json!(LOOKING),
            "{label}: it was asked before the base was looked through"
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
    // nothing to craft from says nothing near has more, nor do a few chests farther off. (The chest is emptied after the first of them.)
    for (label, wood, spot, said_so) in [
        (
            "part",
            8,
            "{35,-30}",
            // (The far chest holds wood, but not the 392: it isn't walked to for part of them.)
            "Crafted 4 of 200, short 392 wood: nothing near has more, nor do a few chests farther off",
        ),
        (
            "some",
            8,
            "{-35,-30}",
            "Crafted 4 of 200, short 392 wood: nothing near has more, nor do a few chests farther off",
        ),
        (
            "none",
            0,
            "{-40,-20}",
            "Can't craft wooden-chest, short 400 wood: nothing near has more, nor do a few chests farther off",
        ),
    ] {
        halt(server).await?;
        let emptied = if label == "part" {
            ""
        } else {
            "game.surfaces[1].find_entity('steel-chest',{100.5,0.5}).clear_items_inside() "
        };
        // (The game refuses to remove none, and the rest of the line wouldn't run.)
        let drop = match 8 - wood {
            0 => String::new(),
            n => format!("rec.entity.remove_item{{name='wood',count={n}}} "),
        };
        server
            .lua(&format!("{ready}{emptied}{drop}storage.events={{}} rec.entity.teleport({spot}) rcon.print(1)"))
            .await?;
        let held = "rcon.print(game.surfaces[1].find_entity('steel-chest',{100.5,0.5}).get_item_count('wood'))";
        let before = server.lua(held).await?;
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
        check_eq!(
            "far-stock/craft",
            server.lua(held).await?,
            before,
            "{label}: what the far chest holds is left there"
        );
    }
    craft_while_looking(server, &game, ready).await?;
    // A job of somebody's running: it is told so, as when what to fetch is known, and nothing is made.
    halt(server).await?;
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
    halt(server).await?;

    // A chest that asks for things is no source: left alone, and said so.
    let said = server
        .lua("__ai-engineer-nayfall__ local s=game.surfaces[1] local c=s.create_entity{name='requester-chest',position={-100.5,0.5},force='player',raise_built=true} c.insert{name='coal',count=300} local rec=storage.engineers[0] local B=mod('base_supply') local r,why=B.far(rec,'coal',20) rcon.print(tostring(#r==0)..' '..tostring(why~=nil)..' '..tostring(B.tell_due(rec,'coal'))..' '..tostring(B.tell_due(rec,'coal')))")
        .await?;
    check!(
        "far-stock/refused",
        said.trim() == "true true true false",
        "a requester chest is refused and reported, once in a while ({said})"
    );

    // How long one look takes with thousands of chests standing: a hit and a miss.
    let ms = server
        .lua("__ai-engineer-nayfall__ local s=game.surfaces[1] local n=0 for x=-128,127,2 do for y=20,66,2 do local c=s.create_entity{name='wooden-chest',position={x+0.5,y+0.5},force='player'} if c then n=n+1 c.insert{name='iron-plate',count=50} end end end local rec=storage.engineers[0] storage.standing=nil local B=mod('base_supply') local function none() return false end local miss=helpers.create_profiler() B.far(rec,'uranium-ore',20) miss.stop() local hit=helpers.create_profiler() B.far(rec,'iron-plate',20) hit.stop() rcon.print({'',n,' chests; nothing holds it: ',miss,'; all hold it, none fed: ',hit})")
        .await?;
    println!("far look: {ms}");

    // Off: by hand, as before.
    server
        .lua("__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=false} local rec=storage.engineers[0] local e=rec.entity for _,n in ipairs({'wood','small-electric-pole','wooden-chest'}) do e.remove_item{name=n,count=10000} end for _,g in ipairs(mod('goals').list(rec.id)) do if g.status~='CANCELLED' then mod('goals').cancel(rec.id,g) end end for _,i in ipairs({{'assembling-machine-1',4},{'inserter',8},{'iron-plate',600},{'copper-plate',100}}) do e.insert{name=i[1],count=i[2]} end mod('goals').add(rec,'copper-cable',6,'PLAYER') rcon.print(1)")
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
    place_chest(server).await?;
    ingredients::cases(server).await?;
    ore::cases(server).await?;
    named::cases(server).await?;
    theirs::cases(server).await?;
    orders::cases(server).await?;
    game.test_engineer(5, 2, Some("Zed"), Some((3.0, 0.0)))
        .await?;
    gate::cases(server).await?;
    works::cases(server).await?;
    choice::cases(server).await?;
    chests::cases(server).await?;
    second::cases(server).await?;
    said::cases(server).await?;
    walks::cases(server).await?;
    asked::cases(server).await?;
    working::cases(server).await?;
    coal::cases(server).await?;
    trips::cases(server).await?;
    if space_age() {
        quality::cases(server).await?;
    } else {
        crate::case::skip("far-stock: quality", "needs TEST_SPACE_AGE=1");
    }
    look::cases(server).await?;
    ghosts::cases(server).await?;
    put::cases(server).await?;
    gone::cases(server).await?;
    resumed::cases(server).await?;
    farther::cases(server).await?;
    unread::cases(server).await?;
    prep::cases(server).await?;
    getting::cases(server).await?;
    println!("FAR STOCK TEST PASSED");
    Ok(())
}

// (A hand-filled chest of a remembered place holds the only machines of the kind the goal wants, and steel: a build takes what it
// places from there. Steel as an ingredient isn't taken from any chest, so it is only counted.)
const PLACE: &str = "for _,n in ipairs({'logistic-science-pack','steel-processing','automation-2','circuit-network'}) do local q=game.forces.player.technologies[n] for _,p in pairs(q.prerequisites) do p.researched=true end q.researched=true end local rec=storage.engineers[0] local e=rec.entity for _,g in ipairs(mod('goals').list(rec.id)) do if g.status~='CANCELLED' then mod('goals').cancel(rec.id,g) end end e.get_main_inventory().clear() local s=e.surface for _,c in pairs(s.find_entities_filtered{name='iron-chest'}) do c.destroy() end for _,i in ipairs({{'assembling-machine-1',2},{'electronic-circuit',20},{'iron-gear-wheel',20},{'inserter',8},{'small-electric-pole',20},{'wooden-chest',4},{'iron-plate',300}}) do e.insert{name=i[1],count=i[2]} end local c=s.create_entity{name='iron-chest',position={20.5,30.5},force=e.force} c.insert{name='steel-plate',count=20} c.insert{name='assembling-machine-2',count=2} e.teleport({0,10}) rcon.print(1)";

const STEEL: &str = "__ai-engineer-nayfall__ local rec=storage.engineers[0] local s=rec.entity.surface local c=s.find_entity('iron-chest',{20.5,30.5}) local o={} o.chest=c.get_item_count('assembling-machine-2') o.have={mod('outside').have(rec,'steel-plate'),mod('outside').have(rec,'assembling-machine-2')} o.to_hand={mod('poles').stock(rec)('steel-plate'),mod('poles').stock(rec)('assembling-machine-2')} o.machines=s.count_entities_filtered{name='assembling-machine-2'} o.goals={} for _,g in ipairs(mod('goals').list(rec.id)) do if g.status~='CANCELLED' then o.goals[#o.goals+1]={status=g.status,reason=g.reason} end end o.doing=tostring(rec.job and rec.job.describe) o.why=tostring(rec.auto and rec.auto.status) rcon.print(helpers.table_to_json(o))";

async fn place_chest(server: &Server) -> R<()> {
    let game = server.game("test-app");
    let mut seen = Vec::new();
    for on in [true, false] {
        halt(server).await?;
        server
            .lua(&format!("__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={{value={on}}} {PLACE}"))
            .await?;
        game.tool_ok(
            "memory",
            json!({"action":"place","name":"depot","x":20,"y":30}),
        )
        .await?;
        // (The lists are kept for half a second.)
        tokio::time::sleep(Duration::from_secs(1)).await;
        let before = server.lua_json(STEEL).await?;
        server
            .lua("__ai-engineer-nayfall__ mod('goals').add(storage.engineers[0],'iron-stick',60,'PLAYER') rcon.print(1)")
            .await?;
        let mut after = server.lua_json(STEEL).await?;
        for _ in 0..90 {
            if after["machines"].as_u64() > Some(0) {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            after = server.lua_json(STEEL).await?;
        }
        println!("place chest, production {on}: {before} then {after}");
        seen.push((on, before, after));
        server
            .lua("__ai-engineer-nayfall__ for _,m in pairs(game.surfaces[1].find_entities_filtered{name='assembling-machine-2'}) do m.destroy() end rcon.print(1)")
            .await?;
    }
    for (on, before, after) in seen {
        check!(
            "far-stock/place",
            before["have"] == json!([20, 2]) && before["to_hand"] == json!([20, 2]),
            "production {on}: what is counted as here is what a build can take ({before})"
        );
        check!(
            "far-stock/place",
            after["chest"].as_u64() < Some(2) && after["machines"].as_u64() > Some(0),
            "production {on}: the machine comes out of the place's chest and stands ({after})"
        );
    }
    Ok(())
}
