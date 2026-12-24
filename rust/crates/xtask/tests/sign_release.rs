//! rust/tools/sign-release.sh against a stand-in for `gh` (the `GH` it takes) and for minisign, in a throwaway repository: it signs
//! only what the build's SHA256SUMS.txt names. The draft can be changed by anyone who may write to the repository, sums and all.
#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

const APPIMAGE: &str = "AI-Engineer-9.9.9-x86_64.AppImage";
const FILES: [&str; 3] = [
    APPIMAGE,
    "AI-Engineer-9.9.9-windows.exe",
    "ai-engineer-nayfall_9.9.9.zip",
];

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn program(path: &Path, text: &str) {
    write(path, text);
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{program} {args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// The draft's SHA256SUMS.txt over what it holds now, and that file's own sum.
fn sums(draft: &Path) -> String {
    let listed = run(draft, "sha256sum", &FILES);
    write(&draft.join("SHA256SUMS.txt"), &listed);
    let own = run(draft, "sha256sum", &["SHA256SUMS.txt"]);
    own.split_whitespace().next().unwrap().to_string()
}

#[test]
fn only_what_the_build_summed_is_signed() {
    let t = std::env::temp_dir().join(format!("xtask-sign-release-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&t);
    let (repo, draft, bin, log) = (
        t.join("repo"),
        t.join("draft"),
        t.join("bin"),
        t.join("log"),
    );

    let script = repo.join("rust/tools/sign-release.sh");
    program(&script, include_str!("../../../tools/sign-release.sh"));
    write(&repo.join("mod/info.json"), r#"{"version":"9.9.9"}"#);
    write(
        &repo.join("rust/crates/engineer-core/src/updater.rs"),
        "pub const UPDATE_PUBLIC_KEY: &str = \"made-up\";\n",
    );
    run(&repo, "git", &["init", "-q"]);
    run(&repo, "git", &["add", "-A"]);
    let who = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
    run(&repo, "git", &[&who[..], &["commit", "-qm", "v"]].concat());
    run(
        &repo,
        "git",
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
    );
    run(&repo, "git", &["tag", "v9.9.9"]);

    for f in FILES {
        write(&draft.join(f), f);
    }
    let built = sums(&draft);

    program(
        &bin.join("gh"),
        r#"#!/bin/sh
echo "gh $1 $2" >> "$LOG"
case "$2" in
  view) echo '{"isDraft":true,"isPrerelease":false,"tagName":"v9.9.9","assets":[]}' ;;
  download) while [ $# -gt 1 ]; do [ "$1" = --dir ] && cp "$DRAFT"/* "$2"/; shift; done ;;
esac
"#,
    );
    program(
        &bin.join("minisign"),
        r#"#!/bin/sh
echo "minisign $1" >> "$LOG"
[ "$1" = -S ] || exit 0
while [ $# -gt 1 ]; do [ "$1" = -x ] && echo signature > "$2"; shift; done
"#,
    );
    write(&t.join("key"), "not a key");

    // What it did: whether it succeeded, what it printed, and the calls it made to gh and minisign.
    let sign = |ci: bool, sum: Option<&str>| {
        let _ = std::fs::remove_file(&log);
        let mut c = Command::new("bash");
        c.arg(&script).args(["--yes", "v9.9.9"]);
        for name in [
            "GITHUB_ACTIONS",
            "SUMS_SHA256",
            "MINISIGN_PASSWORD",
            "PRERELEASE",
            "MIN_VERSION",
            "REPO",
        ] {
            c.env_remove(name);
        }
        let path = std::env::var("PATH").unwrap();
        c.env("PATH", format!("{}:{path}", bin.display()))
            .env("GH", bin.join("gh"))
            .env("MINISIGN_KEY", t.join("key"))
            .env("NO_FETCH", "1")
            .env("TMPDIR", &t)
            .env("LOG", &log)
            .env("DRAFT", &draft);
        if ci {
            c.env("GITHUB_ACTIONS", "true");
        }
        if let Some(s) = sum {
            c.env("SUMS_SHA256", s);
        }
        let out = c.output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        let calls = std::fs::read_to_string(&log).unwrap_or_default();
        (out.status.success(), said, calls)
    };
    let untouched = |calls: &str| {
        !calls.contains("minisign -S")
            && !calls.contains("release upload")
            && !calls.contains("release edit")
    };

    let (ok, said, calls) = sign(true, None);
    assert!(
        !ok && untouched(&calls),
        "CI without the build's sum: {said}{calls}"
    );

    let (ok, said, calls) = sign(true, Some(&built));
    assert!(
        ok && calls.contains("minisign -S") && calls.contains("release edit"),
        "the draft as built: {said}{calls}"
    );

    // Run by hand, without a sum: it says which one it has and what to compare it with.
    let (ok, said, calls) = sign(false, None);
    assert!(
        ok && calls.contains("minisign -S"),
        "by hand: {said}{calls}"
    );
    assert!(said.contains(&built) && said.contains("compare"), "{said}");

    // A file of the draft replaced and the sums written again to match.
    write(&draft.join(APPIMAGE), "something else");
    assert_ne!(sums(&draft), built);
    for ci in [true, false] {
        let (ok, said, calls) = sign(ci, Some(&built));
        assert!(!ok && untouched(&calls), "a changed draft: {said}{calls}");
    }

    let _ = std::fs::remove_dir_all(&t);
}
