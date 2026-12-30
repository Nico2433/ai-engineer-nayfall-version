//! A goal that needs research, on a base somebody else of the same force built: powered labs chained by inserters and
//! plates in fed chests, and an engineer with nothing of its own. It researches in those labs and builds none; with the
//! force's production off it leaves them alone and says why, and what is missing is never "no steam engine" while one stands.
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::{R, check};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn run() -> R<()> {
    with_server("base-labs", StartOptions::port(ports::BASE_LABS), body).await
}

const BASE: &str = concat!(
    "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{area={{-70,-70},{70,70}}}) do e.destroy() end ",
    "local t={} for x=-70,70 do for y=-70,70 do t[#t+1]={name='grass-1',position={x,y}} end end s.set_tiles(t) ",
    "local f=game.forces.player local function need(t) for _,p in pairs(t.prerequisites) do need(p) p.researched=true end end need(f.technologies['logistic-science-pack']) ",
    "local function put(name,x,y,dir) local e=s.create_entity{name=name,position={x,y},direction=dir,force=f} assert(e,name) return e end ",
    "put('electric-energy-interface',4,2) put('steam-engine',-30.5,-30.5) ",
    "for _,x in ipairs({6.5,12.5,16.5}) do put('small-electric-pole',x,2.5) end ",
    "for _,x in ipairs({10.5,14.5,18.5}) do put('lab',x,0.5) end ",
    // (An inserter's direction is the side it picks from: west, so packs go on eastwards.)
    "for _,x in ipairs({12.5,16.5}) do put('inserter',x,0.5,defines.direction.west) end ",
    // (A red science assembler with nothing to make it from, by an inserter into the head of the chain: nothing comes from it.)
    "put('assembling-machine-1',6.5,0.5).set_recipe('automation-science-pack') put('inserter',8.5,0.5,defines.direction.west) ",
    "for i,plate in ipairs({'iron-plate','copper-plate'}) do local y=8+3*i put('stone-furnace',8,y) ",
    "put('burner-inserter',9.5,y-0.5,defines.direction.west) put('steel-chest',10.5,y-0.5).insert{name=plate,count=4000} end ",
    "rcon.print('ok')",
);

/// The base's labs and what the engineer's goal says.
const LOOK: &str = concat!(
    "__ai-engineer-nayfall__ local rec=storage.engineers[0] local s=rec.entity.surface local o={labs=0,packs={},engines=0} ",
    "local labs=s.find_entities_filtered{type='lab'} table.sort(labs,function(a,b) return a.position.x<b.position.x end) ",
    "for _,l in ipairs(labs) do o.labs=o.labs+1 o.packs[#o.packs+1]=l.get_inventory(defines.inventory.lab_input).get_item_count('automation-science-pack') end ",
    "o.progress=game.forces.player.research_progress ",
    "o.researched=game.forces.player.technologies['logistic-science-pack'].researched ",
    "local g for _,x in ipairs(mod('goals').list(rec.id)) do if x.status~='CANCELLED' and x.item=='logistic-science-pack' then g=x end end ",
    "if g then o.status=g.status o.reason=tostring(g.reason) end ",
    "o.doing=tostring(rec.job and rec.job.describe) o.why=tostring(rec.auto and rec.auto.status) rcon.print(helpers.table_to_json(o))",
);

/// Packs in a chest of its own 150 tiles off, fetched for a lab: as they lie, and once an order had put them there.
const FAR: &str = concat!(
    "__ai-engineer-nayfall__ local rec=storage.engineers[0] local e=rec.entity local s,P=e.surface,'automation-science-pack' ",
    "for _,g in ipairs(mod('goals').list(rec.id)) do g.status='CANCELLED' end mod('jobs').cancel(rec) rec.auto=nil e.remove_item{name=P,count=1000} e.teleport({0,0}) ",
    "s.request_to_generate_chunks({0,150},1) s.force_generate_chunk_requests() ",
    "local c=s.create_entity{name='steel-chest',position={0.5,150.5},force=e.force} c.insert{name=P,count=40} rec.built=rec.built or {} rec.built[c.unit_number]=c storage.far_chest=c rcon.print(1)",
);
const FETCH: &str = concat!(
    "__ai-engineer-nayfall__ local rec=storage.engineers[0] local P,c='automation-science-pack',storage.far_chest rec.own_view=nil ",
    "local takes,left={},{} local n,unread=mod('cells').fetch(rec,P,10,takes) ",
    "if unread then rcon.print(helpers.table_to_json({unread=true})) return end ",
    "mod('put_away').mark(rec,c,P) local m=mod('cells').fetch(rec,P,10,left) rcon.print(helpers.table_to_json({n,#takes,m,#left}))",
);

/// Then end to end: a lab of its own on the base's power, a research, the autopilot on, and the only packs in that far chest.
const RESEARCH: &str = concat!(
    "__ai-engineer-nayfall__ local rec=storage.engineers[0] local e=rec.entity local f=e.force local P='automation-science-pack' ",
    "rec.put_away=nil e.remove_item{name=P,count=1000} storage.far_chest.clear_items_inside() storage.far_chest.insert{name=P,count=40} ",
    "local lab=e.surface.create_entity{name='lab',position={6.5,5.5},force=f} mod('built').add(rec,lab) storage.own_lab=lab ",
    "f.research_queue={} f.add_research('gun-turret') mod('bridge_chat').set_busy(rec.id,true) rec.auto.past_opening=true rcon.print(1)",
);
const RESEARCHED: &str = "__ai-engineer-nayfall__ local rec=storage.engineers[0] local P='automation-science-pack' local f=rec.entity.force rcon.print(helpers.table_to_json({chest=storage.far_chest.get_item_count(P),lab=storage.own_lab.get_item_count(P),done=f.technologies['gun-turret'].researched,progress=f.research_progress,why=tostring(rec.auto and rec.auto.status)}))";

const ADD: &str = "__ai-engineer-nayfall__ local rec=storage.engineers[0] rec.adopted=true mod('goals').add(rec,'logistic-science-pack',10,'PLAYER') rcon.print(1)";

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

fn text(v: &Value) -> String {
    format!("{} | {} | {}", v["reason"], v["why"], v["doing"])
}

async fn body(server: &Server) -> R<()> {
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    server.lua(BASE).await?;
    let game = server.game("test-app");
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;

    // The force's production off, and no spare power: the base's labs are left alone, and the reason is the true one.
    server
        .lua("__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=false} for _,x in pairs(game.surfaces[1].find_entities_filtered{name='electric-energy-interface'}) do x.power_production=0 x.energy=0 end rcon.print(1)")
        .await?;
    server.lua("game.speed=10").await?;
    server.lua(ADD).await?;
    let off = until(server, 30, |v| v["status"] == json!("BLOCKED")).await?;
    println!("production off, no power: {off}");
    let said = text(&off);
    check!(
        "base-labs/off",
        off["labs"] == json!(3) && off["packs"] == json!([0, 0, 0]),
        "the base's labs are untouched and none is built ({off})"
    );
    check!(
        "base-labs/off",
        !said.contains("there's no steam engine")
            && said.contains("no spare power")
            && said.contains("none of the base's"),
        "it says what is really missing ({said})"
    );

    // Still off, with power: it puts a lab of its own on the base's network (it has no engine), and leaves the base's alone.
    server
        .lua("__ai-engineer-nayfall__ for _,x in pairs(game.surfaces[1].find_entities_filtered{name='electric-energy-interface'}) do x.power_production=1000000 end local rec=storage.engineers[0] for _,g in ipairs(mod('goals').list(rec.id)) do g.status='CANCELLED' end for _,i in ipairs({{'lab',1},{'small-electric-pole',5},{'automation-science-pack',5}}) do rec.entity.insert{name=i[1],count=i[2]} end rcon.print(1)")
        .await?;
    server.lua(ADD).await?;
    let own = until(server, 90, |v| v["progress"].as_f64().unwrap_or(0.0) > 0.0).await?;
    println!("production off, power: {own}");
    let base_untouched = server
        .lua("__ai-engineer-nayfall__ local n=0 for _,x in ipairs({10.5,14.5,18.5}) do local l=game.surfaces[1].find_entity('lab',{x,0.5}) n=n+l.get_inventory(defines.inventory.lab_input).get_item_count() end rcon.print(n)")
        .await?;
    check!(
        "base-labs/own",
        own["labs"] == json!(4)
            && own["progress"].as_f64().unwrap_or(0.0) > 0.0
            && base_untouched.trim() == "0",
        "its own lab on the base's power researches, the base's are untouched ({own}, {base_untouched} packs in them)"
    );

    // On: the goal researches in the base's labs, packs into the head of the chain, and builds none.
    // (Its own lab is taken away, and what it had done with it.)
    server
        .lua("__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=true} local rec=storage.engineers[0] for _,g in ipairs(mod('goals').list(rec.id)) do g.status='CANCELLED' end for _,l in ipairs(game.surfaces[1].find_entities_filtered{type='lab'}) do if (rec.built or {})[l.unit_number] then l.destroy() end end rec.entity.remove_item{name='automation-science-pack',count=1000} game.forces.player.research_progress=0 rcon.print(1)")
        .await?;
    server.lua(ADD).await?;
    let used = until(server, 90, |v| {
        v["progress"].as_f64().unwrap_or(0.0) > 0.0 || v["researched"] == json!(true)
    })
    .await?;
    println!("production on: {used}");
    check!(
        "base-labs/on",
        used["labs"] == json!(3)
            && (used["progress"].as_f64().unwrap_or(0.0) > 0.0
                || used["researched"] == json!(true)),
        "it researches in the base's labs and builds none ({used})"
    );

    // And on through the goal's next stages, as far as it gets.
    let end = until(server, 240, |v| {
        v["status"] == json!("BLOCKED") || v["status"] == json!("COMPLETE")
    })
    .await?;
    println!("the goal's end: {end}");
    check!(
        "base-labs/goal",
        end["researched"] == json!(true) && end["status"] == json!("COMPLETE"),
        "green science is researched and automated ({end})"
    );
    server.lua(FAR).await?;
    // (The search for what stands far off is kept 600 ticks.)
    tokio::time::sleep(Duration::from_secs(3)).await;
    // (Asked as a lab round asks: again at once while the base isn't read.)
    let mut far = server.lua_json(FETCH).await?;
    for _ in 0..50 {
        if far["unread"] != json!(true) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        far = server.lua_json(FETCH).await?;
    }
    check!(
        "base-labs/far",
        far == json!([10, 1, 0, 0]),
        "packs 150 tiles off in its own chest are fetched, and left once an order had put them there ({far})"
    );
    server.lua(RESEARCH).await?;
    let mut got = server.lua_json(RESEARCHED).await?;
    for _ in 0..120 {
        if got["chest"] != json!(40) && (got["lab"] != json!(0) || got["done"] == json!(true)) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        got = server.lua_json(RESEARCHED).await?;
    }
    println!("research from 150 tiles off: {got}");
    check!(
        "base-labs/research",
        got["chest"] != json!(40) && (got["lab"] != json!(0) || got["done"] == json!(true)),
        "with the autopilot on, its lab gets the packs that lie 150 tiles off ({got})"
    );
    println!("BASE LABS TEST PASSED");
    Ok(())
}
