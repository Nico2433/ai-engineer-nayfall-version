//! (Not committed: what one choice of a source costs.)
use super::super::util::wait_ticks;
use crate::R;
use crate::server::Server;
const PRE: &str = "__ai-engineer-nayfall__ local s,f=game.surfaces[1],game.forces.player local rec=storage.engineers[0] local e=rec.entity local B,S=mod('base_supply'),mod('supply') ";
pub(super) async fn cases(server: &Server) -> R<()> {
    for on in [false, true] {
        server.lua(&format!("{PRE} settings.global['ai-engineer-use-force-production']={{value={on}}} for _,x in pairs(s.find_entities_filtered{{area={{{{-160,-70}},{{160,71}}}}}}) do if x.type~='character' then x.destroy() end end storage.base_supply=nil storage.standing=nil storage.pads=nil rec.own_view=nil rec.given_view=nil rec.memory=nil rec.built={{}} e.clear_items_inside() e.teleport({{0,0}}) \
          for x=0,24 do for y=0,24 do local m=s.create_entity{{name='stone-furnace',position={{x*3-36,y*3-36}},force=f}} if m then m.get_output_inventory().insert{{name='iron-plate',count=3}} if (x+y)%4==0 then rec.built[m.unit_number]=m end end end end \
          for i=0,199 do local c=s.create_entity{{name='wooden-chest',position={{70.5+(i%20)*3,-60.5+math.floor(i/20)*3}},force=f}} if c then c.insert{{name='iron-plate',count=40}} if i%4==0 then rec.built[c.unit_number]=c c.insert{{name='copper-plate',count=30}} end end end B.ready(rec) rcon.print(table_size(rec.built))")).await?;
        for _ in 0..30 {
            wait_ticks(server, 60).await?;
            if server
                .lua(&format!("{PRE} rcon.print(tostring(B.ready(rec)))"))
                .await?
                .trim()
                == "true"
            {
                break;
            }
        }
        for (what, item, n) in [
            ("own covers", "iron-plate", 2),
            ("many small", "iron-plate", 60),
            ("more than near", "iron-plate", 3000),
            ("far own only", "copper-plate", 20),
            ("far own together", "copper-plate", 200),
            ("nobody has it", "steel-plate", 5),
        ] {
            wait_ticks(server, 700).await?;
            for look in ["first", "again"] {
                let out = server.lua(&format!("{PRE} B.reservations(s) local p=helpers.create_profiler() local a=S.find(rec,'{item}','normal',{n}) p.stop() local st={{}} local q=helpers.create_profiler() local left=S.take_steps(rec,'{item}',{n},st) q.stop() rcon.print({{'','{look}: find ',p,' (tier ',a and type(a)=='table' and a.tier or tostring(a),'); take_steps ',q,' (',#st,' steps, short ',left,')'}})")).await?;
                println!("cost | on={on} | {what} | {}", out.trim());
            }
        }
    }
    Ok(())
}
