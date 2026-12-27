# Supply and crafts

From the owner's Lignumis game of 2026-12-20. Status in 0.2.80. See the [roadmap](../roadmap.md#production) for the reports still open and the [mod map](../../mod/scripts/codemap.md) for the modules. Remove this plan once the remaining steps and checks are done.

## What uses which supply

`production/supply.lua` gathers possible sources. `knowledge/supply_choice.lua` compares what each trip brings and how far the engineer must walk. The order below breaks close ties:

1. **Own:** `jobs_own_stock.own_sources` lists nearby furnaces, assemblers and chests the engineer built, plus nearby build and storage chests.
2. **Given:** `supply_given` takes `jobs.given_chests`, including eligible chests in saved places, and leaves out kit chests. `rec.given_view` lasts 30 ticks. `supply` also checks machines pinged for the order.
3. **Force:** with *Take from the force's production* on, `base_supply` checks nearby production and the force's landing pads on the surface.
4. **Farther away:** the engineer's own distant chests and, with the same setting on, the force's distant stock. The amount must be worth the walk.

`craft_gather` and `autopilot_keep` ask `supply.take_steps` for raw materials and research packs. It plans `take` for own and given stock and `collect` for force stock. A scan still in progress isn't a shortage.

## Steps

Status describes the implementation, not a test run.

1. **Done.** `crew/crafts.lua` alone starts and cancels hand crafts. `check` refuses direct calls elsewhere.
2. **Done.** `/ai stop` and the `stop` tool with `crafting: true` hold kit, upkeep and autopilot crafts. A new message or turning autopilot on releases the hold. Request and care crafts are exempt. `/ai stop` also holds keep-fed orders.
3. **Reservations.** `craft_gather` plans the pickups and craft together (`game/craft-gathers`). `crew/crafts_spoken.lua` sets aside what an order took for 30 game seconds and tracks each build's needs separately. Routine kit and armor crafts leave those items alone (`audit/sent_for`). Machines can still use them. The kit check also makes exceptions for nearby enemies and the gun's own shortage.
4. **Guard done; investigation open.** Turret upkeep checks the held count before crafting more ammo. Trace why the turrets didn't take the darts on a copy of the owner's save. Test that the count stays bounded.
5. **Done.** `mine` passes `site.tower_areas` to `jobs_find.nearest` to skip plants in tower fields. Check a grown crop beside a wild tree.
6. **Done.** `base_supply_scan` and `base_supply_view` split from `base_supply`. A configuration change drops the cache.
7. **Done.** Tier 3 includes drill-fed chests, tower output and chests fed from towers by inserter. Check that an inserter taking from a chest still rules it out.
8. **Done.** Fuel upkeep and standing orders use the sources above. Check a low burner with a drill-fed chest in a saved place and force production off: no mine job.
9. **Open.** Compare the stock choices in `get_items`, kit restock, give and insert with `supply`. Check near and far trips, `no_harvest`, `seed_pending`, farm `carried` counts and destination exclusions.
10. **Open, separate work.** Reuse and grow existing labs and blocks before building new ones ([Scale and layout](../roadmap.md#production)).

## Checks still needed

- Stop while a low turret needs craftable ammo. Check several upkeep rounds, then resume. Confirm the exception for armor and lightning protection with the owner.
- Replay the wood-armor request with autopilot off. Check kit crafts against reservations, including batches and ingredients behind intermediates. Check a refused or interrupted fetch releases its claim.
- Check old saves with `test reload` and `test migration`. A missing `rec.crafts` means no hold or reservation.
- On a copy of the owner's 226-mod save, compare scan work, entries per view, rebuild ticks and frame time during keep-busy before and after adding drills and towers.
