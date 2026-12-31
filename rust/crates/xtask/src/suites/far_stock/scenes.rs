//! Scenes beside a second engineer, Zed, of another player: a clean field, a setup, one order or one thing the first engineer does by itself,
//! and what is left where and was said once it is done.
use super::super::util::wait_ticks;
use crate::server::Server;
use crate::{R, check};
use serde_json::Value;

pub(super) const PRE: &str = concat!(
    "__ai-engineer-nayfall__ local s,f=game.surfaces[1],game.forces.player local rec,Z=storage.engineers[0],storage.engineers[2] local e=rec.entity ",
    "local B,J,M,S=mod('base_supply'),mod('jobs'),mod('memory'),mod('supply') ",
    "local function put(name,x,y,dir) local b=s.create_entity{name=name,position={x,y},direction=dir,force=f} assert(b,name) return b end ",
    "local function own(r,m) r.built[m.unit_number]=m return m end ",
    "local function chest(x,y,item,n,kind) local c=put(kind or 'steel-chest',x,y) if n then c.insert{name=item,count=n} end return c end ",
    "local function fed(x,y,item,n,kind) put('transport-belt',x-2,y) put('burner-inserter',x-1,y,defines.direction.west) return chest(x,y,item,n,kind) end ",
    "local function made(x,y,item,n) local m=put('stone-furnace',x,y) m.get_output_inventory().insert{name=item,count=n} return m end ",
    "local function at(x,y,item) local n=0 for _,m in ipairs(s.find_entities_filtered{position={x,y},type={'container','furnace','logistic-container','cargo-landing-pad','car'}}) do n=n+m.get_item_count(item or 'iron-plate') end return n end ",
    // (A chest of its own that its burner drill on stone fills.)
    "local function drilled(x,y,item,n) for dx=-4,-1 do for dy=-1,1 do s.create_entity{name='stone',position={x+dx,y+dy},amount=5000} end end own(rec,put('burner-mining-drill',x-1.5,y+0.5,defines.direction.east)) return own(rec,chest(x,y,item,n)) end ",
    "local function trips(x,y,plan) return (plan or OUT):find('\"x\":'..x..',\"y\":'..y,1,true)~=nil or (plan or OUT):find('\"y\":'..y..',\"x\":'..x,1,true)~=nil end ",
    "local function thing(x,y) return s.find_entities_filtered{position={x,y},type={'container','furnace','logistic-container'}}[1] end ",
    "local function ping(x,y) storage.request_points[0]={{x=x,y=y,surface=s.name,tick=game.tick,by='message',index=rec.owner}} rec.given_view=nil end ",
    "local function tool(name,args) local ok,r=pcall(mod('tools').run,0,name,args) SAID=ok and '' or (type(r)=='table' and r.message or tostring(r)) end ",
);

pub(super) const CLEAN: &str = concat!(
    // (Recipes a scene switched off or on are as the research has them again, whether it passed or not.)
    "for _,q in pairs(f.recipes) do q.enabled=q.prototype.enabled end f.reset_technology_effects() ",
    "for _,r in ipairs({rec,Z}) do pcall(J.cancel,r) end ",
    // (Out to 400: a scene's far chest stands at 300, and left there it is stone a later scene is asked about.)
    "for _,x in pairs(s.find_entities_filtered{area={{-700,-100},{400,100}}}) do if x.type~='character' then x.destroy() end end ",
    "for _,r in ipairs({rec,Z}) do r.built={} for _,k in ipairs({'built_index','built_info','memory','job','crafts','starter','held_order','given_view','own_view','auto','shown','marked','no_drills','speaker'}) do r[k]=nil end r.entity.clear_items_inside() end ",
    "storage.base_supply=nil storage.find_index=nil storage.pads=nil storage.standing=nil storage.keep_busy={} storage.goals={} storage.drill_fed=nil storage.sources_seen=nil storage.fuel_for=nil storage.fuel_items=nil storage.events={} storage.pings=nil storage.request_points={} storage.find_index=nil SAID='' ",
    // (And free of a Stop: the cases that share this world call `stop`, and what is started by `jobs.start` isn't the next thing to it.)
    "for _,r in ipairs({rec,Z}) do mod('stopped').let_go(r) end ",
    // (Every engineer: the ones a case made for itself, 770 and 771, stay, and went for a stack of plates to restock their kit in the
    // middle of another scene.)
    "for _,r in pairs(storage.engineers) do if r~=rec and r~=Z then pcall(J.cancel,r) end r.defense={kit_on=false} end e.teleport({0,0}) Z.entity.teleport({3,20}) ",
    // (Those out of the way too: one left standing where a scene builds is in that scene.)
    "for id,r in pairs(storage.engineers) do if r~=rec and r~=Z and r.entity and r.entity.valid then r.entity.teleport({-6-2*(id%4),20}) end end ",
);

const NOW: &str = "local why=SAID for _,x in ipairs(storage.events) do if x.kind=='job_done' or x.kind=='job_failed' then why=helpers.table_to_json(x.data) end end local said=why or '' ";

pub(super) struct Scene {
    pub(super) name: &'static str,
    /// "Take from the force's production".
    pub(super) on: bool,
    pub(super) setup: &'static str,
    pub(super) act: &'static str,
    /// Lua run every 5 ticks while the job goes on (`T`: a table that stays between them; with `T.drilling` it goes on while drills are
    /// being looked for too, which is no job; and while `T.looking`, a look through the base, which is none either).
    pub(super) meanwhile: &'static str,
    /// Lua expressions that must be true at the end (`said`: the job's result, or the refusal).
    pub(super) want: &'static [&'static str],
}

/// The base looked through round the engineer.
pub(super) async fn ready(server: &Server) -> R<()> {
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

async fn play(server: &Server, scene: &Scene) -> R<Vec<String>> {
    let on = scene.on;
    server
        .lua(&format!(
            "{PRE}{CLEAN} settings.global['ai-engineer-use-force-production']={{value={on}}} T={{}} {} B.ready(rec) rcon.print(1)",
            scene.setup
        ))
        .await?;
    ready(server).await?;
    // (On the game's own clock too: a poll that comes late, on a loaded machine, is past the moment a scene waits for.)
    server
        .lua(&format!(
            "{PRE} {} script.on_nth_tick(5, function() {} end) rcon.print(1)",
            scene.act, scene.meanwhile
        ))
        .await?;
    for i in 0..240 {
        wait_ticks(server, 30).await?;
        let busy = server
            .lua(&format!(
                "{PRE} {} rcon.print(tostring(rec.job~=nil or e.crafting_queue_size>0 or T.drilling~=nil and rec.starter~=nil or T.looking==true))",
                scene.meanwhile
            ))
            .await?;
        if i >= 3 && busy.trim() == "false" {
            break;
        }
    }
    server
        .lua(&format!("{PRE} script.on_nth_tick(5, nil) rcon.print(1)"))
        .await?;
    ready(server).await?;
    let mut code = format!("{PRE}{NOW}local bad={{}} ");
    for want in scene.want {
        code += &format!(
            "do local ok,v=pcall(function() return {want} end) if not (ok and v==true) then bad[#bad+1]=[==[{want}]==]..' is '..tostring(v) end end "
        );
    }
    code += "local pack={} for _,c in ipairs(e.get_main_inventory().get_contents()) do pack[#pack+1]=c.count..' '..c.name end rcon.print(helpers.table_to_json({bad=bad,said=said,pack=table.concat(pack,', '),x=math.floor(e.position.x)}))";
    let now: Value = server.lua_json(&code).await?;
    println!(
        "scene | {} | {} | at {} with {} | {}",
        scene.name, now["bad"], now["x"], now["pack"], now["said"]
    );
    Ok(now["bad"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| format!("{}: {}", scene.name, b.as_str().unwrap_or_default()))
        .collect())
}

pub(super) async fn run(server: &Server, case: &str, scenes: &[Scene]) -> R<()> {
    let mut wrong = vec![];
    for scene in scenes {
        wrong.extend(play(server, scene).await?);
    }
    check!(case, wrong.is_empty(), "{wrong:#?}");
    Ok(())
}
