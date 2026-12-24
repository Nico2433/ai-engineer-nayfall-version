//! The kind of each model failure, its words, and what the app tries before it says them.
use super::*;
use engineer_core::cli::driver::CliError;
use engineer_core::config::CliKind;
use engineer_core::failure::{FailureKind, Front, classify};
use engineer_core::http::Retry;
use engineer_core::openai::OpenAiApi;
use engineer_core::runner::friendly;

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
            let window = friendly(e, server, None, Front::Window);
            assert!(
                !window.contains("--setup") && !window.contains("`ai-engineer"),
                "{window}"
            );
            assert!(!window.contains("SECRET-DETAIL"), "{window}");
        }
    }
    let key = http(401);
    assert!(friendly(&key, None, None, Front::Window).contains("Model & keys"));
    assert!(friendly(&key, None, None, Front::Console).contains("--setup"));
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

#[test]
fn a_model_that_is_gone_or_needs_the_responses_api_is_named_and_another_asked_for() {
    let url = "https://api.openai.com/v1";
    let gone = ApiError::answered(
        Some(404),
        r#"{"error": {"message": "The model `gpt-5-mini` does not exist or you do not have access to it.",
            "type": "invalid_request_error", "code": "model_not_found"}}"#,
        None,
    );
    let responses = ApiError::answered(
        Some(400),
        r#"{"error": {"message": "Function tools with reasoning_effort are not supported for gpt-6.1-terra in /v1/chat/completions. Please use /v1/responses instead.",
            "type": "invalid_request_error", "code": null}}"#,
        None,
    );
    for (error, model, words) in [
        (gone, "gpt-5-mini", "wasn't found"),
        (responses, "gpt-6.1-terra", "Responses API"),
    ] {
        assert_eq!(error.kind(), FailureKind::Model, "{error}");
        let said = friendly(
            &AgentError::Api(error),
            Some(url),
            Some(model),
            Front::Window,
        );
        assert!(said.contains(model) && said.contains(words), "{said}");
        assert!(said.contains("Model & keys"), "{said}");
    }
}
