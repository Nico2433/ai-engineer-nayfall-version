//! The catalog of a running app: reload, looks, and switching.
use super::*;

/// The profiles of the settings in use, and switching between them: `prepare` reads the key and builds the backend
/// (nothing is changed or saved), `commit` saves the choice in config.json (no secrets).
pub struct Profiles {
    pub config: RefCell<Config>,
    pub options: ConfigOptions,
    /// The cached detection (detect.rs): the providers and models found on this machine appear beside the saved
    /// profiles, and choosing one saves it as a profile. Without it only the saved ones are listed.
    pub found: Option<Rc<dyn crate::detect::DetectionSource>>,
    /// The profiles `choices` listed (what the game was shown), by name: made by the app from its own settings and detection, never
    /// from the game's text. A name the game was shown stays switchable for a while when a look at the machine no longer lists it,
    /// after the profile is checked again (`find_shown`).
    pub(super) shown: RefCell<HashMap<String, (Profile, u64)>>,
    /// The list `choices` last made, with the settings and the detection it was made from.
    pub(super) listed: RefCell<Option<Listed>>,
    /// Rounds of `choices` so far (the age of what `shown` holds).
    pub(super) round: std::cell::Cell<u64>,
    /// The exact profile each `prepare_sync` used, for the `commit_sync` of that backend: a switch is prepared and committed as
    /// one profile, even if the names move between the two.
    pub(super) pinned: RefCell<HashMap<String, Profile>>,
    /// Profiles a merge of the saved settings changed, until `reload_saved` reports them.
    pub(super) unreported: RefCell<Vec<String>>,
    /// The settings file as last taken (a digest: it may hold a key), so an unchanged one isn't read into settings again.
    pub(super) taken: RefCell<String>,
    /// The merge changed something (the active profile may have moved).
    pub(super) changed_active: std::cell::Cell<bool>,
}

type Listed = (Config, Rc<Detection>, Rc<Vec<Choice>>);

/// The most profiles remembered.
pub(super) const SHOWN_MAX: usize = 600;

/// What a backend is made from besides the settings, and what takes time.
struct LookedUp {
    key: Option<String>,
    cli: Option<FoundCli>,
}

fn look_up(p: &Profile, config: &Config, options: &ConfigOptions) -> Result<LookedUp, String> {
    let key = profile_key(config, p, options).map_err(|e| match e {
        // Nothing is asked in game or here: a key that's missing is set in setup.
        ConfigError::Credential { slot, message } => format!(
            "{} needs its key, and it isn't available. Set its key {}. ({message})",
            p.label(),
            crate::failure::Front::current().key_settings(slot)
        ),
        other => other.to_string(),
    })?;
    let cli = find_cli(p, options.cli_path.as_deref())?;
    Ok(LookedUp { key, cli })
}

impl Profiles {
    pub fn new(config: Config, options: ConfigOptions) -> Rc<Profiles> {
        Profiles::made(config, options, None)
    }

    pub fn with_detection(
        config: Config,
        options: ConfigOptions,
        found: Rc<dyn crate::detect::DetectionSource>,
    ) -> Rc<Profiles> {
        Profiles::made(config, options, Some(found))
    }

    fn made(
        config: Config,
        options: ConfigOptions,
        found: Option<Rc<dyn crate::detect::DetectionSource>>,
    ) -> Rc<Profiles> {
        Rc::new(Profiles {
            config: RefCell::new(config),
            options,
            found,
            shown: RefCell::new(HashMap::new()),
            listed: RefCell::new(None),
            round: std::cell::Cell::new(0),
            pinned: RefCell::new(HashMap::new()),
            unreported: RefCell::new(vec![]),
            taken: RefCell::new(String::new()),
            changed_active: std::cell::Cell::new(false),
        })
    }

    pub fn list(&self) -> Vec<Profile> {
        let saved = list_profiles(&self.config.borrow(), &self.options.env());
        if self.found.is_none() {
            return saved;
        }
        let names: HashSet<String> = saved.iter().map(|p| p.name().to_string()).collect();
        let mut out = saved;
        out.extend(
            self.choices()
                .iter()
                .filter(|c| !names.contains(c.profile.name()))
                .map(|c| c.profile.clone()),
        );
        out
    }

    /// Every model grouped by provider: the saved profiles and the detected ones not saved yet. (Asked twice a second while the
    /// app plays: made again only when the settings or the detection changed.)
    pub fn choices(&self) -> Rc<Vec<Choice>> {
        let found = match &self.found {
            Some(f) => {
                f.maybe_refresh();
                f.snapshot()
            }
            None => Rc::new(Detection::default()),
        };
        if let Some((config, seen, list)) = &*self.listed.borrow()
            && Rc::ptr_eq(seen, &found)
            && *config == *self.config.borrow()
        {
            return list.clone();
        }
        let config = self.config.borrow().clone();
        let list = Rc::new(choices_found(&config, &self.options.env(), &found));
        {
            let round = self.round.get() + 1;
            self.round.set(round);
            let mut shown = self.shown.borrow_mut();
            // The list just shown is always kept; room is made, if needed, from what only an earlier list had (the oldest first),
            // counting what is really new (a name already held is replaced, not added).
            let new = list
                .iter()
                .filter(|c| !shown.contains_key(c.profile.name()))
                .count();
            if shown.len() + new > SHOWN_MAX {
                let current: HashSet<&str> = list.iter().map(|c| c.profile.name()).collect();
                let pinned = self.pinned.borrow();
                let mut old: Vec<(u64, String)> = shown
                    .iter()
                    .filter(|(n, _)| !current.contains(n.as_str()) && !pinned.contains_key(*n))
                    .map(|(n, (_, seen))| (*seen, n.clone()))
                    .collect();
                old.sort();
                let over = (shown.len() + new).saturating_sub(SHOWN_MAX);
                for (_, name) in old.into_iter().take(over) {
                    shown.remove(&name);
                }
            }
            for c in list.iter() {
                shown.insert(c.profile.name().to_string(), (c.profile.clone(), round));
            }
        }
        *self.listed.borrow_mut() = Some((config, found, list.clone()));
        list
    }

    /// The detection in use (what the terminal's listing notes).
    pub fn detection(&self) -> Rc<Detection> {
        self.found
            .as_ref()
            .map(|f| f.snapshot())
            .unwrap_or_default()
    }

    /// The current name of the one detected profile an older name stood for (the readable base the app used before names were made by
    /// identity), when exactly one current profile does: a dropdown from before an update can still be answered. None when no
    /// profile or several have it, or when `old` is a current name itself.
    pub fn legacy_alias(&self, old: &str) -> Option<String> {
        let found = match &self.found {
            Some(f) => f.snapshot(),
            None => Rc::new(Detection::default()),
        };
        let (list, legacy) =
            choices_with_legacy(&self.config.borrow(), &self.options.env(), &found);
        let current: HashSet<&str> = list.iter().map(|c| c.profile.name()).collect();
        if current.contains(old) {
            return None;
        }
        let mut hits = legacy
            .iter()
            .filter(|(base, name)| base == old && current.contains(name.as_str()))
            .map(|(_, name)| name.clone());
        let first = hits.next()?;
        hits.next().is_none().then_some(first)
    }

    /// Whether the detection the catalog is made from has had its first look (before it, no name can be judged old or unknown).
    pub fn detection_ready(&self) -> bool {
        self.found.as_ref().is_none_or(|f| f.ready())
    }

    /// How many prepared switches are pinned (tests).
    pub fn pinned_len(&self) -> usize {
        self.pinned.borrow().len()
    }

    /// How many profiles the app remembers having listed (tests).
    pub fn shown_len(&self) -> usize {
        self.shown.borrow().len()
    }

    pub fn active(&self) -> String {
        active_name(&self.config.borrow())
    }

    pub fn find(&self, name: &str) -> Option<Profile> {
        self.list().into_iter().find(|p| p.name() == name.trim())
    }

    /// `find`, and failing that a profile the app listed earlier (what the game's dropdown held when the owner chose) that the
    /// latest look no longer lists. It is the app's own profile, checked again as if it were new: its address and settings
    /// (`check_profile`, `check_cli_profile`); the caller then reads its key afresh and, for a coding CLI, finds and vets the
    /// program again. Never a profile made from a name the game sent.
    pub fn find_shown(&self, name: &str) -> Option<Profile> {
        if let Some(p) = self.find(name) {
            return Some(p);
        }
        let p = self
            .shown
            .borrow()
            .get(name.trim())
            .map(|(p, _)| p.clone())?;
        let valid = match &p {
            Profile::Stored { profile, .. } => serde_json::to_value(profile)
                .map_err(|e| e.to_string())
                .and_then(|v| check_profile(&v))
                .is_ok(),
            Profile::Cli { profile, .. } => serde_json::to_value(profile)
                .map_err(|e| e.to_string())
                .and_then(|v| check_cli_profile(&v))
                .is_ok(),
            Profile::Claude { .. } => true,
        };
        valid.then_some(p)
    }

    /// Takes what is saved in config.json into memory: Save in Model & keys only writes the file, and what this holds would
    /// otherwise stay as it was at start and be written back over the owner's save. Everything but the credentials (which live
    /// in memory only; a server's key stays with its address) comes from the file, so a changed provider, active profile,
    /// model, server block, saved profile or coding CLI profile is taken. A file that can't be read (torn, empty) changes nothing.
    /// Called before every prepare, commit and reload; what it changed is reported by the next `reload_saved`.
    pub fn merge_saved(&self) {
        let now = (self.options.config_file(false).ok())
            .and_then(|f| std::fs::read(f).ok())
            .map(|text| crate::wire::digest16(&[&String::from_utf8_lossy(&text)]));
        if now.as_ref() == Some(&*self.taken.borrow()) {
            return;
        }
        *self.taken.borrow_mut() = now.unwrap_or_default();
        let mut next = match load_config(&ConfigOptions {
            read_only: true,
            slots: Some(vec![]),
            ..self.options.clone()
        }) {
            Ok(Some(next)) => next,
            Ok(None) => return,
            Err(e) => {
                return self
                    .options
                    .warn(&format!("{e}. The app goes on with the settings it has."));
            }
        };
        let mut config = self.config.borrow_mut();
        // A key held in memory (set in this process, not in the store) stays only while its slot's credential is the one in the file.
        let same = |slot: Slot| {
            next.credentials.as_ref().and_then(|c| c.get(&slot))
                == config.credentials.as_ref().and_then(|c| c.get(&slot))
        };
        if same(Slot::Anthropic) {
            next.api_key = config.api_key.clone();
        }
        if same(Slot::Local) {
            keep_key(&mut next.local, &config.local);
        }
        if same(Slot::Openai) {
            keep_key(&mut next.openai, &config.openai);
        }
        // The game's address is the file's (a later commit writes it back); the password stays only for the same host and port.
        match (next.rcon.as_mut(), config.rcon.as_ref()) {
            (Some(n), Some(h)) if n.host == h.host && n.port == h.port && same(Slot::Rcon) => {
                n.password = h.password.clone();
            }
            (None, _) => next.rcon = config.rcon.clone(),
            _ => {}
        }
        if next == *config {
            return;
        }
        let env = self.options.env();
        let (before, after) = (list_profiles(&config, &env), list_profiles(&next, &env));
        // (A replaced key is a change too: the profiles that are called with it, which read the same otherwise.)
        let changed = after
            .iter()
            .filter(|p| {
                before.iter().find(|b| b.name() == p.name()) != Some(*p)
                    || key_slot(&next, p).is_some_and(|slot| !same(slot))
            })
            .map(|p| p.name().to_string());
        self.unreported.borrow_mut().extend(changed);
        *config = next;
        if let Some(found) = &self.found {
            found.follow(&config);
        }
        self.changed_active.set(true);
    }

    /// The saved settings, taken (`merge_saved`), and what changed since this was last asked: None when nothing.
    pub fn reload_saved(&self) -> Option<SavedChange> {
        self.merge_saved();
        let mut changed: Vec<String> = std::mem::take(&mut *self.unreported.borrow_mut());
        changed.sort();
        changed.dedup();
        let moved = self.changed_active.replace(false);
        (moved || !changed.is_empty()).then(|| SavedChange {
            active: active_name(&self.config.borrow()),
            changed,
            manner: self.config.borrow().manner.clone(),
        })
    }

    /// The active profile's backend (at start).
    pub fn current(&self) -> Result<Ready, String> {
        self.prepare_sync(&self.active())
    }

    /// Reads the profile's key and builds its backend. An error is a message for the owner.
    pub fn prepare_sync(&self, name: &str) -> Result<Ready, String> {
        let (p, config) = self.wanted(name)?;
        let looked = look_up(&p, &config, &self.options)?;
        self.built(p, &config, looked)
    }

    /// `prepare_sync` where other work goes on meanwhile: the credential store and the coding CLI are asked on another thread.
    pub async fn prepare(&self, name: &str) -> Result<Ready, String> {
        let (p, config) = self.wanted(name)?;
        let (its, options) = ((p.clone(), config.clone()), self.options.clone());
        let looked = tokio::task::spawn_blocking(move || look_up(&its.0, &its.1, &options))
            .await
            .map_err(|e| e.to_string())??;
        self.built(p, &config, looked)
    }

    /// The profile called `name` and the settings it is made from.
    fn wanted(&self, name: &str) -> Result<(Profile, Config), String> {
        self.merge_saved();
        let p = self.find_shown(name).ok_or_else(|| {
            format!(
                "There's no model called \"{name}\". Choose one of: {}.",
                self.list()
                    .iter()
                    .map(|x| x.name().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        // A new switch supersedes any earlier one that was prepared and never committed (it failed, was cancelled, or lost its round).
        self.pinned.borrow_mut().clear();
        Ok((p, self.config.borrow().clone()))
    }

    fn built(&self, p: Profile, config: &Config, looked: LookedUp) -> Result<Ready, String> {
        let backend = build_backend(&p, looked.key.as_deref(), config, looked.cli)?;
        // Pinned only now that the backend exists: the commit of this backend is of exactly this profile. Nothing is pinned by a
        // failed prepare, and the pin is released by the commit (or by the next switch's prepare).
        self.pinned.borrow_mut().insert(p.name().to_string(), p);
        Ok(backend)
    }

    /// Saves `backend` as the active profile (config.json, without secrets). On failure nothing changes.
    pub fn commit_sync(&self, backend: &Ready) -> Result<(), String> {
        // (Never written over a Save made since the last look: it is taken first.)
        self.merge_saved();
        let pinned = self.pinned.borrow_mut().remove(&backend.name);
        let p = pinned
            .or_else(|| self.find_shown(&backend.name))
            .ok_or_else(|| format!("There's no model called \"{}\".", backend.name))?;
        // The name may mean another profile by now (a saved one took it): this one is saved under a new name, not swapped for that.
        let p = {
            let config = self.config.borrow();
            let saved = list_profiles(&config, &self.options.env());
            match saved.iter().find(|s| s.name() == p.name()) {
                Some(there) if there.identity() != p.identity() => {
                    let mut taken: HashSet<String> =
                        saved.iter().map(|s| s.name().to_string()).collect();
                    let name = unique_name(&format!("{}-pinned", p.name()), &mut taken);
                    p.renamed(name)
                }
                _ => p,
            }
        };
        let mut next = self.config.borrow().clone();
        activate(&mut next, &p, backend.key.as_deref());
        save_config(
            &mut next,
            &SaveOptions {
                config: self.options.clone(),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        if let Some(found) = &self.found {
            found.follow(&next);
        }
        *self.config.borrow_mut() = next;
        Ok(())
    }
}

/// The runner's switcher over `Profiles`; `after` runs once the agent uses the new backend (a local model's warm-up).
#[allow(clippy::type_complexity)]
pub struct ProfileSwitch {
    pub profiles: Rc<Profiles>,
    pub settings_path: String,
    pub after: Box<dyn Fn(&Ready, &Rc<crate::agent::Agent>)>,
    pub seen: RefCell<HashSet<String>>,
}

#[async_trait(?Send)]
impl ProfileSwitcher for ProfileSwitch {
    async fn prepare(&self, name: &str) -> Result<Ready, String> {
        self.profiles.prepare(name).await
    }
    async fn commit(&self, backend: &Ready) -> Result<(), String> {
        self.profiles.commit_sync(backend)
    }
    fn switched(&self, backend: &Ready, agent: &Rc<crate::agent::Agent>) {
        (self.after)(backend, agent);
    }
    fn settings_path(&self) -> Option<String> {
        Some(self.settings_path.clone())
    }
    fn catalog(&self) -> Option<Vec<CatalogEntry>> {
        Some(self.profiles.choices().iter().map(public_choice).collect())
    }
    fn active(&self) -> Option<String> {
        Some(self.profiles.active())
    }
    fn alias(&self, old: &str) -> Option<String> {
        self.profiles.legacy_alias(old)
    }
    fn detection_ready(&self) -> bool {
        self.profiles.detection_ready()
    }
    fn reload(&self) -> Option<SavedChange> {
        self.profiles.reload_saved()
    }
}
