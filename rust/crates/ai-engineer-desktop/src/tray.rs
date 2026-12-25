//! The tray menu (Show, Start/Stop, Quit): `ksni` (StatusNotifierItem) on Linux, `tray-icon` on Windows. Clicks set flags the
//! window reads on its next frame; the window sets `running` so the menu says Start or Stop. Closing the window hides it
//! only when a tray host exists (checked at start); without one the window minimizes and Quit is in the window.
use eframe::egui;
use engineer_core::config::ConfigOptions;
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
    /// A second start asked this copy to show its window (the guard's flag, only looked at here; the window clears it).
    pub second_start: std::sync::Mutex<Option<Arc<AtomicBool>>>,
    /// The waker restored a minimized window for a command that needs no window (Start/Stop): it goes back to minimized.
    pub reminimize: AtomicBool,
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
    /// Wakes the window's event loop (a click the tray handled may be waiting for a frame to be acted on).
    pub fn repaint(&self) {
        if let Some(c) = &*self.ctx.lock().unwrap() {
            c.request_repaint();
        }
    }

    /// Records a tray click: the window (or the hidden loop in main.rs) reads the flags.
    pub fn command(&self, cmd: Cmd) {
        let flag = match cmd {
            Cmd::Show => &self.show,
            Cmd::Toggle => &self.toggle,
            Cmd::Quit => &self.quit,
        };
        flag.store(true, Ordering::SeqCst);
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

pub fn start(shared: Arc<Shared>, ctx: &egui::Context, opts: &ConfigOptions) -> Option<Tray> {
    #[cfg(target_os = "linux")]
    {
        let _ = ctx;
        linux::spawn(shared, opts);
        None
    }
    #[cfg(windows)]
    {
        let _ = ctx;
        match windows_tray::WindowsTray::new(shared) {
            Ok(win) => Some(Tray { win }),
            Err(e) => {
                engineer_core::applog::append(opts, &format!("tray: {e}"));
                None
            }
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (shared, ctx, opts);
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
            self.shared.command(Cmd::Show);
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
                item("Show", |t| t.shared.command(Cmd::Show)),
                item(if running { "Stop" } else { "Start" }, |t| {
                    t.shared.command(Cmd::Toggle)
                }),
                item("Quit", |t| t.shared.command(Cmd::Quit)),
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

    pub fn spawn(shared: Arc<Shared>, opts: &ConfigOptions) {
        let tray = AieTray { shared };
        match ksni::blocking::TrayMethods::spawn(tray) {
            // The handle stays for the life of the process.
            Ok(handle) => std::mem::forget(handle),
            Err(e) => engineer_core::applog::append(opts, &format!("tray: {e}")),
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
        toggle: MenuItem,
    }

    /// The app icon (white gear, thin dark outline, transparent): it reads on light and dark taskbars.
    fn icon() -> Option<Icon> {
        let (rgba, w, h) = crate::icon::tray_rgba();
        Icon::from_rgba(rgba, w, h).ok()
    }

    impl WindowsTray {
        pub fn new(shared: Arc<Shared>) -> Result<WindowsTray, String> {
            let (show, toggle, quit) = (
                MenuItem::new("Show", true, None),
                MenuItem::new("Start", true, None),
                MenuItem::new("Quit", true, None),
            );
            let menu = Menu::new();
            menu.append_items(&[&show, &toggle, &quit])
                .map_err(|e| e.to_string())?;
            let built = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("AI Engineer")
                .with_icon(icon().ok_or("its icon couldn't be made")?)
                .build()
                .map_err(|e| e.to_string())?;
            // The clicks are taken where they arrive (this thread, inside the tray window's message handling) and the window's
            // loop is woken: after the tray's own pop-up menu closed, a shown window's frames could stop until the next
            // mouse movement, so Quit sat unread (tested on Windows 11).
            let ids = (show.id().clone(), toggle.id().clone(), quit.id().clone());
            let s = shared.clone();
            MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
                let cmd = if e.id == ids.0 {
                    Cmd::Show
                } else if e.id == ids.1 {
                    Cmd::Toggle
                } else if e.id == ids.2 {
                    Cmd::Quit
                } else {
                    return;
                };
                s.command(cmd);
                s.repaint();
            }));
            let s = shared.clone();
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if let TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } = e
                {
                    s.command(Cmd::Show);
                    s.repaint();
                }
            }));
            start_waker(shared.clone());
            Ok(WindowsTray {
                _icon: built,
                shared,
                toggle,
            })
        }

        pub fn poll(&self) {
            self.toggle
                .set_text(if self.shared.running.load(Ordering::SeqCst) {
                    "Stop"
                } else {
                    "Start"
                });
        }
    }

    /// While a window is minimized Windows sends it no WM_PAINT, and after the taskbar's flyout or the tray menu was used a shown
    /// window may draw no frame either (tested on Windows 11), so the frames that read the tray's commands, a second start's
    /// request and the worker's updates would not run. This thread does what a frame needs, through the OS:
    /// - a pending command (Show, Start/Stop, Quit, or a second start): a minimized window is restored first (Show and a second
    ///   start: SW_RESTORE and foreground; Start/Stop and Quit: SW_RESTORE only, and Start/Stop's window goes back to
    ///   minimized unless the frame opened the wizard), then the frame is forced (`RedrawWindow` UPDATENOW sends WM_PAINT
    ///   at once to the window's thread); Quit also arms the watchdog so the app ends even if no frame ever comes;
    /// - a minimized window gets a frame every `DRAIN` so the worker's updates are read (the channel can't pile up for hours).
    fn start_waker(shared: Arc<Shared>) {
        const DRAIN: std::time::Duration = std::time::Duration::from_secs(2);
        let _ = std::thread::Builder::new()
            .name("ai-engineer-tray-waker".into())
            .spawn(move || {
                let mut last = std::time::Instant::now();
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    let quit = shared.quit.load(Ordering::SeqCst);
                    let second = shared
                        .second_start
                        .lock()
                        .unwrap()
                        .as_ref()
                        .is_some_and(|f| f.load(Ordering::SeqCst));
                    let focus = shared.show.load(Ordering::SeqCst) || second;
                    let pending = focus || quit || shared.toggle.load(Ordering::SeqCst);
                    if quit {
                        crate::quit::arm();
                    }
                    let Some(w) = own_window() else { continue };
                    if pending {
                        if w.iconic {
                            restore(&w, focus);
                            if !focus && !quit {
                                shared.reminimize.store(true, Ordering::SeqCst);
                            }
                        }
                        redraw(&w);
                        last = std::time::Instant::now();
                    } else if shared.reminimize.swap(false, Ordering::SeqCst) {
                        minimize_inactive(&w);
                    } else if w.iconic && last.elapsed() >= DRAIN {
                        redraw(&w);
                        last = std::time::Instant::now();
                    }
                }
            });
    }

    /// This process's visible top-level window titled like ours (a minimized one counts as visible).
    struct OwnWindow {
        hwnd: windows::Win32::Foundation::HWND,
        iconic: bool,
    }

    fn own_window() -> Option<OwnWindow> {
        use windows::Win32::Foundation::{HWND, LPARAM};
        use windows::Win32::System::Threading::GetCurrentProcessId;
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        };
        unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> windows::core::BOOL {
            // SAFETY: plain Win32 queries on a handle EnumWindows just gave; `found` is the `Option` below.
            unsafe {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let mut title = [0u16; 32];
                let n = GetWindowTextW(hwnd, &mut title).max(0) as usize;
                if pid == GetCurrentProcessId()
                    && IsWindowVisible(hwnd).as_bool()
                    && String::from_utf16_lossy(&title[..n]) == crate::TITLE
                {
                    *(found.0 as *mut Option<OwnWindow>) = Some(OwnWindow {
                        hwnd,
                        iconic: IsIconic(hwnd).as_bool(),
                    });
                    return false.into();
                }
            }
            true.into()
        }
        let mut found: Option<OwnWindow> = None;
        // SAFETY: `found` outlives the synchronous enumeration.
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
        }
        found
    }

    /// Takes a minimized window out of the taskbar's icon.
    fn restore(w: &OwnWindow, focus: bool) {
        use windows::Win32::UI::WindowsAndMessaging::{
            SW_RESTORE, SetForegroundWindow, ShowWindow,
        };
        // SAFETY: plain Win32 calls on a window of this process. (SW_SHOWNOACTIVATE was tried for the commands that need no
        // window: on a minimized window it left a 6x6 window at 0,0; SW_RESTORE gives the real size, and takes the focus for
        // a moment, which the minimize that follows gives back.)
        unsafe {
            let _ = ShowWindow(w.hwnd, SW_RESTORE);
            if focus {
                let _ = SetForegroundWindow(w.hwnd);
            }
        }
    }

    fn minimize_inactive(w: &OwnWindow) {
        use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMINNOACTIVE, ShowWindow};
        // SAFETY: as above.
        unsafe {
            let _ = ShowWindow(w.hwnd, SW_SHOWMINNOACTIVE);
        }
    }

    fn redraw(w: &OwnWindow) {
        use windows::Win32::Graphics::Gdi::{RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow};
        // SAFETY: as above.
        unsafe {
            let _ = RedrawWindow(Some(w.hwnd), None, None, RDW_INVALIDATE | RDW_UPDATENOW);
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
