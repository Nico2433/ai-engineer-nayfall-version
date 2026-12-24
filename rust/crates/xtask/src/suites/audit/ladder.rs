//! What is read off the prototypes where a list or a number was copied: the science ladder and the sorting cell's scrap chance.
//! The second needs Space Age, with a mod of the test's that changes the chance.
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

pub(super) async fn ladder(server: &Server) -> R<()> {
    case(server, "ladder", LADDER).await?;
    let space_age = server
        .lua("rcon.print(tostring(script.active_mods['space-age'] ~= nil))")
        .await?;
    for (name, code) in [("scrap_chance", SCRAP)] {
        if space_age.trim() == "true" {
            case(server, name, code).await?;
        } else if wanted(name) {
            skip(name, "needs TEST_SPACE_AGE=1");
        }
    }
    Ok(())
}
