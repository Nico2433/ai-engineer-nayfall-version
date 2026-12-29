//! From an item to its ore: 10 electronic circuits with nothing but ore and coal in a chest the engineer was given. `craft`,
//! `give`, the build order's gathering and what a set of ghosts lacks all count that ore, and `craft` makes them.
use crate::server::Server;
use crate::{R, check, check_eq};
use serde_json::{Value, json};
use std::time::Duration;

const SETUP: &str = concat!(
    "__ai-engineer-nayfall__ settings.global['ai-engineer-use-force-production']={value=false} ",
    "local q=game.forces.player.technologies['electronics'] for _,p in pairs(q.prerequisites) do p.researched=true end q.researched=true ",
    "local s=game.surfaces[1] local rec=storage.engineers[0] local e=rec.entity ",
    "for _,g in ipairs(mod('goals').list(rec.id)) do if g.status~='CANCELLED' then mod('goals').cancel(rec.id,g) end end ",
    "for _,x in pairs(s.find_entities_filtered{area={{-200,-100},{200,100}}}) do if x.type~='character' then x.destroy() end end ",
    "rec.memory=nil rec.job=nil rec.starter=nil rec.crafts=nil rec.given_view=nil rec.own_view=nil ",
    "rec.crafts=nil if rec.production then rec.production.stash=nil end e.clear_items_inside() e.teleport({0,45}) ",
    "e.insert{name='stone-furnace',count=2} ",
    "for x=0,5 do for y=0,5 do s.create_entity{name='iron-ore',position={-30.5+x,50.5+y},amount=500} ",
    "s.create_entity{name='copper-ore',position={-20.5+x,50.5+y},amount=500} end end storage.sources_seen=nil ",
    "local c=s.create_entity{name='iron-chest',position={6.5,45.5},force=e.force} ",
    "c.insert{name='iron-ore',count=10} c.insert{name='copper-ore',count=15} c.insert{name='coal',count=20} ",
    "mod('memory').designate(rec,c,'build') ",
);

// (The ore each of the four would put in a furnace, or take from the chest.)
const LISTS: &str = concat!(
    "local ORE={['iron-ore']=true,['copper-ore']=true} ",
    "local function ore(steps,action) local n={} for _,t in ipairs(steps or {}) do if t.action==action and ORE[t.item] then n[t.item]=(n[t.item] or 0)+t.count end end ",
    "return (n['copper-ore'] or 0)..' copper, '..(n['iron-ore'] or 0)..' iron' end local o={} ",
    "local J=mod('jobs_shared').facade ",
    "local ok,st,why=pcall(mod('craft_gather').plan,rec,e.force.recipes['electronic-circuit'],10,true) o.craft=ok and st and ore(st,'insert') or serpent.line(st or why) ",
    "local ok2,st2,why2=pcall(J.make_steps,rec,'electronic-circuit',10) o.give=ok2 and st2 and ore(st2,'insert') or serpent.line(why2 or st2) ",
    "local ap=mod('autopilot') local a=ap.H.get_items(rec,ap.survey(rec),{{'electronic-circuit',10}},'case') o.gather=ore(a and a.args and a.args.steps,'take') ",
    "rec.crafts=nil local l={} for i=1,10 do l[i]={item='electronic-circuit',per=1,quality='normal'} end ",
    "local ok4,err=pcall(J.ghost_preflight,rec,l,{x=0,y=45},10,nil) o.ghosts=ok4 and 'no drills wanted' or tostring(type(err)=='table' and err.message or err) rec.starter=nil ",
    "rcon.print(helpers.table_to_json(o))",
);

// Two plates by hand: two ore go into the furnace, not ten.
const TWO_PLATES: &str = concat!(
    "e.clear_items_inside() for _,c in pairs(s.find_entities_filtered{name='iron-chest'}) do c.destroy() end rec.memory=nil rec.given_view=nil ",
    "e.insert{name='stone-furnace',count=1} e.insert{name='coal',count=10} e.insert{name='iron-ore',count=20} ",
    "local ap=mod('autopilot') local a=ap.H.get_items(rec,ap.survey(rec),{{'iron-plate',2}},'case') local n=0 ",
    "for _,t in ipairs(a and a.args and a.args.steps or {}) do if t.action=='insert' and t.item=='iron-ore' then n=n+t.count end end ",
    "rcon.print(helpers.table_to_json({ore=n}))",
);

pub(super) async fn cases(server: &Server) -> R<()> {
    let game = server.game("test-app");
    game.tool("stop", json!({})).await?;
    let got: Value = server.lua_json(&format!("{SETUP}{LISTS}")).await?;
    println!("ore lists: {got}");
    let list = "15 copper, 10 iron";
    check_eq!(
        "far-stock/ore",
        got,
        json!({"craft": list, "give": list, "gather": list, "ghosts": "no drills wanted"}),
        "one list for craft, give, the build order's gathering and ghosts"
    );
    game.tool("stop", json!({})).await?;
    server.lua(&format!("{SETUP}rcon.print(1)")).await?;
    let asked = game
        .tool("craft", json!({"recipe":"electronic-circuit","count":10}))
        .await?;
    println!(
        "craft from ore: {} {} {}",
        asked.ok, asked.result, asked.error
    );
    check!("far-stock/ore", asked.ok, "one job: {}", asked.error);
    let made = "__ai-engineer-nayfall__ local r=storage.engineers[0] rcon.print(r.entity.get_item_count('electronic-circuit')..' '..tostring(r.job==nil)..' '..serpent.line(storage.events))";
    server
        .lua("__ai-engineer-nayfall__ storage.events={} rcon.print(1)")
        .await?;
    let mut said = server.lua(made).await?;
    for _ in 0..90 {
        if said.starts_with("10 true") {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        said = server.lua(made).await?;
    }
    check!(
        "far-stock/ore",
        said.starts_with("10 true"),
        "ten circuits: {said}"
    );
    game.tool("stop", json!({})).await?;
    let two = server.lua_json(&format!("{SETUP}{TWO_PLATES}")).await?;
    check_eq!(
        "far-stock/ore",
        two,
        json!({"ore": 2}),
        "ore for two plates"
    );
    Ok(())
}
