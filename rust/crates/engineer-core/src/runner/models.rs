//! The models as the app and the game know them: what switching takes and what is published.
use super::*;

/// A backend ready to use: its client and the agent's settings for it.
#[derive(Clone)]
pub struct Backend {
    pub name: String,
    pub label: String,
    pub family: Format,
    pub api: Rc<dyn MessagesApi>,
    pub settings: AgentConfig,
    pub cli: Option<Rc<dyn CliHandle>>,
    /// Something the owner should be told when this backend is activated.
    pub notice: Option<String>,
    /// The key the profile was prepared with (for the commit).
    pub key: Option<String>,
}

impl std::fmt::Debug for Backend {
    // Never prints the key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Backend({} {:?})", self.name, self.family)
    }
}

/// A model the owner can switch to: public names, labels and grouping only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CatalogEntry {
    pub name: String,
    pub label: String,
    pub provider: Option<String>,
    pub provider_label: Option<String>,
    pub model: Option<String>,
    pub model_label: Option<String>,
}

/// How the runner switches models: `prepare` reads the key and builds the backend without changing anything, `commit`
/// saves it as the active one, `switched` runs once the agent uses it. Either of the first two failing leaves the old
/// model in place.
#[async_trait(?Send)]
pub trait ProfileSwitcher {
    async fn prepare(&self, name: &str) -> Result<Backend, String>;
    async fn commit(&self, backend: &Backend) -> Result<(), String>;
    fn switched(&self, _backend: &Backend, _agent: &Rc<Agent>) {}
    /// Where config.json is, for the context warning.
    fn settings_path(&self) -> Option<String> {
        None
    }
    fn catalog(&self) -> Option<Vec<CatalogEntry>> {
        None
    }
    fn active(&self) -> Option<String> {
        None
    }
    /// The current name of the one profile an older name (from a dropdown made before an update) stood for, if exactly one.
    fn alias(&self, _old: &str) -> Option<String> {
        None
    }
    /// The first look at the machine is done: a name the catalog lacks before it may just not be found yet.
    fn detection_ready(&self) -> bool {
        true
    }
    /// The settings saved in config.json (Save in Model & keys) are taken now: the active profile and the profiles that
    /// changed. None: nothing changed.
    fn reload(&self) -> Option<crate::catalog::SavedChange> {
        None
    }
}

/// At most this many models are published per provider, and this many in all.
pub const MODELS_PER_PROVIDER: usize = 25;
pub const MODELS_TOTAL: usize = 150;

/// The catalog as published: bounded per provider and in all, always keeping the entries named in `keep`, in the order
/// given; a provider with models left out says so in its label ("Codex (+12 more)").
pub fn bound_catalog(list: &[CatalogEntry], keep: &[Option<String>]) -> Vec<CatalogEntry> {
    let mut groups: Vec<(String, Vec<usize>)> = vec![];
    for (i, e) in list.iter().enumerate() {
        let key = e.provider.clone().unwrap_or_default();
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    let cap = MODELS_PER_PROVIDER.min(1.max(MODELS_TOTAL / 1.max(groups.len())));
    let keep_names: Vec<&String> = keep.iter().flatten().collect();
    let mut shown: Vec<bool> = vec![false; list.len()];
    let mut hidden: HashMap<String, usize> = HashMap::new();
    for (key, entries) in &groups {
        let mut room = cap as i64;
        let must: Vec<usize> = entries
            .iter()
            .copied()
            .filter(|i| keep_names.contains(&&list[*i].name))
            .collect();
        for i in &must {
            shown[*i] = true;
        }
        room -= must.len() as i64;
        for i in entries {
            if room > 0 && !shown[*i] {
                shown[*i] = true;
                room -= 1;
            }
        }
        hidden.insert(key.clone(), entries.iter().filter(|i| !shown[**i]).count());
    }
    list.iter()
        .enumerate()
        .filter(|(i, _)| shown[*i])
        .map(|(_, e)| {
            let more = hidden
                .get(&e.provider.clone().unwrap_or_default())
                .copied()
                .unwrap_or(0);
            match (&e.provider_label, more) {
                (Some(l), m) if m > 0 => CatalogEntry {
                    provider_label: Some(format!("{} (+{m} more)", wire::slice(l, 0, Some(40)))),
                    ..e.clone()
                },
                _ => e.clone(),
            }
        })
        .collect()
}

/// What the app tells the mod about its models: the bounded catalog, the active name when it is in the catalog and the pending
/// switch. The catalog always keeps the active, the pending and every name in `extra` (each engineer's model and the one it is
/// switching to, the requests waiting): the game must be able to show and acknowledge them whatever the bounds cut.
pub fn models_payload_with(
    catalog: &[CatalogEntry],
    active: &str,
    pending: Option<&str>,
    extra: &[String],
) -> Map<String, Value> {
    let mut keep = vec![Some(active.to_string()), pending.map(String::from)];
    keep.extend(extra.iter().map(|n| Some(n.clone())));
    let bounded = bound_catalog(catalog, &keep);
    let mut payload = Map::new();
    payload.insert(
        "catalog".into(),
        Value::Array(
            bounded
                .iter()
                .map(|p| {
                    let mut e = Map::new();
                    e.insert("name".into(), json!(p.name));
                    e.insert("label".into(), json!(wire::slice(&p.label, 0, Some(120))));
                    if let Some(provider) = &p.provider {
                        e.insert("provider".into(), json!(provider));
                        e.insert(
                            "provider_label".into(),
                            json!(wire::slice(
                                p.provider_label.as_deref().unwrap_or(provider),
                                0,
                                Some(60)
                            )),
                        );
                        e.insert(
                            "model".into(),
                            json!(wire::slice(
                                p.model.as_deref().unwrap_or(&p.name),
                                0,
                                Some(80)
                            )),
                        );
                        e.insert(
                            "model_label".into(),
                            json!(wire::slice(
                                p.model_label.as_deref().unwrap_or(&p.label),
                                0,
                                Some(80)
                            )),
                        );
                    }
                    Value::Object(e)
                })
                .collect(),
        ),
    );
    if catalog.iter().any(|p| p.name == active) {
        payload.insert("active".into(), json!(active));
    }
    if let Some(p) = pending.filter(|p| !p.is_empty()) {
        payload.insert("pending".into(), json!(p));
    }
    payload
}
