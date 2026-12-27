//! The saved game connections. `rcon` and its credential binding are the one in use, where 0.2.79 looks for them;
//! `connections` is every one kept, that one among them. An address is kept once, so the one in use is the one at `rcon`'s.
//! Read by `read` (loading) and written by `written` (saving); nobody else knows about the two places.
use crate::config::*;
use crate::credentials::Slot;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Said where a connection to another computer is added.
pub const PASSWORD_LINE: &str = "Whoever has an RCON password can run any command in that game: save one only if its owner gave it to you.";

/// The port players join a game by: the number a player knows, and never RCON's.
pub const GAME_PORT: i64 = 34197;

/// What to add when `port` was given, or couldn't be connected to.
pub fn port_warning(port: i64) -> Option<String> {
    (port == GAME_PORT).then(|| {
        format!(
            "{GAME_PORT} is the port players join by; RCON's is another, usually {RCON_PORT} (in the host's config.ini: local-rcon-socket)."
        )
    })
}

/// `text` (a result, or why a game couldn't be reached), with that line after it when `port` calls for it.
pub fn with_port_warning(text: String, port: i64) -> String {
    match port_warning(port) {
        Some(line) => format!("{}. {line}", text.trim_end_matches('.')),
        None => text,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub name: String,
    pub host: String,
    pub port: i64,
    /// Where its password is kept (the one in use: the same as `credentials.rcon`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<Binding>,
    /// Factorio's own settings on this computer: kept up to date with its config.ini.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub factorio: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Connection {
    fn new(name: String, host: &str, port: i64) -> Connection {
        Connection {
            name,
            host: host.into(),
            port,
            credential: None,
            factorio: false,
            extra: Map::new(),
        }
    }

    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    pub fn is_at(&self, host: &str, port: i64) -> bool {
        self.host == host && self.port == port
    }
}

pub fn is_this_pc(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]")
}

/// The name an address is given when the player gives none.
pub fn proposed_name(list: &[Connection], host: &str) -> String {
    let base: String = if is_this_pc(host) {
        "This PC".into()
    } else {
        host.chars().take(36).collect()
    };
    let taken = |name: &str| list.iter().any(|c| c.name == name);
    let mut name = base.clone();
    let mut n = 2;
    while taken(&name) {
        name = format!("{base} {n}");
        n += 1;
    }
    name
}

/// The list as the settings hold it in memory: the saved entries that hold up, and the one in use whether or not it was
/// among them (a file from 0.2.79, or one it changed), with the binding `rcon` has now.
fn whole(mut list: Vec<Connection>, config: &Config) -> Vec<Connection> {
    let Some(r) = &config.rcon else {
        return list;
    };
    let binding = config.credentials.as_ref().and_then(|c| c.get(&Slot::Rcon));
    match list.iter_mut().find(|c| c.is_at(&r.host, r.port)) {
        Some(c) => c.credential = binding.cloned(),
        None => {
            let mut c = Connection::new(proposed_name(&list, &r.host), &r.host, r.port);
            c.credential = binding.cloned();
            list.push(c);
        }
    }
    list
}

pub fn read(config: &mut Config, raw: Option<&Value>) {
    let mut list: Vec<Connection> = Vec::new();
    for v in raw.and_then(Value::as_array).into_iter().flatten() {
        let Ok(c) = serde_json::from_value::<Connection>(v.clone()) else {
            continue;
        };
        let twice = list
            .iter()
            .any(|x| x.name == c.name || x.is_at(&c.host, c.port));
        if !twice && problem(&c.name, &c.host, c.port).is_none() {
            list.push(c);
        }
    }
    let list = whole(list, config);
    config.connections = (!list.is_empty()).then_some(list);
}

/// A lone connection nobody named or set apart: what `rcon` alone already says.
fn plain(c: &Connection) -> bool {
    !c.factorio && c.extra.is_empty() && c.name == proposed_name(&[], &c.host)
}

/// The list brought up to date with `rcon` and its binding (before a save, after whatever changed them).
pub fn settle(config: &mut Config) {
    let mut list = config.connections.take().unwrap_or_default();
    // (Setup gave the only, plain, one another address: it is that connection still, not a second.)
    if let (Some(r), [only]) = (&config.rcon, list.as_slice())
        && plain(only)
        && !only.is_at(&r.host, r.port)
    {
        list.clear();
    }
    let list = whole(list, config);
    config.connections = (!list.is_empty()).then_some(list);
}

/// What the file holds: nothing for a player with one plain connection, so their file is as it was.
pub fn written(config: &Config) -> Option<Vec<Connection>> {
    let mut copy = config.clone();
    settle(&mut copy);
    match list(&copy) {
        [] => None,
        [only]
            if plain(only)
                && config
                    .rcon
                    .as_ref()
                    .is_some_and(|r| only.is_at(&r.host, r.port)) =>
        {
            None
        }
        all => Some(all.to_vec()),
    }
}

pub fn list(config: &Config) -> &[Connection] {
    config.connections.as_deref().unwrap_or(&[])
}

/// The one in use.
pub fn chosen(config: &Config) -> Option<&Connection> {
    let r = config.rcon.as_ref()?;
    list(config).iter().find(|c| c.is_at(&r.host, r.port))
}

pub fn find<'a>(config: &'a Config, name: &str) -> Result<&'a Connection, String> {
    list(config)
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("There's no saved game called \"{name}\"."))
}

/// How a message names a game: its address, after its name when there are several to tell apart.
pub fn title(config: &Config, host: &str, port: i64) -> String {
    let list = list(config);
    match list.iter().find(|c| c.is_at(host, port)) {
        Some(c) if list.len() > 1 => format!("\"{}\" ({host}:{port})", c.name),
        _ => format!("{host}:{port}"),
    }
}

fn problem(name: &str, host: &str, port: i64) -> Option<&'static str> {
    if name.trim().is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
        return Some("Give it a name (40 characters at most).");
    }
    if host.trim().is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Some("Give the game's address (127.0.0.1 for this computer).");
    }
    (!(1..=65535).contains(&port)).then_some("The port is a number from 1 to 65535.")
}

fn check(
    config: &Config,
    but: Option<&str>,
    name: &str,
    host: &str,
    port: i64,
) -> Result<(), String> {
    if let Some(p) = problem(name, host, port) {
        return Err(p.into());
    }
    for c in list(config).iter().filter(|c| Some(c.name.as_str()) != but) {
        if c.name == name {
            return Err(format!("There's already a saved game called \"{name}\"."));
        }
        if c.is_at(host, port) {
            return Err(format!("That address is already saved, as \"{}\".", c.name));
        }
    }
    Ok(())
}

/// Puts the one called `name` in use: its address into `rcon`, its password's binding where `rcon`'s is.
pub fn choose(config: &mut Config, name: &str) -> Result<(), String> {
    let c = find(config, name)?.clone();
    if chosen(config).is_some_and(|x| x.name == c.name) {
        return Ok(());
    }
    config.rcon = Some(RconSettings {
        host: c.host,
        port: c.port,
        password: Default::default(),
    });
    let bindings = config.credentials.get_or_insert_with(Default::default);
    match c.credential {
        Some(b) => bindings.insert(Slot::Rcon, b),
        None => bindings.shift_remove(&Slot::Rcon),
    };
    Ok(())
}

/// A new entry (not put in use); an empty name is proposed from the address.
pub fn add(config: &mut Config, name: &str, host: &str, port: i64) -> Result<String, String> {
    let host = host.trim();
    let name = match name.trim() {
        "" => proposed_name(list(config), host),
        n => n.to_string(),
    };
    check(config, None, &name, host, port)?;
    let new = Connection::new(name.clone(), host, port);
    config.connections.get_or_insert_with(Vec::new).push(new);
    Ok(name)
}

/// Changes the one called `name`. At another address it loses its password's binding (the caller gives the new one).
pub fn change(
    config: &mut Config,
    name: &str,
    new_name: &str,
    host: &str,
    port: i64,
) -> Result<(), String> {
    let (host, new_name) = (host.trim(), new_name.trim());
    let before = find(config, name)?.clone();
    // (A name the app proposed follows the address; one the player gave stays.)
    let others: Vec<Connection> = list(config)
        .iter()
        .filter(|c| c.name != name)
        .cloned()
        .collect();
    let proposed = before.name == proposed_name(&others, &before.host);
    let kept = new_name.is_empty() || new_name == name;
    let new_name = if proposed && kept && before.host != host {
        proposed_name(&others, host)
    } else if new_name.is_empty() {
        name.to_string()
    } else {
        new_name.to_string()
    };
    let new_name = new_name.as_str();
    check(config, Some(name), new_name, host, port)?;
    let in_use = chosen(config).is_some_and(|c| c.name == name);
    let entries = config.connections.iter_mut().flatten();
    for c in entries.filter(|c| c.name == name) {
        c.name = new_name.into();
        if !c.is_at(host, port) {
            (c.host, c.port) = (host.into(), port);
            (c.credential, c.factorio) = (None, false);
        }
    }
    if in_use {
        let password = config.rcon.take().map(|r| r.password).unwrap_or_default();
        config.rcon = Some(RconSettings {
            host: host.into(),
            port,
            password,
        });
    }
    Ok(())
}

pub fn remove(config: &mut Config, name: &str) -> Result<(), String> {
    find(config, name)?;
    if chosen(config).is_some_and(|c| c.name == name) {
        return Err(format!(
            "\"{name}\" is the one in use: choose another first, then remove it."
        ));
    }
    if let Some(list) = config.connections.as_mut() {
        list.retain(|c| c.name != name);
    }
    Ok(())
}

/// Factorio's own settings (`found`) as one more entry: the one already marked so, else the one at that address, else a
/// new one. Returns its name. The caller saves its password.
pub fn from_factorio(config: &mut Config, found: &RconSettings) -> Result<String, String> {
    let entry = list(config)
        .iter()
        .find(|c| c.factorio)
        .or_else(|| {
            list(config)
                .iter()
                .find(|c| c.is_at(&found.host, found.port))
        })
        .map(|c| c.name.clone());
    let name = match entry {
        Some(name) => {
            let at = list(config).iter().position(|c| c.name == name);
            change(config, &name, &name, &found.host, found.port)?;
            at.map_or(name, |i| list(config)[i].name.clone())
        }
        None => add(config, "", &found.host, found.port)?,
    };
    for c in config.connections.iter_mut().flatten() {
        c.factorio = c.name == name;
    }
    Ok(name)
}
