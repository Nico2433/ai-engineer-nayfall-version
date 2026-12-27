//! The scenes of `where-is-it` that stand alone, outside the table: no word is right for them yet. Each prints what came of it,
//! a line of the log tab separated (`alone`, scene, what is told, its value), and fails only when the scene can't be made or
//! nothing at all comes of it.
use super::{CLEAN, PRE, one_line, ready};
use crate::server::Server;
use crate::suites::util::{space_age, wait_ticks};
use crate::{R, case, check};
use serde_json::Value;

/// What ended and how, for the lines.
const ENDS: &str = "local ends={} for _,x in ipairs(storage.events) do if x.kind=='job_done' or x.kind=='job_failed' then ends[#ends+1]=x.kind..' '..helpers.table_to_json(x.data) end end ";

/// Makes the scene on a clean field and waits till the base is looked through.
async fn scene(server: &Server, name: &str, setup: &str) -> R<()> {
    let made = server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value=false}} \
             local ok,err=pcall(function() {setup} end) B.ready(rec) rcon.print(ok and 'ok' or tostring(err))"
        ))
        .await?;
    check!(
        "where-is-it/alone",
        made.trim() == "ok",
        "{name}: its scene could not be made: {made}"
    );
    ready(server).await
}

/// Gives the order, then looks every ten ticks (`look`) till neither engineer has a job.
async fn play(server: &Server, act: &str, look: &str) -> R<()> {
    server.lua(&format!("{PRE} {act} rcon.print(1)")).await?;
    for i in 0..900 {
        wait_ticks(server, 10).await?;
        let busy = server
            .lua(&format!(
                "{PRE} {look} rcon.print(tostring(rec.job~=nil or Mate.job~=nil))"
            ))
            .await?;
        if i >= 9 && busy.trim() == "false" {
            break;
        }
    }
    Ok(())
}

/// Prints the scene's lines; `told` is Lua that fills the table `o`.
async fn tell(server: &Server, name: &str, told: &str) -> R<()> {
    let v: Value = server
        .lua_json(&format!(
            "{PRE} {ENDS} local o={{}} {told} o.ends=table.concat(ends,' || ') rcon.print(helpers.table_to_json(o))"
        ))
        .await?;
    let map = v.as_object().cloned().unwrap_or_default();
    for (k, v) in &map {
        println!("alone\t{name}\t{k}\t{}", one_line(v));
    }
    check!(
        "where-is-it/alone",
        ["ends", "said", "said_mate", "res"]
            .iter()
            .any(|k| !one_line(map.get(*k).unwrap_or(&Value::Null)).is_empty()),
        "{name}: nothing came of it: {v}"
    );
    Ok(())
}

/// Two engineers, one order each, for more together than the nearer chest holds.
async fn two_engineers(server: &Server) -> R<()> {
    let name = "two engineers";
    scene(
        server,
        name,
        "storage.near=chest(12.5,0.5,'iron-plate',20) storage.other=chest(12.5,9.5,'iron-plate',20) \
         for _,r in ipairs({rec,Mate}) do M.set_place(r,'depot',{x=12.5,y=0.5},s.name,r.owner,2) M.set_place(r,'depot two',{x=12.5,y=9.5},s.name,r.owner,2) end \
         storage.to=own(rec,put('wooden-chest',4.5,6.5)) storage.to_mate=own(Mate,put('wooden-chest',4.5,-6.5))",
    )
    .await?;
    // (`asks`: how often a list of takes was planned again, wherever in the job it is kept.)
    let look = "T.asks=T.asks or {0,0} local function deep(t,d) local n=0 if type(t)~='table' or d>6 then return n end \
                for k,v in pairs(t) do if k=='asks' and type(v)=='number' then n=math.max(n,v) elseif type(v)=='table' then n=math.max(n,deep(v,d+1)) end end return n end \
                for i,r in ipairs({rec,Mate}) do T.asks[i]=math.max(T.asks[i],deep(r.job,0)) end";
    // (Slowly: a second walk of a few tiles is over between two looks at the suite's speed, and its count with it.)
    server.lua("game.speed=1 rcon.print(1)").await?;
    play(
        server,
        "T.asks={0,0} local function ask(id,y) local ok,r=pcall(TL.run,id,'insert',{item='iron-plate',count=15,x=4.5,y=y}) return ok and helpers.table_to_json(r) or (type(r)=='table' and r.message or tostring(r)) end \
         SAID=ask(0,6.5) RES=ask(Mate.id,-6.5)",
        look,
    )
    .await?;
    server.lua("game.speed=20 rcon.print(1)").await?;
    tell(
        server,
        name,
        "o.said=SAID o.said_mate=RES o.asks=T.asks[1] o.asks_mate=T.asks[2] \
         o.got=storage.to.get_item_count('iron-plate') o.got_mate=storage.to_mate.get_item_count('iron-plate') \
         o.left_near=storage.near.get_item_count('iron-plate') o.left_other=storage.other.get_item_count('iron-plate')",
    )
    .await
}

/// A blueprint's parts in a quality that lies in a remembered place: what the bill says, and what the ghosts job then does.
async fn other_quality(server: &Server) -> R<()> {
    let name = "quality in a remembered place";
    scene(
        server,
        name,
        "storage.near=chest(12.5,0.5,'transport-belt',20,'uncommon') M.set_place(rec,'depot',{x=12.5,y=0.5},s.name,rec.owner,6) \
         for x=4,8 do s.create_entity{name='entity-ghost',inner_name='transport-belt',quality='uncommon',position={x+0.5,-8.5},force=f} end",
    )
    .await?;
    play(
        server,
        "local short,cannot=mod('blueprint_place').bill(rec,{{name='transport-belt',count=5,quality='uncommon'}}) \
         T.bill=helpers.table_to_json({short=short,cannot=cannot}) tool('build_ghosts',{x=6,y=-8,radius=5})",
        "",
    )
    .await?;
    tell(
        server,
        name,
        "o.said=SAID o.res=RES o.bill=T.bill o.left=storage.near.get_item_count({name='transport-belt',quality='uncommon'}) \
         o.built=s.count_entities_filtered{name='transport-belt',quality='uncommon'} o.ghosts=s.count_entities_filtered{name='entity-ghost'}",
    )
    .await
}

/// A few cheap things a long way off.
async fn few_far_off(server: &Server) -> R<()> {
    let name = "five plates 300 off";
    scene(
        server,
        name,
        "storage.near=chest(300.5,0.5,'iron-plate',20) M.designate(rec,storage.near,'build')",
    )
    .await?;
    play(
        server,
        "tool('give',{item='iron-plate',count=5,engineer='Mate'})",
        "",
    )
    .await?;
    tell(
        server,
        name,
        "o.said=SAID o.res=RES o.got=Mate.entity.get_item_count('iron-plate') o.left=storage.near.get_item_count('iron-plate') \
         o.x=math.floor(e.position.x)",
    )
    .await
}

pub(super) async fn run(server: &Server) -> R<()> {
    two_engineers(server).await?;
    if space_age() {
        other_quality(server).await?;
    } else {
        case::skip(
            "where-is-it: a quality in a remembered place",
            "needs TEST_SPACE_AGE=1",
        );
    }
    few_far_off(server).await
}
