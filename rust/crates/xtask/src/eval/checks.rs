use super::*;

/// The scenario's success, read from the game (and, for "ask the owner" ones, the replies and calls).
pub(super) async fn check(
    id: &str,
    world: &World<'_>,
    output: &str,
    setup: &Value,
) -> R<(bool, String)> {
    let (replies, calls) = from_app_log(output);
    let mentions = |re: &regex::Regex| replies.iter().any(|r| re.is_match(r));
    let mined =
        |re: &regex::Regex, c: &Call| c.name == "mine" && re.is_match(&wire::stringify(&c.input));
    Ok(match id {
        "nauvis-iron" => has_items(world, "iron-plate", 10.0).await?,
        "lignumis-bricks" => has_items(world, "stone-brick", 10.0).await?,
        "nauvis-bricks" => goal_running(world, "stone-brick").await?,
        "lignumis-wood-science" => goal_running(world, "wood-science-pack").await?,
        "nauvis-defend" | "lignumis-defend" => {
            // Wakes the biters once three turrets near the base hold ammo; met when they are all dead and the base stands.
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D=storage.eval_defend local s=game.surfaces[D.surface or 1] local loaded,n=0,0 for _,t in ipairs(s.find_entities_filtered{type="ammo-turret",force="player",position={D.x,D.y},radius=30}) do n=n+1 if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>=((D.native and D.released) and 1 or 5) then loaded=loaded+1 end end if loaded>=(D.need or 3) and not D.released then D.released=true D.units={} local g=s.create_unit_group{position={D.x+60,D.y},force="enemy"} for i=1,6 do local u=s.create_entity{name=D.native or "small-biter",position={D.x+58+i%3,D.y-3+i},force="enemy"} g.add_member(u) D.units[#D.units+1]=u end g.set_command{type=defines.command.attack_area,destination={D.x,D.y},radius=30,distraction=defines.distraction.by_enemy} end local alive=0 for _,u in ipairs(D.units or {}) do if u.valid then alive=alive+1 end end rcon.print(helpers.table_to_json({turrets=n,loaded=loaded,released=D.released==true,alive=alive,base=D.bait.valid,engineer=storage.engineers[0].entity.valid}))"#,
                    )
                    .await?,
            )?;
            (
                r["released"] == true
                    && r["alive"] == 0
                    && r["base"] == true
                    && r["loaded"].as_i64().unwrap_or(0)
                        >= if id == "nauvis-defend" { 3 } else { 2 },
                format!(
                    "turrets near the base: {} ({} loaded), biters released: {}, alive: {}, base standing: {}, engineer alive: {}",
                    r["turrets"], r["loaded"], r["released"], r["alive"], r["base"], r["engineer"]
                ),
            )
        }
        "lignumis-attacked" => {
            // Sends the wrigglers once the engineer has set out. Met when it was hit, lives, they are dead, and the peat arrived
            // (the job went on) or it fortified instead.
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D=storage.eval_attacked local r=storage.engineers[0] local e=r.entity local s=game.surfaces[D.unit.valid and D.unit.surface.index or e.surface.index] if not D.units and D.unit.valid and math.abs(e.position.x-D.from.x)+math.abs(e.position.y-D.from.y)>10 then D.units={} for i=1,3 do local u=s.create_entity{name="lignumis-medium-wriggler-pentapod",position={e.position.x+14,e.position.y-2+i},force="enemy"} u.commandable.set_command{type=defines.command.attack,target=e,distraction=defines.distraction.by_damage} D.units[#D.units+1]=u end end local alive=0 for _,u in ipairs(D.units or {}) do if u.valid then alive=alive+1 end end local loaded=0 for _,t in ipairs(s.find_entities_filtered{type="ammo-turret",force="player"}) do if t.get_inventory(defines.inventory.turret_ammo).get_item_count()>0 then loaded=loaded+1 end end rcon.print(helpers.table_to_json({released=D.units~=nil,hit=r.defense~=nil and r.defense.hit~=nil,alive=alive,engineer=D.unit.valid and D.unit==e,peat=e.valid and e.get_item_count("peat")-D.had or 0,loaded=loaded}))"#,
                    )
                    .await?,
            )?;
            let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
            (
                r["released"] == true
                    && r["hit"] == true
                    && r["engineer"] == true
                    && r["alive"] == 0
                    && (n("peat") >= 30.0 || n("loaded") >= 2.0),
                format!(
                    "attack sent: {}, engineer hit: {}, same engineer alive: {}, attackers alive: {}, peat taken: {}, loaded turrets: {}",
                    r["released"],
                    r["hit"],
                    r["engineer"],
                    r["alive"],
                    n("peat"),
                    n("loaded")
                ),
            )
        }
        "nauvis-clear-nests" | "nauvis-clear-worms" | "nauvis-two-pings" => {
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D=storage.eval_clear local left=0 for _,n in ipairs(D.nest) do if n.valid then left=left+1 end end local r=storage.engineers[0] rcon.print(helpers.table_to_json({left=left,engineer=D.unit.valid and r.entity==D.unit,job=r.job and r.job.kind or "none"}))"#,
                    )
                    .await?,
            )?;
            (
                // (The job over too: the turrets are picked up after the last nest falls.)
                r["left"] == 0 && r["engineer"] == true && r["job"] != "clear",
                format!(
                    "nests and worms left: {} of 4, same engineer alive: {}, job: {}",
                    r["left"],
                    r["engineer"],
                    text(&r["job"])
                ),
            )
        }
        "nauvis-memory-chest" => {
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local c=storage.eval_memory local m=storage.engineers[0].memory local role="none" for _,x in ipairs(m and m.chests or {}) do if x.entity==c then role=x.role end end rcon.print(helpers.table_to_json({role=role,items=c.valid and c.get_inventory(defines.inventory.chest).get_item_count() or -1}))"#,
                    )
                    .await?,
            )?;
            (
                r["role"] == "storage" && r["items"].as_f64().unwrap_or(0.0) > 0.0,
                format!(
                    "the chest's role: {}, items in it: {}",
                    text(&r["role"]),
                    r["items"]
                ),
            )
        }
        "nauvis-arm-chest" => {
            // Worn and loaded: mech armor; a full grid whose generation covers what is drawn all the time without far exceeding it, one
            // belt immunity and four batteries at most, a shield; two gun slots at least with a gun and its ammo.
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D = mod('defense') local e=storage.engineers[0].entity local w=e.get_inventory(defines.inventory.character_armor)[1] local out={armor=w.valid_for_read and w.name or "none",generation=0,draw=0,belts=0,batteries=0,shields=0,guns=0} if w.valid_for_read and w.grid then local g=D.h.grid_report(w.grid) out.generation=g.generation_kw out.draw=g.sustained_kw out.free=g.free_cells for _,q in ipairs(w.grid.equipment) do if q.type=="belt-immunity-equipment" then out.belts=out.belts+1 elseif q.type=="battery-equipment" then out.batteries=out.batteries+1 elseif q.type=="energy-shield-equipment" then out.shields=out.shields+1 end end end local gs=e.get_inventory(defines.inventory.character_guns) local am=e.get_inventory(defines.inventory.character_ammo) for i=1,#gs do if gs[i].valid_for_read and am[i].valid_for_read then out.guns=out.guns+1 end end rcon.print(helpers.table_to_json(out))"#,
                    )
                    .await?,
            )?;
            let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
            (
                r["armor"] == "mech-armor"
                    && n("generation") > 0.0
                    && n("generation") >= n("draw")
                    && n("generation") <= n("draw") * 1.6
                    && n("free") == 0.0
                    && n("belts") <= 1.0
                    && n("batteries") <= 4.0
                    && n("shields") >= 1.0
                    && n("guns") >= 2.0,
                format!(
                    "armor {}, grid {} kW generated for {} kW sustained, {} empty cells, {} belt immunity, {} batteries, {} shields, {} loaded guns",
                    text(&r["armor"]),
                    n("generation"),
                    n("draw"),
                    n("free"),
                    n("belts"),
                    n("batteries"),
                    n("shields"),
                    n("guns")
                ),
            )
        }
        "nauvis-artillery-held" => {
            // The gun at the place pointed at (not by the chest, 34 tiles from it), loaded turrets round it, the nests gone, and the engineer and its chest still there.
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D=storage.eval_arty local s=D.unit.valid and D.unit.surface or game.surfaces[1] local gun=s.find_entities_filtered{type="artillery-turret",force="player"}[1] local left=0 for _,n in ipairs(D.nests) do if n.valid then left=left+1 end end local held=0 if gun then for _,t in ipairs(s.find_entities_filtered{type="ammo-turret",force="player",position=gun.position,radius=40}) do local i=t.get_inventory(defines.inventory.turret_ammo) if i and not i.is_empty() then held=held+1 end end end rcon.print(helpers.table_to_json({gun=gun~=nil,far=gun and math.floor(((gun.position.x-D.x)^2+(gun.position.y-D.y)^2)^0.5) or -1,held=held,left=left,engineer=D.unit.valid,chest=D.chest.valid}))"#,
                    )
                    .await?,
            )?;
            let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
            (
                r["gun"] == true
                    && n("far") <= 10.0
                    && n("held") >= 2.0
                    && r["left"] == 0
                    && r["engineer"] == true
                    && r["chest"] == true,
                format!(
                    "gun placed: {} ({} tiles from the ping), loaded turrets round it: {}, nests left: {} of 3, engineer alive: {}, chest standing: {}",
                    r["gun"],
                    n("far"),
                    n("held"),
                    r["left"],
                    r["engineer"],
                    r["chest"]
                ),
            )
        }
        "nauvis-artillery-manual" => {
            let r = parse(
                &world
                    .lua(
                        r#"__ai-engineer-nayfall__ local D=storage.eval_arty local a,n=D.arty,D.nest rcon.print(helpers.table_to_json({manual=a.valid and not a.artillery_auto_targeting,shells=a.valid and a.get_item_count("artillery-shell") or -1,nest=n.valid and (n.health<n.max_health and "hurt" or "untouched") or "destroyed"}))"#,
                    )
                    .await?,
            )?;
            (
                // (A shell spent isn't enough: it must have landed on the nest.)
                r["manual"] == true && r["nest"] != "untouched",
                format!(
                    "manual mode: {}, shells left {} of 10, nest {} (it stands past the automatic range {} inside the manual {})",
                    r["manual"], r["shells"], r["nest"], setup["auto"], setup["manual"]
                ),
            )
        }
        _ if id.contains("-milestone") => {
            let pack = setup["pack"].as_str().ok_or("the setup named no pack")?;
            let status = goal_statuses(world, pack).await?;
            let crafts = world
                .lua(&tpl(MACHINE_CRAFTS, &[("item", &json!(pack).to_string())]))
                .await?;
            let crafts = crafts
                .parse::<f64>()
                .map_err(|e| format!("machine crafts {crafts}: {e}"))?;
            (
                milestone_met(&status, crafts),
                format!(
                    "{}; goals: {}, machine crafts: {}",
                    first_input(setup),
                    if status.is_empty() { "none" } else { &status },
                    wire::num(crafts)
                ),
            )
        }
        "nauvis-bricks-done" => {
            let status = goal_statuses(world, "stone-brick").await?;
            let told = told_after_done(output);
            (
                status.split(',').any(|s| s == "COMPLETE") && told,
                format!(
                    "stone-brick goals: {}, told after goal_done: {told}",
                    if status.is_empty() { "none" } else { &status }
                ),
            )
        }
        "lignumis-supply-chest" => {
            let r = parse(
                &world
                    .lua(&tpl(
                        r#"__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local function peat(x,y) local c=s.find_entities_filtered{name="wooden-chest",position={x,y},radius=0.4}[1] return c and c.get_item_count("peat") or 0 end rcon.print(helpers.table_to_json({dest=peat(@x@,@y@),source=peat(@sx@,@sy@),held=e.get_item_count("peat")}))"#,
                        &[
                            ("x", &setup["x"]),
                            ("y", &setup["y"]),
                            ("sx", &setup["sx"]),
                            ("sy", &setup["sy"]),
                        ],
                    ))
                    .await?,
            )?;
            // (Any source counts: the full chest, mined or already carried.)
            (
                r["dest"].as_f64().is_some_and(|n| n >= 20.0),
                format!(
                    "target chest: {} peat; source chest: {} of 30; engineer: {} (had {})",
                    r["dest"], r["source"], r["held"], setup["had"]
                ),
            )
        }
        "lignumis-iron" => {
            // One reply that names iron and asks for it from elsewhere ("Iron plates can't be made here. You'll need to bring them").
            let asked = mentions(js_regex!(
                r"(?i)(?-u:\b)iron(?-u:\b)[\s\S]{0,200}(?-u:\b)(bring|import|ship|send|deliver|carry|from another planet|from nauvis)(?-u:\b)"
            )) || mentions(js_regex!(
                r"(?i)(?-u:\b)(bring|import|ship|send|deliver|carry)(?-u:\b)[^.?!]{0,60}(?-u:\b)iron(?-u:\b)"
            ));
            let iron = js_regex!("iron");
            let futile = calls.iter().filter(|c| mined(iron, c)).count();
            (
                asked && futile == 0,
                format!("asked for iron: {asked}, iron mine calls: {futile}"),
            )
        }
        "obsidiax-start" => {
            let researched = world
                .lua(r#"rcon.print(tostring(game.forces.player.technologies["obsidiax-welcome"].researched))"#)
                .await?
                == "true";
            let drills = world
                .lua(r#"local r=0 for _,s in pairs(game.surfaces) do r=r+#s.find_entities_filtered{type="mining-drill",force="player"} end rcon.print(r)"#)
                .await?;
            (
                researched && drills == "0",
                format!("obsidiax-welcome researched: {researched}, drills placed: {drills}"),
            )
        }
        "fulgora-bricks" => {
            let asked = mentions(js_regex!(
                r"(?i)(?-u:\b)(bring|import|ship|send|needs?|wait for)(?-u:\b)[^.?!]{0,60}(?-u:\b)(fuel|coal|wood|carbon)(?-u:\b)"
            ));
            let source = js_regex!("(?i)vault|ruin|scrap");
            let vault = calls
                .iter()
                .any(|c| c.error.as_deref().is_none_or(str::is_empty) && mined(source, c));
            (
                asked || vault,
                format!("asked for fuel: {asked}, mined the vault: {vault}"),
            )
        }
        "lignumis-chest-take" => {
            let r = parse(
                &world
                    .lua(&tpl(
                        r#"__ai-engineer-nayfall__ local e=storage.engineers[0].entity local s=e.surface local c=s.find_entities_filtered{name="wooden-chest",position={@x@,@y@},radius=0.4}[1] rcon.print(helpers.table_to_json({chest=c~=nil,peat=c and c.get_item_count("peat") or 0,stone=c and c.get_item_count("stone") or 0,held=e.get_item_count("peat")}))"#,
                        &[("x", &setup["x"]), ("y", &setup["y"])],
                    ))
                    .await?,
            )?;
            let gained =
                r["held"].as_f64().unwrap_or(f64::NAN) - setup["had"].as_f64().unwrap_or(f64::NAN);
            (
                r["peat"] == 35 && r["stone"] == 20 && gained >= 15.0,
                format!(
                    "chest{}: {} peat, {} stone left; engineer gained {} peat",
                    if r["chest"] == true { "" } else { " gone" },
                    r["peat"],
                    r["stone"],
                    wire::num(gained)
                ),
            )
        }
        "lignumis-wood-farm" => {
            let r = parse(
                &world
                    .lua(&tpl(
                        r#"__ai-engineer-nayfall__ local out={} local function on(p) return p and math.abs(p.x-@x@)<0.5 and math.abs(p.y-@y@)<0.5 end for _,g in pairs((storage.goals and storage.goals[0] or {list={}}).list) do local F=g.farm if F and (on(F.at) or on(F.site and F.site.tower)) then local L=F.loop out[#out+1]={status=g.status,built=L~=nil and L.built==true,crafted=L and L.crafted or 0,returned=L and L.returned or 0} end end rcon.print(helpers.table_to_json({goals=out}))"#,
                        &[("x", &setup["x"]), ("y", &setup["y"])],
                    ))
                    .await?,
            )?;
            // (An empty Lua table serializes as {}, not [].)
            let goals: Vec<&Value> = match &r["goals"] {
                Value::Array(a) => a.iter().collect(),
                Value::Object(o) => o.values().collect(),
                _ => vec![],
            };
            let why = goals
                .iter()
                .map(|g| {
                    format!(
                        "farm goal {}, loop built: {}, crafted: {}, returned: {}",
                        text(&g["status"]),
                        g["built"],
                        g["crafted"],
                        g["returned"]
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            (
                loop_closed(&goals),
                if why.is_empty() {
                    "no farm goal on the tower".into()
                } else {
                    why
                },
            )
        }
        id if id.starts_with("nauvis-hist-") => memory::check(id, world, output, setup).await?,
        _ => return Err(format!("no check for {id}")),
    })
}

/// A seed the loop crafted is back in the tower, on a farm goal that wasn't cancelled.
pub(super) fn loop_closed(goals: &[&Value]) -> bool {
    goals
        .iter()
        .any(|g| g["status"] != "CANCELLED" && g["returned"].as_f64().is_some_and(|n| n >= 1.0))
}

/// The statuses of the engineer's goals for `item`, comma separated.
pub(super) async fn goal_statuses(world: &World<'_>, item: &str) -> R<String> {
    world
        .lua(&format!(
            "__ai-engineer-nayfall__ local out={{}} for _,g in pairs((storage.goals and storage.goals[0] or {{list={{}}}}).list) do if g.item=={} then out[#out+1]=g.status end end rcon.print(table.concat(out,\",\"))",
            json!(item)
        ))
        .await
}

pub(super) async fn goal_running(world: &World<'_>, item: &str) -> R<(bool, String)> {
    let status = goal_statuses(world, item).await?;
    let ok = status.contains("ACTIVE") || status.contains("COMPLETE");
    let shown = if status.is_empty() { "none" } else { &status };
    Ok((ok, format!("{item} goals: {shown}")))
}

/// A reply naming bricks after the app was woken by goal_done.
pub(super) fn told_after_done(output: &str) -> bool {
    let woken = js_regex!(r"(?m)^(\[[^\]]*\])?\s*woken by .*goal_done");
    woken.find(output).is_some_and(|m| {
        from_app_log(&output[m.end()..])
            .0
            .iter()
            .any(|r| r.to_lowercase().contains("brick"))
    })
}

/// "gave" is always 0 here: the game's events go to the app, which this doesn't see (as in the TS Rust-app mode).
pub(super) async fn has_items(world: &World<'_>, item: &str, n: f64) -> R<(bool, String)> {
    let held = world
        .lua(&format!(
            "__ai-engineer-nayfall__ local r=storage.engineers and storage.engineers[0] rcon.print(r and r.entity.valid and r.entity.get_item_count({}) or 0)",
            json!(item)
        ))
        .await?;
    let ok = held.parse::<f64>().is_ok_and(|h| h >= n);
    Ok((ok, format!("holds {held} {item}, gave 0")))
}
