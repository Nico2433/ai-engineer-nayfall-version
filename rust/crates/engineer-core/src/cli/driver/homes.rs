//! The private homes of the coding CLIs, their logins and Codex's model catalog.
use super::*;

pub(super) static CATALOG: Mutex<Option<String>> = Mutex::new(None);

/// Codex's model catalog with the tools that come with a model (its file-patch tool, experimental tools, search) removed:
/// they aren't switches in its config, so the run is given this copy instead (`model_catalog_json`). Read once from
/// `codex debug models` (run in the run's own private home) and kept for the app's lifetime.
pub async fn codex_catalog(
    env: &BTreeMap<String, String>,
    cwd: &Path,
    command: &str,
) -> Result<String, CliError> {
    if let Some(c) = CATALOG.lock().unwrap().clone() {
        return Ok(c);
    }
    let mut run = match spawn_group(
        command,
        &["debug".to_string(), "models".to_string()],
        &SpawnOptions {
            cwd: cwd.into(),
            env: env.clone(),
            stdin: None,
            directory: None,
            watchdog: None,
        },
    ) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(CliError::new(
                "Codex isn't installed, or codex isn't on the PATH.",
            ));
        }
        Err(e) => return Err(CliError::new(format!("Codex couldn't be started: {e}"))),
    };
    let mut stdout = run.child.stdout.take().unwrap();
    let mut stderr = run.child.stderr.take().unwrap();
    let mut out = String::new();
    let pid = run.pid;
    let code = match tokio::time::timeout(Duration::from_secs(30), async {
        let mut sink = vec![];
        let (a, b, code) = tokio::join!(
            stdout.read_to_string(&mut out),
            stderr.read_to_end(&mut sink),
            run.exited()
        );
        let _ = (a, b);
        code
    })
    .await
    {
        Ok(code) => code,
        Err(_) => {
            kill_group(pid, true);
            None
        }
    };
    let mut catalog: serde_json::Value =
        match out.find('{').and_then(|i| wire::parse(&out[i..]).ok()) {
            Some(c) => c,
            None => {
                return Err(CliError::new(format!(
                    "Codex's model list couldn't be read (exit code {}).",
                    code.map(|c| c.to_string()).unwrap_or("null".into())
                )));
            }
        };
    let Some(models) = catalog["models"].as_array_mut().filter(|m| !m.is_empty()) else {
        return Err(CliError::new("Codex's model list was empty."));
    };
    for model in models {
        model["apply_patch_tool_type"] = serde_json::Value::Null;
        model["experimental_supported_tools"] = serde_json::json!([]);
        model["supports_search_tool"] = serde_json::json!(false);
        // 0.179 catalogs say `code_mode_only` for the gpt-6 models, which offers the model one `exec` tool (JavaScript that
        // calls the others) whatever features.code_mode says. `direct` is the plain tool list.
        model["tool_mode"] = serde_json::json!("direct");
    }
    let text = wire::stringify(&catalog);
    *CATALOG.lock().unwrap() = Some(text.clone());
    Ok(text)
}

/// The command that signs a CLI in.
pub fn login_hint(kind: CliKind) -> &'static str {
    match kind {
        CliKind::ClaudeCode => "claude",
        CliKind::Codex => "codex login",
        CliKind::OpenCode => "opencode auth login",
    }
}

/// The app's folder for the coding CLIs: conversation homes (`conv/<key>/<cli>/`) and OpenCode's own login (`login/opencode/`).
pub fn cli_root() -> Result<PathBuf, String> {
    Ok(data_dir(false)?.join("cli"))
}

pub(super) fn key_of(conversation: &str) -> String {
    let k = crate::paths::file_safe(conversation);
    if k.is_empty() { "chat".into() } else { k }
}

/// OpenCode's own home and database: the app-owned login, made once in setup, shared by every conversation.
pub fn opencode_login(root: &Path) -> (PathBuf, PathBuf) {
    let base = root.join("login").join("opencode");
    (base.join("home"), base.join("opencode.db"))
}

/// OpenCode's app-owned home as a process environment: made private to this user and checked, absolute, with the same restrictions as
/// the engineer's own runs (no project config, no Claude config discovery, no self-update) and its own database. Err: why it can't be
/// used (nothing is then run in it). The second value is the home, which is also the folder to run in.
pub fn opencode_isolated(root: &Path) -> Result<(BTreeMap<String, String>, PathBuf), String> {
    let (home, db) = opencode_login(root);
    ensure_private_dir(&home, root)
        .map_err(|e| format!("OpenCode's login folder isn't private to this user: {e}"))?;
    let home = home
        .canonicalize()
        .map_err(|e| format!("OpenCode's login folder isn't usable: {e}"))?;
    if !home.is_absolute() {
        return Err("OpenCode's login folder has no absolute path.".into());
    }
    let db = home
        .parent()
        .map(|p| p.join(db.file_name().unwrap_or_default()))
        .unwrap_or(db);
    let config = home.join("oc");
    std::fs::create_dir_all(&config)
        .map_err(|e| format!("OpenCode's config folder couldn't be made: {e}"))?;
    let extra = [
        ("OPENCODE_DB".to_string(), db.to_string_lossy().into_owned()),
        (
            "OPENCODE_CONFIG_DIR".to_string(),
            config.to_string_lossy().into_owned(),
        ),
        (
            "OPENCODE_DISABLE_PROJECT_CONFIG".to_string(),
            "1".to_string(),
        ),
        ("OPENCODE_DISABLE_CLAUDE_CODE".to_string(), "1".to_string()),
        ("OPENCODE_DISABLE_AUTOUPDATE".to_string(), "1".to_string()),
    ]
    .into();
    let env = child_env(&process_env(), &home.to_string_lossy(), false, &extra);
    Ok((env, home))
}

/// Removes a conversation's homes (every CLI's): the owner cleared the chat.
pub fn forget_conversation(conversation: &str, root: &Path) {
    let _ = std::fs::remove_dir_all(root.join("conv").join(key_of(conversation)));
}

/// Empties the temporary folder in a conversation's home (the next run makes it again).
pub(super) fn empty_temporary(conversation: &str, kind: CliKind, root: &Path) {
    let home = root
        .join("conv")
        .join(key_of(conversation))
        .join(kind.as_str())
        .join("home");
    let _ = std::fs::remove_dir_all(home.join(".tmp"));
}

/// Makes a folder private (0700), with the folders above it up to `root`.
pub(super) fn private_tree(root: &Path, path: &Path) -> std::io::Result<()> {
    create_private_dir(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut at = path;
        while at.starts_with(root) && at != root {
            std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o700))?;
            match at.parent() {
                Some(p) => at = p,
                None => break,
            }
        }
    }
    let _ = root;
    Ok(())
}
