//! The AI Engineer desktop window (design A with C's wizard and next-step wording, B's tray menu, dark theme).
//! The window title is always "AI Engineer". `AIE_UI_FIXTURE=<scenario>` renders a synthetic state with no core, game, tray or
//! network behind it (see fixtures.rs); `AIE_UI_EXIT_SECS=<n>` closes the window after n seconds (for scripted starts).
//! `<program> cli <args>` (and `--help`/`--version`) runs the console program instead of opening the window (console_mode.rs).
// A window program on Windows: a double-click opens no black console window (`cli` joins the parent's console).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod console_mode;
mod fixtures;
mod icon;
mod model;
mod openai;
mod quit;
mod theme;
mod tray;
mod ui;
mod widgets;
mod wizard;
mod worker;

use eframe::egui;
use engineer_core::config::ConfigOptions;
use engineer_core::failure::Front;
use engineer_core::instance::{Claim, InstanceGuard, PORT};
use model::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;
use worker::Update;

pub const TITLE: &str = "AI Engineer";

struct Persist {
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
    /// The window was closed to the tray (the core and the tray keep running; the window is made again on Show).
    hidden: bool,
    /// The app is ending: no window is made again.
    done: bool,
}

impl Persist {
    fn open_wizard(&mut self) {
        let look = ui::open_wizard(&mut self.ui, &self.view);
        self.send(look);
    }

    /// Start/Stop from the tray. True when that opened the setup wizard, so the window has to show.
    fn toggle_run(&mut self) -> bool {
        if self.view.run != RunState::Stopped {
            self.send(Action::Stop);
        } else if self.view.overview.needs_setup {
            self.open_wizard();
            return true;
        } else {
            self.send(Action::Start);
        }
        false
    }

    /// What the core tells the window changes the view; this is the one place that decides how.
    fn apply(&mut self, update: Update) {
        match update {
            Update::Event(e, at) => self.view.apply(&e, &at),
            Update::Overview(o) => {
                self.view.overview = *o;
                if !self.wizard_offered && self.view.overview.needs_setup && !self.fixture {
                    self.wizard_offered = true;
                    self.open_wizard();
                }
                self.wizard_offered = true;
            }
            Update::Notice(n) => self.view.notice = Some(n),
            Update::Logs(l) => self.view.logs = l,
            Update::Found(f) => self.view.found = f,
            Update::Factorio(f) => self.view.factorio = f,
            Update::Busy(b) => self.view.busy = b,
            Update::SelfUpdate(su) => self.view.self_update = su,
            Update::Mod(m) => self.view.mod_status = Some(m),
            Update::Release(t) => {
                self.view.update = Some(t);
                self.view.update_checked = Some(Instant::now());
            }
            Update::Error(e) => {
                self.view.error = Some(Banner {
                    time: "now".into(),
                    text: e,
                    no_mod: false,
                })
            }
            Update::Stopped => self.view.stopped(),
            Update::CoreGone => self.view.core_gone(),
            Update::WizardDone => self.ui.wizard = None,
            Update::OpenCode(info) => {
                // (The provider list asked for before stays: it is only asked again on request.)
                let kept = std::mem::take(&mut self.view.opencode.integrations);
                self.view.opencode = OpenCodeInfo {
                    integrations: kept,
                    ..info
                };
            }
            Update::OpenCodeProviders(list) => self.view.opencode.integrations = list,
            Update::Models {
                target,
                url,
                result,
                note,
            } => match target {
                ModelsTarget::Wizard => {
                    if let Some(w) = &mut self.ui.wizard {
                        w.got_models(result);
                        w.openai.note = note;
                    }
                }
                ModelsTarget::Page => {
                    self.ui.openai.got_models(result);
                    self.ui.openai.note = note;
                }
                ModelsTarget::LocalPage(api) => self.ui.server.models.got(api, url, result),
                ModelsTarget::LocalWizard(api) => {
                    if let Some(w) = &mut self.ui.wizard {
                        w.local_models.got(api, url, result);
                    }
                }
            },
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
                Action::RestartIntoUpdate => {
                    if let Some(p) = self.view.self_update.restart.clone() {
                        *RESTART_INTO.lock().unwrap() = Some(p);
                        self.shared.quit.store(true, Ordering::SeqCst);
                    }
                }
                other => {
                    // (A fixture has no core to ask.)
                    self.send(other);
                }
            }
        }
        let _ = ctx;
    }

    /// While no window exists: keep the view current, answer the tray's Start/Stop. True when a window is wanted.
    fn tick_hidden(&mut self) -> bool {
        if let Some(t) = &self.tray {
            t.poll();
        }
        self.drain();
        self.shared
            .running
            .store(self.view.run != RunState::Stopped, Ordering::SeqCst);
        let mut show = self.shared.show.swap(false, Ordering::SeqCst)
            || self.guard.as_ref().is_some_and(|g| g.take_show_request());
        if self.shared.toggle.swap(false, Ordering::SeqCst) {
            show |= self.toggle_run();
        }
        show
    }
}

/// What the window shows before the core's first answer (which says so when the settings can't be read).
fn first_view(opts: &ConfigOptions) -> ViewState {
    let overview = ai_engineer::commands::overview(opts, &Default::default())
        .unwrap_or_else(|_| ai_engineer::commands::Overview::empty());
    ViewState::new(engineer_core::VERSION, overview)
}

/// `ai-engineer stop` ends the window as the tray's Quit does.
fn quit_when_asked(guard: &InstanceGuard, shared: Arc<tray::Shared>) {
    guard.on_stop(move || {
        shared.command(tray::Cmd::Quit);
        shared.repaint();
    });
}

/// Waits (bounded) for the core to say its turns are over. True when it did.
fn wait_stopped(rx: &Receiver<Update>) -> bool {
    let end = Instant::now() + worker::STOP_WAIT;
    loop {
        match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(Update::Stopped | Update::CoreGone) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
}

/// The app is ending: the core is told to stop its turns and kill its children (bounded wait), then the state is dropped (the
/// tray icon with it). Whatever still hangs is ended by the watchdog (`quit::arm`).
fn shutdown(p: Persist) {
    if p.tx.is_some() {
        p.send(Action::Stop);
        if let Some(rx) = &p.rx {
            wait_stopped(rx);
        }
        // (What didn't end in that time goes with the process.)
        engineer_core::cli::proc::kill_all();
    }
    drop(p);
}

/// What the window's close button does.
#[derive(Debug, PartialEq)]
enum CloseRequest {
    /// Close and end the app (a fixture has nothing to keep running).
    Proceed,
    /// Close the native window, keep the core and the tray, make a window again on Show.
    ToTray,
    /// No tray: minimize.
    Minimize,
}

/// With a tray the native window really closes, on every platform: Wayland can't hide one, and on Windows a hidden window gets no
/// redraws, so its frames never run and the tray's clicks (Quit, Show, Start/Stop) were never read. The hidden loop in `main`
/// reads them instead (`tray::idle` dispatches the tray's messages on Windows).
fn close_request(fixture: bool, tray_host: bool) -> CloseRequest {
    match (fixture, tray_host) {
        (true, _) => CloseRequest::Proceed,
        (_, false) => CloseRequest::Minimize,
        (_, true) => CloseRequest::ToTray,
    }
}

/// The eframe side of one window: runs `Persist.update`, and hands the state back when the window is dropped.
struct Window {
    p: Option<Persist>,
    slot: std::rc::Rc<std::cell::RefCell<Option<Persist>>>,
}

impl eframe::App for Window {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(p) = &mut self.p {
            *p.shared.ctx.lock().unwrap() = Some(ctx.clone());
            p.update(ctx);
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        *self.slot.borrow_mut() = self.p.take();
    }
}

impl Persist {
    fn update(&mut self, ctx: &egui::Context) {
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
            self.done = true;
            quit::arm();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let asked_to_show = self.shared.show.swap(false, Ordering::SeqCst)
            || self.guard.as_ref().is_some_and(|g| g.take_show_request());
        if asked_to_show {
            self.shared.reminimize.store(false, Ordering::SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if self.shared.toggle.swap(false, Ordering::SeqCst) && self.toggle_run() {
            self.shared.reminimize.store(false, Ordering::SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // The close button: to the tray when there is one, minimize when there isn't. A fixture just closes.
        if ctx.input(|i| i.viewport().close_requested()) && !quitting {
            match close_request(self.fixture, self.tray_host) {
                CloseRequest::Proceed => self.done = true,
                // The native window really closes (Wayland can't hide one); the core and the tray go on.
                CloseRequest::ToTray => self.hidden = true,
                CloseRequest::Minimize => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            }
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
    let asked = fixtures::arg_value("--size", "AIE_UI_SIZE");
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

/// The single-instance port (`AIE_UI_PORT` is for scripted tests next to a running copy).
fn port() -> u16 {
    std::env::var("AIE_UI_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(PORT)
}

fn exit_after() -> Option<u64> {
    std::env::var("AIE_UI_EXIT_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
}

/// The newer version to start in this one's place: saved by an earlier run, with updates on automatic.
fn saved_newer(opts: &ConfigOptions) -> Option<std::path::PathBuf> {
    use engineer_core::settings::{UpdatePolicy, load_app_settings};
    use engineer_core::updater_appimage::{running_single_file, saved_for_start};
    if load_app_settings(opts).updates != UpdatePolicy::Auto {
        return None;
    }
    let (running, kind) = running_single_file()?;
    let key = engineer_core::updater::UPDATE_PUBLIC_KEY;
    saved_for_start(kind, key, &running, engineer_core::VERSION)
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(console_args) = console_mode::wanted(&args) {
        console_mode::run(console_args);
    }
    Front::Window.set();
    let fixture = fixtures::from_env();
    let live = fixture.is_none();
    let opts = ConfigOptions::default();
    // The reads made here, before the worker has its sink: what they have to say goes to the log.
    let read = ConfigOptions {
        warn: Some(Arc::new(|line| {
            engineer_core::applog::append(&ConfigOptions::default(), line)
        })),
        ..opts.clone()
    };
    // One window per computer: a second start asks the first to show itself, then ends.
    let mut guard = None;
    if live {
        // (A copy already running wrote the token this user's second start must show.)
        let running_token = engineer_core::settings::read_stop_token(&read);
        if running_token
            .as_deref()
            .is_some_and(|t| engineer_core::instance::request_show(port(), t).unwrap_or(false))
        {
            return Ok(());
        }
        match engineer_core::settings::claim_app(&read, port()) {
            Claim::Other => {
                let running = "AI Engineer is already running (in the console or another window).";
                // (A start from the launcher has no terminal.)
                engineer_core::applog::append(&opts, running);
                eprintln!("{running}");
                return Ok(());
            }
            Claim::Held(g) => guard = Some(g),
            Claim::Foreign => {}
        }
        // Coding CLIs end with the app after a panic too, and what an app that was killed left behind is removed.
        engineer_core::cli::proc::install_panic_hook();
        engineer_core::cli::proc::remove_stale(&std::env::temp_dir());
    }
    if live && let Some(newer) = saved_newer(&read) {
        // (The new one takes the single-instance place.)
        drop(guard.take());
        let vars = engineer_core::paths::process_vars();
        if engineer_core::updater_appimage::relaunch_command(&newer, &vars)
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }
    // The login start follows the version that is running (not a development build's, under target/).
    if live && !cfg!(debug_assertions) {
        engineer_core::settings::renew_start_with_os(&read);
    }
    // Linux: the launcher and icons a Wayland taskbar finds the icon from (not for a development build, which would
    // register a path under target/; `ai-engineer integrate` does it on demand).
    #[cfg(target_os = "linux")]
    if live
        && (!cfg!(debug_assertions) || flag("--integrate", "AIE_INTEGRATE"))
        && let Ok(app) = engineer_core::integration::desktop_program()
    {
        engineer_core::integration::ensure(&opts, &app);
    }
    let tray_host = live && (tray::has_host() || flag("--tray-host", "AIE_UI_TRAY_HOST"));
    let slot: std::rc::Rc<std::cell::RefCell<Option<Persist>>> = Default::default();
    let mut fixture = fixture;
    let mut guard = guard;
    let mut result;
    loop {
        let viewport = egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_app_id("ai-engineer")
            .with_icon(icon::window())
            .with_inner_size(window_size())
            .with_min_inner_size([720.0, 480.0]);
        let (fx, gd, slot2, opts) = (fixture.take(), guard.take(), slot.clone(), opts.clone());
        let read = read.clone();
        result = eframe::run_native(
            TITLE,
            eframe::NativeOptions {
                viewport,
                ..Default::default()
            },
            Box::new(move |cc| {
                theme::apply(&cc.egui_ctx);
                if let Some(mut p) = slot2.borrow_mut().take() {
                    // A window made again after a close to the tray: the same core, tray and state.
                    p.hidden = false;
                    p.started = Instant::now();
                    return Ok(Box::new(Window {
                        p: Some(p),
                        slot: slot2.clone(),
                    }));
                }
                let shared = Arc::new(tray::Shared::default());
                if let Some(g) = &gd {
                    *shared.second_start.lock().unwrap() = Some(g.show_flag());
                    quit_when_asked(g, shared.clone());
                }
                *shared.ctx.lock().unwrap() = Some(cc.egui_ctx.clone());
                let (view, ui, tx, rx, tray_handle) = match fx {
                    Some((_, mut view, ui)) => {
                        // (A fixture has no tray; --tray-host says to draw as if there were one.)
                        view.tray_host = flag("--tray-host", "AIE_UI_TRAY_HOST");
                        (view, ui, None, None, None)
                    }
                    None => {
                        let (tx, rx) = worker::spawn(cc.egui_ctx.clone(), opts.clone());
                        let tray_handle = tray::start(shared.clone(), &cc.egui_ctx, &opts);
                        let mut view = first_view(&read);
                        view.tray_host = tray_host;
                        (view, ui::UiState::new(), Some(tx), Some(rx), tray_handle)
                    }
                };
                let fixture_mode = tx.is_none();
                Ok(Box::new(Window {
                    p: Some(Persist {
                        view,
                        ui,
                        tx,
                        rx,
                        shared,
                        tray: tray_handle,
                        guard: gd,
                        tray_host,
                        fixture: fixture_mode,
                        wizard_offered: false,
                        started: Instant::now(),
                        exit_after: exit_after(),
                        hidden: false,
                        done: false,
                    }),
                    slot: slot2.clone(),
                }))
            }),
        );
        // Closed to the tray: wait, with the core and the tray running, until a window is asked for (or Quit).
        let Some(mut p) = slot.borrow_mut().take() else {
            break;
        };
        if !(p.hidden && !p.done && result.is_ok()) {
            shutdown(p);
            break;
        }
        let quit = loop {
            tray::idle(Duration::from_millis(150));
            let show = p.tick_hidden();
            let quit = p.shared.quit.load(Ordering::SeqCst);
            if quit || show {
                break quit;
            }
        };
        if quit {
            quit::arm();
            shutdown(p);
            break;
        }
        *slot.borrow_mut() = Some(p);
    }
    // A window program has no console to print to: a window that can't be opened (no OpenGL 2 driver, say) is told in a box.
    #[cfg(windows)]
    if live && let Err(e) = &result {
        console_mode::error_box(&format!(
            "AI Engineer couldn't open its window.\n\n{e}\n\nThe console still works: start this program as `cli --help`."
        ));
    }
    if live {
        finish();
    }
    result
}

/// What is done once the app has ended (also by the Quit watchdog, if the window never got to it): an update the user chose to
/// restart into is started once this process (and its single-instance guard) is gone.
pub(crate) fn finish() {
    if let Some(p) = RESTART_INTO.lock().unwrap().take() {
        let vars = engineer_core::paths::process_vars();
        let _ = engineer_core::updater_appimage::relaunch_command(&p, &vars).spawn();
    }
}

/// The saved AppImage to start when this window has quit (set by "Restart now").
static RESTART_INTO: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

#[cfg(test)]
mod tests;
