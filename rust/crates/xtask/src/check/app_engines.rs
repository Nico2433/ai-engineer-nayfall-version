//! The app's questions and actions that have an engine (a part of `check`): a table like `engines.rs`'s, over the app's crates
//! without their tests, counted against `app_engines.txt`. A row with no line there is locked.
//!
//! Covered elsewhere, so no row: the texts `copies.rs` gives one file (the environment's vars, HOME and PATH, a server's
//! identity, the models, ports and limits). Left out as mostly noise: reading files, the clock, threads, `unsafe`, calls of
//! `save_config` and `config::load` (those are the engine), and what the log is given (no pattern tells a secret; where a key
//! is taken out of its `Secret` is `secret-shown`).
use super::engines::{Row, ask, check_table, compiled, seen};
use crate::R;
use crate::counted::{Of, Rule};
use std::sync::LazyLock;

#[rustfmt::skip]
const ROWS: &[Row] = &[
    // The disk.
    ("disk-write", r"\bfs::(?:write|rename|copy|hard_link|set_permissions)\b|\bOpenOptions::new\b|\bFile::create\b", "std::fs::write(p, b)", "engineer-core/fsx", "write through fsx: private, atomic, no links"),
    ("disk-remove", r"\bfs::(?:remove_file|remove_dir|remove_dir_all)\b", "std::fs::remove_file(p)", "engineer-core/fsx", "what is removed nobody gets back: say what it is"),
    ("disk-folder", r"\bfs::create_dir(?:_all)?\b", "std::fs::create_dir_all(d)", "engineer-core/fsx", "a folder of ours is private: fsx::ensure_private_dir"),
    ("scratch", r"\benv::temp_dir\b", "std::env::temp_dir().join(n)", "engineer-core/cli/proc", "a folder for a while is cli::proc's PrivateDir"),
    ("config-file", r#""config\.json""#, r#"dir.join("config.json")"#, "engineer-core/paths engineer-core/config engineer-core/config/*", "the settings file is config's: load and save it there"),
    // Keys.
    ("key-write", r"\bcreds\.(?:put|put_file|delete)\b", "creds.put(&name, v)", "engineer-core/credentials engineer-core/config/*", "keys are saved with the settings: config/save"),
    ("key-store", r"\b(?:secret_service|security_framework|keyring)::|\bSecretService\b|\bCred(?:Read|Write|Delete)W\b", "SecretService::connect(e)", "engineer-core/store", "the system's store is store.rs'"),
    ("secret-shown", r"\.expose\(\)", "k.expose()", "engineer-core/secret", "a key leaves its Secret here: say where it goes"),
    // Processes.
    ("process", r"\bCommand::new\b", "Command::new(p)", "engineer-core/cli/proc", "a process is started by cli::proc, and ends with the app"),
    ("kill", r"\.kill\(\)|\blibc::kill\b|\bkillpg\b", "child.kill()", "engineer-core/cli/proc engineer-core/fsx", "processes are ended by cli::proc"),
    ("exit", r"\bprocess::(?:exit|abort)\b", "std::process::exit(1)", "ai-engineer/console ai-engineer-desktop/quit ai-engineer-desktop/console_mode engineer-core/paths", "return the error: only the programs' ends exit"),
    ("env", r"\benv::(?:var|var_os|set_var|remove_var)\b", "std::env::var(n)", "engineer-core/paths", "ask paths::process_var: a test build invents the environment"),
    // The network and the game.
    ("http", r"\breqwest::Client\b|\bClient::(?:new|builder)\b|\bureq::Agent\b", "reqwest::Client::new()", "engineer-core/http", "the HTTP client is http.rs': no redirects, one retry"),
    ("address", r#""https?://"#, r#"let u = "http://x";"#, "engineer-core/config engineer-core/updates", "an address is written once: config or config/provider"),
    ("socket", r"\b(?:TcpStream|TcpListener|UdpSocket)\b", "TcpStream::connect(a)", "engineer-core/rcon engineer-core/cli/mcp engineer-core/instance", "sockets are rcon's, the CLIs' mcp's and instance's"),
    ("rcon", r"\bRcon::new\b", "Rcon::new(o)", "engineer-core/rcon engineer-core/game", "talk to the game through game.rs"),
    ("game-command", r#""/(?:aie|ai|c|sc|silent-command)[ "]"#, r#"send("/aie x")"#, "engineer-core/game", "what is sent to the game is game.rs'"),
    // What the app says and how it waits.
    ("terminal", r"\be?println!", "println!(a)", "ai-engineer/host ai-engineer/console ai-engineer/appcmd ai-engineer/cmd ai-engineer/events ai-engineer-desktop/console_mode", "the running app says through events.rs and logs through applog"),
    ("ask-user", r"\bstdin\(\)|\brpassword::", "std::io::stdin()", "ai-engineer/console ai-engineer/host engineer-core/setup engineer-core/setup/*", "the console's questions are setup's, through its host"),
    ("sleep", r"\bsleep\(", "sleep(d)", "engineer-core/http engineer-core/instance engineer-core/memstore engineer-core/cli/* ai-engineer/* ai-engineer-desktop/*", "the agent and its runner wait by runner/pause, never sleep"),
    ("version", r#""CARGO_PKG_VERSION""#, r#"env!("CARGO_PKG_VERSION")"#, "engineer-core/lib", "ask engineer_core::VERSION"),
];

fn hits(file: &str, line: &str) -> Vec<&'static str> {
    static PATTERNS: LazyLock<Vec<regex::Regex>> = LazyLock::new(|| compiled(ROWS));
    seen(ROWS, &PATTERNS, file, line)
}

pub const RULE: Rule = Rule {
    name: "what has an engine in the app is asked of it",
    command: "app-engines",
    list: "rust/crates/xtask/app_engines.txt",
    of: Of::App,
    hits,
    ask: |what| ask(ROWS, what),
};

pub fn check() -> R<()> {
    check_table(&RULE, ROWS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_sees_its_sample_outside_its_owners_and_not_inside() {
        super::super::engines::tests::every_row_sees_its_sample(ROWS, hits);
    }

    #[test]
    fn test_code_and_comments_are_not_counted_and_a_hit_is_told_at_its_line() {
        let text = "// std::fs::write(a, b)\n#[cfg(all(test, unix))]\n// why\nmod tests {\n    fn a() { std::fs::write(a, b) }\n}\nfn b() { std::fs::write(a, b) } // fs::rename\n";
        let files = vec![("ai-engineer/x".to_string(), text.to_string())];
        let told = RULE.problems(&files, "");
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].starts_with("rust/crates/ai-engineer/src/x.rs, lines [7]: 1 disk-write"));
        assert!(
            RULE.problems(&files, "1 disk-write ai-engineer/x: its own\n")
                .is_empty()
        );
        let test_file = vec![("ai-engineer/x_tests".to_string(), text.to_string())];
        assert!(RULE.problems(&test_file, "").is_empty());
    }
}
