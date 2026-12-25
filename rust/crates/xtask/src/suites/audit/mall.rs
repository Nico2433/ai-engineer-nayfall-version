//! The audit's cases of the mall: it chooses its parts like every goal, and a wait on them is said.
use super::{HEAD, case, wanted};
use crate::R;
use crate::case::skip;
use crate::server::Server;
use crate::suites::util::{modl, wait_ticks};

/// No wood anywhere, iron chests and medium poles in the pack, power about, and a mall asked for.
const MALL: &str = r#"storage.goals, storage.sources_seen, rec.job = {}, nil, nil
    for _, o in ipairs(s.find_entities_filtered{type = {'resource', 'tree'}}) do o.destroy() end
    e.clear_items_inside() e.teleport({0, 0})
    for name, n in pairs({['iron-chest'] = 20, ['medium-electric-pole'] = 20, ['iron-plate'] = 400, ['copper-plate'] = 200}) do e.insert{name = name, count = n} end
    local eei = put('electric-energy-interface', 8, 8) eei.power_production, eei.electric_buffer_size = 1000000, 100000000
    for x = -16, 16, 6 do for y = -16, 16, 6 do if not (x == 8 and y == 8) then put('medium-electric-pole', x + 0.5, y + 0.5) end end end
    G.add_mall(rec, 'PLAYER') local g = storage.goals[rec.id].list[1]
    "#;

/// What a mall case leaves behind, taken away.
const CLEAR: &str = r#"local T = mod('tools')
    pcall(T.run, 0, 'stop', {crafting = true}) pcall(T.run, 0, 'queue', {action = 'clear'})
    for _, o in ipairs(s.find_entities_filtered{force = f, area = {{-64, -64}, {64, 64}}}) do if o ~= e then o.destroy() end end
    e.clear_items_inside() rec.crafts, rec.unmade = nil, nil storage.goals, storage.sources_seen = {}, nil "#;

pub(super) async fn cases(server: &Server) -> R<()> {
    let run = async |lua: String| modl(server, &format!("{HEAD}{lua}")).await;

    // The mall chooses its parts as every goal does, and no module's own table goes into the save.
    if wanted("mall_kit") {
        run(format!("{MALL} rcon.print(1)")).await?;
        wait_ticks(server, 5400).await?;
        case(
            server,
            "mall_kit",
            r#"local g = storage.goals[rec.id].list[1]
            local VANILLA = mod('goal_kit').VANILLA
            assert(g.kit, 'no kit')
            local asked = G.cell_kit(f, true, mod('reach').context(f, s, {x = 0, y = 0}), nil, function(n) return e.get_item_count(n) > 0 end)
            assert(serpent.line(g.kit) == serpent.line(asked), serpent.line(g.kit) .. ' not ' .. serpent.line(asked))
            assert(g.block, 'no block: ' .. serpent.line({g.status, g.reason, g.waiting}))
            assert(not rawequal(g.kit, VANILLA) and not rawequal(g.block.kit, VANILLA), "the module's table is saved")"#,
        )
        .await?;
        run(format!("{CLEAR} rcon.print(1)")).await?;
    }

    // Where no tree grows (Fulgora), with iron chests and medium poles held, it takes those and waits for no wood.
    if wanted("mall_fulgora") {
        if !std::env::var("TEST_SPACE_AGE").is_ok_and(|v| v == "1") {
            skip("mall_fulgora", "needs TEST_SPACE_AGE=1");
        } else {
            case(
                server,
                "mall_fulgora",
                r#"local fulgora = game.planets.fulgora.create_surface()
                fulgora.request_to_generate_chunks({0, 0}, 4) fulgora.force_generate_chunk_requests()
                local was = e.position
                storage.goals, storage.sources_seen = {}, nil e.clear_items_inside()
                assert(e.teleport({0, 0}, fulgora), 'not there')
                for name, n in pairs({['iron-chest'] = 20, ['medium-electric-pole'] = 20}) do e.insert{name = name, count = n} end
                local ok, g = pcall(G.add_mall, rec, 'PLAYER')
                e.teleport(was, s) e.clear_items_inside() storage.goals, storage.sources_seen = {}, nil
                assert(ok, type(g) == 'table' and g.message or tostring(g))
                assert(g.kit and g.kit.chest == 'iron-chest' and g.kit.pole == 'medium-electric-pole', serpent.line(g.kit))"#,
            )
            .await?;
        }
    }

    // A part nothing here gives is a wait that is said, the goal blocked on it; with the part to be had, it goes on by itself.
    if wanted("mall_wait") {
        run(format!(
            "{MALL} g.kit = {{chest = 'wooden-chest', inserter = 'inserter', long = 'long-handed-inserter', pole = 'small-electric-pole'}} rcon.print(1)"
        ))
        .await?;
        wait_ticks(server, 3600).await?;
        case(
            server,
            "mall_wait",
            r#"local g = storage.goals[rec.id].list[1]
            assert(g.status == 'BLOCKED', g.status .. ' ' .. serpent.line({g.reason, g.waiting, rec.auto and rec.auto.status}))
            assert(g.reason:find('wood', 1, true), g.reason)
            for name, n in pairs(g.blockers[1].bill) do e.insert{name = name, count = n} end
            storage.goals[rec.id].replan_at = 0"#,
        )
        .await?;
        wait_ticks(server, 900).await?;
        case(
            server,
            "mall_wait",
            r#"local g = storage.goals[rec.id].list[1]
            assert(g.status == 'ACTIVE' or g.status == 'COMPLETE', 'not taken up again: ' .. g.status .. ' ' .. tostring(g.reason))"#,
        )
        .await?;
        run(format!("{CLEAR} rcon.print(1)")).await?;
    }

    // A goal without a kit is a fault, not a vanilla one: a save from before kits has them given on load.
    case(
        server,
        "kitless",
        r#"local K = mod('goal_kit')
        assert(not pcall(K.of, {}), 'a goal with no kit passes for a vanilla one')
        local old = {id = 'g1', kind = 'automate', item = 'iron-gear-wheel', status = 'ACTIVE', surface = s.name, trace = {}, tasks = {},
          block = {placed = true, cells = {}, machines = {}, recipes = {}, outputs = {}}}
        storage.goals = {[rec.id] = {next = 2, list = {old}}}
        G.migrate('0.2.81')
        storage.goals = {}
        assert(old.kit and old.block.kit and old.kit.chest == 'wooden-chest', serpent.line(old.kit))
        assert(not rawequal(old.kit, K.VANILLA) and not rawequal(old.block.kit, K.VANILLA), "the module's table is saved")"#,
    )
    .await
}
