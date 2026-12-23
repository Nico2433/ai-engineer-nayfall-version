//! Each kind of start, checked against the game itself, not world.lua: the tiles' fluids, what nearby things
//! give when mined, a few spoil results, recipes and trigger technologies, from docs/research/planet-starts.md. Each case also checks
//! the mod answers and keeps its tool catalog among the case's mods. `PLANET=a,b` picks cases (default all, one after another, a new
//! server each, then Gleba again for the brief).
use crate::R;
use crate::case::falsy;
use crate::game::ToolResult;
use crate::harness::with_session;
use crate::planets::{NAMES, RADIUS, World, options, start_planet};
use crate::server::Server;
use crate::suites::ports;
use crate::suites::util::{list, pins_agree, tpl, und};
use crate::{check, check_eq, check_match};
use engineer_core::tips::{TIP_MAX, TIPS_MAX, clean_text, fit_tips};
use engineer_core::wire;
use regex::Regex;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

mod advice;
mod late;
mod lignumis;
mod peat;
mod site;
mod steam;
mod world;

pub(crate) fn re(p: &str) -> R<Regex> {
    Regex::new(p).map_err(|e| format!("bad pattern {p}: {e}"))
}

/// A tool answer as the TS sees it: `ok`, and `result` or `error` (the other absent, as `undefined`).
pub(crate) fn tv(r: &ToolResult) -> Value {
    if r.ok {
        json!({"ok": true, "result": r.result})
    } else {
        json!({"ok": false, "error": r.error})
    }
}

/// `game.tool` as the TS `tool` helper of the checks: the answer as a value.
pub(crate) async fn tool(w: &World<'_>, name: &str, args: Value) -> R<Value> {
    Ok(tv(&w.game.tool(name, args).await?))
}

pub(crate) fn strs(v: &Value) -> Vec<String> {
    list(v)
        .iter()
        .map(|x| x.as_str().unwrap_or("").to_string())
        .collect()
}

pub(crate) fn keys(v: &Value) -> Vec<String> {
    v.as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

/// `want.every((w) => list?.includes(w))`.
pub(crate) fn has(v: &Value, want: &[&str]) -> bool {
    let l = list(v);
    want.iter().all(|w| l.iter().any(|x| x == w))
}

/// JavaScript's `Object.values` of a Lua table that may be an array or an object.
pub(crate) fn values(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Object(o) => o.values().cloned().collect(),
        _ => vec![],
    }
}

pub(crate) fn parse(s: &str) -> R<Value> {
    wire::parse(s.trim()).map_err(|e| format!("not JSON ({e}): {s}"))
}

const ASK: &str = r#"{"triggers":["steam-power","electronics","landfill","recycling","wood-science-pack","obsidiax-welcome","biochamber"],"spoil":["iron-bacteria","copper-bacteria","gold-bacteria","iron-rock-bacteria","copper-rock-bacteria"],"recipes":["scrap-recycling"],"uses":["iron-bacteria","iron-rock-bacteria"],"unlocks":["biochamber"],"researched":["planet-discovery-obsidiax"],"remains":["fulgoran-ruin-vault","fulgoran-ruin-big"]}"#;

const FACTS: &str = r##"local s=game.surfaces[@S@] local o=game.forces.player.get_spawn_position(s) local r=@R@ local a={{o.x-r,o.y-r},{o.x+r,o.y+r}} local ask=helpers.json_to_table(@ASK@) local F={resources={},categories={},tiles={},nature={},triggers={},spoil={},recipes={},uses={},unlocks={},researched={},remains={}} for _,e in pairs(s.find_entities_filtered{type="resource",area=a}) do F.resources[e.name]=(F.resources[e.name] or 0)+1 F.categories[e.name]=e.prototype.resource_category end for _,t in pairs(s.find_tiles_filtered{area=a}) do local x=F.tiles[t.name] if not x then local f=t.prototype.fluid x={n=0,fluid=f and f.name} F.tiles[t.name]=x end x.n=x.n+1 end for _,e in pairs(s.find_entities_filtered{type={"simple-entity","tree","plant","fish"},area=a}) do local x=F.nature[e.name] if not x then local m=e.prototype.mineable_properties local p={} for _,q in pairs(m and m.products or {}) do p[#p+1]=q.name end x={n=0,products=p} F.nature[e.name]=x end x.n=x.n+1 end for _,n in pairs(ask.triggers) do local t=prototypes.technology[n] if t and t.research_trigger then F.triggers[n]=t.research_trigger end end for _,n in pairs(ask.spoil) do local i=prototypes.item[n] if i then F.spoil[n]={to=i.spoil_result and i.spoil_result.name,ticks=i.get_spoil_ticks()} end end for _,n in pairs(ask.recipes) do local rc=prototypes.recipe[n] if rc then local p={} for _,q in pairs(rc.products) do p[#p+1]=q.name end F.recipes[n]=p end end for _,n in pairs(ask.uses) do local u={} for rn,rc in pairs(prototypes.recipe) do for _,i in pairs(rc.ingredients) do if i.name==n then local p={} for _,q in pairs(rc.products) do p[#p+1]=q.name end u[rn]=p end end end F.uses[n]=u end for _,n in pairs(ask.unlocks) do local t=prototypes.technology[n] if t then local l={} for _,e in pairs(t.effects) do if e.type=="unlock-recipe" then l[#l+1]=e.recipe end end F.unlocks[n]=l end end for _,n in pairs(ask.researched) do local t=game.forces.player.technologies[n] if t then F.researched[n]=t.researched end end for _,n in pairs(ask.remains) do local p=prototypes.entity[n] if p then local ok,v=pcall(function() return p.remains_when_mined end) if not ok then F.remains[n]="unreadable" else local l={} for _,q in pairs(v or {}) do l[#l+1]=q.name end F.remains[n]=l end end end F.seeds={} for n,it in pairs(prototypes.item) do local p=it.plant_result if p then local y={} for _,q in pairs(p.mineable_properties.products or {}) do y[#y+1]=q.name end F.seeds[n]={plant=p.name,yields=y} end end F.plant_techs={} for n,t in pairs(prototypes.technology) do local tr=t.research_trigger if tr and tr.type=="mine-entity" then local es={} for _,e in pairs(tr.entities or {}) do local en=type(e)=="table" and e.name or e local ep=prototypes.entity[en] if ep and ep.type=="plant" then es[#es+1]=en end end if #es>0 then local pre={} for pn in pairs(t.prerequisites) do pre[#pre+1]=pn end F.plant_techs[n]={plants=es,pre=pre} end end end local c=prototypes.entity["failed-engineer"] and s.find_entities_filtered{name="failed-engineer",limit=1}[1] if c then local it={} for _,q in pairs(c.get_inventory(defines.inventory.chest).get_contents()) do it[q.name]=q.count end F.chest={at=c.position.x..","..c.position.y,items=it} end rcon.print(helpers.table_to_json(F))"##;

// ---- the checks of each case, on the facts read from the game ----

fn fluids(f: &Value) -> BTreeSet<String> {
    values(&f["tiles"])
        .iter()
        .filter_map(|t| t["fluid"].as_str().map(String::from))
        .collect()
}

fn no_patches(f: &Value, ores: &[&str]) -> R<()> {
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

fn trigger(f: &Value, tech: &str, kind: &str, what: &str) -> R<()> {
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
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Object(_) => "[object Object]".into(),
        other => other.to_string(),
    }
}

fn spoils(f: &Value, item: &str, to: &str, ticks: i64) -> R<()> {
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

fn gives(f: &Value, entity: &str, items: &[&str]) -> R<()> {
    check!(
        "planets/facts",
        has(&f["nature"][entity]["products"], items),
        "{entity} near spawn gives {} (got {})",
        items.join(", "),
        f["nature"][entity]["products"]
    );
    Ok(())
}

fn seed(f: &Value, item: &str, plant: &str, yields: &[&str]) -> R<()> {
    check!(
        "planets/facts",
        f["seeds"][item]["plant"] == plant && has(&f["seeds"][item]["yields"], yields),
        "{item} grows {plant} yielding {} (got {})",
        yields.join(", "),
        f["seeds"][item]
    );
    Ok(())
}

fn strom(f: &Value) -> R<()> {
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

fn check_facts(name: &str, f: &Value) -> R<()> {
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

// The game's tips each start gets (mod/scripts/ui/tips.lua's rule), from docs/research/planet-starts.md section 2.
fn expected_tips(name: &str) -> &'static [&'static str] {
    match name {
        "nauvis" => &[],
        "gleba" | "gleba-reborn" => &[
            "gleba-briefing",
            "agriculture",
            "spoilables",
            "spoilables-result",
            "spoilables-research",
        ],
        "lignumis" => &[
            "lignumis-briefing",
            "lignumis-burner-agriculture",
            "lignumis-noise",
            "lignumis-steam",
            "lignumis-escaping",
        ],
        // Obsidiax ships none: its compat pack's (mod/scripts/compat/obsidiax.lua).
        "obsidiax" => &[
            "ai-engineer-obsidiax-planting",
            "ai-engineer-obsidiax-seeds",
            "ai-engineer-obsidiax-bacteria",
            "ai-engineer-obsidiax-cubes",
            "ai-engineer-obsidiax-cold",
            "ai-engineer-obsidiax-ice",
        ],
        _ => &["fulgora-briefing", "lightning-mechanics"],
    }
}

async fn check_tips(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/tips";
    let tips = w.game.tips(Some(&w.surface)).await?;
    let ids: Vec<String> = tips.iter().map(|t| t.id.clone()).collect();
    let all = format!("{:?}", tips);
    let r = async {
        let mut got = ids.clone();
        got.sort();
        let mut want: Vec<String> = expected_tips(name).iter().map(|s| s.to_string()).collect();
        want.sort();
        check_eq!(case, got, want, "{name}'s tips");
        let unknown = re("Unknown key")?;
        for t in &tips {
            check!(
                case,
                !t.title.is_empty() && !t.text.is_empty(),
                "{} has a title and a text",
                t.id
            );
            check!(
                case,
                !unknown.is_match(&format!("{}{}", t.title, t.text)),
                "{} translated",
                t.id
            );
        }
        let fit = fit_tips(&tips, TIP_MAX, TIPS_MAX);
        let rich = re(r"[\[\]]|__|Unknown control")?;
        for t in &fit {
            check!(
                case,
                !rich.is_match(&format!("{}{}", t.title, t.text)),
                "{} has no rich text or placeholders left: {}: {}",
                t.id,
                t.title,
                t.text
            );
            check!(
                case,
                wire::len(&t.title) + wire::len(&t.text) <= TIP_MAX,
                "{} within {TIP_MAX}",
                t.id
            );
        }
        check!(
            case,
            fit.iter()
                .map(|t| wire::len(&t.title) + wire::len(&t.text))
                .sum::<usize>()
                <= TIPS_MAX,
            "all within {TIPS_MAX}"
        );
        if name == "obsidiax" {
            check_eq!(
                case,
                fit.len(),
                ids.len(),
                "every Obsidiax compat tip fits the caps"
            );
            let all = fit
                .iter()
                .map(|t| format!("{}: {}", t.title, t.text))
                .collect::<Vec<_>>()
                .join(" ");
            for fact in [
                "rock plants",
                "1000 lava",
                "obsidiax-ice-foundry",
                "turn into stone 5 minutes",
                "fuel of the obsidiax-foundry, the obsidiax-ice-foundry",
                "obsidiax-lab",
                "within 4 tiles of lava",
                "on frozen ground also give 1 ice",
            ] {
                check!(case, all.contains(fact), "the Obsidiax tips say \"{fact}\"");
            }
        }
        // English: the server's language (a headless one has no other).
        if !fit.is_empty() {
            check_match!(
                case,
                fit.iter()
                    .map(|t| t.text.clone())
                    .collect::<Vec<_>>()
                    .join(" "),
                r"\b(the|and|to)\b",
                "English text"
            );
        }
        Ok::<String, String>(format!(
            "{} tips{}",
            ids.len(),
            if fit.len() < ids.len() {
                format!(", {} after caps", fit.len())
            } else {
                String::new()
            }
        ))
    }
    .await;
    if r.is_err() {
        eprintln!("{name}: tips found: {all}");
    }
    r
}

// The system prompt's world section the app makes from the world and tips ops (as the runner does): the brief always, tips exactly
// when the planet has some. Printed whole but on Nauvis (its pack).
async fn print_notes(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/notes";
    let here = w.game.world(json!({})).await?;
    let tips = fit_tips(&w.game.tips(None).await?, TIP_MAX, TIPS_MAX);
    let facts = engineer_core::prompt::WorldFacts {
        planet: here["world"]["planet"]
            .as_str()
            .or(here["world"]["surface"].as_str())
            .map(String::from),
        brief: here["brief"].as_str().map(String::from),
        tips: Some(tips.clone()),
        patches: None,
        unavailable: None,
    };
    let notes = engineer_core::prompt::world_notes(Some(&facts))
        .trim()
        .to_string();
    let brief = here["brief"].as_str().unwrap_or("");
    check!(
        case,
        !brief.is_empty() && notes.contains(&format!("This world:\n- {brief}")),
        "{name}: the brief is in the notes"
    );
    check_eq!(
        case,
        notes.contains("Tips for this planet:"),
        !tips.is_empty(),
        "{name}: tips in the notes exactly when there are some"
    );
    let n = wire::len(&notes);
    let size = format!(
        "{n} chars, about {} tokens by the app's estimate ({} at 4 a token)",
        n.div_ceil(3),
        n.div_ceil(4)
    );
    Ok(if name == "nauvis" {
        format!("system prompt world section: {size}")
    } else {
        format!("system prompt world section ({size}):\n{notes}")
    })
}

// What a headless server prints for a tip's __CONTROL__ placeholders, and that cleaning removes them.
async fn check_placeholders(w: &World<'_>) -> R<()> {
    let raw = w
        .lua(r#"rcon.print({"tips-and-tricks-item-description.clear-cursor"})"#)
        .await?;
    println!(
        "  headless clear-cursor tip: {}",
        json!(raw.chars().take(120).collect::<String>())
    );
    let clean = clean_text(&raw);
    check!(
        "planets/placeholders",
        !re(r"[\[\]]|__|Unknown control")?.is_match(&clean),
        "clear-cursor cleaned: {clean}"
    );
    Ok(())
}

// Recipes of several categories under Gleba Reborn, judged by every category, not the first: iron-bacteria (organic, crafting) is
// hand-craftable (the world op's count), and the ore recipe (hand-crafting, advanced-crafting, organic) gets an assembler through
// goals' graph and plan (hand-crafting has no machine).
async fn check_categories(w: &World<'_>) -> R<String> {
    let case = "planets/categories";
    let (multi, hand) = ("gleba-reborn-iron-ore-precipitation", "iron-bacteria");
    let wh = json!({"surface": w.surface, "position": {"x": 0, "y": 0}});
    let cats = w
        .lua(&format!(r#"rcon.print(table.concat(prototypes.recipe["{multi}"].categories, ",") .. "|" .. table.concat(prototypes.recipe["{hand}"].categories, ","))"#))
        .await?;
    check_eq!(
        case,
        cats,
        "hand-crafting,advanced-crafting,organic|organic,crafting",
        "{multi}'s and {hand}'s categories"
    );
    let craftable = async || -> R<i64> {
        let v = w.game.world(wh.clone()).await?;
        v["world"]["dynamic"]["hand_craftable"]
            .as_i64()
            .ok_or_else(|| format!("[{case}] no hand_craftable count"))
    };
    let before = craftable().await?;
    // (Enabling a recipe isn't research: the cached dynamic facts are dropped by hand.)
    w.lua(&format!(
        r#"game.forces.player.recipes["{hand}"].enabled = true"#
    ))
    .await?;
    w.lua("__ai-engineer-nayfall__ storage.world_dynamic = {} rcon.print(1)")
        .await?;
    let after = craftable().await?;
    check_eq!(
        case,
        after,
        before + 1,
        "{hand} hand-craftable once enabled (world op: {before} -> {after})"
    );
    let got = w
        .lua(&tpl(
            r##"__ai-engineer-nayfall__ local m = {} m.goals = mod('goals') m.plan = mod('plan') local force, surface = game.forces.player, game.surfaces["@S@"] local g = m.goals.game_graph(force, surface) local r = g.recipe("@M@") local gm = g.machine(r.category) local pm, pc = m.plan.recipe_machine(m.plan.context(force), prototypes.recipe["@M@"]) rcon.print(table.concat({r.category, gm and gm.name or "none", pc or "none", pm and pm.proto.name or "none"}, "|"))"##,
            &[("S", &w.surface), ("M", &multi)],
        ))
        .await?;
    // (iron-ore itself is a mined source, so a goal never reaches this recipe: the graph and plan are asked directly.)
    check_eq!(
        case,
        got,
        "advanced-crafting|assembling-machine-1|advanced-crafting|assembling-machine-1",
        "{multi}: goals' graph category and machine, plan.recipe_machine's (got {got})"
    );
    Ok(format!(
        "{hand} hand-craftable; {multi} in {}",
        got.split('|').nth(1).unwrap_or("")
    ))
}

// What reach.makeable (the mod's) says at the start, per case: `yes`/`no` items asserted, `show` printed. `locked`: recipes that must
// still be locked at the start (why an item is `no` in the planet's real mechanics). `water`: also assert fluid_makeable("water")
// equals whether the offshore pump's recipe is enabled. `stage`: an entity some ruin breaks down into, which must count as present
// through that ruin.
struct Makeable {
    yes: &'static [&'static str],
    no: &'static [&'static str],
    show: &'static [&'static str],
    locked: &'static [&'static str],
    water: bool,
    stage: Option<&'static str>,
}

fn makeable_of(name: &str) -> Makeable {
    let m = |yes, no, show, locked, water, stage| Makeable {
        yes,
        no,
        show,
        locked,
        water,
        stage,
    };
    match name {
        "nauvis" => m(
            &[
                "iron-plate",
                "copper-plate",
                "stone-brick",
                "iron-gear-wheel",
            ],
            &[],
            &[],
            &[],
            true,
            None,
        ),
        "gleba" | "gleba-reborn" => m(
            &["iron-plate", "copper-plate", "iron-ore"],
            &[],
            &[],
            &[],
            false,
            None,
        ),
        // Gold ore from stromatolites, smelted; no iron on Lignumis (it's brought from Nauvis).
        "lignumis" => m(
            &["gold-plate", "gold-ore"],
            &["iron-plate"],
            &[],
            &[],
            false,
            None,
        ),
        // Rock bacteria by hand from the rock trees; smelting them into plates (iron-bacteria-raw) needs research first.
        "obsidiax" => m(
            &["iron-rock-bacteria", "stone"],
            &["iron-plate"],
            &[],
            &["iron-bacteria-raw"],
            false,
            None,
        ),
        // Scrap by hand, stone and copper cable from the ruins; iron and solid fuel only through scrap recycling, unlocked by
        // mining the vault (research).
        "fulgora" => m(
            &["scrap", "stone", "copper-cable"],
            &["iron-plate", "solid-fuel"],
            &[],
            &["scrap-recycling"],
            false,
            None,
        ),
        // Fulgora Extended's ruins give iron plates and solid fuel by hand (scrap recycling is still locked).
        _ => m(
            &["scrap", "solid-fuel", "iron-plate"],
            &[],
            &["ice", "explosives", "stone"],
            &["scrap-recycling"],
            false,
            Some("fulgoran-ruin-vault"),
        ),
    }
}

async fn check_makeable(name: &str, w: &World<'_>) -> R<String> {
    let case = "planets/makeable";
    let want = makeable_of(name);
    let items: Vec<&str> = want
        .yes
        .iter()
        .chain(want.no)
        .chain(want.show)
        .copied()
        .collect();
    let pre = format!(
        r##"__ai-engineer-nayfall__ local R = mod('reach') local f, s = game.forces.player, game.surfaces["{}"] local c = f.get_spawn_position(s) local items = helpers.json_to_table('{}') "##,
        w.surface,
        json!(items)
    );
    // A profile's worth of questions on a new context: first with nothing built yet (prototype tables, map scans), then again with
    // the map answers cached in storage (as every later profile is).
    let run = r##"local ctx = R.context(f, s, c, {fluids = true}) local res = {} for _, i in ipairs(items) do res[i] = R.makeable(ctx, i) end "##;
    let water = if want.water {
        r##"extra.water = R.fluid_makeable(ctx, "water") extra.pump = f.recipes["offshore-pump"].enabled "##
    } else {
        ""
    };
    let stage = match want.stage {
        Some(st) => tpl(
            r##"local ok, rem = pcall(function() return prototypes.entity["@T@"].remains_when_mined end) local child = ok and rem and rem[1] and rem[1].name extra.stage = child extra.stage_on_map = child and s.count_entities_filtered{name = child, position = c, radius = 256} extra.ruin_on_map = s.count_entities_filtered{name = "@T@", position = c, radius = 256} extra.stage_present = child and R.present(ctx, child) "##,
            &[("T", &st)],
        ),
        None => String::new(),
    };
    let code = format!(
        r##"{pre}local p1 = helpers.create_profiler() {run} p1.stop() local p2 = helpers.create_profiler() {run} p2.stop() local extra = {{}} {water}extra.locked = {{}} for _, r in ipairs(helpers.json_to_table('{}') or {{}}) do extra.locked[r] = f.recipes[r] and f.recipes[r].enabled end {stage}local more = {{}} for _, i in ipairs(items) do more[#more + 1] = i end for _, i in ipairs({{"iron-gear-wheel", "stone-furnace", "burner-mining-drill", "electronic-circuit", "wood", "spoilage", "nutrients", "iron-ore", "copper-ore"}}) do more[#more + 1] = i end extra.order = {{}} local function both_ways(list, tag, shallow) local fw, bw = R.context(f, s, c, {{fluids = true}}), R.context(f, s, c, {{fluids = true}}) local a, b = {{}}, {{}} for _, i in ipairs(list) do a[i] = R.makeable(fw, i) end for k = #list, 1, -1 do b[list[k]] = R.makeable(bw, list[k]) end for _, i in ipairs(list) do local alone = shallow and R.makeable(R.context(f, s, c, {{fluids = true}}), i) if (shallow and alone and not (a[i] and b[i])) or (not shallow and a[i] ~= b[i]) then extra.order[#extra.order + 1] = tag .. i .. ": " .. tostring(a[i]) .. " forwards, " .. tostring(b[i]) .. " backwards, " .. tostring(alone) .. " alone" end end end both_ways(more, "") extra.asked = #more local depth = R.MAX_DEPTH R.MAX_DEPTH = 2 local ok, err = pcall(both_ways, {{"burner-mining-drill", "stone-furnace", "iron-gear-wheel", "iron-plate", "copper-plate", "iron-ore", "stone"}}, "depth 2: ", true) R.MAX_DEPTH = depth if not ok then extra.order[#extra.order + 1] = tostring(err) end rcon.print(helpers.table_to_json({{res = res, extra = extra}})) rcon.print({{"", "cold ", p1}}) rcon.print({{"", "warm ", p2}})"##,
        json!(want.locked)
    );
    let out = w.lua(&code).await?;
    let lines: Vec<&str> = out.split('\n').collect();
    let got = parse(lines[0])?;
    let timing = lines[1..]
        .iter()
        .map(|l| l.replace("Duration: ", ""))
        .collect::<Vec<_>>()
        .join(", ");
    let ex = &got["extra"];
    let verdict = async {
        check_eq!(case, values(&ex["order"]), Vec::<Value>::new(), "{name}: the same answers whatever order they're asked in (at depth 2: never false where the question alone is true)");
        for i in want.yes {
            check_eq!(case, got["res"][*i], json!(true), "{name}: {i} makeable");
        }
        for i in want.no {
            check_eq!(case, got["res"][*i], json!(false), "{name}: {i} not makeable at the start");
        }
        for (r, on) in ex["locked"].as_object().into_iter().flatten() {
            check_eq!(case, on, &json!(false), "{name}: {r} still locked at the start (why the \"no\" items are no)");
        }
        if want.water {
            check_eq!(case, ex["water"], ex["pump"], "{name}: water makeable exactly when the offshore pump's recipe is enabled ({})", ex["pump"]);
        }
        if let Some(st) = want.stage {
            check!(case, !falsy(&ex["stage"]) && ex["ruin_on_map"].as_f64().is_some_and(|n| n > 0.0), "{st} near spawn breaks down into something");
            check_eq!(case, ex["stage_present"], json!(true), "{} ({} on the map) counts as present through {st}", ex["stage"], ex["stage_on_map"]);
        }
        Ok::<(), String>(())
    }
    .await;
    if verdict.is_err() {
        eprintln!("{name}: makeable: {got}");
    }
    verdict?;
    let shown = got["res"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(i, ok)| format!("{i} {}", if *ok == json!(true) { "yes" } else { "no" }))
        .collect::<Vec<_>>()
        .join(", ");
    let water_text = if ex.get("water").is_some() {
        format!(
            ", water {}",
            if ex["water"] == json!(true) {
                "yes"
            } else {
                "no"
            }
        )
    } else {
        String::new()
    };
    let stage_text = if !falsy(&ex["stage"]) {
        format!(
            "; {} present via {} ({} itself on the map)",
            wire::display(ex.get("stage")),
            want.stage.unwrap_or(""),
            ex["stage_on_map"]
        )
    } else {
        String::new()
    };
    Ok(format!(
        "makeable: {shown} ({} asked both ways, same answers){water_text}{stage_text}; time {timing}",
        ex["asked"]
    ))
}

// Uranium ore needs sulfuric acid to mine: with a patch at spawn and the electric drill and circuits unlocked (makeable by hand),
// it's still not makeable while the acid isn't, with fluids counted or not.
async fn check_uranium(w: &World<'_>) -> R<String> {
    let out = w
        .lua(&tpl(
            r##"__ai-engineer-nayfall__ local R = mod('reach') local f, s = game.forces.player, game.surfaces["@S@"] local c = f.get_spawn_position(s) for x = 0, 3 do for y = 0, 3 do s.create_entity{name = "uranium-ore", position = {c.x + 20 + x, c.y + 20 + y}, amount = 1000} end end for _, n in ipairs({"electric-mining-drill", "electronic-circuit", "copper-cable"}) do f.recipes[n].enabled = true end local fl, it = R.context(f, s, c, {fluids = true}), R.context(f, s, c) rcon.print(helpers.table_to_json({present = R.present(fl, "uranium-ore"), drill = R.makeable(fl, "electric-mining-drill"), acid = R.fluid_makeable(fl, "sulfuric-acid"), with_fluids = R.makeable(fl, "uranium-ore"), items_only = R.makeable(it, "uranium-ore")}))"##,
            &[("S", &w.surface)],
        ))
        .await?;
    let u = parse(&out)?;
    check_eq!(
        "planets/uranium",
        u,
        json!({"present": true, "drill": true, "acid": false, "with_fluids": false, "items_only": false}),
        "uranium ore present and an electric drill makeable, but no sulfuric acid: not makeable (got {out})"
    );
    Ok("uranium ore: present, electric drill makeable, no sulfuric acid -> not makeable".into())
}

/// One case: a new server, every check in the TS order.
async fn one(name: &str, brief_of: &RefCell<BTreeMap<String, String>>, server: &Server) -> R<()> {
    let started = Instant::now();
    let w = start_planet(server, name, None).await?;
    if name == "lignumis" {
        println!("  {}", lignumis::check_fresh_walk(&w).await?);
        println!("  {}", steam::check_pipe_net(&w).await?);
    }
    let raw = w
        .lua(&tpl(
            FACTS,
            &[
                ("S", &json!(w.surface)),
                ("R", &(RADIUS * 32)),
                ("ASK", &json!(ASK)),
            ],
        ))
        .await?;
    if !raw.starts_with('{') {
        return Err(format!("Reading the facts failed: {raw}"));
    }
    let facts = parse(&raw)?;
    if let Err(e) = check_facts(name, &facts) {
        eprintln!(
            "{name}: what the game has: {}",
            serde_json::to_string_pretty(&facts).unwrap_or_default()
        );
        return Err(e);
    }
    println!("  {}", late::check_kit(name, &w).await?);
    println!("  {}", late::check_milestones(name, &w).await?);
    let tipped = check_tips(name, &w).await?;
    println!("  {}", late::check_compat(name, &w).await?);
    if name == "nauvis" {
        check_placeholders(&w).await?;
    }
    if name == "gleba-reborn" {
        println!("  {}", check_categories(&w).await?);
    }
    println!("  {}", check_makeable(name, &w).await?);
    let (brief, line) = world::check_world(name, &w, &facts).await?;
    brief_of
        .borrow_mut()
        .insert(name.to_string(), brief.clone());
    println!("  {line}");
    pins_agree(
        w.server,
        &format!("game.surfaces[{}]", json!(w.surface)),
        60,
    )
    .await?;
    // (Planting at the start, before the other checks research anything; checked with the tower flip later.)
    let planting_before = w.game.world(json!({})).await?;
    if name == "obsidiax" {
        println!("  {}", site::check_fuel_hint(&w).await?);
    }
    println!("  {}", print_notes(name, &w).await?);
    if name == "obsidiax" || name == "fulgora" {
        println!("  {}", peat::check_native(name, &w).await?);
    }
    println!("  {}", peat::check_fuel(name, &w).await?);
    if name == "fulgora" || name == "fulgora-ext" {
        println!("  {}", world::check_no_fuel(name, &w).await?);
    }
    println!("  {}", world::check_imports(name, &w).await?);
    if ["gleba", "gleba-reborn", "fulgora", "fulgora-ext"].contains(&name) {
        println!("  {}", world::check_oil(name, &w).await?);
    }
    if name == "lignumis" {
        println!("  {}", peat::check_burner_plan(&w).await?);
        println!("  {}", lignumis::check_stone_effort(&w).await?);
        println!("  {}", lignumis::check_outpost_blockers(&w).await?);
        println!("  {}", peat::check_peat_chest(&w).await?);
        println!("  {}", peat::check_peat_chest_safety(&w).await?);
        println!("  {}", peat::check_peat_ring(&w).await?);
        println!("  {}", lignumis::check_supply_chest(&w).await?);
        println!("  {}", lignumis::check_next_pack(&w).await?);
        println!("  {}", lignumis::check_gold_outlet(&w).await?);
    }
    println!("  {}", peat::check_rev(&w).await?);
    println!("  {}", peat::check_modded(name, &w).await?);
    if name == "nauvis" {
        println!("  {}", check_uranium(&w).await?);
    }
    if ["obsidiax", "lignumis", "fulgora", "nauvis"].contains(&name) {
        println!("  {}", advice::check_advice(name, &w).await?);
    }
    if name == "obsidiax" {
        println!("  {}", advice::check_starter_chest(&w).await?);
    }
    println!("  {}", advice::check_liquids(name, &w).await?);
    println!(
        "  {}",
        advice::check_planting(name, &w, &planting_before).await?
    );
    if name == "obsidiax" || name == "nauvis" {
        println!("  {}", advice::check_cold_brief(name, &brief)?);
    }
    if name == "obsidiax" {
        println!("  {}", site::check_obsidiax_site(&w).await?);
        println!("  {}", site::check_lava_heat(&w).await?);
        println!("  {}", site::check_lab_energy(&w).await?);
    }
    if name == "gleba" {
        println!("  {}", late::check_tower_planners(&w).await?);
    }
    if name == "lignumis" {
        println!("  {}", site::check_tower_soil(&w).await?);
        println!("  {}", lignumis::check_seed_loop(&w, false).await?);
        println!("  {}", lignumis::check_seed_loop(&w, true).await?);
        println!("  {}", lignumis::check_gold_farm(&w).await?);
    }
    if name == "gleba" || name == "nauvis" {
        println!("  {}", late::check_plant_hints(&w, name).await?);
    }
    println!("  {}", late::check_brief_stable(&w, &brief).await?);
    println!("  {}", late::check_no_second_kit(&w).await?);
    if name == "lignumis" {
        println!("  {}", steam::check_pipe_join(&w).await?);
        println!("  {}", steam::check_supply(&w).await?);
    }
    if name == "obsidiax" {
        println!("  {}", site::check_seed_goal(&w).await?);
        println!("  {}", site::check_replan(&w).await?);
        println!("  {}", site::check_burner_science(&w).await?);
    }
    if ["lignumis", "fulgora", "nauvis"].contains(&name) {
        println!("  {}", late::check_trigger_exec(name, &w).await?);
    }
    if name == "fulgora" {
        println!("  {}", late::check_delivery(&w).await?);
        println!("  {}", late::check_recycle_step(&w).await?);
    }
    let copy = if name == "obsidiax" {
        " (fixture copy)"
    } else {
        ""
    };
    let patches = {
        let k = keys(&facts["resources"]);
        if k.is_empty() {
            "no patches".to_string()
        } else {
            k.join(", ")
        }
    };
    println!(
        "{name}: passed{copy} (on {}, {}; {} chunks generated; {patches}; {tipped}; {} s)",
        w.surface,
        w.tile,
        w.chunks,
        started.elapsed().as_secs()
    );
    Ok(())
}

pub async fn run() -> R<()> {
    let wanted = std::env::var("PLANET")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| NAMES.join(","));
    let names: Vec<String> = wanted
        .split(',')
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();
    for n in &names {
        if !NAMES.contains(&n.as_str()) {
            return Err(format!(
                "No planet case {n}; there are {}",
                NAMES.join(", ")
            ));
        }
    }
    // The brief of a case started twice (a new server each time) must be the same: it's from map generation only.
    let again = "gleba";
    with_session("planets", async |session| {
        let briefs = RefCell::new(BTreeMap::new());
        let mut failed = 0;
        for name in &names {
            let o = options(name, ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| one(name, &briefs, server).await)
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("{name}: FAILED {e}");
            }
        }
        let expected = briefs.borrow().get(again).cloned();
        if let Some(expected) = expected {
            let o = options(again, ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, again, None).await?;
                    let b = w.game.world(json!({})).await?;
                    check_eq!(
                        "planets/again",
                        und(&b, "brief"),
                        json!(expected),
                        "{again}: the same brief on a second new server"
                    );
                    println!("{again} again: the same brief on a second new server");
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("{again} again: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "fulgora") {
            let o = options("fulgora", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "fulgora", None).await?;
                    println!("  {}", late::check_busy_machines(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("fulgora busy machines: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "fulgora") {
            let o = options("fulgora", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "fulgora", None).await?;
                    println!("  {}", late::check_recycler_build(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("fulgora recycler: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "fulgora") {
            let o = options("fulgora", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "fulgora", None).await?;
                    println!("  {}", late::check_sorting_fresh(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("fulgora sorting fresh: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "fulgora") {
            for (science, drill) in [(false, false), (true, false), (false, true)] {
                let o = options("fulgora", ports::PLANETS)?;
                let r = session
                    .server(o, async |server: &Server| {
                        let w = start_planet(server, "fulgora", None).await?;
                        println!("  {}", late::check_sorting_cell(&w, science, drill).await?);
                        Ok(())
                    })
                    .await;
                if let Err(e) = r {
                    failed += 1;
                    eprintln!(
                        "fulgora sorting cell (science {science}, drill {drill}): FAILED {e}"
                    );
                }
            }
        }
        if names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_cube_fuel(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax cube fuel: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_cube_cycle(&w, 0, false).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax cube cycle: FAILED {e}");
            }
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_cube_cycle(&w, 0, true).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax cubes in the tower: FAILED {e}");
            }
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_cube_cycle(&w, 2, false).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax cube bootstrap: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_farm_supply(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax farm supply: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_far_lava(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax far lava: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_seed_loop(&w).await?);
                    println!("  {}", site::check_hand_busy(&w).await?);
                    println!("  {}", site::check_plant_clear(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax seed loop: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_midrun_exhaust(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax mid-run exhaust: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_soak(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax soak: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_no_coal(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax no coal: FAILED {e}");
            }
        }
        if names.iter().any(|n| n == "obsidiax") {
            let o = options("obsidiax", ports::PLANETS)?;
            let r = session
                .server(o, async |server: &Server| {
                    let w = start_planet(server, "obsidiax", None).await?;
                    println!("  {}", site::check_column_search(&w).await?);
                    Ok(())
                })
                .await;
            if let Err(e) = r {
                failed += 1;
                eprintln!("obsidiax column search: FAILED {e}");
            }
        }
        if failed > 0 {
            println!("{failed} planet checks failed.");
            return Err(format!("{failed} planet checks failed"));
        }
        println!("All {} planet cases passed.", names.len());
        Ok(())
    })
    .await
}
