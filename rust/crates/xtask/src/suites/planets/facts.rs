//! The facts of each start, read from the game and checked.
use super::*;

pub(super) const ASK: &str = r#"{"triggers":["steam-power","electronics","landfill","recycling","wood-science-pack","obsidiax-welcome","biochamber"],"spoil":["iron-bacteria","copper-bacteria","gold-bacteria","iron-rock-bacteria","copper-rock-bacteria"],"recipes":["scrap-recycling"],"uses":["iron-bacteria","iron-rock-bacteria"],"unlocks":["biochamber"],"researched":["planet-discovery-obsidiax"],"remains":["fulgoran-ruin-vault","fulgoran-ruin-big"]}"#;

pub(super) const FACTS: &str = r##"local s=game.surfaces[@S@] local o=game.forces.player.get_spawn_position(s) local r=@R@ local a={{o.x-r,o.y-r},{o.x+r,o.y+r}} local ask=helpers.json_to_table(@ASK@) local F={resources={},categories={},tiles={},nature={},triggers={},spoil={},recipes={},uses={},unlocks={},researched={},remains={}} for _,e in pairs(s.find_entities_filtered{type="resource",area=a}) do F.resources[e.name]=(F.resources[e.name] or 0)+1 F.categories[e.name]=e.prototype.resource_category end for _,t in pairs(s.find_tiles_filtered{area=a}) do local x=F.tiles[t.name] if not x then local f=t.prototype.fluid x={n=0,fluid=f and f.name} F.tiles[t.name]=x end x.n=x.n+1 end for _,e in pairs(s.find_entities_filtered{type={"simple-entity","tree","plant","fish"},area=a}) do local x=F.nature[e.name] if not x then local m=e.prototype.mineable_properties local p={} for _,q in pairs(m and m.products or {}) do p[#p+1]=q.name end x={n=0,products=p} F.nature[e.name]=x end x.n=x.n+1 end for _,n in pairs(ask.triggers) do local t=prototypes.technology[n] if t and t.research_trigger then F.triggers[n]=t.research_trigger end end for _,n in pairs(ask.spoil) do local i=prototypes.item[n] if i then F.spoil[n]={to=i.spoil_result and i.spoil_result.name,ticks=i.get_spoil_ticks()} end end for _,n in pairs(ask.recipes) do local rc=prototypes.recipe[n] if rc then local p={} for _,q in pairs(rc.products) do p[#p+1]=q.name end F.recipes[n]=p end end for _,n in pairs(ask.uses) do local u={} for rn,rc in pairs(prototypes.recipe) do for _,i in pairs(rc.ingredients) do if i.name==n then local p={} for _,q in pairs(rc.products) do p[#p+1]=q.name end u[rn]=p end end end F.uses[n]=u end for _,n in pairs(ask.unlocks) do local t=prototypes.technology[n] if t then local l={} for _,e in pairs(t.effects) do if e.type=="unlock-recipe" then l[#l+1]=e.recipe end end F.unlocks[n]=l end end for _,n in pairs(ask.researched) do local t=game.forces.player.technologies[n] if t then F.researched[n]=t.researched end end for _,n in pairs(ask.remains) do local p=prototypes.entity[n] if p then local ok,v=pcall(function() return p.remains_when_mined end) if not ok then F.remains[n]="unreadable" else local l={} for _,q in pairs(v or {}) do l[#l+1]=q.name end F.remains[n]=l end end end F.seeds={} for n,it in pairs(prototypes.item) do local p=it.plant_result if p then local y={} for _,q in pairs(p.mineable_properties.products or {}) do y[#y+1]=q.name end F.seeds[n]={plant=p.name,yields=y} end end F.plant_techs={} for n,t in pairs(prototypes.technology) do local tr=t.research_trigger if tr and tr.type=="mine-entity" then local es={} for _,e in pairs(tr.entities or {}) do local en=type(e)=="table" and e.name or e local ep=prototypes.entity[en] if ep and ep.type=="plant" then es[#es+1]=en end end if #es>0 then local pre={} for pn in pairs(t.prerequisites) do pre[#pre+1]=pn end F.plant_techs[n]={plants=es,pre=pre} end end end local c=prototypes.entity["failed-engineer"] and s.find_entities_filtered{name="failed-engineer",limit=1}[1] if c then local it={} for _,q in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do it[q.name]=q.count end F.chest={at=c.position.x..","..c.position.y,items=it} end rcon.print(helpers.table_to_json(F))"##;

// ---- the checks of each case, on the facts read from the game ----

pub(super) fn fluids(f: &Value) -> BTreeSet<String> {
    values(&f["tiles"])
        .iter()
        .filter_map(|t| t["fluid"].as_str().map(String::from))
        .collect()
}

pub(super) fn no_patches(f: &Value, ores: &[&str]) -> R<()> {
    for o in ores {
        check!(
            "planets/facts",
            falsy(&f["resources"][*o]),
            "no {o} patch ({} tiles found)",
            f["resources"][*o]
        );
    }
    Ok(())
}

pub(super) fn trigger(f: &Value, tech: &str, kind: &str, what: &str) -> R<()> {
    let t = &f["triggers"][tech];
    let item = &t["item"];
    let got = if let Some(n) = item.get("name").filter(|n| !n.is_null()) {
        js_string(n)
    } else if !item.is_null() {
        js_string(item)
    } else if let Some(n) = t["entity"].get("name").filter(|n| !n.is_null()) {
        js_string(n)
    } else {
        strs(&t["entities"]).join(",")
    };
    check!(
        "planets/facts",
        t["type"] == kind && got.split(',').any(|x| x == what),
        "{tech}: {kind} {what} (got {t})"
    );
    Ok(())
}

/// JavaScript's `String(v)` of a JSON value.
pub(super) fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(_) => "[object Object]".into(),
        other => other.to_string(),
    }
}

pub(super) fn spoils(f: &Value, item: &str, to: &str, ticks: i64) -> R<()> {
    check_eq!(
        "planets/facts",
        vec![
            und(&f["spoil"][item], "to"),
            und(&f["spoil"][item], "ticks")
        ],
        vec![json!(to), json!(ticks)],
        "{item} spoils into {to} in {ticks} ticks"
    );
    Ok(())
}

pub(super) fn gives(f: &Value, entity: &str, items: &[&str]) -> R<()> {
    check!(
        "planets/facts",
        has(&f["nature"][entity]["products"], items),
        "{entity} near spawn gives {} (got {})",
        items.join(", "),
        f["nature"][entity]["products"]
    );
    Ok(())
}

pub(super) fn seed(f: &Value, item: &str, plant: &str, yields: &[&str]) -> R<()> {
    check!(
        "planets/facts",
        f["seeds"][item]["plant"] == plant && has(&f["seeds"][item]["yields"], yields),
        "{item} grows {plant} yielding {} (got {})",
        yields.join(", "),
        f["seeds"][item]
    );
    Ok(())
}

pub(super) fn strom(f: &Value) -> R<()> {
    no_patches(
        f,
        &["iron-ore", "copper-ore", "coal", "uranium-ore", "crude-oil"],
    )?;
    check!(
        "planets/facts",
        !falsy(&f["resources"]["stone"]),
        "a stone patch ({} tiles)",
        f["resources"]["stone"]
    );
    gives(f, "iron-stromatolite", &["iron-ore", "iron-bacteria"])?;
    gives(f, "copper-stromatolite", &["copper-ore", "copper-bacteria"])?;
    check!(
        "planets/facts",
        fluids(f).contains("water"),
        "water tiles (wetlands, lakes)"
    );
    Ok(())
}

pub(super) fn check_facts(name: &str, f: &Value) -> R<()> {
    let case = "planets/facts";
    match name {
        "nauvis" => {
            for o in ["iron-ore", "copper-ore", "coal", "stone"] {
                check!(
                    case,
                    !falsy(&f["resources"][o]),
                    "a {o} patch ({} tiles)",
                    f["resources"][o]
                );
            }
            check!(case, fluids(f).contains("water"), "water");
            gives(f, "huge-rock", &["stone", "coal"])?;
            trigger(f, "steam-power", "craft-item", "iron-plate")?;
            trigger(f, "electronics", "craft-item", "copper-plate")?;
        }
        "gleba" => {
            strom(f)?;
            seed(f, "yumako-seed", "yumako-tree", &["yumako"])?;
            seed(f, "jellynut-seed", "jellystem", &["jellynut"])?;
            spoils(f, "iron-bacteria", "iron-ore", 3600)?;
            trigger(f, "steam-power", "mine-entity", "iron-stromatolite")?;
            trigger(f, "electronics", "mine-entity", "copper-stromatolite")?;
            trigger(f, "landfill", "mine-entity", "stone")?;
        }
        "gleba-reborn" => {
            strom(f)?;
            seed(f, "yumako-seed", "yumako-tree", &["yumako"])?;
            // Bacteria spoil into spoilage, not ore: ore comes from the biochamber's recipes.
            spoils(f, "iron-bacteria", "spoilage", 18000)?;
            spoils(f, "copper-bacteria", "spoilage", 18000)?;
            let to_ore: Vec<String> = f["uses"]["iron-bacteria"]
                .as_object()
                .map(|o| {
                    o.iter()
                        .filter(|(_, p)| has(p, &["iron-ore"]))
                        .map(|(r, _)| r.clone())
                        .collect()
                })
                .unwrap_or_default();
            check!(
                case,
                to_ore
                    .iter()
                    .any(|r| has(&f["unlocks"]["biochamber"], &[r.as_str()])),
                "biochamber unlocks iron bacteria -> ore (recipes to ore: {to_ore:?}; biochamber unlocks {})",
                f["unlocks"]["biochamber"]
            );
        }
        "lignumis" => {
            no_patches(f, &["iron-ore", "copper-ore", "coal"])?;
            check!(
                case,
                !falsy(&f["resources"]["peat"]) && !falsy(&f["resources"]["stone"]),
                "peat and stone patches ({}, {} tiles)",
                f["resources"]["peat"],
                f["resources"]["stone"]
            );
            check!(
                case,
                !falsy(&f["resources"]["gold-patch"])
                    && f["categories"]["gold-patch"] != "basic-solid",
                "a gold patch that isn't basic mining ({})",
                f["categories"]["gold-patch"]
            );
            gives(f, "gold-stromatolite", &["gold-ore", "gold-bacteria"])?;
            spoils(f, "gold-bacteria", "gold-ore", 3600)?;
            trigger(f, "wood-science-pack", "craft-item", "lumber")?;
            // Planted trees aren't the wild ones (tree-plant vs tree-01...): planted by Lignumis's soil, not by name.
            seed(f, "tree-seed", "tree-plant", &["wood"])?;
        }
        "obsidiax" => {
            check_eq!(
                case,
                keys(&f["resources"]),
                Vec::<String>::new(),
                "no resource patches"
            );
            check!(case, fluids(f).contains("lava"), "lava");
            gives(f, "iron-rock-tree", &["iron-rock-bacteria", "stone"])?;
            gives(f, "copper-rock-tree", &["copper-rock-bacteria", "stone"])?;
            gives(f, "wood-rock-tree", &["wood", "coal", "stone"])?;
            spoils(f, "iron-rock-bacteria", "stone", 18000)?;
            trigger(f, "obsidiax-welcome", "mine-entity", "iron-rock-tree")?;
            seed(
                f,
                "iron-rock-seed",
                "iron-rock-tree",
                &["iron-rock-bacteria", "stone"],
            )?;
            seed(f, "wood-rock-seed", "wood-rock-tree", &["wood", "stone"])?;
            // The planet link: the welcome research needs the one that unlocks Obsidiax and names the starter rock plants.
            let welcome = &f["plant_techs"]["obsidiax-welcome"];
            check!(
                case,
                !falsy(welcome)
                    && has(
                        &welcome["plants"],
                        &["iron-rock-tree", "copper-rock-tree", "wood-rock-tree"]
                    )
                    && has(
                        &json!(values(&welcome["pre"])),
                        &["planet-discovery-obsidiax"]
                    ),
                "obsidiax-welcome needs planet-discovery-obsidiax and names the rock plants (got {welcome})"
            );
            check!(
                case,
                values(&f["uses"]["iron-rock-bacteria"])
                    .iter()
                    .any(|p| has(p, &["iron-plate"])),
                "fresh rock bacteria make iron plates"
            );
            // (The copied first visit.)
            check_eq!(
                case,
                f["researched"]["planet-discovery-obsidiax"],
                json!(true),
                "Obsidiax discovered"
            );
            check_eq!(
                case,
                f["chest"]["at"],
                json!("4,10"),
                "the failed engineer's chest at (4,10)"
            );
            check_eq!(
                case,
                f["chest"]["items"]["lucky-coin"],
                json!(6),
                "6 lucky coins in it"
            );
        }
        "fulgora" => {
            check_eq!(
                case,
                keys(&f["resources"]),
                vec!["scrap".to_string()],
                "scrap is the only patch"
            );
            check!(
                case,
                !falsy(&f["nature"]["fulgoran-ruin-vault"]),
                "a fulgoran-ruin-vault within {RADIUS} chunks"
            );
            check!(
                case,
                fluids(f).contains("heavy-oil") && !fluids(f).contains("water"),
                "heavy oil, no water tiles"
            );
            let tree = re("tree")?;
            check!(
                case,
                !keys(&f["nature"])
                    .iter()
                    .any(|n| n == "fish" || tree.is_match(n)),
                "no trees or fish"
            );
            trigger(f, "recycling", "mine-entity", "fulgoran-ruin-vault")?;
            check!(
                case,
                has(&f["recipes"]["scrap-recycling"], &["solid-fuel", "ice"]),
                "scrap recycles into solid fuel and ice"
            );
        }
        "fulgora-ext" => {
            check!(
                case,
                !falsy(&f["nature"]["fulgoran-ruin-vault"]),
                "a fulgoran-ruin-vault within {RADIUS} chunks"
            );
            check_eq!(
                case,
                f["tiles"]["oil-ocean-deep"]["fluid"],
                json!("fulgora-sludge"),
                "deep ocean gives sludge"
            );
            check_eq!(
                case,
                f["tiles"]["oil-ocean-shallow"]["fluid"],
                json!("fulgora-chemical-muck"),
                "shallow ocean gives chemical muck"
            );
            // Fulgora Extended changes only those two tiles: the "-2" variants keep heavy oil (its fulgora.lua).
            let oily: Vec<String> = f["tiles"]
                .as_object()
                .map(|o| {
                    o.iter()
                        .filter(|(_, t)| t["fluid"] == "heavy-oil")
                        .map(|(n, _)| n.clone())
                        .collect()
                })
                .unwrap_or_default();
            let two = re(r"-2$")?;
            check!(
                case,
                oily.iter().all(|n| two.is_match(n)),
                "heavy oil only on the -2 ocean tiles (got {oily:?})"
            );
            if !oily.is_empty() {
                println!(
                    "  note: heavy oil is still on {}",
                    oily.iter()
                        .map(|n| format!("{n} ({} tiles)", f["tiles"][n]["n"]))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            let scrap = &f["recipes"]["scrap-recycling"];
            check!(
                case,
                !has(scrap, &["solid-fuel"])
                    && !has(scrap, &["ice"])
                    && has(
                        scrap,
                        &["iron-plate", "display-panel", "scrap-decayed-uranium"]
                    ),
                "scrap recycling: no solid fuel or ice; iron plate, display panel, decayed uranium (got {scrap})"
            );
            gives(
                f,
                "fulgoran-ruin-small",
                &["solid-fuel", "explosives", "ice"],
            )?;
            let remains = &f["remains"]["fulgoran-ruin-vault"];
            check!(
                case,
                remains.as_array().is_some_and(|a| !a.is_empty()),
                "the vault breaks down in stages (remains_when_mined: {remains})"
            );
        }
        _ => return Err(format!("no checks for {name}")),
    }
    Ok(())
}
