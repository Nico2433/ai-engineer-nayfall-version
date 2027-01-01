//! `place` with none of the piece held or stored: its ingredients are come by as `craft` does (stored ones are taken), what is left
//! short is dug where it can be.
use super::{HEAD, case};
use crate::R;
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};

/// A bare field with power for nothing: `chest(stock)` an own chest holding `stock`, `ore(name)` a patch a few tiles off.
const FIELD: &str = r#"local function clear() for _, x in pairs(s.find_entities_filtered{area = {{-120, -120}, {120, 120}}}) do if x ~= e then x.destroy() end end end
    clear() mod('jobs').stop(rec) mod('crafts').stop(rec, 'request') mod('crafts').resume(rec) rec.crafts = nil e.clear_items_inside() e.teleport({0, 0})
    rec.defense = {kit_on = false} storage.goals, storage.sources_seen, storage.sources_counts, storage.base_supply, rec.put_away = {}, nil, nil, nil, nil
    storage.pg_was, storage.pg_built = rec.auto, rec.built rec.auto, rec.built = nil, {}
    local function own(n, x, y) local m = put(n, x, y) rec.built[m.unit_number] = m return m end
    local function chest(stock) local c = own("steel-chest", -3.5, 0.5) for name, n in pairs(stock) do c.insert{name = name, count = n} end end
    local function ore(name) for x = 8, 11 do for y = -2, 1 do s.create_entity{name = name, position = {x + 0.5, y + 0.5}, amount = 5000} end end end
    "#;

pub(super) async fn cases(server: &Server) -> R<()> {
    for (name, ground, args, built) in [
        (
            "place_stored",
            r#"chest{stone = 20}"#,
            r#"{item = "stone-furnace", x = 3, y = 3}"#,
            "stone-furnace",
        ),
        (
            "place_parts_stored",
            r#"f.recipes["assembling-machine-1"].enabled = true
            local stock = {} for _, i in ipairs(f.recipes["assembling-machine-1"].ingredients) do stock[i.name] = i.amount end chest(stock)"#,
            r#"{item = "assembling-machine-1", x = 3.5, y = 3.5}"#,
            "assembling-machine-1",
        ),
        // (What is stored is taken, the stone it has none of is dug.)
        (
            "place_part_dug",
            r#"ore("stone")
            local stock = {} for _, i in ipairs(f.recipes["burner-mining-drill"].ingredients) do if i.name ~= "stone-furnace" then stock[i.name] = i.amount end end chest(stock)
            for x = 2, 5 do for y = 2, 5 do s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 500} end end"#,
            r#"{item = "burner-mining-drill", x = 4, y = 4}"#,
            "burner-mining-drill",
        ),
        (
            "place_drill_chest",
            r#"chest{wood = 8} e.insert{name = "burner-mining-drill", count = 1}
            for x = 2, 5 do for y = 2, 5 do s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 500} end end"#,
            r#"{item = "burner-mining-drill", x = 4, y = 4, output = "chest"}"#,
            "wooden-chest",
        ),
        // Nothing held or stored, stone near: it digs, as before.
        (
            "place_dug",
            r#"ore("stone")"#,
            r#"{item = "stone-furnace", x = 3, y = 3}"#,
            "stone-furnace",
        ),
    ] {
        if !super::wanted(name) {
            continue;
        }
        let code = format!(
            "{HEAD} {FIELD} {ground} local ok, why = pcall(mod('jobs').start, rec, 'place', {args}) \
             storage.pg_said = not ok and (type(why) == 'table' and why.message or tostring(why)) or nil rcon.print('')"
        );
        modl(server, &code).await?;
        wait_ticks(server, 1500).await?;
        case(
            server,
            name,
            &format!(
                "local job = rec.job and rec.job.describe local n = s.count_entities_filtered{{name = '{built}', area = {{{{-2, -2}}, {{10, 10}}}}}} \
                 local said = tostring(storage.pg_said) .. ' / ' .. tostring(job) rec.auto, rec.built = storage.pg_was, storage.pg_built mod('jobs').stop(rec) \
                 for _, x in pairs(s.find_entities_filtered{{area = {{{{-120, -120}}, {{120, 120}}}}}}) do if x ~= e then x.destroy() end end e.clear_items_inside() \
                 assert(n == 1, 'not placed: ' .. said)"
            ),
        )
        .await?;
    }
    Ok(())
}
