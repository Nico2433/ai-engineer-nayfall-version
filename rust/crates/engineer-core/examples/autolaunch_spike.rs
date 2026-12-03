//! Writes (or removes) the XDG autostart entry. Run with a temp XDG_CONFIG_HOME.
use auto_launch::AutoLaunchBuilder;

fn main() {
    let remove = std::env::args().nth(1).as_deref() == Some("remove");
    let exe = std::env::current_exe().unwrap();
    let al = AutoLaunchBuilder::new()
        .set_app_name("ai-engineer-spike")
        .set_app_path(exe.to_str().unwrap())
        .set_args(&["--minimized"])
        .build()
        .unwrap();
    if remove {
        al.disable().unwrap();
    } else {
        al.enable().unwrap();
    }
    println!("enabled={:?}", al.is_enabled());
}
