# Factorio 2.1 API audit (2026-12-01)

Status (checked against `mod/scripts` at 0.2.75): open as a list of inputs, partly applied. Done: item 3 (a farm's harvest counted from `on_tower_mined_plant`, `farm.tower_mined`); parts of item 1 (stack moves by `transfer_from_stack`/`transfer_stack` in `util.lua`, used by roster, defense and kit; `jobs.lua`'s own item moves not re-checked) and item 2 (machines per category by `prototypes.get_entity_filtered` in `plan.lua`; the product index is still rebuilt per context). Not found in the code: items 4-6, 8, 9 (`get_product_amount`, `get_hand_crafting_disabled_for_recipe`, `can_fast_replace`, `flow_last_tick`, `ignore_surface_conditions`); item 7 only in places (`limit = 1` in `site.lua`, `autopilot.lua`); item 10 was replaced by the fluid-segment checks of `fluid_line.lua` (fluids-complex.md). Its file/line references are from 2026-12-01 and have moved.

Read-only audit of the mod against the installed 2.1.25 API docs and changelog. Input for the optimization phase; items 1 and 3 are correctness fixes to do earlier.

## Top 10
1. **Item loss (fix now):** `jobs.lua` ~464-473 inserts a ground stack, ignores the inserted count and destroys the whole stack (`can_insert` means *some* fits). ~836-839, 1243, 1628, 1665-1669 remove/recreate items by name/count, losing spoilage, tags, durability. Use `LuaInventory.transfer_from_stack`, `transfer_from_inventory` (filter, no count cap), `LuaItemStack.transfer_stack(source, amount)`; leave remainders; recheck validity.
2. **Planner index:** `plan.lua` ~53-65, 479 rebuild the product index per context; ~207-216 scan all entity prototypes per category. Build prototype-only indexes once per load; machines per category via `prototypes.get_entity_filtered{filter="crafting-category"}`; sorted, never caching force/surface state.
3. **Farm harvest attribution (fix soon):** `farm.lua` ~500-529 infers harvest from stock rises. Use `on_tower_mined_plant` (tower, plant, buffer; buffer valid only during the event), keep a delivery check apart.
4. **Recipe yield:** `plan.lua` ~37-44, 290 and `jobs.lua` ~1382, 1477, 1808 hand-average outputs. Use `LuaRecipePrototype.get_product_amount(index[, productivity])`; mining products keep their own path.
5. **Handcraft disabled:** check `LuaForce.get_hand_crafting_disabled_for_recipe` in reach/tools/jobs/autopilot.
6. **Fast replace:** `jobs.lua` ~1067-1080 → `LuaSurface.can_fast_replace`.
7. **Existence counts:** `site.lua` ~220-232 → `count_entities_filtered{invert=true, limit=1}`, `count_tiles_filtered{limit=1}`; `limit=1` in boolean counts (`util.lua` ~153, `autopilot.lua` ~2685).
8. **Power load:** `autopilot.lua` ~2291-2299 sums nearby generators → `electric_network` → `parent_network.flow_last_tick` (`production_satisfaction`); retune thresholds.
9. **Surface conditions:** honour `LuaSurface.ignore_surface_conditions` in one shared predicate (reach.lua, plan.lua).
10. **Fluid input:** `fluid_line.lua` ~535-556, 638 → `get_fluid_box_pipe_connections`, fluid segment ids, with a port-aware fallback.

## Others
- Recipe/tech lookups by product/unlock: `prototypes.get_recipe_filtered` / `get_technology_filtered`; `LuaPrototypeBase.parameter` instead of name substrings.
- Arrival at buildings: `LuaControl.can_reach_entity`.
- Placement grid: `LuaEntityPrototype.build_grid_size`.
- Tracked parts/drills via build events + `register_on_object_destroyed`; drills' `mining_area` for existing drills.
- `has_item_inside` for single-item chest lookups (use the base).
- Force-wide throughput reports: `get_item_production_statistics(surface)` (never for goal completion).
- Space: `get_space_platforms`, `LuaSpacePlatform.hub/schedule`, `on_cargo_pod_delivered_cargo`.
- 2.1 changes to keep in mind: `LuaControl.mining_progress`, fluidbox API replaced by fluid/segment methods, typed neighbour accessors, `LuaEntity.apply_upgrade`, `mine_tile` fixed for non-player characters, `LuaTransportLine.get_item_position`.

## Already right
request_path, get_craftable_count/begin_crafting, revive, nth ticks, research events; ore scans that need positions; belt neighbour traversal; warmth prediction before placement.
