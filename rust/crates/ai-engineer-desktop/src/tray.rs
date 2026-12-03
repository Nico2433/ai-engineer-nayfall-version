//! The tray menu (Show, Start/Stop, Quit): `ksni` (StatusNotifierItem) on Linux, `tray-icon` on Windows. Clicks set flags the
//! window reads on its next frame; the window sets `running` so the menu says Start or Stop. Closing the window hides it
//! only when a tray host exists (checked at start); without one the window minimizes and Quit is in the window.
use eframe::egui;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub struct Shared {
    pub show: AtomicBool,
    pub quit: AtomicBool,
    /// The tray's Start/Stop was clicked: the window does the start or the stop.
    pub toggle: AtomicBool,
    /// The app is running (so the menu says Stop).
    pub running: AtomicBool,
}

/// Whether anything can show a tray icon here.
pub fn has_host() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::has_tray_host()
    }
    #[cfg(windows)]
    {
        true
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        false
    }
}

/// The tray for the life of the window (None where there is none).
pub struct Tray {
    #[cfg(windows)]
    win: windows_tray::WindowsTray,
}

pub fn start(shared: Arc<Shared>, ctx: &egui::Context) -> Option<Tray> {
    #[cfg(target_os = "linux")]
    {
        linux::spawn(shared, ctx);
        None
    }
    #[cfg(windows)]
    {
        let _ = ctx;
        windows_tray::WindowsTray::new(shared).map(|win| Tray { win })
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (shared, ctx);
        None
    }
}

impl Tray {
    /// Windows: the menu's clicks arrive on a channel the window polls.
    pub fn poll(&self) {
        #[cfg(windows)]
        self.win.poll();
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use ksni::{Tray as KsniTray, menu::StandardItem};

    pub struct AieTray {
        shared: Arc<Shared>,
        ctx: egui::Context,
    }

    impl KsniTray for AieTray {
        fn id(&self) -> String {
            "ai-engineer".into()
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
            let item = |label: &str, f: fn(&mut AieTray)| -> ksni::MenuItem<AieTray> {
                StandardItem {
                    label: label.into(),
                    activate: Box::new(move |t: &mut AieTray| {
                        f(t);
                        t.ctx.request_repaint();
                    }),
                    ..Default::default()
                }
                .into()
            };
            vec![
                item("Show", |t| t.shared.show.store(true, Ordering::SeqCst)),
                item(if running { "Stop" } else { "Start" }, |t| {
                    t.shared.toggle.store(true, Ordering::SeqCst)
                }),
                item("Quit", |t| t.shared.quit.store(true, Ordering::SeqCst)),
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

    pub fn spawn(shared: Arc<Shared>, ctx: &egui::Context) {
        let tray = AieTray {
            shared,
            ctx: ctx.clone(),
        };
        match ksni::blocking::TrayMethods::spawn(tray) {
            // The handle stays for the life of the process.
            Ok(handle) => std::mem::forget(handle),
            Err(e) => eprintln!("tray: {e}"),
        }
    }
}

#[cfg(windows)]
mod windows_tray {
    use super::*;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

    pub struct WindowsTray {
        _icon: TrayIcon,
        shared: Arc<Shared>,
        show: MenuItem,
        toggle: MenuItem,
        quit: MenuItem,
    }

    /// A 32x32 orange square with a dark "A": drawn here, no image file to ship.
    fn icon() -> Option<Icon> {
        let mut rgba = Vec::with_capacity(32 * 32 * 4);
        for y in 0..32i32 {
            for x in 0..32i32 {
                let letter = (8..24).contains(&y)
                    && ((x - 16).abs() <= (y - 8) / 2 + 1 && (x - 16).abs() >= (y - 8) / 2 - 1
                        || (y == 18 && (x - 16).abs() <= 5));
                let c: [u8; 4] = if letter {
                    [0x1a, 0x12, 0x06, 0xff]
                } else {
                    [0xf0, 0xa0, 0x30, 0xff]
                };
                rgba.extend_from_slice(&c);
            }
        }
        Icon::from_rgba(rgba, 32, 32).ok()
    }

    impl WindowsTray {
        pub fn new(shared: Arc<Shared>) -> Option<WindowsTray> {
            let (show, toggle, quit) = (
                MenuItem::new("Show", true, None),
                MenuItem::new("Start", true, None),
                MenuItem::new("Quit", true, None),
            );
            let menu = Menu::new();
            menu.append_items(&[&show, &toggle, &quit]).ok()?;
            let built = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("AI Engineer")
                .with_icon(icon()?)
                .build()
                .ok()?;
            Some(WindowsTray {
                _icon: built,
                shared,
                show,
                toggle,
                quit,
            })
        }

        pub fn poll(&self) {
            self.toggle
                .set_text(if self.shared.running.load(Ordering::SeqCst) {
                    "Stop"
                } else {
                    "Start"
                });
            while let Ok(e) = MenuEvent::receiver().try_recv() {
                if e.id == *self.show.id() {
                    self.shared.show.store(true, Ordering::SeqCst);
                } else if e.id == *self.toggle.id() {
                    self.shared.toggle.store(true, Ordering::SeqCst);
                } else if e.id == *self.quit.id() {
                    self.shared.quit.store(true, Ordering::SeqCst);
                }
            }
        }
    }
}
