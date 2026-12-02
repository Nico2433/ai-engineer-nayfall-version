//! Milestone 1 spike: an eframe window plus a tray icon (ksni on Linux). Show / Start-Stop / Quit;
//! closing hides the window only when a StatusNotifierWatcher (a tray host) is on the session bus,
//! otherwise it minimizes. `SPIKE_EXIT_SECS=n` quits after n seconds (for headless checks).
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Shared {
    show: AtomicBool,
    quit: AtomicBool,
    running: AtomicBool,
}

#[cfg(target_os = "linux")]
mod tray {
    use super::*;
    use ksni::{Tray, menu::StandardItem};

    pub struct AieTray {
        pub shared: Arc<Shared>,
        pub ctx: egui::Context,
    }

    impl Tray for AieTray {
        fn id(&self) -> String {
            "ai-engineer-spike".into()
        }
        fn title(&self) -> String {
            "AI Engineer".into()
        }
        fn icon_name(&self) -> String {
            "applications-games".into()
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            self.shared.show.store(true, Ordering::SeqCst);
            self.ctx.request_repaint();
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            let running = self.shared.running.load(Ordering::SeqCst);
            vec![
                StandardItem {
                    label: "Show".into(),
                    activate: Box::new(|t: &mut Self| {
                        t.shared.show.store(true, Ordering::SeqCst);
                        t.ctx.request_repaint();
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: if running { "Stop" } else { "Start" }.into(),
                    activate: Box::new(|t: &mut Self| {
                        let r = t.shared.running.load(Ordering::SeqCst);
                        t.shared.running.store(!r, Ordering::SeqCst);
                        t.ctx.request_repaint();
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Quit".into(),
                    activate: Box::new(|t: &mut Self| {
                        t.shared.quit.store(true, Ordering::SeqCst);
                        t.ctx.request_repaint();
                    }),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    /// True when org.kde.StatusNotifierWatcher has an owner on the session bus (a tray host can show our item).
    pub fn has_tray_host() -> bool {
        let Ok(c) = zbus::blocking::Connection::session() else {
            return false;
        };
        let Ok(p) = zbus::blocking::fdo::DBusProxy::new(&c) else {
            return false;
        };
        p.name_has_owner("org.kde.StatusNotifierWatcher".try_into().unwrap())
            .unwrap_or(false)
    }
}

struct App {
    shared: Arc<Shared>,
    tray_host: bool,
    started: std::time::Instant,
    exit_after: Option<u64>,
    _handle: Mutex<Option<()>>,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        if self.shared.quit.load(Ordering::SeqCst)
            || self
                .exit_after
                .is_some_and(|s| self.started.elapsed().as_secs() >= s)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.shared.show.swap(false, Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        // Close button: hide when a tray host exists, minimize otherwise. Quit only through the tray (or Ctrl+Q).
        if ctx.input(|i| i.viewport().close_requested())
            && !self.shared.quit.load(Ordering::SeqCst)
            && self
                .exit_after
                .is_none_or(|s| self.started.elapsed().as_secs() < s)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.tray_host {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("AI Engineer (spike)");
            ui.label(format!("tray host: {}", self.tray_host));
            let mut running = self.shared.running.load(Ordering::SeqCst);
            if ui.checkbox(&mut running, "running").changed() {
                self.shared.running.store(running, Ordering::SeqCst);
            }
            if ui.button("Quit").clicked() {
                self.shared.quit.store(true, Ordering::SeqCst);
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

fn main() -> eframe::Result {
    let shared = Arc::new(Shared::default());
    #[cfg(target_os = "linux")]
    let tray_host = tray::has_tray_host();
    #[cfg(not(target_os = "linux"))]
    let tray_host = true;
    println!("tray_host={tray_host} core={}", engineer_core::VERSION);
    let exit_after = std::env::var("SPIKE_EXIT_SECS")
        .ok()
        .and_then(|s| s.parse().ok());
    let sh = shared.clone();
    eframe::run_native(
        "AI Engineer spike",
        eframe::NativeOptions::default(),
        Box::new(move |_cc| {
            #[cfg(target_os = "linux")]
            {
                let svc = ksni::blocking::TrayMethods::spawn(tray::AieTray {
                    shared: sh.clone(),
                    ctx: _cc.egui_ctx.clone(),
                });
                println!(
                    "tray spawn: {:?}",
                    svc.as_ref().map(|_| "ok").map_err(|e| e.to_string())
                );
                // keep the handle alive for the program's lifetime
                std::mem::forget(svc);
            }
            Ok(Box::new(App {
                shared: sh,
                tray_host,
                started: std::time::Instant::now(),
                exit_after,
                _handle: Mutex::new(None),
            }))
        }),
    )
}
