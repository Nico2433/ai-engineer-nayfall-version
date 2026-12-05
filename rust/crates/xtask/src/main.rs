//! `cargo xtask`: the developer-only tools: the Factorio test harness, eval and repo tools. Depends on engineer-core, never the
//! reverse; release bundles don't contain it. See docs/plans/harness-rust.md and its ledger.
#[allow(dead_code)] // (the lifecycle commit uses the assertions)
mod case;
mod check;
mod commands;
#[allow(dead_code)] // (the lifecycle commit uses the lock and the game limits)
mod limits;

use std::process::ExitCode;

/// Every harness function fails with a message (a case label first, when an assertion made it).
pub type R<T = ()> = Result<T, String>;

const USAGE: &str = "usage: cargo xtask <command>\n  check | check-version | list\n  test <suite>\n  diag <base|lines|red|spot> <save> …\n  smoke-app | eval planets\n  mod package\n(`cargo xtask list` shows the suites and what is ported)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = args.iter().map(String::as_str).collect();
    let outcome: R<()> = match rest.as_slice() {
        ["check"] => check::all(),
        ["check-version"] => check::version(),
        ["list"] => {
            commands::list();
            Ok(())
        }
        ["test", suite] => run_suite(suite),
        ["test"] => {
            commands::list();
            Err("name a suite: cargo xtask test <suite>".into())
        }
        ["diag", which, ..] if ["base", "lines", "red", "spot"].contains(which) => Err(
            commands::not_ported(&format!("bun scripts/diag-{which}.ts")),
        ),
        ["smoke-app"] => Err(commands::not_ported("bun run smoke:rust")),
        ["eval", "planets"] => Err(commands::not_ported("bun run eval:planets")),
        ["mod", "package"] => Err(commands::not_ported("bun run mod:package")),
        _ => Err(USAGE.into()),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run_suite(name: &str) -> R<()> {
    Err(commands::not_ported(commands::suite_bun(name)?))
}
