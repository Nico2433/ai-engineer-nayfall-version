//! The console's update commands against a temporary install (no network, no real updater process): apply is refused
//! where it must be, rollback and status work on the install's own folders.
use crate::appcmd::Hooks;
use crate::cmd::{Out, run_with};
use engineer_core::config::ConfigOptions;
use engineer_core::instance::{Claim, claim_instance_with};
use engineer_core::updater::{self, InstallLayout, Marker};
use serde_json::json;

/// A port nobody holds: these commands refuse while a copy of the app answers on theirs, and a dev machine may have one.
const FREE: u16 = 47991;

fn record(dir: &std::path::Path, version: &str, body: &str) -> Marker {
    let target = updater::current_target();
    let mut files = std::collections::BTreeMap::new();
    for base in ["ai-engineer", "ai-engineer-desktop"] {
        let name = updater::exe_name(base, target);
        std::fs::write(dir.join(&name), body).unwrap();
        files.insert(name, updater::sha256_hex(body.as_bytes()));
    }
    let m = Marker {
        version: version.into(),
        target: target.into(),
        files,
    };
    updater::write_marker(dir, &m).unwrap();
    m
}

fn setup(tag: &str, with_previous: bool) -> (ConfigOptions, InstallLayout) {
    let root = std::env::temp_dir().join(format!("aie-updating-{tag}-{}", uuid::Uuid::new_v4()));
    let bundle = root.join("bundle");
    std::fs::create_dir_all(&bundle).unwrap();
    // Windows wants the install folder's protected owner-only ACL (what `update secure` sets).
    #[cfg(windows)]
    engineer_core::fsx::make_dir_private(&bundle).unwrap();
    record(&bundle, engineer_core::VERSION, "new");
    let layout = InstallLayout::new(bundle, root.join("updates"));
    if with_previous {
        let prev = layout.previous();
        std::fs::create_dir_all(&prev).unwrap();
        record(&prev, "0.1.0", "old");
        std::fs::write(prev.join("identity"), &layout.id).unwrap();
    }
    let opts = ConfigOptions {
        data_dir: Some(root.join("data")),
        warn: Some(std::sync::Arc::new(|_| {})),
        ..Default::default()
    };
    (opts, layout)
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
            json!({"tag_name": "v99.0.0", "html_url": "https://github.com/Nico2433/ai-engineer-nayfall-version/releases/tag/x"}),
        )),
        ..Hooks::default()
    }
}

#[test]
fn apply_is_refused_with_the_reason_where_it_cannot_work() {
    let (opts, layout) = setup("apply", false);
    // A build with no key (a fork that hasn't made its own): refused before anything is downloaded.
    let h = Hooks {
        layout: Some(Ok(layout.clone())),
        key: Some(String::new()),
        port: FREE,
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
        port: FREE,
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
        port: FREE,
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
        port: FREE,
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
    assert_eq!(layout.pending().unwrap().action, updater::Action::Rollback);
    assert!(
        run(&opts, &["update", "status"], &h)
            .text
            .contains("waiting to install: rollback 0.1.0")
    );
    // Nothing to go back to.
    let (opts2, layout2) = setup("rollback-none", false);
    let h2 = Hooks {
        layout: Some(Ok(layout2)),
        port: FREE,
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
        port: FREE,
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

#[test]
fn status_only_reads_and_repair_and_rollback_refuse_while_the_app_runs() {
    let (opts, layout) = setup("serial", true);
    let h = Hooks {
        layout: Some(Ok(layout.clone())),
        port: FREE,
        ..Hooks::default()
    };
    // An interrupted update's journal: status reports it and leaves it alone.
    std::fs::create_dir_all(&layout.work).unwrap();
    let journal = layout.work.join("journal.json");
    std::fs::write(&journal, b"{}").unwrap();
    let status = run(&opts, &["update", "status"], &h);
    assert!(
        status.text.contains("interrupted update was found")
            && status.text.contains("update repair"),
        "{}",
        status.text
    );
    assert_eq!(
        std::fs::read(&journal).unwrap(),
        b"{}",
        "status didn't touch it"
    );
    assert!(
        layout.pending().is_none(),
        "status didn't schedule anything"
    );
    // While a copy of the app answers on the port, rollback and repair do nothing.
    let Claim::Held(guard) = claim_instance_with(0, None) else {
        panic!("any port can be claimed")
    };
    let port = guard.port();
    let busy = Hooks {
        layout: Some(Ok(layout.clone())),
        port,
        ..Hooks::default()
    };
    for cmd in ["rollback", "repair"] {
        let out = run(&opts, &["update", cmd], &busy);
        assert!(
            out.code == 1 && out.text.contains("is running"),
            "{cmd}: {}",
            out.text
        );
    }
    assert!(layout.pending().is_none(), "rollback was not scheduled");
    assert_eq!(std::fs::read(&journal).unwrap(), b"{}");
}

#[test]
fn repair_with_nothing_interrupted_says_so() {
    let (opts, layout) = setup("repair", true);
    let h = Hooks {
        layout: Some(Ok(layout)),
        port: FREE,
        ..Hooks::default()
    };
    let out = run(&opts, &["update", "repair"], &h);
    assert!(
        out.code == 0 && out.text.contains("Nothing to repair"),
        "{}",
        out.text
    );
}
