//! Lignumis's burner parts (a drill and chest on peat), the poll's world revision, fuel per machine, what a surface can give natively,
//! and the mod alongside each case's mods.
use super::world::summary;
use super::{parse, re, strs, tool};
use crate::case::{falsy, number};
use crate::game::HARNESS_PROTOCOL;
use crate::planets::World;
use crate::suites::util::{expected_catalog, list, num, tpl};
use crate::{R, check, check_eq, check_match};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::sleep;

fn q(s: &str) -> String {
    json!(s).to_string()
}

/// `JSON.stringify({x, y})`: whole numbers without a fraction.
fn xy((x, y): (f64, f64)) -> Value {
    let mut v = json!({"x": x, "y": y});
    engineer_core::wire::normalize(&mut v);
    v
}

// What a surface can ever give (imports.native), and the plan built on it, before any research. Obsidiax crafts scrap from scrap rock
// bacteria, but recycling counts only for raw things: no iron ore through scrap and concrete recycling, so its gears' plates come from
// rock bacteria (iron-bacteria-raw, unlocked by obsidiax-welcome), never from ore. Fulgora's mined scrap still recycles into iron ore.
pub(super) async fn check_native(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/native";
    let native = w
        .lua(r##"__ai-engineer-nayfall__ local I = mod('imports') local e = storage.engineers[0].entity local chk = I.checker(e.force, e.surface, e.position) rcon.print(tostring(chk.native("iron-ore")) .. " " .. tostring(chk.native("scrap")))"##)
        .await?;
    if name == "fulgora" {
        check_eq!(
            case,
            native,
            "true true",
            "Fulgora: scrap and iron ore (scrap recycling) are native"
        );
        return Ok("native: iron-ore and scrap on Fulgora".into());
    }
    check_eq!(
        case,
        native,
        "false true",
        "Obsidiax: scrap (from scrap rock bacteria) is native, iron ore isn't"
    );
    let mut out = vec![];
    for goal in ["iron-gear-wheel", "iron-plate"] {
        let r = tool(w, "plan", json!({"goal": goal, "per_minute": 10})).await?;
        let lines = strs(&r["result"]["build"]);
        let all = format!(
            "{} | {}",
            r["result"]["next"]
                .as_str()
                .map_or("undefined".to_string(), String::from),
            lines.join(" | ")
        );
        let making = re(
            r"making iron-plate .*recipe iron-bacteria-raw, recipe not unlocked yet: research obsidiax-welcome",
        )?;
        check!(
            case,
            r["ok"] == json!(true)
                && lines.iter().any(|l| making.is_match(l))
                && r["result"]["next"]
                    .as_str()
                    .is_some_and(|n| n.contains("obsidiax-welcome"))
                && !all.contains("iron-ore"),
            "{goal} plan: plates from iron-bacteria-raw after obsidiax-welcome, never iron ore ({all})"
        );
        out.push(format!("plan {goal}: {all}"));
    }
    Ok(format!(
        "native: iron-ore no, scrap yes; {}",
        out.join("; ")
    ))
}

// B2c: fuel per machine (reach.fuel_for) and the autopilot's spoiling wait.
pub(super) async fn check_fuel(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/fuel";
    let pre = format!(
        r##"__ai-engineer-nayfall__ local R, A = mod('reach'), mod('autopilot') local f, s = game.forces.player, game.surfaces["{}"] "##,
        w.surface
    );
    if name == "gleba-reborn" {
        let out = parse(
            &w.lua(&format!(
                r##"{pre}local o = {{}} o.before = R.fuel_for(prototypes.entity["biolab"], s, f) or "none" f.technologies["agriculture"].researched = true storage.fuel_for = {{}} o.after = R.fuel_for(prototypes.entity["biolab"], s, f) or "none" local rec = storage.engineers[0] rec.entity.insert{{name = "iron-bacteria", count = 20}} local action, why = A.obtain(rec, {{}}, "iron-ore", 5) o.kind = action and action.kind or "none" o.why = why or "" o.spoils = R.spoils_into("iron-ore") rcon.print(helpers.table_to_json(o))"##
            ))
            .await?,
        )?;
        check_eq!(
            case,
            out["after"],
            json!("nutrients"),
            "biolab burns nutrients once they're makeable ({out})"
        );
        check!(
            case,
            !out["why"].as_str().unwrap_or("").contains("bacteria") && out["kind"] == "mine",
            "holding iron bacteria, the autopilot mines ore instead of waiting ({out})"
        );
        check!(
            case,
            !strs(&out["spoils"]).iter().any(|s| s == "iron-bacteria"),
            "nothing bacterial spoils into iron ore"
        );
        return Ok(format!(
            "biolab fuel: {} at the start, {} after agriculture; holding bacteria for iron ore: {}",
            out["before"].as_str().unwrap_or(""),
            out["after"].as_str().unwrap_or(""),
            out["kind"].as_str().unwrap_or("")
        ));
    }
    if name == "obsidiax" {
        let out = parse(
            &w.lua(&format!(
                r##"{pre}local o = {{}} o.before = R.fuel_for(prototypes.entity["obsidiax-foundry"], s, f) or "none" f.technologies["iron-bacteria-basic"].researched = true o.enabled = {{}} for n, r in pairs(prototypes.recipe) do local uses, plate = false, false for _, i in pairs(r.ingredients) do if i.name == "iron-rock-bacteria" or i.name == "copper-rock-bacteria" then uses = true end end for _, p in pairs(r.products) do if p.name == "iron-plate" or p.name == "copper-plate" then plate = true end end if uses and plate and not r.hidden then f.recipes[n].enabled = true o.enabled[#o.enabled + 1] = n end end f.recipes["obsidiax-foundry"].enabled = true storage.fuel_for = {{}} local ctx = R.context(f, s, f.get_spawn_position(s)) o.cube = R.makeable(ctx, "obsidiax-obsidian-cube") o.foundry = R.makeable(ctx, "obsidiax-foundry") o.plate = R.makeable(ctx, "iron-plate") o.after = R.fuel_for(prototypes.entity["obsidiax-foundry"], s, f) or "none" rcon.print(helpers.table_to_json(o))"##
            ))
            .await?,
        )?;
        check_eq!(
            case,
            out["before"],
            json!("none"),
            "nothing fuels the foundry at the start ({out})"
        );
        check_eq!(
            case,
            out["after"],
            json!("obsidiax-obsidian-cube"),
            "the foundry burns obsidian cubes once they're makeable ({out})"
        );
        return Ok(format!(
            "foundry fuel: {} at the start, {} with plates, the foundry and iron-bacteria-basic ({})",
            out["before"].as_str().unwrap_or(""),
            out["after"].as_str().unwrap_or(""),
            strs(&out["enabled"]).join(", ")
        ));
    }
    // Elsewhere, a stone furnace's fuel: coal where there's coal, else the best chemical fuel found.
    let out = w
        .lua(&format!(
            r##"{pre}rcon.print(R.fuel_for(prototypes.entity["stone-furnace"], s, f) or "none")"##
        ))
        .await?;
    if name == "nauvis" {
        check_eq!(case, out, "coal", "a stone furnace burns coal on Nauvis");
    }
    if name == "lignumis" {
        check_eq!(case, out, "peat", "a stone furnace burns peat on Lignumis");
        // Spoiling: what's already spoiling counts, across every precursor, so nothing more is gathered.
        let spoil = w
            .lua(&format!(
                r##"{pre}local rec = storage.engineers[0] local e = rec.entity e.insert{{name = "nutrients", count = 2}} e.insert{{name = "yumako-mash", count = 2}} local a, why = A.obtain(rec, {{furnaces = {{}}}}, "spoilage", 3) e.remove_item{{name = "nutrients", count = 2}} e.remove_item{{name = "yumako-mash", count = 2}} rcon.print(tostring(a == nil) .. "|" .. tostring(why))"##
            ))
            .await?;
        check_eq!(
            case,
            spoil,
            "true|waiting for nutrients to spoil into spoilage",
            "waits on what's spoiling instead of gathering more"
        );
        return Ok(format!(
            "stone furnace fuel: {out}; holding nutrients and yumako-mash, spoilage: {}",
            spoil.split('|').nth(1).unwrap_or("")
        ));
    }
    Ok(format!("stone furnace fuel: {out}"))
}

// Drills feed each other only where what they dig is all fuel (sources.feeds_drills): peat brings wood, which finds the next
// drill's one fuel slot holding peat. Said by the prototype, and shown: a ring of four on peat stops for good.
pub(super) async fn check_peat_ring(w: &World<'_>) -> R<String> {
    let case = "planets/peat-ring";
    let s = q(&w.surface);
    let rule = w
        .lua(concat!(
            "__ai-engineer-nayfall__ local S = mod('sources') local o = {} ",
            "for name, p in pairs(prototypes.entity) do if p.type == 'resource' then for _, x in ipairs(p.mineable_properties.products or {}) do ",
            "if x.name == 'peat' or name == 'coal' then o[name] = S.feeds_drills(name, x.name == 'peat' and 'peat' or 'coal') end end end end ",
            "rcon.print(helpers.table_to_json(o))"
        ))
        .await?;
    let rule = parse(&rule)?;
    let peat = rule
        .as_object()
        .into_iter()
        .flatten()
        .find(|(name, _)| name.as_str() != "coal")
        .map(|(name, v)| (name.clone(), v.clone()));
    check!(
        case,
        peat.as_ref().is_some_and(|(_, v)| *v == json!(false))
            && (rule["coal"].is_null() || rule["coal"] == json!(true)),
        "peat can't feed drills, coal can ({rule})"
    );
    let res = q(&peat.map(|p| p.0).unwrap_or_default());
    w.lua(&tpl(
        r##"local s=game.surfaces[@S@] s.request_to_generate_chunks({300,300},2) s.force_generate_chunk_requests() for _,e in pairs(s.find_entities_filtered{area={{292,292},{310,310}}}) do e.destroy() end for x=-4,5 do for y=-4,5 do s.create_entity{name=@R@,position={300.5+x,300.5+y},amount=100000} end end local d=defines.direction storage.ring={} for i,r in ipairs({{0,0,d.east},{2,0,d.south},{2,2,d.west},{0,2,d.north}}) do storage.ring[i]=s.create_entity{name="burner-mining-drill",position={300+r[1],300+r[2]},direction=r[3],force="player"} end storage.ring[1].insert{name="peat",count=1} game.speed=100 rcon.print("ring")"##,
        &[("S", &s), ("R", &res)],
    ))
    .await?;
    let look = "local o={} for i,d in ipairs(storage.ring) do o[i]={fuel=d.get_fuel_inventory().get_item_count(),status=d.status,mined=math.floor(d.mining_progress*1000)} end o.tick=game.tick rcon.print(helpers.table_to_json(o))";
    // Twenty game minutes, then whether anything still moves over two more.
    let from = number(&w.lua("rcon.print(game.tick)").await?);
    while number(&w.lua("rcon.print(game.tick)").await?) < from + 72000.0 {
        sleep(Duration::from_secs(2)).await;
    }
    let first = parse(&w.lua(look).await?)?;
    while number(&w.lua("rcon.print(game.tick)").await?) < from + 79200.0 {
        sleep(Duration::from_secs(1)).await;
    }
    let second = parse(&w.lua(look).await?)?;
    w.lua("game.speed=1 for _,d in ipairs(storage.ring) do d.destroy() end storage.ring=nil rcon.print(1)")
        .await?;
    let stuck = ["1", "2", "3", "4"].iter().all(|i| {
        first[i]["fuel"].is_number()
            && first[i]["fuel"] == second[i]["fuel"]
            && first[i]["mined"] == second[i]["mined"]
    });
    check!(
        case,
        stuck,
        "the peat ring has stopped ({first} then {second})"
    );
    Ok(format!("peat ring stops for good: {second}"))
}

// A burner drill and a chest on Lignumis's peat (the owner's live report: the model put the chest up and to the side of the drill, where
// it collected nothing, then fed and mined by hand). Placed near the drill, a chest snaps onto the drill's drop position; a drill placed
// with output = "chest" brings its chest to that tile; the result says where the chest is; fueled, the drill fills the chest with peat.
pub(super) async fn check_peat_chest(w: &World<'_>) -> R<String> {
    let case = "planets/peat-chest";
    let s = q(&w.surface);
    let say = |r: &Value| r.to_string();
    w.lua(&tpl(r##"local e=game.surfaces[@S@].find_entities_filtered{type="character"}[1] e.insert{name="burner-mining-drill",count=2} e.insert{name="wooden-chest",count=3} e.insert{name="wood",count=20} e.insert{name="peat",count=20} rcon.print("given")"##, &[("S", &s)])).await?;
    let found = w
        .lua(&tpl(
            r##"local s=game.surfaces[@S@] local e=s.find_entities_filtered{type="character"}[1] local best,bd for _,r in pairs(s.find_entities_filtered{type="resource",position=e.position,radius=200}) do for _,p in pairs(r.prototype.mineable_properties.products or {}) do if p.name=="peat" then local d=(r.position.x-e.position.x)^2+(r.position.y-e.position.y)^2 if not bd or d<bd then best,bd=r,d end end end end rcon.print(best and (best.position.x..","..best.position.y) or "none")"##,
            &[("S", &s)],
        ))
        .await?;
    check!(case, found != "none", "peat near the engineer");
    let (px, py) = {
        let mut it = found.split(',');
        (
            number(it.next().unwrap_or("")),
            number(it.next().unwrap_or("")),
        )
    };
    let drill_at = async |mut x: f64, mut y: f64, extra: Value| -> R<(f64, f64)> {
        for _ in 0..4 {
            let mut args = json!({"item": "burner-mining-drill", "x": x, "y": y});
            for (k, v) in extra.as_object().into_iter().flatten() {
                args[k] = v.clone();
            }
            let r = tool(w, "place", args).await?;
            if r["ok"] == json!(true) {
                return Ok((x, y));
            }
            let m = re(r"Nearest spot fully on [\w-]+: \{\s*x = ([-\d.]+),\s*y = ([-\d.]+)")?
                .captures(r["error"].as_str().unwrap_or(""))
                .map(|m| (m[1].to_string(), m[2].to_string()));
            check!(
                case,
                m.is_some(),
                "a drill on the peat or where to put it ({})",
                say(&r)
            );
            let m = m.unwrap_or_default();
            x = number(&m.0);
            y = number(&m.1);
        }
        Err("no spot fully on peat for a drill".into())
    };
    let wait_for = async |what: &str, code: &str, secs: u32| -> R<String> {
        w.lua("game.speed = 20").await?;
        let mut out = String::new();
        for _ in 0..secs {
            if !out.is_empty() {
                break;
            }
            sleep(Duration::from_millis(1000)).await;
            out = w.lua(code).await?;
            if out == "no" {
                out.clear();
            }
        }
        w.lua("game.speed = 1").await?;
        check!(case, !out.is_empty(), "{what} came up in time");
        Ok(out)
    };
    let drill_code = |x: f64, y: f64| {
        tpl(
            r##"local d=game.surfaces[@S@].find_entities_filtered{name="burner-mining-drill",position={@X@,@Y@},radius=1.6}[1] rcon.print(d and (d.position.x..","..d.position.y..","..d.drop_position.x..","..d.drop_position.y..","..tostring(d.drop_target and d.drop_target.name)) or "no")"##,
            &[("S", &s), ("X", &x), ("Y", &y)],
        )
    };

    // 1. a drill, then a chest asked for up and to the side of it: snapped onto the drop position.
    let first = drill_at(px, py, json!({})).await?;
    let got = wait_for("the drill", &drill_code(first.0, first.1), 150).await?;
    let g: Vec<f64> = got.split(',').map(number).collect();
    let (dx, dy, ox, oy) = (g[0], g[1], g[2], g[3]);
    let tile = (ox.floor() + 0.5, oy.floor() + 0.5);
    let wanted = (dx + 2.5, dy - 2.5);
    let placed = tool(
        w,
        "place",
        json!({"item": "wooden-chest", "x": wanted.0, "y": wanted.1}),
    )
    .await?;
    check!(
        case,
        placed["ok"] == json!(true),
        "the chest place started ({})",
        say(&placed)
    );
    let chest_at = wait_for(
        "the chest",
        &tpl(
            r##"local c=game.surfaces[@S@].find_entities_filtered{name="wooden-chest",position={@TX@,@TY@},radius=0.4}[1] local d=game.surfaces[@S@].find_entities_filtered{name="burner-mining-drill",position={@DX@,@DY@},radius=1.6}[1] rcon.print(c and (c.position.x..","..c.position.y..",fed="..tostring(math.floor(d.drop_position.x)+0.5==c.position.x and math.floor(d.drop_position.y)+0.5==c.position.y)..",target="..tostring(d.drop_target and d.drop_target.name)..",drop="..d.drop_position.x..","..d.drop_position.y) or "no")"##,
            &[("S", &s), ("TX", &tile.0), ("TY", &tile.1), ("DX", &dx), ("DY", &dy)],
        ),
        150,
    )
    .await?;
    check_match!(
        case,
        chest_at,
        r"fed=true,",
        "the chest asked for beside the drill stands at its drop position and receives its output ({chest_at}, tile {:?})",
        tile
    );
    let stray = number(&w.lua(&format!(r##"rcon.print(#game.surfaces[{s}].find_entities_filtered{{name="wooden-chest",position={{{},{}}},radius=0.4}})"##, wanted.0, wanted.1)).await?);
    check_eq!(
        case,
        stray,
        0.0,
        "no chest stands where the model asked for it, off the output"
    );
    // What observe says of the drill's outlet. (Whether it says "receiving" or "mining toward" isn't checked.)
    let outlet = async || -> R<String> {
        let r = tool(w, "observe", json!({"radius": 64})).await?;
        let d = list(&r["result"]["buildings"]).into_iter().find(|b| {
            b["name"] == "burner-mining-drill"
                && (num(&b["position"]["x"]) - dx).abs() < 1.0
                && (num(&b["position"]["y"]) - dy).abs() < 1.0
        });
        check!(case, d.is_some(), "observe lists the drill ({r})");
        let d = d.unwrap_or_default();
        check_match!(
            case,
            d["feeds"].as_str().unwrap_or(""),
            "^wooden-chest ",
            "the drill feeds its chest ({d})"
        );
        Ok(engineer_core::wire::display(d.get("outlet")))
    };
    check_match!(
        case,
        outlet().await?,
        r"^wooden-chest.*not mining: unfueled",
        "installed but unfueled"
    );
    // 2. fueled, the drill fills the chest with peat.
    let fueled = tool(
        w,
        "insert",
        json!({"x": dx, "y": dy, "item": "peat", "count": 5}),
    )
    .await?;
    check!(
        case,
        fueled["ok"] == json!(true),
        "fuel into the drill ({})",
        say(&fueled)
    );
    let peat = wait_for(
        "peat in the chest",
        &tpl(
            r##"local c=game.surfaces[@S@].find_entities_filtered{name="wooden-chest",position={@TX@,@TY@},radius=0.4}[1] local n=c and c.get_item_count("peat") or 0 rcon.print(n>0 and n or "no")"##,
            &[("S", &s), ("TX", &tile.0), ("TY", &tile.1)],
        ),
        150,
    )
    .await?;
    let running = outlet().await?;
    check_match!(
        case,
        running,
        "mining towards wooden-chest",
        "fueled, mining into its chest ({running})"
    );
    // 3. place with output = "chest": the drill and its chest together, the chest at the drop position.
    let second = drill_at(px + 6.0, py, json!({"output": "chest"})).await?;
    let got2 = wait_for(
        "the second drill and its chest",
        &tpl(
            r##"local d=game.surfaces[@S@].find_entities_filtered{name="burner-mining-drill",position={@X@,@Y@},radius=1.6}[1] local c=d and game.surfaces[@S@].find_entities_filtered{name="wooden-chest",position=d.drop_position,radius=0.45}[1] rcon.print(c and "fed" or "no")"##,
            &[("S", &s), ("X", &second.0), ("Y", &second.1)],
        ),
        150,
    )
    .await?;
    check_eq!(
        case,
        got2,
        "fed",
        "the drill placed with output = chest drops into its own chest"
    );
    Ok(format!(
        "chest asked for {} stood at the drop position {}; {peat} peat collected; a drill with output=chest is fed by its chest",
        xy(wanted),
        xy(tile)
    ))
}

// The same placements, safely (review of the chest-snap change): a chest is never snapped to a drill that isn't the engineer's own
// (another engineer's, a player's); a drill with output = "chest" whose output tile is blocked leaves neither the drill nor a chest and
// both items held; the snap compares real output tiles with the coordinates as asked, rotated drills included, and equal distances go
// to the lowest unit number.
pub(super) async fn check_peat_chest_safety(w: &World<'_>) -> R<String> {
    let case = "planets/peat-safety";
    let s = q(&w.surface);
    w.lua(&tpl(r##"local e=game.surfaces[@S@].find_entities_filtered{type="character"}[1] e.insert{name="burner-mining-drill",count=3} e.insert{name="wooden-chest",count=4} e.insert{name="peat",count=10} rcon.print("given")"##, &[("S", &s)])).await?;
    let wait = async |code: &str, secs: u32| -> R<String> {
        w.lua("game.speed = 20").await?;
        let mut out = String::new();
        for _ in 0..secs {
            if !out.is_empty() {
                break;
            }
            sleep(Duration::from_millis(1000)).await;
            out = w.lua(code).await?;
            if out == "no" {
                out.clear();
            }
        }
        w.lua("game.speed = 1").await?;
        Ok(out)
    };

    // 1. A foreign drill (made by script: nobody's engineer built it) with a free output: a chest asked for near it stands where it was asked.
    let foreign = parse(
        &w.lua(&tpl(
            r##"local s=game.surfaces[@S@] local e=s.find_entities_filtered{type="character"}[1] local p=s.find_non_colliding_position("burner-mining-drill",{e.position.x+12,e.position.y+12},30,2) local d=s.create_entity{name="burner-mining-drill",position=p,direction=defines.direction.north,force="player"} rcon.print(helpers.table_to_json({x=d.position.x,y=d.position.y,ox=d.drop_position.x,oy=d.drop_position.y}))"##,
            &[("S", &s)],
        ))
        .await?,
    )?;
    let want = (
        (num(&foreign["ox"]) + 2.4).floor() + 0.5,
        (num(&foreign["oy"]) - 0.7).floor() + 0.5,
    );
    let r1 = tool(
        w,
        "place",
        json!({"item": "wooden-chest", "x": want.0, "y": want.1}),
    )
    .await?;
    check!(
        case,
        r1["ok"] == json!(true),
        "the chest place started ({r1})"
    );
    let stood = wait(
        &tpl(r##"local c=game.surfaces[@S@].find_entities_filtered{name="wooden-chest",position={@X@,@Y@},radius=0.4}[1] rcon.print(c and "yes" or "no")"##, &[("S", &s), ("X", &want.0), ("Y", &want.1)]),
        90,
    )
    .await?;
    check_eq!(
        case,
        stood,
        "yes",
        "the chest stands where it was asked, not on a foreign drill's output tile ({stood}; asked {:?}, foreign drill {foreign}; place said {r1})",
        want
    );
    let taken = number(
        &w.lua(&format!(
            r##"rcon.print(#game.surfaces[{s}].find_entities_filtered{{name="wooden-chest",position={{{},{}}},radius=0.4}})"##,
            num(&foreign["ox"]).floor() + 0.5,
            num(&foreign["oy"]).floor() + 0.5
        ))
        .await?,
    );
    check_eq!(
        case,
        taken,
        0.0,
        "no chest went onto the foreign drill's output tile"
    );

    // 2. output = "chest" with the output tile blocked: nothing is left standing, both items stay held.
    let spot_text = w
        .lua(&tpl(
            r##"local s=game.surfaces[@S@] local e=s.find_entities_filtered{type="character"}[1] local res={} for _,r in pairs(s.find_entities_filtered{type="resource",position=e.position,radius=120}) do for _,pr in pairs(r.prototype.mineable_properties.products or {}) do if pr.name=="peat" then res[math.floor(r.position.x)..","..math.floor(r.position.y)]=true end end end local best for k in pairs(res) do local tx,ty=k:match("(-?%d+),(-?%d+)") tx,ty=tonumber(tx),tonumber(ty) local x,y=tx+1,ty+1 local ok=res[(tx+1)..","..ty] and res[tx..","..(ty+1)] and res[(tx+1)..","..(ty+1)] if ok and #s.find_entities_filtered{position={x,y},radius=4,type={"mining-drill","container"}}==0 and s.can_place_entity{name="burner-mining-drill",position={x,y},force="player"} then local d=(x-e.position.x)^2+(y-e.position.y)^2 if not best or d<best.d then best={x=x,y=y,d=d} end end end rcon.print(best and helpers.table_to_json(best) or "none")"##,
            &[("S", &s)],
        ))
        .await?;
    check!(
        case,
        spot_text != "none",
        "a free spot fully on peat for the blocked-output case"
    );
    let spot = parse(&spot_text)?;
    let probe = parse(
        &w.lua(&tpl(
            r##"local s=game.surfaces[@S@] local d=s.create_entity{name="burner-mining-drill",position={@X@,@Y@},direction=defines.direction.north,force="player"} local t={x=math.floor(d.drop_position.x)+0.5,y=math.floor(d.drop_position.y)+0.5} d.destroy() s.create_entity{name="small-electric-pole",position=t,force="player"} rcon.print(helpers.table_to_json(t))"##,
            &[("S", &s), ("X", &spot["x"]), ("Y", &spot["y"])],
        ))
        .await?,
    )?;
    let count = async |item: &str| -> R<f64> {
        Ok(number(&w.lua(&format!(r##"rcon.print(game.surfaces[{s}].find_entities_filtered{{type="character"}}[1].get_item_count({}))"##, q(item))).await?))
    };
    let before = (
        count("burner-mining-drill").await?,
        count("wooden-chest").await?,
    );
    let r2 = tool(
        w,
        "place",
        json!({"item": "burner-mining-drill", "x": spot["x"], "y": spot["y"], "output": "chest"}),
    )
    .await?;
    check!(
        case,
        r2["ok"] == json!(true),
        "the drill with output chest started ({r2})"
    );
    // (Long enough for the walk and the failing placement.)
    w.lua("game.speed = 20").await?;
    sleep(Duration::from_millis(40000)).await;
    w.lua("game.speed = 1").await?;
    let left = number(&w.lua(&tpl(r##"rcon.print(#game.surfaces[@S@].find_entities_filtered{name="burner-mining-drill",position={@X@,@Y@},radius=1.6})"##, &[("S", &s), ("X", &spot["x"]), ("Y", &spot["y"])])).await?);
    check_eq!(
        case,
        left,
        0.0,
        "no drill is left standing when its chest could not be placed"
    );
    check_eq!(
        case,
        (
            count("burner-mining-drill").await?,
            count("wooden-chest").await?
        ),
        before,
        "both items are still held"
    );
    let pole = number(&w.lua(&tpl(r##"rcon.print(#game.surfaces[@S@].find_entities_filtered{name="small-electric-pole",position={@X@,@Y@},radius=0.4})"##, &[("S", &s), ("X", &probe["x"]), ("Y", &probe["y"])])).await?);
    check_eq!(case, pole, 1.0, "what blocked the tile is untouched");

    // 2b. A tree on the output tile is no block: it's chopped and drill and chest both go in.
    w.lua(&tpl(
        r##"local s=game.surfaces[@S@] for _,p in pairs(s.find_entities_filtered{name="small-electric-pole",position={@X@,@Y@},radius=0.4}) do p.destroy() end assert(s.create_entity{name="tree-01",position={@X@,@Y@}}) rcon.print(1)"##,
        &[("S", &s), ("X", &probe["x"]), ("Y", &probe["y"])],
    ))
    .await?;
    let r3 = tool(
        w,
        "place",
        json!({"item": "burner-mining-drill", "x": spot["x"], "y": spot["y"], "output": "chest"}),
    )
    .await?;
    check!(
        case,
        r3["ok"] == json!(true),
        "the drill with output chest started ({r3})"
    );
    let placed = tpl(
        r##"local s=game.surfaces[@S@] rcon.print(#s.find_entities_filtered{name="burner-mining-drill",position={@X@,@Y@},radius=1.6}..","..#s.find_entities_filtered{name="wooden-chest",position={@CX@,@CY@},radius=0.4})"##,
        &[
            ("S", &s),
            ("X", &spot["x"]),
            ("Y", &spot["y"]),
            ("CX", &probe["x"]),
            ("CY", &probe["y"]),
        ],
    );
    w.lua("game.speed = 20").await?;
    let mut got = String::new();
    for _ in 0..80 {
        got = w.lua(&placed).await?;
        if got == "1,1" {
            break;
        }
        sleep(Duration::from_millis(500)).await;
    }
    w.lua("game.speed = 1").await?;
    check_eq!(
        case,
        got.as_str(),
        "1,1",
        "a tree on the output tile: the drill and its chest both go in"
    );
    // (Taken back, the items too, for what follows.)
    w.lua(&tpl(
        r##"local s=game.surfaces[@S@] local e=s.find_entities_filtered{type="character"}[1] for _,x in pairs(s.find_entities_filtered{name={"burner-mining-drill","wooden-chest"},position={@X@,@Y@},radius=3}) do e.insert{name=x.name,count=1} x.destroy() end rcon.print(1)"##,
        &[("S", &s), ("X", &spot["x"]), ("Y", &spot["y"])],
    ))
    .await?;

    // 3. The snap by real output tiles: drills of the engineer's own record, rotated, and equal distances (the module's own function
    // with a stand-in record).
    let geometry = parse(
        &w.lua(&tpl(
            r##"__ai-engineer-nayfall__ local J = mod('jobs') local s=game.surfaces[@S@] local e=s.find_entities_filtered{type="character"}[1] local proto=prototypes.entity["wooden-chest"] local out={rot={},tie={}} local function tile(d) return {x=math.floor(d.drop_position.x)+0.5,y=math.floor(d.drop_position.y)+0.5} end local function free(dx) local p=s.find_non_colliding_position("burner-mining-drill",{e.position.x+30+dx,e.position.y-30},40,2) return p end for _,dir in ipairs({defines.direction.north,defines.direction.east,defines.direction.south,defines.direction.west}) do local d=s.create_entity{name="burner-mining-drill",position=free(0),direction=dir,force="player"} local rec={entity=e,built={[d.unit_number]=d}} local t=tile(d) local area={{t.x-0.45,t.y-0.45},{t.x+0.45,t.y+0.45}} s.set_tiles({{name=s.get_tile(d.position.x,d.position.y).name,position={math.floor(t.x),math.floor(t.y)}}}) for _,x in pairs(s.find_entities_filtered{area=area}) do if x~=d and x.type~="resource" and x.type~="character" then x.destroy() end end local tree=assert(s.create_entity{name="tree-01",position=t}) local got,why,drill=J.container_at_drill(rec,proto,{x=t.x+0.3,y=t.y-0.2}) out.rot[#out.rot+1]={dir=dir,ok=got~=nil and got.x==t.x and got.y==t.y and drill==d,why=why} tree.destroy() d.destroy() end for round=1,2 do local base=free(10*round) local a,b local function mk(x) return s.create_entity{name="burner-mining-drill",position={base.x+x,base.y},direction=defines.direction.north,force="player"} end if round==1 then a=mk(0) b=mk(3) else b=mk(3) a=mk(0) end local ta,tb=tile(a),tile(b) local mid={x=(ta.x+tb.x)/2,y=(ta.y+tb.y)/2} local rec={entity=e,built={[a.unit_number]=a,[b.unit_number]=b}} local got,_,drill=J.container_at_drill(rec,proto,mid) local low=a.unit_number<b.unit_number and a or b out.tie[#out.tie+1]={round=round,low=drill==low,tile=got~=nil} a.destroy() b.destroy() end rcon.print(helpers.table_to_json(out))"##,
            &[("S", &s)],
        ))
        .await?,
    )?;
    for r in list(&geometry["rot"]) {
        check!(
            case,
            r["ok"] == json!(true),
            "a drill facing {}: a chest asked for near its real output tile snaps to it ({geometry})",
            r["dir"]
        );
    }
    for t in list(&geometry["tie"]) {
        check!(
            case,
            t["low"] == json!(true) && t["tile"] == json!(true),
            "equal distances go to the drill with the lowest unit number, whichever stands left or right ({geometry})"
        );
    }
    Ok("no snap to foreign drills; blocked output leaves nothing and both items held; rotated and equidistant drills snap by real tile".into())
}

// A stone-brick goal on Lignumis is planned with this world's burner parts: no electric network, no trip to Nauvis. (Running it:
// test:planet-goals.)
pub(super) async fn check_burner_plan(w: &World<'_>) -> R<String> {
    let case = "planets/burner-plan";
    let r = tool(w, "goal", json!({"item": "stone-brick", "per_minute": 10})).await?;
    check!(
        case,
        r["ok"] == json!(true) && !falsy(&r["result"]["id"]),
        "a stone-brick goal on Lignumis ({r})"
    );
    let st = tool(
        w,
        "goal",
        json!({"action": "status", "id": r["result"]["id"]}),
    )
    .await?;
    let tasks = strs(&st["result"]["tasks"]);
    tool(
        w,
        "goal",
        json!({"action": "cancel", "id": r["result"]["id"]}),
    )
    .await?;
    check!(
        case,
        !tasks
            .iter()
            .any(|t| t.contains("power: an electric network")),
        "no electric network for burner cells ({})",
        tasks.join(" | ")
    );
    check!(
        case,
        !tasks
            .iter()
            .any(|t| t.contains("research planet-discovery-nauvis")),
        "no trip to Nauvis ({})",
        tasks.join(" | ")
    );
    // gold-plate (Lignumis's machines with fluid energy sources): plan.proto_boxes reads only 2.1's LuaFluidBoxPrototype keys, so the
    // goal is planned instead of raising; and it reads every such machine.
    let mut planned = vec![];
    for (item, per_minute) in [("gold-plate", 10), ("agricultural-tower", 1)] {
        let g = tool(w, "goal", json!({"item": item, "per_minute": per_minute})).await?;
        let said = g.to_string();
        check!(
            case,
            !re(r"doesn't contain key|\.lua:\d+")?.is_match(&said),
            "a {item} goal on Lignumis plans or says why not, no exception ({said})"
        );
        check!(
            case,
            if g["ok"] == json!(true) {
                !falsy(&g["result"]["id"])
            } else {
                !falsy(&g["error"])
            },
            "a {item} goal on Lignumis ({said})"
        );
        if g["ok"] == json!(true) {
            tool(
                w,
                "goal",
                json!({"action": "cancel", "id": g["result"]["id"]}),
            )
            .await?;
        }
        planned.push(format!(
            "{item}: {}",
            if g["ok"] == json!(true) {
                g["result"]["status"]
                    .as_str()
                    .unwrap_or("planned")
                    .to_string()
            } else {
                g["error"].as_str().unwrap_or("").to_string()
            }
        ));
    }
    let boxes = w
        .lua(r##"__ai-engineer-nayfall__ local P = mod('plan') local n, bad = 0, {} for name, p in pairs(prototypes.entity) do if p.fluid_energy_source_prototype then n = n + 1 local ok, err = pcall(P.proto_boxes, p) if not ok then bad[#bad + 1] = name .. ": " .. tostring(err) end end end rcon.print(n .. " " .. table.concat(bad, " | "))"##)
        .await?;
    check_match!(
        case,
        boxes,
        r"^\d+$",
        "proto_boxes reads every machine with a fluid energy source ({boxes})"
    );
    Ok(format!(
        "stone-brick goal planned without power or a trip to Nauvis: {}; {}; {boxes} fluid-energy machines read",
        tasks.join(" | "),
        planned.join("; ")
    ))
}

// The mod alongside each case's mods: it answers hello and keeps its tool catalog. On Lignumis (a start that isn't Nauvis), the game's
// surfaces and planets, and Nauvis's own profile in that game: it still fits the vanilla build order, with iron near the start and a short
// brief; Lignumis doesn't fit it and says it has no iron.
pub(super) async fn check_modded(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/modded";
    let hello = w.game.hello().await?;
    check_eq!(
        case,
        hello["protocol"],
        json!(HARNESS_PROTOCOL),
        "{name}: the mod answers with its mods loaded"
    );
    check_eq!(
        case,
        w.game.tools().await?,
        expected_catalog()?,
        "{name}: the tool catalog is unchanged by other mods"
    );
    if name != "lignumis" {
        return Ok(format!(
            "hello protocol {}, tool catalog unchanged",
            hello["protocol"]
        ));
    }
    let surfaces = w.lua(r#"local n={} for _,s in pairs(game.surfaces) do n[#n+1]=s.name end rcon.print(table.concat(n,","))"#).await?;
    let planets = w.lua(r#"local n={} for name in pairs(game.planets) do n[#n+1]=name end table.sort(n) rcon.print(table.concat(n,","))"#).await?;
    // (A modded start may not have generated Nauvis's land yet.)
    w.lua(r#"game.surfaces["nauvis"].request_to_generate_chunks({0,0},6) game.surfaces["nauvis"].force_generate_chunk_requests() rcon.print(1)"#).await?;
    let nauvis = w.game.world(json!({"surface": "nauvis"})).await?;
    check!(
        case,
        !falsy(&nauvis["world"]["dynamic"]["resources"]["iron-ore"]),
        "nauvis has iron near the start"
    );
    let short = nauvis["brief"].as_str().unwrap_or("");
    check!(
        case,
        short.starts_with(summary("nauvis")) && engineer_core::wire::len(short) <= 160,
        "a short brief for a vanilla start: {short}"
    );
    let moon = w.game.world(json!({"surface": w.surface})).await?;
    check_eq!(
        case,
        moon["world"]["dynamic"]["vanilla_build_order"],
        json!(false),
        "the vanilla build order doesn't fit Lignumis"
    );
    let mb = moon["brief"].as_str().unwrap_or("");
    check!(
        case,
        mb.starts_with(summary("lignumis")) && !mb.contains("iron-ore"),
        "Lignumis says what it has, not what it lacks: {mb}"
    );
    check!(
        case,
        !list(&moon["world"]["static"]["resources"])
            .iter()
            .any(|r| r["name"] == "iron-ore"),
        "no iron ore in Lignumis's map generation"
    );
    Ok(format!(
        "hello protocol {}, tool catalog unchanged; surfaces {surfaces}; planets {planets}; nauvis: iron, vanilla {}, brief \"{short}\"",
        hello["protocol"], nauvis["world"]["dynamic"]["vanilla_build_order"]
    ))
}

// B2b: poll's world_rev stays put across two polls, and moves once research finishes; the static cache survives that, and the dynamic
// part is stale and worked out again by the next world op.
pub(super) async fn check_rev(w: &World<'_>) -> R<String> {
    let case = "planets/rev";
    let ai = format!(
        r#"__ai-engineer-nayfall__ local s = game.surfaces["{}"] "#,
        w.surface
    );
    let entry = "local by = storage.world_dynamic[game.forces.player.index] by = by and by[s.index] local n, stale = 0, 0 for _, c in pairs(by or {}) do n = n + 1 if c.stale then stale = stale + 1 end end ";
    let state = async || -> R<Value> {
        parse(&w.lua(&format!("{ai}{entry}rcon.print(helpers.table_to_json({{static = storage.world_static[s.index] ~= nil, entries = n, stale = stale}}))")).await?)
    };
    w.game.world(json!({})).await?; // (fresh after any research the case's own checks did)
    let r1 = w.game.poll(0).await?["world_rev"].clone();
    let r2 = w.game.poll(0).await?["world_rev"].clone();
    check!(case, r1.is_number(), "poll has world_rev ({r1})");
    check_eq!(case, r2, r1, "world_rev unchanged across two polls");
    let before = state().await?;
    check!(
        case,
        before["static"] == json!(true)
            && num(&before["entries"]) > 0.0
            && num(&before["stale"]) < num(&before["entries"]),
        "cached and fresh before research: {before}"
    );
    let tech = w
        .lua(r##"local f = game.forces.player local names = {} for n, t in pairs(f.technologies) do if t.enabled and not t.researched then names[#names + 1] = n end end table.sort(names) f.technologies[names[1]].researched = true rcon.print(names[1])"##)
        .await?;
    let r3 = w.game.poll(0).await?["world_rev"].clone();
    check!(
        case,
        num(&r3) > num(&r1),
        "world_rev moved after {tech} was researched ({r1} -> {r3})"
    );
    let after = state().await?;
    check!(
        case,
        after["static"] == json!(true)
            && after["stale"] == after["entries"]
            && num(&after["entries"]) > 0.0,
        "static kept, dynamic stale after research: {after}"
    );
    w.game.world(json!({})).await?;
    let again = state().await?;
    check!(
        case,
        again["static"] == json!(true) && num(&again["stale"]) < num(&again["entries"]),
        "the world op worked the dynamic part out again: {again}"
    );
    let r4 = w.game.poll(0).await?["world_rev"].clone();
    Ok(format!(
        "world_rev {r1} -> {r3} after researching {tech} (then {r4}); static cache kept, dynamic recomputed"
    ))
}
