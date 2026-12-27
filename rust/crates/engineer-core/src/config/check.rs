//! What a saved profile must look like to be taken.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// Profile validation

pub const PROFILE_NAME_MAX: usize = 64;

pub(super) static PROFILE_NAME: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^[a-z0-9][a-z0-9._-]*$").unwrap());

pub(super) static LOCAL_MODEL_ID: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^local/[A-Za-z0-9_.:+-]{1,100}$").unwrap());

/// JavaScript `Number.isInteger` on a JSON value.
pub fn as_integer(v: &Value) -> Option<i64> {
    if let Some(i) = v.as_i64() {
        return Some(i);
    }
    let f = v.as_f64()?;
    (f.fract() == 0.0 && f.abs() < 9e15).then_some(f as i64)
}

pub(super) fn check_binding(value: &Value, url: &str) -> Result<Binding, String> {
    let invalid = || "its key binding isn't valid".to_string();
    let b = value.as_object().ok_or_else(invalid)?;
    let source = match b.get("source").and_then(Value::as_str) {
        Some("saved") => Source::Saved,
        Some("env") => Source::Env,
        Some("none") => Source::None,
        _ => return Err(invalid()),
    };
    let endpoint = b
        .get("endpoint")
        .and_then(Value::as_str)
        .filter(|e| url_problem(e).is_none());
    let Some(endpoint) = endpoint else {
        return Err("its key binding's address can't be used".into());
    };
    if trim_url(endpoint) != url {
        return Err("its key binding is for another address".into());
    }
    let mut binding = Binding::new(url, source);
    match b.get("id") {
        None => {}
        Some(Value::String(s)) if !s.is_empty() => binding.id = Some(s.clone()),
        Some(_) => return Err(invalid()),
    }
    match b.get("envAllowed") {
        None => {}
        Some(Value::Bool(true)) => binding.env_allowed = Some(true),
        Some(_) => return Err(invalid()),
    }
    Ok(binding)
}

pub(super) fn valid_profile_name(name: &Value) -> Option<&str> {
    name.as_str()
        .filter(|n| js_len(n) <= PROFILE_NAME_MAX && PROFILE_NAME.is_match(n))
}

/// A stored profile with only its known fields, or why it can't be used.
pub fn check_profile(value: &Value) -> Result<StoredProfile, String> {
    let p = value.as_object().ok_or("it isn't a profile")?;
    let name = p.get("name").and_then(valid_profile_name).filter(|n| !n.starts_with("claude-")).ok_or_else(|| {
        format!("its name isn't a lowercase name of at most {PROFILE_NAME_MAX} letters, digits, \".\", \"_\" or \"-\" (and not claude-…)")
    })?;
    let backend = match p.get("backend").and_then(Value::as_str) {
        Some("local") => Backend::Local,
        Some("openai") => Backend::Openai,
        _ => return Err("its backend isn't \"local\" or \"openai\"".into()),
    };
    let url_raw = p
        .get("url")
        .and_then(Value::as_str)
        .filter(|u| url_problem(u).is_none())
        .ok_or("its address can't be used")?;
    let model = p
        .get("model")
        .and_then(Value::as_str)
        .filter(|m| !m.trim().is_empty() && js_len(m) <= 200)
        .ok_or("it has no model name")?;
    let defaults = if backend == Backend::Local {
        local_defaults()
    } else {
        openai_defaults()
    };
    let url = trim_url(url_raw);
    let mut profile = StoredProfile {
        name: name.into(),
        backend,
        local_api: match p.get("localApi") {
            Some(api) if backend == Backend::Local => serde_json::from_value(api.clone())
                .map_err(|_| "its localApi isn't \"messages\" or \"chat-completions\"")?,
            _ => LocalApi::default(),
        },
        url: url.clone(),
        model: model.into(),
        context: p
            .get("context")
            .and_then(as_integer)
            .filter(|c| *c > 0)
            .unwrap_or(defaults.context.unwrap()),
        think: p
            .get("think")
            .and_then(Value::as_bool)
            .unwrap_or(defaults.think.unwrap()),
        cheats: p.get("cheats").and_then(Value::as_bool),
        effort: None,
        credential: None,
    };
    if backend == Backend::Openai {
        profile.effort = p
            .get("effort")
            .and_then(Value::as_str)
            .filter(|e| is_effort(e))
            .map(String::from);
    }
    // Only a missing field is "no binding": a JSON null is a declared (invalid) one.
    if let Some(c) = p.get("credential") {
        profile.credential = Some(check_binding(c, &url)?);
    }
    Ok(profile)
}

/// A coding CLI profile with only its known fields, or why it can't be used.
pub fn check_cli_profile(value: &Value) -> Result<CliProfile, String> {
    let p = value.as_object().ok_or("it isn't a profile")?;
    let name = p
        .get("name")
        .and_then(valid_profile_name)
        .filter(|n| !(n.starts_with("claude-") && MODEL_KEYS.contains(&&n[7..])))
        .ok_or_else(|| {
            format!("its name isn't a lowercase name of at most {PROFILE_NAME_MAX} letters, digits, \".\", \"_\" or \"-\" (and not a Claude model's)")
        })?;
    let backend = p
        .get("backend")
        .and_then(Value::as_str)
        .and_then(CliKind::parse)
        .ok_or_else(|| {
            format!(
                "its backend isn't one of {}",
                CLI_KINDS.map(|k| k.as_str()).join(", ")
            )
        })?;
    match p.get("model") {
        None => {}
        Some(Value::String(m))
            if !m.trim().is_empty()
                && js_len(m) <= 200
                && !m.trim().chars().any(char::is_whitespace) => {}
        Some(_) => return Err("its model isn't a model name".into()),
    }
    if let Some(v) = p.get("allowManagedPolicy")
        && *v != Value::Bool(true)
    {
        return Err("its allowManagedPolicy isn't true".into());
    }
    let mut profile = CliProfile {
        name: name.into(),
        backend,
        model: p
            .get("model")
            .and_then(Value::as_str)
            .map(|m| m.trim().to_string()),
        allow_managed_policy: None,
        cheats: None,
        effort: None,
        model_effort: p
            .get("modelEffort")
            .and_then(Value::as_str)
            .filter(|e| crate::effort::is_level(e))
            .map(String::from),
        opencode_local: None,
    };
    if let Some(local) = p.get("opencodeLocal") {
        if backend != CliKind::OpenCode {
            return Err("only OpenCode can use a local server".into());
        }
        let url = local
            .get("url")
            .and_then(Value::as_str)
            .filter(|u| url_problem(u).is_none());
        let Some(url) = url else {
            return Err("its local server's address can't be used".into());
        };
        if !profile
            .model
            .as_deref()
            .is_some_and(|m| LOCAL_MODEL_ID.is_match(m))
        {
            return Err("its model must be \"local/<model name>\" for a local server".into());
        }
        profile.opencode_local = Some(OpencodeLocal { url: trim_url(url) });
    }
    if p.get("allowManagedPolicy") == Some(&Value::Bool(true)) {
        profile.allow_managed_policy = Some(true);
    }
    if let Some(c) = p.get("cheats") {
        profile.cheats = Some(c.as_bool().ok_or("its cheats isn't true or false")?);
    }
    if let Some(e) = p.get("effort") {
        match e.as_str() {
            Some(e) if is_effort(e) => profile.effort = Some(e.into()),
            _ => return Err("its effort isn't low, medium or high".into()),
        }
    }
    Ok(profile)
}

pub(super) fn label_of_entry(raw: &Value, index: usize) -> String {
    match raw.get("name").and_then(valid_profile_name) {
        Some(n) => format!("\"{n}\""),
        None => format!("number {}", index + 1),
    }
}

/// What's wrong with a settings file's coding CLI profiles, one line each.
pub fn cli_problems(list: Option<&Value>, others: &[String]) -> Vec<String> {
    let Some(list) = list else { return vec![] };
    let Some(items) = list.as_array() else {
        return vec!["\"cliProfiles\" isn't a list".into()];
    };
    let mut names: HashSet<String> = others.iter().cloned().collect();
    let mut out = vec![];
    for (i, p) in items.iter().enumerate() {
        let label = label_of_entry(p, i);
        match check_cli_profile(p) {
            Err(problem) => out.push(format!("coding CLI profile {label}: {problem}")),
            Ok(c) => {
                if names.contains(&c.name) {
                    out.push(format!(
                        "coding CLI profile {label}: another profile has the same name"
                    ));
                } else {
                    names.insert(c.name);
                }
            }
        }
    }
    out
}

/// What's wrong with a settings file's profiles, one line each, duplicates included.
pub fn profile_problems(list: Option<&Value>) -> Vec<String> {
    let Some(list) = list else { return vec![] };
    let Some(items) = list.as_array() else {
        return vec!["\"profiles\" isn't a list".into()];
    };
    let mut names: HashSet<String> = HashSet::new();
    let mut out = vec![];
    for (i, p) in items.iter().enumerate() {
        let label = label_of_entry(p, i);
        match check_profile(p) {
            Err(problem) => out.push(format!("model profile {label}: {problem}")),
            Ok(c) => {
                if names.contains(&c.name) {
                    out.push(format!(
                        "model profile {label}: another one has the same name"
                    ));
                } else {
                    names.insert(c.name);
                }
            }
        }
    }
    out
}

pub(super) fn typed_to_value<T: Serialize>(list: &Option<Vec<T>>) -> Option<Value> {
    list.as_ref().map(|l| serde_json::to_value(l).unwrap())
}
