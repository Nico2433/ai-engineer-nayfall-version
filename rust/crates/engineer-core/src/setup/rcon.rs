//! Factorio's RCON settings: found, asked and written.
use super::*;

/// Factorio's config.ini for this user, if it exists.
pub fn factorio_config_path_default() -> Option<PathBuf> {
    let candidate = crate::paths::factorio_dir()
        .ok()?
        .join("config")
        .join("config.ini");
    candidate.exists().then_some(candidate)
}

/// Read the [other] local-rcon-* keys in Factorio's config.ini text.
pub fn read_rcon(ini: &str) -> Option<RconSettings> {
    let find = |key: &str| -> Option<String> {
        let re = regex::Regex::new(&format!(r"(?m)^{key}=(.+)$")).unwrap();
        // JS `.` stops at \r too? No: it doesn't match \n, \r, \u2028, \u2029; `.+` then `$` (multiline) ends at \n.
        re.captures(ini).map(|c| c[1].trim().to_string())
    };
    let socket = find("local-rcon-socket").filter(|s| !s.is_empty())?;
    let password = find("local-rcon-password").filter(|s| !s.is_empty())?;
    let at = socket.rfind(':');
    let (host, port_text) = match at {
        Some(i) => (&socket[..i], &socket[i + 1..]),
        None => ("", socket.as_str()),
    };
    let port: f64 = if port_text.trim().is_empty() {
        0.0
    } else {
        port_text.trim().parse().ok()?
    };
    (port.fract() == 0.0).then(|| RconSettings {
        host: if host.is_empty() {
            "127.0.0.1".into()
        } else {
            host.into()
        },
        port: port as i64,
        password: Secret::new(password),
    })
}

/// Set the [other] local-rcon-* keys in Factorio's config.ini text, keeping every other line and the line endings.
pub fn write_rcon(ini: &str, socket: &str, password: &str) -> String {
    let mut lines: Vec<String> = ini
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    let mut set = |key: &str, value: &str| {
        let re = regex::Regex::new(&format!(r"^;?\s*{key}=")).unwrap();
        if let Some(i) = lines.iter().position(|l| re.is_match(l)) {
            lines[i] = format!("{key}={value}");
            return;
        }
        let section = match lines.iter().position(|l| l.trim() == "[other]") {
            Some(i) => i,
            None => {
                lines.push(String::new());
                lines.push("[other]".into());
                lines.len() - 1
            }
        };
        lines.insert(section + 1, format!("{key}={value}"));
    };
    set("local-rcon-socket", socket);
    set("local-rcon-password", password);
    lines.join(if ini.contains("\r\n") { "\r\n" } else { "\n" })
}

pub(super) fn ask_rcon(
    host: &mut dyn Host,
    env: &Env,
    previous_config: Option<&Config>,
    changes: &mut Changes,
) -> RconSettings {
    let previous = previous_config.and_then(|c| c.rcon.as_ref());
    explain(
        host,
        previous.is_none(),
        &[
            "\nThe app talks to Factorio over RCON, which Factorio opens when you host a multiplayer game",
            "(Multiplayer > Host new game, or Host saved game; it can be private and just you).",
        ],
    );
    let path = host.factorio_config_path();
    let ini = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
    let existing = ini.as_deref().and_then(read_rcon);
    if let Some(existing) = existing {
        // A saved server elsewhere isn't replaced by this computer's own without asking.
        if let Some(saved) = previous
            && (saved.host.as_str(), saved.port) != (existing.host.as_str(), existing.port)
        {
            host.say(&format!(
                "Factorio's own settings here say {}:{}; the saved server is {}:{}.",
                existing.host, existing.port, saved.host, saved.port
            ));
            let keep = ask(host, "Keep the saved server? [Y/n] ", "y");
            if !keep.to_lowercase().starts_with('n') {
                return saved.clone();
            }
        }
        host.say(&format!(
            "Found RCON settings in {} ({}:{}).",
            path.as_ref().unwrap().display(),
            existing.host,
            existing.port
        ));
        changes.insert(Slot::Rcon, Change::Value(existing.password.clone()));
        return existing;
    }
    if let (Some(path), Some(ini)) = (&path, &ini)
        && ask(
            host,
            "Turn on RCON in Factorio's settings for you? [Y/n] ",
            "y",
        )
        .to_lowercase()
        .starts_with('y')
    {
        while host.factorio_running() {
            ask(
                host,
                "Close Factorio completely first (it overwrites its settings when it exits), then press Enter.",
                "",
            );
        }
        let rcon = RconSettings {
            host: "127.0.0.1".into(),
            port: RCON_PORT.into(),
            password: Secret::new(uuid::Uuid::new_v4().to_string().replace('-', "")),
        };
        match enable_rcon_in_ini(path, ini, &rcon) {
            Ok(backup) => {
                host.say(&format!("Done (backup saved as {backup})."));
                changes.insert(Slot::Rcon, Change::Value(rcon.password.clone()));
                return rcon;
            }
            // Nothing was changed that the app relies on: the details are asked for below instead.
            Err(e) => host.say(&format!(
                "Couldn't turn RCON on in {}: {e}. Enter its details by hand instead.",
                path.display()
            )),
        }
    }
    let start = previous.cloned().unwrap_or(RconSettings {
        host: "127.0.0.1".into(),
        port: RCON_PORT.into(),
        password: Secret::default(),
    });
    host.say("\nEnter your RCON details (for a server: its --rcon-port and --rcon-password).");
    let h = ask(host, &format!("Host [{}]: ", start.host), &start.host);
    let port = number(&ask(
        host,
        &format!("Port [{}]: ", start.port),
        &start.port.to_string(),
    ));
    let port = match port {
        Some(p) if p.fract() == 0.0 && (1.0..=65535.0).contains(&p) => p as i64,
        _ => start.port,
    };
    let mut rcon = RconSettings {
        host: h,
        port,
        password: Secret::default(),
    };
    // The saved password is kept only for the same server.
    let probe = Config {
        rcon: Some(rcon.clone()),
        ..Default::default()
    };
    let endpoint = endpoint_of(&probe, Slot::Rcon).unwrap_or_default();
    loop {
        let (choice, now) = ask_key(
            host,
            env,
            "Password",
            previous_config,
            Slot::Rcon,
            &endpoint,
            false,
            changes,
        );
        if choice != KeyChoice::Remove {
            rcon.password = now.unwrap_or_default();
            return rcon;
        }
        changes.remove(&Slot::Rcon);
    }
}

/// Writes `rcon` into Factorio's config.ini: the original is kept first as `<config.ini>.ai-engineer-backup` (owner-only: it
/// holds the old password), then the new text replaces it whole, keeping the file's own mode. Returns the backup's path;
/// an error when either write failed (the ini is then as it was, or only the backup was added).
pub fn enable_rcon_in_ini(path: &Path, ini: &str, rcon: &RconSettings) -> Result<String, String> {
    let backup = format!("{}.ai-engineer-backup", path.display());
    crate::fsx::write_atomic(
        Path::new(&backup),
        ini.as_bytes(),
        crate::fsx::Mode::Private,
    )?;
    let text = write_rcon(
        ini,
        &format!("{}:{}", rcon.host, rcon.port),
        rcon.password.expose(),
    );
    crate::fsx::write_atomic(path, text.as_bytes(), crate::fsx::Mode::Keep)?;
    Ok(backup)
}
