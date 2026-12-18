//! `<program> cli <args>`: the desktop program is also the console program (the Windows download is this one file, as the
//! AppImage's `AppRun` does for `cli`). `--help`/`-h`/`--version`/`-V` print instead of opening the window.

/// The console's own arguments when this start is a console one, else `None` (open the window).
pub fn wanted(args: &[String]) -> Option<Vec<String>> {
    match args.first().map(String::as_str) {
        Some("cli") => Some(args[1..].to_vec()),
        Some("--help" | "-h" | "--version" | "-V") => Some(args.to_vec()),
        _ => None,
    }
}

/// Runs the console with `args` and ends the process with its exit code. On Windows the program has no console of its own
/// (it is a window program), so it joins its parent's, or opens one when started from Explorer.
pub fn run(args: Vec<String>) -> ! {
    #[cfg(windows)]
    attach_console();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the console's runtime");
    runtime.block_on(ai_engineer::console::run(args));
    std::process::exit(0)
}

/// Gives a window-subsystem process the console of the program that started it (cmd, PowerShell, Windows Terminal), or a new
/// one; the standard handles it was not given (not redirected to a file or a pipe) are pointed at that console.
#[cfg(windows)]
fn attach_console() {
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, GetStdHandle, STD_ERROR_HANDLE,
        STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    };
    use windows::core::w;
    // SAFETY: plain Win32 calls with valid arguments; a handle that is opened here lives as long as the process.
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            let _ = AllocConsole();
        }
        for (std_handle, name, access) in [
            (STD_INPUT_HANDLE, w!("CONIN$"), GENERIC_READ.0),
            (STD_OUTPUT_HANDLE, w!("CONOUT$"), GENERIC_WRITE.0),
            (STD_ERROR_HANDLE, w!("CONOUT$"), GENERIC_WRITE.0),
        ] {
            let given =
                matches!(GetStdHandle(std_handle), Ok(h) if !h.is_invalid() && !h.0.is_null());
            if given {
                continue;
            }
            if let Ok(h) = CreateFileW(
                name,
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            ) {
                let _ = SetStdHandle(std_handle, h);
            }
        }
    }
}

/// A message box (Windows): the only place a window program can say something went wrong before it has a window.
#[cfg(windows)]
pub fn error_box(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::{HSTRING, w};
    // SAFETY: both strings outlive the call; there is no owner window.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("AI Engineer can't start"),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::wanted;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn cli_and_the_help_and_version_flags_run_the_console_everything_else_opens_the_window() {
        assert_eq!(
            wanted(&args(&["cli", "mod", "status"])),
            Some(args(&["mod", "status"]))
        );
        assert_eq!(wanted(&args(&["cli"])), Some(vec![]));
        for flag in ["--help", "-h", "--version", "-V"] {
            assert_eq!(wanted(&args(&[flag])), Some(args(&[flag])), "{flag}");
        }
        assert_eq!(wanted(&[]), None);
        assert_eq!(wanted(&args(&["--size", "900x600"])), None);
        assert_eq!(wanted(&args(&["--tray-host"])), None);
        assert_eq!(
            wanted(&args(&["status"])),
            None,
            "only `cli status` is the console"
        );
    }
}
