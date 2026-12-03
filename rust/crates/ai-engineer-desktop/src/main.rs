//! The AI Engineer desktop window (design A with C's wizard and next-step wording, B's tray menu, dark theme).
//! The window title is always "AI Engineer". `AIE_UI_FIXTURE=<scenario>` renders a synthetic state with no core, game, tray or
//! network behind it (see fixtures.rs); `AIE_UI_EXIT_SECS=<n>` closes the window after n seconds (for scripted starts).
mod fixtures;
mod model;
mod theme;
mod tray;
mod ui;
mod widgets;
mod wizard;
mod worker;

use eframe::egui;
use engineer_core::config::ConfigOptions;
use engineer_core::instance::{Claim, InstanceGuard, PORT};
use model::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;
use worker::Update;

pub const TITLE: &str = "AI Engineer";

struct App {
    view: ViewState,
    ui: ui::UiState,
    tx: Option<UnboundedSender<Action>>,
    rx: Option<Receiver<Update>>,
    shared: Arc<tray::Shared>,
    tray: Option<tray::Tray>,
    guard: Option<InstanceGuard>,
    tray_host: bool,
    fixture: bool,
    /// The wizard opens by itself once, when the first look at the settings finds no model set up.
    wizard_offered: bool,
    started: Instant,
    exit_after: Option<u64>,
}

impl App {
    /// What the core tells the window changes the view; this is the one place that decides how.
    fn apply(&mut self, update: Update) {
        match update {
            Update::Event(e, at) => self.view.apply(&e, &at),
            Update::Overview(o) => {
                self.view.overview = *o;
                if !self.wizard_offered && self.view.overview.needs_setup && !self.fixture {
                    self.wizard_offered = true;
                    self.ui.wizard = Some(wizard::Wizard::new(&self.view));
                    self.send(Action::DetectGame);
                }
                self.wizard_offered = true;
            }
            Update::Notice(n) => self.view.notice = Some(n),
            Update::Logs(l) => self.view.logs = l,
            Update::Found(f) => self.view.found = f,
            Update::Factorio(f) => self.view.factorio = f,
            Update::Busy(b) => self.view.busy = b,
            Update::SelfUpdate(su) => self.view.self_update = su,
            Update::Release(t) => {
                self.view.update = Some(t);
                self.view.update_checked = Some(Instant::now());
            }
            Update::Error(e) => {
                self.view.error = Some(Banner {
                    time: "now".into(),
                    text: e,
                })
            }
            Update::Stopped => self.view.stopped(),
            Update::WizardDone => self.ui.wizard = None,
            Update::WizardError(e) => {
                if let Some(w) = &mut self.ui.wizard {
                    w.error = Some(e);
                }
            }
        }
    }

    fn send(&self, a: Action) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(a);
        }
    }

    fn drain(&mut self) {
        let updates: Vec<Update> = match &self.rx {
            Some(rx) => rx.try_iter().collect(),
            None => vec![],
        };
        for u in updates {
            self.apply(u);
        }
    }

    fn dispatch(&mut self, ctx: &egui::Context, actions: Vec<Action>) {
        for a in actions {
            match a {
                Action::Quit => self.shared.quit.store(true, Ordering::SeqCst),
                Action::DismissError => self.view.error = None,
                other => {
                    // (A fixture has no core to ask.)
                    self.send(other);
                }
            }
        }
        let _ = ctx;
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if std::env::var("AIE_UI_TRACE").is_ok() {
            eprintln!("frame at {:?}", self.started.elapsed());
        }
        self.drain();
        if let Some(t) = &self.tray {
            t.poll();
        }
        self.shared
            .running
            .store(self.view.run != RunState::Stopped, Ordering::SeqCst);
        let quitting = self.shared.quit.load(Ordering::SeqCst)
            || self
                .exit_after
                .is_some_and(|s| self.started.elapsed().as_secs() >= s);
        if quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let asked_to_show = self.shared.show.swap(false, Ordering::SeqCst)
            || self.guard.as_ref().is_some_and(|g| g.take_show_request());
        if asked_to_show {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if self.shared.toggle.swap(false, Ordering::SeqCst) {
            if self.view.run == RunState::Stopped {
                if self.view.overview.needs_setup {
                    self.ui.wizard = Some(wizard::Wizard::new(&self.view));
                    self.send(Action::DetectGame);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                } else {
                    self.send(Action::Start);
                }
            } else {
                self.send(Action::Stop);
            }
        }
        // The close button: hide to the tray when there is one, minimize when there isn't. A fixture just closes.
        if ctx.input(|i| i.viewport().close_requested()) && !quitting && !self.fixture {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(if self.tray_host {
                egui::ViewportCommand::Visible(false)
            } else {
                egui::ViewportCommand::Minimized(true)
            });
        }
        theme::apply(ctx);
        let actions = ui::show(ctx, &mut self.ui, &self.view);
        self.dispatch(ctx, actions);
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

fn flag(arg: &str, var: &str) -> bool {
    std::env::args().any(|a| a == arg)
        || std::env::var(var).is_ok_and(|v| !v.is_empty() && v != "0")
}

/// The window's first size: `--size WxH` or `AIE_UI_SIZE=WxH` (never below the 720x480 minimum), else 900x600.
fn window_size() -> [f32; 2] {
    let args: Vec<String> = std::env::args().collect();
    let asked = args
        .iter()
        .position(|a| a == "--size")
        .and_then(|i| args.get(i + 1).cloned())
        .or_else(|| {
            args.iter()
                .find_map(|a| a.strip_prefix("--size=").map(String::from))
        })
        .or_else(|| std::env::var("AIE_UI_SIZE").ok());
    asked
        .and_then(|s| {
            let (w, h) = s.split_once(['x', 'X'])?;
            Some([
                w.trim().parse::<f32>().ok()?.max(720.0),
                h.trim().parse::<f32>().ok()?.max(480.0),
            ])
        })
        .unwrap_or([900.0, 600.0])
}

fn exit_after() -> Option<u64> {
    std::env::var("AIE_UI_EXIT_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
}

fn main() -> eframe::Result {
    let fixture = fixtures::from_env();
    let live = fixture.is_none();
    let opts = ConfigOptions::default();
    // One window per computer: a second start asks the first to show itself, then ends.
    let mut guard = None;
    if live {
        let token = engineer_core::settings::make_stop_token(&opts).ok();
        match engineer_core::instance::claim_instance_with(PORT, token.clone()) {
            Claim::Other => {
                // The token is the one the running copy wrote for this user.
                let shown = token
                    .as_deref()
                    .and_then(|_| engineer_core::settings::read_stop_token(&opts))
                    .is_some_and(|t| {
                        engineer_core::instance::request_show(PORT, &t).unwrap_or(false)
                    });
                if !shown {
                    eprintln!("AI Engineer is already running (in the console or another window).");
                }
                return Ok(());
            }
            Claim::Held(g) => guard = Some(g),
            Claim::Foreign => {}
        }
    }
    let viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_app_id("ai-engineer")
        .with_inner_size(window_size())
        .with_min_inner_size([720.0, 480.0]);
    let tray_host = live && tray::has_host();
    let result = eframe::run_native(
        TITLE,
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx);
            let shared = Arc::new(tray::Shared::default());
            let (view, ui, tx, rx, tray_handle) = match fixture {
                Some((_, mut view, ui)) => {
                    // (A fixture has no tray; --tray-host says to draw as if there were one.)
                    view.tray_host = flag("--tray-host", "AIE_UI_TRAY_HOST");
                    (view, ui, None, None, None)
                }
                None => {
                    let (tx, rx) = worker::spawn(cc.egui_ctx.clone(), opts.clone());
                    let tray_handle = tray::start(shared.clone(), &cc.egui_ctx);
                    let overview = ai_engineer::commands::overview(&opts, &Default::default())
                        .unwrap_or_else(|_| fixtures::empty_overview());
                    let mut view = ViewState::new(engineer_core::VERSION, overview);
                    view.tray_host = tray_host;
                    (view, ui::UiState::new(), Some(tx), Some(rx), tray_handle)
                }
            };
            let fixture_mode = tx.is_none();
            Ok(Box::new(App {
                view,
                ui,
                tx,
                rx,
                shared,
                tray: tray_handle,
                guard,
                tray_host,
                fixture: fixture_mode,
                wizard_offered: false,
                started: Instant::now(),
                exit_after: exit_after(),
            }))
        }),
    );
    // An update (or rollback) waiting is put in place by the staged copy once this process has ended.
    if live {
        engineer_core::updater::spawn_pending_switch(&ConfigOptions::default());
    }
    result
}

#[cfg(test)]
mod tests;
