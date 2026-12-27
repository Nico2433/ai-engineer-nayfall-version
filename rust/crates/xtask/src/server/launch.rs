//! Starting a server and watching it.
use super::*;

impl Server {
    pub(super) async fn launch(
        options: &StartOptions,
        binary: &Path,
        root: &Path,
        cleanup: &Cleanup,
    ) -> R<Server> {
        let log = Arc::new(Log::default());
        let mods = root.join("mods");
        std::fs::create_dir(&mods).map_err(|e| format!("{}: {e}", mods.display()))?;
        let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        // The mod: the embedded zip (what a player installs), or a folder copy for historical versions.
        if let Some(from) = &options.mods_from {
            for e in std::fs::read_dir(from).map_err(|e| io(from, e))?.flatten() {
                let (src, name) = (e.path(), e.file_name());
                if name.to_string_lossy().starts_with("ai-engineer-nayfall") {
                    continue;
                }
                // (A zip the copy itself only links to is linked the same way: the game reads it, and they are gigabytes.)
                #[cfg(unix)]
                if name.to_string_lossy().ends_with(".zip")
                    && let Ok(to) = std::fs::read_link(&src)
                {
                    std::os::unix::fs::symlink(to, mods.join(&name)).map_err(|e| io(&src, e))?;
                    continue;
                }
                if src.is_dir() {
                    copy_dir(&src, &mods.join(&name))?;
                } else {
                    std::fs::copy(&src, mods.join(&name)).map_err(|e| io(&src, e))?;
                }
            }
            if let Some(ours) = &options.mod_dir {
                copy_dir(ours, &mods.join("ai-engineer-nayfall"))?;
            } else {
                std::fs::write(
                    mods.join(engineer_core::modinstall::zip_name()),
                    engineer_core::modinstall::MOD_ZIP,
                )
                .map_err(|e| io(&mods, e))?;
            }
        } else if options.mod_dir.is_some() || options.mod_version.is_some() {
            let from = options.mod_dir.clone().unwrap_or_else(tree_mod);
            copy_dir(&from, &mods.join("ai-engineer-nayfall"))?;
            if let Some(v) = &options.mod_version {
                let info = mods.join("ai-engineer-nayfall").join("info.json");
                let text = std::fs::read_to_string(&info).map_err(|e| io(&info, e))?;
                std::fs::write(&info, with_version(&text, v)?).map_err(|e| io(&info, e))?;
            }
        } else {
            std::fs::write(
                mods.join(engineer_core::modinstall::zip_name()),
                engineer_core::modinstall::MOD_ZIP,
            )
            .map_err(|e| io(&mods, e))?;
        }
        // (`mods_dir` honours FACTORIO_MODS itself.)
        let mods_dir = engineer_core::modinstall::mods_dir()?;
        let extra = if options.mods.is_empty() {
            vec![]
        } else {
            mod_zips(&options.mods, &mods_dir)?
        };
        // Copies, never links: the owner's zips are read, and what the game opens in the scratch folder is its own file.
        for (_, path) in &extra {
            let to = mods.join(path.file_name().expect("a file name"));
            std::fs::copy(path, &to).map_err(|e| format!("copying {}: {e}", path.display()))?;
        }
        for (name, files) in &options.fixture_mods {
            let dir = mods.join(name);
            std::fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
            for (file, text) in files {
                std::fs::write(dir.join(file), text).map_err(|e| io(&dir.join(file), e))?;
            }
        }
        let dlc = options.space_age || !options.mods.is_empty();
        let data = binary
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .map(|p| p.join("data"))
            .ok_or("Factorio's data folder")?;
        if !options.startup.is_empty() {
            let info_path = data.join("base").join("info.json");
            let info: Value = serde_json::from_str(
                &std::fs::read_to_string(&info_path).map_err(|e| io(&info_path, e))?,
            )
            .map_err(|e| format!("{}: {e}", info_path.display()))?;
            let version = info["version"]
                .as_str()
                .ok_or("base info.json has no version")?;
            std::fs::write(
                mods.join("mod-settings.dat"),
                encode_mod_settings(version, &options.startup)?,
            )
            .map_err(|e| io(&mods, e))?;
        }
        let mut list = vec![
            json!({"name": "base", "enabled": true}),
            json!({"name": "elevated-rails", "enabled": dlc}),
            json!({"name": "quality", "enabled": dlc}),
            json!({"name": "space-age", "enabled": dlc}),
            json!({"name": "recycler", "enabled": dlc}),
            json!({"name": "ai-engineer-nayfall", "enabled": true}),
        ];
        list.extend(
            extra
                .iter()
                .map(|(n, _)| json!({"name": n, "enabled": true})),
        );
        list.extend(
            options
                .fixture_mods
                .iter()
                .map(|(n, _)| json!({"name": n, "enabled": true})),
        );
        if options.mods_from.is_none() {
            std::fs::write(
                mods.join("mod-list.json"),
                json!({"mods": list}).to_string(),
            )
            .map_err(|e| io(&mods, e))?;
        }
        let config = root.join("config.ini");
        let slashes = |p: &Path| p.to_string_lossy().replace('\\', "/");
        std::fs::write(
            &config,
            format!(
                "[path]\nread-data={}\nwrite-data={}\n",
                slashes(&data),
                slashes(root)
            ),
        )
        .map_err(|e| io(&config, e))?;
        let common = vec![
            "--config".to_string(),
            config.to_string_lossy().into_owned(),
            "--mod-directory".into(),
            mods.to_string_lossy().into_owned(),
        ];
        let save = root.join("test.zip");
        if let Some(from) = &options.save {
            std::fs::copy(from, &save).map_err(|e| io(from, e))?;
        } else {
            let created = spawn_factorio(
                binary,
                &common,
                &[
                    "--create".into(),
                    save.to_string_lossy().into_owned(),
                    "--map-gen-seed".into(),
                    std::env::var("MAP_SEED").unwrap_or_else(|_| "424242".into()),
                ],
                &log,
                cleanup,
            )?;
            let limit = options.create_timeout.unwrap_or(Duration::from_secs(300));
            // (Whatever the creator leaves running in its group is ended with it, before its id is let go.)
            let Some(status) = created.wait_exit(limit).await? else {
                created.terminate(Duration::from_secs(5)).await?;
                let said = log.of_ended().await;
                return Err(format!(
                    "Creating the test map took over {} s and was stopped:\n{said}",
                    limit.as_secs()
                ));
            };
            if !status.success() {
                let said = log.of_ended().await;
                return Err(format!("Creating the test map failed:\n{said}"));
            }
        }
        let password = uuid::Uuid::new_v4().to_string();
        log.set_secret(&password);
        let mut attempt_log = log.clone();
        let settings = root.join("server-settings.json");
        std::fs::write(
            &settings,
            json!({"name": "ai-engineer test", "description": "Disposable test world", "require_user_verification": false,
                   "visibility": {"public": false, "lan": false}, "auto_pause": false, "autosave_interval": 0})
            .to_string(),
        )
        .map_err(|e| io(&settings, e))?;
        // The asked port, or the next free pair after it (another test, maybe one you're running yourself, may hold it): a pair
        // that was free when looked at can be taken before the game binds it, so a start that dies on a taken port tries the next.
        let mut from = options.port.unwrap_or(34398);
        let mut started = None;
        for _ in 0..6 {
            let pair = claim_ports(from)?;
            let port = pair.port;
            // (A fresh log for each launch: a collision is told from this launch's own output, never from an earlier one's.)
            attempt_log = Arc::new(Log::default());
            attempt_log.set_secret(&password);
            let child = spawn_factorio(
                binary,
                &common,
                &[
                    "--start-server".into(),
                    save.to_string_lossy().into_owned(),
                    "--server-settings".into(),
                    settings.to_string_lossy().into_owned(),
                    // RCON on this computer only (--rcon-port alone listens on every network interface).
                    "--rcon-bind".into(),
                    format!("127.0.0.1:{port}"),
                    "--rcon-password".into(),
                    password.clone(),
                    "--port".into(),
                    (port - 1).to_string(),
                    "--bind".into(),
                    "127.0.0.1".into(),
                ],
                &attempt_log,
                cleanup,
            )?;
            match boot(
                &child,
                port,
                &password,
                &attempt_log,
                options.ready_timeout.unwrap_or(Duration::from_secs(90)),
            )
            .await
            {
                Boot::Ready(rcon) => {
                    started = Some((pair, rcon, child));
                    break;
                }
                Boot::PortTaken => {
                    child.terminate(Duration::from_secs(5)).await?;
                    from = port + 2;
                }
                Boot::Failed(e) => {
                    child.terminate(Duration::from_secs(5)).await?;
                    return Err(e);
                }
            }
        }
        let Some((pair, mut rcon, child)) = started else {
            let said = attempt_log.of_ended().await;
            return Err(format!("Factorio kept finding its ports taken:\n{said}"));
        };
        let port = pair.port;
        let server = Server {
            root: root.to_path_buf(),
            port,
            _ports: pair,
            rcon: Arc::new(Mutex::new(Rcon::new(RconOptions::new(
                "127.0.0.1",
                port,
                &password,
            )))),
            log: attempt_log.clone(),
            owned: child,
            watch: Arc::new(StdMutex::new(WatchState {
                wanted: 1.0,
                ..Default::default()
            })),
            stopped: Arc::new(AtomicBool::new(false)),
            ended: AtomicBool::new(false),
            cleanup: cleanup.clone(),
            password: password.clone(),
        };
        // The startup settings the game really has (a wrong mod-settings.dat would silently give the defaults).
        if !options.startup.is_empty() {
            rcon.command("/sc rcon.print(1)")
                .await
                .map_err(|e| e.to_string())?; // the first Lua command only warns about achievements
            for (name, want) in &options.startup {
                let code = format!(
                    "/sc local s=settings.startup[{}] rcon.print(s and tostring(s.value) or \"(no such setting)\")",
                    Value::String(name.clone())
                );
                let got = rcon
                    .command(&code)
                    .await
                    .map_err(|e| e.to_string())?
                    .trim()
                    .to_string();
                if !startup_matches(&got, want) {
                    let shown = match want {
                        StartupValue::Text(t) => t.clone(),
                        StartupValue::Number(n) => n.to_string(),
                        StartupValue::Bool(b) => b.to_string(),
                    };
                    return Err(format!(
                        "Startup setting {name} is {got} in the game, not {shown}:\n{}",
                        log.tail(3000)
                    ));
                }
            }
        }
        // (The connection that read the settings back is the one the suites use.)
        *server.rcon.lock().await = rcon;
        // (Not the lifecycle tests' stand-in, which runs no Lua.)
        if options.binary.is_none() {
            server.net_storage().await?;
        }
        if !options.unwatched {
            server.watch_in_background();
        }
        Ok(server)
    }

    /// Watching: you can join the test from your own Factorio (same mods: `ai-engineer mod install`). While a player is connected
    /// the game slows to WATCH_SPEED (default 1) so your client keeps up, and goes back to the test's speed when they leave; a
    /// test setting game.speed meanwhile is remembered for then. Joining players become spectators (a stray character would get
    /// in the tests' way). Time spent watching doesn't count against `until`'s wait. (Not exercised by a test: it needs a real
    /// client; check it by hand with a second Factorio.)
    pub(super) fn watch_in_background(&self) {
        let watch_speed: f64 = std::env::var("WATCH_SPEED")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1.0);
        self.watch.lock().unwrap().on = true;
        println!(
            "  (to watch this test: Multiplayer > Connect to address 127.0.0.1:{}; same mods as the test)",
            self.port - 1
        );
        let (rcon, watch, stopped) = (self.rcon.clone(), self.watch.clone(), self.stopped.clone());
        let handle = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                // One check at a time, and never behind a long command: a busy server is asked again next second.
                let Ok(mut r) = rcon.try_lock() else { continue };
                if !r.connected() {
                    return; // (closed: the server is being stopped)
                }
                let text = r
                    .command(
                        "/sc local n=0 for _,p in pairs(game.connected_players) do n=n+1 \
                         if p.controller_type~=defines.controllers.spectator then local c=p.character \
                         p.set_controller{type=defines.controllers.spectator} if c and c.valid then c.destroy() end end end \
                         rcon.print(n..' '..game.speed)",
                    )
                    .await;
                let Ok(text) = text else { continue };
                let nums: Vec<f64> = text
                    .trim()
                    .split(' ')
                    .filter_map(|p| p.parse().ok())
                    .collect();
                let &[players, speed] = &nums[..] else {
                    continue;
                }; // the first /sc only warns about achievements
                let set = if players > 0.0 {
                    let mut w = watch.lock().unwrap();
                    if !w.watching {
                        w.watching = true;
                        w.since = Some(Instant::now());
                        w.wanted = speed;
                        println!(
                            "  (watcher joined: game slowed from x{} to x{watch_speed})",
                            w.wanted
                        );
                    } else if speed != watch_speed {
                        w.wanted = speed; // the test changed the speed while being watched
                    }
                    (speed != watch_speed).then_some(watch_speed)
                } else {
                    let mut w = watch.lock().unwrap();
                    if w.watching {
                        w.watching = false;
                        if let Some(s) = w.since.take() {
                            w.watched += s.elapsed();
                        }
                        println!("  (watcher left: back to x{})", w.wanted);
                        Some(w.wanted)
                    } else {
                        None
                    }
                };
                if let Some(s) = set {
                    let _ = r.command(&format!("/sc game.speed={s}")).await;
                }
            }
        });
        self.cleanup.add_task(handle);
    }
}
