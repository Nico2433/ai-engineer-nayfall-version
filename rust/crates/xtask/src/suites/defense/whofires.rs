//! Who fires at what: the gun in hand and the target of each scene, kept in `whofires.txt` (clears' step 3 moves what answers
//! this, and the table must stay). Nothing moves in a scene: it is built and asked in one command. `CASE=whofires`.
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    if wanted("whofires") {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        session.server(o, who_fires).await?;
    }
    Ok(())
}

/// What both sets of scenes stand on. The engineer at 0,0.
const STAGE: &str = r#"
local r = storage.engineers[0]
local e = r.entity
local s = e.surface
local E = mod('engineer')
if not game.forces.rivals then game.create_force('rivals') end
local AMMO = {pistol = 'firearm-magazine', ['submachine-gun'] = 'firearm-magazine', shotgun = 'shotgun-shell',
  ['combat-shotgun'] = 'shotgun-shell', ['rocket-launcher'] = 'rocket', flamethrower = 'flamethrower-ammo',
  railgun = 'railgun-ammo', teslagun = 'tesla-ammo'}
local out = {}
local function clean()
  mod('jobs').cancel(r)
  r.job, r.engage, r.aimed, r.shooting, r.aim, r.close_by, r.asked, r.struck_by, r.capsule_next, r.refused = nil
  r.defense, r.lines = {kit_on = false}, nil
  if e.vehicle then e.vehicle.set_driver(nil) end
  e.walking_state = {walking = false}
  for _, x in pairs(s.find_entities_filtered{}) do if x ~= e and x.valid then x.destroy() end end
  e.clear_items_inside()
  e.teleport({0, 0})
  e.health = e.max_health
  e.shooting_state = {state = defines.shooting.not_shooting}
end
local function arm(guns)
  for i, name in ipairs(guns) do
    e.get_inventory(defines.inventory.character_guns)[i].set_stack{name = name}
    e.get_inventory(defines.inventory.character_ammo)[i].set_stack{name = AMMO[name], count = 50}
  end
  e.selected_gun_index = 1
end
local function load(i, ammo) e.get_inventory(defines.inventory.character_ammo)[i].set_stack{name = ammo, count = 50} end
local function put(name, x, y, force)
  local u = s.create_entity{name = name, position = {x, y or 0}, force = force or 'enemy'}
  u.disabled_by_script = true
  return u
end
local function named(t)
  if not t then return 'nothing' end
  return string.format('%s at %d,%d', t.name, math.floor(t.position.x + 0.5), math.floor(t.position.y + 0.5))
end
local function hand()
  local g = e.get_inventory(defines.inventory.character_guns)[e.selected_gun_index]
  return g.valid_for_read and g.name or 'none'
end
local function say(name, what) out[#out + 1] = name .. '\t' .. what end
local function ask(name) say(name, (function() local t = E.sight(r).target return hand() .. ' > ' .. named(t) end)()) end
local function fired()
  local st = e.shooting_state
  if st.state == defines.shooting.not_shooting then return 'holds' end
  return string.format('fires at %d,%d', math.floor(st.position.x + 0.5), math.floor(st.position.y + 0.5))
end
local function wall(x)
  for y = -3, 3 do s.create_entity{name = 'stone-wall', position = {x, y + 0.5}, force = e.force} end
end
"#;

/// The scenes of the engineer's own gun: `ask` prints what `engineer.sight` answers.
const SCENES: &str = r#"
local SCENE = {
  small = function() put('small-biter', 10) end,
  big = function() put('big-biter', 10) end,
  clump = function() for _, y in ipairs{-1, 0, 1} do put('small-biter', 10, y) put('small-biter', 11, y) end end,
  wall = function()
    put('small-biter', 10)
    for y = -3, 3 do s.create_entity{name = 'stone-wall', position = {2.5, y + 0.5}, force = e.force} end
  end,
}
local guns = {}
for name, p in pairs(prototypes.item) do if p.type == 'gun' and not p.hidden then guns[#guns + 1] = name end end
table.sort(guns)
for i, a in ipairs(guns) do
  if not AMMO[a] then say('unknown gun', a) end
  for j = i + 1, #guns do
    for _, scene in ipairs{'small', 'big', 'clump', 'wall'} do
      if AMMO[a] and AMMO[guns[j]] then
        clean() arm{a, guns[j]} SCENE[scene]() ask(a .. ' + ' .. guns[j] .. ', ' .. scene)
      end
    end
  end
end
local function far_and_near() put('small-biter', 10) put('big-biter', 16, 2) end
clean() arm{'submachine-gun'} far_and_near() ask('one gun, a small one nearer than a big one')
clean() arm{'pistol', 'submachine-gun'} far_and_near() ask('two guns, a small one nearer than a big one')
clean() arm{'submachine-gun', 'rocket-launcher'} put('small-biter', 10) put('behemoth-biter', 30) ask('the priority target past the hand gun')
clean() arm{'combat-shotgun', 'submachine-gun'} load(2, 'uranium-rounds-magazine') put('small-biter', 2) put('big-biter', 16) ask('one that can bite, a big one in reach that cannot yet')
clean() arm{'pistol', 'submachine-gun'} put('small-biter', 10) r.asked = game.tick ask('a job asked for the pistol this tick')
clean() arm{'submachine-gun'} put('small-biter', 10) r.job = {kind = 'walk', hold_gun = true} ask('a job holds the gun') r.job = nil
-- Another force's player.
local function rival(x) return put('character', x, 0, 'rivals') end
clean() arm{'submachine-gun'} rival(8) put('small-biter', 12) r.job = {kind = 'evade'} ask('getting away, a rival who never struck nearer than a biter') r.job = nil
clean() arm{'submachine-gun'} local by = rival(8) put('small-biter', 12) e.damage(1, 'rivals', 'physical', by, by) ask('getting away from the rival who struck it') r.job = nil
clean() arm{'submachine-gun'} local far = rival(10) rival(8) put('small-biter', 12) e.damage(1, 'rivals', 'physical', far, far) ask('struck by one rival, another of its side nearer') r.job = nil
clean() arm{'submachine-gun'} local near = rival(3) put('small-biter', 12) e.damage(1, 'rivals', 'physical', near, near) r.job = nil e.health = 50 E.aim(r, {slot = 1, at = {x = 0, y = 30}, may_cut = 5})
say('cutting in while badly hurt, the rival beside it struck it', e.shooting_state.state == defines.shooting.not_shooting and 'holds' or named({name = 'fires', position = e.shooting_state.position}))
clean() arm{'submachine-gun'} rival(3) e.health = 50 E.aim(r, {slot = 1, at = {x = 0, y = 30}, may_cut = 5})
say('cutting in while badly hurt, a rival beside it who never struck', e.shooting_state.state == defines.shooting.not_shooting and 'holds' or named({name = 'fires', position = e.shooting_state.position}))
-- A car of ours with the engineer in it (or not), shot by `by`; then out, getting away, a biter farther than the one who shot.
local function car_shot(sits, mounted)
  clean() arm{'submachine-gun'}
  local car = s.create_entity{name = 'car', position = {0, 4}, force = e.force}
  if sits then car.set_driver(e) end
  local by = rival(8) put('small-biter', 12)
  local cause = by
  if mounted then cause = s.create_entity{name = 'car', position = {20, 8}, force = 'rivals'} cause.set_driver(by) end
  car.damage(1, 'rivals', 'physical', cause, cause)
  if mounted then cause.set_driver(nil) cause.destroy() by.teleport({8, 0}) end
  if sits then car.set_driver(nil) end
  car.destroy() e.teleport({0, 0}) r.job = {kind = 'evade'}
end
car_shot(true) ask('the car it sat in was shot by a rival') r.job = nil
car_shot(true, true) ask('the car it sat in was shot by a rival from theirs') r.job = nil
car_shot(false) ask('its empty car was shot by a rival') r.job = nil
clean() arm{'submachine-gun'} local dead = rival(8) e.damage(1, 'rivals', 'physical', dead, dead) r.job = nil dead.die() E.defend(r) r.job = nil
say('the rival who struck it is dead', tostring(table_size(r.struck_by or {})) .. ' marks')
clean() for i = -2, 2 do rival(12).teleport({12, i}) end e.insert{name = 'grenade', count = 5} mod('capsule').tick(r)
say('grenades, rivals who never struck in throwing reach', tostring(5 - e.get_item_count('grenade')) .. ' thrown')
-- Cutting into a job's shot (slot 1, at 0,30) with an enemy within 5 tiles.
local function cut(name, guns, foe, x, extra)
  clean() arm(guns) put(foe, x)
  if extra then extra() end
  E.aim(r, {slot = 1, at = {x = 0, y = 30}, may_cut = 5})
  say(name, hand() .. ', ' .. fired())
end
cut('cutting in, the other gun kills it in time', {'pistol', 'submachine-gun'}, 'small-biter', 3)
cut('cutting in, the other gun would not kill it in time', {'pistol', 'submachine-gun'}, 'behemoth-biter', 3)
cut('cutting in, the other gun blasts', {'pistol', 'rocket-launcher'}, 'small-biter', 3, function() load(2, 'explosive-rocket') end)
cut('cutting in with a shotgun, its way clear', {'pistol', 'combat-shotgun'}, 'small-biter', 4)
cut('cutting in with a shotgun, ours in its way', {'pistol', 'combat-shotgun'}, 'small-biter', 4, function() wall(2) end)
-- From a tank's seat.
local function seat(name, shell, extra)
  clean()
  local v = s.create_entity{name = 'tank', position = {0, 0}, force = e.force}
  v.insert{name = shell, count = 50}
  v.set_driver(e)
  put('small-biter', 14)
  if extra then extra() end
  E.defend(r)
  say(name, fired())
end
seat('from a tank, nothing of ours by the target', 'explosive-cannon-shell')
seat('from a tank, ours in its blast at the target', 'explosive-cannon-shell', function() wall(12) end)
clean()
rcon.print(table.concat(out, '\n'))
"#;

/// The scenes of a fight's gun: one tick of a clear's stage with a made-up job. Some of them look only every fifth or fifteenth
/// tick, so they are all asked on one that is both, and print nothing on any other.
const FIGHTS: &str = r#"
if game.tick % 15 ~= 0 then return end
local stages = mod('clear_walk').stages
local function turret() return s.create_entity{name = 'gun-turret', position = {0, -8}, force = e.force} end
local function nest(x, y) return put('biter-spawner', x, y) end
local function worm(x, y) return put('small-worm-turret', x, y) end
local function job(stage, group, plan, more)
  local j = {kind = 'clear', stage = stage, since = game.tick, group = group, all = group, groups = {group}, turrets = {}, plan = plan,
    total = #group, spawners = 0, placed = 0, recovered = 0, lost = 0, ammo_used = 0, flares = 0, methods = {}}
  for k, v in pairs(more or {}) do j[k] = v end
  return j
end
-- A siege with a shotgun, which trees stop.
local function siege(name, guns, make)
  clean() arm(guns)
  local group = make()
  local j = job('siege_fire', group, {gun = 1, ammo = 'shotgun-shell', gun_name = 'combat shotgun', range = 18, turret = 'gun-turret'},
    {turrets = {turret()}, siege = {support = {}, moves = 0}})
  stages.siege_fire(r, j)
  say(name, hand() .. ', ' .. fired())
end
siege('siege: a worm and a nearer nest', {'combat-shotgun'}, function() return {nest(8, 0), worm(0, 14)} end)
siege('siege: a tree before the nearest nest', {'combat-shotgun'}, function()
  local g = {nest(10, 0), nest(0, 14)}
  s.create_entity{name = 'tree-01', position = {5, 0}}
  return g
end)
siege('siege: a nest before the worm', {'combat-shotgun'}, function() return {nest(7, 0), worm(15, 0)} end)
siege('siege with nothing in reach: two biters on it', {'combat-shotgun'}, function()
  put('small-biter', -11, 0) put('small-biter', 0, 7)
  return {nest(40, 0)}
end)
-- A clear on foot.
local function on_foot(plan) return {gun = 1, ammo = plan.ammo, range = 18, alt = plan.alt, blast = plan.blast} end
local function clear(name, guns, group, plan, extra)
  clean() arm(guns)
  local j = job('fight', group(), on_foot(plan))
  stages.fight(r, j)
  if extra then extra() stages.fight(r, j) end
  say(name, hand() .. ', ' .. fired())
end
local SMG = {ammo = 'firearm-magazine'}
clear('clear on foot: a unit farther than the nest', {'submachine-gun'}, function() put('small-biter', 14) return {nest(9, 0)} end, SMG)
clear('clear on foot: a bigger one comes between two looks', {'submachine-gun'}, function() put('small-biter', 12) return {nest(16, 0)} end, SMG,
  function() put('behemoth-biter', 0, 10) end)
for _, over in ipairs{5, 7} do
  clear('clear on foot with rockets: a unit at the blast + ' .. over, {'rocket-launcher', 'submachine-gun'},
    function() put('small-biter', 0, 4 + over) return {nest(16, 0)} end, {ammo = 'rocket', alt = 2, blast = 4})
end
-- From a tank in a clear: the nest inside its own shell's blast and margin, and past it.
for _, x in ipairs{5, 9} do
  clean()
  local v = s.create_entity{name = 'tank', position = {0, 0}, force = e.force}
  v.insert{name = 'explosive-cannon-shell', count = 50}
  v.insert{name = 'solid-fuel', count = 50}
  v.set_driver(e)
  local j = job('combat', {nest(x, 0)}, {vehicle = v, method = 'vehicle', gun = 1, ammo = 'explosive-cannon-shell', blast = 4, range = 25},
    {orbit = {}, full = v.health})
  stages.combat(r, j)
  say('clear from a tank with a blast of 4: the nest at ' .. x, fired())
end
-- A hunt: the hunted are those near where it hunts.
local function hunt(name, make)
  clean() arm{'submachine-gun'}
  make()
  local j = job('hunt', {}, {}, {hunt_from = {x = 24, y = 0}, hunt_radius = 10})
  stages.hunt(r, j)
  say(name, fired())
end
hunt('hunt: one biting that is not hunted', function() put('small-biter', 17) put('small-biter', -9) end)
hunt('hunt: nothing biting', function() put('small-biter', 17) put('small-biter', 16, 3) end)
-- The atomic rocket waiting with something of ours in its blast.
local function waiting(name, more)
  clean() arm{'rocket-launcher'} load(1, 'atomic-bomb')
  more()
  e.selected_gun_index = 1
  s.create_entity{name = 'stone-wall', position = {30.5, 0.5}, force = e.force}
  local j = job('atomic_fire', {}, {gun = 1, ammo = 'atomic-bomb', impact = {x = 30, y = 0}, radius = 10, range = 36, flight_ticks = 100},
    {hold_gun = true, atomic_held = e.get_item_count('atomic-bomb')})
  stages.atomic_fire(r, j)
  say(name, hand() .. (j.hold_gun and ', the gun held' or ', the gun let go'))
end
local function give(i, gun, ammo) e.get_inventory(defines.inventory.character_guns)[i].set_stack{name = gun} load(i, ammo) end
waiting('atomic waiting, no other gun', function() end)
waiting('atomic waiting, another gun that blasts and one that does not',
  function() give(2, 'rocket-launcher', 'explosive-rocket') give(3, 'submachine-gun', 'firearm-magazine') end)
clean()
rcon.print(table.concat(out, '\n'))
"#;

async fn who_fires(server: &Server) -> R<()> {
    let _feed = kitnext::world(server).await?;
    let mut got = modl(server, &format!("{STAGE}{SCENES}")).await?;
    let fights = format!("{STAGE}{FIGHTS}");
    for _ in 0..300 {
        let rows = modl(server, &fights).await?;
        if !rows.trim().is_empty() {
            got = format!("{}\n{rows}", got.trim_end());
            break;
        }
    }
    let rows = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_owned)
            .collect()
    };
    let (got, kept) = (rows(&got), rows(include_str!("whofires.txt")));
    let new: Vec<_> = got.iter().filter(|r| !kept.contains(r)).collect();
    let gone: Vec<_> = kept.iter().filter(|r| !got.contains(r)).collect();
    if !new.is_empty() || !gone.is_empty() {
        println!("whofires now:\n{}", got.join("\n"));
    }
    check!(
        "defense/whofires",
        new.is_empty() && gone.is_empty(),
        "now {new:#?}, whofires.txt has {gone:#?}"
    );
    Ok(())
}
