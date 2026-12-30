//! The peat ring and the chest it fills.
use super::*;
use crate::suites::util::wait_ticks;

// Drills feed each other only where what they dig is all fuel (sources.feeds_drills): peat brings wood, which finds the next
// drill's one fuel slot holding peat. Said by the prototype, and shown: a ring of four on peat stops for good.
pub(in super::super::super) async fn check_peat_ring(w: &World<'_>) -> R<String> {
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
    let look = "local o={} for i,d in ipairs(storage.ring) do o[i]={fuel=d.get_fuel_inventory().get_item_count(),mined=math.floor(d.mining_progress*1000),working=d.status==defines.entity_status.working} end o.tick=game.tick rcon.print(helpers.table_to_json(o))";
    const DRILLS: [&str; 4] = ["1", "2", "3", "4"];
    let still = |a: &Value, b: &Value| {
        DRILLS.iter().all(|i| {
            a[i]["fuel"].is_number()
                && a[i]["fuel"] == b[i]["fuel"]
                && a[i]["mined"] == b[i]["mined"]
                && b[i]["working"] == false
        })
    };
    // Looked at every two game minutes (and a few ticks: not a multiple of a mining cycle) until nothing moves, 22 at most.
    let (mut first, mut second) = (Value::Null, parse(&w.lua(look).await?)?);
    for _ in 0..11 {
        wait_ticks(w.server, 7207).await?;
        first = second;
        second = parse(&w.lua(look).await?)?;
        if still(&first, &second) {
            break;
        }
    }
    w.lua("game.speed=1 for _,d in ipairs(storage.ring) do d.destroy() end storage.ring=nil rcon.print(1)")
        .await?;
    // (The ring ran at all: a drill that started with nothing was handed fuel by the one before it.)
    check!(
        case,
        DRILLS[1..]
            .iter()
            .any(|i| num(&second[i]["fuel"]) > 0.0 || num(&second[i]["mined"]) > 0.0),
        "the peat ring ran: a drill fed the next one ({second})"
    );
    check!(
        case,
        still(&first, &second),
        "the peat ring has stopped ({first} then {second})"
    );
    Ok(format!("peat ring stops for good: {second}"))
}

// A burner drill and a chest on Lignumis's peat (the owner's live report: the model put the chest up and to the side of the drill, where
// it collected nothing, then fed and mined by hand). Placed near the drill, a chest snaps onto the drill's drop position; a drill placed
// with output = "chest" brings its chest to that tile; the result says where the chest is; fueled, the drill fills the chest with peat.
pub(in super::super::super) async fn check_peat_chest(w: &World<'_>) -> R<String> {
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
pub(in super::super::super) async fn check_peat_chest_safety(w: &World<'_>) -> R<String> {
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
            r##"__ai-engineer-nayfall__ local J = mod('jobs') local s=game.surfaces[@S@] local e=s.find_entities_filtered{type="character"}[1] local proto=prototypes.entity["wooden-chest"] local out={rot={},tie={}} local function tile(d) return {x=math.floor(d.drop_position.x)+0.5,y=math.floor(d.drop_position.y)+0.5} end local function free(dx) local p=s.find_non_colliding_position("burner-mining-drill",{e.position.x+30+dx,e.position.y-30},40,2) return p end for _,dir in ipairs({defines.direction.north,defines.direction.east,defines.direction.south,defines.direction.west}) do local d=s.create_entity{name="burner-mining-drill",position=free(0),direction=dir,force="player"} local rec={entity=e,built={[d.unit_number]=d}} local t=tile(d) local area={{t.x-0.45,t.y-0.45},{t.x+0.45,t.y+0.45}} s.set_tiles({{name=s.get_tile(d.position.x,d.position.y).name,position={math.floor(t.x),math.floor(t.y)}}}) for _,x in pairs(s.find_entities_filtered{area=area}) do if x~=d and x.type~="resource" and x.type~="character" then x.destroy() end end local tree=assert(s.create_entity{name="tree-01",position=t}) local got,why,drill=J.container_at_drill(rec,proto,{x=t.x+0.3,y=t.y-0.2}) out.rot[#out.rot+1]={dir=dir,ok=got~=nil and got.x==t.x and got.y==t.y and drill==d,why=why and mod('words.init').say(why)} tree.destroy() d.destroy() end for round=1,2 do local base=free(10*round) local a,b local function mk(x) return s.create_entity{name="burner-mining-drill",position={base.x+x,base.y},direction=defines.direction.north,force="player"} end if round==1 then a=mk(0) b=mk(3) else b=mk(3) a=mk(0) end local ta,tb=tile(a),tile(b) local mid={x=(ta.x+tb.x)/2,y=(ta.y+tb.y)/2} local rec={entity=e,built={[a.unit_number]=a,[b.unit_number]=b}} local got,_,drill=J.container_at_drill(rec,proto,mid) local low=a.unit_number<b.unit_number and a or b out.tie[#out.tie+1]={round=round,low=drill==low,tile=got~=nil} a.destroy() b.destroy() end rcon.print(helpers.table_to_json(out))"##,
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
