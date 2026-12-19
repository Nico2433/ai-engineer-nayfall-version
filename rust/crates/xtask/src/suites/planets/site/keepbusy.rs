use super::*;

// The owner's live findings 2026-11-30 (docs/roadmap.md), the cases that are the mod's own logic:
// (1) Obsidiax's lab runs on heat (a heat energy source: no fuel, no poles), and keep-busy's lab choice says it "needs power";
pub(crate) async fn check_lab_energy(w: &World<'_>) -> R<String> {
    let case = "planets/lab-energy";
    let ai = r##"__ai-engineer-nayfall__ local rec = storage.engineers[0] local e = rec.entity local s = e.surface local f = e.force local U, C = mod('util'), mod('cells') "##;
    tool(w, "stop", json!({})).await?;
    // The lab's recipe unlocked (its research isn't the point), and a technology its inputs take (any: read from the prototypes).
    let got = parse(
        &w.lua(&format!(
            r##"{ai}local lab = prototypes.entity["obsidiax-lab"] local o = {{kind = U.energy_kind(lab)}} local item = lab.items_to_place_this[1].name f.recipes[item].enabled = true local tech for _, name in ipairs((function() local t = {{}} for n in pairs(f.technologies) do t[#t + 1] = n end table.sort(t) return t end)()) do local x = f.technologies[name] if #x.research_unit_ingredients > 0 and U.lab_takes(lab, x) and not x.researched then tech = x break end end o.tech = tech and tech.name local name, why = C.pick_lab(rec, tech, {{search_center = function() return e.position end}}) o.picked = name o.why = why rcon.print(helpers.table_to_json(o))"##
        ))
        .await?,
    )?;
    check_eq!(
        case,
        got["kind"],
        json!("heat"),
        "the lab's energy read from its prototype ({got})"
    );
    check_eq!(
        case,
        got["picked"],
        json!("obsidiax-lab"),
        "keep-busy builds the heat lab, no \"needs power\" ({got})"
    );
    Ok(format!("lab energy {}", got["kind"]))
}
