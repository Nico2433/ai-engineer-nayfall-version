//! Windows: put assets/icon.ico and the package version (Explorer's Details tab) in the exe as resources. Other targets: nothing to do.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/icon.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let v = std::env::var("CARGO_PKG_VERSION").unwrap();
        let n: Vec<&str> = v.split('.').collect();
        let (a, b, c) = (n[0], n[1], n[2].split('-').next().unwrap());
        let dir =
            std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets");
        let rc = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app.rc");
        let text = format!(
            "1 ICON \"{icon}\"\n1 VERSIONINFO\nFILEVERSION {a},{b},{c},0\nPRODUCTVERSION {a},{b},{c},0\nBEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n  BLOCK \"040904b0\"\n  BEGIN\n   VALUE \"ProductName\", \"AI Engineer\\0\"\n   VALUE \"FileDescription\", \"AI Engineer\\0\"\n   VALUE \"FileVersion\", \"{v}\\0\"\n   VALUE \"ProductVersion\", \"{v}\\0\"\n  END\n END\n BLOCK \"VarFileInfo\"\n BEGIN\n  VALUE \"Translation\", 0x409, 1200\n END\nEND\n",
            icon = dir
                .join("icon.ico")
                .display()
                .to_string()
                .replace('\\', "/"),
        );
        std::fs::write(&rc, text).unwrap();
        embed_resource::compile(&rc, embed_resource::NONE)
            .manifest_required()
            .expect("embedding the exe icon and version (windres)");
    }
}
