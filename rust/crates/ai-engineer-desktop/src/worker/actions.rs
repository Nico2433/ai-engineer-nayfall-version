//! What the window asks, done.
use super::*;
use ai_engineer::opencode_api::{Server, sign_out};

impl Worker {
    /// Whether Anthropic takes this key: an error only when it says no (it can't always be asked).
    async fn check_key(self: &Rc<Self>, key: &str) -> Result<(), String> {
        let _busy = self.busy("Checking the key with Anthropic");
        let key = key.trim().to_string();
        self.off_thread(
            move |_| match ConsoleHost::new().check_anthropic_key(&key) {
                Err(KeyCheck::Rejected) => Err("Anthropic didn't accept this key.".into()),
                _ => Ok(()),
            },
        )
        .await
    }

    pub(super) async fn handle(self: &Rc<Self>, action: Action) {
        let opts = self.opts.clone();
        match action {
            Action::Start => self.start().await,
            Action::Stop => self.stop().await,
            Action::DismissError | Action::Quit => {}
            Action::Unpair => self.say_to_app("unpair"),
            Action::OpenLogFolder => {
                if let Some(dir) = applog::log_dir(&opts) {
                    let _ = std::fs::create_dir_all(&dir);
                    open_folder(&dir);
                }
            }
            Action::ChooseModel(name) => {
                let found = (*self.catalog.borrow().snapshot()).clone();
                let chosen = name.clone();
                let saved = self
                    .save(move |opts| commands::choose_model(opts, Rc::new(found), &chosen))
                    .await;
                // (A running app makes it its default now: engineers without a model of their own follow.)
                if saved && self.commands.borrow().is_some() {
                    self.say_to_app(&format!("model ={name}"));
                }
            }
            Action::SetEngineerModel { engineer, name } => {
                self.say_to_app(&format!(
                    "model set --engineer {engineer} {}",
                    name.map(|n| format!("={n}"))
                        .unwrap_or_else(|| "default".into())
                ));
            }
            Action::SetKey { slot, value } => {
                let _turn = self.saving.lock().await;
                if let (Slot::Anthropic, Some(v)) = (slot, &value)
                    && let Err(e) = self.check_key(v).await
                {
                    return self.notice(Err(e));
                }
                self.save_now(move |opts| commands::set_key(opts, slot, value.as_deref(), false))
                    .await;
                self.refresh_models();
            }
            Action::SaveServer(input) => {
                let _busy = self.busy("Saving server settings");
                self.save(move |opts| commands::save_server(opts, &input, false))
                    .await;
                self.refresh_models();
            }
            Action::ListModels { url, key, target } => {
                let _busy = self.busy("Asking the API for its models");
                let address = url.clone();
                let result = self
                    .off_thread(move |opts| match target {
                        ModelsTarget::LocalPage(api) | ModelsTarget::LocalWizard(api) => {
                            commands::list_local_models(
                                opts,
                                api.unwrap_or_default(),
                                &address,
                                key.as_deref(),
                            )
                        }
                        ModelsTarget::Page | ModelsTarget::Wizard => {
                            commands::list_openai_models(opts, &address, key.as_deref())
                        }
                    })
                    .await;
                self.send(Update::Models {
                    target,
                    url,
                    result,
                });
            }
            Action::SaveGame {
                host,
                port,
                password,
            } => {
                self.save(move |opts| {
                    commands::save_game(opts, &host, port, password.as_deref(), false)
                })
                .await;
            }
            Action::SetHumor(h) => {
                self.edit(move |c, _| set_humor(c, h).map(|_| "Humor saved.".to_string()))
                    .await
            }
            Action::SetEffort(e) => {
                self.edit(move |c, _| set_effort(c, &e).map(|_| "Effort saved.".to_string()))
                    .await
            }
            Action::SetCheats(on) => self.set_flag(Flag::Cheats(on)).await,
            Action::SetThink(on) => self.set_flag(Flag::Think(on)).await,
            Action::SetStartWithOs(on) => {
                self.save(move |opts| {
                    let mut app = load_app_settings(opts);
                    app.start_with_os = set_start_with_os(opts, on)? == Autostart::Enabled;
                    save_app_settings(opts, &app)?;
                    Ok(format!(
                        "Start with the computer: {}.",
                        if on { "on" } else { "off" }
                    ))
                })
                .await;
            }
            Action::SetUpdatePolicy(p) => {
                self.save(move |opts| {
                    let mut app = load_app_settings(opts);
                    app.updates = p;
                    save_app_settings(opts, &app)?;
                    Ok("Update setting saved.".into())
                })
                .await;
            }
            Action::InstallMod => {
                let r = self
                    .off_thread(|_| {
                        let i = modinstall::install(&modinstall::mods_dir()?)?;
                        let warn = if modinstall::factorio_running() {
                            " Factorio is running: it keeps the old mod until restarted."
                        } else {
                            ""
                        };
                        Ok(format!(
                            "Mod {} installed ({}). Restart Factorio to load it.{warn}",
                            engineer_core::VERSION,
                            i.target.display()
                        ))
                    })
                    .await;
                self.notice(r);
                self.push_mod();
            }
            Action::SaveModZip => {
                let r = self
                    .off_thread(|_| {
                        let dir = modinstall::downloads_dir()?;
                        let zip = modinstall::write_zip(&dir)?;
                        open_folder(&dir);
                        Ok(format!(
                            "Saved {}: send it to anyone joining your game.",
                            zip.display()
                        ))
                    })
                    .await;
                self.notice(r);
            }
            Action::CheckUpdates => self.check_updates(false).await,
            // Handled by the window (it quits first, then starts the new file).
            Action::RestartIntoUpdate => {}
            Action::InstallUpdate => self.install_update().await,
            Action::Rollback => {
                let r = updating::layout(&opts).and_then(|l| updating::rollback(&l));
                self.notice(r.map(|v| {
                    format!("Going back to {v}: it is put in place when you quit the app.")
                }));
                self.push_self_update();
            }
            Action::RefreshModels | Action::OpenCodeRefresh => self.refresh_models(),
            Action::OpenCodeLogin => self.opencode_terminal("login").await,
            Action::OpenCodeLoadProviders => {
                let _busy = self.busy("Asking OpenCode for its providers (a few seconds)");
                let r = self
                    .off_thread(|opts| {
                        let (path, home) = find_opencode(opts)?;
                        Server::start(&path, &home)?.integrations()
                    })
                    .await;
                match r {
                    Ok(list) => self.send(Update::OpenCodeProviders(list)),
                    Err(e) => self.notice(Err(e)),
                }
            }
            Action::OpenCodeConnect { integration, key } => {
                self.opencode_sign(
                    "Signing in for OpenCode",
                    format!("Signed in to {integration} for OpenCode (for the app only; your own OpenCode is not changed)."),
                    move |path, home| Server::start(path, home)?.connect_key(&integration, &key.0),
                )
                .await
            }
            Action::OpenCodeSignOut { integration } => {
                self.opencode_sign(
                    "Signing out for OpenCode",
                    format!("Signed out of {integration} for OpenCode."),
                    move |path, home| sign_out(path, home, &integration),
                )
                .await
            }
            Action::DetectGame => self.send(Update::Factorio(detect_factorio())),
            Action::Wizard { input, start } => {
                let saved = {
                    let _turn = self.saving.lock().await;
                    let checked = match &input.brain {
                        Brain::Claude { key, .. } => self.check_key(key).await,
                        _ => Ok(()),
                    };
                    let _busy = self.busy("Saving settings");
                    match checked {
                        Ok(()) => {
                            self.off_thread(move |opts| {
                                let saved = commands::load_plain(opts).ok().flatten();
                                commands::wizard_finish(opts, &input, saved.as_ref(), false)
                            })
                            .await
                        }
                        Err(e) => Err(e),
                    }
                };
                match saved {
                    Ok(_) => {
                        self.send(Update::WizardDone);
                        // (A running app takes them by itself.)
                        let playing = self.commands.borrow().is_some();
                        self.notice(Ok(if playing {
                            "Settings saved: the running app takes them as each engineer's turn ends."
                        } else {
                            "Settings saved."
                        }
                        .into()));
                        self.refresh_models();
                        self.push_overview();
                        if start {
                            self.start().await;
                        }
                    }
                    Err(e) => self.send(Update::WizardError(e)),
                }
            }
        }
    }

    /// A switch of the model in use.
    async fn set_flag(&self, flag: Flag) {
        self.edit(move |c, env| {
            let name = active_name(c);
            set_profile_flag(c, env, &name, flag)
        })
        .await;
    }
}
