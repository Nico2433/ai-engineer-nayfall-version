//! `cargo xtask check` / `check-version`: the fast, non-interactive gate. No Factorio, model, credentials or personal mods folder.
//! Builds run `-j 2`, tests serially, each cargo step under a 2G memory cap with no swap (outside Cargo, see limits.rs).
use crate::{R, limits};
use std::process::Command;
use std::time::Instant;

fn run_step(name: &str, mut cmd: Command) -> R<()> {
    println!("==> {name}");
    let started = Instant::now();
    let status = cmd
        .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .status()
        .map_err(|e| format!("{name}: {e}"))?;
    if !status.success() {
        return Err(format!("{name} failed ({status})"));
    }
    println!("    {name}: ok in {:.0}s", started.elapsed().as_secs_f64());
    Ok(())
}

fn cargo(args: &[&str]) -> Command {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    limits::limited("2G", "cargo", &args)
}

/// mod/info.json is the version authority: rust/Cargo.toml, Cargo.lock and package.json (while it exists) must agree.
pub fn version() -> R<()> {
    let mut c = Command::new("bash");
    c.arg("tools/sync-version.sh").arg("--check");
    run_step("check-version", c)
}

pub fn all() -> R<()> {
    version()?;
    run_step(
        "cargo fmt --all -- --check",
        cargo(&["fmt", "--all", "--", "--check"]),
    )?;
    run_step(
        "cargo check --workspace --all-targets --locked",
        cargo(&[
            "check",
            "-j",
            "2",
            "--workspace",
            "--all-targets",
            "--locked",
        ]),
    )?;
    run_step(
        "cargo test --workspace --locked -- --test-threads=1",
        cargo(&[
            "test",
            "-j",
            "2",
            "--workspace",
            "--locked",
            "--",
            "--test-threads=1",
        ]),
    )?;
    println!("check: all steps passed");
    Ok(())
}
