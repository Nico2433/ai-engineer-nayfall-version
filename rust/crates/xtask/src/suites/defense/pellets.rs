//! The shotgun where its pellets don't land (`threat.landed`): beside a gun that does more at that distance it isn't taken.
//! `CASE=pellets`.
use super::siege_guns::gear;
use super::*;

/// The cases of this file that were asked for.
pub(super) async fn cases(session: &Session) -> R<()> {
    if wanted("pellets") {
        let mut o = StartOptions::port(ports::DEFENSE_LOADOUT);
        o.space_age = true;
        session.server(o, pellets).await?;
    }
    Ok(())
}

/// The engineer at 0,0, one target `d` tiles east: the gun `engage` takes for it. Against a big spitter a shell is worth 144 a
/// second close up (57 at 10 tiles, 36 at 14), a combat shotgun's twice that, plain magazines 50 at any distance. A target immune
/// to all they deal gets no gun; one with a sliver of health left still does.
const PICK: &str = "local r=storage.engineers[0] local e=r.entity local s=e.surface \
    local engage=mod('engineer').engage \
    local AMMO={shotgun='shotgun-shell',['combat-shotgun']='shotgun-shell',['submachine-gun']='firearm-magazine'} \
    local function pick(guns,d,hp) for _,x in pairs(s.find_entities_filtered{force='enemy'}) do x.destroy() end \
      e.teleport({0,0}) r.engage=nil \
      local g,a=e.get_inventory(defines.inventory.character_guns),e.get_inventory(defines.inventory.character_ammo) g.clear() a.clear() \
      for i,n in ipairs(guns) do g[i].set_stack{name=n} a[i].set_stack{name=AMMO[n],count=50} end \
      local u=s.create_entity{name='big-spitter',position={d,0},force='enemy'} u.disabled_by_script=true if hp then u.health=hp end \
      local x=engage(r) return x and x.gun or 'none' end \
    local function immune(guns,d) local T=mod('threat') local was=T.resistances \
      T.resistances=function() return {physical={percent=100,decrease=0}} end \
      local _,got=pcall(pick,guns,d) T.resistances=was return got end \
    local sg,smg='shotgun','submachine-gun' \
    rcon.print(table.concat({'4 '..pick({sg,smg},4),'10 '..pick({sg,smg},10),'14 '..pick({sg,smg},14), \
      'alone 14 '..pick({sg},14),'combat 14 '..pick({'combat-shotgun',smg},14), \
      'immune '..immune({sg,smg},4),'dying '..pick({sg,smg},4,0.00001)},', '))";

async fn pellets(server: &Server) -> R<()> {
    let case = "defense/pellets";
    let _feed = kitnext::world(server).await?;
    gear(server, 1, 1).await?;
    // (Damage upgrades make every shot plenty.)
    modl(server, "game.forces.player.reset() rcon.print(1)").await?;
    let got = modl(server, PICK).await?;
    check_eq!(
        case,
        got.trim(),
        "4 shotgun, 10 shotgun, 14 submachine-gun, alone 14 shotgun, combat 14 combat-shotgun, immune none, dying submachine-gun",
        "the gun for a big spitter by its distance"
    );
    Ok(())
}
