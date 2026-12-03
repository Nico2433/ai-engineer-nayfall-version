//! Windows: put assets/icon.ico in the exe as its resource icon (Explorer, taskbar, Alt-Tab). Other targets: nothing to do.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/icon.rc", embed_resource::NONE)
            .manifest_required()
            .expect("embedding the exe icon (windres)");
    }
}
