//! One hosted engineer: its parts, its model file and its session key.
use super::*;

/// Receives what an engineer says it is doing.
pub type StatusFn = Rc<dyn Fn(&str)>;

/// Starts a new agent's warm-up task (None: nothing to warm).
pub type WarmFn = Rc<dyn Fn(&Rc<Agent>) -> Option<tokio::task::JoinHandle<()>>>;

/// The names the game was shown, with the pairing and the save they were shown under.
pub(super) type Offered = (i64, Option<String>, Vec<String>);

/// The app's models as the supervisor uses them: the default backend (what an engineer without a model of its own runs on, and
/// the one the settings keep), and a backend made for any listed model, behind its endpoint's inference queue. Each engineer
/// switches by itself; only a change of the default is committed (saved).
pub struct SharedSwitcher {
    pub(super) inner: Rc<dyn ProfileSwitcher>,
    pub(super) queues: Rc<QueueSet>,
    /// The default backend in use (as prepared, not behind a queue): what an engineer made now starts with.
    pub(super) current: RefCell<Backend>,
    /// Backends prepared and not committed yet, as the profiles made them (a commit saves exactly what was prepared).
    pub(super) prepared: RefCell<std::collections::HashMap<String, Backend>>,
}

impl SharedSwitcher {
    pub fn new(
        inner: Rc<dyn ProfileSwitcher>,
        queues: Rc<QueueSet>,
        current: Backend,
    ) -> Rc<SharedSwitcher> {
        Rc::new(SharedSwitcher {
            inner,
            queues,
            current: RefCell::new(current),
            prepared: RefCell::new(Default::default()),
        })
    }

    /// The default backend, behind its endpoint's queue.
    pub fn current(&self) -> Backend {
        self.queues.gate(&self.current.borrow())
    }

    /// The default's backend made again from the settings as they are now (nothing is saved: they came from the file).
    pub async fn remake_current(&self) -> Result<Backend, String> {
        let name = self.default_name();
        let backend = self.prepare(&name).await?;
        let raw = self.prepared.borrow_mut().remove(&name);
        if let Some(raw) = raw {
            *self.current.borrow_mut() = raw;
        }
        Ok(backend)
    }

    /// The owner's humor and effort as saved now, for the engineers made from here on; whether they changed.
    pub(super) fn take_manner(&self, manner: &Manner) -> bool {
        let held = &mut self.current.borrow_mut().settings.manner;
        let changed = held != manner;
        *held = manner.clone();
        changed
    }

    /// The name of the default model.
    pub fn default_name(&self) -> String {
        self.current.borrow().name.clone()
    }
}

#[async_trait(?Send)]
impl ProfileSwitcher for SharedSwitcher {
    async fn prepare(&self, name: &str) -> Result<Backend, String> {
        let raw = self.inner.prepare(name).await?;
        self.prepared
            .borrow_mut()
            .insert(raw.name.clone(), raw.clone());
        Ok(self.queues.gate(&raw))
    }

    /// Saves `backend` as the default (config.json) and makes it the one new engineers start with.
    async fn commit(&self, backend: &Backend) -> Result<(), String> {
        let raw = self
            .prepared
            .borrow_mut()
            .remove(&backend.name)
            .unwrap_or_else(|| backend.clone());
        self.inner.commit(&raw).await?;
        *self.current.borrow_mut() = raw;
        Ok(())
    }

    fn switched(&self, backend: &Backend, agent: &Rc<Agent>) {
        self.inner.switched(backend, agent);
    }
    fn settings_path(&self) -> Option<String> {
        self.inner.settings_path()
    }
    fn catalog(&self) -> Option<Vec<CatalogEntry>> {
        self.inner.catalog()
    }
    fn active(&self) -> Option<String> {
        self.inner.active()
    }
    fn alias(&self, old: &str) -> Option<String> {
        self.inner.alias(old)
    }
    fn detection_ready(&self) -> bool {
        self.inner.detection_ready()
    }
    fn reload(&self) -> Option<engineer_core::catalog::SavedChange> {
        self.inner.reload()
    }
}

/// What the supervisor needs besides the bridge: where conversations live, the tools, how to report.
pub struct Env {
    pub conversations: PathBuf,
    /// The save's session id (the mod's `storage.session`).
    pub session: String,
    pub catalog: Catalog,
    pub log: Log,
    /// What an engineer says it's doing (`#n` prefixed when it has siblings).
    pub on_status: Option<StatusFn>,
    /// What every engineer is doing (called when anything in it changes; an empty list when none are hosted).
    pub on_engineers: Option<Rc<dyn Fn(Vec<crate::events::EngineerRow>)>>,
    /// Called with every new agent (a local model gets loaded and its prompt cached).
    /// A warm-up task for a new agent (a local model gets loaded and its prompt cached), owned by its host: cancelled when the
    /// engineer goes, so a request it holds in the inference queue goes with it.
    pub warm: Option<WarmFn>,
    /// The settings file's path, for the context warning.
    pub settings_path: String,
}

/// One engineer of the owner: its scope in the game and its own conversation.
pub struct Host {
    pub id: i64,
    /// Its number and name as the roster last said (`/ai name` changes them), shared with its log prefix.
    pub(super) ident: Rc<RefCell<(i64, String)>>,
    pub game: Rc<dyn EngineerGame>,
    pub agent: Rc<Agent>,
    pub runner: Rc<Runner>,
    pub(super) key: String,
    pub(super) warm: RefCell<Option<tokio::task::JoinHandle<()>>>,
    /// What it last said it was doing.
    pub(super) doing: Rc<RefCell<String>>,
    /// The profile it runs on: its own choice, or the app's default it follows.
    pub model: RefCell<String>,
    /// Whether it follows the app's default (it has no choice of its own).
    pub(super) follows: Cell<bool>,
    /// A switch asked for and not done yet (it is made between two turns).
    pub(super) switch: RefCell<Option<HostSwitch>>,
    /// The id of the model request taken from the game, and since when one waits for the first look at the machine.
    pub(super) taken: Cell<Option<i64>>,
    pub(super) deferred: Cell<Option<std::time::Instant>>,
    /// What the mod was last refused when told its model (said once).
    pub(super) model_error: RefCell<String>,
    /// The model it chose that can't be made now (nothing else is run in its place: it stays on hold until it is given another).
    pub(super) missing: RefCell<Option<String>>,
}

/// A model switch of one engineer.
#[derive(Clone, Debug, PartialEq)]
pub struct HostSwitch {
    pub name: String,
    /// Its own choice (kept in its saved state, whatever the default becomes), else it follows the app's default.
    pub own: bool,
    /// The game's request (its id) it answers: acknowledged only when the switch is done (or refused), so the mod keeps it, and a
    /// reconnect takes it up again.
    pub request: Option<i64>,
    /// The same model with other settings (its context, thinking): made again though it is already the one it runs.
    pub refresh: bool,
}

/// Which engineers a console command means: one by id or by its number (#n), or all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    Id(i64),
    Number(i64),
    All,
}

impl Who {
    /// `12`, `#2` or `all`.
    pub fn parse(text: &str) -> Option<Who> {
        let t = text.trim();
        if t.eq_ignore_ascii_case("all") {
            return Some(Who::All);
        }
        if let Some(n) = t.strip_prefix('#') {
            return n.parse().ok().map(Who::Number);
        }
        t.parse().ok().map(Who::Id)
    }
}

/// Where an engineer's host starts.
pub(super) enum Start {
    /// On this backend (second: it is the engineer's own choice, else it follows the default).
    Ready(Backend, bool),
    /// Its model may only not be found yet: not made now.
    Wait,
    /// Its own model, which can't be made: the host is made on the default's backend but on hold.
    Unavailable(Backend, String),
}

/// The file an engineer's own model choice is kept in, beside its conversation (the name of a profile, nothing else).
pub(super) fn model_file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.model"))
}

pub(super) fn read_model(dir: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(model_file(dir, key)).ok()?;
    let name = text.trim();
    (!name.is_empty() && name.len() <= 200).then(|| name.to_string())
}

impl Host {
    pub fn number(&self) -> i64 {
        self.ident.borrow().0
    }

    pub fn name(&self) -> String {
        self.ident.borrow().1.clone()
    }

    /// A switch is asked for: no new turn starts from now on (before the runner's next tick), until it is done or given up.
    pub(super) fn set_switch(&self, sw: HostSwitch) {
        *self.switch.borrow_mut() = Some(sw);
        self.runner.hold(true);
    }

    /// The switch is over (done, refused or no longer needed): turns start again, unless it waits for a model to be chosen.
    pub(super) fn end_switch(&self) {
        *self.switch.borrow_mut() = None;
        if self.missing.borrow().is_none() {
            self.runner.hold(false);
        }
    }

    /// Replaces the warm-up in flight (the old one is cancelled).
    pub(super) fn set_warm(&self, task: Option<tokio::task::JoinHandle<()>>) {
        if let Some(old) = self.warm.replace(task) {
            old.abort();
        }
    }
}

pub(super) fn session_key(session: &str) -> String {
    engineer_core::paths::file_safe(session)
}
