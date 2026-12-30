//! The worker as the window drives it (actions in, updates out), playing in a fake game with a fake model.
use super::*;
use serde_json::json;
use std::sync::{Arc, Mutex, MutexGuard};

#[path = "../../../engineer-core/tests/common/fake_game.rs"]
mod fake_game;
pub(super) use fake_game::*;

/// What the app says goes to one sink for the process: these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

pub(super) struct Rig {
    pub(super) game: FakeGame,
    pub(super) model: FakeModel,
    pub(super) opts: ConfigOptions,
    actions: Option<UnboundedSender<Action>>,
    updates: Receiver<Update>,
    seen: RefCell<Vec<Update>>,
    _turn: MutexGuard<'static, ()>,
}

/// A window's core whose settings name a local model ("first" of two) and the fake game.
pub(super) fn rig() -> Rig {
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (game, model) = (FakeGame::start(), FakeModel::start());
    let dir = std::env::temp_dir().join(format!("aie-worker-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let opts = ConfigOptions {
        store: Some(Arc::new(engineer_core::store::MemStore::default())),
        env: Some(Default::default()),
        warn: Some(Arc::new(|_| {})),
        data_dir: Some(dir.clone()),
        os_home: Some(dir.join("home")),
        // (No coding CLI is looked for.)
        cli_path: Some(dir.join("none").to_string_lossy().into_owned()),
        ..Default::default()
    };
    let profile = |name: &str| json!({"name": name, "backend": "local", "url": model.url, "model": name, "context": 65536, "think": false});
    // (The password goes to the store at the first start, as an older version's does.)
    let config = json!({
        "provider": "local", "model": "sonnet", "effort": "medium", "humor": 2, "appId": "app",
        "local": {"url": model.url, "model": "first", "context": 65536, "think": false},
        "profiles": [profile("first"), profile("second")], "activeProfile": "first",
        "cliProfiles": [{"name": "codex", "backend": "codex"}],
        "rcon": {"host": "127.0.0.1", "port": game.port, "password": PASSWORD},
    });
    std::fs::write(dir.join("config.json"), config.to_string()).unwrap();
    // (Nothing is looked up on the internet.)
    let app = AppSettings {
        updates: UpdatePolicy::Off,
        ..Default::default()
    };
    save_app_settings(&opts, &app).unwrap();
    let (actions, updates) = spawn(egui::Context::default(), opts.clone());
    Rig {
        game,
        model,
        opts,
        actions: Some(actions),
        updates,
        seen: Default::default(),
        _turn: turn,
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.actions = None;
        events::set_sink(None);
        let _ = std::fs::remove_dir_all(self.opts.data_dir.as_ref().unwrap());
    }
}

impl Rig {
    pub(super) fn act(&self, a: Action) {
        self.actions.as_ref().unwrap().send(a).unwrap();
    }

    /// Waits for an update like this one (those that came before it are kept too).
    pub(super) async fn told(&self, what: &str, like: impl Fn(&Update) -> bool) {
        wait(what, || {
            let mut seen = self.seen.borrow_mut();
            seen.extend(self.updates.try_iter());
            seen.iter().any(&like)
        })
        .await;
    }

    /// How many updates like this one came.
    pub(super) fn count(&self, like: impl Fn(&Update) -> bool) -> usize {
        let mut seen = self.seen.borrow_mut();
        seen.extend(self.updates.try_iter());
        seen.iter().filter(|u| like(u)).count()
    }

    /// What came so far is left aside, read or not: `told` then waits for one that comes after.
    pub(super) fn forget(&self) {
        self.updates.try_iter().for_each(drop);
        self.seen.borrow_mut().clear();
    }

    /// Started, paired, and the engineer in a turn whose request waits for the model.
    pub(super) async fn thinking(&self, words: &str) {
        self.act(Action::Start);
        self.game
            .until("polled", |g| !g.asked("poll").is_empty())
            .await;
        self.game.push(11, "message", json!({"text": words}));
        // (The first request only warms the model up: it is let go first.)
        wait("a request", || !self.model.seen("").is_empty()).await;
        self.model.answers("ready");
        wait("the message's request", || {
            !self.model.seen(words).is_empty()
        })
        .await;
    }
}

#[tokio::test]
async fn stop_ends_the_turn_that_waits_for_the_model() {
    let rig = rig();
    rig.thinking("look around please").await;
    rig.act(Action::Stop);
    rig.told("stopped", |u| matches!(u, Update::Stopped)).await;
    let asked = rig.game.with(|g| g.requests.len());
    // The model answers late, with a call: the engineer it was for is let go.
    rig.model.calls("observe");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    rig.game.with(|g| {
        assert_eq!(
            &g.requests[asked..],
            &[] as &[serde_json::Value],
            "asked of the game after Stop"
        );
    });
}

/// The model is out of reach: said once in the game, then it waits. Stop ends that wait, and Start takes the words up.
#[tokio::test]
async fn stop_while_a_told_fault_waits_ends_the_run_and_start_answers_what_was_asked() {
    let rig = rig();
    rig.thinking("look around please").await;
    rig.model.refuses(Some(429));
    let said = |g: &State| g.asked("say").len();
    rig.game.until("the fault", |g| said(g) == 1).await;
    rig.act(Action::Stop);
    rig.told("stopped", |u| matches!(u, Update::Stopped)).await;
    let asked = rig.model.seen("").len();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(rig.model.seen("").len(), asked, "asked after Stop");
    rig.game.with(|g| assert_eq!(said(g), 1));
    rig.model.refuses(None);
    rig.model.always_says("All quiet.");
    rig.act(Action::Start);
    rig.game.until("connected again", |g| g.logins == 2).await;
    rig.game.until("an answer", |g| said(g) == 2).await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    rig.game
        .with(|g| assert_eq!(said(g), 2, "{:?}", g.asked("say")));
}

#[tokio::test]
async fn start_after_stop_plays_on_with_one_agent_and_a_late_stop_wins_over_a_start_under_way() {
    let rig = rig();
    rig.thinking("look around please").await;
    // Stop and Start together: the second run begins only when the first has let its engineer go.
    rig.act(Action::Stop);
    rig.act(Action::Start);
    rig.game.until("connected again", |g| g.logins == 2).await;
    rig.model.always_says("All quiet.");
    // (What the owner asked wasn't answered: the new run takes it up, once.)
    rig.game
        .until("an answer", |g| !g.asked("say").is_empty())
        .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    rig.game.with(|g| assert_eq!(g.asked("say").len(), 1));
    // (Each Stop is waited for by its own `Stopped`: an earlier one's would have the polls counted while the run still plays.)
    rig.forget();
    rig.act(Action::Stop);
    rig.told("stopped", |u| matches!(u, Update::Stopped)).await;
    rig.forget();
    rig.act(Action::Start);
    rig.act(Action::Stop);
    rig.told("stopped again", |u| matches!(u, Update::Stopped))
        .await;
    // (A poll written just before Stop may not be read yet: the count is taken once the game read all of both runs.)
    rig.game
        .until("both runs' connections closed", |g| g.closed == 2)
        .await;
    let polls = rig.game.with(|g| g.asked("poll").len());
    tokio::time::sleep(Duration::from_millis(1500)).await;
    rig.game.with(|g| {
        assert_eq!(g.asked("poll").len(), polls);
        assert_eq!(g.logins, 2, "the Start that Stop overtook connected");
    });
}

#[tokio::test]
async fn stop_is_done_while_a_slow_action_goes_on() {
    let rig = rig();
    rig.thinking("look around please").await;
    // A server that takes the call and never answers.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    rig.act(Action::ListModels {
        url: format!("http://{}", silent.local_addr().unwrap()),
        key: None,
        target: ModelsTarget::LocalPage(None),
    });
    rig.told("asking", |u| matches!(u, Update::Busy(Some(_))))
        .await;
    let asked = std::time::Instant::now();
    rig.act(Action::Stop);
    rig.told("stopped", |u| matches!(u, Update::Stopped)).await;
    assert!(asked.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_core_ended_by_a_bug_tells_the_window() {
    let (tx, rx) = channel();
    said_if_gone(&tx, &egui::Context::default(), || {});
    assert!(rx.try_recv().is_err(), "a core that just ended isn't one");
    said_if_gone(&tx, &egui::Context::default(), || panic!("a bug"));
    assert!(matches!(rx.try_recv(), Ok(Update::CoreGone)));
}

#[tokio::test]
async fn a_bug_in_the_session_stops_the_run_and_says_so_and_start_works_again() {
    let rig = rig();
    rig.told("the first look", |u| matches!(u, Update::Overview(_)))
        .await;
    // (What the app says is called from inside the session: here it fails once, as the engineer appears.)
    let failed = std::sync::atomic::AtomicBool::new(false);
    events::set_sink(Some(Arc::new(move |e: &Event| {
        if matches!(e, Event::Log(l) if l.contains("is here"))
            && !failed.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            panic!("a bug");
        }
    })));
    rig.act(Action::Start);
    rig.told(
        "why it ended",
        |u| matches!(u, Update::Event(Event::Fatal(why), _) if why.contains("internal error")),
    )
    .await;
    rig.act(Action::Start);
    rig.game
        .until("polled", |g| !g.asked("poll").is_empty())
        .await;
}

#[tokio::test]
async fn the_log_is_sent_when_it_changed_and_not_every_two_seconds() {
    let rig = rig();
    rig.told("the first look", |u| matches!(u, Update::OpenCode(_)))
        .await;
    rig.told("the log", |u| matches!(u, Update::Logs(_))).await;
    // (What came last of the start is sent by the next look.)
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let sent = || rig.count(|u| matches!(u, Update::Logs(_)));
    let before = sent();
    tokio::time::sleep(Duration::from_millis(4500)).await;
    assert_eq!(sent(), before);
    events::log("something new");
    rig.told(
        "the new line",
        |u| matches!(u, Update::Logs(l) if l.last().is_some_and(|l| l.contains("something new"))),
    )
    .await;
}
