//! `DetectDeps` on the real machine.
use super::*;

/// The real machine: programs on the PATH (run with a clean environment in a throwaway home), HTTP without redirects (a
/// key goes only to the address it is bound to, never to wherever an answer points).
pub struct RealDeps {
    pub options: ConfigOptions,
    /// OpenCode's own home (its app-owned login): the environment and folder `opencode models` runs in.
    #[allow(clippy::type_complexity)]
    /// None from it: its home couldn't be made private, so OpenCode isn't run at all.
    pub opencode_env:
        Option<Box<dyn Fn() -> Option<(BTreeMap<String, String>, std::path::PathBuf)>>>,
    /// OpenCode's `/api/model` from a private server of its own (the app's half knows how to run one).
    #[allow(clippy::type_complexity)]
    pub opencode_api: Option<std::sync::Arc<dyn Fn(&str) -> Option<Value> + Send + Sync>>,
    /// The last one asked and what it was asked about.
    pub opencode_asked: std::cell::RefCell<Option<(String, Value)>>,
    /// Claude Code's likewise.
    pub claude_asked: std::cell::RefCell<Option<(String, String)>>,
}

#[async_trait(?Send)]
impl DetectDeps for RealDeps {
    fn which(&self, command: &str) -> Result<Option<String>, String> {
        let path = self
            .options
            .cli_path
            .clone()
            .unwrap_or_else(crate::paths::process_path);
        Ok(which(command, &path).map(|p| p.to_string_lossy().into_owned()))
    }

    async fn run(&self, path: &str, args: &[&str], kind: CliKind) -> Option<String> {
        let (env, cwd, limit, scratch) = match (&self.opencode_env, kind, args.first()) {
            (Some(f), CliKind::OpenCode, Some(&"models")) => {
                let (vars, cwd) = f()?;
                (vars, cwd, 60, None)
            }
            _ => {
                let scratch = PrivateDir::new().ok()?;
                (
                    child_env(
                        &process_env(),
                        &scratch.path.to_string_lossy(),
                        false,
                        &BTreeMap::new(),
                    ),
                    scratch.path.clone(),
                    20,
                    Some(scratch),
                )
            }
        };
        let (path, args): (std::path::PathBuf, Vec<String>) =
            (path.into(), args.iter().map(|s| s.to_string()).collect());
        let ran = tokio::task::spawn_blocking(move || {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            run_quiet(&path, &a, &env, &cwd, Duration::from_secs(limit))
        })
        .await
        .ok()
        .flatten();
        drop(scratch);
        // (Only a program that succeeded: its words, as cli/resolve reads --version; a failed one's stderr is no version.)
        match ran {
            Some((0, text)) => Some(text),
            _ => None,
        }
    }

    async fn claude_initialize(&self, path: &str, stamp: &str) -> Option<String> {
        if let Some((asked, answer)) = self.claude_asked.borrow().as_ref()
            && asked == stamp
        {
            return Some(answer.clone());
        }
        let scratch = PrivateDir::new().ok()?;
        let env = child_env(
            &process_env(),
            &scratch.path.to_string_lossy(),
            false,
            &BTreeMap::new(),
        );
        let path = std::path::PathBuf::from(path);
        let cwd = scratch.path.clone();
        let ran = tokio::task::spawn_blocking(move || {
            let args = [
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--setting-sources",
                "",
                "--strict-mcp-config",
            ];
            let ask = "{\"type\":\"control_request\",\"request_id\":\"levels\",\"request\":{\"subtype\":\"initialize\"}}\n";
            crate::cli::resolve::run_fed(&path, &args, &env, &cwd, Duration::from_secs(30), ask)
        })
        .await
        .ok()
        .flatten();
        drop(scratch);
        let answer = ran.filter(|(code, _)| *code == 0).map(|(_, text)| text)?;
        *self.claude_asked.borrow_mut() = Some((stamp.to_string(), answer.clone()));
        Some(answer)
    }

    async fn opencode_models(&self, path: &str, stamp: &str) -> Option<Value> {
        if let Some((asked, body)) = self.opencode_asked.borrow().as_ref()
            && asked == stamp
        {
            return Some(body.clone());
        }
        let (ask, path) = (self.opencode_api.clone()?, path.to_string());
        let body = tokio::task::spawn_blocking(move || ask(&path))
            .await
            .ok()??;
        *self.opencode_asked.borrow_mut() = Some((stamp.to_string(), body.clone()));
        Some(body)
    }

    async fn claude_api_models(&self, config: &Config) -> Option<Value> {
        // (As loaded with the settings: no store is opened here. It is Anthropic's key, sent only to Anthropic.)
        if config.api_key.expose().is_empty() {
            return None;
        }
        let url = format!("{}/v1/models?limit=1000", ANTHROPIC_ENDPOINT);
        let response = crate::http::no_redirect_client()
            .get(url)
            .timeout(Duration::from_secs(8))
            .header("x-api-key", config.api_key.expose())
            .header("anthropic-version", crate::anthropic::API_VERSION)
            .send()
            .await
            .ok()?;
        response.status().is_success().then_some(())?;
        response.json::<Value>().await.ok()
    }

    async fn fetch_json(&self, url: &str, key: Option<&str>) -> Result<Value, FetchError> {
        let client = crate::http::no_redirect_client();
        let mut req = client.get(url).timeout(Duration::from_secs(8));
        if let Some(k) = key {
            req = req.header("authorization", format!("Bearer {k}"));
        }
        let response = req.send().await.map_err(|_| FetchError::NoAnswer)?;
        if !response.status().is_success() {
            return Err(FetchError::Status(response.status().as_u16()));
        }
        response
            .json::<Value>()
            .await
            .map_err(|_| FetchError::NoAnswer)
    }

    async fn key(&self, config: &Config, p: &StoredProfile) -> Result<Option<String>, ConfigError> {
        // (The credential store may take its time.)
        let (config, profile, options) = (config.clone(), p.clone(), self.options.clone());
        tokio::task::spawn_blocking(move || {
            crate::profiles::stored_key(&config, &profile, &options)
        })
        .await
        .unwrap_or_else(|e| Err(ConfigError::Invalid(e.to_string())))
    }
}
