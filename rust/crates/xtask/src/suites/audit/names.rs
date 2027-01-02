//! The names of the audit's cases.

/// Every case's name: what `ONLY` takes.
#[rustfmt::skip]
pub(in crate::suites) const CASES: &[&str] = &[
    "raises", "during", "pruned", "names", "logged", "kept", "why_no_farm", "unlock_no_farm",
    "args", "mall_kit", "mall_wait", "mall_ground", "mall_midway", "mall_bill", "bill_stale", "bill_held", "trip_brings", "drop_holds", "mall_stop", "mall_oldplan", "mall_fulgora", "kitless", "nest_site", "nest_walk", "nest_back", "nest_peace", "nest_rings", "goals", "sources", "pollution", "prune", "idle", "column", "edge", "moved", "fed", "half", "part", "replan",
    "turns", "farm", "cancel", "stale", "emptied", "built_farm", "refuel", "drill_supply", "boiler_supply", "solar_load",
    "claimed_drill", "hung_ground", "claimed_shore", "poles", "relinked", "powered", "net_fed", "dead_turret", "red_made", "danger_words", "new_worm", "dead_bites", "stale_had", "team_fuel", "research_back", "aai_gone", "gone_builder", "cut_label", "pair-line", "way", "build_list", "given_up", "red_replaced", "fails_apart", "feed_eaten", "feed_lot", "lab_packs", "not_here", "held_plate", "long_wait", "other_fuel", "what_stands", "raid_spot", "raid_beside", "raid_rest", "raid_kept", "raid_electric", "raid_epair", "raid_lines", "raid_mine", "raid_belt", "first_fuel", "not_yet", "starved_maker", "spare_maker", "set_aside", "one_rate", "made_here", "no_pipes", "mine_line", "belt_line", "plant_line", "planned_spot", "farm_line", "catalyst", "module_yield", "watch_bonus", "budget_bonus", "take_bonus", "goal_recipe", "locked_hint", "ammo_hint", "chance_told", "upgraded_fuel_chest", "pad_import", "ordered_chest", "place_stored", "place_parts_stored", "place_part_dug", "place_drill_chest", "place_dug", "role_chests", "long_craft", "robots_rebuild", "robots_enemy", "robots_goal", "robots_repair", "robots_built", "robots_turret", "robots_asks", "robots_ghost_removed", "turret_quality", "robots_overtaken", "part_taken", "part_switch", "parts_waited", "part_died", "part_vital",
    "part_stops_all", "part_given_back", "part_upgraded", "part_marked", "part_adopted", "pollution_surface", "network_asked_once", "source_searches", "old_answers", "had_here", "shut_cost", "shut_open", "shut_ten", "shut_far", "shut_huge", "shut_wall", "shut_huge_wall",
    "column_order_32", "column_order_320", "lab_spot_cost", "gun_slot", "kit_look", "hand_once", "far_seed", "goals_cost", "done_pace", "tops_once", "tops_searches", "hand_machines", "kiln_fuel", "bill_once", "spare_power", "kinds", "kinds_ground", "kinds_view", "plan_walks", "ladder", "scrap_chance", "lab_poles",
    "arm_shapes", "loader_drain", "pad_loader", "seed_cells", "starter_logistic", "their_building", "dead_pole", "tower_arm", "furnace_free", "mine_nothing", "mine_full", "mine_stuck", "patch_args", "fortify_bare", "ai_quiet", "left_once", "words_said", "still_growing", "turns_back", "clear_stalls", "packs_out", "kit_restock", "fetched_kept", "research_other", "no_fluid", "robots_back", "seeds_said", "sea_spots", "full_spots",
    "recipe_refused", "clear_filter", "blueprint_hand", "asked_for", "replace_job", "six_vehicles", "speakers_apart", "bill_left", "bill_missing", "bill_off", "bill_short",
    "row1_to_bus", "row2_to_site", "row3_one_drill", "row4_handover", "row6_mall_bar", "row10_joint", "row13_unrecorded", "own_chest_upgraded", "fluid_quality",
    "kept_column", "lost_parts", "column_stays", "foreign_part", "bounded_said", "cell_taken", "site_taken", "cold_column", "ground_back", "by_hand", "claimed_spot", "stray_building",
    "cell_upgraded", "site_upgraded", "cell_poles", "cut_tries", "farm_upgraded", "own_site_tries", "chest_logistic", "slot_away", "outpost_short", "pack_lanes",
    "far_lab", "drill_feeds", "drill_digs", "ground_research", "power_kinds", "their_boilers", "stash_room", "ghost_held", "belted_dry",
    "wire_hop", "judge_modules", "judge_loader", "part_tiers", "wire_river", "step_own", "spot_no_walk", "column_river", "doubled_plan", "churn", "smelting_tiers", "two_recipes", "goal_furnace", "remnants", "growth_claims", "coal_claims", "growth_poles", "unmade_ground", "smelt_pick", "recipe_product", "burner_fed", "turret_item", "spill_belt", "brought_fuel",
    "grow_taken", "grow_gone", "round_stopped", "kept_again", "asked_only", "paused_by", "site_wakes", "chosen_kept", "lane_freed", "research_refused", "research_unfed", "spent_maker", "hung_chests", "outpost_fuel", "recipe_changed", "fed_any_way", "line_paused",
    "doubled_goal", "conflict_resume", "rest_keeps", "died_any",
    "one_building", "same_answer", "other_quality", "asked_by_name", "bare_ground", "upgraded_bus", "bare_ice", "crossing_line",
    "grow_upgraded", "goal_kept", "goal_slow", "goal_moves", "supply_measured", "goal_again", "goal_part_lost", "pole_round",
    "belt_pole_round", "plant_anew", "plant_stuck", "radar_taken", "stash_taken", "upkeep_own", "own_progress", "turret_room", "fuel_out",
    "goal_round", "mall_waits", "science_side", "plant_chest", "plant_blueprint", "plant_beside", "plant_one_room", "plant_goal", "plant_half", "lab_theirs", "drill_tier",
    "burner_chest", "byproduct", "recipe_for", "mall_bound",
    "lost_forgotten", "goal_taken_up", "science_kept", "science_turned", "science_taken", "tier_radar", "tier_pair",
    "tables_ahead", "hint_once",
    "own_again", "same_place", "part_why", "dry_done", "counted", "one_ask", "shared_claims", "no_well",
    "unmade_tile", "outpost_count", "blocked_taken", "turned_belt", "stop_held", "asked_wait", "everyday_way",
    "sent_for", "kit_renamed", "bus_poles", "pair_poles", "grow_pole",
    "stand_lane", "stand_lane_in", "stand_walled", "stand_built", "stand_built_in",
    "block_sizes", "ghost_ground", "late_cell", "late_block", "both_lanes", "sort_again", "parts_arms", "column_order", "long_underground", "big_pump",
];
