//! What is read off the prototypes where a list was copied: the science ladder.
use super::case;
use crate::R;
use crate::server::Server;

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

pub(super) async fn ladder(server: &Server) -> R<()> {
    case(server, "ladder", LADDER).await
}
