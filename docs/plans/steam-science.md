# Machines powered by a piped fluid: what is left

On Lignumis the unlocked steam science recipe's one machine runs on steam piped to it. Goals build a column of them joined to
a line of the owner's with steam to spare (`production/pipe_net.lua`, `production/piped_column.lua`), or with a supply furnace
of their own in the same column (`goals_capabilities.add_supply`). Cases: `planets` (Lignumis: the net, the join, the supply).

## Measured

Probed on a scratch Lignumis world (lignumis 2.13.4), never the owner's save.

- `steam-science-pack`: 2 gold plates into 2 packs, 20 s, no fluid in the recipe. Only the steam assembling machine makes it.
  Its power is steam: 25 kW, ports west and east, so steam passes through.
- A machine takes 25 kW / (200 J x 150) = 0.83 steam a second. 6 packs a minute is 2 machines, 1.7 a second.
- The early supply is the desiccation furnace (burner): 8 moist stromatolite remnant into 1 peat and 200 steam in 12 s, so one
  craft every 2 minutes and about 4 remnant a minute for those 2 machines.
- Gold comes from a patch or a wild stromatolite (573 wild within 160 tiles of the start on the probed seed).

## To do

### The boiler as a source

Nothing is built. A boiler is a line of the force: build an offshore pump and a boiler, then let the join do the rest.
`pipe_net` already counts a boiler as a maker, and the column goes within a straight 8-pipe run of the pipe it joins. No second
kind of column.

- **Source order**, one owner (`goals_fixture`'s `powered`): the owner's line with spare, then the furnace supply, then the
  boiler. Preferring water that is nearer than the furnace's ingredient needs a cost rule that doesn't exist.
- **Offered when** the boiler and offshore pump recipes are enabled and water is within `power.nearest_water`'s reach.
- **Placing:** `knowledge/power`'s `plant` and `spot` plan pump, boiler and engine together and name the three prototypes. It
  needs a form without the engine that ends in a pipe the column can join, finding boiler and pump by type.
- **Where the column goes:** the join looks `piped.REACH` (160) round home. Water farther off needs the goal's `site` set to
  the boiler before the search.
- **Ours, unlike the owner's line:** pump, boiler and pipes are repaired and the boiler fuelled by the existing fuel rule.
  `piped.watch` must not report it as the owner's line, and a removed joint keeps meaning the owner's no.
- **To check in game first:** `pipe_net` rates a boiler from its prototype, fuelled or not, so an unlit boiler's net must not be
  joined as if it made steam; keep the plant's water pipes a tile from the steam pipes; wood or peat as its fuel.
- **Case:** a rung world with `steam-power` researched, no line and no remnant: pump, boiler, column, packs in the chest.

### Upkeep and reporting

Fuel for the supply furnace (and the boiler) through the existing fuel rule; `observe` and the goal's status say "no steam"
and why. Case: the supply emptied, said once, resumes.

## Stays out

- Heat networks (Aquilo): another kind of network.
- Steam inserters and other steam devices outside a column.
- A column that needs both power poles and fluid pipes (refused, with the reason).
- Item links between stages of a fluid graph (the recipe's `-steam` variant and several Nauvis and Fulgora fluid recipes).
- Turning steam into electricity on Lignumis, tanks, several supply furnaces (more than one gives is left to a line).

## Scope

Base game and Space Age have no crafting machine with a fluid energy source: this opens nothing on Nauvis, Fulgora or Aquilo.
On Lignumis it opens the recipes whose only machines burn a piped fluid.
