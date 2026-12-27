//! The effort levels detection files.
use super::look::Machine;
use super::*;

/// Each program's own listing is filed for the rule of what is sent; Claude Code's is asked of it once per version.
#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
async fn each_programs_own_levels_are_filed_as_it_is_detected() {
    use std::os::unix::fs::PermissionsExt;
    let codex = r#"{"models":[{"slug":"gpt-levels","supported_reasoning_levels":[{"effort":"low"},{"effort":"xhigh"}]}]}"#;
    let machine = Machine::new(
        &[(
            "codex",
            &[("--version", "codex-cli 0.200.0"), ("debug models", codex)],
        )],
        &[],
    );
    detect(&settings(), &machine).await.unwrap();
    let decide = |level| engineer_core::effort::decide("codex", "gpt-levels", Some(level)).level;
    assert_eq!(decide("xhigh").as_deref(), Some("xhigh"));
    assert_eq!(decide("medium"), None);

    let dir = TempDir::new("levels");
    let claude = dir.join("claude");
    let asked = dir.join("asked");
    std::fs::write(
        &claude,
        format!(
            "#!/bin/sh\nread line\necho \"$line\" >> '{}'\necho '{{\"response\":{{\"response\":{{\"models\":[]}}}}}}'\n",
            asked.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let real = RealDeps {
        options: ConfigOptions::default(),
        opencode_env: None,
        opencode_api: None,
        opencode_asked: Default::default(),
        claude_asked: Default::default(),
    };
    let path = claude.to_str().unwrap();
    for stamp in ["1", "1", "2"] {
        assert!(
            real.claude_initialize(path, stamp)
                .await
                .unwrap()
                .contains("models")
        );
    }
    let asked = std::fs::read_to_string(asked).unwrap();
    assert_eq!(asked.lines().count(), 2, "{asked}");
    assert!(asked.contains("\"subtype\":\"initialize\""), "{asked}");
}
