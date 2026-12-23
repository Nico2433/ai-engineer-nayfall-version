//! A model of its own for one engineer.
use super::*;

pub(super) fn model_key(id: i64) -> String {
    engineer_key("save1", 7, id)
}

#[test]
fn an_engineer_given_its_own_model_switches_alone_the_default_and_the_other_engineer_untouched() {
    run(async {
        let r = rig("own", &TWO);
        r.start().await;
        let asked = r.sup.request_engineer_model(Who::Number(2), "big").unwrap();
        assert_eq!(asked, vec![(12, 2, "Beta".to_string())]);
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            rows.iter()
                .map(|x| (x.model.as_str(), x.own_model))
                .collect::<Vec<_>>(),
            vec![("small", false), ("big", true)]
        );
        assert_eq!(
            *r.profiles.prepared.borrow(),
            vec!["big"],
            "prepared once, for Beta alone"
        );
        assert!(
            r.profiles.committed.borrow().is_empty(),
            "the default is not touched"
        );
        assert_eq!(*r.profiles.active.borrow(), "small");
        assert_eq!(
            std::fs::read_to_string(r.dir.join(format!("{}.model", model_key(12)))).unwrap(),
            "big"
        );
        assert!(!r.dir.join(format!("{}.model", model_key(11))).exists());
        // Each engineer's next turn goes to its own model.
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a"]);
        assert_eq!(*r.big.order.borrow(), vec!["b"]);
        // The mod is told: Beta's own model, Alpha's none (it follows the default).
        let told = r.modd.engineer_models.borrow().clone();
        assert!(
            told.iter()
                .any(|(id, p)| *id == 12 && p["active"] == json!("big")),
            "{told:?}"
        );
        assert!(
            told.iter()
                .all(|(id, p)| *id != 11 || p.get("active").is_none()),
            "{told:?}"
        );
        // A new default moves the follower and leaves Beta where it chose to be.
        r.sup.request_model("big", None);
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.request_model("small", None);
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            rows.iter()
                .map(|x| (x.model.as_str(), x.own_model))
                .collect::<Vec<_>>(),
            vec![("small", false), ("big", true)],
            "Beta kept its own through two default changes"
        );
        // `--all`: every engineer, each its own from then on.
        r.sup.request_engineer_model(Who::All, "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(r.sup.rows().iter().all(|x| x.model == "big" && x.own_model));
        assert!(r.sup.request_engineer_model(Who::Id(99), "big").is_err());
        assert!(r.sup.request_engineer_model(Who::Number(5), "big").is_err());
    });
}

#[test]
fn a_switch_hands_over_only_that_engineers_history_and_waits_for_its_turn() {
    run(async {
        let r = rig("handoff", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        // Both are in a turn (Alpha has the slot, Beta waits): Alpha is asked to switch, Beta is not.
        r.sup.request_engineer_model(Who::Id(11), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.rows()[0].switching.as_deref(), Some("big"));
        assert_eq!(r.sup.rows()[1].switching, None);
        assert_eq!(r.sup.rows()[1].model, "small");
        assert!(
            r.profiles.prepared.borrow().is_empty(),
            "nothing is prepared while its turn runs"
        );
        r.model.release.notify_one();
        settle().await;
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[1].model.as_str()),
            ("big", "small")
        );
        assert!(
            !r.log
                .borrow()
                .iter()
                .any(|l| l.starts_with("#2 Beta (id 12): model: now")),
            "no handoff for Beta: {:?}",
            r.log.borrow()
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.starts_with("#1 Alpha (id 11): model: now big")),
            "{:?}",
            r.log.borrow()
        );
        assert_eq!(
            r.modd.eng(11).say_text(),
            vec!["reply a"],
            "Alpha's turn finished on its old model"
        );
    });
}

#[test]
fn a_switch_that_cant_be_made_leaves_the_engineer_as_it_was_and_the_mod_and_owner_are_told() {
    run(async {
        let r = rig("failswitch", &TWO);
        r.start().await;
        r.sup.request_engineer_model(Who::Id(11), "ghost").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].own_model,
                rows[0].switching.clone()
            ),
            ("small", false, None)
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("couldn't switch to ghost, still on small")),
            "{:?}",
            r.log.borrow()
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 11
                    && p["error"]
                        .as_str()
                        .is_some_and(|e| e.contains("couldn't switch to ghost"))),
            "the mod is told why (said in its chat)"
        );
        // It still works on the old model.
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.eng(11).say_text(), vec!["reply a"]);
    });
}

#[test]
fn an_engineers_own_model_survives_a_restart_and_comes_back_from_the_mod_if_the_file_is_lost() {
    run(async {
        // Chosen earlier (kept beside its conversation): the host starts on it.
        let r = rig("restart", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "big").unwrap();
        r.start().await;
        assert_eq!(
            r.sup
                .rows()
                .iter()
                .map(|x| (x.model.as_str(), x.own_model))
                .collect::<Vec<_>>(),
            vec![("small", false), ("big", true)]
        );
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.big.order.borrow(), vec!["b"]);
        // No file, but the mod remembers what its host confirmed.
        let r = rig("mirror", &TWO);
        r.modd.roster.borrow_mut().engineers[1].model_active = Some("big".into());
        r.start().await;
        assert_eq!(r.sup.rows()[1].model, "big");
        assert!(r.sup.rows()[1].own_model);
        // A saved model that can't be made is never swapped for the default in silence: the engineer waits, on hold, and the owner is told.
        let r = rig("ghostfile", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "ghost").unwrap();
        r.start().await;
        let row = r.sup.rows()[1].clone();
        assert!(
            row.own_model
                && row.model_label.contains("ghost")
                && row.model_label.contains("not available"),
            "{row:?}"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("its model ghost can't be used")),
            "{:?}",
            r.log.borrow()
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 12
                    && p["error"]
                        .as_str()
                        .is_some_and(|e| e.contains("ghost") && e.contains("waits"))),
            "the owner is told in its chat"
        );
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.model.order.borrow().is_empty() && r.big.order.borrow().is_empty(),
            "no turn on any model while it waits"
        );
        // Given a model (the default here), it goes on.
        r.sup.follow_default(Who::Id(12)).unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.rows()[1].model, "small");
        assert!(!r.sup.rows()[1].own_model);
        assert_eq!(
            r.model.order.borrow().len(),
            1,
            "its waiting message is handled now"
        );
        // Removing an engineer takes its choice with its conversation.
        let r = rig("forget", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "big").unwrap();
        r.start().await;
        r.modd.roster.borrow_mut().engineers.retain(|e| e.id != 12);
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(!r.dir.join(format!("{}.model", model_key(12))).exists());
    });
}

#[test]
fn engineers_on_different_models_of_one_local_server_still_take_turns_at_its_one_slot() {
    run(async {
        let r = rig("sharedqueue", &TWO);
        r.model.hold.set(true);
        r.big.hold.set(true);
        r.start().await;
        r.sup.request_engineer_model(Who::Id(12), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            (r.queue().in_flight(), r.queue().waiting()),
            (1, 1),
            "one slot, whichever model"
        );
        assert_eq!(
            r.sup
                .rows()
                .iter()
                .map(|x| x.state)
                .collect::<Vec<_>>()
                .len(),
            2
        );
        r.model.release.notify_one();
        r.big.release.notify_one();
        settle().await;
    });
}

#[test]
fn an_engineers_request_from_the_game_is_taken_acknowledged_and_applied_and_a_name_the_app_doesnt_offer_is_refused_in_its_chat()
 {
    run(async {
        let r = rig("ingame", &TWO);
        r.start().await;
        r.modd.roster.borrow_mut().engineers[1].model_request = Some((5, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let told = r.modd.engineer_models.borrow().clone();
        assert!(
            told.iter().any(|(id, p)| *id == 12 && p["ack"] == json!(5)),
            "{told:?}"
        );
        assert!(
            told.iter().any(|(id, p)| *id == 12
                && p["active"] == json!("big")
                && p.get("pending").is_none()),
            "{told:?}"
        );
        assert_eq!(r.sup.rows()[1].model, "big");
        assert_eq!(
            r.sup.rows()[0].model,
            "small",
            "the other engineer is not asked"
        );
        // The mod kept the request until it saw the ack: taken once, however many rounds it is still listed.
        let before = r.profiles.prepared.borrow().len();
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.profiles.prepared.borrow().len(),
            before,
            "a request still listed is not applied twice"
        );
        // A name that is not in the list: refused with a line for the owner, acknowledged so it goes.
        r.modd.roster.borrow_mut().engineers[0].model_request = Some((6, "never-offered".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let told = r.modd.engineer_models.borrow().clone();
        assert!(
            told.iter()
                .any(|(id, p)| *id == 11 && p["ack"] == json!(6) && p["error"].is_string()),
            "{told:?}"
        );
        assert_eq!(r.sup.rows()[0].model, "small");
        assert!(
            !r.log.borrow().iter().any(|l| l.contains("never-offered")),
            "the game's text stays out of the log"
        );
    });
}

#[test]
fn who_is_an_id_a_number_or_all() {
    assert_eq!(Who::parse("12"), Some(Who::Id(12)));
    assert_eq!(Who::parse("#2"), Some(Who::Number(2)));
    assert_eq!(Who::parse(" ALL "), Some(Who::All));
    assert_eq!(Who::parse("#"), None);
    assert_eq!(Who::parse("two"), None);
}

#[test]
fn an_engineers_request_survives_a_reconnect_it_is_acknowledged_only_when_its_switch_is_done() {
    run(async {
        let r = rig("reconnect", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        r.modd.roster.borrow_mut().engineers[0].model_request = Some((7, "big".into()));
        r.sup.tick().await.unwrap();
        assert!(
            !r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(_, p)| p["ack"] == json!(7)),
            "not acknowledged while its switch waits for the turn to end"
        );
        // The connection is lost and made again: the hosts are made anew from the roster, which still lists the request.
        r.sup.drop_all("reconnect").await;
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].own_model,
                rows[0].switching.clone()
            ),
            ("big", true, None),
            "{rows:?}"
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 11 && p["ack"] == json!(7) && p["active"] == json!("big")),
            "acknowledged with the new model once done: {:?}",
            r.modd.engineer_models.borrow()
        );
    });
}

#[test]
fn a_follower_asked_a_b_a_while_busy_ends_on_a_following_a() {
    run(async {
        let r = rig("aba", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.request_model("big", None);
        r.sup.tick().await.unwrap();
        assert_eq!(r.sup.rows()[0].switching.as_deref(), Some("big"));
        r.sup.request_model("small", None);
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.sup.rows()[0].switching,
            None,
            "the switch whose target is what it runs is cancelled"
        );
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[0].own_model),
            ("small", false),
            "{rows:?}"
        );
        assert!(r.big.order.borrow().is_empty(), "never moved");
        assert!(
            r.log
                .borrow()
                .iter()
                .all(|l| !l.contains("#1 Alpha (id 11): model: now")),
            "no handoff: {:?}",
            r.log.borrow()
        );
    });
}

#[test]
fn a_saved_model_is_waited_for_until_the_first_look_at_the_machine_is_done_and_a_name_from_before_an_update_is_mapped()
 {
    run(async {
        // Not found yet: the engineer is not made (nothing at all for it) until the model is found.
        let r = rig("detecting", &TWO);
        r.profiles.ready.set(false);
        r.profiles.hide.borrow_mut().push("big".into());
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "big").unwrap();
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.ids(), vec![11], "Beta waits for the first detection");
        assert_eq!(r.modd.scopes_of(12), 0, "nothing was made for it");
        r.profiles.hide.borrow_mut().clear();
        r.profiles.ready.set(true);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.ids(), vec![11, 12]);
        assert_eq!(
            (r.sup.rows()[1].model.as_str(), r.sup.rows()[1].own_model),
            ("big", true),
            "found: its own model, no default in its place"
        );
        // The wait is bounded: past it, the engineer is made on hold and the owner told.
        let r = rig("detecting2", &TWO);
        r.profiles.ready.set(false);
        r.profiles.hide.borrow_mut().push("big".into());
        r.sup.defer_limit.set(std::time::Duration::ZERO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "big").unwrap();
        r.start().await;
        assert!(
            r.sup.rows()[1].model_label.contains("not available"),
            "{:?}",
            r.sup.rows()
        );
        // A name from before an update stands for exactly one model now.
        let r = rig("alias", &TWO);
        r.profiles
            .aliases
            .borrow_mut()
            .push(("old-big".into(), "big".into()));
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "old-big").unwrap();
        r.start().await;
        assert_eq!(r.sup.rows()[1].model, "big");
        assert_eq!(
            std::fs::read_to_string(r.dir.join(format!("{}.model", model_key(12)))).unwrap(),
            "big",
            "the file says the current name now"
        );
    });
}

#[test]
fn the_games_model_wins_over_a_stale_file_and_a_switch_that_cant_be_saved_is_put_back() {
    run(async {
        let r = rig("disagree", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "small").unwrap();
        r.modd.roster.borrow_mut().engineers[1].model_active = Some("big".into());
        r.start().await;
        assert_eq!(
            r.sup.rows()[1].model,
            "big",
            "what the game shows is what runs"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("saved model (small) and the game's (big) differ")),
            "{:?}",
            r.log.borrow()
        );
        assert_eq!(
            std::fs::read_to_string(r.dir.join(format!("{}.model", model_key(12)))).unwrap(),
            "big",
            "the file agrees again"
        );
        // A choice that can't be written is not a switch: the engineer stays on its model and its history is put back.
        let r = rig("nosave", &TWO);
        r.start().await;
        std::fs::create_dir(r.dir.join(format!("{}.model", model_key(11)))).unwrap();
        r.sup.request_engineer_model(Who::Id(11), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].own_model,
                rows[0].switching.clone()
            ),
            ("small", false, None),
            "{rows:?}"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("couldn't switch to big, still on small")
                    && l.contains("couldn't be saved")),
            "{:?}",
            r.log.borrow()
        );
        // Going back to following the default needs the saved choice removed: one that can't be removed is a failure too.
        let r = rig("noremove", &TWO);
        r.start().await;
        r.sup.request_engineer_model(Who::Id(11), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        std::fs::remove_file(r.dir.join(format!("{}.model", model_key(11)))).unwrap();
        std::fs::create_dir_all(r.dir.join(format!("{}.model", model_key(11))).join("keep"))
            .unwrap();
        r.sup.follow_default(Who::Id(11)).unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[0].own_model),
            ("big", true),
            "{rows:?}"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("couldn't be removed")),
            "{:?}",
            r.log.borrow()
        );
    });
}

#[test]
fn no_turn_starts_on_the_old_model_once_a_switch_is_asked_for() {
    run(async {
        let r = rig("holdfirst", &TWO);
        r.start().await;
        r.sup.request_engineer_model(Who::Id(11), "big").unwrap();
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.model.order.borrow().is_empty(),
            "the message didn't start a turn on the old model"
        );
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            *r.big.order.borrow(),
            vec!["a"],
            "it is handled on the new one"
        );
        // The same for a request taken from the game.
        r.say(12, "b");
        r.modd.roster.borrow_mut().engineers[1].model_request = Some((3, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.model.order.borrow().is_empty(),
            "{:?}",
            r.model.order.borrow()
        );
    });
}

#[test]
fn the_models_are_published_once_and_again_when_the_mod_lost_them() {
    run(async {
        let r = rig("republish", &TWO);
        r.start().await;
        let once = r.modd.published.borrow().len();
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.modd.published.borrow().len(),
            once,
            "unchanged: not sent again"
        );
        // Paired again or a reloaded save: the mod no longer has them.
        r.modd.roster.borrow_mut().models_known = false;
        r.sup.tick().await.unwrap();
        assert_eq!(r.modd.published.borrow().len(), once + 1);
        // Nothing secret or address-like in what's sent.
        let all = Value::Array(r.modd.published.borrow().clone())
            .to_string()
            .to_lowercase();
        assert!(!["http", "key", "url"].iter().any(|w| all.contains(w)));
    });
}

#[test]
fn every_engineers_targets_stay_in_the_published_catalog() {
    run(async {
        let r = rig("targets", &TWO);
        r.modd.roster.borrow_mut().engineers[1].model_request = Some((3, "big".into()));
        r.start().await;
        let shown = |r: &Rig| {
            r.modd.published.borrow().last().unwrap()["catalog"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["name"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert!(shown(&r).contains(&"big".to_string()) && shown(&r).contains(&"small".to_string()));
    });
}

#[test]
fn an_unavailable_override_is_told_as_it_is_and_survives_connection_after_connection_without_the_owner()
 {
    run(async {
        let r = rig("unavailable", &TWO);
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "ghost").unwrap();
        r.start().await;
        let told = r.modd.engineer_models.borrow().clone();
        let last = told
            .iter()
            .rev()
            .find(|(id, _)| *id == 12)
            .expect("told")
            .1
            .clone();
        assert_eq!(
            (last["active"].clone(), last["unavailable"].clone()),
            (json!("ghost"), json!(true)),
            "the override, never the default's name: {told:?}"
        );
        // The game now holds what the app told it; two more connections later, with no one choosing anything, it is still paused.
        for _ in 0..2 {
            r.modd.roster.borrow_mut().engineers[1].model_active = Some("ghost".into());
            std::fs::remove_file(r.dir.join(format!("{}.model", model_key(12)))).ok();
            r.sup.drop_all("reconnect").await;
            r.sup.tick().await.unwrap();
            settle().await;
            let row = r.sup.rows()[1].clone();
            assert!(
                row.own_model
                    && row.model_label.contains("ghost")
                    && row.model_label.contains("not available"),
                "{row:?}"
            );
            r.say(12, "b");
            r.sup.tick().await.unwrap();
            settle().await;
            assert!(
                r.model.order.borrow().is_empty() && r.big.order.borrow().is_empty(),
                "still on hold"
            );
        }
    });
}

#[test]
fn a_message_queued_in_the_round_a_default_is_asked_for_waits_for_the_new_backend() {
    run(async {
        let r = rig("sameround", &TWO);
        r.start().await;
        r.say(11, "a");
        r.modd.roster.borrow_mut().default_request = Some((9, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.model.order.borrow().is_empty(),
            "no turn on the model that is going: {:?}",
            r.model.order.borrow()
        );
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.big.order.borrow(), vec!["a"], "it ran on the new one");
        assert_eq!(*r.profiles.committed.borrow(), vec!["big"]);
    });
}
