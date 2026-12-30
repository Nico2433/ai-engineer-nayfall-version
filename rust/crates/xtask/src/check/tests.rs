use super::{
    buildings_outside_owner, claims_outside_owner, crafting_outside_owner, hidden_modules,
    parts_outside_owner, queues_research, runs_in_game, shore_outside_owner, sources_outside_owner,
    supply_names, supply_outside_owner, unknown_globals, unused_local_functions,
};
use crate::text_views::lua_lines;

#[test]
fn a_local_function_nothing_names_is_told() {
    let lua = "local function a() end\nlocal function ab() return a() end\n  local function c() return c() end\n";
    assert_eq!(unused_local_functions(lua), [(2, "ab".to_string())]);
}

#[test]
fn a_name_nothing_declares_is_told_with_its_line() {
    let listing = "\t12\t[43]\tGETTABUP \t12 0 -5\t; _ENV \"own_chest\"\n\t13\t[44]\tGETTABUP \t12 0 -6\t; _ENV \"game\"\n\t14\t[45]\tSETTABUP \t0 -1 2\t; _ENV \"count\"\n";
    assert_eq!(
        unknown_globals(listing, true),
        [
            ("43".to_string(), "own_chest".to_string()),
            ("45".to_string(), "count".to_string())
        ]
    );
    // Past the 255th constant (Lua 5.2's listing): the name is in a register, and a constant value isn't taken for it.
    let listing = "\t308\t[2]\tLOADK    \t1 -301\t; \"own_chest\"\n\t309\t[2]\tGETTABUP \t1 0 1\t; _ENV\n\t312\t[3]\tLOADK    \t1 -303\t; \"misspelt\"\n\t314\t[3]\tSETTABUP \t0 1 -7\t; _ENV \"a_value\"\n\t315\t[4]\tLOADK    \t2 -304\t; \"game\"\n\t316\t[4]\tGETTABUP \t1 0 2\t; _ENV\n";
    assert_eq!(
        unknown_globals(listing, true),
        [
            ("2".to_string(), "own_chest".to_string()),
            ("3".to_string(), "misspelt".to_string())
        ]
    );
}

#[test]
fn a_module_never_required_and_another_stages_global_are_told() {
    let listing = "\t7\t[306]\tGETTABUP \t12 0 -5\t; _ENV \"util\"\n\t8\t[307]\tGETTABUP \t12 0 -6\t; _ENV \"data\"\n\t9\t[308]\tGETTABUP \t12 0 -7\t; _ENV \"game\"\n";
    let hit = |line: &str, name: &str| (line.to_string(), name.to_string());
    let in_game = unknown_globals(listing, runs_in_game("mod/scripts/production/goals.lua"));
    assert_eq!(in_game, [hit("306", "util"), hit("307", "data")]);
    let in_data = unknown_globals(
        listing,
        runs_in_game("mod/scripts/compat/lignumis_data.lua"),
    );
    assert_eq!(in_data, [hit("306", "util"), hit("308", "game")]);
}

#[test]
fn a_name_that_hides_a_module_then_used_through_it_is_told() {
    let modules = [(
        "scripts.poles".to_string(),
        "local M = {}\nfunction M.way() end\nM.usable = 1\nreturn M\n".to_string(),
    )];
    let bug = "local poles = require(\"scripts.poles\")\nlocal function step(e)\n  local u = poles.usable\n  local poles = {}\n  if u then\n    return poles.way(e, u)\n  end\nend\n";
    assert_eq!(
        hidden_modules(bug, &modules),
        [(4, "poles".to_string(), "way".to_string())]
    );
    // A function's own name, seen after its `end`; and at the file's own level, used or not.
    let nested = "local poles = require(\"scripts.poles\")\nfunction M.a()\n  local function poles() end\n  return poles.way()\nend\n";
    assert_eq!(
        hidden_modules(nested, &modules),
        [(3, "poles".to_string(), "way".to_string())]
    );
    for again in [
        "local function poles(list) end",
        "local poles = 1",
        "local a, poles",
    ] {
        let text = format!("local poles = require(\"scripts.poles\")\n{again}\n");
        assert_eq!(
            hidden_modules(&text, &modules),
            [(2, "poles".to_string(), String::new())],
            "{again}"
        );
    }
    // The same name for something else, the module before and after it, and in a string or a comment.
    let harmless = "local poles = require(\"scripts.poles\")\nfunction M.a(poles)\n  return poles.name -- poles.way\nend\nlocal function b()\n  for _, poles in pairs({}) do\n    print(\"poles.way\", poles.x, b.poles.way)\n  end\n  return poles.way()\nend\n";
    assert_eq!(hidden_modules(harmless, &modules), []);
}

#[test]
fn hand_crafting_calls_belong_to_crafts_lua() {
    let call = concat!("e.begin", "_crafting{recipe = r}");
    assert!(crafting_outside_owner(
        "mod/scripts/job/kind_craft.lua",
        &read(call)
    ));
    assert!(crafting_outside_owner(
        "mod/scripts/crew/roster.lua",
        concat!("e.cancel", "_crafting{index = 1}")
    ));
    assert!(!crafting_outside_owner(
        "mod/scripts/crew/crafts.lua",
        &read(call)
    ));
    for code in [
        concat!("if e.crafting", "_queue_size > 0 then"),
        concat!("e.get_craftable", "_count(n)"),
        "rec.crafting = true",
        "rec.job, rec.crafting, rec.died_on = nil, false, x",
    ] {
        assert!(
            crafting_outside_owner("mod/scripts/combat/storm.lua", code),
            "{code}"
        );
    }
    for code in [
        "if rec.crafting == true then",
        "crafting = (rec and rec.crafting) or nil,",
        "crafting_queue = crafts.size(rec),",
    ] {
        assert!(
            !crafting_outside_owner("mod/scripts/net/bridge_ops.lua", code),
            "{code}"
        );
    }
    let comment = concat!("-- queued with begin", "_crafting");
    assert!(!crafting_outside_owner(
        "mod/scripts/job/kind_craft.lua",
        &read(comment)
    ));
}

/// One line of Lua as the rules get it.
fn read(line: &str) -> String {
    lua_lines(line).concat()
}

/// The rows of the audit's table (R16): what each rule let through, and what it refused though it keeps the rule.
#[test]
fn a_rule_is_neither_got_round_nor_tripped_by_quotes_spacing_or_comments() {
    let other = "mod/scripts/combat/storm.lua";
    let radii = supply_names(&lua_lines(
        "local reach = p.get_supply_area_distance()\nlocal ok, around = pcall(function() return p.get_supply_area_distance() end)\n",
    ));
    assert_eq!(radii, ["reach", "around"]);
    assert!(supply_outside_owner(
        other,
        &read("if math.abs(dx) <= reach + 0.5 then"),
        &radii
    ));
    assert!(!supply_outside_owner(
        other,
        &read("if poles.supplies(p, reach, box) then"),
        &radii
    ));
    assert!(sources_outside_owner(
        other,
        &read("local from = {\"solar-panel\", \"generator\"}")
    ));
    assert!(sources_outside_owner(
        other,
        &read("local from = {'generator', 'burner-generator'}")
    ));
    assert!(!sources_outside_owner(
        other,
        &read("local x = {\"generator\", \"generator\"}")
    ));
    assert!(crafting_outside_owner(
        other,
        &read("log(\"--\") e[\"crafting_queue\"] = nil")
    ));
    assert!(shore_outside_owner(
        other,
        &read("local o = p[\"fluid_source_offset\"]")
    ));
    assert!(!claims_outside_owner(
        other,
        &read("local a = G.areas_on(s, true )")
    ));
    assert!(claims_outside_owner(
        other,
        &read("local a = G.areas_on(s)")
    ));
    assert!(parts_outside_owner(
        other,
        &read("pause(g,   'PAUSED_BY_OWNER')")
    ));
    assert!(!parts_outside_owner(
        other,
        &read("-- pause(g, \"PAUSED_BY_OWNER\")")
    ));
}

#[test]
fn research_is_queued_by_two_modules_and_reading_the_queue_is_not_queueing() {
    for code in [
        "f.research_queue = {\"automation\"}",
        "force[\"research_queue\"]=queue",
        "f.research_queue =",
        "f.add_research(\"automation\")",
    ] {
        assert!(queues_research(&read(code)), "{code}");
    }
    for code in [
        "local q = f.research_queue",
        "if f.research_queue == nil then end",
        "if x ~= f.research_queue[2] then end",
        "-- f.research_queue = {}",
    ] {
        assert!(!queues_research(&read(code)), "{code}");
    }
}

#[test]
fn walking_every_planets_buildings_is_built_luas() {
    let walks = [
        "for u, x in pairs(rec.built or {}) do",
        "local _, x = next(other.built)",
    ];
    assert!(
        walks
            .iter()
            .all(|l| buildings_outside_owner("mod/scripts/a.lua", l))
    );
    assert!(!buildings_outside_owner(
        "mod/scripts/core/built.lua",
        walks[0]
    ));
    assert!(!buildings_outside_owner(
        "mod/scripts/a.lua",
        "if (rec.built or {})[unit] == m then pairs(rec.built_info) end"
    ));
}

#[test]
fn a_hint_names_arguments_its_tool_takes() {
    let tools = super::hints::tools().unwrap();
    let wrong = |l: &str| !super::hints::wrong(l, &tools).is_empty();
    assert!(wrong(r#"return "craft it (craft item="..name"#));
    assert!(wrong(r#""(recipes name=processing-unit says which)""#));
    assert!(!wrong(
        r#""craft recipe=x, defense arm with vehicle=<name>, remind_me(seconds=5)""#
    ));
    assert!(!wrong("if x==mine then at=i end"));
}

#[test]
fn a_part_taken_out_and_the_power_sources_are_seen_in_their_other_forms() {
    assert!(parts_outside_owner(
        "mod/scripts/x.lua",
        &read("g.status = \"PAUSED_BY_OWNER\"")
    ));
    assert!(!parts_outside_owner(
        "mod/scripts/x.lua",
        &read("if g.status == \"PAUSED_BY_OWNER\" or g.status ~= \"PAUSED_BY_OWNER\" then")
    ));
    assert!(sources_outside_owner(
        "mod/scripts/x.lua",
        &read("local from = {generator = true, [\"solar-panel\"] = true}")
    ));
    assert!(!sources_outside_owner(
        "mod/scripts/x.lua",
        &read("local by = {[\"solar-panel\"] = solar, other = true}")
    ));
    for code in ["pairs(r.built)", "next(storage.engineers[id].built)"] {
        assert!(
            buildings_outside_owner("mod/scripts/x.lua", &read(code)),
            "{code}"
        );
    }
    assert!(!buildings_outside_owner(
        "mod/scripts/x.lua",
        &read("pairs(job.built)")
    ));
}
