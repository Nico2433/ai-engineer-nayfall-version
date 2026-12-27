//! The running session against a fake game: connecting, pairing, losing the connection.
use crate::events::{self, Event};
use crate::session::*;
use engineer_core::catalog::Profiles;
use engineer_core::config::{Config, ConfigOptions};
use engineer_core::detect::Detection;
use serde_json::json;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

#[path = "../../engineer-core/tests/common/fake_game.rs"]
mod fake_game;
use fake_game::*;

/// The sink of what the app says is one for the process: these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

struct Rig {
    game: FakeGame,
    model: FakeModel,
    shell: Rc<Shell>,
    options: ConfigOptions,
    said: Arc<Mutex<Vec<Event>>>,
    dir: PathBuf,
    _turn: MutexGuard<'static, ()>,
}

fn options(dir: &std::path::Path) -> ConfigOptions {
    ConfigOptions {
        store: Some(Arc::new(engineer_core::store::MemStore::default())),
        env: Some(engineer_core::credentials::Env::default()),
        warn: Some(Arc::new(|_| {})),
        data_dir: Some(dir.to_path_buf()),
        ..Default::default()
    }
}

/// An app with two local models ("first" is its default), set to play in `game`.
fn rig(game: FakeGame, password: &str) -> Rig {
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let model = FakeModel::start();
    model.always_says("All quiet.");
    let dir = std::env::temp_dir().join(format!("aie-session-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let options = options(&dir);
    let profile = |name: &str| json!({"name": name, "backend": "local", "url": model.url, "model": name, "context": 65536, "think": false});
    let config: Config = serde_json::from_value(json!({
        "provider": "local", "model": "sonnet", "effort": "medium", "humor": 2, "appId": "app",
        "local": {"url": model.url, "model": "first", "context": 65536, "think": false},
        "profiles": [profile("first"), profile("second")], "activeProfile": "first",
        "rcon": {"host": "127.0.0.1", "port": game.port, "password": password},
    }))
    .unwrap();
    let backend = Profiles::new(config.clone(), options.clone())
        .current()
        .unwrap();
    let shell = Shell::with_detection(
        config,
        options.clone(),
        backend,
        Rc::new(Detection::default()),
    );
    let said: Arc<Mutex<Vec<Event>>> = Default::default();
    let sink = said.clone();
    events::set_sink(Some(Arc::new(move |e: &Event| {
        sink.lock().unwrap().push(e.clone())
    })));
    Rig {
        game,
        model,
        shell,
        options,
        said,
        dir,
        _turn: turn,
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        events::set_sink(None);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn start(&self) -> tokio::task::JoinHandle<Option<String>> {
        tokio::task::spawn_local(run_until_fatal(
            self.shell.clone(),
            self.options.clone(),
            None,
        ))
    }

    /// The lines logged with `part` in them.
    fn logged(&self, part: &str) -> usize {
        let said = self.said.lock().unwrap();
        said.iter()
            .filter(|e| matches!(e, Event::Log(l) if l.contains(part)))
            .count()
    }

    async fn polled(&self) {
        self.game
            .until("the engineer is polled", |g| !g.asked("poll").is_empty())
            .await;
    }
}

/// Runs a test where the session's tasks can live.
fn run(test: impl Future<Output = ()>) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    tokio::task::LocalSet::new().block_on(&rt, test)
}

/// The session's pause between two tries is over at once (what it asked before is answered by then).
async fn skip(time: Duration) {
    tokio::time::sleep(Duration::from_millis(200)).await;
    tokio::time::pause();
    tokio::time::advance(time).await;
    tokio::time::resume();
}

#[test]
fn a_wrong_rcon_password_ends_the_run_and_says_so() {
    run(async {
        let rig = rig(FakeGame::start(), "not the password");
        let why = tokio::time::timeout(Duration::from_secs(20), rig.start())
            .await
            .expect("it doesn't try a refused password for ever")
            .unwrap()
            .unwrap();
        assert!(why.contains("rejected the RCON password"), "{why}");
        let said = format!("{why}{:?}", rig.said.lock().unwrap());
        assert!(!said.contains("not the password"), "{said}");
        rig.game.with(|g| assert_eq!(g.logins, 0));
    });
}

#[test]
fn a_saved_port_that_is_no_port_is_said_instead_of_another_being_tried() {
    run(async {
        let r = rig(FakeGame::start(), PASSWORD);
        let set = |c: &mut Config| c.rcon.as_mut().unwrap().port = 65536 + 27015;
        set(&mut r.shell.profiles.config.borrow_mut());
        let why = r.start().await.unwrap().expect("a reason");
        assert!(why.contains("92551"), "which port: {why}");
    });
}

#[test]
fn a_mod_of_another_protocol_ends_the_run_and_names_the_side_to_update() {
    run(async {
        for (theirs, side) in [(-1, "Update the mod"), (1, "Update the app")] {
            let rig = rig(FakeGame::start(), PASSWORD);
            rig.game.with(|g| g.protocol += theirs);
            let why = tokio::time::timeout(Duration::from_secs(20), rig.start())
                .await
                .expect("trying again wouldn't help")
                .unwrap()
                .unwrap();
            assert!(why.contains(side), "{why}");
        }
    });
}

#[test]
fn an_unpaired_app_asks_for_a_code_renews_it_and_plays_once_paired() {
    run(async {
        let rig = rig(FakeGame::start(), PASSWORD);
        rig.game.with(|g| g.paired = false);
        let _run = rig.start();
        rig.game.until("a code", |g| g.codes.len() == 1).await;
        // The game forgets a code after ten minutes: the app asks for another before that.
        skip(Duration::from_secs(8 * 60)).await;
        skip(Duration::from_secs(1)).await;
        rig.game
            .with(|g| assert_eq!(g.codes.len(), 1, "the code still holds"));
        skip(Duration::from_secs(2 * 60)).await;
        rig.game.until("a new code", |g| g.codes.len() == 2).await;
        rig.game.with(|g| {
            assert_ne!(g.codes[0], g.codes[1]);
            assert_eq!(g.logins, 1, "on the same connection");
            g.paired = true;
        });
        rig.polled().await;
        // Let go in the game: a new code at once, and the engineer is there again once paired.
        rig.game.with(|g| g.paired = false);
        rig.game.until("a third code", |g| g.codes.len() == 3).await;
        assert!(rig.said.lock().unwrap().contains(&Event::Unpaired));
        let polls = rig.game.with(|g| {
            g.paired = true;
            g.pairing += 1;
            g.asked("poll").len()
        });
        rig.game
            .until("polled again", |g| g.asked("poll").len() > polls)
            .await;
    });
}

impl Rig {
    async fn shows(&self, code: &str) {
        let shown = Event::PairingCode(code.into());
        self.game
            .until("the code shown", |_| {
                let said = self.said.lock().unwrap();
                let last = said
                    .iter()
                    .rev()
                    .find(|e| matches!(e, Event::PairingCode(_)));
                last == Some(&shown)
            })
            .await;
    }
}

#[test]
fn the_code_shown_is_the_one_the_mod_says_stands() {
    run(async {
        let rig = rig(FakeGame::start(), PASSWORD);
        rig.game.with(|g| {
            g.paired = false;
            g.keeps_code = true;
            // (The terminal's `pair` asked first.)
            g.standing = Some("999111".into());
        });
        let _run = rig.start();
        rig.shows("999111").await;
        rig.game.with(|g| g.standing = Some("222333".into()));
        rig.shows("222333").await;
        // It ended: a new one is offered and taken. None is asked for while one stands.
        rig.game.with(|g| {
            assert!(g.codes.is_empty(), "{:?}", g.codes);
            g.standing = None;
        });
        rig.game.until("a new code", |g| g.codes.len() == 1).await;
        let code = rig.game.with(|g| g.codes[0].clone());
        rig.shows(&code).await;
        rig.game.with(|g| g.paired = true);
        rig.polled().await;
    });
}

#[test]
fn a_model_chosen_as_the_connection_drops_is_the_default_after_it_is_back() {
    run(async {
        let rig = rig(FakeGame::start(), PASSWORD);
        let _run = rig.start();
        rig.polled().await;
        rig.shell.command("model =second");
        rig.game.drop_connections();
        rig.game.until("connected again", |g| g.logins == 2).await;
        rig.game
            .until("the game is told the new default", |g| {
                g.asked("models")
                    .last()
                    .is_some_and(|m| m["default"] == "second")
            })
            .await;
        rig.game.push(11, "message", json!({"text": "hello there"}));
        rig.game
            .until("answered", |g| !g.asked("say").is_empty())
            .await;
        let asked = rig.model.seen("hello there");
        assert_eq!(asked[0]["model"], "second");
    });
}

#[test]
fn a_game_without_the_mod_is_said_once_and_played_in_once_it_has_it() {
    run(async {
        let rig = rig(FakeGame::start(), PASSWORD);
        rig.game.with(|g| g.has_mod = false);
        let _run = rig.start();
        for tries in 1..=3 {
            rig.game.until("another try", |g| g.logins == tries).await;
            skip(Duration::from_secs(6)).await;
        }
        assert_eq!(rig.logged("mod isn't loaded"), 1);
        rig.game.with(|g| g.has_mod = true);
        skip(Duration::from_secs(6)).await;
        rig.polled().await;
    });
}

/// The game's list and the terminal's `model` come from `Shell.profiles`: with what the detection found, a coding CLI
/// installed on the machine is offered even though no profile for it was ever saved.
#[test]
fn the_sessions_model_list_includes_what_the_detection_found() {
    let dir = std::env::temp_dir().join(format!("aie-session-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let options = options(&dir);
    let config: Config = serde_json::from_str(
        r#"{"provider":"local","model":"sonnet","effort":"high","humor":2,"appId":"app","local":{"url":"http://127.0.0.1:11434","model":"qwen3:4b","context":16384}}"#,
    )
    .unwrap();
    let backend = Profiles::new(config.clone(), options.clone())
        .current()
        .expect("a local backend needs no key");
    let mut found = Detection::default();
    found
        .cli
        .insert("claude-code".into(), vec!["sonnet".into()]);
    found.cli.insert("codex".into(), vec!["gpt-5.5".into()]);
    let shell = Shell::with_detection(config, options, backend, Rc::new(found));
    let providers: Vec<String> = shell
        .profiles
        .choices()
        .iter()
        .map(|c| c.provider.clone())
        .collect();
    for want in ["local", "claude-code", "codex"] {
        assert!(
            providers.iter().any(|p| p == want),
            "{want} in {providers:?}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Two saved games: choosing the other leaves the one played on alone, and nothing said in one is told in the other. The
/// pairing and an engineer's own model stay with their game.
#[test]
fn choosing_another_saved_game_moves_there_and_each_keeps_its_own_conversation() {
    run(async {
        let rig = rig(FakeGame::start(), PASSWORD);
        let other = FakeGame::start();
        other.with(|g| {
            g.session = "save2".into();
            g.paired = false;
        });
        let mut saved = rig.shell.profiles.config.borrow().clone();
        engineer_core::config::save_config(
            &mut saved,
            &engineer_core::config::SaveOptions {
                config: rig.options.clone(),
                changes: [(
                    engineer_core::credentials::Slot::Rcon,
                    engineer_core::config::Change::Value(PASSWORD.into()),
                )]
                .into(),
                ..Default::default()
            },
        )
        .unwrap();
        let port = i64::from(other.port);
        crate::games::add(
            &rig.options,
            "Other",
            "127.0.0.1",
            port,
            Some(PASSWORD),
            false,
        )
        .unwrap();
        let _run = rig.start();
        // (The rig's settings take the saved password's binding at their first look, and connect anew with it.)
        rig.game.until("connected with it", |g| g.logins == 2).await;
        rig.game.with(|g| g.requests.clear());
        rig.polled().await;
        let say = async |game: &FakeGame, text: &str| {
            game.push(11, "message", json!({"text": text}));
            game.until("answered", |g| !g.asked("say").is_empty()).await;
            rig.model.seen(text)
        };
        rig.shell.command("model set --engineer 11 =second");
        rig.game
            .until("the game is told its own model", |g| {
                g.asked("model").iter().any(|m| m["active"] == "second")
            })
            .await;
        let asked = say(&rig.game, "words for the first").await;
        assert_eq!(asked[0]["model"], "second");

        crate::games::choose(&rig.options, "Other", None, false).unwrap();
        // Not paired there: a code of its own, and nothing is played until it is typed.
        other.until("a code", |g| g.codes.len() == 1).await;
        assert!(other.with(|g| g.asked("poll").is_empty()));
        other.with(|g| g.paired = true);
        other
            .until("played in", |g| !g.asked("poll").is_empty())
            .await;
        let polls = rig.game.with(|g| g.asked("poll").len());
        let asked = say(&other, "words for the other").await;
        assert!(!asked[0].to_string().contains("words for the first"));
        assert_eq!(asked[0]["model"], "first");
        assert_eq!(rig.game.with(|g| g.asked("poll").len()), polls);

        // Back: its own conversation is there, without the other's.
        rig.game.with(|g| g.requests.clear());
        crate::games::choose(&rig.options, "This PC", None, false).unwrap();
        let asked = say(&rig.game, "back again").await;
        assert_eq!(asked[0]["model"], "second");
        // (Still paired there: no code is asked for again.)
        assert!(rig.game.with(|g| g.codes.is_empty()));
        let told = asked[0].to_string();
        assert!(told.contains("words for the first") && !told.contains("words for the other"));
        let said = format!("{:?}", rig.said.lock().unwrap());
        assert!(!said.contains(PASSWORD), "a password in what the app says");
    });
}
