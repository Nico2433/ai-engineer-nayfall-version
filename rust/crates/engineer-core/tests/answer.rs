//! A turn a person started never ends in silence: after tools with no words the model is asked once more, without tools,
//! and failing that the app says so itself. The log says how every turn ended.
mod common;
use async_trait::async_trait;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::cli::driver::{CliError, CliOutcome, CliRun};
use engineer_core::runner::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

const NO_ANSWER_LINE: &str =
    "I looked into it but didn't come up with an answer. Please ask me again.";

struct T {
    api: Rc<FakeApi>,
    game: Rc<FakeGame>,
    runner: Rc<Runner>,
    logs: Rc<RefCell<Vec<String>>>,
    _dir: TempDir,
}

fn setup(responses: Vec<Value>, cli: Option<Rc<dyn CliHandle>>) -> T {
    let dir = TempDir::new("answer");
    let api = FakeApi::new(responses);
    let game = FakeGame::new();
    let config = AgentConfig {
        provider: cli.is_some().then(|| "cli".into()),
        model: "opus".into(),
        manner: engineer_core::config::Manner::new("medium", None),
        ..Default::default()
    };
    let agent =
        Rc::new(Agent::new(api.clone(), config, dir.path(), "s", catalog(), None, cli).unwrap());
    let logs: Rc<RefCell<Vec<String>>> = Default::default();
    let sink = logs.clone();
    let runner = Runner::new(
        game.clone(),
        agent,
        RunnerOptions {
            log: Some(Rc::new(move |l| sink.borrow_mut().push(l.to_string()))),
            ..Default::default()
        },
    );
    T {
        api,
        game,
        runner,
        logs,
        _dir: dir,
    }
}

impl T {
    async fn turn(&self) {
        self.runner.tick().await.unwrap();
        self.runner.idle().await;
    }
    async fn ask(&self) {
        self.turn().await; // (the first poll only catches up)
        self.game
            .push("message", json!({"text": "can you make the inputs?"}));
        self.turn().await;
    }
    fn ended(&self) -> Vec<String> {
        self.logs
            .borrow()
            .iter()
            .filter_map(|l| l.trim().strip_prefix("turn ended: ").map(String::from))
            .collect()
    }
}

fn looked() -> Value {
    reply(
        "tool_use",
        vec![
            text("Let me check what is missing."),
            call("a", "observe", json!({})),
        ],
    )
}

fn end(words: Option<&str>) -> Value {
    reply("end_turn", words.map(text).into_iter().collect())
}

#[tokio::test(flavor = "current_thread")]
async fn a_turn_with_no_words_after_its_tools_is_asked_for_the_answer_without_tools() {
    local(async {
        let t = setup(
            vec![looked(), end(None), end(Some("Gears are missing."))],
            None,
        );
        t.ask().await;
        assert_eq!(t.api.request_count(), 3);
        assert_eq!(t.api.request(2)["tool_choice"], json!({"type": "none"}));
        assert_eq!(t.game.said_texts().last().unwrap(), "Gears are missing.");
        assert_eq!(t.ended(), ["words, asked again"]);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn with_no_answer_the_second_time_either_the_app_says_so() {
    local(async {
        // (A tool call in the answer isn't run.)
        let again = reply("tool_use", vec![call("b", "observe", json!({}))]);
        let t = setup(vec![looked(), end(None), again], None);
        t.ask().await;
        assert_eq!(t.api.request_count(), 3);
        assert_eq!(t.game.said_texts().last().unwrap(), NO_ANSWER_LINE);
        assert_eq!(t.ended(), ["no words, asked again"]);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_turn_woken_by_an_event_may_stay_silent_and_a_spoken_one_says_it_ended_in_words() {
    local(async {
        let t = setup(vec![end(Some("Hello.")), looked(), end(None)], None);
        t.ask().await;
        t.game
            .push("job_done", json!({"job": "mine", "result": {}}));
        t.turn().await;
        assert_eq!(t.api.request_count(), 3);
        assert_eq!(t.ended(), ["words", "no words"]);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_stop_is_logged_and_nothing_more_is_asked() {
    local(async {
        // (Not observe: the runner looks around before the model is asked.)
        let find = reply("tool_use", vec![call("a", "find", json!({"name": "coal"}))]);
        let t = setup(vec![find, end(Some("never"))], None);
        let held = t.game.hold("find");
        t.turn_started().await;
        held.started().await;
        t.game.push("stop", json!({"by": "Bob"}));
        t.runner.tick().await.unwrap();
        held.release();
        t.runner.idle().await;
        assert_eq!(t.api.request_count(), 1);
        assert_eq!(t.game.said_texts(), ["Stopped."]);
        let logs = t.logs.borrow().clone();
        assert!(
            logs.iter()
                .any(|l| l == "stopped from the game: {\"by\":\"Bob\"}")
        );
        assert!(logs.iter().any(|l| l == "engineer: Stopped."));
        assert_eq!(t.ended(), ["stopped"]);
    })
    .await;
}

impl T {
    async fn turn_started(&self) {
        self.turn().await;
        self.game
            .push("message", json!({"text": "can you make the inputs?"}));
        self.runner.tick().await.unwrap();
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_started_job_or_goal_is_answer_enough() {
    for (tool, args, result) in [
        (
            "mine",
            json!({"name": "coal"}),
            json!({"started": "mining coal"}),
        ),
        (
            "goal",
            json!({"item": "iron-plate"}),
            json!({"id": "g1", "status": "ACTIVE"}),
        ),
    ] {
        local(async move {
            // (A started job ends an API turn itself; a goal leaves it to the model's next reply.)
            let t = setup(
                vec![reply("tool_use", vec![call("a", tool, args)]), end(None)],
                None,
            );
            t.game.on_tool(tool, move |_| {
                let result = result.clone();
                Box::pin(async move { ToolResult::Ok(result) })
            });
            t.ask().await;
            assert_eq!(t.ended(), ["started"], "{tool}");
            assert!(t.game.said_texts().is_empty(), "{tool}");
            assert!(t.api.request_count() <= 2, "{tool}");
        })
        .await;
    }
}

/// A coding CLI as OpenCode behaves: it calls a tool, its words come after, and each run ends with the next scripted
/// answer (None: it finishes without any).
struct Cli {
    answers: RefCell<VecDeque<Option<&'static str>>>,
    prompts: RefCell<Vec<String>>,
    refused: RefCell<Vec<bool>>,
}

#[async_trait(?Send)]
impl CliHandle for Cli {
    fn kind(&self) -> &str {
        "opencode"
    }
    async fn run(&self, run: CliRun<'_>) -> Result<CliOutcome, CliError> {
        self.prompts.borrow_mut().push(run.prompt.clone());
        let first = self.prompts.borrow().len() == 1;
        let looked = run.game.call("observe", &json!({})).await.unwrap();
        self.refused.borrow_mut().push(looked.is_error);
        let mut texts = vec![];
        if first {
            // (OpenCode reports a call once it has run: the words before it are passed on after it.)
            run.game.say("Let me check what is missing.", true).await;
            texts.push("Let me check what is missing.".to_string());
        }
        let answer = self.answers.borrow_mut().pop_front().flatten();
        if let Some(answer) = answer {
            run.game.say(answer, false).await;
            texts.push(answer.to_string());
        }
        Ok(CliOutcome {
            session: Some("s1".into()),
            texts,
            calls: 1,
        })
    }
    fn forget(&self, _: &str) {}
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_coding_cli_that_finishes_without_an_answer_is_asked_once_more_with_the_tools_refused() {
    for (second, said) in [
        (Some("Gears are missing."), "Gears are missing."),
        (None, NO_ANSWER_LINE),
    ] {
        local(async move {
            let cli = Rc::new(Cli {
                answers: RefCell::new([None, second].into()),
                prompts: Default::default(),
                refused: Default::default(),
            });
            let t = setup(vec![], Some(cli.clone()));
            t.ask().await;
            assert_eq!(cli.prompts.borrow().len(), 2);
            assert!(cli.prompts.borrow()[1].contains("without calling any tool"));
            assert_eq!(*cli.refused.borrow(), [false, true]);
            assert_eq!(t.game.called("observe"), 2); // the runner's own look and the first run's
            assert_eq!(t.game.said_texts().last().unwrap(), said);
        })
        .await;
    }
}

/// A CLI whose last words arrive after the Stop that cut it.
struct Late;

#[async_trait(?Send)]
impl CliHandle for Late {
    fn kind(&self) -> &str {
        "opencode"
    }
    async fn run(&self, run: CliRun<'_>) -> Result<CliOutcome, CliError> {
        run.signal.cancelled().await;
        run.game.say("Let me check.", true).await;
        Ok(CliOutcome::default())
    }
    fn forget(&self, _: &str) {}
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_stopped_turn_says_only_stopped() {
    local(async {
        let t = setup(vec![], Some(Rc::new(Late)));
        t.turn_started().await;
        t.game.push("stop", json!({}));
        t.runner.tick().await.unwrap();
        t.runner.idle().await;
        assert_eq!(t.game.said_texts(), ["Stopped."]);
        assert_eq!(t.ended(), ["stopped"]);
    })
    .await;
}

#[test]
fn the_ask_for_words_keeps_the_tools_and_forbids_calling_them_in_chat_completions_too() {
    let request = json!({"model": "m", "max_tokens": 1, "messages": [],
        "tools": [{"name": "observe", "description": "", "input_schema": {}}], "tool_choice": {"type": "none"}});
    let chat = engineer_core::openai::to_chat(&request, None);
    assert_eq!(chat["tool_choice"], "none");
    assert_eq!(chat["tools"].as_array().unwrap().len(), 1);
}

/// A CLI that is stopped in its first run.
struct StoppedOnce(RefCell<Vec<String>>);

#[async_trait(?Send)]
impl CliHandle for StoppedOnce {
    fn kind(&self) -> &str {
        "opencode"
    }
    async fn run(&self, run: CliRun<'_>) -> Result<CliOutcome, CliError> {
        self.0.borrow_mut().push(run.prompt.clone());
        if self.0.borrow().len() == 1 {
            run.signal.cancelled().await;
        } else {
            run.game.say("Done.", false).await;
        }
        Ok(CliOutcome::default())
    }
    fn forget(&self, _: &str) {}
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A CLI reads only its prompt: the request before was stopped, and the prompt says so.
#[tokio::test(flavor = "current_thread")]
async fn a_coding_cli_is_told_that_the_request_before_was_stopped() {
    local(async {
        let cli = Rc::new(StoppedOnce(Default::default()));
        let t = setup(vec![], Some(cli.clone()));
        t.turn_started().await;
        t.game.push("stop", json!({}));
        t.runner.tick().await.unwrap();
        t.runner.idle().await;
        t.ask().await;
        let prompts = cli.0.borrow();
        let told = prompts[1].matches("Your owner stopped you").count();
        assert_eq!(told, 1, "{}", prompts[1]);
    })
    .await;
}

/// The same when the CLI's turn had ended with words and its job still ran.
#[tokio::test(flavor = "current_thread")]
async fn a_stop_after_a_clis_turn_is_said_with_the_next_prompt() {
    local(async {
        let cli = Rc::new(Cli {
            answers: RefCell::new([Some("On it."), Some("Done.")].into()),
            prompts: Default::default(),
            refused: Default::default(),
        });
        let t = setup(vec![], Some(cli.clone()));
        t.game.on_tool("observe", |_| {
            Box::pin(async { ToolResult::Ok(json!({"started": "looking"})) })
        });
        t.ask().await;
        t.game.push("stop", json!({}));
        t.turn().await;
        t.game.push("message", json!({"text": "how many plates?"}));
        t.turn().await;
        let prompts = cli.prompts.borrow();
        let last = prompts.last().unwrap();
        assert_eq!(
            last.matches("[Stopped] Your owner stopped you").count(),
            1,
            "{last}"
        );
    })
    .await;
}
