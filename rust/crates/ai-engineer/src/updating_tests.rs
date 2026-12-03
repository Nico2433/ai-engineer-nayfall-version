//! The console's update commands against a temporary install (no network, no real updater process): apply is refused
//! where it must be, rollback and status work on the install's own folders.
use crate::appcmd::Hooks;
use crate::cmd::{Out, run_with};
use engineer_core::config::ConfigOptions;
use engineer_core::updater::{self, InstallLayout, Marker};
use serde_json::json;

fn setup(tag: &str, with_previous: bool) -> (ConfigOptions, InstallLayout) {
    let root = std::env::temp_dir().join(format!("aie-updating-{tag}-{}", uuid::Uuid::new_v4()));
    let bundle = root.join("bundle");
    let work = root.join("work");
    std::fs::create_dir_all(&bundle).unwrap();
    let target = updater::current_target();
    for base in ["ai-engineer", "ai-engineer-desktop"] {
        std::fs::write(bundle.join(updater::exe_name(base, target)), "new").unwrap();
    }
    updater::write_marker(
        &bundle,
        &Marker {
            version: engineer_core::VERSION.into(),
            target: target.into(),
        },
    )
    .unwrap();
    if with_previous {
        let prev = work.join("previous");
        std::fs::create_dir_all(&prev).unwrap();
        for base in ["ai-engineer", "ai-engineer-desktop"] {
            std::fs::write(prev.join(updater::exe_name(base, target)), "old").unwrap();
        }
        updater::write_marker(
            &prev,
            &Marker {
                version: "0.1.0".into(),
                target: target.into(),
            },
        )
        .unwrap();
    }
    let opts = ConfigOptions {
        data_dir: Some(root.join("data")),
        warn: Some(std::sync::Arc::new(|_| {})),
        ..Default::default()
    };
    (opts, InstallLayout::new(bundle, work))
}

fn run(opts: &ConfigOptions, args: &[&str], hooks: &Hooks<'_>) -> Out {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run_with(&args, opts, &mut |_| None, hooks))
}

fn release_newer() -> Hooks<'static> {
    Hooks {
        release: Some(Ok(
            json!({"tag_name": "v99.0.0", "html_url": "https://github.com/Nico2433/ai-engineer/releases/tag/x"}),
        )),
        ..Hooks::default()
    }
}

#[test]
fn apply_is_refused_with_the_reason_where_it_cannot_work() {
    let (opts, layout) = setup("apply", false);
    // The built-in key is a placeholder: refused before anything is downloaded.
    let h = Hooks {
        layout: Some(Ok(layout.clone())),
        ..release_newer()
    };
    let out = run(&opts, &["update", "apply"], &h);
    assert!(
        out.code == 1 && out.text.contains("no update key"),
        "{}",
        out.text
    );
    // Not a self-managed install (package manager, dev build): the reason is said.
    let h = Hooks {
        layout: Some(Err(
            "This copy is managed by your system's package manager.".into(),
        )),
        key: Some("k".into()),
        ..release_newer()
    };
    let out = run(&opts, &["update", "apply"], &h);
    assert!(
        out.code == 1 && out.text.contains("package manager"),
        "{}",
        out.text
    );
    // With the policy off, nothing is downloaded.
    std::fs::create_dir_all(opts.data_dir.clone().unwrap()).unwrap();
    run(&opts, &["update", "policy", "off"], &Hooks::default());
    let h = Hooks {
        layout: Some(Ok(layout)),
        key: Some("k".into()),
        ..release_newer()
    };
    assert!(
        run(&opts, &["update", "apply"], &h)
            .text
            .contains("Updates are off")
    );
}

#[test]
fn rollback_schedules_the_previous_bundle_and_status_says_what_is_kept_and_waiting() {
    let (opts, layout) = setup("rollback", true);
    let h = Hooks {
        layout: Some(Ok(layout.clone())),
        ..Hooks::default()
    };
    let status = run(&opts, &["update", "status"], &h);
    assert!(
        status.code == 0
            && status.text.contains("self-update: on")
            && status.text.contains("previous version kept: 0.1.0"),
        "{}",
        status.text
    );
    let out = run(&opts, &["update", "rollback"], &h);
    assert!(
        out.code == 0 && out.text.contains("Going back to 0.1.0"),
        "{}",
        out.text
    );
    assert_eq!(layout.pending().unwrap().action, "rollback");
    assert!(
        run(&opts, &["update", "status"], &h)
            .text
            .contains("waiting to install: rollback 0.1.0")
    );
    // Nothing to go back to.
    let (opts2, layout2) = setup("rollback-none", false);
    let h2 = Hooks {
        layout: Some(Ok(layout2)),
        ..Hooks::default()
    };
    let out = run(&opts2, &["update", "rollback"], &h2);
    assert!(
        out.code == 1 && out.text.contains("no previous"),
        "{}",
        out.text
    );
    // Where updating is off, status and rollback say why.
    let h3 = Hooks {
        layout: Some(Err("a development build".into())),
        ..Hooks::default()
    };
    assert!(
        run(&opts, &["update", "status"], &h3)
            .text
            .contains("self-update: off (a development build)")
    );
    assert!(
        run(&opts, &["update", "rollback"], &h3)
            .text
            .contains("Can't roll back")
    );
}
