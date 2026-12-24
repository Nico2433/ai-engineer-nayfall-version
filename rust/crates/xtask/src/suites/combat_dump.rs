//! Combat mods installed beside this one: a server with them (`combat_options`) and a dump of what the game loaded, read through the
//! runtime API, to docs/research/combat-mods.json. Needs the mods in the mods folder (`FACTORIO_MODS`); their zips are copied, never
//! touched.
use crate::harness::with_server;
use crate::planets;
use crate::server::{Server, StartOptions};
use crate::suites::ports;
use crate::suites::util::modj;
use crate::{R, check};
use serde_json::Value;

pub const COMBAT_MODS: &[&str] = &[
    "Toxic_biters",
    "ArmouredBiters",
    "Explosive_biters",
    "Cold_biters",
    "scattergun_turret",
    "aai-vehicles-chaingunner",
    "aai-vehicles-flame-tank",
    "aai-vehicles-laser-tank",
    "planet-crucible",
    "strategy-mortar-turret",
    "aai-vehicles-ironclad",
    "custom-bonus-gui",
    "sniper-rifle-improved",
];

/// The server options of planet case `planet` with the combat mods added (Space Age on).
pub fn combat_options(planet: &str, port: u16) -> R<StartOptions> {
    let mut o = planets::options(planet, port)?;
    o.mods.extend(COMBAT_MODS.iter().map(|m| m.to_string()));
    o.space_age = true;
    Ok(o)
}

const DUMP: &str = include_str!("combat_dump.lua");

const MOD_READS: &str = "local T = mod('threat') local o = {attack = {}, ammo = {}} \
    for n, p in pairs(prototypes.get_entity_filtered{{filter = 'type', type = 'turret'}, {filter = 'type', type = 'unit'}, {filter = 'type', type = 'electric-turret'}}) do o.attack[n] = T.attack(p).damage end \
    for n in pairs(prototypes.get_item_filtered{{filter = 'type', type = 'ammo'}}) do o.ammo[n] = T.ammo(n).damage end rcon.print(helpers.table_to_json(o))";

pub async fn run() -> R<()> {
    with_server(
        "combat-dump",
        combat_options("nauvis", ports::COMBAT_DUMP)?,
        async |server: &Server| {
            server.lua("rcon.print(1)").await?;
            let mods: Vec<String> = COMBAT_MODS
                .iter()
                .map(|m| format!("[\"{m}\"]=true"))
                .collect();
            // (One line: a console command ends at a newline.)
            let code = DUMP
                .lines()
                .map(str::trim)
                .filter(|l| !l.starts_with("--"))
                .collect::<Vec<_>>()
                .join(" ")
                .replace("@MODS@", &mods.join(","));
            let out = server.lua(&code).await?;
            let mut dump: Value = serde_json::from_str(out.trim())
                .map_err(|e| format!("not JSON ({e}): {}", &out[..out.len().min(400)]))?;
            // What the mod's own reading of attacks (threat.lua) gets from the same prototypes, to compare.
            dump["mod_reads"] = modj(server, MOD_READS).await?;
            for name in COMBAT_MODS {
                check!(
                    "combat-dump",
                    !dump["mods"][name].is_null(),
                    "{name} is loaded: {}",
                    dump["mods"]
                );
            }
            // And that the mod reads a damage wherever the prototypes give one: every turret and enemy, and every ammo that hits by itself.
            let none = |v: &Value| v.as_object().is_none_or(|o| o.is_empty());
            let unread: Vec<&String> = (dump["mod_reads"]["attack"].as_object().into_iter())
                .flatten()
                .filter(|(_, v)| none(v))
                .map(|(n, _)| n)
                .collect();
            let unread_ammo: Vec<&String> = (dump["ammo"].as_object().into_iter())
                .flatten()
                .filter(|(n, a)| {
                    a["default"]["damage"].as_array().is_some_and(|d| !d.is_empty())
                        && none(&dump["mod_reads"]["ammo"][n.as_str()])
                })
                .map(|(n, _)| n)
                .collect();
            check!(
                "combat-dump",
                !none(&dump["mod_reads"]["attack"]) && unread.is_empty() && unread_ammo.is_empty(),
                "threat.lua reads the damage of every attack and ammo: none for {unread:?}, ammo {unread_ammo:?}"
            );
            let to = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../docs/research/combat-mods.json");
            let text = serde_json::to_string_pretty(&dump).map_err(|e| e.to_string())?;
            std::fs::write(&to, text + "\n").map_err(|e| format!("{}: {e}", to.display()))?;
            println!(
                "  dumped {} entities, {} effects, {} ammo to {}",
                dump["entities"].as_object().map_or(0, |o| o.len()),
                dump["effects"].as_object().map_or(0, |o| o.len()),
                dump["ammo"].as_object().map_or(0, |o| o.len()),
                to.display()
            );
            Ok(())
        },
    )
    .await
}
