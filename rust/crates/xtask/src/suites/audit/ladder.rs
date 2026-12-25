//! What is read off the prototypes where a list or a number was copied: the science ladder, the sorting cell's scrap chance, and the
//! labs that get poles. The last two need Space Age, with a mod of the test's that changes the chance.
use super::{case, wanted};
use crate::R;
use crate::case::skip;
use crate::server::Server;
use serde_json::json;

/// Scrap gives low-density structure twice as often as the game's own.
pub(super) fn fixture() -> (String, Vec<(String, String)>) {
    let name = "aie-test-scrap";
    (
        name.into(),
        vec![
            (
                "info.json".into(),
                json!({"name": name, "version": "1.0.0", "title": name, "author": "test",
                    "factorio_version": "2.1", "dependencies": ["base", "space-age"]})
                .to_string(),
            ),
            (
                "data-updates.lua".into(),
                r#"for _, p in ipairs(data.raw.recipe["scrap-recycling"].results) do
  if p.name == "low-density-structure" then p.shared_probability.max = p.shared_probability.min + 0.02 end
end
-- (A drill of higher quality mines a wider area, as some mods have it: audit/drill_digs.)
data.raw["mining-drill"]["electric-mining-drill"].quality_affects_mining_radius = true
-- (Another burner drill and pipe of the same size and group, as a mod's tiers would be: audit/columns/rows.)
for kind, name in pairs({["mining-drill"] = "burner-mining-drill", pipe = "pipe"}) do
  local new = "aie-test-" .. (kind == "pipe" and "pipe" or "drill")
  local e, i = table.deepcopy(data.raw[kind][name]), table.deepcopy(data.raw.item[name])
  e.name, e.minable.result, i.name, i.place_result = new, new, new, new
  data:extend{e, i}
end
"#
                .into(),
            ),
        ],
    )
}

// The base seven in today's order (then the planets' own), keep-busy's goals the same seven and the mall as before, and the plan tool
// going on to a planet's pack once the base ones are done.
const LADDER: &str = r#"local sa = script.active_mods['space-age']
    local want = {'automation', 'logistic', 'military', 'chemical', 'production', 'utility', 'space'}
    local planets = {'agricultural', 'metallurgic', 'electromagnetic', 'cryogenic', 'promethium'}
    if sa then for _, n in ipairs(planets) do want[#want + 1] = n end end
    for i, n in ipairs(want) do want[i] = n .. '-science-pack' end
    local got = table.concat(mod('core.labs').ladder(), ' ')
    assert(got == table.concat(want, ' '), 'the ladder: ' .. got)
    storage.goals = {}
    local seq = {}
    for _ = 1, 20 do
      local pack = G.next_autonomous(rec, true, false)
      if not pack then break end
      seq[#seq + 1] = pack:gsub('%-science%-pack', '')
      G.pass_over(rec, pack)
    end
    storage.goals = {}
    assert(table.concat(seq, ' ') == 'automation logistic mall military chemical production utility', 'keep-busy: ' .. table.concat(seq, ' '))
    if sa then
      for _, n in ipairs(planets) do f.technologies[n .. '-science-pack'].researched = false end
      local ok, out = pcall(mod('tools').run, 0, 'plan', {})
      for _, n in ipairs(planets) do f.technologies[n .. '-science-pack'].researched = true end
      local said = serpent.line(out)
      assert(ok and said:find('agricultural-science-pack', 1, true), 'the plan: ' .. said:sub(1, 600))
    end"#;

const SCRAP: &str = r#"local S, r = mod('salvage'), prototypes.recipe['scrap-recycling']
    local got = S.sort_limit(e, {from = 'low-density-structure', machine = 'recycler', yield = 1}, 0, false)
    local want = 60 * prototypes.entity['recycler'].get_crafting_speed() / r.energy * S.UPTIME[0] * 0.02
    assert(got and math.abs(got - want) < 1e-6, 'the limit: ' .. tostring(got) .. ', wanted ' .. want)"#;

// The plain lab locked: the biolab is the one to build, and it goes where a powered pole reaches it.
const LAB_POLES: &str = r#"local H, state = mod('autopilot_helpers').H, mod('autopilot_core').state(rec)
    local home, lab = {x = 40.5, y = -40.5}, f.recipes['lab']
    for _, o in pairs(s.find_entities_filtered{position = home, radius = 30}) do if o.type ~= 'character' then o.destroy() end end
    local tiles = {} for x = 10, 70 do for y = -70, -10 do tiles[#tiles + 1] = {name = 'grass-1', position = {x, y}} end end s.set_tiles(tiles)
    local power = put('electric-energy-interface', home.x - 3, home.y)
    local pole = put('small-electric-pole', home.x, home.y)
    e.insert{name = 'biolab', count = 1} e.insert{name = 'small-electric-pole', count = 5}
    local was, at = lab.enabled, state.home
    lab.enabled, state.home, state.lab_spot, storage.goals = false, home, nil, {}
    local picked = mod('cells').pick_lab(rec, f.technologies['automation'], H)
    local w = mod('autopilot_survey').survey(rec) w.engine = nil
    local job, why = H.lab_on_power(rec, w, 'biolab')
    local spot = state.lab_spot
    lab.enabled, state.home, state.lab_spot = was, at, nil
    power.destroy() pole.destroy() e.remove_item{name = 'biolab', count = 1}
    assert(picked == 'biolab', 'picked ' .. tostring(picked))
    assert(job and serpent.line(job):find('"biolab"', 1, true), 'no job placing it: ' .. tostring(why) .. ' ' .. serpent.line(job))
    local poles, reach = {home, table.unpack(spot.poles)}, prototypes.entity['small-electric-pole'].get_supply_area_distance()
    local reached = false
    for _, p in ipairs(poles) do
      reached = reached or math.abs(p.x - spot.lab.x) < reach + 2.5 and math.abs(p.y - spot.lab.y) < reach + 2.5
    end
    assert(reached, 'no pole supplies it: ' .. serpent.line(spot))"#;

pub(super) async fn ladder(server: &Server) -> R<()> {
    case(server, "ladder", LADDER).await?;
    let space_age = server
        .lua("rcon.print(tostring(script.active_mods['space-age'] ~= nil))")
        .await?;
    for (name, code) in [("scrap_chance", SCRAP), ("lab_poles", LAB_POLES)] {
        if space_age.trim() == "true" {
            case(server, name, code).await?;
        } else if wanted(name) {
            skip(name, "needs TEST_SPACE_AGE=1");
        }
    }
    Ok(())
}
