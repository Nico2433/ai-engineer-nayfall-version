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

/// The scenes. The engineer at 0,0; `scene(name, guns, foes, extra)` prints what `engineer.sight` answers.
const SCENES: &str = r#"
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
  r.job, r.engage, r.aimed, r.shooting, r.aim, r.close_by, r.asked, r.struck_by, r.capsule_next = nil
  r.defense = {kit_on = false}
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
clean()
rcon.print(table.concat(out, '\n'))
"#;

async fn who_fires(server: &Server) -> R<()> {
    let _feed = kitnext::world(server).await?;
    let got = modl(server, SCENES).await?;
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
