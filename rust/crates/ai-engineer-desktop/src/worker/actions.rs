//! What the window asks, done.
use super::*;

impl Worker {
    pub(super) async fn handle(self: &Rc<Self>, action: Action) {
        let opts = self.opts.clone();
        match action {
            Action::Start => self.start(),
            Action::Stop => self.stop(),
            Action::DismissError | Action::Quit => {}
            Action::Unpair => self.say_to_app("unpair"),
            Action::OpenLogFolder => {
                if let Some(dir) = applog::log_dir(&opts) {
                    let _ = std::fs::create_dir_all(&dir);
                    open_folder(&dir);
                }
            }
            Action::ChooseModel(name) => {
                let src: Rc<dyn DetectionSource> = Rc::new(self.catalog.borrow().clone());
                let result = commands::choose_model(&opts, src, &name);
                let ok = result.is_ok();
                self.notice(result);
                // (A running app makes it its default now: engineers without a model of their own follow.)
                if ok {
                    self.say_to_app(&format!("model ={name}"));
                }
                self.push_overview();
            }
            Action::SetEngineerModel { engineer, name } => {
                self.say_to_app(&format!(
                    "model set --engineer {engineer} {}",
                    name.map(|n| format!("={n}"))
                        .unwrap_or_else(|| "default".into())
                ));
            }
            Action::SetKey { slot, value } => {
                if let (Slot::Anthropic, Some(v)) = (slot, &value) {
                    self.send(Update::Busy(Some("Checking the key with Anthropic".into())));
                    let key = v.trim().to_string();
                    let checked = tokio::task::spawn_blocking(move || {
                        ConsoleHost::new().check_anthropic_key(&key)
                    })
                    .await;
                    self.send(Update::Busy(None));
                    if let Ok(Err(KeyCheck::Rejected)) = checked {
                        self.notice(Err("Anthropic didn't accept this key.".into()));
                        return;
                    }
                }
                self.notice(commands::set_key(&opts, slot, value.as_deref(), false));
                self.refresh_models();
                self.push_overview();
            }
            Action::SaveServer(input) => {
                self.send(Update::Busy(Some("Saving server settings".into())));
                let result = tokio::task::spawn_blocking(move || {
                    commands::save_server(&opts, &input, false)
                })
                .await
                .unwrap_or_else(|_| Err("The server settings couldn't be saved.".into()));
                self.send(Update::Busy(None));
                self.notice(result);
                self.refresh_models();
                self.push_overview();
            }
            Action::ListModels { url, key, target } => {
                self.send(Update::Busy(Some("Asking the API for its models".into())));
                let o = opts.clone();
                let address = url.clone();
                let result = tokio::task::spawn_blocking(move || match target {
                    ModelsTarget::LocalPage(api) | ModelsTarget::LocalWizard(api) => {
                        commands::list_local_models(
                            &o,
                            api.unwrap_or_default(),
                            &address,
                            key.as_deref(),
                        )
                    }
                    ModelsTarget::Page | ModelsTarget::Wizard => {
                        commands::list_openai_models(&o, &address, key.as_deref())
                    }
                })
                .await
                .unwrap_or_else(|_| Err("The model list couldn't be read.".into()));
                self.send(Update::Busy(None));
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
                self.notice(commands::save_game(
                    &opts,
                    &host,
                    port,
                    password.as_deref(),
                    false,
                ));
                self.push_overview();
            }
            Action::SetHumor(h) => {
                self.edit(|c, _| set_humor(c, h).map(|_| "Humor saved.".to_string()))
            }
            Action::SetEffort(e) => {
                self.edit(|c, _| set_effort(c, &e).map(|_| "Effort saved.".to_string()))
            }
            Action::SetCheats(on) => self.edit(|c, env| {
                let name = active_name(c);
                set_profile_flag(c, env, &name, Flag::Cheats(on))
            }),
            Action::SetThink(on) => self.edit(|c, env| {
                let name = active_name(c);
                set_profile_flag(c, env, &name, Flag::Think(on))
            }),
            Action::SetStartWithOs(on) => {
                let r = set_start_with_os(&opts, on).and_then(|s| {
                    let mut app = load_app_settings(&opts);
                    app.start_with_os = s == Autostart::Enabled;
                    save_app_settings(&opts, &app).map(|_| {
                        format!(
                            "Start with the computer: {}.",
                            if on { "on" } else { "off" }
                        )
                    })
                });
                self.notice(r);
                self.push_overview();
            }
            Action::SetUpdatePolicy(p) => {
                let mut app = load_app_settings(&opts);
                app.updates = p;
                self.notice(
                    save_app_settings(&opts, &app).map(|_| "Update setting saved.".to_string()),
                );
                self.push_overview();
            }
            Action::InstallMod => {
                let r = modinstall::mods_dir()
                    .and_then(|dir| modinstall::install(&dir))
                    .map(|i| {
                        let warn = if modinstall::factorio_running() {
                            " Factorio is running: it keeps the old mod until restarted."
                        } else {
                            ""
                        };
                        format!(
                            "Mod {} installed ({}). Restart Factorio to load it.{warn}",
                            engineer_core::VERSION,
                            i.target.display()
                        )
                    });
                self.notice(r);
                self.push_mod();
            }
            Action::SaveModZip => {
                let dir = modinstall::downloads_dir();
                let r = dir
                    .clone()
                    .and_then(|dir| modinstall::write_zip(&dir))
                    .map(|p| {
                        format!(
                            "Saved {}: send it to anyone joining your game.",
                            p.display()
                        )
                    });
                if let (true, Ok(dir)) = (r.is_ok(), &dir) {
                    open_folder(dir);
                }
                self.notice(r);
            }
            Action::CheckUpdates => {
                let me = self.clone();
                tokio::task::spawn_local(async move { me.check_updates(false).await });
            }
            // Handled by the window (it quits first, then starts the new file).
            Action::RestartIntoUpdate => {}
            Action::InstallUpdate => {
                let me = self.clone();
                tokio::task::spawn_local(async move { me.install_update().await });
            }
            Action::Rollback => {
                let r = updating::layout(&opts).and_then(|l| updating::rollback(&l));
                self.notice(r.map(|v| {
                    format!("Going back to {v}: it is put in place when you quit the app.")
                }));
                self.push_self_update();
            }
            Action::RefreshModels => self.refresh_models(),
            Action::OpenCodeRefresh => self.refresh_models(),
            Action::OpenCodeLogin => self.opencode_terminal("login"),
            Action::OpenCodeLoadProviders => {
                self.send(Update::Busy(Some(
                    "Asking OpenCode for its providers (a few seconds)".into(),
                )));
                let r = tokio::task::spawn_blocking(|| {
                    use ai_engineer::{opencode as oc, opencode_api as api};
                    let path = oc::find(None).ok_or("OpenCode isn't installed.")?;
                    let home = oc::home(None)?;
                    api::Server::start(&path, &home)?.integrations()
                })
                .await
                .unwrap_or_else(|_| Err("OpenCode's provider list couldn't be read.".into()));
                self.send(Update::Busy(None));
                match r {
                    Ok(list) => self.send(Update::OpenCodeProviders(list)),
                    Err(e) => self.notice(Err(e)),
                }
            }
            Action::OpenCodeConnect { integration, key } => {
                self.send(Update::Busy(Some("Signing in for OpenCode".into())));
                let id = integration.clone();
                let r = tokio::task::spawn_blocking(move || {
                    use ai_engineer::{opencode as oc, opencode_api as api};
                    let path = oc::find(None).ok_or("OpenCode isn't installed.")?;
                    let home = oc::home(None)?;
                    api::Server::start(&path, &home)?.connect_key(&id, &key.0)
                })
                .await
                .unwrap_or_else(|_| Err("The sign-in couldn't be done.".into()));
                self.send(Update::Busy(None));
                let recorded = r.is_ok().then(|| ai_engineer::opencode::touch_signin(None));
                self.notice(r.map(|()| {
                    let mut text = format!("Signed in to {integration} for OpenCode (for the app only; your own OpenCode is not changed).");
                    if let Some(Err(why)) = recorded {
                        text.push(' ');
                        text.push_str(&why);
                    }
                    text
                }));
                self.refresh_models();
            }
            Action::OpenCodeSignOut { integration } => {
                self.send(Update::Busy(Some("Signing out for OpenCode".into())));
                let id = integration.clone();
                let r = tokio::task::spawn_blocking(move || {
                    use ai_engineer::{opencode as oc, opencode_api as api};
                    let path = oc::find(None).ok_or("OpenCode isn't installed.")?;
                    let home = oc::home(None)?;
                    api::sign_out(&path, &home, &id)
                })
                .await
                .unwrap_or_else(|_| Err("The sign-out couldn't be done.".into()));
                self.send(Update::Busy(None));
                let recorded = r.is_ok().then(|| ai_engineer::opencode::touch_signin(None));
                self.notice(r.map(|()| {
                    let mut text = format!("Signed out of {integration} for OpenCode.");
                    if let Some(Err(why)) = recorded {
                        text.push(' ');
                        text.push_str(&why);
                    }
                    text
                }));
                self.refresh_models();
            }
            Action::DetectGame => self.send(Update::Factorio(detect_factorio())),
            Action::Wizard { input, start } => {
                if let Brain::Claude { key, .. } = &input.brain {
                    self.send(Update::Busy(Some("Checking the key with Anthropic".into())));
                    let key = key.trim().to_string();
                    let checked = tokio::task::spawn_blocking(move || {
                        ConsoleHost::new().check_anthropic_key(&key)
                    })
                    .await;
                    self.send(Update::Busy(None));
                    if let Ok(Err(KeyCheck::Rejected)) = checked {
                        self.send(Update::WizardError(
                            "Anthropic didn't accept this key.".into(),
                        ));
                        return;
                    }
                }
                self.send(Update::Busy(Some("Saving settings".into())));
                let result = tokio::task::spawn_blocking(move || {
                    let saved = commands::load_plain(&opts).ok().flatten();
                    commands::wizard_finish(&opts, &input, saved.as_ref(), false)
                })
                .await
                .unwrap_or_else(|_| Err("The settings couldn't be saved.".into()));
                self.send(Update::Busy(None));
                match result {
                    Ok(_) => {
                        self.send(Update::WizardDone);
                        self.notice(Ok("Settings saved.".into()));
                        self.refresh_models();
                        self.push_overview();
                        if start {
                            self.start();
                        }
                    }
                    Err(e) => self.send(Update::WizardError(e)),
                }
            }
        }
    }
}
