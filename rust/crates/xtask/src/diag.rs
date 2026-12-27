//! The diagnostics: each starts a server on a **copy** of a save (the save itself is never opened), pauses
//! it and prints what it finds, the same text the TS commands print. `cargo xtask diag base <save>`, `lines <save>`, `red <save>`,
//! `spot <save> <x> <y> [radius]`, `joblog <save>`, and `supply <save>`, which measures: it unpauses, and times what finding items
//! costs there (`OWNER_MODS`: the save's mods folder, only read).
mod supply;

use crate::R;
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use std::path::PathBuf;
use std::time::Duration;

/// The save to look into: an existing file (it is only ever copied).
fn save_path(arg: Option<&&str>) -> R<PathBuf> {
    let p = PathBuf::from(
        arg.ok_or("give the save to look into: cargo xtask diag <base|lines|red|spot> <save.zip>")?,
    );
    let meta = p.metadata().map_err(|e| format!("{}: {e}", p.display()))?;
    if !meta.is_file() {
        return Err(format!("{} isn't a file", p.display()));
    }
    std::path::absolute(&p).map_err(|e| e.to_string())
}

pub async fn run(which: &str, args: &[&str]) -> R<()> {
    let save = save_path(args.first())?;
    let port = match which {
        "base" => ports::DIAG,
        "lines" => ports::DIAG_2,
        "red" => ports::DIAG_3,
        "spot" => ports::DIAG_4,
        "joblog" => ports::DIAG_5,
        "supply" => ports::DIAG_6,
        other => return Err(format!("unknown diagnostic {other:?}")),
    };
    let spot = if which == "spot" {
        let num = |i: usize, name: &str| -> R<f64> {
            args.get(i)
                .ok_or(format!("spot needs {name}"))
                .and_then(|v| {
                    v.parse::<f64>()
                        .map_err(|_| format!("{name} isn't a number: {v}"))
                })
        };
        Some((
            num(1, "x")?,
            num(2, "y")?,
            args.get(3)
                .map(|v| {
                    v.parse::<f64>()
                        .map_err(|_| format!("radius isn't a number: {v}"))
                })
                .transpose()?
                .unwrap_or(3.0),
        ))
    } else {
        None
    };
    let mut options = StartOptions::port(port);
    options.save = Some(save);
    if which == "supply" {
        options.mods_from = std::env::var_os("OWNER_MODS").map(PathBuf::from);
        options.ready_timeout = Some(Duration::from_secs(900));
    }
    with_server(
        &format!("diag-{which}"),
        options,
        async |server: &Server| {
            server.lua("rcon.print(\"ok\")").await?;
            server
                .lua("game.tick_paused=true rcon.print('paused')")
                .await?;
            match which {
                "base" => base(server).await,
                "supply" => supply::run(server).await,
                "lines" => lines(server).await,
                "red" => red(server).await,
                "joblog" => {
                    // (The ring of job changes the mod keeps, and what the engineer is doing: for a job that vanished.)
                    let out = server
                        .mod_lua("local r=storage.engineers[0] local j=r.job rcon.print(table.concat(storage.job_log or {}, '\\n')..'\\nnow: '..game.tick..' job '..tostring(j and j.kind)..' entity valid '..tostring(r.entity and r.entity.valid)..' last_end '..serpent.line(r.last_end)..' died '..tostring(r.died_on)..' corpse '..tostring(r.corpse ~= nil))")
                        .await?;
                    println!("{out}");
                    Ok(())
                }
                _ => {
                    let (x, y, r) = spot.expect("parsed above");
                    spot_at(server, x, y, r).await
                }
            }
        },
    )
    .await
}

async fn base(server: &Server) -> R<()> {
    let out = server
        .mod_lua(concat!(
            "local rec for _,r in pairs(storage.engineers) do rec=r end local s=rec.entity.surface local out={} ",
            "local names={} for k,v in pairs(defines.entity_status) do names[v]=k end ",
            "local drills={} for _,d in pairs(rec.built) do if d.valid and d.type==\"mining-drill\" then ",
            "local left=0 for _,r in ipairs(s.find_entities_filtered{type=\"resource\",area={{d.position.x-2.5,d.position.y-2.5},{d.position.x+2.5,d.position.y+2.5}}}) do left=left+r.amount end ",
            "drills[#drills+1]=d.name..\" @\"..math.floor(d.position.x)..\",\"..math.floor(d.position.y)..\" \"..tostring(names[d.status])..\" ore left \"..left end end ",
            "out[#out+1]=\"DRILLS (\"..#drills..\"):\\n  \"..table.concat(drills,\"\\n  \") ",
            "local fs={} for _,f in pairs(rec.built) do if f.valid and f.type==\"furnace\" then local src=f.get_inventory(defines.inventory.crafter_input) ",
            "fs[#fs+1]=f.name..\" @\"..math.floor(f.position.x)..\",\"..math.floor(f.position.y)..\" \"..tostring(names[f.status])..\" in:\"..(src and src.get_item_count() or 0) end end ",
            "out[#out+1]=\"FURNACES (\"..#fs..\"):\\n  \"..table.concat(fs,\"\\n  \") ",
            "local g=rec.auto and rec.auto.ore_plan out[#out+1]=\"ore plan site \"..serpent.line(g and g.site)..\" done \"..tostring(g and g.done) ",
            "out[#out+1]=\"research: \"..tostring(rec.entity.force.current_research and rec.entity.force.current_research.name) ",
            "out[#out+1]=\"engineer inv: \"..serpent.line(rec.entity.get_main_inventory().get_contents()) ",
            "local plan = mod('plan') ",
            "local m = plan and plan.machine_for(plan.context(rec.entity.force), \"smelting\") out[#out+1]=\"smelting machine: \"..tostring(m and m.proto.name)..\" built \"..tostring(m and m.built) ",
            "rcon.print(table.concat(out,\"\\n\"))",
        ))
        .await?;
    println!("{out}");
    Ok(())
}

const AP_REC: &str =
    "local ap = mod('autopilot') local rec for _,r in pairs(storage.engineers) do rec=r end ";

async fn lines(server: &Server) -> R<()> {
    let first = server
        .mod_lua(&format!(
            "{AP_REC}local w=ap.survey(rec) storage.diag_work=ap.lines_plan(rec,w) rec.auto.lines_work=storage.diag_work rcon.print(helpers.table_to_json({{lines=storage.diag_work.lines, keep=storage.diag_work.keep, center=storage.diag_work.center, ug=storage.diag_work.ug, nest=storage.diag_work.nest, why=storage.diag_work.why}}))"
        ))
        .await?;
    println!("{first}");
    for _ in 0..400 {
        let r = server
            .mod_lua(&format!("{AP_REC}local work=rec.auto.lines_work for i=1,20 do if work.done then break end ap.lines_step(rec) end rcon.print(work.done and \"done\" or work.stage)"))
            .await?;
        if r.trim() == "done" {
            break;
        }
    }
    let last = server
        .mod_lua(&format!(
            "{AP_REC}{}",
            concat!(
                "local work=rec.auto.lines_work local out={why=work.why, stale=work.stale, steps=work.steps, site_count=work.site_count, plan=work.plan and work.plan.site, clear=work.plan and work.plan.clear, removable=table_size(work.removable or {}), lines={}} ",
                "for _,l in ipairs(work.lines) do out.lines[#out.lines+1]={ore=l.ore, anchor=l.anchor, out=l.field and l.field.out, out_dir=l.field and l.field.out_dir} end ",
                "out.sites={} for _,s in ipairs(work.sites or {}) do out.sites[#out.sites+1]={x0=s.x0,y0=s.y0,score=s.score,entries=s.entries} end rcon.print(helpers.table_to_json(out))",
            )
        ))
        .await?;
    println!("{last}");
    Ok(())
}

async fn red(server: &Server) -> R<()> {
    let out = server
        .mod_lua(concat!(
            "local ap, goals = mod('autopilot'), mod('goals') ",
            "local owner, rec for o,r in pairs(storage.engineers) do owner, rec=o, r end local s=rec.auto local out={} ",
            "out[#out+1]=\"keep_busy \"..tostring((storage.keep_busy or {})[owner])..\" science_lanes \"..serpent.line(s.science_lanes)..\" fails move:science \"..tostring(s.fails[\"move:science\"]) ",
            "for _,g in ipairs(goals.runnable(rec, true)) do out[#out+1]=g.id..\" \"..tostring(g.item)..\" \"..g.status..\" block \"..tostring(g.block~=nil)..\" bus \"..serpent.line(g.block and g.block.bus)..\" science \"..serpent.line(g.block and g.block.science)..\" slot keys \"..serpent.line(s.bus_slots) end ",
            "local fr=s.ore_plan and s.ore_plan.frame out[#out+1]=\"frame \"..serpent.line(fr and {x0=fr.x0,y0=fr.y0,X=fr.X,m=fr.m}) ",
            "local w=ap.survey(rec) out[#out+1]=\"w.science \"..#(w.science or {})..\" labs \"..#(w.labs or {})..\" inserters \"..#(w.inserters or {}) ",
            "out[#out+1]=\"skipped \"..serpent.line(s.skipped) ",
            "rcon.print(table.concat(out,\"\\n\"))",
        ))
        .await?;
    println!("{out}");
    Ok(())
}

async fn spot_at(server: &Server, x: f64, y: f64, r: f64) -> R<()> {
    let out = server
        .mod_lua(&format!(
            "local goals = mod('goals') local owner, rec for o,r in pairs(storage.engineers) do owner, rec=o, r end local s=rec.auto local out={{}} local P={{x={x},y={y}}} local R={r} {}",
            concat!(
                "local near=function(p) return math.abs(p.x-P.x)<=R and math.abs(p.y-P.y)<=R end ",
                "for _,e in pairs(rec.entity.surface.find_entities_filtered{position=P,radius=R}) do if e.type~=\"resource\" then ",
                "out[#out+1]=\"ENTITY \"..e.name..\" @\"..e.position.x..\",\"..e.position.y..\" dir \"..e.direction..\" ours \"..tostring((rec.built or {})[e.unit_number or -1]~=nil) end end ",
                "local fr=s.ore_plan and s.ore_plan.frame out[#out+1]=\"frame \"..serpent.line(fr and {x0=fr.x0,y0=fr.y0,X=fr.X,m=fr.m})..\" slots \"..serpent.line(s.bus_slots) ",
                "for _,pl in ipairs(s.ore_plan and s.ore_plan.places or {}) do if near(pl[2].position) then out[#out+1]=\"ORE PLAN \"..pl[1]..\" @\"..serpent.line(pl[2].position) end end ",
                "for _,g in ipairs(goals.list(owner)) do local b=g.block out[#out+1]=\"GOAL \"..g.id..\" \"..tostring(g.item)..\" \"..g.status..\" slot \"..tostring(b and b.bus and b.bus.slot) ",
                "for _,pl in ipairs(b and b.bus and b.bus.places or {}) do if near(pl[2].position) then out[#out+1]=\"  bus part \"..pl[1]..\" @\"..serpent.line(pl[2].position) end end ",
                "if b and b.area then out[#out+1]=\"  area \"..serpent.line(b.area) end end ",
                "rcon.print(table.concat(out,\"\\n\"))",
            )
        ))
        .await?;
    println!("{out}");
    Ok(())
}
