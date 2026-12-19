use super::*;

/// The app's stdout and stderr, the last 200,000 bytes; `received` grows even once the text is capped.
#[derive(Default)]
pub(super) struct Output {
    pub(super) text: String,
    pub(super) received: usize,
}

pub(super) const OUTPUT_KEEP: usize = 200_000;

pub(super) fn pump(
    mut from: impl AsyncRead + Unpin + Send + 'static,
    into: Arc<Mutex<Output>>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match from.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let chunk = String::from_utf8_lossy(&buf[..n]).replace('\r', "");
                    let mut o = into.lock().unwrap();
                    o.received += chunk.len();
                    o.text.push_str(&chunk);
                    let mut cut = o.text.len().saturating_sub(OUTPUT_KEEP);
                    while !o.text.is_char_boundary(cut) {
                        cut += 1;
                    }
                    o.text.drain(..cut);
                }
            }
        }
    })
}

/// The app's temporary home (it holds the model's key): removed however the run ends.
pub(super) struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn write_config(
    home: &Path,
    local: &Local,
    port: u16,
    password: &str,
    app_id: &str,
) -> R<()> {
    let mut model = Map::new();
    model.insert("url".into(), json!(local.url));
    model.insert("model".into(), json!(local.model));
    model.insert("context".into(), json!(local.context));
    model.insert("think".into(), json!(local.think));
    // (The server's inference API as the owner's setup detected it: a chat-completions server refuses Messages.)
    if local.chat_completions {
        model.insert("localApi".into(), json!("chat-completions"));
    }
    if let Some(key) = &local.api_key {
        model.insert("apiKey".into(), json!(key));
    }
    let config = json!({
        "provider": "local",
        "local": model,
        "apiKey": "",
        "model": "sonnet",
        "effort": "medium",
        "humor": 1,
        "rcon": {"host": "127.0.0.1", "port": port, "password": password},
        "appId": app_id,
    });
    let path = home.join("config.json");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(&path)
        .and_then(|mut f| f.write_all(wire::stringify(&config).as_bytes()))
        .map_err(|e| format!("{}: {e}", path.display()))
}

pub(super) struct App<'a> {
    pub(super) binary: &'a Path,
    pub(super) local: &'a Local,
    pub(super) caps: &'a Caps,
    pub(super) run_dir: &'a Path,
    pub(super) started: Instant,
}

impl App<'_> {
    /// The app plays the scenario as its own process (own temporary home, no keyring), paired as the test owner.
    pub(super) async fn play(
        &self,
        world: &World<'_>,
        scenario: &Scenario,
        message: &str,
        setup: &Value,
    ) -> R<Played> {
        let output: Arc<Mutex<Output>> = Arc::default();
        let tick = async || {
            world
                .lua("rcon.print(game.tick)")
                .await?
                .parse::<f64>()
                .map_err(|e| e.to_string())
        };
        let tick0 = tick().await.unwrap_or(0.0);
        // (Its drop ends the app's process group if the run is interrupted.)
        let cleanup = Cleanup::new();
        let mut pumps = vec![];
        let mut stopped = "time".to_string();
        let (mut success, mut why) = (false, "not checked".to_string());
        let played: R<()> = async {
            let home = Home(exclusive_dir(&std::env::temp_dir(), "aie-eval-rust")?);
            write_config(
                &home.0,
                self.local,
                world.server.port,
                world.server.password(),
                &world.game.app,
            )?;
            // The memory tier: the long conversation is in the app's home before the app starts (a game with no
            // engineer yet has no session, but start_planet made the engineer already).
            if let Some(seed) = scenario.seed {
                let session = world
                    .lua("__ai-engineer-nayfall__ rcon.print(storage.session)")
                    .await?;
                memory::write(
                    &home.0,
                    &session,
                    seed,
                    scenario.heavy,
                    self.local.context,
                    setup,
                    &world.surface,
                )?;
            }
            let mut command = tokio::process::Command::new(self.binary);
            command
                .env_clear()
                .envs(std::env::vars_os().filter(|(k, _)| inherited(&k.to_string_lossy())))
                .env("AI_ENGINEER_HOME", &home.0)
                .env("AI_ENGINEER_NO_KEYRING", "1")
                .current_dir(root())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            #[cfg(unix)]
            command.process_group(0);
            let mut child = command
                .spawn()
                .map_err(|e| format!("{}: {e}", self.binary.display()))?;
            pumps.push(pump(child.stdout.take().expect("piped"), output.clone()));
            pumps.push(pump(child.stderr.take().expect("piped"), output.clone()));
            let app = cleanup.adopt(child).ok_or("the Rust app exited")?;
            let text = || output.lock().unwrap().text.clone();
            let ran: R<()> = async {
                let waited = async |arrived: fn(&str) -> bool, secs: u64| -> R<bool> {
                    for _ in 0..secs * 2 {
                        if arrived(&text()) {
                            return Ok(true);
                        }
                        if app.has_exited() {
                            return Err("the Rust app exited".into());
                        }
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                    Ok(arrived(&text()))
                };
                // start_planet already made the test owner's engineer for this app id; the app pairs with it.
                if !waited(engineer_is_here, 90).await? {
                    return Err("the Rust app didn't pair (the pairing path with a test owner is untested in this mode)".into());
                }
                // A message the app never logs gives the model no turn: send it once more before giving up.
                world.game.test_message(message).await?;
                if !waited(owner_message_arrived, 20).await? {
                    world.game.test_message(message).await?;
                    if !waited(owner_message_arrived, 20).await? {
                        return Err("the owner message never reached the app".into());
                    }
                }
                if scenario.milestone {
                    world
                        .lua(&format!("game.speed={}", wire::num(self.caps.speed)))
                        .await?;
                }
                let minutes = self.caps.minutes.max(scenario.minutes);
                let deadline = self.started + Duration::from_secs_f64(minutes * 60.0);
                let mut quiet_since = Instant::now();
                let mut seen = output.lock().unwrap().received;
                loop {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    let now = Instant::now();
                    let received = output.lock().unwrap().received;
                    if received != seen {
                        seen = received;
                        quiet_since = now;
                    }
                    if !scenario.is_final {
                        (success, why) = check(scenario.id, world, &text(), setup).await?;
                        if success {
                            stopped = "success".into();
                            break;
                        }
                    }
                    if now > deadline {
                        break;
                    }
                    // (Looked at every time, so the model gets a whole QUIET window once the goal is done.)
                    if scenario.waits_goals
                        && world
                            .lua(r#"__ai-engineer-nayfall__ local a=false for _,g in pairs((storage.goals and storage.goals[0] or {list={}}).list) do a=a or g.status=="ACTIVE" end rcon.print(tostring(a))"#)
                            .await?
                            == "true"
                    {
                        quiet_since = now;
                    }
                    if (now - quiet_since).as_secs_f64() > self.caps.quiet {
                        // Waiting on its own timer (remind_me, up to 600 s: plants take minutes), a job or crafting it
                        // started (the app prints nothing while a long mine runs) isn't giving up.
                        let waiting = world
                            .lua(r#"__ai-engineer-nayfall__ local r=storage.engineers[0] rcon.print(tostring(r~=nil and (r.remind~=nil or (r.job~=nil and not r.job.auto) or r.crafting==true)))"#)
                            .await?;
                        if waiting == "true" {
                            quiet_since = now;
                            continue;
                        }
                        stopped = "quiet".into();
                        break;
                    }
                }
                (success, why) = check(scenario.id, world, &text(), setup).await?;
                Ok(())
            }
            .await;
            // The app ends before its home goes.
            if let Err(e) = app.terminate(Duration::from_secs(10)).await {
                eprintln!("  (stopping the app: {e})");
            }
            ran
        }
        .await;
        if let Err(e) = played {
            stopped = format!("error: {e}");
            eprintln!("{stopped}");
        }
        cleanup.finish().await?;
        for p in pumps {
            let _ = tokio::time::timeout(Duration::from_secs(2), p).await;
        }
        let output = output.lock().unwrap().text.clone();
        // (The app's own terminal log: its replies, tool calls and errors, which this can't otherwise see.)
        let log = self.run_dir.join(format!("{}-app.log", scenario.id));
        std::fs::write(&log, &output).map_err(|e| format!("{}: {e}", log.display()))?;
        let ticks = tick().await.unwrap_or(tick0) - tick0;
        Ok(Played {
            success,
            why,
            stopped,
            output,
            ticks,
        })
    }
}

/// Paired, and its engineer listed: a message sent before that can be lost.
pub(super) fn engineer_is_here(output: &str) -> bool {
    output.contains("Paired with") && output.contains(") is here")
}

/// The app logged the owner's message as input for the model.
pub(super) fn owner_message_arrived(output: &str) -> bool {
    output.contains("[Your owner says]")
}

/// The app doesn't inherit the developer's app settings or provider variables.
pub(super) fn inherited(name: &str) -> bool {
    !["AI_ENGINEER_", "ANTHROPIC_", "OPENAI_", "LLAMA_", "OLLAMA_"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// `new Date().toISOString()` (UTC, milliseconds).
pub(super) fn iso_now() -> String {
    iso(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0))
}

pub(super) fn iso(ms: u64) -> String {
    let (secs, ms) = (ms / 1000, ms % 1000);
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Howard Hinnant's civil_from_days, for days since 1970.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}
