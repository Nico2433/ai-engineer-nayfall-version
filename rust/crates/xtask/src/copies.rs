//! Rules of the app that have one owner (a part of `check`): the text a second copy would be written with is refused
//! anywhere else. Only what a plain search can tell; test code and the window's sample data aren't looked at.
use crate::text_views::{rust_code, shipped_lines};
use crate::{R, server::root};
use std::path::Path;

/// (the text, the files that may hold it, what to use instead). Paths are under `rust/crates`.
const RULES: &[(&str, &[&str], &str)] = &[
    // (A test must not reach the owner's own folders: `paths` sees to it.)
    (
        "env::vars",
        &["engineer-core/src/paths.rs"],
        "paths::process_vars",
    ),
    ("env::home_dir", &[], "paths::home_dir"),
    (
        "env::var(\"PATH\"",
        &["engineer-core/src/paths.rs"],
        "paths::process_path",
    ),
    ("env::var(\"HOME\"", &[], "paths::home_dir"),
    ("env::var(\"XDG_", &[], "paths::process_var"),
    (
        "\"auth\", \"list\"",
        &["engineer-core/src/cli/auth.rs"],
        "cli::auth::auth_list_output",
    ),
    (
        "\"connections\"]",
        &[
            "engineer-core/src/cli/auth.rs",
            "ai-engineer/src/opencode_api.rs",
        ],
        "cli::auth::parse_auth_list",
    ),
    (
        "split_paths(",
        &["engineer-core/src/cli/resolve.rs"],
        "cli::resolve::which",
    ),
    (
        "strip_prefix(\"sk-ant-\")",
        &["engineer-core/src/config/slots.rs"],
        "config::anthropic_key_shape",
    ),
    ("^sk-ant-", &[], "config::anthropic_key_shape"),
    (">= 8192", &[], "config::context_problem"),
    ("< 8192", &[], "config::context_problem"),
    ("8192 tokens", &[], "config::MIN_CONTEXT"),
    (
        "\"claude-sonnet-",
        &["engineer-core/src/config/models.rs"],
        "config::MODEL_INFO",
    ),
    (
        "\"claude-opus-",
        &["engineer-core/src/config/models.rs"],
        "config::MODEL_INFO",
    ),
    (
        "\"claude-haiku-",
        &["engineer-core/src/config/models.rs"],
        "config::MODEL_INFO",
    ),
    (
        "\"low\", \"medium\", \"high\"",
        &["engineer-core/src/config.rs"],
        "config::EFFORTS",
    ),
    (
        "\"Dry\", \"Witty\"",
        &["engineer-core/src/config.rs"],
        "config::HUMOR_NAMES",
    ),
    (
        "27015",
        &["engineer-core/src/config.rs"],
        "config::RCON_PORT",
    ),
    (
        "fn endpoint_key",
        &["engineer-core/src/config/slots.rs"],
        "config::endpoint_key",
    ),
    (
        "trim_end_matches(\"/v1\")",
        &["engineer-core/src/catalog/backend.rs"],
        "config::server_identity",
    ),
    (
        "*c == '_' || *c == '-'",
        &["engineer-core/src/paths.rs"],
        "paths::file_safe",
    ),
    (
        "You already tried exactly",
        &["engineer-core/src/agent/guards.rs"],
        "a text of agent/guards.rs",
    ),
    (
        "Not started: that was only",
        &["engineer-core/src/agent/guards.rs"],
        "agent::GREETING_ONLY",
    ),
    (
        "didn't ask you to take",
        &["engineer-core/src/agent/guards.rs"],
        "a text of agent/guards.rs",
    ),
    (
        "\"status\"] == \"ACTIVE\"",
        &["engineer-core/src/agent/words.rs"],
        "agent/words.rs goal_is_active",
    ),
];

const CRATES: [&str; 3] = ["engineer-core", "ai-engineer", "ai-engineer-desktop"];

/// What `text`, the source of `file`, says that only another file may.
fn copies(file: &str, text: &str) -> Vec<String> {
    let separator = crate::js_regex!(r"(\d)_(\d)");
    let mut bad = vec![];
    for (n, raw) in shipped_lines(file, text) {
        // (No comments, and `27_015` is `27015`.)
        let line = separator.replace_all(rust_code(raw), "$1$2");
        for (copy, owners, owner) in RULES {
            if line.contains(copy) && !owners.contains(&file) {
                bad.push(format!("{file}:{n}: {copy} is written here: use {owner}"));
            }
        }
    }
    bad
}

fn walk(dir: &Path, base: &Path, bad: &mut Vec<String>) -> R<()> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk(&path, base, bad)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            let name = path.strip_prefix(base).unwrap_or(&path);
            let name = name.to_string_lossy().replace('\\', "/");
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
            bad.extend(copies(&name, &text));
        }
    }
    Ok(())
}

pub fn check() -> R<()> {
    println!("==> copies of an owned rule");
    let base = root().join("rust/crates");
    let mut bad = vec![];
    for name in CRATES {
        walk(&base.join(name).join("src"), &base, &mut bad)?;
    }
    if !bad.is_empty() {
        bad.sort();
        return Err(format!(
            "{} copied rule(s)\n  {}",
            bad.len(),
            bad.join("\n  ")
        ));
    }
    println!("    copies: ok");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::copies;

    #[test]
    fn a_copy_is_refused_outside_its_owner_and_tests_are_left_alone() {
        let code =
            "run([\"auth\", \"list\"]);\n#[cfg(test)]\nmod tests {\n    const P: u16 = 27015;\n}\n";
        let told = copies("ai-engineer/src/opencode.rs", code);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains(":1:") && told[0].contains("auth_list_output"));
        assert!(copies("engineer-core/src/cli/auth.rs", code).is_empty());
        assert!(copies("ai-engineer/src/x_tests.rs", code).is_empty());
        assert!(copies("ai-engineer/src/x_tests/part.rs", code).is_empty());
        let code = "// 27015\nfn a() {} // 27015\n#[cfg(test)]\nmod tests {\n    const P: u16 = 27015;\n}\nconst P: u16 = 27_015;\n";
        let told = copies("ai-engineer/src/opencode.rs", code);
        assert!(told.len() == 1 && told[0].contains(":7:"), "{told:?}");
    }
}
