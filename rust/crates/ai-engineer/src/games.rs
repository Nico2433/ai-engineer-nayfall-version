//! The saved games as the window and the console change them: each change is one save. The running app sees another game
//! in use in the file and moves to it (`session`).
use crate::cmd::{Out, fail, need_config, ok};
use crate::commands::load_plain;
use engineer_core::config::*;
use engineer_core::connections;
use engineer_core::credentials::Slot;
use engineer_core::fsx;
use engineer_core::instance;
use engineer_core::secret::Secret;
use engineer_core::setup::{factorio_config_path_default, read_rcon};
use std::path::{Path, PathBuf};

/// Factorio's RCON settings in this computer's config.ini, if it has them.
pub fn factorio_here() -> Option<RconSettings> {
    let ini = std::fs::read_to_string(factorio_config_path_default()?).ok()?;
    read_rcon(&ini)
}

/// The file the running app keeps while an engineer is in a turn.
pub fn turn_marker(opts: &ConfigOptions) -> Option<PathBuf> {
    opts.dir(false).ok().map(|d| d.join("turn-under-way"))
}

pub fn mark_turn(marker: Option<&Path>, busy: bool) {
    let Some(marker) = marker else { return };
    if busy != marker.exists() {
        // (Only what the console says of a switch depends on it: a failure to write is no one's trouble.)
        if busy {
            let _ = fsx::write_atomic(marker, b"", fsx::Mode::Private);
        } else {
            let _ = std::fs::remove_file(marker);
        }
    }
}

/// Loads, changes and saves the settings; `f` says what to report and which passwords go with the change.
fn edit(
    opts: &ConfigOptions,
    allow_plaintext: bool,
    f: impl FnOnce(&mut Config, &mut SaveOptions<'_>) -> Result<String, String>,
) -> Result<String, String> {
    let mut config = load_plain(opts)?.ok_or("There are no settings yet: run the setup first.")?;
    let mut save = SaveOptions {
        config: opts.clone(),
        previous: Some(config.clone()),
        allow_fallback: Some(std::sync::Arc::new(move |_| allow_plaintext)),
        ..Default::default()
    };
    let text = f(&mut config, &mut save)?;
    save_config(&mut config, &save).map_err(|e| e.to_string())?;
    Ok(text)
}

/// Gives the saved game called `name` its password: the one in use keeps it where `rcon`'s is.
fn set_password(config: &Config, save: &mut SaveOptions<'_>, name: &str, password: &str) {
    if connections::chosen(config).is_some_and(|c| c.name == name) {
        let change = Change::Value(password.into());
        save.changes.insert(Slot::Rcon, change);
    } else {
        save.passwords
            .insert(name.to_string(), Secret::new(password));
    }
}

fn given(password: Option<&str>) -> Option<&str> {
    password.map(str::trim).filter(|p| !p.is_empty())
}

pub fn add(
    opts: &ConfigOptions,
    name: &str,
    host: &str,
    port: i64,
    password: Option<&str>,
    allow_plaintext: bool,
) -> Result<String, String> {
    edit(opts, allow_plaintext, |config, save| {
        let password = given(password).ok_or("Give its RCON password.")?;
        let name = connections::add(config, name, host, port)?;
        set_password(config, save, &name, password);
        let said = format!("Saved \"{name}\" ({}:{port}).", host.trim());
        Ok(connections::with_port_warning(said, port))
    })
}

/// The address or password of the one in use (the Game connection form, with its name when there are several). An empty
/// password keeps the saved one for the same address.
pub fn change_chosen(
    opts: &ConfigOptions,
    new_name: &str,
    host: &str,
    port: i64,
    password: Option<&str>,
    allow_plaintext: bool,
) -> Result<String, String> {
    edit(opts, allow_plaintext, |config, save| {
        let host = host.trim();
        let current = connections::chosen(config).cloned();
        let same = current.as_ref().is_some_and(|c| c.is_at(host, port));
        if given(password).is_none() && !same {
            return Err("A new game address needs its RCON password.".into());
        }
        match &current {
            Some(c) => connections::change(config, &c.name, new_name, host, port)?,
            None => {
                connections::add(config, new_name, host, port)?;
                config.rcon = Some(RconSettings {
                    host: host.into(),
                    port,
                    password: Default::default(),
                });
            }
        }
        if let Some(p) = given(password) {
            save.changes.insert(Slot::Rcon, Change::Value(p.into()));
            // (Typed by hand: it no longer follows Factorio's own settings.)
            for c in config.connections.iter_mut().flatten() {
                if c.is_at(host, port) {
                    c.factorio = false;
                }
            }
        }
        let said = format!("Game connection saved ({host}:{port}).");
        Ok(connections::with_port_warning(said, port))
    })
}

/// Puts the saved game called `name` in use. One that follows Factorio's settings takes them as they are now (`ini`).
pub fn choose(
    opts: &ConfigOptions,
    name: &str,
    ini: Option<RconSettings>,
    allow_plaintext: bool,
) -> Result<String, String> {
    edit(opts, allow_plaintext, |config, save| {
        connections::choose(config, name)?;
        if let Some(found) = ini.filter(|_| connections::chosen(config).is_some_and(|c| c.factorio))
        {
            connections::from_factorio(config, &found)?;
            save.changes
                .insert(Slot::Rcon, Change::Value(found.password));
        }
        Ok(format!("Now playing on \"{name}\"."))
    })
}

pub fn rename(opts: &ConfigOptions, name: &str, new: &str) -> Result<String, String> {
    edit(opts, false, |config, _| {
        let c = connections::find(config, name)?.clone();
        connections::change(config, name, new, &c.host, c.port)?;
        Ok(format!("\"{name}\" is now \"{}\".", new.trim()))
    })
}

pub fn remove(opts: &ConfigOptions, name: &str) -> Result<String, String> {
    edit(opts, false, |config, _| {
        connections::remove(config, name)?;
        Ok(format!("Removed \"{name}\" and its password."))
    })
}

/// "Use these": Factorio's own settings saved as one of the games, and put in use.
pub fn use_factorio(
    opts: &ConfigOptions,
    found: &RconSettings,
    allow_plaintext: bool,
) -> Result<String, String> {
    edit(opts, allow_plaintext, |config, save| {
        let name = connections::from_factorio(config, found)?;
        connections::choose(config, &name)?;
        save.changes
            .insert(Slot::Rcon, Change::Value(found.password.clone()));
        Ok(format!(
            "Game connection saved ({}:{}).",
            found.host, found.port
        ))
    })
}

/// Before connecting: the game in use, when it follows Factorio's settings, brought up to date with them. True: saved anew.
pub fn follow_factorio(opts: &ConfigOptions, ini: &RconSettings) -> Result<bool, String> {
    let Some(config) = load_plain(opts)? else {
        return Ok(false);
    };
    let Some(current) = connections::chosen(&config).filter(|c| c.factorio) else {
        return Ok(false);
    };
    let same_address = current.is_at(&ini.host, ini.port);
    let stored = resolve_credential(&config, Slot::Rcon, opts).value;
    if same_address && stored.is_some_and(|p| p.expose() == ini.password.expose()) {
        return Ok(false);
    }
    use_factorio(opts, ini, false).map(|_| true)
}

/// `settings game ...`.
pub fn console(
    args: &[&str],
    opts: &ConfigOptions,
    // Where a running copy of the app answers.
    port: u16,
    read_secret: &mut dyn FnMut(&str) -> Option<String>,
) -> Out {
    let outcome = match args {
        [] | ["list"] => need_config(opts).map(|config| {
            let chosen = connections::chosen(&config).map(|c| c.name.clone());
            connections::list(&config)
                .iter()
                .map(|c| {
                    let mark = if Some(&c.name) == chosen.as_ref() {
                        "*"
                    } else {
                        " "
                    };
                    format!("{mark} {}  {}", c.name, c.address())
                })
                .collect::<Vec<_>>()
                .join("\n")
        }),
        ["use", name] => {
            // (Looked at before the change: the app cuts the turn within a moment of it.)
            let moves = load_plain(opts)
                .ok()
                .flatten()
                .is_some_and(|c| connections::chosen(&c).is_none_or(|x| x.name != *name));
            let cut = moves
                && turn_marker(opts).is_some_and(|m| m.exists())
                && instance::running(port);
            choose(opts, name, factorio_here(), false).map(|said| {
                if cut {
                    format!("{said} The turn under way was stopped.")
                } else {
                    said
                }
            })
        }
        ["add", name, host, port] => match port.parse::<i64>() {
            Ok(port) => {
                // (For somebody else's computer, said before the password is asked.)
                let warning = if connections::is_this_pc(host) {
                    String::new()
                } else {
                    format!("{}\n", connections::PASSWORD_LINE)
                };
                let password = read_secret(&format!("{warning}RCON password: "));
                add(opts, name, host, port, password.as_deref(), false)
            }
            Err(_) => Err("The port is a number from 1 to 65535.".into()),
        },
        ["rename", name, new] => rename(opts, name, new),
        ["remove", name] => remove(opts, name),
        _ => Err(
            "settings game list | use <name> | add <name> <host> <port> | rename <name> <new name> | remove <name>"
                .into(),
        ),
    };
    match outcome {
        Ok(text) => ok(text),
        Err(e) => fail(e),
    }
}
