//! Keep-busy's build order: on a normal generated map, the engineer works through the starting base by
//! itself (no AI): the burner base, its growth, steam power, a lab and red science research, then ore lines, the bus and green
//! science. Runs the game sped up: `SPEED` (30), `MAX_MINUTES` (150), `USE_BASE=1` (with ai-engineer-use-force-production on).
use super::util::{env_num, failures_since, num, text, watch_failures};
use crate::harness::with_server;
use crate::server::{Server, StartOptions};
use crate::{R, check, check_eq, check_match};
use regex::Regex;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub async fn run() -> R<()> {
    with_server("autopilot", StartOptions::default(), body).await
}

/// Game minutes the build order may say the same thing before the test counts it as stuck.
const STALL_MINUTES: f64 = 20.0;

/// The engineer's character when stuck: where it is, what it's mining, and how full its inventory is.
const CHARACTER: &str = concat!(
    r#"local ch=game.surfaces[1].find_entities_filtered{type="character"}[1] if not ch then rcon.print("none") return end "#,
    r#"local inv=ch.get_main_inventory() local items={} for _,it in pairs(inv.get_contents()) do items[#items+1]=it.name.."="..it.count end "#,
    r#"local m=ch.mining_state rcon.print(helpers.table_to_json({position=ch.position,free_slots=inv.count_empty_stacks(),"#,
    r#"mining=m.mining,mining_at=m.position,selected=ch.selected and ch.selected.name or "",walking=ch.walking_state.walking,items=table.concat(items," ")}))"#,
);

/// What the engineer has built, by role (read from the game, not from the build order's own notes).
const COUNT: &str = concat!(
    r#"local s=game.surfaces[1] local c={pair_iron=0,pair_copper=0,coal=0,stone=0,drills=0,furnaces=0,fuel_low=0} "#,
    r#"for _,d in pairs(s.find_entities_filtered{name="burner-mining-drill"}) do c.drills=c.drills+1 "#,
    r#"local t=d.drop_target local r=d.mining_target and d.mining_target.name or "" "#,
    r#"if (d.get_fuel_inventory().get_item_count()) < 1 then c.fuel_low=c.fuel_low+1 end "#,
    r#"if t and t.name:find("furnace") then if r=="iron-ore" then c.pair_iron=c.pair_iron+1 elseif r=="copper-ore" then c.pair_copper=c.pair_copper+1 end "#,
    r#"elseif t and t.type=="mining-drill" then c.coal=c.coal+1 elseif t and t.type=="container" then c.stone=c.stone+1 end end "#,
    r#"c.furnaces=#s.find_entities_filtered{name="stone-furnace"} c.engines=#s.find_entities_filtered{name="steam-engine"} c.steamed=0 c.engines_on=0 "#,
    r#"for _,g in pairs(s.find_entities_filtered{name="steam-engine"}) do local f=g.get_fluid(1) if f and f.amount>0 then c.steamed=c.steamed+1 end "#,
    r#"if g.is_connected_to_electric_network() then c.engines_on=c.engines_on+1 end end "#,
    r#"local labs=s.find_entities_filtered{name="lab"} c.labs=#labs c.powered=labs[1] and labs[1].is_connected_to_electric_network() or false "#,
    r#"local f=game.forces.player c.researched={} for _,n in pairs({"automation","logistics","electric-mining-drill"}) do if f.technologies[n].researched then c.researched[#c.researched+1]=n end end "#,
    r#"c.research=f.current_research and f.current_research.name or "" "#,
    r#"local function nx(d) local t=d.drop_target return t and t.valid and t.type=="mining-drill" and t or nil end c.looped=0 c.ring=0 c.broken=0 "#,
    r#"for _,d in pairs(s.find_entities_filtered{name="burner-mining-drill"}) do if nx(d) then local cur,len=nx(d),1 "#,
    r#"while cur and cur~=d and len<=8 do cur=nx(cur) len=len+1 end "#,
    r#"if cur==d then c.looped=c.looped+1 if len==4 then c.ring=c.ring+1 end else c.broken=c.broken+1 end end end "#,
    r#"c.pipes=#s.find_entities_filtered{name="pipe"} c.science=false "#,
    r#"for _,i in pairs(s.find_entities_filtered{name="inserter"}) do local p,t=i.pickup_target,i.drop_target "#,
    r#"if p and p.name=="assembling-machine-1" and t and t.type=="lab" and p.is_connected_to_electric_network() then c.science=true end end "#,
    r#"c.science_gears=false c.science_chests=0 for _,i in pairs(s.find_entities_filtered{name="inserter"}) do local p,t=i.pickup_target,i.drop_target "#,
    r#"local tr=t and t.type=="assembling-machine" and t.get_recipe() if tr and tr.name=="automation-science-pack" then "#,
    r#"local pr=p and p.type=="assembling-machine" and p.get_recipe() if pr and pr.name=="iron-gear-wheel" and i.is_connected_to_electric_network() then c.science_gears=true end "#,
    r#"if p and p.type=="container" then c.science_chests=c.science_chests+1 end "#,
    r#"elseif tr and tr.name=="iron-gear-wheel" and p and p.type=="container" then c.science_chests=c.science_chests+1 end end "#,
    r#"local ch=s.find_entities_filtered{type="character"}[1] c.gears=ch and ch.get_item_count("iron-gear-wheel") or 0 "#,
    r#"c.coal_belt=false for _,i in pairs(s.find_entities_filtered{name="inserter"}) do local p,t=i.pickup_target,i.drop_target "#,
    r#"if p and p.type=="transport-belt" and t and t.type=="boiler" and i.is_connected_to_electric_network() then c.coal_belt=true end end "#,
    r#"c.turrets=0 c.turret_ammo=0 for _,t in pairs(s.find_entities_filtered{name="gun-turret"}) do c.turrets=c.turrets+1 c.turret_ammo=c.turret_ammo+t.get_item_count("firearm-magazine") end "#,
    r#"c.mine=0 c.estone=0 for _,d in pairs(s.find_entities_filtered{name="electric-mining-drill"}) do local t=d.drop_target local r=d.mining_target and d.mining_target.name "#,
    r#"if t and t.type=="container" then if r=="stone" then c.estone=c.estone+1 else c.mine=c.mine+1 end end end "#,
    r#"c.boilers=#s.find_entities_filtered{name="boiler"} "#,
    r#"local fedb={} c.belt_boilers=0 for _,i in pairs(s.find_entities_filtered{name="inserter"}) do local p,t=i.pickup_target,i.drop_target "#,
    r#"if p and p.type=="transport-belt" and t and t.type=="boiler" and not fedb[t.unit_number] then fedb[t.unit_number]=true c.belt_boilers=c.belt_boilers+1 end end "#,
    r#"local lf={} c.line_furnaces=0 c.line_plates=0 c.science_units=0 for _,i in pairs(s.find_entities_filtered{type="inserter"}) do local p,t=i.pickup_target,i.drop_target "#,
    r#"if p and p.type=="transport-belt" and t and t.name:find("furnace") and not lf[t.unit_number] then lf[t.unit_number]=true c.line_furnaces=c.line_furnaces+1 end "#,
    r#"if p and p.type=="transport-belt" and t and t.type=="container" then c.line_plates=c.line_plates+t.get_item_count("iron-plate")+t.get_item_count("copper-plate") end "#,
    r#"if p and p.type=="assembling-machine" and t and t.type=="lab" then c.science_units=c.science_units+1 end "#,
    r#"if p and p.type=="transport-belt" and t and t.type=="lab" then c.belt_labs=(c.belt_labs or 0)+1 end end "#,
    r#"c.line_drills=0 for _,d in pairs(s.find_entities_filtered{name="electric-mining-drill"}) do local r=d.mining_target and d.mining_target.name "#,
    r#"if (r=="iron-ore" or r=="copper-ore") and s.find_entities_filtered{position=d.drop_position,radius=0.3,type="transport-belt"}[1] then c.line_drills=c.line_drills+1 end end "#,
    r#"c.belt_drills=0 for _,d in pairs(s.find_entities_filtered{name="electric-mining-drill"}) do "#,
    r#"if s.find_entities_filtered{position=d.drop_position,radius=0.3,type="transport-belt"}[1] then c.belt_drills=c.belt_drills+1 end end "#,
    r#"c.edrills=#s.find_entities_filtered{name="electric-mining-drill"} c.belts=0 c.belt_coal=0 c.epairs=0 "#,
    r#"for _,d in pairs(s.find_entities_filtered{name="electric-mining-drill"}) do local t=d.drop_target if t and t.name:find("furnace") and d.is_connected_to_electric_network() then c.epairs=c.epairs+1 end end "#,
    r#"for _,b in pairs(s.find_entities_filtered{name="transport-belt"}) do c.belts=c.belts+1 "#,
    r#"for l=1,2 do c.belt_coal=c.belt_coal+b.get_transport_line(l).get_item_count("coal") end end "#,
    r#"rcon.print(helpers.table_to_json(c))"#,
);

/// Technologies researched in labs (not unlocked by doing things).
const LAB_TECHS: &str = "local n=0 for _,t in pairs(game.forces.player.technologies) do if t.researched and not t.prototype.research_trigger then n=n+1 end end rcon.print(n)";

fn f(c: &Value, key: &str) -> f64 {
    num(&c[key])
}

fn flag(c: &Value, key: &str) -> bool {
    !crate::case::falsy(&c[key])
}

/// `researched` as a list (an empty Lua table serializes as {}).
fn researched(c: &Value) -> Vec<String> {
    c["researched"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v.as_str().unwrap_or("").to_string())
        .collect()
}

/// Biters destroy one of our drills: turrets should go up there. (A real attack has an enemy attacker as its cause,
/// defense.real_attack: a biter made for it and removed after.) Not one the job in hand has a step at: a round of coal on its way
/// there fails that step, and rightly, which is no fault of the build order's (`autopilot/steps`).
const DRILL_DIES: &str = concat!(
    "__ai-engineer-nayfall__ local s=game.surfaces[1] local job=storage.engineers[0].job local aimed ",
    "for _,d in pairs(s.find_entities_filtered{name=\"burner-mining-drill\"}) do if d.drop_target and d.drop_target.name:find(\"furnace\") then ",
    "local next_up=false for i,t in pairs(job and job.steps or {}) do ",
    "if i>=(job.index or 1) and t.x and math.abs(t.x-d.position.x)<1 and math.abs(t.y-d.position.y)<1 then next_up=true aimed=true end end ",
    "if not next_up then local b=s.create_entity{name=\"small-biter\",position=s.find_non_colliding_position(\"small-biter\",d.position,10,0.5) or d.position,force=\"enemy\"} ",
    "d.die(game.forces.enemy,b) if b and b.valid then b.destroy() end return rcon.print(\"killed\") end end end ",
    "rcon.print(aimed and \"not yet, the job in hand is on its way to each\" or \"none there\")",
);

async fn counts(server: &Server) -> R<Value> {
    server.lua_json(COUNT).await
}

async fn game_minutes(server: &Server) -> R<f64> {
    Ok(crate::case::number(&server.lua("rcon.print(game.tick)").await?) / 3600.0)
}

async fn body(server: &Server) -> R<()> {
    let speed = env_num("SPEED", 30.0);
    let max_minutes = env_num("MAX_MINUTES", 150.0);
    let game = server.game("test-app");
    server.lua("rcon.print(\"ok\")").await?;
    server.lua("rcon.print(\"ok\")").await?;
    // No biters: this tests building, not fighting.
    server
        .lua(concat!(
            "local s=game.surfaces[1] s.peaceful_mode=true for _,e in pairs(s.find_entities_filtered{force=\"enemy\"}) do e.destroy() end ",
            "game.forces.player.chart(s,{{-200,-200},{200,200}}) rcon.print(\"ready\")",
        ))
        .await?;
    game.test_spawn(Some((0.0, 0.0)), None, None).await?;
    // USE_BASE=1: the same run with ai-engineer-use-force-production on (the engineer's own base is all the force has).
    if std::env::var("USE_BASE").is_ok_and(|v| v == "1") {
        server.lua("__ai-engineer-nayfall__ settings.global[\"ai-engineer-use-force-production\"] = {value = true} rcon.print(\"on\")").await?;
        println!("using the base: on");
    }
    let mut after = game.poll(0).await?["seq"].as_i64().unwrap_or(0);
    server.lua(&format!("game.speed={speed}")).await?;
    watch_failures(server).await?;
    game.test_keep_busy(true).await?;

    let mut last = String::new();
    let mut base_at: Option<f64> = None;
    let mut woke: Vec<String> = vec![];
    let mut job_events: Vec<String> = vec![];
    let started = game_minutes(server).await?;
    let wall_start = Instant::now();
    let mut build_after = 0;
    let (
        mut max_broken,
        mut max_gears,
        mut max_ring,
        mut max_looped,
        mut max_pairs,
        mut max_science_chests,
    ) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    // The build order's red science, as it was before the main bus's took over (and it was picked up).
    let (mut saw_science, mut saw_science_gears) = (false, false);
    let mut room: Option<Value> = None;
    // Build order jobs that failed: a later try may put it right, but a failed step is a fault of the plan all the same.
    let mut failed: Vec<String> = vec![];
    let mut order_done_at: Option<f64> = None;
    let mut drill_dies = false;
    let mut doing: Option<String> = None;
    let mut doing_since = 0.0;
    let green_done =
        Regex::new(r"logistic-science-pack 0\.167/s: complete").map_err(|e| e.to_string())?;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let poll = game.poll_full(after, false, false, build_after).await?;
        for l in poll["build_log"].as_array().into_iter().flatten() {
            let text = l["text"].as_str().unwrap_or("");
            println!("    build order: {text}");
            build_after = build_after.max(l["n"].as_i64().unwrap_or(0));
            if order_done_at.is_none() && text.contains("The starting base is up") {
                order_done_at = Some(game_minutes(server).await? - started);
                drill_dies = true;
            }
        }
        if drill_dies {
            let killed = server.lua(DRILL_DIES).await?;
            println!("a biter destroys one of our drills: {}", killed.trim());
            drill_dies = killed.trim() != "killed";
        }
        for item in poll["items"].as_array().into_iter().flatten() {
            after = after.max(item["id"].as_i64().unwrap_or(0));
            woke.push(item["kind"].as_str().unwrap_or("").to_string());
            if item["kind"] == "job_done" || item["kind"] == "job_failed" {
                // (JavaScript's String(undefined) when the event has no job.)
                job_events.push(
                    item["data"]["job"]
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| {
                            if item["data"]["job"].is_null() {
                                "undefined".into()
                            } else {
                                item["data"]["job"].to_string()
                            }
                        }),
                );
            }
        }
        let seen = game.tool("observe", json!({"radius": 16})).await?;
        let engineer = if seen.ok {
            seen.result["engineer"].clone()
        } else {
            Value::Null
        };
        let order = engineer["build_order"].clone();
        for f in failures_since(server).await? {
            let line = format!(
                "[{:.1} min] {}",
                num(&f["minute"]) - started,
                text(&f["text"])
            );
            println!("a job failed ({}): {line}", text(&f["kind"]));
            if f["kind"] == "steps" {
                failed.push(line);
            }
        }
        if let Some(r) = order["keep_clear"]
            .get("power_plant_room")
            .filter(|r| !r.is_null())
        {
            room = Some(r.clone());
        }
        let c = counts(server).await?;
        let minutes = game_minutes(server).await? - started;
        let goals_line = engineer["goals"]
            .as_array()
            .map(|g| {
                format!(
                    " | goals: {}",
                    g.iter()
                        .map(|x| x.as_str().unwrap_or(""))
                        .collect::<Vec<_>>()
                        .join(" / ")
                )
            })
            .unwrap_or_default();
        let research = c["research"]
            .as_str()
            .filter(|r| !r.is_empty())
            .unwrap_or("-");
        let line = format!(
            "{} | iron {} copper {} coal {} stone {} (unfueled {}) engines {} labs {}{} research {} done [{}] ring {} broken {} pipes {}{} gears {} belts {} electric-drills {}{}{}{} science-units {}{}",
            order["doing"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| "undefined".into()),
            f(&c, "pair_iron"),
            f(&c, "pair_copper"),
            f(&c, "coal"),
            f(&c, "stone"),
            f(&c, "fuel_low"),
            f(&c, "engines"),
            f(&c, "labs"),
            if flag(&c, "powered") { " powered" } else { "" },
            research,
            researched(&c).join(","),
            f(&c, "ring") / 4.0,
            f(&c, "broken"),
            f(&c, "pipes"),
            if flag(&c, "science") {
                " science-assembler"
            } else {
                ""
            },
            f(&c, "gears"),
            f(&c, "belts"),
            f(&c, "edrills"),
            if flag(&c, "coal_belt") {
                " coal-belt"
            } else {
                ""
            },
            if f(&c, "epairs") > 0.0 {
                format!(" electric-pairs {}", f(&c, "epairs"))
            } else {
                String::new()
            },
            if f(&c, "line_furnaces") > 0.0 {
                format!(
                    " line-furnaces {} line-drills {} plates {}",
                    f(&c, "line_furnaces"),
                    f(&c, "line_drills"),
                    f(&c, "line_plates")
                )
            } else {
                String::new()
            },
            f(&c, "science_units"),
            goals_line
        );
        max_broken = max_broken.max(f(&c, "broken"));
        // (From the base on: by the end of the build order the stock is being spent, and what was left at that moment was 38 to 90.)
        if base_at.is_some() {
            max_gears = max_gears.max(f(&c, "gears"));
        }
        max_ring = max_ring.max(f(&c, "ring"));
        max_pairs = max_pairs.max(f(&c, "pair_iron") + f(&c, "pair_copper") + f(&c, "epairs"));
        max_looped = max_looped.max(f(&c, "looped"));
        saw_science = saw_science || flag(&c, "science");
        saw_science_gears = saw_science_gears || flag(&c, "science_gears");
        max_science_chests = max_science_chests.max(f(&c, "science_chests"));
        if line != last {
            println!("[{minutes:.1} min] {line}");
        }
        last = line;
        if base_at.is_none()
            && f(&c, "pair_iron") >= 1.0
            && f(&c, "coal") >= 2.0
            && f(&c, "pair_copper") >= 1.0
            && f(&c, "stone") >= 1.0
        {
            base_at = Some(minutes);
            println!("BASE BUILT after {minutes:.1} game minutes");
            // An owner request comes first: the AI's job replaces the build order's, which waits for it.
            game.test_message("get some wood").await?;
            let mine = game
                .tool("mine", json!({"name": "wood", "count": 8}))
                .await?;
            check!(
                "autopilot/owner-request",
                mine.ok,
                "{} {}",
                mine.result,
                mine.error
            );
        }
        if base_at.is_none() && minutes > 15.0 {
            return Err("The base wasn't built within 15 game minutes".into());
        }
        // Done once keep-busy has nothing left, or once green science is automated and the lab has gone on to research of its own
        // choosing (beyond the build order's three and green science's own).
        let lab_techs = crate::case::number(&server.lua(LAB_TECHS).await?);
        let green = engineer["goals"].as_array().is_some_and(|g| {
            g.iter()
                .any(|x| green_done.is_match(x.as_str().unwrap_or("")))
        });
        let all_there = green
            && lab_techs > 4.0
            && f(&c, "line_furnaces") >= 9.0
            && f(&c, "line_plates") > 0.0
            && f(&c, "pair_iron") + f(&c, "pair_copper") + f(&c, "epairs") == 0.0
            && f(&c, "belt_labs") >= 3.0
            && f(&c, "science_units") == 0.0
            && f(&c, "engines") >= 4.0
            && f(&c, "turrets") >= 2.0
            && f(&c, "boilers") >= 2.0
            && f(&c, "belt_boilers") == f(&c, "boilers")
            && f(&c, "belt_drills") >= f(&c, "boilers");
        if crate::case::falsy(&poll["autopilot"]) || all_there {
            let wall = wall_start.elapsed().as_secs_f64() / 60.0;
            println!(
                "BUILD ORDER DONE after {} game minutes, green science and more research by {minutes:.1}",
                order_done_at
                    .map(|m| format!("{m:.1}"))
                    .unwrap_or_else(|| "undefined".into())
            );
            // game.speed is a ceiling: the CPU sets the real pace. Raising SPEED only helps while this stays near it.
            println!(
                "real speed: x{:.1} ({minutes:.1} game minutes in {wall:.1} real; SPEED {speed})",
                minutes / wall
            );
            break;
        }
        // A job that never ends stalls everything (no refueling either): stop early and say what it's stuck on.
        let now_doing = order["doing"].as_str().map(String::from);
        if now_doing != doing {
            doing = now_doing;
            doing_since = minutes;
        }
        let stalled = minutes - doing_since > STALL_MINUTES;
        if stalled || minutes > max_minutes {
            println!("engineer: {engineer}");
            println!("character: {}", server.lua(CHARACTER).await?);
            return Err(if stalled {
                format!(
                    "Stuck on \"{}\" for {STALL_MINUTES} game minutes",
                    doing.clone().unwrap_or_else(|| "undefined".into())
                )
            } else {
                format!("The build order wasn't done within {max_minutes} game minutes")
            });
        }
    }
    // Let coal run down the belt for a bit (game time).
    tokio::time::sleep(Duration::from_secs(8)).await;
    let c = counts(server).await?;
    println!("final: {c} most drills seen out of a loop at once (mid-build): {max_broken}");
    check_eq!(
        "autopilot/steps",
        failed,
        Vec::<String>::new(),
        "no job of the build order failed a step"
    );
    // (Burner pairs may have become electric ones by now.)
    check!(
        "autopilot/base",
        max_pairs >= 12.0 && f(&c, "stone") + f(&c, "estone") >= 1.0,
        "the base grew to the build order's targets"
    );
    check!(
        "autopilot/coal-loop",
        max_ring == 4.0 && max_looped == 4.0 && f(&c, "broken") == 0.0,
        "the first coal loop grew into a ring of four: four coal drills, none built wrong"
    );
    check!(
        "autopilot/coal-loop",
        f(&c, "coal") == 0.0 && f(&c, "looped") == 0.0,
        "the burner coal drills came out once the coal belt ran"
    );
    check!(
        "autopilot/power",
        f(&c, "engines") >= 1.0 && flag(&c, "powered"),
        "a lab runs on steam power"
    );
    check!(
        "autopilot/power",
        f(&c, "pipes") >= 3.0,
        "the power plant is piped inland, where it has room"
    );
    check!(
        "autopilot/science",
        saw_science,
        "an assembler made red science into the lab through an inserter"
    );
    // (A copper chest per science assembler, an iron chest per gear assembler.)
    check!(
        "autopilot/science",
        saw_science_gears && max_science_chests >= 2.0,
        "a gear assembler fed the science assembler, both fed plates from chests (chests {max_science_chests})"
    );
    check!(
        "autopilot/science",
        max_gears >= 50.0,
        "a stock of gears is crafted in free time (most held: {max_gears})"
    );
    // The lab and its assembler stay out of the power plant's room to grow, on poles.
    check!(
        "autopilot/room",
        room.is_some(),
        "the build order says where the power plant grows"
    );
    let room = room.expect("checked");
    let (a, b) = (&room[0], &room[1]);
    let (ax, ay, bx, by) = (num(&a["x"]), num(&a["y"]), num(&b["x"]), num(&b["y"]));
    let in_room = server.lua_json(&format!(
                "local n=0 for _,e in pairs(game.surfaces[1].find_entities_filtered{{area={{{{{ax},{ay}}},{{{bx},{by}}}}},name={{\"lab\",\"assembling-machine-1\",\"inserter\"}}}}) do local t=e.type==\"inserter\" and e.drop_target if not (t and t.type==\"boiler\") then n=n+1 end end rcon.print(n)"
            ))
            .await?;
    println!("power plant room: {room} lab/assembler/inserter inside: {in_room}");
    check_eq!(
        "autopilot/room",
        num(&in_room),
        0.0,
        "nothing but power is built in the power plant's room"
    );
    // In the room, the coal belt runs in one straight line along the boilers (belt, inserter, boiler), so boilers added later get an
    // inserter off it.
    let belt_line = server
        .lua_json(&format!(
            "local xs,ys,n,at={{}}, {{}}, 0, {{}} for _,b in pairs(game.surfaces[1].find_entities_filtered{{area={{{{{ax},{ay}}},{{{bx},{by}}}}},name=\"transport-belt\"}}) do local p=b.position if p.x>{ax} and p.x<{bx} and p.y>{ay} and p.y<{by} then xs[p.x]=true ys[p.y]=true n=n+1 at[#at+1]=p.x..\",\"..p.y end end rcon.print(helpers.table_to_json({{n=n,xs=table_size(xs),ys=table_size(ys),at=table.concat(at,\" \")}}))"
        ))
        .await?;
    println!("coal belt in the power plant's room: {belt_line}");
    check!(
        "autopilot/room",
        f(&belt_line, "n") > 0.0 && (belt_line["xs"] == json!(1) || belt_line["ys"] == json!(1)),
        "the coal belt runs straight along the boilers"
    );
    check_eq!(
        "autopilot/research",
        researched(&c),
        vec!["automation", "logistics", "electric-mining-drill"],
        "red science research is done"
    );
    check!(
        "autopilot/coal-belt",
        flag(&c, "coal_belt") && f(&c, "edrills") >= 2.0 && f(&c, "belt_coal") > 0.0,
        "electric drills belt coal to the boiler through an inserter"
    );
    // After the build order, keep-busy automated green science by itself: researched, built, output measured.
    let status = game.tool("goal", json!({"action": "status"})).await?;
    println!(
        "goals: {}",
        json!({"ok": status.ok, "result": status.result})
    );
    let goals: Vec<String> = status.result["goals"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| g.as_str().unwrap_or("").to_string())
        .collect();
    check!(
        "autopilot/green",
        status.ok && goals.iter().any(|g| green_done.is_match(g)),
        "keep-busy automated green science"
    );
    // A finished goal says what was measured, against its target, in items a second, in the event text, observe's list (above) and the tasks
    // panel's data; describe and the verified text don't call each other forever.
    let panel = server
        .mod_lua(concat!(
            "local B = mod('bridge') local out = {} ",
            "for _, g in ipairs(B.tasks_view(0).goals) do out[#out + 1] = {item = g.item, status = g.status, verified = g.verified, target = g.target_per_second, measured = g.measured_per_second, reason = g.reason} end ",
            "rcon.print(helpers.table_to_json(out))",
        ))
        .await?;
    let panel: Value =
        serde_json::from_str(&panel).map_err(|e| format!("not JSON ({e}): {panel}"))?;
    let green_goal = panel
        .as_array()
        .into_iter()
        .flatten()
        .find(|g| g["item"] == "logistic-science-pack" && g["status"] == "COMPLETE")
        .cloned();
    println!("panel goal: {}", green_goal.clone().unwrap_or(Value::Null));
    check!(
        "autopilot/green",
        green_goal.is_some(),
        "the finished goal is in the panel's data"
    );
    let green_goal = green_goal.expect("checked");
    check_match!(
        "autopilot/green",
        green_goal["verified"].as_str().unwrap_or(""),
        r"^output verified: [\d.]+/s measured over 5 minutes; target 0\.167/s",
        "verified text in items a second"
    );
    check_match!(
        "autopilot/green",
        green_goal["reason"].as_str().unwrap_or(""),
        r"is automated: output verified: [\d.]+/s measured over 5 minutes; target 0\.167/s",
        "the event text says it too"
    );
    check!(
        "autopilot/green",
        green_goal["measured"].is_number() && green_goal["target"] == json!(0.167),
        "measured and target for the panel, a second"
    );
    check_eq!(
        "autopilot/green",
        server
            .lua(
                "rcon.print(game.forces.player.technologies[\"logistic-science-pack\"].researched)"
            )
            .await?
            .trim(),
        "true",
        "green science is researched"
    );
    // Then the lab works through the tech tree by itself with the science the base makes.
    let lab_techs = crate::case::number(&server.lua(LAB_TECHS).await?);
    println!("technologies researched in the lab: {lab_techs}");
    check!(
        "autopilot/research",
        lab_techs > 4.0,
        "research carries on past what the build order and green science needed"
    );
    // Burner pairs are swapped for electric drills feeding furnaces, without losing any pairs. Ore lines replace the drill/furnace pairs:
    // electric drills belt iron and copper to a smelting area.
    check!(
        "autopilot/ore-lines",
        f(&c, "line_drills") >= 6.0 && f(&c, "line_furnaces") >= 9.0,
        "electric drills belt ore to a row of furnaces per ore"
    );
    check!(
        "autopilot/ore-lines",
        f(&c, "line_plates") > 0.0,
        "the smelting area's plates reach its chests"
    );
    check_eq!(
        "autopilot/ore-lines",
        f(&c, "pair_iron") + f(&c, "pair_copper") + f(&c, "epairs"),
        0.0,
        "the drill/furnace pairs came out once the ore lines ran"
    );
    // Once the main bus's red science reaches its labs by belt, the build order's (fed by hand) comes out.
    check!(
        "autopilot/bus-science",
        f(&c, "belt_labs") >= 3.0,
        "three labs fed off the science belt"
    );
    check_eq!(
        "autopilot/bus-science",
        f(&c, "science_units"),
        0.0,
        "the build order's red science was picked up once the bus's took over"
    );
    // The power plant grew once the drills and machines needed more: every engine gets steam and is on the network.
    check!(
        "autopilot/power-growth",
        f(&c, "engines") >= 4.0,
        "a second engine on the first boiler, then a second boiler row"
    );
    check_eq!(
        "autopilot/power-growth",
        f(&c, "steamed"),
        f(&c, "engines"),
        "every steam engine gets steam"
    );
    check_eq!(
        "autopilot/power-growth",
        f(&c, "engines_on"),
        f(&c, "engines"),
        "every steam engine is on the network"
    );
    // Biters destroyed a drill: two loaded gun turrets went up there.
    check!(
        "autopilot/turrets",
        f(&c, "turrets") >= 2.0 && f(&c, "turret_ammo") > 0.0,
        "turrets where biters attacked, with ammo"
    );
    // Every boiler burns coal off the one belt, with an electric drill on it per boiler.
    check_eq!(
        "autopilot/boilers",
        f(&c, "belt_boilers"),
        f(&c, "boilers"),
        "every boiler has an inserter off the coal belt"
    );
    check!(
        "autopilot/boilers",
        f(&c, "belt_drills") >= f(&c, "boilers"),
        "an electric drill on the coal belt per boiler"
    );
    check_eq!(
        "autopilot/boilers",
        f(&c, "mine"),
        0.0,
        "no coal carried by hand while the belt feeds every boiler"
    );
    // Only the AI's own job reports back: the build order's jobs never wake the AI.
    check_eq!(
        "autopilot/wakes",
        job_events,
        vec!["mining wood".to_string()],
        "only the AI's job reports back (it wasn't replaced)"
    );
    check!(
        "autopilot/wakes",
        !woke.iter().any(|k| k == "crafting_done"),
        "build order crafting doesn't wake the AI"
    );
    // Regression: the third hand-mined stone asks for a stone drill into a chest, whose own furnace/drill materials ask for stone again.
    // With no stone outlet standing and all it takes in the pack but the stone, planning it must not recurse (build -> get_items ->
    // acquire stone -> recurring_outlet -> build): the call returns the outlet's job and the planning flag is cleared. As before the
    // coal belt runs: the electric outlet built after it needs no stone, so it can't recurse.
    // (With the base in use the first asks may only be "looking through the base": asked again until it has been.)
    let recursion = server
        .until("the stone outlet asked with the base looked through", 30.0, async || {
            let text = server
                .mod_lua(concat!(
            "for _,d in pairs(game.surfaces[1].find_entities_filtered{type=\"mining-drill\"}) do local t=d.drop_target ",
            "if t and t.type==\"container\" then t.destroy() d.destroy() end end ",
            "local ch=game.surfaces[1].find_entities_filtered{type=\"character\"}[1] ",
            "while ch.crafting_queue_size>0 do ch.cancel_crafting{index=1,count=1000} end ch.clear_items_inside() ",
            "for _,n in ipairs({\"iron-plate\",\"iron-gear-wheel\",\"wood\",\"coal\"}) do ch.insert{name=n,count=50} end ",
            "local AP = mod('autopilot') ",
            "local rec=storage.engineers[0] rec.auto=rec.auto or {fails={},skip={},skipped={}} rec.crafts=nil rec.auto.hand_mined={stone=3} rec.auto.outlet_planning=nil rec.auto.outlet_fails=nil rec.auto.skipped={} ",
            "local ok,res=pcall(function() local w=AP.survey(rec) w.count.coal_belt=nil local a,why=AP.recurring_outlet(rec,w,\"stone\",5) return a or why and mod('words.init').say(why) end) ",
            "rcon.print(helpers.table_to_json({ok=ok,err=(not ok) and tostring(res):sub(1,200) or \"\",kind=type(res)==\"table\" and (res.describe or res.kind) or \"nil\",planning=rec.auto.outlet_planning==true,looking=type(res)==\"string\" and res:find(\"looking through the base\")~=nil}))",
        ))
                .await?;
            let v: Value = serde_json::from_str(&text).map_err(|e| format!("not JSON ({e}): {text}"))?;
            Ok((v["looking"] != json!(true)).then_some(v))
        })
        .await?;
    check!(
        "autopilot/regressions",
        recursion["ok"] == json!(true),
        "planning the stone outlet with no stone in the pack didn't blow the stack: {}",
        recursion["err"]
    );
    // (The planner was entered: with no outlet left and three hand-mines, what it answers is the outlet's own job.)
    check!(
        "autopilot/regressions",
        recursion["kind"].as_str().is_some_and(|k| {
            k.starts_with("recurring stone by hand")
                && k.matches("recurring stone by hand").count() == 1
                && k.ends_with("stone")
        }),
        "the stone outlet was planned, and not from inside its own planning: {recursion}"
    );
    check_eq!(
        "autopilot/regressions",
        recursion["planning"],
        json!(false),
        "the planning flag is cleared after the call"
    );
    println!("recurring stone outlet with no stone in the pack: {recursion}");
    // keep-busy's science scaling runs without a nil call (it once called a deleted helper), and reconcile for a tech whose pack no goal
    // makes adds none.
    let reconcile = server
        .mod_lua(concat!(
            "local AP = mod('autopilot') ",
            "local rec=storage.engineers[0] local list=storage.goals[rec.id].list ",
            "local ok,err=pcall(function() AP.reconcile_science(rec,AP.survey(rec),game.forces.player.technologies[\"logistic-science-pack\"]) end) ",
            "local before=#list if ok then ok,err=pcall(function() AP.reconcile_science(rec,AP.survey(rec),{name=\"fake-tech\",research_unit_energy=3600,research_unit_ingredients={{name=\"space-science-pack\",amount=1}}}) end) end ",
            "rcon.print(helpers.table_to_json({ok=ok,err=(not ok) and tostring(err):sub(1,200) or \"\",added=#list-before}))",
        ))
        .await?;
    let reconcile: Value =
        serde_json::from_str(&reconcile).map_err(|e| format!("not JSON ({e}): {reconcile}"))?;
    check!(
        "autopilot/regressions",
        reconcile["ok"] == json!(true),
        "reconcile_science runs: {}",
        reconcile["err"]
    );
    check_eq!(
        "autopilot/regressions",
        reconcile["added"],
        json!(0),
        "reconcile_science adds no goal for a pack with no goal"
    );
    // Two packs the labs use that no goal can make here (both scale goals end up BLOCKED): however often reconcile runs, the goals added
    // stay bounded by the backoff (at most 6 tries a pack, each replacing the pending blocked goal). The marks are moved back in time
    // between passes so the backoff is really exercised, and a second batch of passes adds nothing once the tries are used up.
    let blocked = server
        .mod_lua(concat!(
            "local AP = mod('autopilot') ",
            "local rec=storage.engineers[0] local list=storage.goals[rec.id].list local surface=rec.entity.surface.name ",
            "for _,item in pairs({\"space-science-pack\",\"utility-science-pack\"}) do list[#list+1]={id=\"fake-\"..item,item=item,surface=surface,origin=\"AUTONOMOUS\",status=\"ACTIVE\",rate=1,tasks={},key=\"fake:\"..item} end ",
            "local tech={name=\"fake-tech\",research_unit_energy=3600,research_unit_ingredients={{name=\"space-science-pack\",amount=1},{name=\"utility-science-pack\",amount=1}}} ",
            // (The plans are looked for over ticks: the search run to its end, and asked again.)
            "local G=mod('goals') local function reconcile() local w=AP.survey(rec) AP.reconcile_science(rec,w,tech) local job=G.plan_wanted(rec) if not job then return end while job do G.plan_step(rec,job) job=G.plan_wanted(rec) end AP.reconcile_science(rec,w,tech) end ",
            "local failed=\"\" local function pass() local ok,err=pcall(reconcile) if not ok and failed==\"\" then failed=tostring(err):sub(1,200) end for _,m in pairs(rec.auto.science_sized or {}) do if type(m)==\"table\" then m.tick=(m.tick or 0)-400000 end end end ",
            "local before=#list local ok,err=pcall(reconcile) local first=#list ",
            "for _=1,60 do pass() end local after=#list for _=1,60 do pass() end local later=#list ",
            "for i=#list,1,-1 do local g=list[i] if (g.tag and g.tag:find(\"^scale\")) or g.key:find(\"^fake:\") then table.remove(list,i) end end ",
            "rcon.print(helpers.table_to_json({ok=ok,err=(not ok) and tostring(err):sub(1,200) or \"\",failed=failed,before=before,first=first,after=after,later=later}))",
        ))
        .await?;
    let blocked: Value =
        serde_json::from_str(&blocked).map_err(|e| format!("not JSON ({e}): {blocked}"))?;
    check!(
        "autopilot/regressions",
        blocked["ok"] == json!(true),
        "reconcile_science with two deficient packs runs: {}",
        blocked["err"]
    );
    check_eq!(
        "autopilot/regressions",
        blocked["failed"],
        json!(""),
        "no pass failed ({blocked})"
    );
    check!(
        "autopilot/regressions",
        num(&blocked["after"]) > num(&blocked["first"]),
        "a blocked goal was tried again ({blocked})"
    );
    check!(
        "autopilot/regressions",
        num(&blocked["after"]) - num(&blocked["before"]) <= (2 * 6 + 2) as f64,
        "bounded by the backoff: at most 6 tries a pack ({blocked})"
    );
    check_eq!(
        "autopilot/regressions",
        blocked["later"],
        blocked["after"],
        "no goal growth once the tries are used up ({blocked})"
    );
    println!("AUTOPILOT TEST PASSED");
    Ok(())
}
