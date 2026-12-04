//! The app icon (assets/icon.svg: a white gear with "AI" on a transparent background, with a thin dark outline so it reads on
//! dark and light panels alike). One icon everywhere: window, taskbar, tray, launcher, AppImage, the Windows exe.
//! The PNG exports are compiled in; nothing is read from disk at run time.
use eframe::egui::IconData;

const WINDOW_PNG: &[u8] = include_bytes!("../assets/png/icon-256.png");
#[cfg(target_os = "linux")]
const TRAY_PNG: &[u8] = include_bytes!("../assets/png/icon-64.png");
#[cfg(windows)]
const WIN_TRAY_PNG: &[u8] = include_bytes!("../assets/png/icon-32.png");

/// The window and taskbar icon.
pub fn window() -> IconData {
    eframe::icon_data::from_png_bytes(WINDOW_PNG).unwrap_or_default()
}

/// Linux tray: ARGB32 in network byte order, as the StatusNotifierItem wants it.
#[cfg(target_os = "linux")]
pub fn tray_argb() -> (i32, i32, Vec<u8>) {
    let d = eframe::icon_data::from_png_bytes(TRAY_PNG).unwrap_or_default();
    let mut out = Vec::with_capacity(d.rgba.len());
    for px in d.rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
    }
    (d.width as i32, d.height as i32, out)
}

/// Windows tray: RGBA of the same icon.
#[cfg(windows)]
pub fn tray_rgba() -> (Vec<u8>, u32, u32) {
    let d = eframe::icon_data::from_png_bytes(WIN_TRAY_PNG).unwrap_or_default();
    (d.rgba, d.width, d.height)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icons_decode_and_are_not_blank() {
        let w = super::window();
        assert_eq!((w.width, w.height), (256, 256));
        assert!(
            w.rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] < 40 && p[3] == 255)
        );
        #[cfg(target_os = "linux")]
        {
            let (wd, ht, argb) = super::tray_argb();
            assert_eq!((wd, ht), (64, 64));
            assert!(
                argb.as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[0] == 255 && p[1] > 200)
            );
            assert!(argb.as_chunks::<4>().0.iter().any(|p| p[0] == 0));
        }
    }
}
