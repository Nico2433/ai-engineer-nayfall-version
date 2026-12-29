//! `cargo xtask`: see the library for what it is.
use std::process::ExitCode;
use xtask::{R, check, commands, fake, limits, modzip, prune, suite_record, suites};

const USAGE: &str = "usage: cargo xtask <command>\n  check | check-version | check-mod | list | prune\n  test <suite>\n  suite-record\n  diag <base|lines|red|spot|joblog|supply> <save> …\n  smoke-app | eval planets\n  mod-api [--write|--check|--keys]\n  searches --write | standing --write | goal-status --write | engines --write | changes --write | one-matter --write | beside --write | app-engines --write\n  game-writes <runtime-api.json>\n  mod package\n(`cargo xtask list` shows the suites and what each needs)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The lifecycle tests' stand-in for the game binary (see fake.rs); not a user command.
    if args.first().map(String::as_str) == Some("__fake-factorio") {
        return ExitCode::from(fake::run(args[1..].to_vec()) as u8);
    }
    let rest: Vec<&str> = args.iter().map(String::as_str).collect();
    // Cargo has just built xtask: drop the build artifacts that older sources left behind (prune.rs). Once, not again in
    // the re-executed, memory-limited copy.
    if std::env::var_os("XTASK_PRUNED").is_none() {
        prune::run();
        // SAFETY: still single-threaded here.
        unsafe { std::env::set_var("XTASK_PRUNED", "1") };
    }
    let outcome: R<()> = match rest.as_slice() {
        ["check"] => check::all(),
        ["check-version"] => check::version(),
        ["check-mod"] => check::mod_rules()
            .and_then(|()| xtask::size::check())
            .and_then(|()| xtask::layers::check())
            .and_then(|()| xtask::docs::check()),
        ["prune"] => Ok(()),
        ["suite-record"] => suite_record::check(),
        ["list"] => {
            commands::list();
            Ok(())
        }
        ["test", suite] => run_suite(suite),
        ["test"] => {
            commands::list();
            Err("name a suite: cargo xtask test <suite>".into())
        }
        ["diag", which, rest @ ..]
            if ["base", "lines", "red", "spot", "joblog", "supply"].contains(which) =>
        {
            run_diag(which, rest)
        }
        ["searches", "--write"] => check::searches::write(),
        ["standing", "--write"] => xtask::standing::RULE.write(),
        ["goal-status", "--write"] => xtask::goal_status::RULE.write(),
        ["engines", "--write"] => xtask::check::engines::RULE.write(),
        ["changes", "--write"] => xtask::check::changes::RULE.write(),
        ["reasons", "--write"] => xtask::check::reasons::RULE.write(),
        ["one-matter", "--write"] => xtask::check::one_matter::RULE.write(),
        ["beside", "--write"] => xtask::check::beside::RULE.write(),
        ["game-writes", api] => xtask::check::game_writes::write(api),
        ["app-engines", "--write"] => xtask::check::app_engines::RULE.write(),
        ["mod-api", rest @ ..] => run_mod_api(rest),
        ["smoke-app"] => run_smoke(),
        ["eval", "planets"] => run_eval(),
        ["mod", "package"] => modzip::package().map(|_| ()),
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

/// Runs `work` to its end on this thread.
fn block_on(work: impl std::future::Future<Output = R<()>>) -> R<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    runtime.block_on(work)
}

fn run_suite(name: &str) -> R<()> {
    let Some(run) = suites::ported(name) else {
        return commands::unknown(name);
    };
    xtask::case::check_break_setting()?;
    // The harness itself runs bounded, not only the game it starts.
    limits::reexec_limited()?;
    block_on(run())
}

fn run_mod_api(rest: &[&str]) -> R<()> {
    limits::reexec_limited()?;
    block_on(xtask::modapi::run(rest))
}

fn run_eval() -> R<()> {
    xtask::case::check_break_setting()?;
    limits::reexec_limited()?;
    let local = xtask::eval::load_local()?; // (before the runtime: the credential store blocks)
    block_on(xtask::eval::run(local))
}

fn run_smoke() -> R<()> {
    limits::reexec_limited()?;
    block_on(xtask::smoke::run())
}

fn run_diag(which: &str, rest: &[&str]) -> R<()> {
    xtask::case::check_break_setting()?;
    limits::reexec_limited()?;
    block_on(xtask::diag::run(which, rest))
}
