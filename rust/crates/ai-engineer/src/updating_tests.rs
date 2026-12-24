//! The console's update commands on a copy that isn't a one-file install (a test program is one of those): no network.
use crate::appcmd::Hooks;
use crate::cmd::run_with;
use crate::updating::NOT_SINGLE;
use engineer_core::config::ConfigOptions;
use serde_json::json;

#[test]
fn a_folder_install_is_told_to_download_the_single_file_by_every_update_command() {
    let root = std::env::temp_dir().join(format!("aie-updating-{}", uuid::Uuid::new_v4()));
    let opts = ConfigOptions {
        data_dir: Some(root),
        warn: Some(std::sync::Arc::new(|_| {})),
        ..Default::default()
    };
    let hooks = Hooks {
        release: Some(Ok(
            json!({"tag_name": "v99.0.0", "html_url": "https://github.com/Nico2433/ai-engineer-nayfall-version/releases/tag/x"}),
        )),
        ..Hooks::default()
    };
    let run = |cmd: &str| {
        let args = ["update".to_string(), cmd.to_string()];
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(run_with(&args, &opts, &mut |_| None, &hooks))
    };
    for cmd in ["apply", "rollback", "repair", "secure"] {
        let out = run(cmd);
        assert!(
            out.code == 1 && out.text == NOT_SINGLE,
            "{cmd}: {}",
            out.text
        );
    }
    for cmd in ["check", "status"] {
        let out = run(cmd);
        assert!(
            out.code == 0 && out.text.contains(NOT_SINGLE),
            "{cmd}: {}",
            out.text
        );
    }
    assert!(run("check").text.contains("Version 99.0.0 is available"));
}
