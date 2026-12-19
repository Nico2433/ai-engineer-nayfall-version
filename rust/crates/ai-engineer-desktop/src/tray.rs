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
    /// The current window's context, so the tray can wake it (None while the window is closed to the tray).
    pub ctx: std::sync::Mutex<Option<egui::Context>>,
}

/// What a click on the tray asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    Show,
    Toggle,
    Quit,
}

impl Shared {
    /// Records a tray click: the window (or the hidden loop in main.rs) reads the flags.
    pub fn command(&self, cmd: Cmd) {
        let flag = match cmd {
            Cmd::Show => &self.show,
            Cmd::Toggle => &self.toggle,
            Cmd::Quit => &self.quit,
        };
        flag.store(true, Ordering::SeqCst);
    }

    #[cfg(target_os = "linux")]
    pub fn repaint(&self) {
        if let Some(c) = &*self.ctx.lock().unwrap() {
            c.request_repaint();
        }
    }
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
        let _ = ctx;
        linux::spawn(shared);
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
    /// Windows: the menu's clicks arrive on channels this reads (from the window's frames, or from `idle` while the window is closed).
    pub fn poll(&self) {
        #[cfg(windows)]
        self.win.poll();
    }
}

/// Waits up to `d` while no window exists. On Windows the tray icon's window lives on this thread and only gets its clicks when
/// its messages are dispatched (a hidden window gets no redraws, so its frames never run: that was Quit, Show and Start/Stop
/// doing nothing); elsewhere the tray has threads of its own.
pub fn idle(d: std::time::Duration) {
    #[cfg(windows)]
    windows_tray::pump(d);
    #[cfg(not(windows))]
    std::thread::sleep(d);
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use ksni::{Tray as KsniTray, menu::StandardItem};

    pub struct AieTray {
        shared: Arc<Shared>,
    }

    impl KsniTray for AieTray {
        fn id(&self) -> String {
            "ai-engineer".into()
        }
        fn title(&self) -> String {
            "AI Engineer".into()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            let (width, height, data) = crate::icon::tray_argb();
            vec![ksni::Icon {
                width,
                height,
                data,
            }]
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            self.shared.show.store(true, Ordering::SeqCst);
            self.shared.repaint();
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            let running = self.shared.running.load(Ordering::SeqCst);
            let item = |label: &str, f: fn(&mut AieTray)| -> ksni::MenuItem<AieTray> {
                StandardItem {
                    label: label.into(),
                    activate: Box::new(move |t: &mut AieTray| {
                        f(t);
                        t.shared.repaint();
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

    pub fn spawn(shared: Arc<Shared>) {
        let tray = AieTray { shared };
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
    use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct WindowsTray {
        _icon: TrayIcon,
        shared: Arc<Shared>,
        show: MenuItem,
        toggle: MenuItem,
        quit: MenuItem,
    }

    /// The app icon (white gear, thin dark outline, transparent): it reads on light and dark taskbars.
    fn icon() -> Option<Icon> {
        let (rgba, w, h) = crate::icon::tray_rgba();
        Icon::from_rgba(rgba, w, h).ok()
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
                    self.shared.command(Cmd::Show);
                } else if e.id == *self.toggle.id() {
                    self.shared.command(Cmd::Toggle);
                } else if e.id == *self.quit.id() {
                    self.shared.command(Cmd::Quit);
                }
            }
            // (Every mouse move over the icon is an event too: read them all so none pile up; a double click shows the window.)
            while let Ok(e) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } = e
                {
                    self.shared.command(Cmd::Show);
                }
            }
        }
    }

    /// Dispatches this thread's window messages (the tray icon's) for up to `d`.
    pub fn pump(d: std::time::Duration) {
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
            TranslateMessage,
        };
        let end = std::time::Instant::now() + d;
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            // SAFETY: plain Win32 calls on this thread's own queue, with a zeroed MSG PeekMessageW fills in.
            unsafe {
                MsgWaitForMultipleObjects(None, false, left.as_millis() as u32, QS_ALLINPUT);
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if left.is_zero() || std::time::Instant::now() >= end {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tray_command_sets_only_its_own_flag() {
        for (cmd, want) in [
            (Cmd::Show, (true, false, false)),
            (Cmd::Toggle, (false, true, false)),
            (Cmd::Quit, (false, false, true)),
        ] {
            let s = Shared::default();
            s.command(cmd);
            let got = (
                s.show.load(Ordering::SeqCst),
                s.toggle.load(Ordering::SeqCst),
                s.quit.load(Ordering::SeqCst),
            );
            assert_eq!(got, want, "{cmd:?}");
        }
    }
}
