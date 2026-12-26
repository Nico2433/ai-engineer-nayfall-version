//! A coal mine without a chest: burner drills that feed each other, and drills on a belt that is backed up. Both are the base's
//! production; the drills keep running and what the belt feeds never runs dry.
use super::super::util::wait_ticks;
use super::working::FIELD;
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::{Value, json};

const RING: &str = concat!(
    "for x=20,27 do for y=20,27 do s.create_entity{name='coal',position={x+0.5,y+0.5},amount=5000} end end ",
    "local D=defines.direction for _,d in ipairs({{22,22,D.east},{24,22,D.south},{24,24,D.west},{22,24,D.north}}) do ",
    "put('burner-mining-drill',d[1],d[2],d[3]).insert{name='coal',count=50} end rcon.print(1)",
);

// (Four drills along a belt of thirty tiles; at its far end an inserter feeds a furnace. The least that ever lay there is kept.)
const LINE: &str = concat!(
    "for x=18,32 do for y=18,24 do s.create_entity{name='coal',position={x+0.5,y+0.5},amount=5000} end end local D=defines.direction ",
    "put('electric-energy-interface',14,18) put('medium-electric-pole',16.5,18.5) put('medium-electric-pole',22.5,18.5) put('medium-electric-pole',28.5,18.5) ",
    "for i=0,3 do put('electric-mining-drill',20.5+3*i,21.5,D.south) end for i=0,29 do put('transport-belt',18.5+i,23.5,D.east) end ",
    "put('burner-inserter',47.5,24.5,D.north).insert{name='coal',count=5} put('stone-furnace',47,26).insert{name='iron-ore',count=50} ",
    "LEAST=nil local jobs=mod('job/jobs') local tick=COAL_TICK or jobs.tick COAL_TICK=tick ",
    "jobs.tick=function(ev) tick(ev) if LEAST then local b=game.surfaces[1].find_entity('transport-belt',{47.5,23.5}) if b then LEAST=math.min(LEAST,b.get_item_count('coal')) end end end rcon.print(1)",
);

const LOOK: &str = concat!(
    "__ai-engineer-nayfall__ local rec=storage.engineers[0] local s=rec.entity.surface local o={held=rec.entity.get_item_count('coal'),busy=rec.job~=nil,least=LEAST} ",
    "local src,why=mod('production/supply').find(rec,'coal','normal',40) if type(src)=='table' then o.kind=src.kind o.avail=src.avail else o.kind=src or 'none' end ",
    "o.fuel={} for _,d in ipairs(s.find_entities_filtered{type='mining-drill',force='player'}) do if d.burner then o.fuel[#o.fuel+1]=d.get_fuel_inventory().get_item_count('coal') end if d.status==defines.entity_status.waiting_for_space_in_destination then o.waiting=(o.waiting or 0)+1 end end ",
    "o.belt=0 for _,b in ipairs(s.find_entities_filtered{type='transport-belt',force='player'}) do o.belt=o.belt+b.get_item_count('coal') end rcon.print(helpers.table_to_json(o))",
);

async fn look(server: &Server) -> R<Value> {
    server.lua_json(LOOK).await
}

/// Until the base around the engineer has been looked through.
async fn seen(server: &Server, done: impl Fn(&Value) -> bool) -> R<Value> {
    let mut v = look(server).await?;
    for _ in 0..30 {
        if done(&v) {
            break;
        }
        wait_ticks(server, 120).await?;
        v = look(server).await?;
    }
    Ok(v)
}

async fn errand(server: &Server, count: u32) -> R<Value> {
    server
        .lua(&format!("__ai-engineer-nayfall__ mod('jobs').start(storage.engineers[0],'supply',{{item='coal',count={count}}}) rcon.print(1)"))
        .await?;
    seen(server, |v| v["busy"] == json!(false)).await
}

pub(super) async fn cases(server: &Server) -> R<()> {
    server.lua(&format!("{FIELD}{RING}")).await?;
    // (45: what the look round it says, fifty less the five each keeps. The look over the whole surface knows it sooner.)
    let ring = seen(server, |v| v["kind"] == "ring" && v["avail"] == json!(45)).await?;
    println!("coal, a ring: {ring}");
    check_eq!(
        "far-stock/coal",
        ring["kind"],
        json!("ring"),
        "burner drills that feed each other are a source ({ring})"
    );
    let took = errand(server, 100).await?;
    println!("coal, taken from the ring: {took}");
    let fuel = took["fuel"].as_array().cloned().unwrap_or_default();
    check!(
        "far-stock/coal",
        took["held"].as_u64() >= Some(100)
            && fuel.len() == 4
            && fuel.iter().all(|n| n.as_u64() >= Some(4)),
        "a hundred coal, every drill with fuel left ({took})"
    );

    server.lua(&format!("{FIELD}{LINE}")).await?;
    wait_ticks(server, 300).await?;
    let filling = seen(server, |v| v["kind"] != "scanning").await?;
    println!("coal, the belt is filling: {filling}");
    check!(
        "far-stock/coal",
        filling["waiting"].is_null() && filling["kind"] == json!("none"),
        "a belt that isn't backed up is no source ({filling})"
    );
    let full = seen(server, |v| v["waiting"] == json!(4) && v["kind"] == "line").await?;
    println!("coal, the belt is backed up: {full}");
    check!(
        "far-stock/coal",
        full["kind"] == json!("line") && full["avail"].as_u64() >= Some(4),
        "backed up, it is one ({full})"
    );
    server
        .lua("__ai-engineer-nayfall__ LEAST=1000 rcon.print(1)")
        .await?;
    let line = errand(server, 20).await?;
    println!("coal, taken off the belt: {line}");
    let taken = line["held"].as_u64().unwrap_or(0);
    check!(
        "far-stock/coal",
        taken >= 12 && line["belt"].as_u64() >= Some(full["belt"].as_u64().unwrap_or(0) / 2),
        "a round along the drills, no more than half of what lies there ({line})"
    );
    wait_ticks(server, 1200).await?;
    let after = look(server).await?;
    println!("coal, twenty seconds on: {after}");
    check!(
        "far-stock/coal",
        after["least"].as_u64() >= Some(1),
        "where the belt feeds a furnace there was coal all along ({after})"
    );
    // (The same mine built by an engineer is its own; with the setting off none of it is anyone's.)
    server
        .lua("__ai-engineer-nayfall__ local rec=storage.engineers[0] rec.built=rec.built or {} for _,b in ipairs(rec.entity.surface.find_entities_filtered{type='transport-belt',force='player'}) do rec.built[b.unit_number]=b end storage.base_supply=nil rcon.print(1)")
        .await?;
    let own = seen(server, |v| v["kind"] != "scanning").await?;
    check_eq!(
        "far-stock/coal",
        own["kind"],
        json!("none"),
        "a line an engineer built isn't the base's ({own})"
    );
    server
        .lua("__ai-engineer-nayfall__ mod('job/jobs').tick=COAL_TICK COAL_TICK=nil LEAST=nil storage.engineers[0].built={} rcon.print(1)")
        .await?;
    Ok(())
}
