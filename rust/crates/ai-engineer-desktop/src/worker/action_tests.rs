//! What each thing the window asks does. (Not here, for what they would touch on this computer: installing the mod or saving its
//! zip, opening a folder or a terminal, looking for Factorio's settings, Anthropic's check of a key, downloading an update.)
use super::run_tests::*;
use super::*;
use ai_engineer::commands::KeyState;

impl Rig {
    /// Asks for `action` and waits for what is said of it, then for the settings as `holds` wants them.
    async fn saves(&self, action: Action, holds: impl Fn(&Overview) -> bool) {
        let what = format!("{action:?}");
        self.forget();
        self.act(action);
        self.told(&format!("{what}: said"), |u| matches!(u, Update::Notice(_)))
            .await;
        assert_eq!(self.count(refused), 0, "{what}");
        self.told(
            &format!("{what}: shown"),
            |u| matches!(u, Update::Overview(o) if holds(o)),
        )
        .await;
    }
}

fn refused(u: &Update) -> bool {
    matches!(u, Update::Notice(n) if !n.ok)
}

#[tokio::test]
async fn each_setting_is_saved_and_shown() {
    let rig = rig();
    rig.saves(Action::SetHumor(3), |o| o.manner.level() == 3)
        .await;
    let effort = |value: &str| Action::SetModelEffort {
        name: "codex".into(),
        value: value.into(),
    };
    let own = |o: &Overview| {
        o.providers
            .iter()
            .flat_map(|p| &p.models)
            .find(|m| m.name == "codex")
            .and_then(|m| m.effort.own.clone())
    };
    rig.saves(effort("high"), move |o| own(o).as_deref() == Some("high"))
        .await;
    rig.saves(Action::SetCheats(true), |o| o.cheats == Some(true))
        .await;
    rig.saves(Action::SetThink(true), |o| o.think == Some(true))
        .await;
    rig.saves(Action::ChooseModel("second".into()), |o| {
        o.active_profile == "second"
    })
    .await;
    rig.saves(Action::SetUpdatePolicy(UpdatePolicy::Notify), |o| {
        o.updates == UpdatePolicy::Notify
    })
    .await;
    let key = |value: Option<&str>| Action::SetKey {
        slot: Slot::Local,
        value: value.map(String::from),
    };
    let local = |state| move |o: &Overview| o.keys.contains(&(Slot::Local, state));
    rig.saves(key(Some("a-key")), local(KeyState::Saved)).await;
    rig.saves(key(None), local(KeyState::NotSet)).await;
    let game = Action::SaveGame {
        host: "10.0.0.2".into(),
        port: 27016,
        password: Some("another".into()),
    };
    let there = Some(("10.0.0.2".into(), 27016));
    rig.saves(game, |o| o.game == there).await;
    // (Elsewhere it is not this folder's but the computer's own.)
    #[cfg(target_os = "linux")]
    for on in [true, false] {
        rig.saves(Action::SetStartWithOs(on), |o| o.start_with_os == on)
            .await;
    }
    // What can't be is refused, and changes nothing.
    rig.forget();
    rig.act(effort("enormous"));
    rig.told("refused", refused).await;
    let o = commands::overview(&rig.opts, &Default::default()).unwrap();
    assert_eq!(own(&o).as_deref(), Some("high"));
}

#[tokio::test]
async fn a_server_is_asked_for_its_models_and_a_refresh_finds_new_ones() {
    let rig = rig();
    for target in [
        ModelsTarget::Page,
        ModelsTarget::Wizard,
        ModelsTarget::LocalPage(Some(LocalApi::Messages)),
        ModelsTarget::LocalWizard(Some(LocalApi::ChatCompletions)),
    ] {
        rig.act(Action::ListModels {
            url: rig.model.url.clone(),
            key: None,
            target,
        });
        rig.told(&format!("the list for {target:?}"), |u| {
            matches!(u, Update::Models { target: to, url, result: Ok(list), .. }
                if *to == target && *url == rig.model.url && list.contains(&"fake-model".into()))
        })
        .await;
    }
    for (action, new) in [
        (Action::RefreshModels, "new-one"),
        (Action::OpenCodeRefresh, "new-two"),
    ] {
        // (Asked while a look goes on that has asked the server already: it isn't lost.)
        rig.model.holds_lists(true);
        rig.act(Action::RefreshModels);
        wait("a look", || rig.model.holding()).await;
        rig.model.lists(new);
        rig.act(action);
        rig.model.holds_lists(false);
        rig.told(
            new,
            |u| matches!(u, Update::Overview(o) if format!("{:?}", o.providers).contains(new)),
        )
        .await;
    }
}

#[tokio::test]
async fn what_cant_be_done_is_said() {
    let rig = rig();
    let integration = || "openrouter".to_string();
    for action in [
        Action::OpenCodeLogin,
        Action::OpenCodeLoadProviders,
        Action::OpenCodeSignOut {
            integration: integration(),
        },
        Action::OpenCodeConnect {
            integration: integration(),
            key: crate::model::Secret("a-key".into()),
        },
    ] {
        let what = format!("{action:?}");
        rig.forget();
        rig.act(action);
        rig.told(
            &what,
            |u| matches!(u, Update::Notice(n) if !n.ok && n.text.contains("OpenCode isn't installed")),
        )
        .await;
    }
    rig.forget();
    rig.act(Action::CheckUpdates);
    rig.told(
        "updates are off",
        |u| matches!(u, Update::Release(t) if t.contains("Updates are off")),
    )
    .await;
    // What needs a running app says so.
    for action in [
        Action::Unpair,
        Action::SetEngineerModel {
            engineer: 11,
            name: None,
        },
    ] {
        rig.forget();
        rig.act(action);
        rig.told(
            "not running",
            |u| matches!(u, Update::Event(Event::Log(l), _) if l.contains("isn't running")),
        )
        .await;
    }
}

#[tokio::test]
async fn an_engineers_model_the_default_and_unpair_reach_the_running_app() {
    let rig = rig();
    rig.model.always_says("All quiet.");
    rig.act(Action::Start);
    let runs_on = |name: &str, own: bool| {
        let name = name.to_string();
        move |u: &Update| {
            matches!(u, Update::Event(Event::Engineers(rows), _)
                if rows.iter().any(|r| r.id == 11 && r.model == name && r.own_model == own))
        }
    };
    rig.told("at first", runs_on("first", false)).await;
    let own = |name: Option<&str>| Action::SetEngineerModel {
        engineer: 11,
        name: name.map(String::from),
    };
    rig.act(own(Some("second")));
    rig.told("its own", runs_on("second", true)).await;
    rig.forget();
    rig.act(own(None));
    rig.told("the default again", runs_on("first", false)).await;
    rig.act(Action::ChooseModel("second".into()));
    rig.told("another default", runs_on("second", false)).await;
    rig.act(Action::Unpair);
    rig.game
        .until("let go", |g| !g.asked("unpair").is_empty())
        .await;
    rig.told("a new code", |u| {
        matches!(u, Update::Event(Event::PairingCode(_), _))
    })
    .await;
}
