//! What a failure leaves behind: files that can't be written, turns that end badly, models that don't answer.
mod common;
#[path = "common/http.rs"]
mod http;
use common::TempDir;
use common::fakes::*;
use engineer_core::agent::*;
use engineer_core::api::{ApiError, MessagesApi, Signal};
use engineer_core::cli::driver::CliError;
use engineer_core::config::{CliKind, LocalModel};
use engineer_core::failure::{FailureKind, Front, classify, friendly};
use engineer_core::http::Retry;
use engineer_core::openai::OpenAiApi;
use engineer_core::runner::*;
use serde_json::{Value, json};
use std::rc::Rc;

fn claude() -> AgentConfig {
    AgentConfig {
        model: "opus".into(),
        effort: "medium".into(),
        ..Default::default()
    }
}

fn agent(api: Rc<dyn MessagesApi>, dir: &TempDir) -> Rc<Agent> {
    Rc::new(Agent::new(api, claude(), dir.path(), "s", catalog(), None, None).unwrap())
}

fn end(t: &str) -> Value {
    reply("end_turn", vec![text(t)])
}

/// The conversation's file can't be written while this is held (a folder is in its place).
struct Blocked {
    file: std::path::PathBuf,
    was: Option<Vec<u8>>,
}

impl Blocked {
    fn new(dir: &TempDir) -> Blocked {
        let file = dir.path().join("s.json");
        let was = std::fs::read(&file).ok();
        let _ = std::fs::remove_file(&file);
        std::fs::create_dir(&file).unwrap();
        Blocked { file, was }
    }
}

impl Drop for Blocked {
    fn drop(&mut self) {
        std::fs::remove_dir(&self.file).unwrap();
        if let Some(was) = &self.was {
            std::fs::write(&self.file, was).unwrap();
        }
    }
}

struct Rig {
    game: Rc<FakeGame>,
    agent: Rc<Agent>,
    store: Rc<MemoryStore>,
    runner: Rc<Runner>,
    dir: TempDir,
}

fn rig(api: Rc<dyn MessagesApi>) -> Rig {
    rig_with(api, claude())
}

fn rig_with(api: Rc<dyn MessagesApi>, config: AgentConfig) -> Rig {
    let dir = TempDir::new("failures");
    let (game, store) = (FakeGame::new(), MemoryStore::new());
    let agent = Rc::new(Agent::new(api, config, dir.path(), "s", catalog(), None, None).unwrap());
    let runner = Runner::new(
        game.clone(),
        agent.clone(),
        RunnerOptions {
            store: Some(Box::new(SharedStore(store.clone()))),
            ..Default::default()
        },
    );
    Rig {
        game,
        agent,
        store,
        runner,
        dir,
    }
}

impl Rig {
    async fn round(&self) -> Result<(), String> {
        let done = self.runner.tick().await;
        self.runner.idle().await;
        done
    }
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_message_that_could_not_be_written_is_not_in_the_conversation_twice() {
    local(async {
        let r = rig(FakeApi::new(vec![end("hello")]));
        r.round().await.unwrap();
        r.game.push("message", json!({"text": "SAID-ONCE"}));
        {
            let _full = Blocked::new(&r.dir);
            r.round().await.unwrap();
            assert_eq!(r.agent.history_len(), 0, "memory is where the file is");
        }
        play(&r, 40).await;
        let history = r.agent.history();
        assert_eq!(history.len(), 2, "{history:?}");
        assert_eq!(json!(history).to_string().matches("SAID-ONCE").count(), 1);
        let file: Value =
            serde_json::from_str(&std::fs::read_to_string(r.agent.file()).unwrap()).unwrap();
        assert_eq!(file["spoken"].as_array().unwrap().len(), 1, "{file}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn an_answer_that_could_not_be_written_leaves_no_call_without_its_result() {
    local(async {
        let dir = TempDir::new("failures");
        let a = agent(
            FakeApi::new(vec![
                reply("tool_use", vec![call("t1", "observe", json!({}))]),
                end("done"),
            ]),
            &dir,
        );
        let hooks = TestHooks::new();
        let signal = Signal::new();
        let start = a.begin("look", TurnRecord::default()).unwrap();
        let blocked = Blocked::new(&dir);
        assert!(a.run_turn(start, &hooks, &signal).await.is_err());
        assert_eq!(a.history_len(), 1);
        assert!(hooks.tool_names().is_empty());
        drop(blocked);
        a.run("again", &hooks, &signal, TurnRecord::default())
            .await
            .unwrap();
        for m in a.history() {
            assert!(!m.to_string().contains("Interrupted."), "{m}");
        }
    })
    .await;
}

/// What a player said while the turn worked is in no file yet when the results can't be written: it is asked again, not lost.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn words_taken_by_a_round_that_could_not_be_written_go_back_to_the_queue() {
    local(async {
        let r = rig(FakeApi::new(vec![
            reply("tool_use", vec![call("t1", "stop", json!({}))]),
            end("heard"),
        ]));
        r.round().await.unwrap();
        let gate = r.game.hold("stop");
        r.game.push("message", json!({"text": "stop now"}));
        r.runner.tick().await.unwrap();
        gate.started().await;
        r.game.push("message", json!({"text": "SAID-MEANWHILE"}));
        r.runner.tick().await.unwrap();
        let blocked = Blocked::new(&r.dir);
        gate.release();
        r.runner.idle().await;
        drop(blocked);
        play(&r, 40).await;
        let all = json!(r.agent.history()).to_string();
        assert!(all.contains("SAID-MEANWHILE"), "{all}");
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_chat_clear_that_could_not_be_written_is_done_later_and_survives_a_restart() {
    local(async {
        let r = rig(FakeApi::new(vec![end("hello"), end("new")]));
        r.round().await.unwrap();
        r.game.push("message", json!({"text": "BEFORE"}));
        r.round().await.unwrap();
        assert_eq!(r.agent.history_len(), 2);
        r.game.push("reset", json!({}));
        let full = Blocked::new(&r.dir);
        r.round()
            .await
            .expect("its own trouble, not the connection's");
        // The app closes before the disk has room again: the next run clears it.
        assert!(r.runner.shutdown().await.is_err());
        drop(full);
        let next = agent(FakeApi::new(vec![]), &r.dir);
        assert_eq!(next.history_len(), 2, "the file still has it");
        let again = Runner::new(
            r.game.clone(),
            next.clone(),
            RunnerOptions {
                store: Some(Box::new(SharedStore(r.store.clone()))),
                ..Default::default()
            },
        );
        again.tick().await.unwrap();
        assert_eq!(next.history_len(), 0);
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_state_that_could_not_be_written_is_written_at_the_next_round() {
    local(async {
        let r = rig(FakeApi::new(vec![]));
        r.round().await.unwrap();
        r.game.push("research_finished", json!({"name": "steel"}));
        *r.store.fail_when.borrow_mut() = Some(Box::new(|_| true));
        r.round()
            .await
            .expect("its own trouble, not the connection's");
        *r.store.fail_when.borrow_mut() = None;
        r.round().await.unwrap();
        assert!(json!(r.store.get()).to_string().contains("steel"));
    })
    .await;
}

/// A model whose first request is a bug in the app.
struct Panics(Rc<FakeApi>);

#[async_trait::async_trait(?Send)]
impl MessagesApi for Panics {
    async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
        let answer = self.0.create(request, signal).await;
        assert!(self.0.request_count() > 1, "a bug in the app (this test's)");
        answer
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_turn_that_panics_is_over_said_and_the_next_one_starts() {
    local(async {
        let r = rig(Rc::new(Panics(FakeApi::new(vec![end("x"), end("hello")]))));
        r.round().await.unwrap();
        r.game.push("message", json!({"text": "one"}));
        r.runner.tick().await.unwrap();
        let over = tokio::time::timeout(std::time::Duration::from_secs(5), r.runner.idle()).await;
        assert!(over.is_ok(), "the turn never ended");
        r.round().await.unwrap();
        assert_eq!(r.game.said_texts(), [CRASHED]);
        r.game.push("message", json!({"text": "two"}));
        r.round().await.unwrap();
        assert_eq!(r.game.said_texts(), [CRASHED, "hello"]);
        assert!(!r.runner.busy());
    })
    .await;
}

fn answered(status: u16, body: Value) -> ApiError {
    ApiError::answered(Some(status), &body.to_string(), None)
}

fn limited() -> ApiError {
    answered(
        429,
        json!({"error": {"type": "rate_limit_error", "message": "slow down"}}),
    )
}

/// Rounds of the app over `seconds` of (paused) time, two a second as the session makes them.
async fn play(r: &Rig, seconds: u64) {
    for _ in 0..seconds * 2 {
        r.round().await.unwrap();
        r.game.s.borrow_mut().tick += 30;
        tokio::time::advance(std::time::Duration::from_millis(500)).await;
    }
}

/// An hour of keep-busy with a used-up plan: one line in the chat (there were about 34), a handful of requests.
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_model_that_always_refuses_is_explained_once_an_hour_and_hardly_asked() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let api = FakeApi::new(vec![]);
            *api.fail.borrow_mut() = Some(limited());
            let r = rig(api.clone());
            r.game.s.borrow_mut().keep_busy = true;
            play(&r, 3600).await;
            let said = r.game.said_texts();
            assert_eq!(said.len(), 1, "{said:?}");
            assert!(said[0].contains("try again by myself"), "{said:?}");
            assert!(
                (3..=9).contains(&api.request_count()),
                "{}",
                api.request_count()
            );
        })
        .await;
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn after_a_failure_that_passes_the_message_is_answered_with_nothing_said_again() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let api = FakeApi::new(vec![end("here I am")]);
            *api.fail.borrow_mut() = Some(limited());
            let r = rig(api.clone());
            r.round().await.unwrap();
            r.game.push("message", json!({"text": "ASKED-ONCE"}));
            play(&r, 10).await;
            assert_eq!(api.request_count(), 1);
            *api.fail.borrow_mut() = None;
            play(&r, 60).await;
            let said = r.game.said_texts();
            assert_eq!(said.last().unwrap(), "here I am", "{said:?}");
            assert_eq!(said.len(), 2, "{said:?}");
            let all = json!(r.agent.history()).to_string();
            assert_eq!(all.matches("ASKED-ONCE").count(), 1, "{all}");
        })
        .await;
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_turn_cut_after_its_first_call_goes_on_from_the_calls_results() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let api = FakeApi::new(vec![
                reply("tool_use", vec![call("t1", "inventory", json!({}))]),
                end("seen"),
            ]);
            let r = rig(api.clone());
            r.round().await.unwrap();
            // (The limit is reached while the tool runs.)
            let model = api.clone();
            r.game.on_tool("inventory", move |_| {
                *model.fail.borrow_mut() = Some(limited());
                Box::pin(async { ToolResult::Ok(json!({"items": []})) })
            });
            r.game
                .push("message", json!({"text": "what have you got?"}));
            r.round().await.unwrap();
            *api.fail.borrow_mut() = None;
            play(&r, 40).await;
            assert_eq!(r.game.said_texts().last().unwrap(), "seen");
            assert_eq!(r.game.called("inventory"), 1);
        })
        .await;
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_players_message_ends_the_wait_and_is_told_again_what_is_wrong() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let api = FakeApi::new(vec![]);
            *api.fail.borrow_mut() = Some(limited());
            let r = rig(api.clone());
            r.round().await.unwrap();
            for asked in 1..=2 {
                r.game.push("message", json!({"text": "hello"}));
                play(&r, 5).await;
                assert_eq!(api.request_count(), asked);
                assert_eq!(r.game.said_texts().len(), asked);
            }
        })
        .await;
}

#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn a_turn_whose_input_cannot_be_written_is_not_started_twice_a_second() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let r = rig(FakeApi::new(vec![end("hello")]));
            r.round().await.unwrap();
            r.game.push("message", json!({"text": "hi"}));
            {
                let _full = Blocked::new(&r.dir);
                play(&r, 20).await;
                assert_eq!(r.game.said_texts().len(), 1, "{:?}", r.game.said_texts());
                assert!(r.game.statuses().len() < 6, "{:?}", r.game.statuses());
            }
            play(&r, 60).await;
            assert_eq!(r.game.said_texts().last().unwrap(), "hello");
        })
        .await;
}

/// The errors as each provider documents them (platform.claude.com/docs/en/api/errors, developers.openai.com error codes,
/// openrouter.ai errors and debugging, llama.cpp server-common.cpp).
#[test]
fn every_providers_errors_have_their_kind() {
    use FailureKind::*;
    let e = |code: Value| json!({"error": code});
    for (status, body, kind) in [
        (
            429,
            e(json!({"type": "rate_limit_error", "message": "x"})),
            Limit,
        ),
        (
            429,
            e(json!({"code": "insufficient_quota", "message": "You exceeded your current quota"})),
            Credit,
        ),
        (
            429,
            e(json!({"code": "project_spend_limit_exceeded", "message": "x"})),
            Credit,
        ),
        (
            429,
            e(
                json!({"type": "rate_limit_error", "message": "x", "details": {"error_code": "enforced_spend_limit_reached"}}),
            ),
            Credit,
        ),
        (
            400,
            e(
                json!({"type": "invalid_request_error", "message": "Your credit balance is too low to access the Anthropic API."}),
            ),
            Credit,
        ),
        (
            402,
            e(json!({"code": 402, "message": "Insufficient credits"})),
            Credit,
        ),
        (
            403,
            e(
                json!({"code": 403, "message": "Budget limit exceeded", "metadata": {"limit_source": "openrouter_key_limit"}}),
            ),
            Credit,
        ),
        (
            403,
            e(json!({"code": 403, "message": "x", "metadata": {"error_type": "refusal"}})),
            Refused,
        ),
        (
            401,
            e(json!({"code": "invalid_api_key", "message": "Incorrect API key provided"})),
            Key,
        ),
        (
            403,
            e(json!({"type": "permission_error", "message": "x"})),
            Key,
        ),
        (
            404,
            e(json!({"code": "model_not_found", "message": "x"})),
            Model,
        ),
        (
            404,
            json!({"error": "model \"qwen\" not found, try pulling it first"}),
            Model,
        ),
        (
            400,
            e(json!({"code": "context_length_exceeded", "message": "x"})),
            TooLong,
        ),
        (
            400,
            e(
                json!({"type": "invalid_request_error", "message": "prompt is too long: 210000 tokens > 200000 maximum"}),
            ),
            TooLong,
        ),
        (
            400,
            e(
                json!({"type": "exceed_context_size_error", "code": 400, "message": "request (9000 tokens) exceeds the available context size (8192 tokens), try increasing it"}),
            ),
            TooLong,
        ),
        (
            413,
            e(json!({"type": "request_too_large", "message": "x"})),
            TooLong,
        ),
        (
            529,
            e(json!({"type": "overloaded_error", "message": "Overloaded"})),
            Unreachable,
        ),
        (
            503,
            e(json!({"type": "unavailable_error", "message": "Loading model", "code": 503})),
            Unreachable,
        ),
        (
            400,
            e(json!({"type": "invalid_request_error", "message": "temperature: must be a number"})),
            Other,
        ),
    ] {
        assert_eq!(
            answered(status, body.clone()).kind(),
            kind,
            "{status} {body}"
        );
    }
}

/// What the coding CLIs print (code.claude.com/docs/en/errors; codex-rs/protocol/src/error.rs, 0.179.0).
#[test]
fn the_clis_words_have_their_kind() {
    use FailureKind::*;
    for (words, kind) in [
        ("You've hit your session limit \u{b7} resets 3:45pm", Limit),
        (
            "You've hit your weekly limit \u{b7} resets Mon 12:00am",
            Limit,
        ),
        ("You've hit your monthly spend limit", Credit),
        ("Credit balance is too low", Credit),
        ("Not logged in \u{b7} Please run /login", Key),
        ("Invalid API key \u{b7} Fix external API key", Key),
        ("Prompt is too long", TooLong),
        (
            "You\u{2019}ve hit your usage limit. Visit the usage page to purchase more credits or try again at 3:45 PM.",
            Limit,
        ),
        (
            "Quota exceeded. Check your plan and billing details.",
            Credit,
        ),
        (
            "exceeded retry limit, last status: 429 Too Many Requests",
            Limit,
        ),
        ("unexpected status 401 Unauthorized: x", Key),
        (
            "Codex ran out of room in the model's context window. Start a new thread or clear earlier history before retrying.",
            TooLong,
        ),
        (
            "Selected model is at capacity. Please try a different model.",
            Unreachable,
        ),
        ("Connection failed: error sending request", Unreachable),
        ("No conversation found with session ID: 1", Other),
        ("nope", Other),
    ] {
        assert_eq!(classify(None, &[], words), kind, "{words}");
    }
}

/// Every failure's words, in both programs: the window has no `--setup`, and no text of the CLI or the server is repeated.
#[test]
fn a_failure_is_worded_for_the_program_the_player_has() {
    let http = |status| {
        AgentError::Api(answered(
            status,
            json!({"error": {"message": "SECRET-DETAIL"}}),
        ))
    };
    let cli = |kind, cli| {
        AgentError::Cli(CliError {
            kind,
            cli: Some(cli),
            ..CliError::new("SECRET-DETAIL")
        })
    };
    let mut errors: Vec<AgentError> = [400, 401, 402, 403, 404, 413, 429, 500, 529]
        .map(http)
        .into();
    for c in [CliKind::ClaudeCode, CliKind::Codex, CliKind::OpenCode] {
        use FailureKind::*;
        errors.extend(
            [
                Limit,
                FreeLimit,
                Credit,
                Key,
                Model,
                TooLong,
                Refused,
                Unreachable,
                Other,
            ]
            .map(|k| cli(k, c)),
        );
    }
    errors.push(AgentError::Other("SECRET-DETAIL".into()));
    errors.push(AgentError::Api(ApiError::Other("SECRET-DETAIL".into())));
    for e in &errors {
        for server in [None, Some("http://localhost:1234")] {
            let window = friendly(e, server, Front::Window);
            assert!(
                !window.contains("--setup") && !window.contains("`ai-engineer"),
                "{window}"
            );
            assert!(!window.contains("SECRET-DETAIL"), "{window}");
        }
    }
    let key = http(401);
    assert!(friendly(&key, None, Front::Window).contains("Model & keys"));
    assert!(friendly(&key, None, Front::Console).contains("--setup"));
}

fn fast() -> Retry {
    Retry {
        tries: 4,
        first: std::time::Duration::from_millis(1),
    }
}

async fn asked(replies: Vec<http::Reply>) -> (Result<Value, ApiError>, usize, usize) {
    let request = json!({"model": "m", "max_tokens": 1, "messages": []});
    let server = http::serve(replies.clone()).await;
    let mut api = OpenAiApi::new(&server.url, None, None);
    api.retry = fast();
    let got = api.create(&request, &Signal::new()).await;
    let claude = http::serve(replies).await;
    let mut api = engineer_core::anthropic::AnthropicApi::local(&claude.url, None);
    api.retry = fast();
    let _ = api.create(&request, &Signal::new()).await;
    let counts = (server.seen.borrow().len(), claude.seen.borrow().len());
    (got, counts.0, counts.1)
}

/// The same rule for every provider: a short failure is tried four times, one that can't pass once.
#[tokio::test(flavor = "current_thread")]
async fn a_short_failure_is_tried_again_and_a_refusal_is_not() {
    local(async {
        let busy = || http::Reply::json(503, r#"{"error": {"message": "loading"}}"#);
        let ok = http::Reply::json(
            200,
            r#"{"choices": [{"message": {"content": "hi"}, "finish_reason": "stop"}]}"#,
        );
        let (got, openai, _) = asked(vec![busy(), busy(), ok]).await;
        assert!(got.is_ok(), "{got:?}");
        assert_eq!(openai, 3);
        let (got, openai, claude) = asked(vec![busy()]).await;
        assert_eq!(got.unwrap_err().kind(), FailureKind::Unreachable);
        assert_eq!((openai, claude), (4, 4));
        for status in [400, 401, 402, 403, 404] {
            let no = http::Reply::json(status, r#"{"error": {"message": "no"}}"#);
            let (_, openai, claude) = asked(vec![no]).await;
            assert_eq!((openai, claude), (1, 1), "{status}");
        }
        // A server that asks for a long wait: the turn ends at once and the runner waits.
        let mut later = http::Reply::json(429, r#"{"error": {"message": "later"}}"#);
        later.headers = vec![("retry-after", "120".into())];
        let (got, openai, _) = asked(vec![later]).await;
        let e = AgentError::Api(got.unwrap_err());
        assert_eq!(
            (openai, e.wait()),
            (1, Some(std::time::Duration::from_secs(120)))
        );
        let mut never = http::Reply::json(429, r#"{"error": {"message": "no"}}"#);
        never.headers = vec![("x-should-retry", "false".into())];
        assert_eq!(asked(vec![never]).await.1, 1);
    })
    .await;
}

/// A server that counts more tokens than the app estimates: the conversation is shortened and asked again, in the same turn.
#[tokio::test(flavor = "current_thread")]
async fn a_conversation_the_model_calls_too_long_is_shortened_and_asked_again() {
    struct Small {
        inner: Rc<FakeApi>,
        most: usize,
        refused: std::cell::Cell<usize>,
    }
    #[async_trait::async_trait(?Send)]
    impl MessagesApi for Small {
        async fn create(&self, request: &Value, signal: &Signal) -> Result<Value, ApiError> {
            if request["messages"].to_string().len() > self.most {
                self.refused.set(self.refused.get() + 1);
                return Err(answered(
                    400,
                    json!({"error": {"type": "exceed_context_size_error", "message": "x"}}),
                ));
            }
            self.inner.create(request, signal).await
        }
    }
    local(async {
        let dir = TempDir::new("failures");
        let api = Rc::new(Small {
            inner: FakeApi::new((0..40).map(|n| end(&format!("answer {n}"))).collect()),
            most: 14_000,
            refused: Default::default(),
        });
        let config = AgentConfig {
            provider: Some("local".into()),
            local: Some(LocalModel {
                url: Some("http://127.0.0.1:9".into()),
                model: Some("qwen".into()),
                context: Some(32768),
                think: Some(false),
                ..Default::default()
            }),
            ..claude()
        };
        let a = Agent::new(api.clone(), config, dir.path(), "s", catalog(), None, None).unwrap();
        let hooks = TestHooks::new();
        for n in 0..12 {
            let input = format!("job_done: mine {n} -> {}", "ore ".repeat(500));
            a.run(&input, &hooks, &Signal::new(), TurnRecord::default())
                .await
                .unwrap_or_else(|e| panic!("turn {n}: {e}"));
        }
        assert!(api.refused.get() > 0, "the test never reached the limit");
        assert!(
            api.refused.get() < 4,
            "it learns: {} refusals",
            api.refused.get()
        );
    })
    .await;
}

/// Anthropic: after a refusal, a request that still holds the refused message is refused again.
#[tokio::test(flavor = "current_thread")]
async fn a_message_the_model_refused_is_not_sent_again() {
    local(async {
        let r = rig(FakeApi::new(vec![
            end("one"),
            reply("refusal", vec![]),
            end("three"),
        ]));
        let api = FakeApi::new(vec![end("one"), reply("refusal", vec![]), end("three")]);
        let a = agent(api.clone(), &r.dir);
        let hooks = TestHooks::new();
        for words in ["FIRST-WORDS", "REFUSED-WORDS", "THIRD-WORDS"] {
            let record = TurnRecord {
                spoken: vec![format!("[Your owner says] {words}")],
                ..Default::default()
            };
            let input = format!("[Your owner says] {words}");
            a.run(&input, &hooks, &Signal::new(), record).await.unwrap();
        }
        let sent = api.request(2)["messages"].to_string();
        assert!(sent.contains("FIRST-WORDS") && sent.contains("THIRD-WORDS"));
        assert!(!sent.contains("REFUSED-WORDS"), "{sent}");
        let file = std::fs::read_to_string(a.file()).unwrap();
        assert!(file.contains("REFUSED-WORDS"), "the file keeps it");
        // The same after a restart.
        let again = agent(FakeApi::new(vec![]), &r.dir);
        assert!(!again.request().to_string().contains("REFUSED-WORDS"));
    })
    .await;
}

/// Some servers give no ids: the app's own must never repeat in a conversation, or its calls and results pair wrongly.
#[test]
fn ids_the_app_gives_to_calls_never_repeat() {
    let reply = json!({"choices": [{"message": {"content": null, "tool_calls": [
        {"function": {"name": "observe", "arguments": "{}"}},
        {"function": {"name": "inventory", "arguments": "{}"}}]}, "finish_reason": "tool_calls"}]});
    let mut ids = std::collections::HashSet::new();
    for _ in 0..3 {
        let m = engineer_core::openai::from_chat(&reply).unwrap();
        for block in m["content"].as_array().unwrap() {
            assert!(
                ids.insert(block["id"].as_str().unwrap().to_string()),
                "{block}"
            );
        }
    }
    assert_eq!(ids.len(), 6);
}

/// Hours on hold (a model switch that waits, a model that doesn't answer): the newest events are kept and the rest counted.
#[tokio::test(flavor = "current_thread")]
async fn events_nobody_takes_are_kept_to_the_newest_and_the_rest_counted() {
    local(async {
        let api = FakeApi::new(vec![end("ok")]);
        let r = rig(api.clone());
        r.round().await.unwrap();
        r.runner.hold(true);
        for n in 0..200 {
            r.game
                .push("job_done", json!({"job": format!("job-{n:03}")}));
            if n % 7 == 0 {
                r.round().await.unwrap();
            }
        }
        r.round().await.unwrap();
        r.runner.hold(false);
        r.game.push("message", json!({"text": "hi"}));
        r.round().await.unwrap();
        let sent = api.request(0)["messages"].to_string();
        assert_eq!(sent.matches("job_done: ").count(), 40, "{sent}");
        assert!(
            sent.contains("job-199") && !sent.contains("job-159"),
            "{sent}"
        );
        assert!(sent.contains("160 older events"), "{sent}");
    })
    .await;
}

/// Keep-busy with a hosted model: woken when nothing runs, like Claude (it stood still for good after the build order).
#[tokio::test(flavor = "current_thread", start_paused = true)]
async fn keep_busy_wakes_a_hosted_model_when_nothing_runs() {
    tokio::task::LocalSet::new()
        .run_until(async {
            for (url, woken) in [
                ("https://openrouter.ai/api/v1", true),
                ("http://127.0.0.1:8000/v1", false),
            ] {
                let config = AgentConfig {
                    provider: Some("openai".into()),
                    openai: Some(LocalModel {
                        url: Some(url.into()),
                        model: Some("gpt-5".into()),
                        context: Some(200_000),
                        ..Default::default()
                    }),
                    ..claude()
                };
                let api = FakeApi::new((0..9).map(|_| end("ok")).collect());
                let r = rig_with(api.clone(), config);
                r.game.s.borrow_mut().keep_busy = true;
                play(&r, 600).await;
                assert_eq!(api.request_count() > 0, woken, "{url}");
            }
        })
        .await;
}
