//! The layouts' answers where two files had their own (a block's machines, a player's ghosts...).
use super::wanted;
use crate::R;
use crate::case::skip;
use crate::server::Server;

/// A block's machines are of one size, the only kind `block_shape` draws: a lightning rod's fastest maker is the 4x4
/// electromagnetic plant and its cable's the 3x3 assembler, so the plan takes assemblers, also when one of them can't be had.
/// Needs Space Age.
const BLOCK_SIZES: &str = r#"local P, Sh = mod('block_plan'), mod('block_shape') local pole = prototypes.entity['small-electric-pole']
    s.set_property('magnetic-field', 99) -- (what lightning rods are made under)
    local found, why = P.spec{item = 'lightning-rod', bus = {['steel-plate'] = true, ['stone-brick'] = true, ['copper-plate'] = true}, force = f, surface = s,
      center = {x = 0, y = 0}, belt = 'transport-belt', pole = {name = pole.name, w = 1, h = 1, supply = pole.get_supply_area_distance('normal'), wire = pole.get_max_wire_distance('normal')}}
    assert(found, serpent.line(why))
    local search = Sh.start(found) while not Sh.step(search) do end
    assert(search.block, 'refused: ' .. serpent.line(search.why))
    local held = P.had({steps = found.plan.steps, machines = found.machines}, f, s, function(item) return item == 'assembling-machine-3' and 1 or 0 end)
    local w for _, m in pairs(held.machines) do assert(not w or w == m.w, 'sizes after had: ' .. serpent.line(held.machines)) w = m.w end
    s.set_property('magnetic-field', 90)"#;

pub(super) async fn cases(server: &Server) -> R<()> {
    if wanted("block_sizes") {
        if std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1") {
            super::case_now(server, "block_sizes", BLOCK_SIZES).await?;
        } else {
            skip("block_sizes", "needs TEST_SPACE_AGE=1");
        }
    }
    Ok(())
}
