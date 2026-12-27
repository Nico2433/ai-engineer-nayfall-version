//! What is saved while the app plays reaches it.
use super::run_tests::*;
use super::*;
use ai_engineer::commands::{ServerInput, WizardInput};
use engineer_core::prompt::personality;
use serde_json::json;

/// Tells the engineer something, once it listens, and returns the request the model got for it.
async fn asks(rig: &Rig, words: &str) -> String {
    let polls = rig.game.with(|g| g.asked("poll").len());
    rig.game
        .until("polled", |g| g.asked("poll").len() > polls)
        .await;
    rig.game.push(11, "message", json!({"text": words}));
    wait("a request with it", || !rig.model.seen(words).is_empty()).await;
    rig.model.seen(words)[0].to_string()
}

fn escaped(text: &str) -> String {
    serde_json::to_string(text)
        .unwrap()
        .trim_matches('"')
        .into()
}

#[tokio::test]
async fn a_saved_humor_is_the_engineers_from_its_next_turn_and_stays_after_a_lost_connection() {
    let rig = rig();
    rig.model.always_says("All quiet.");
    rig.act(Action::Start);
    let (witty, comedian) = (
        escaped(&personality(Some(2))),
        escaped(&personality(Some(3))),
    );
    assert!(asks(&rig, "the first thing").await.contains(&witty));
    rig.act(Action::SetHumor(3));
    rig.told("saved", |u| matches!(u, Update::Notice(n) if n.ok))
        .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let request = asks(&rig, "the second thing").await;
    assert!(request.contains(&comedian) && !request.contains(&witty));
    rig.game.drop_connections();
    rig.game.until("connected again", |g| g.logins == 2).await;
    assert!(asks(&rig, "the third thing").await.contains(&comedian));
}

#[tokio::test]
async fn a_turn_ends_with_the_prompt_it_began_with() {
    let rig = rig();
    rig.thinking("look around please").await;
    rig.act(Action::SetHumor(3));
    rig.told("saved", |u| matches!(u, Update::Notice(n) if n.ok))
        .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    rig.model.calls("observe");
    let asked = || rig.model.seen("look around please");
    wait("the turn's second request", || asked().len() == 2).await;
    assert_eq!(asked()[0]["system"], asked()[1]["system"]);
}

#[tokio::test]
async fn a_saved_game_address_moves_the_running_app_there() {
    let rig = rig();
    rig.model.always_says("All quiet.");
    rig.act(Action::Start);
    rig.game
        .until("polled", |g| !g.asked("poll").is_empty())
        .await;
    let other = FakeGame::start();
    rig.act(Action::SaveGame {
        host: "127.0.0.1".into(),
        port: other.port.into(),
        password: Some(PASSWORD.into()),
    });
    other.until("polled", |g| !g.asked("poll").is_empty()).await;
    let polls = rig.game.with(|g| g.asked("poll").len());
    tokio::time::sleep(Duration::from_millis(1200)).await;
    rig.game
        .with(|g| assert_eq!(g.asked("poll").len(), polls, "still asked"));
}

#[tokio::test]
async fn save_and_start_while_it_waits_for_a_game_plays_with_what_was_saved() {
    let rig = rig();
    rig.model.always_says("All quiet.");
    // (Nothing listens there: the app waits for Factorio.)
    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = nobody.local_addr().unwrap().port();
    drop(nobody);
    let save_game = |port: u16| Action::SaveGame {
        host: "127.0.0.1".into(),
        port: port.into(),
        password: Some(PASSWORD.into()),
    };
    rig.act(save_game(port));
    rig.act(Action::Start);
    rig.told("waiting", |u| {
        matches!(u, Update::Event(Event::Waiting { .. }, _))
    })
    .await;
    rig.act(Action::Wizard {
        input: WizardInput {
            brain: Brain::Server(ServerInput {
                backend: Backend::Local,
                local_api: Some(LocalApi::Messages),
                url: rig.model.url.clone(),
                model: "third".into(),
                context: 65536,
                think: Some(false),
                key: None,
                effort: None,
            }),
            host: "127.0.0.1".into(),
            port: rig.game.port.into(),
            password: PASSWORD.into(),
            humor: 3,
            effort: None,
        },
        start: true,
    });
    let request = asks(&rig, "hello there").await;
    assert!(request.contains(&escaped(&personality(Some(3)))));
    assert!(request.contains(r#""model":"third""#), "{request}");
}

#[tokio::test]
async fn a_server_saved_while_it_plays_adds_its_models_to_the_games_list_and_the_windows() {
    let rig = rig();
    rig.model.always_says("All quiet.");
    rig.act(Action::Start);
    let listed = |g: &State, id: &str| {
        let last = g.asked("models").last().cloned();
        last.is_some_and(|m| m["catalog"].to_string().contains(id))
    };
    rig.game
        .until("the first look is told", |g| listed(g, "fake-model"))
        .await;
    let other = FakeModel::start();
    other.always_says("All quiet.");
    other.lists("only-there");
    rig.act(Action::SaveServer(ServerInput {
        backend: Backend::Local,
        local_api: Some(LocalApi::Messages),
        url: other.url.clone(),
        model: "fake-model".into(),
        context: 65536,
        think: Some(false),
        key: None,
        effort: None,
    }));
    rig.game
        .until("the new server's models", |g| listed(g, "only-there"))
        .await;
    rig.told(
        "the window's list",
        |u| matches!(u, Update::Overview(o) if format!("{:?}", o.providers).contains("only-there")),
    )
    .await;
}

#[tokio::test]
async fn a_mistake_in_config_json_is_shown_and_neither_start_nor_the_wizard_goes_over_it() {
    let rig = rig();
    let file = rig.opts.config_file(false).unwrap();
    std::fs::write(&file, "{ \"provider\": }").unwrap();
    let path = file.display().to_string();
    rig.forget();
    rig.act(Action::SetHumor(1));
    let named = |text: &str| text.contains(&path) && text.contains("line 1");
    rig.told(
        "not saved",
        |u| matches!(u, Update::Notice(n) if !n.ok && named(&n.text)),
    )
    .await;
    rig.told("shown", |u| matches!(u, Update::Error(e) if named(e)))
        .await;
    rig.forget();
    rig.act(Action::Start);
    rig.told("not started", |u| matches!(u, Update::Error(e) if named(e)))
        .await;
    rig.act(Action::Wizard {
        input: WizardInput {
            brain: Brain::Cli {
                kind: CliKind::Codex,
                model: None,
            },
            host: "127.0.0.1".into(),
            port: 1,
            password: "p".into(),
            humor: 2,
            effort: None,
        },
        start: false,
    });
    rig.told(
        "the wizard says it",
        |u| matches!(u, Update::WizardError(e) if named(e)),
    )
    .await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ \"provider\": }");
}
