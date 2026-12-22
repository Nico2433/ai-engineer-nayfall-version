-- Lignumis (compat pack), data stage: our own copy of its wooden silo and rocket, which the engineer launches (compat/lignumis.lua).
-- Why a copy: Lignumis handles a launch of its silo by name and gives it to a player (player 1 when there is none), and it does nothing
-- for any other name. Same pictures and flight speeds; hidden, no item, never mined; one part and quick doors, so that it is ready about
-- as soon as it stands where the ready one stood.
local silo_proto = data.raw["rocket-silo"]["provisional-rocket-silo"]
if not silo_proto then return end

local silo = table.deepcopy(silo_proto)
silo.name = "ai-engineer-wooden-silo"
silo.localised_name = {"entity-name.provisional-rocket-silo"}
silo.hidden, silo.hidden_in_factoriopedia = true, true
silo.minable, silo.placeable_by, silo.next_upgrade, silo.fast_replaceable_group = nil, nil, nil, nil
silo.flags = {"placeable-neutral", "player-creation", "not-blueprintable", "not-deconstructable", "not-upgradable", "not-in-made-in"}
silo.create_ghost_on_death = false -- (it dies after its launch, as Lignumis's does: no ghost of it is left)
silo.clamps_on_trigger = nil       -- (that trigger is what puts Lignumis's hold on top)
silo.energy_source = {type = "void"}
silo.rocket_entity = "ai-engineer-wooden-rocket"
silo.rocket_parts_required = 1
silo.door_opening_speed = 1
silo.times_to_blink = 1
silo.light_blinking_speed = 1
silo.rocket_rising_delay = 1

local rocket = table.deepcopy(data.raw["rocket-silo-rocket"][silo_proto.rocket_entity])
rocket.name = silo.rocket_entity
rocket.hidden, rocket.hidden_in_factoriopedia = true, true
rocket.rising_speed = 1 -- (the way up to "ready", not the flight)

data:extend({silo, rocket})
