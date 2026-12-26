# Supply and crafts

From the owner's Lignumis game of 2026-12-20. Status in 0.2.80, 2026-12-21. See the [roadmap](../roadmap.md) for the reports still open and the [mod map](../../mod/scripts/codemap.md) for the modules. Remove this plan once the remaining steps and checks are done.

## What uses which supply

`production/supply.lua` searches in this order, without an index of its own:

1. **Own:** `jobs_own_stock.own_sources` lists nearby furnaces, assemblers and chests the engineer built, plus nearby build and storage chests.
2. **Given:** `supply_given` starts with `jobs.allowed_chests` and adds eligible chests in saved places. It leaves out kit groups and other engineers' buildings. `rec.given_view` lasts 30 ticks. A place includes chests, not machine outputs; the default radius is 4 tiles.
3. **Force:** `base_supply`, only with *Take from the force's production* on. The scan covers 64 tiles around the engineer and leaves stock behind. `find` can return `"scanning"` while the view is being built.

`craft_gather` and `autopilot_keep` search all three tiers for raw materials and research packs. They plan `take` steps for the first two and `collect` for the third. For the world's fuel, upkeep uses what it carries, then `from_chests` (tiers 1–2, normally at least 10 for a trip), then `from_base` (tier 3). It waits for the scan before falling back to local fuel lines and hand-mining. Other fuels use `get_items`.

## Steps

Status describes the implementation, not a test run.

1. **Done.** `crew/crafts.lua` alone starts and cancels hand crafts. `check` refuses direct calls elsewhere.
2. **Done.** `/ai stop` and the `stop` tool with `crafting: true` hold kit, upkeep and autopilot crafts. A new message or turning autopilot on releases the hold. Request and care crafts are exempt. `/ai stop` also holds keep-fed orders.
3. **Done for `craft` requests.** `craft_gather` expands intermediates with `autopilot_acquire.plan_crafts`, reserves planned pickups and ends the steps job with the craft. A separate `take` does not reserve anything. Starting a request craft or stopping crafting clears the reservation; otherwise it expires after three game minutes. Upkeep is exempt, and kit restock currently uses that exemption too. `game/craft-gathers` checks a storage chest, a craft and the rest of the inventory.
4. **Guard done; investigation open.** Turret upkeep checks the held count before crafting more ammo. Trace why the turrets didn't take the darts on a copy of the owner's save. Test that the count stays bounded.
5. **Done.** `mine` passes `site.tower_areas` to `jobs_find.nearest` to skip plants in tower fields. Check a grown crop beside a wild tree.
6. **Done.** `base_supply_scan` and `base_supply_view` split from `base_supply`. A configuration change drops the cache.
7. **Done.** Tier 3 includes drill-fed chests, tower output and chests fed from towers by inserter. Check that an inserter taking from a chest still rules it out.
8. **Done.** Fuel upkeep and standing orders use the sources above. Check a low burner with a drill-fed chest in a saved place and force production off: no mine job.
9. **Open.** Move `get_items`, kit restock and job stock stages to `supply`. Keep `no_harvest`, `seed_pending`, farm `carried` counts and destination exclusions. Check own before given before force in autopilot, kit, give and insert.
10. **Open, separate work.** Reuse and grow existing labs and blocks before building new ones ([Scale and layout](../roadmap.md#production)).

## Checks still needed

- Stop while a low turret needs craftable ammo. Check several upkeep rounds, then resume. Confirm the exception for armor and lightning protection with the owner.
- Replay the wood-armor request with autopilot off. Check kit crafts against reservations, including batches and ingredients behind intermediates. Check a refused or interrupted fetch releases its claim.
- Check old saves with `test reload` and `test migration`. A missing `rec.crafts` means no hold or reservation.
- On a copy of the owner's 226-mod save, compare scan work, entries per view, rebuild ticks and frame time during keep-busy before and after adding drills and towers.
