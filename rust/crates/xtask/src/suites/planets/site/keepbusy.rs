use super::*;

// The owner's live findings 2026-11-30 (docs/roadmap.md), the cases that are the mod's own logic:
// (1) Obsidiax's lab runs on heat (a heat energy source: no fuel, no poles), and keep-busy's lab choice says it "needs power";
// (2) scripts place a machine that freezes away from heat: every spot check (util.can_build, what planners and keep-busy use) refuses
//     a spot no heat source or compat pack reaches, by the same helper `place`'s note reads (site.stays_warm).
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
    // (2) The spot checks: a foundry far from lava and heat is refused by can_build, one by lava or a hot pipe is not; the same helper
    // tells both. (On ground the test lays itself: whether the map had a spot away from lava within reach was luck.)
    let spots = parse(
        &w.lua(&format!(
            r##"{ai}local SI = mod('site') local F = "obsidiax-foundry" local o = {{}} local function warm(p) return SI.stays_warm(s, F, p, 0) end local far = {{x = math.floor(e.position.x) - 99.5, y = math.floor(e.position.y) - 99.5}} local area = {{{{far.x - 20, far.y - 20}}, {{far.x + 50, far.y + 20}}}} s.request_to_generate_chunks(far, 3) s.force_generate_chunk_requests() for _, x in pairs(s.find_entities_filtered{{area = area}}) do if x.type ~= "character" then x.destroy() end end local ground, t = s.get_tile(e.position).name, {{}} for x = far.x - 20, far.x + 50 do for y = far.y - 20, far.y + 20 do t[#t + 1] = {{name = ground, position = {{x, y}}}} end end s.set_tiles(t) o.far = far o.far_warm = warm(far) o.far_build = U.can_build(s, f, F, far, 0) local q = s.find_non_colliding_position(F, {{far.x + 30, far.y}}, 20, 1, true) local h = s.create_entity{{name = "heat-pipe", position = {{q.x - 2, q.y}}, force = f}} h.temperature = 800 o.near_warm = q and warm(q) or false o.near_build = q and U.can_build(s, f, F, q, 0) or false o.vanilla_build = U.can_build(s, f, "wooden-chest", far, 0) rcon.print(helpers.table_to_json(o))"##
        ))
        .await?,
    )?;
    check!(
        case,
        falsy(&spots["far_warm"]) && falsy(&spots["far_build"]),
        "away from heat the foundry spot is refused ({spots})"
    );
    check!(
        case,
        !falsy(&spots["near_warm"]) && !falsy(&spots["near_build"]),
        "by a hot heat pipe it's allowed ({spots})"
    );
    check!(
        case,
        !falsy(&spots["vanilla_build"]),
        "a chest (nothing to freeze) is allowed anywhere ({spots})"
    );
    Ok(format!("lab energy {}, foundry spot checks", got["kind"]))
}
