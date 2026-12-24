//! Planting, and the brief on a cold planet.
use super::*;

// Step E: planting shown honestly (world.lua `planting`, reach.planting). Where static facts tie plants to the surface: seed -> plant ->
// products, whether it grows near home, where the seed comes from, and the tower that takes the seed (accepted_seeds), with what it
// lacks; a "Planting:" clause in the status after fuels. Researching the tower's technology by script flips "not unlocked". Nauvis and
// Fulgora: no clause.
pub(in super::super::super) async fn check_planting(
    name: &str,
    w: &World<'_>,
    before: &Value,
) -> R<String> {
    let case = "planets/planting";
    let lst = arr(&before["world"]["dynamic"]["planting"]);
    let before_status = before["status"].as_str().unwrap_or("");
    if planted(name).is_empty() {
        check_eq!(
            case,
            lst,
            Vec::<Value>::new(),
            "no planting facts on {name} ({})",
            json!(lst)
        );
        check!(
            case,
            !before_status.contains("Planting"),
            "no planting clause on {name} ({before_status})"
        );
        return Ok("no planting clause".into());
    }
    let tower = lst
        .first()
        .map(|x| x["tower"]["item"].clone())
        .unwrap_or(Value::Null);
    // The technology unlocking the tower's recipe, researched by script (prerequisites left as they are).
    let tech = match tower.as_str() {
        Some(t) => {
            w.lua(&format!(
                r##"local f = game.forces.player local want = {{}} for n, r in pairs(prototypes.recipe) do for _, p in pairs(r.products) do if p.name == "{t}" then want[n] = true end end end local names = {{}} for n, t in pairs(f.technologies) do for _, e in pairs(t.prototype.effects or {{}}) do if e.type == "unlock-recipe" and want[e.recipe] and not t.researched then names[#names + 1] = n end end end table.sort(names) if names[1] then f.technologies[names[1]].researched = true end storage.fuel_for = {{}} rcon.print(names[1] or "none")"##
            ))
            .await?
        }
        None => "none".to_string(),
    };
    let after = w.game.world(json!({})).await?;
    let later = arr(&after["world"]["dynamic"]["planting"]);
    let clause = |s: &str| {
        re(r"Planting: [^.]*\.")
            .ok()
            .and_then(|r| r.find(s).map(|m| m.as_str().to_string()))
            .unwrap_or_default()
    };
    let verdict = async {
        let plants: Vec<&str> = lst.iter().map(|x| x["plant"].as_str().unwrap_or("")).collect();
        check!(case, planted(name).iter().all(|p| plants.contains(p)), "planting for {:?} (got {plants:?})", planted(name));
        for x in &lst {
            check!(case, !falsy(&x["seed"]) && !arr(&x["products"]).is_empty(), "{}: seed and products ({x})", x["plant"]);
            check!(case, !falsy(&x["tower"]), "{}: a tower that takes {} ({x})", x["plant"], x["seed"]);
        }
        check!(
            case,
            before_status.contains(&format!("Planting: {} -> {} -> ", lst[0]["seed"].as_str().unwrap_or(""), lst[0]["plant"].as_str().unwrap_or(""))),
            "the planting clause in the status ({before_status})"
        );
        if name == "obsidiax" {
            // The seed filter itself: vanilla's tower lists its seeds (not nil, which takes any) and iron-rock-seed isn't one.
            let vanilla = parse(
                &w.lua(r##"local e = prototypes.entity["agricultural-tower"] local a = e and e.accepted_seeds local o = {listed = a ~= nil, iron = false} for _, x in pairs(a or {}) do if (type(x) == "table" and x.name or x) == "iron-rock-seed" then o.iron = true end end rcon.print(helpers.table_to_json(o))"##)
                    .await?,
            )?;
            check_eq!(case, vanilla, json!({"listed": true, "iron": false}), "vanilla agricultural-tower doesn't take iron-rock-seed ({vanilla})");
            check!(case, !lst.iter().any(|x| x["tower"]["item"] == "agricultural-tower"), "no rock plant gets vanilla's tower");
        }
        // After imports, makeable, research by doing and fuels (research by doing survives the cap), at most 280 chars.
        let s = before_status;
        let at = |part: &str| s.find(part).map(|i| i as i64).unwrap_or(-1);
        if !arr(&before["world"]["dynamic"]["imports"]).is_empty() {
            check!(case, s.starts_with("Imports: "), "imports first ({s})");
        }
        if !arr(&before["world"]["dynamic"]["research_by_doing"]).is_empty() {
            check!(case, at("Research by doing: ") >= 0 && at("Research by doing: ") < at("Planting: "), "research by doing kept, before planting ({s})");
        }
        check!(case, at("Fuels: ") >= 0 && at("Fuels: ") < at("Planting: "), "planting after fuels ({s})");
        check!(case, wire::len(&clause(s)) <= 340, "the clause within 340 ({})", wire::len(&clause(s)));
        check!(case, wire::len(s) <= 600, "status within 600");
        let (t0, t1) = (&lst[0]["tower"], &later[0]["tower"]);
        check_eq!(case, t0["unlocked"], json!(false), "{} locked at the start ({t0})", t0["item"]);
        if falsy(&t0["supplied"]) {
            check!(case, falsy(&t0["usable"]) && clause(before_status).contains("not unlocked"), "\"not unlocked\" before ({})", clause(before_status));
        }
        let after_status = after["status"].as_str().unwrap_or("");
        check!(case, !falsy(&t1["unlocked"]) && !clause(after_status).contains("not unlocked"), "after {tech}: unlocked ({t1}; {})", clause(after_status));
        match name {
            "obsidiax" => {
                // Rock seeds go only in Obsidiax's tower, which the failed engineer's chest holds with seeds and cubes.
                check_eq!(case, t0["item"], json!("obsidiax-agricultural-tower"), "Obsidiax's own tower (vanilla's doesn't take rock seeds)");
                check_eq!(case, t0["supplied"], json!("starter chest"), "the tower is in the starter chest");
                check_eq!(case, lst.iter().find(|x| x["plant"] == "iron-rock-tree").map(|x| und(x, "seed_from")), Some(json!("starter chest")), "iron-rock-seed in the starter chest");
            }
            "gleba" | "gleba-reborn" => {
                check_eq!(case, t0["item"], json!("agricultural-tower"), "Gleba's tower");
                check_eq!(case, lst.iter().find(|x| x["plant"] == "jellystem").map(|x| und(x, "seed_from")), Some(json!("held")), "the kit's jellynut-seed is held");
            }
            "lignumis" => {
                check!(case, !falsy(&t0["burner"]) && !falsy(&t0["energy"]), "Lignumis's burner tower with a fuel ({t0})");
            }
            _ => {}
        }
        Ok::<(), String>(())
    }
    .await;
    if verdict.is_err() {
        eprintln!(
            "{name}: planting before: {}\nstatus: {before_status}",
            json!(lst)
        );
        eprintln!(
            "{name}: planting after {tech}: {}\nstatus: {}",
            json!(later),
            after["status"].as_str().unwrap_or("")
        );
    }
    verdict?;
    println!("  planting (before): {}", clause(before_status));
    let after_clause = clause(after["status"].as_str().unwrap_or(""));
    println!(
        "  planting (after {tech}): {}",
        if after_clause.is_empty() {
            format!(
                "(left out by the status cap: {})",
                after["status"].as_str().unwrap_or("")
            )
        } else {
            after_clause
        }
    );
    let x = &lst[0];
    Ok(format!(
        "planting: {} plants; tower {} ({}) -> unlocked after {tech}",
        lst.len(),
        x["tower"]["item"].as_str().unwrap_or("undefined"),
        if !falsy(&x["tower"]["usable"]) {
            "usable"
        } else {
            "not usable"
        }
    ))
}

// Cold: the brief says machines freeze only where the planet requires heating (Obsidiax, not Nauvis).
pub(in super::super::super) fn check_cold_brief(name: &str, brief: &str) -> R<String> {
    let case = "planets/cold";
    let cold = brief.contains("freeze away from heat");
    if name == "obsidiax" {
        check!(
            case,
            cold && brief.contains("obsidiax-foundry")
                && !re(r"assembling-machine|\d+ more")?.is_match(brief),
            "the brief names Obsidiax's own freezing buildings ({brief})"
        );
        let nature = re(r"Nature|Spoils")?.find(brief).map(|m| m.start());
        // (`indexOf` gives -1 without a "Cold:", which is before anything.)
        check!(
            case,
            nature.is_none_or(|n| brief.find("Cold:").is_none_or(|c| c < n)),
            "cold before nature and spoils ({brief})"
        );
    } else {
        check!(case, !cold, "no freezing on {name} ({brief})");
    }
    Ok(if cold {
        format!(
            "cold: {}",
            re(r"Cold: [^.]*\.")?
                .find(brief)
                .map_or("undefined", |m| m.as_str())
        )
    } else {
        "cold: not said".into()
    })
}
