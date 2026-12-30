use super::*;

const PAGE: &str = "docs/flows/jobs.md";

/// A tree of a small mod and one page; `page` replaces the page's text.
fn tree(page: &str, plan_kinds: &str) -> Tree {
    let of = [
        (
            "mod/scripts/job/jobs.lua",
            "kinds.walk = require(\"x\")\nfunction M.start(rec)\nlocal function finish(rec)\n",
        ),
        ("mod/scripts/job/jobs_end.lua", "function M.lost(rec)\n"),
        (
            "mod/scripts/job/kind_walk.lua",
            "local kind_walk = {\n  start = function(rec, args)\n",
        ),
        (
            "mod/scripts/core/catalog.lua",
            "  {\n    name = \"stop\",\n    properties = {name = \"no\"}\n  {name = \"queue\", reads = true}\n",
        ),
        (
            "mod/scripts/knowledge/goal_kinds.lua",
            "local ORDER = {\"farm\"}\n",
        ),
        (
            "rust/crates/engineer-core/src/turn.rs",
            "pub(crate) async fn turn<T>(x: T) {\n",
        ),
        (
            "rust/crates/xtask/src/suites/tasks/cuts.rs",
            "check!(\"tasks/cut\", ok); case(\"brief\")",
        ),
        (PAGE, page),
    ];
    let mut files: BTreeMap<String, String> = of
        .iter()
        .map(|(f, t)| (f.to_string(), t.to_string()))
        .collect();
    files.insert(
        PLAN.into(),
        format!("| Page | Covers | Kinds | Tools | Goals |\n|---|---|---|---|---|\n| [`jobs.md`](jobs.md) | x | {plan_kinds} | stop, queue | farm |\n| `later.md` | y | | | plain |\n"),
    );
    Tree::new(files)
}

const GOOD: &str = r#"| Starts here | Box |
|---|---|
| kind `walk` | `a` |
| tool `stop` | `a` |
| tool `queue` | `b` |
| goal `farm` | `b` |

```mermaid
flowchart TD
  a([An order here]):::start -->|"yes, (a) [b]"| b{Is it #quot;stop#quot;?}:::ask
  a & b -.-> c["Ends -> here"]:::act
  classDef start fill:#cfe2ff
```

| Box | Code | Case |
|---|---|---|
| `a`, `b` | `job/jobs.lua` `start`, `finish`; `job/kind_walk.lua` `kind_walk.start` | `tasks/cut`, `tasks/brief`: said once |
| `c` | `engineer-core/src/turn.rs` `turn` | no case |

No case: `c`.
"#;

#[test]
fn a_right_page_passes_and_an_unwritten_one_is_only_named() {
    assert_eq!(
        tree(GOOD, "walk").problems(),
        (vec![], vec!["later.md".to_string()])
    );
}

/// Each change of the right page, and what is said of it, with the line of the row to correct.
#[test]
fn what_is_wrong_is_said_with_its_row() {
    let row = "docs/flows/jobs.md:17: row `a`, `b`: ";
    for (from, to, want) in [
        ("`finish`;", "`lost`;", format!("{row}job/jobs.lua has no function lost (it is in job/jobs_end.lua)")),
        ("`finish`;", "`fini`;", format!("{row}job/jobs.lua has no function fini (no file has it)")),
        ("`job/jobs.lua`", "`job/gone.lua`", format!("{row}mod/scripts/job/gone.lua doesn't exist")),
        ("kind_walk.start", "kind_come.start", format!("{row}job/kind_walk.lua has no function kind_come.start (no file has it)")),
        ("`tasks/cut`", "`tasks/gone`", format!("{row}no suite has the case tasks/gone")),
        ("| `c` | `eng", "| `d` | `eng", "docs/flows/jobs.md:18: no box d in the diagram above".into()),
        ("| `c` | `eng", "| `d` | `eng", "docs/flows/jobs.md:8: box c of this diagram has no row".into()),
        ("No case: `c`.", "", "docs/flows/jobs.md:8: box c: `no case` in its row and the line `No case:` under the table don't agree".into()),
        ("| no case |", "| it works |", "docs/flows/jobs.md:18: row `c`: the last cell names no case and doesn't say `no case`".into()),
        ("  classDef start", "  a ~~~ b", "docs/flows/jobs.md:12: can't read this line of the diagram".into()),
        ("  a & b -.->", "  end & b -.->", "docs/flows/jobs.md:11: can't read this line of the diagram".into()),
        ("| kind `walk` | `a` |", "", "docs/flows/jobs.md: kind `walk` has no `Starts here` row".into()),
        ("| kind `walk` | `a` |", "| kind `walk` | `z` |", "docs/flows/jobs.md:3: kind `walk` starts at no box of this page".into()),
        ("kind `walk`", "kind `fly`", "docs/flows/jobs.md: kind `fly` isn't this page's in docs/flows/README.md".into()),
    ] {
        assert!(GOOD.contains(from), "{from}");
        let (bad, _) = tree(&GOOD.replacen(from, to, 1), "walk").problems();
        assert!(bad.contains(&want), "{from} -> {to}: {bad:#?}");
    }
}

#[test]
fn the_plan_has_every_kind_and_none_that_is_gone() {
    let (bad, _) = tree(GOOD, "walk, fly").problems();
    assert!(bad.contains(&"docs/flows/README.md: kind `fly` doesn't exist".to_string()));
    let (bad, _) = tree(GOOD, "").problems();
    assert!(bad.contains(&"docs/flows/README.md: kind `walk` is on no page".to_string()));
}

#[test]
fn a_file_or_function_named_in_the_running_text_is_held_too() {
    let right = "In `job/jobs.lua`, `job/jobs.start` and `engineer-core/src/turn.rs`; the case `tasks/cut`.";
    assert_eq!(
        tree(&format!("{GOOD}\n{right}\n"), "walk").problems().0,
        Vec::<String>::new()
    );
    let gone = "It is `jobs_end.lua`'s, by `job/jobs.lost`.";
    assert_eq!(
        tree(&format!("{GOOD}\n{gone}\n"), "walk").problems().0,
        [
            "docs/flows/jobs.md:22: mod/scripts/jobs_end.lua doesn't exist",
            "docs/flows/jobs.md:22: job/jobs.lua has no function lost (it is in job/jobs_end.lua)",
        ]
    );
}
