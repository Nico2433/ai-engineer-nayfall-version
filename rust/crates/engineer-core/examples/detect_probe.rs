//! Prints what the background detection finds on this machine (programs only: no settings are read).
use engineer_core::config::{Config, ConfigOptions};
use engineer_core::detect::{RealDeps, detect};
fn main() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let deps = RealDeps {
        options: ConfigOptions::default(),
        opencode_env: None,
        opencode_api: None,
        opencode_asked: Default::default(),
        claude_asked: Default::default(),
    };
    let found = rt.block_on(detect(&Config::default(), &deps));
    println!("{found:#?}");
}
