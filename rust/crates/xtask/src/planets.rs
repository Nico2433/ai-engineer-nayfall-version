//! Test worlds for each kind of start: the mods and startup settings that make it, and `start_planet`, which
//! gets the planet's land generated on a started server and puts the test engineer on it. A headless --create has no player, so
//! whatever a mod does on the first player's arrival is done here instead (only what the tests check), and said so.
use crate::R;
use crate::game::Game;
use crate::server::{Server, StartOptions};
use crate::suites::util::tpl;
use engineer_core::modsettings::StartupValue;
use serde_json::{Value, json};

pub struct PlanetCase {
    /// The planet the engineer starts on.
    pub planet: &'static str,
    pub mods: &'static [&'static str],
    pub startup: Option<(&'static str, &'static str)>,
}

/// The cases in the order the TS object lists them.
pub const NAMES: [&str; 7] = [
    "nauvis",
    "gleba",
    "gleba-reborn",
    "lignumis",
    "obsidiax",
    "fulgora",
    "fulgora-ext",
];

pub fn case(name: &str) -> Option<PlanetCase> {
    let aps = |planet| Some(("aps-planet", planet));
    Some(match name {
        "nauvis" => PlanetCase {
            planet: "nauvis",
            mods: &[],
            startup: None,
        },
        "gleba" => PlanetCase {
            planet: "gleba",
            mods: &["any-planet-start"],
            startup: aps("gleba"),
        },
        "gleba-reborn" => PlanetCase {
            planet: "gleba",
            mods: &["any-planet-start", "gleba-reborn"],
            startup: aps("gleba"),
        },
        // Lignumis takes over the start by itself (APS would only set its escape destination): never mixed with others.
        "lignumis" => PlanetCase {
            planet: "lignumis",
            mods: &["lignumis"],
            startup: None,
        },
        "obsidiax" => PlanetCase {
            planet: "obsidiax",
            mods: &["any-planet-start", "obsidiax"],
            startup: aps("obsidiax"),
        },
        "fulgora" => PlanetCase {
            planet: "fulgora",
            mods: &["any-planet-start"],
            startup: aps("fulgora"),
        },
        "fulgora-ext" => PlanetCase {
            planet: "fulgora",
            mods: &["any-planet-start", "fulgora-extended-1"],
            startup: aps("fulgora"),
        },
        // The frozen planets of `test cold` (not in NAMES: `test planets` doesn't run them): Aquilo of Space Age itself, and the owner's
        // installed mods whose planets set entities_require_heating (Nulla and Nexus, which don't, as a control).
        "aquilo" => PlanetCase {
            planet: "aquilo",
            mods: &[],
            startup: None,
        },
        "paracelsin" => PlanetCase {
            planet: "paracelsin",
            mods: &["Paracelsin"],
            startup: None,
        },
        "frozeta" => PlanetCase {
            planet: "frozeta",
            mods: &["secretas"],
            startup: None,
        },
        "nulla" => PlanetCase {
            planet: "nulla",
            mods: &["nulla"],
            startup: None,
        },
        "nexus" => PlanetCase {
            planet: "nexus",
            mods: &["Nexus"],
            startup: None,
        },
        _ => return None,
    })
}

/// Chunks generated around the spawn (8: Fulgora's starter vault is within 256 tiles).
pub const RADIUS: i64 = 8;
/// The Obsidiax version whose first-visit code `setup_obsidiax` copies.
const OBSIDIAX: &str = "1.0.31";

/// The server options of a case (`port` of the suite).
pub fn options(name: &str, port: u16) -> R<StartOptions> {
    let c = case(name)
        .ok_or_else(|| format!("No planet case {name}; there are {}", NAMES.join(", ")))?;
    let mut o = StartOptions::port(port);
    o.mods = c.mods.iter().map(|m| m.to_string()).collect();
    // (Space Age itself, for the planets it adds without a mod: Aquilo.)
    o.space_age = c.planet == "aquilo";
    if let Some((k, v)) = c.startup {
        o.startup.insert(k.into(), StartupValue::Text(v.into()));
    }
    Ok(o)
}

/// A started planet world: the server, the helper app speaking for the test engineer, and where it stands.
pub struct World<'a> {
    pub server: &'a Server,
    pub game: Game,
    pub surface: String,
    pub planet: String,
    pub tile: String,
    pub chunks: i64,
}

impl World<'_> {
    /// `/sc <code>`, trimmed (the TS `lua` of `startPlanet`).
    pub async fn lua(&self, code: &str) -> R<String> {
        Ok(self.server.lua(code).await?.trim().to_string())
    }

    /// From here on every hit on a character, and its death, is recorded by the scenario's script, which the game tells
    /// before the mod: the record is what the mod had in front of it.
    pub async fn watch_deaths(&self) -> R<()> {
        self.lua(WATCH_DEATHS).await?;
        Ok(())
    }

    /// The hits recorded, the latest (30 at most) last: `died` marks the one that killed.
    pub async fn hits(&self) -> R<Vec<Value>> {
        let told = self
            .lua("rcon.print(helpers.table_to_json(storage.hits))")
            .await?;
        let told: Value = serde_json::from_str(&told).map_err(|e| format!("{e}: {told}"))?;
        Ok(told.as_array().cloned().unwrap_or_default())
    }
}

/// `rods` carried, `covered` by an attractor's range, `attractor` the distance to the nearest one.
const WATCH_DEATHS: &str = r#"storage.hits = {} local function note(ev)
local e = ev.entity if not (e.valid and e.type == 'character') then return end
local s, p, near, covered = e.surface, e.position, nil, false
for _, a in pairs(s.find_entities_filtered{type = 'lightning-attractor'}) do
  local d = math.sqrt((a.position.x - p.x) ^ 2 + (a.position.y - p.y) ^ 2) near = math.min(near or d, d)
  covered = covered or d <= a.prototype.get_attraction_range_elongation(a.quality)
end
local t = storage.hits
t[#t + 1] = {tick = game.tick, died = ev.name == defines.events.on_entity_died, type = ev.damage_type and ev.damage_type.name,
  by = (ev.cause and ev.cause.valid and ev.cause.name) or (ev.source and ev.source.valid and ev.source.name) or nil,
  health = math.floor(ev.final_health or 0), x = math.floor(p.x), y = math.floor(p.y), surface = s.name,
  daytime = math.floor(s.daytime * 100) / 100, rods = e.get_item_count('lightning-rod') + e.get_item_count('lightning-collector'),
  covered = covered, attractor = near and math.floor(near), walking = e.walking_state.walking, mining = e.mining_state.mining,
  crafting = e.crafting_queue_size}
if #t > 30 then table.remove(t, 1) end
end
for _, id in ipairs({defines.events.on_entity_damaged, defines.events.on_entity_died}) do
  local before = script.get_event_handler(id)
  script.on_event(id, function(ev) if before then before(ev) end note(ev) end)
end
rcon.print(1)"#;

/// `name`'s planet's surface created and generated out to `RADIUS` chunks around its spawn, enemies there removed, the case's
/// setup done, and the test engineer spawned on land there. Fails when the engineer isn't on that planet or not on land.
pub async fn start_planet<'a>(server: &'a Server, name: &str, app: Option<&str>) -> R<World<'a>> {
    let c = case(name).ok_or_else(|| format!("No planet case {name}"))?;
    let lua = async |code: &str| -> R<String> { Ok(server.lua(code).await?.trim().to_string()) };
    lua("rcon.print(1)").await?; // the first Lua command only warns about achievements
    let p = json!(c.planet).to_string();
    let made = lua(&tpl(
        r#"local pl=game.planets[@p@] if not pl then rcon.print("no planet") return end local s=pl.surface or pl.create_surface() local o=game.forces.player.get_spawn_position(s) s.request_to_generate_chunks(o,@n@) s.force_generate_chunk_requests() local r=@r@ local n=0 for _,e in pairs(s.find_entities_filtered{force="enemy",area={{o.x-r,o.y-r},{o.x+r,o.y+r}}}) do e.destroy() n=n+1 end local k=0 for ch in s.get_chunks() do if s.is_chunk_generated(ch) then k=k+1 end end rcon.print(s.name.." "..n.." "..k)"#,
        &[("p", &p), ("n", &RADIUS), ("r", &(RADIUS * 32))],
    ))
    .await?;
    if made == "no planet" {
        return Err(format!(
            "No planet {} with mods {}",
            c.planet,
            if c.mods.is_empty() {
                "(none)".to_string()
            } else {
                c.mods.join(", ")
            }
        ));
    }
    if name == "obsidiax" {
        setup_obsidiax(server).await?;
    }
    // A spot the character fits near the spawn (Fulgora's spawn can be over oil).
    let spot = lua(&format!(
        "local s=game.planets[{p}].surface local o=game.forces.player.get_spawn_position(s) \
         local q=s.find_non_colliding_position(\"character\",o,200,1) rcon.print(q and helpers.table_to_json(q) or \"none\")"
    ))
    .await?;
    if spot == "none" {
        return Err(format!(
            "No land for the engineer within 200 tiles of {}'s spawn",
            c.planet
        ));
    }
    let spot: Value = serde_json::from_str(&spot).map_err(|e| format!("not JSON ({e}): {spot}"))?;
    let game = server.game(
        &app.map(String::from)
            .unwrap_or_else(|| format!("planet-{name}")),
    );
    let surface_name = made.split(' ').next().unwrap_or("").to_string();
    let at = (
        spot["x"].as_f64().ok_or("spot x")?,
        spot["y"].as_f64().ok_or("spot y")?,
    );
    let spawned = game.test_spawn(Some(at), Some(&surface_name), None).await?;
    let on = spawned["planet"]
        .as_str()
        .or(spawned["surface"].as_str())
        .unwrap_or("undefined");
    if spawned["planet"] != json!(c.planet) {
        return Err(format!("The engineer is on {on}, not {}", c.planet));
    }
    // Land: the tile under the engineer shares no collision layer with the character (water, oil, lava, space).
    let pos = format!(
        "{{{},{}}}",
        spawned["position"]["x"], spawned["position"]["y"]
    );
    let surface = spawned["surface"]
        .as_str()
        .ok_or("test_spawn names no surface")?
        .to_string();
    let ground = lua(&format!(
        "local s=game.surfaces[{}] \
         local c=s.find_entities_filtered{{type=\"character\",position={pos},limit=1}}[1] if not c then rcon.print(\"none\") return end \
         local t=s.get_tile(c.position) local hit=\"-\" local tm=t.prototype.collision_mask.layers \
         for l in pairs(c.prototype.collision_mask.layers) do if tm[l] then hit=l end end rcon.print(t.name..\" \"..hit)",
        json!(surface)
    ))
    .await?;
    if ground == "none" {
        return Err(format!("No engineer at {pos} after test_spawn"));
    }
    let mut parts = ground.split(' ');
    let tile = parts.next().unwrap_or("").to_string();
    let blocked = parts.next().unwrap_or("");
    if blocked != "-" {
        return Err(format!(
            "The engineer stands on {tile}, which isn't land (shares the {blocked} layer)"
        ));
    }
    let chunks = made
        .split(' ')
        .nth(2)
        .and_then(|n| n.parse().ok())
        .ok_or("chunk count")?;
    Ok(World {
        server,
        game,
        surface,
        planet: c.planet.to_string(),
        tile,
        chunks,
    })
}

/// What Obsidiax 1.0.30 and 1.0.31 do on the first player's arrival (its control.lua `initialize_obsidiax`, Any Planet Start branch, and
/// `on_player_created`), copied: those functions are local to the mod and need a player. Only what the tests check: the discovery
/// research, its two storage flags, the starter rock plants and the failed engineer's chest. Not copied: freezing the obsidiax
/// tiles within 100 and the frozen dark daytime.
async fn setup_obsidiax(server: &Server) -> R<()> {
    let lua = async |code: &str| -> R<String> { Ok(server.lua(code).await?.trim().to_string()) };
    let version = lua("rcon.print(script.active_mods[\"obsidiax\"])").await?;
    if version != OBSIDIAX {
        return Err(format!(
            "Obsidiax {version} loaded; start_planet copies {OBSIDIAX}'s first visit: check its control.lua and update the copy"
        ));
    }
    println!("  (Obsidiax: a copy of {OBSIDIAX}'s first visit, not the mod's own code)");
    let rocks = json!({
        "copper-rock-tree": [
            [-30, 20], [-30, 22], [-30, 24], [-30, 26], [-30, 28], [-30, 30], [-30, 32], [-28, 20], [-28, 32], [-26, 20],
            [-26, 22], [-26, 24], [-26, 26], [-26, 28], [-26, 30], [-26, 32], [-22, 20], [-22, 22], [-22, 24], [-22, 26],
            [-22, 28], [-22, 30], [-22, 32], [-20, 20], [-20, 26], [-20, 32], [-18, 20], [-18, 22], [-18, 24], [-18, 28],
            [-18, 30], [-18, 32], [-14, 20], [-14, 22], [-14, 24], [-14, 26], [-14, 32], [-12, 20], [-12, 26], [-12, 32],
            [-10, 20], [-10, 26], [-10, 28], [-10, 30], [-10, 32],
        ],
        "wood-rock-tree": [
            [-2, 20], [-2, 32], [-4, 20], [-4, 22], [-4, 24], [-4, 26], [-4, 28], [-4, 30], [-4, 32], [-6, 20],
            [-6, 32], [2, 20], [2, 22], [2, 24], [2, 26], [2, 28], [2, 30], [2, 32], [4, 20], [4, 32],
            [6, 22], [6, 24], [6, 26], [6, 28], [6, 30],
        ],
        "iron-rock-tree": [
            [10, 20], [10, 32], [12, 20], [12, 22], [12, 24], [12, 26], [12, 28], [12, 30], [12, 32], [14, 20],
            [14, 32], [18, 22], [18, 24], [18, 26], [18, 28], [18, 30], [18, 32], [20, 20], [20, 26], [22, 22],
            [22, 24], [22, 26], [22, 28], [22, 30], [22, 32], [26, 20], [26, 22], [26, 30], [26, 32], [28, 24],
            [28, 26], [28, 28], [30, 20], [30, 22], [30, 30], [30, 32],
        ],
    });
    let chest = json!({"lucky-coin": 6, "obsidiax-foundry": 1, "obsidiax-agricultural-tower": 1, "iron-rock-seed": 6, "copper-rock-seed": 7, "pipe": 10, "obsidiax-obsidian-cube": 10});
    let flags = lua(
        "__obsidiax__ storage.first_obsidiax_visit=false storage.obsidiax_initialized=true \
         rcon.print(tostring(storage.first_obsidiax_visit)..' '..tostring(storage.obsidiax_initialized))",
    )
    .await?;
    if flags != "false true" {
        return Err(format!(
            "Obsidiax's storage flags read back as {flags} (first_obsidiax_visit, obsidiax_initialized), wanted false true"
        ));
    }
    let placed = lua(&format!(
        "game.forces.player.technologies[\"planet-discovery-obsidiax\"].researched=true \
         local s=game.surfaces[\"obsidiax\"] local n=0 for name,list in pairs(helpers.json_to_table({})) do \
         for _,p in pairs(list) do if s.create_entity{{name=name,position=p,force=game.forces.neutral}} then n=n+1 end end end \
         local c=s.create_entity{{name=\"failed-engineer\",position={{4,10}},force=game.forces.neutral}} \
         if c then local inv=c.get_inventory(defines.inventory.chest) for item,count in pairs(helpers.json_to_table({})) do inv.insert{{name=item,count=count}} end end \
         rcon.print(n..\" \"..tostring(c~=nil))",
        json!(rocks.to_string()),
        json!(chest.to_string())
    ))
    .await?;
    let total: usize = rocks
        .as_object()
        .map(|o| o.values().map(|l| l.as_array().map_or(0, Vec::len)).sum())
        .unwrap_or(0);
    if placed != format!("{total} true") {
        return Err(format!(
            "Obsidiax setup placed {placed} (rock plants, chest), wanted {total} true"
        ));
    }
    Ok(())
}
