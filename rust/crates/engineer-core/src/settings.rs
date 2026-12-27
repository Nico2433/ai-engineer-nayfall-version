//! The settings both front ends change (console subcommands now, the desktop window later): behaviour (humor, effort,
//! cheats and think per model) in config.json, and the app's own (start with the OS, update policy) in
//! `app-settings.json` beside it. Each change is a pure function on the settings; saving is the caller's.
use crate::catalog::{Profile, list_profiles};
use crate::config::*;
use crate::credentials::Env;
use crate::effort::{self, Level};
use crate::instance::{Claim, claim_instance_with};
use crate::openai::runs_without_reasoning;
use crate::profiles::{active_name, legacy_block, materialize, same_model};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A setting that belongs to one model.
#[derive(Clone, Debug, PartialEq)]
pub enum Flag {
    Cheats(bool),
    /// Whether a local or OpenAI-compatible server's model reasons (servers that only toggle it).
    Think(bool),
    /// The model's reasoning effort: one of the levels it takes, or "default" (nothing is sent).
    Effort(String),
}

/// 0 (all business) to 3 (constant banter).
pub fn set_humor(config: &mut Config, level: i64) -> Result<(), String> {
    if !(0..=3).contains(&level) {
        return Err("Humor is a number from 0 (all business) to 3 (constant banter).".into());
    }
    config.manner.humor = Some(level);
    Ok(())
}

/// What can be chosen for one model's effort, and what is in use: the window and the console show it, `effort::decide` says
/// what is sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffortChoice {
    /// The levels it takes, in its backend's order. Empty: there is nothing to choose.
    pub levels: Vec<Level>,
    /// The level it runs at when none is sent, where the backend says.
    pub default: Option<String>,
    /// The saved level; None: the default.
    pub own: Option<String>,
    /// Why there is nothing to choose, or why the saved level isn't sent.
    pub line: Option<String>,
}

/// Where a model's levels are filed (`effort::publish`), and its name there; None: a server's model.
fn listed_as(profile: &Profile) -> Option<(&'static str, &str)> {
    match profile {
        Profile::Claude { model, .. } => Some((effort::CLAUDE_API, model_info(model).id)),
        Profile::Cli { profile, .. } => Some((
            profile.backend.as_str(),
            profile.model.as_deref().unwrap_or(""),
        )),
        Profile::Stored { .. } => None,
    }
}

pub fn effort_choice(profile: &Profile) -> EffortChoice {
    let own = match profile {
        Profile::Claude { effort, .. } => effort.clone(),
        Profile::Cli { profile, .. } => profile.level().map(String::from),
        Profile::Stored { profile, .. } => profile.effort.clone(),
    };
    if let Some((backend, model)) = listed_as(profile) {
        let listed = effort::levels(backend, model).unwrap_or_default();
        return EffortChoice {
            levels: listed.levels,
            default: listed.default,
            line: effort::decide(backend, model, own.as_deref()).line,
            own,
        };
    }
    let Profile::Stored { profile, .. } = profile else {
        return EffortChoice::default();
    };
    // (A local server's model only toggles reasoning: `think`.)
    if profile.backend != Backend::Openai {
        return EffortChoice::default();
    }
    if runs_without_reasoning(&profile.url, &profile.model) {
        return EffortChoice {
            line: Some("No effort to choose: its tools run without reasoning here.".into()),
            ..Default::default()
        };
    }
    EffortChoice {
        levels: EFFORTS
            .iter()
            .map(|e| Level {
                id: e.to_string(),
                hint: None,
            })
            .collect(),
        default: None,
        own,
        line: None,
    }
}

/// The effort of the model in use (`settings effort`).
pub fn set_effort(config: &mut Config, env: &Env, value: &str) -> Result<String, String> {
    let active = active_name(config);
    set_profile_flag(config, env, &active, Flag::Effort(value.into()))
}

/// Sets `flag` on the model called `profile`, wherever that model keeps it (the Claude map, a stored profile and the block
/// in use, a coding CLI's profile). Errors say what can't be set on that kind of model.
pub fn set_profile_flag(
    config: &mut Config,
    env: &Env,
    profile: &str,
    flag: Flag,
) -> Result<String, String> {
    let found = list_profiles(config, env)
        .into_iter()
        .find(|p| p.name() == profile)
        .ok_or_else(|| {
            format!(
                "There's no model called \"{profile}\". Choose one of: {}.",
                list_profiles(config, env)
                    .iter()
                    .map(|p| p.name().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
    if let Flag::Effort(e) = &flag
        && e != "default"
    {
        let choice = effort_choice(&found);
        let listed: Vec<&str> = choice.levels.iter().map(|l| l.id.as_str()).collect();
        // (Not listed yet: the words every release takes.)
        let takes = if listed.is_empty() {
            choice.line.is_none() && is_effort(e)
        } else {
            listed.contains(&e.as_str())
        };
        if !takes {
            return Err(match (listed.is_empty(), choice.line) {
                (true, Some(line)) => line,
                (true, None) => "Effort is low, medium, high or default.".into(),
                _ => format!("\"{profile}\" takes: {}, or default.", listed.join(", ")),
            });
        }
    }
    let level = |e: &str| (e != "default").then(|| e.to_string());
    match (found, flag) {
        (Profile::Claude { name, .. }, Flag::Cheats(on)) => {
            config
                .profile_cheats
                .get_or_insert_with(Default::default)
                .insert(name, on);
        }
        (Profile::Claude { name, .. }, Flag::Effort(e)) => {
            let by_name = config.profile_effort.get_or_insert_with(Default::default);
            match level(&e) {
                Some(e) => by_name.insert(name, e),
                None => by_name.shift_remove(&name),
            };
        }
        (Profile::Claude { .. }, Flag::Think(_)) => {
            return Err("A Claude model has no think switch.".into());
        }
        (Profile::Cli { profile, .. }, Flag::Cheats(on)) => {
            let p = config
                .cli_profiles
                .iter_mut()
                .flatten()
                .find(|p| p.name == profile.name)
                .ok_or("That coding CLI profile isn't saved yet: choose it first.")?;
            p.cheats = Some(on);
        }
        (Profile::Cli { profile, .. }, Flag::Effort(e)) => {
            let p = config
                .cli_profiles
                .iter_mut()
                .flatten()
                .find(|p| p.name == profile.name)
                .ok_or("That coding CLI profile isn't saved yet: choose it first.")?;
            p.set_level(level(&e).as_deref());
            // (What was kept by name from before it was saved is its own now.)
            if let Some(by_name) = config.profile_effort.as_mut() {
                by_name.shift_remove(&p.name);
            }
        }
        (Profile::Cli { .. }, Flag::Think(_)) => {
            return Err("A coding CLI has no think switch (its effort is `effort`).".into());
        }
        (Profile::Stored { profile, .. }, flag) => {
            if matches!(flag, Flag::Effort(_)) && profile.backend != Backend::Openai {
                return Err("Local servers only toggle reasoning (`think`); effort is for OpenAI-compatible servers.".into());
            }
            materialize(config);
            let backend = profile.backend;
            let at = config
                .profiles
                .iter()
                .flatten()
                .position(|p| p.name == profile.name)
                .ok_or("That model isn't saved yet: choose it first.")?;
            let in_use = legacy_block(config, backend)
                .is_some_and(|b| same_model(&config.profiles.as_ref().unwrap()[at], &b));
            {
                let p = &mut config.profiles.as_mut().unwrap()[at];
                match &flag {
                    Flag::Cheats(on) => p.cheats = Some(*on),
                    Flag::Think(on) => p.think = *on,
                    Flag::Effort(e) => p.effort = level(e),
                }
            }
            // The settings in use win over their stored copy: the block changes too.
            if in_use {
                let block = if backend == Backend::Local {
                    config.local.as_mut()
                } else {
                    config.openai.as_mut()
                };
                if let Some(b) = block {
                    match flag {
                        Flag::Cheats(on) => b.cheats = Some(on),
                        Flag::Think(on) => b.think = Some(on),
                        Flag::Effort(e) => b.effort = level(&e),
                    }
                }
            }
        }
    }
    Ok(format!("{profile}: saved."))
}

/// What `settings show` prints: no secret, no address.
pub fn behaviour_lines(config: &Config, env: &Env) -> Vec<String> {
    let humor = config.manner.level();
    let mut lines = vec![format!(
        "humor: {humor} ({})",
        HUMOR_LABELS[humor].split(':').next().unwrap_or("")
    )];
    let onoff = |b: Option<bool>| if b == Some(true) { "on" } else { "off" };
    for p in list_profiles(config, env) {
        let effort = effort_choice(&p)
            .own
            .map(|e| format!(", effort {e}"))
            .unwrap_or_default();
        let detail = match &p {
            Profile::Claude { cheats, .. } => format!("cheats {}{effort}", onoff(*cheats)),
            Profile::Stored { profile, .. } => format!(
                "cheats {}, think {}{effort}",
                onoff(profile.cheats),
                if profile.think { "on" } else { "off" }
            ),
            Profile::Cli { profile, .. } => format!("cheats {}{effort}", onoff(profile.cheats)),
        };
        lines.push(format!("{}: {detail}", p.name()));
    }
    lines
}

// ---------------------------------------------------------------------------------------------------------------------
// The app's own settings

/// How updates are handled: installed on their own, announced, or not looked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdatePolicy {
    Auto,
    #[default]
    Notify,
    Off,
}

impl UpdatePolicy {
    pub fn parse(s: &str) -> Option<UpdatePolicy> {
        match s.to_lowercase().as_str() {
            "auto" | "automatic" => Some(UpdatePolicy::Auto),
            "notify" | "tell" => Some(UpdatePolicy::Notify),
            "off" | "never" => Some(UpdatePolicy::Off),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            UpdatePolicy::Auto => "auto",
            UpdatePolicy::Notify => "notify",
            UpdatePolicy::Off => "off",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub updates: UpdatePolicy,
    /// What another version keeps here.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

pub fn app_settings_path(options: &ConfigOptions) -> Result<PathBuf, String> {
    Ok(options.dir(false)?.join("app-settings.json"))
}

/// The app's settings (the defaults when there's no file; one that can't be read is set aside, and said).
pub fn load_app_settings(options: &ConfigOptions) -> AppSettings {
    let read = app_settings_path(options)
        .and_then(|path| crate::fsx::read_or_set_aside(&path, |t| serde_json::from_str(t).ok()));
    let (settings, said) = read.unwrap_or_else(|e| (None, Some(e)));
    if let Some(said) = said {
        options.warn(&format!("{said}. The app's own settings (updates, start with the computer) are the usual ones until you set them again."));
    }
    settings.unwrap_or_default()
}

pub fn save_app_settings(options: &ConfigOptions, settings: &AppSettings) -> Result<(), String> {
    let path = app_settings_path(options)?;
    options.dir(true)?;
    crate::fsx::read_kept(&path)?;
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())? + "\n";
    crate::fsx::write_atomic(&path, text.as_bytes(), crate::fsx::Mode::Private)
}

// ---------------------------------------------------------------------------------------------------------------------
// Start with the OS: our own XDG autostart entry on Linux, the Run key on Windows. Never both this and a systemd user
// service (the app would start twice).

pub const AUTOSTART_NAME: &str = "ai-engineer";

/// Where this user's configuration lives (`XDG_CONFIG_HOME`, else `~/.config`), for Linux's autostart and service files.
pub fn xdg_config_home(home: &Path, xdg: Option<&str>) -> PathBuf {
    crate::paths::xdg_home(home, xdg, ".config")
}

/// What a path with `%` is started through: unlike `env`, `nice` takes no path with `=` in it for a variable.
const THROUGH: &str = "nice -n 0 ";

/// Exec quoting per the Desktop Entry spec: double quotes, with \\ \" \` \$ escaped. A path with `%` (a field code) has it
/// doubled and is started through `THROUGH`: GLib and systemd look for the program by its name as written, before they undo
/// `%%`, and would find none. Any other path is as it always was.
pub fn exec_quote(exe: &Path) -> String {
    let inner: String = exe
        .to_string_lossy()
        .chars()
        .flat_map(|c| {
            let before = match c {
                '\\' | '"' | '`' | '$' => Some('\\'),
                '%' => Some('%'),
                _ => None,
            };
            before.into_iter().chain([c])
        })
        .collect();
    let through = if inner.contains('%') { THROUGH } else { "" };
    format!("{through}\"{inner}\"")
}

fn desktop_entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=AI Engineer\nComment=Your Factorio AI engineer\nIcon=ai-engineer\nExec={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exec_quote(exe)
    )
}

/// The systemd user service that would start the app too, if one exists.
pub fn systemd_service_path(config_home: &Path) -> PathBuf {
    config_home
        .join("systemd")
        .join("user")
        .join("ai-engineer.service")
}

#[derive(Debug, PartialEq)]
pub enum Autostart {
    Enabled,
    Disabled,
}

/// Linux: the autostart entry in `config_home/autostart`. Refuses when the systemd user service exists.
pub fn linux_autostart_set(config_home: &Path, exe: &Path, on: bool) -> Result<Autostart, String> {
    let file = config_home
        .join("autostart")
        .join(format!("{AUTOSTART_NAME}.desktop"));
    if !on {
        match std::fs::remove_file(&file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Couldn't remove {}: {e}", file.display())),
        }
        return Ok(Autostart::Disabled);
    }
    let service = systemd_service_path(config_home);
    if service.exists() {
        return Err(format!(
            "A systemd user service for the app exists ({}): it already starts the app at login, and a second start would run two copies. Not added.",
            service.display()
        ));
    }
    if !exe.is_absolute() {
        return Err("The app's own path isn't known; can't add it to the login start.".into());
    }
    let folder = file.parent().ok_or("The autostart file has no folder.")?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    crate::fsx::write_atomic(
        &file,
        desktop_entry(exe).as_bytes(),
        crate::fsx::Mode::Public,
    )
    .map_err(|e| format!("Couldn't write {}: {e}", file.display()))?;
    Ok(Autostart::Enabled)
}

/// The program a login entry of ours starts.
fn entry_program(entry: &str) -> Option<PathBuf> {
    let quoted = (entry.lines()).find_map(|l| {
        let line = l.strip_prefix("Exec=")?;
        // (`env`: what an earlier build wrote.)
        let line = [THROUGH, "env "]
            .iter()
            .find_map(|p| line.strip_prefix(p))
            .unwrap_or(line);
        line.strip_prefix('"')?.strip_suffix('"')
    })?;
    let mut chars = quoted.chars();
    let mut program = String::new();
    while let Some(c) = chars.next() {
        // (What `exec_quote` wrote: `\x` is x, `%%` is %.)
        program.push(match c {
            '\\' => chars.next()?,
            '%' => chars.next()?,
            c => c,
        });
    }
    Some(program.into())
}

/// Whether a login start naming `named` should name `exe` instead: that file is gone, or it is an older release (an
/// update saves the new one under its own name). An older copy run by hand doesn't take it back.
fn outdated(named: &Path, exe: &Path) -> bool {
    use crate::updater_appimage::release_version;
    named != exe
        && (!named.exists()
            || matches!((release_version(named), release_version(exe)), (Some(a), Some(b)) if a < b))
}

/// Points an outdated login entry at `exe`; true when it was rewritten. No entry: none is made.
pub fn renew_autostart(config_home: &Path, exe: &Path) -> bool {
    let file = config_home
        .join("autostart")
        .join(format!("{AUTOSTART_NAME}.desktop"));
    std::fs::read_to_string(file)
        .ok()
        .and_then(|t| entry_program(&t))
        .is_some_and(|named| outdated(&named, exe))
        && linux_autostart_set(config_home, exe, true).is_ok()
}

/// At a start of the app: the login start follows the version that is running.
pub fn renew_start_with_os(options: &ConfigOptions) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    #[cfg(target_os = "linux")]
    {
        let exe = crate::updater_appimage::launched_from().unwrap_or(exe);
        if let Ok(home) = os_config_home(options) {
            renew_autostart(&home, &exe);
        }
    }
    #[cfg(windows)]
    {
        let _ = options;
        if windows_run_key::named().is_some_and(|named| outdated(&named, &exe)) {
            let _ = windows_run_key::set(&exe, true);
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (options, exe);
    }
}

pub fn linux_autostart_state(config_home: &Path) -> Autostart {
    if config_home
        .join("autostart")
        .join(format!("{AUTOSTART_NAME}.desktop"))
        .exists()
    {
        Autostart::Enabled
    } else {
        Autostart::Disabled
    }
}

/// This user's configuration folder: under `options.os_home` when a test names one, else the real one.
#[cfg(target_os = "linux")]
fn os_config_home(options: &ConfigOptions) -> Result<PathBuf, String> {
    match &options.os_home {
        Some(h) => Ok(h.join(".config")),
        None => Ok(xdg_config_home(
            &crate::paths::home_dir()?,
            crate::paths::process_var("XDG_CONFIG_HOME")
                .and_then(|v| v.into_string().ok())
                .as_deref(),
        )),
    }
}

/// Start with the OS for this machine: the XDG entry, or the registry's Run key. Not supported elsewhere.
pub fn set_start_with_os(options: &ConfigOptions, on: bool) -> Result<Autostart, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    {
        // (Inside an AppImage the program's own path is a temporary mount: start the AppImage file.)
        let exe = crate::updater_appimage::launched_from().unwrap_or(exe);
        let r = linux_autostart_set(&os_config_home(options)?, &exe, on);
        // The launcher and icons the taskbar needs, unless the owner removed them (best effort).
        if on
            && r.is_ok()
            && let Ok(app) = crate::integration::desktop_program()
        {
            crate::integration::ensure(options, &app);
        }
        r
    }
    #[cfg(windows)]
    {
        let _ = options;
        windows_run_key::set(&exe, on)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (options, on, exe);
        Err("Start with the OS isn't supported on this system.".into())
    }
}

pub fn start_with_os_state(options: &ConfigOptions) -> Autostart {
    #[cfg(target_os = "linux")]
    {
        match os_config_home(options) {
            Ok(home) => linux_autostart_state(&home),
            Err(_) => Autostart::Disabled,
        }
    }
    #[cfg(windows)]
    {
        let _ = options;
        windows_run_key::state()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = options;
        Autostart::Disabled
    }
}

/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value "AI Engineer": this user's, no administrator needed.
#[cfg(windows)]
mod windows_run_key {
    use super::Autostart;
    use std::path::Path;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::core::{PCWSTR, w};

    const NAME: PCWSTR = w!("AI Engineer");
    const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

    fn open(access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Result<HKEY, String> {
        let mut key = HKEY::default();
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                KEY,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                access,
                None,
                &mut key,
                None,
            )
        }
        .ok()
        .map_err(|e| e.to_string())?;
        Ok(key)
    }

    pub fn set(exe: &Path, on: bool) -> Result<Autostart, String> {
        let key = open(KEY_SET_VALUE)?;
        let result = if on {
            // A quoted path (spaces in "Program Files"), as a null-terminated UTF-16 string.
            let value: Vec<u16> = format!("\"{}\"", exe.display())
                .encode_utf16()
                .chain([0])
                .collect();
            let bytes =
                unsafe { std::slice::from_raw_parts(value.as_ptr() as *const u8, value.len() * 2) };
            unsafe { RegSetValueExW(key, NAME, None, REG_SZ, Some(bytes)) }
                .ok()
                .map(|_| Autostart::Enabled)
                .map_err(|e| e.to_string())
        } else {
            let r = unsafe { RegDeleteValueW(key, NAME) };
            if r == ERROR_FILE_NOT_FOUND || r.is_ok() {
                Ok(Autostart::Disabled)
            } else {
                Err(windows::core::Error::from(r).to_string())
            }
        };
        unsafe {
            let _ = RegCloseKey(key);
        }
        result
    }

    /// The program the Run value starts, if there is one.
    pub fn named() -> Option<std::path::PathBuf> {
        let key = open(KEY_QUERY_VALUE).ok()?;
        let mut text = [0u16; 1024];
        let mut bytes = std::mem::size_of_val(&text) as u32;
        let read = unsafe {
            RegQueryValueExW(
                key,
                NAME,
                None,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        unsafe {
            let _ = RegCloseKey(key);
        }
        read.ok().ok()?;
        let value = String::from_utf16_lossy(&text[..bytes as usize / 2]);
        let quoted = value.trim_end_matches('\0').strip_prefix('"')?;
        Some(quoted.strip_suffix('"')?.into())
    }

    pub fn state() -> Autostart {
        let Ok(key) = open(KEY_QUERY_VALUE) else {
            return Autostart::Disabled;
        };
        let found = unsafe { RegQueryValueExW(key, NAME, None, None, None, None) }.is_ok();
        unsafe {
            let _ = RegCloseKey(key);
        }
        if found {
            Autostart::Enabled
        } else {
            Autostart::Disabled
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// `stop`: the token a second copy of the app needs to ask the running one to stop (a file only this user can read)

pub fn stop_token_path(options: &ConfigOptions) -> Result<PathBuf, String> {
    Ok(options.dir(false)?.join("stop-token"))
}

/// Claims to be the one copy of the app on this computer, with a new token that a later `ai-engineer stop` (or a second start of
/// the window) must show. The token is kept only by the copy that holds the claim, where only this user can read it: a
/// second start that finds the app running leaves the running one's token alone.
pub fn claim_app(options: &ConfigOptions, port: u16) -> Claim {
    let token = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let claim = claim_instance_with(port, Some(token.clone()));
    if matches!(claim, Claim::Held(_))
        && let (Ok(dir), Ok(path)) = (options.dir(true), stop_token_path(options))
        && crate::fsx::create_private_dir(&dir).is_ok()
    {
        // (Without the file this copy only can't be asked: `stop` then says to close it by hand.)
        let _ = crate::fsx::write_private(&path, &token);
    }
    claim
}

pub fn read_stop_token(options: &ConfigOptions) -> Option<String> {
    std::fs::read_to_string(stop_token_path(options).ok()?)
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}
