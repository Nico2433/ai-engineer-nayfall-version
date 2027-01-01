//! The audit's cases of one owner for labs, for which drill feeds what, for the power plant's coal and for which chest
//! takes what is put away.
use super::case;
use crate::R;
use crate::server::Server;

pub(super) async fn cases(server: &Server) -> R<()> {
    // There is a lab however far from it the engineer stands.
    case(
        server,
        "far_lab",
        r#"for _, x in pairs(s.find_entities_filtered{type = "lab"}) do x.destroy() end
        s.request_to_generate_chunks({320, 0}, 1) s.force_generate_chunk_requests()
        local tiles = {} for x = 316, 324 do for y = -4, 4 do tiles[#tiles + 1] = {name = "grass-1", position = {x, y}} end end s.set_tiles(tiles)
        e.teleport({0, 0})
        local lab = put("lab", 320.5, 0.5)
        mod('standing').changed(lab)
        local note = mod('tools_advice').lab_note(rec)
        lab.destroy()
        assert(note and note:find("no power") , "with a lab 320 tiles off: " .. tostring(note))"#,
    )
    .await?;
    // A furnace knows the drill that drops into it, and a drill's receivers are found round a spot.
    case(
        server,
        "drill_feeds",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-20, -20}, {20, 20}}}) do if x ~= e then x.destroy() end end
        for x = 4, 5 do for y = 4, 5 do s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 500} end end
        local drill = put("burner-mining-drill", 5, 5)
        local at = drill.drop_position
        local furnace = put("stone-furnace", math.floor(at.x + 0.5), math.floor(at.y - 0.5))
        local drills = mod('drills')
        local feeders = drills.feeders(furnace)
        assert(#feeders == 1 and feeders[1] == drill, "feeders " .. #feeders)
        local fed = drills.fed(s, f, {x = 0, y = 0}, 64)
        assert(#fed == 1 and fed[1].machine == furnace and fed[1].drills[1] == drill, "fed " .. #fed)
        assert(drills.ore_under(drill).name == "iron-ore")
        assert(mod('jobs_machines').fed_by_drill(furnace, "iron-plate"), "it smelts what the drill mines")
        furnace.destroy() drill.destroy()"#,
    )
    .await?;
    // What a drill digs is what it can mine: not an oil well beside its ore, and the ore only its quality reaches.
    case(
        server,
        "drill_digs",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-20, -20}, {20, 20}}}) do if x ~= e then x.destroy() end end
        local drills = mod('drills')
        s.create_entity{name = "crude-oil", position = {3.5, 3.5}, amount = 100000}
        for x = 4, 5 do for y = 4, 5 do if x + y > 8 then s.create_entity{name = "iron-ore", position = {x + 0.5, y + 0.5}, amount = 500} end end end
        local drill = put("burner-mining-drill", 5, 5)
        local got = drills.ore_under(drill)
        assert(got and got.name == "iron-ore", "beside a well: " .. tostring(got and got.name))
        drill.destroy()
        for _, x in pairs(s.find_entities_filtered{type = "resource", area = {{-20, -20}, {20, 20}}}) do x.destroy() end
        if script.active_mods["quality"] then
          local proto = prototypes.entity["electric-mining-drill"]
          local near, far = proto.get_mining_drill_radius(), proto.get_mining_drill_radius("legendary")
          assert(far > near, "a legendary drill reaches " .. far .. ", a normal one " .. near)
          local d = s.create_entity{name = "electric-mining-drill", position = {10.5, 10.5}, force = f, quality = "legendary"}
          s.create_entity{name = "iron-ore", position = {10.5 + math.floor(far), 10.5}, amount = 500}
          local found = drills.ore_under(d)
          assert(found and found.name == "iron-ore", "at the edge of its wider area: " .. tostring(found and found.name))
          d.destroy()
        end"#,
    )
    .await?;
    // Asked to research an item: the technology of its recipe, but none for what is dug (Space Age: stone is left over by a foundry).
    case(
        server,
        "ground_research",
        r#"local why = {}
        for _, n in ipairs({"stone", "lab"}) do
          local ok, err = pcall(mod('tools').run, rec.id, "research", {technology = n})
          why[n] = ok and "taken" or tostring(type(err) == "table" and err.message or err)
        end
        assert(why.stone:find("Unknown technology stone", 1, true), why.stone)
        assert(why.lab:find("isn't a technology", 1, true), why.lab)"#,
    )
    .await?;
    // Whatever makes electricity is a power machine in the world's facts, as it is to the poles.
    case(
        server,
        "power_kinds",
        r#"local kind = {}
        for _, m in ipairs(mod('world_facts').protos().machines) do kind[m.entity] = m.kind end
        local left = {}
        for _, n in ipairs({"solar-panel", "fusion-generator", "lightning-rod"}) do
          if prototypes.entity[n] and kind[n] ~= "power" then left[#left + 1] = n end
        end
        assert(#left == 0, "not counted as power: " .. table.concat(left, ", "))"#,
    )
    .await?;
    // Coal drills are for the engineer's own boilers: somebody else's need none of its coal.
    case(
        server,
        "their_boilers",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-40, -40}, {40, 40}}}) do if x ~= e then x.destroy() end end
        e.teleport({-10, -10}) storage.goals = {}
        for x = 4, 12 do for y = 4, 12 do s.create_entity{name = "coal", position = {x + 0.5, y + 0.5}, amount = 5000} end end
        put("small-electric-pole", 1.5, 8.5) put("electric-energy-interface", -1, 9)
        local engine = put("steam-engine", -20.5, 20.5)
        local theirs = put("boiler", -20, 30)
        local was = rec.auto
        e.clear_items_inside() e.insert{name = "electric-mining-drill", count = 4} e.insert{name = "wooden-chest", count = 4}
        e.insert{name = "small-electric-pole", count = 4}
        local function ask()
          rec.auto = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}}
          return mod('autopilot_steam').coal_mine(rec, {engine = engine, count = {}, poles = {}})
        end
        local ok, a, why = pcall(ask)
        mod('built').add(rec, theirs)
        local ok2, b = pcall(ask)
        mod('built').remove(rec, theirs.unit_number)
        rec.auto = was e.clear_items_inside()
        assert(ok and ok2, tostring(a) .. tostring(b))
        assert(a == nil, "a mine for boilers that aren't its own: " .. serpent.line({a, why}))
        assert(b and b.describe:find("coal"), "a mine for its own boiler: " .. serpent.line(b))"#,
    )
    .await?;
    // A storage chest with no empty slot still takes more of what it has a part stack of.
    case(
        server,
        "stash_room",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-20, -20}, {20, 20}}}) do if x ~= e then x.destroy() end end
        e.teleport({0, 0})
        local c = put("wooden-chest", 3.5, 0.5)
        local inv = c.get_inventory(defines.inventory.chest)
        inv[1].set_stack{name = "iron-ore", count = 10}
        for i = 2, #inv do inv[i].set_stack{name = "wood", count = 100} end
        rec.memory = nil mod('memory').designate(rec, c, "storage")
        e.clear_items_inside()
        local extra = mod('working_stock').keep("iron-ore") + 20
        e.insert{name = "iron-ore", count = extra}
        local was = rec.auto
        rec.auto = {fails = {}, skip = {}, skipped = {}, stashing = true, home = {x = 0, y = 0}}
        -- (A new chest isn't placed here: it is only told apart.)
        local H = setmetatable({stage = function() return "wait", nil, "it wants a new chest" end}, {__index = mod('autopilot_helpers').H})
        local ok, a, why = pcall(mod('stash').decide, rec, {count = {}}, H, {})
        rec.auto = was rec.memory = nil e.clear_items_inside()
        c.destroy()
        assert(ok, a)
        assert(a and a.kind == "steps" and #a.args.steps == 1, serpent.line({a, why}))
        local step = a.args.steps[1]
        assert(step.action == "insert" and step.item == "iron-ore" and step.x == 3.5, serpent.line(step))"#,
    )
    .await?;
    // Parts lying in a given chest aren't missing for the ghosts, as a blueprint's bill and the ghosts job count them.
    case(
        server,
        "ghost_held",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-20, -20}, {20, 20}}}) do if x ~= e then x.destroy() end end
        e.teleport({0, 0}) rec.memory = nil e.clear_items_inside()
        local c = put("iron-chest", 3.5, 0.5) c.insert{name = "inserter", count = 2}
        mod('memory').designate(rec, c, "build")
        for x = 0, 2 do s.create_entity{name = "entity-ghost", inner_name = "inserter", position = {x + 0.5, 5.5}, force = f} end
        local seen = mod('tools').run(0, "observe", {}).ghosts
        rec.memory = nil c.destroy()
        for _, x in pairs(s.find_entities_filtered{type = "entity-ghost"}) do x.destroy() end
        assert(seen and seen.items_ready_for == 2 and seen.missing_items and seen.missing_items[1].short == 1, serpent.line(seen))"#,
    )
    .await?;
    // Labs on the science belt that it left dry get the packs the engineer holds. It held enough of them, so their goal's machines weren't
    // fed: with those in the lab they are again.
    case(
        server,
        "belted_dry",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-30, -30}, {30, 30}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) e.teleport({0, 0}) e.clear_items_inside()
        local pack, cells, bus, H = "logistic-science-pack", mod('cells'), mod('bus'), mod('autopilot_helpers').H
        local was, built, goals = rec.auto, rec.built, storage.goals
        rec.auto, rec.built, storage.goals = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}, {}
        local st = mod('autopilot_core').state(rec)
        st.ore_plan = {done = true, site = {x = 0, y = 0}, chests = {{x = 16.5, y = 0.5}, {x = 16.5, y = 12.5}}}
        st.science_lanes, st.science_head = {["automation-science-pack"] = "south", [pack] = "north"}, 26
        local g = bus.geometry(st.ore_plan)
        local at, row = bus.lab_positions(g)[1], bus.science_row(g, st.science_head)
        for _, x in pairs(s.find_entities_filtered{area = {{at.x - 6, at.y - 6}, {at.x + 14, at.y + 6}}}) do if x ~= e then x.destroy() end end
        local lab = put("lab", at.x, at.y) mod('built').add(rec, lab)
        put("small-electric-pole", at.x + 2, at.y) put("electric-energy-interface", at.x + 4, at.y)
        local belt = put("transport-belt", row.right_bottom.x - 0.5, row.left_top.y + 0.5)
        lab.insert{name = "automation-science-pack", count = 5}
        -- (The goal's machine: its gears are carried to it.)
        local m = put("assembling-machine-1", -8.5, 0.5) mod('built').add(rec, m) m.set_recipe(pack)
        local kit = {inserter = "inserter", pole = "small-electric-pole", chest = "wooden-chest", long = "long-handed-inserter"}
        local goal = {id = "g1", kind = "automate", item = pack, recipe = pack, surface = s.name, origin = "AUTONOMOUS", status = "COMPLETE", made = 0, units = {},
          samples = {}, tasks = {}, kit = kit, block = {bus = {slot = 0}, placed = true, kit = kit, cells = {{x = -8.5, y = 0.5}}, machines = {m.name}, recipes = {pack}, outputs = {}}}
        local tech = f.technologies["landfill"]
        local speed = f.laboratory_speed_modifier
        tech.researched, f.laboratory_speed_modifier = false, 0
        f.research_queue = {} f.add_research(tech)
        local w = {labs = {lab}, burner_labs = {}, count = {}, red_labs = {}}
        local function given(a, item)
          local n = 0
          for _, x in ipairs(a and a.args.steps or {}) do if x.action == "insert" and x.item == item then n = n + x.count end end
          return n
        end
        local function carried() return given((cells.in_lab(rec, w, tech, H, nil, true)), pack) end
        local function fed() return given((cells.feed(rec, mod('autopilot_survey').survey(rec), goal, H)), "inserter") end
        local ok, err = pcall(function()
          local a = cells.in_lab(rec, w, tech, H)
          assert(not a, "with none held it is the belt's to bring: " .. serpent.line(a))
          e.insert{name = pack, count = 64} e.insert{name = "inserter", count = 20} e.insert{name = "transport-belt", count = 20}
          assert(fed() == 0, "fed though enough are held")
          belt.get_transport_line(1).insert_at_back{name = pack, count = 1}
          assert(belt.get_item_count(pack) == 1, "no pack on the belt")
          assert(carried() == 0 and given((cells.keep_researching(rec, w, H)), pack) == 0, "filled by hand while the belt brings some")
          belt.get_transport_line(1).clear()
          assert(cells.labs_starved(rec, w, tech, H), "a dry lab isn't short")
          assert(given((cells.keep_researching(rec, w, H)), pack) == 50, "the packs held stay out of the dry lab while it keeps researching")
          local n = carried()
          assert(n == 50, "the packs held stay out of the dry lab")
          e.remove_item{name = pack, count = n} lab.insert{name = pack, count = n}
          assert(carried() == 0, "filled again")
          assert(fed() > 0, "with the packs in the lab their goal's machine still isn't fed")
        end)
        f.research_queue = {} tech.researched, f.laboratory_speed_modifier = true, speed
        rec.auto, rec.built, storage.goals = was, built, goals
        for _, x in pairs(s.find_entities_filtered{area = {{at.x - 6, at.y - 6}, {at.x + 14, at.y + 6}}}) do if x ~= e then x.destroy() end end
        m.destroy() e.clear_items_inside()
        assert(ok, err)"#,
    )
    .await?;
    // A technology the research queue refuses isn't said to be researched.
    case(
        server,
        "research_refused",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-30, -30}, {30, 30}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) e.teleport({0, 0})
        local cells, own, H = mod('cells'), mod('research_own'), mod('autopilot_helpers').H
        local was, built = rec.auto, rec.built
        rec.auto, rec.built = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}
        local lab = put("lab", 6.5, 6.5) mod('built').add(rec, lab)
        put("small-electric-pole", 8.5, 6.5) put("electric-energy-interface", 10, 6.5)
        local m = put("assembling-machine-1", -8.5, 0.5) mod('built').add(rec, m) m.set_recipe('automation-science-pack')
        local w = {labs = {lab}, burner_labs = {}, count = {}, red_labs = {}}
        local tech = f.technologies['steel-processing']
        local done, queue = tech.researched, own.queue
        f.research_queue = {} tech.researched = false
        local asked = 0
        local ok, got = pcall(function()
          own.queue = function() asked = asked + 1 return true end
          local first = cells.pick_research(rec, w, H)
          assert(first, 'the scene: nothing to research')
          own.queue = function() return false end
          return cells.pick_research(rec, w, H)
        end)
        own.queue, tech.researched = queue, done
        rec.auto, rec.built = was, built
        lab.destroy() m.destroy()
        assert(ok, tostring(got))
        assert(got == nil, 'said to be researching ' .. tostring(got and got.name))"#,
    )
    .await?;
    // No research is queued before its packs are there: the science assembler that makes them is fed all the same.
    case(
        server,
        "research_unfed",
        r#"for _, x in pairs(s.find_entities_filtered{area = {{-30, -30}, {30, 30}}}) do if x ~= e then x.destroy() end end
        mod('jobs').stop(rec) e.teleport({0, 0}) e.clear_items_inside()
        local cells, H = mod('cells'), mod('autopilot_helpers').H
        local was, built = rec.auto, rec.built
        rec.auto, rec.built = {fails = {}, skip = {}, skipped = {}, home = {x = 0, y = 0}, base_done = true}, {}
        local lab = put("lab", 6.5, 6.5) mod('built').add(rec, lab)
        put("small-electric-pole", 8.5, 6.5) put("electric-energy-interface", 10, 6.5)
        local m = put("assembling-machine-1", -8.5, 0.5) mod('built').add(rec, m) m.set_recipe('automation-science-pack')
        local w = {labs = {lab}, burner_labs = {}, count = {science = 1}, red_labs = {}, science = {}, assembler = m}
        local tech = f.technologies['steel-processing']
        local done = tech.researched
        f.research_queue = {} tech.researched = false
        local function fed(a)
          local n = 0
          for _, st in ipairs(a and a.args.steps or {}) do if st.action == "insert" and st.item == "copper-plate" then n = n + st.count end end
          return n
        end
        local ok, err = pcall(function()
          e.insert{name = "copper-plate", count = 50} e.insert{name = "iron-gear-wheel", count = 50}
          local a = cells.keep_researching(rec, w, H)
          assert(not f.current_research, "the scene: queued with no pack anywhere")
          assert(fed(a) > 0, "no pack, so nothing queued, and the machine that makes the packs isn't fed for it")
        end)
        f.research_queue = {} tech.researched = done
        rec.auto, rec.built = was, built e.clear_items_inside()
        lab.destroy() m.destroy()
        assert(ok, err)"#,
    )
    .await?;
    Ok(())
}
