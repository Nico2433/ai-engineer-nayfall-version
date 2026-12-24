//! A default model chosen in game, and what each engineer reports.
use super::*;

#[test]
fn a_default_model_asked_for_in_game_is_saved_at_once_and_each_engineer_without_a_model_of_its_own_switches_at_its_own_turn_boundary()
 {
    run(async {
        let r = rig("models", &TWO);
        r.model.hold.set(true);
        r.start().await;
        // Alpha is in a turn when the request comes; Beta is idle.
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        r.modd.roster.borrow_mut().default_request = Some((9, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.pending_model(), None, "the default is made at once");
        assert_eq!(
            *r.profiles.committed.borrow(),
            vec!["big"],
            "saved once, whoever is in a turn"
        );
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].switching.as_deref(),
                rows[1].model.as_str()
            ),
            ("small", Some("big"), "big"),
            "Alpha waits for its turn to end, Beta (idle) switched at once: {rows:?}"
        );
        // Beta's message goes to the new model; Alpha's turn is still on the old one.
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a"]);
        // (One local server, one slot: Beta's request is in line behind Alpha's, whichever model each is on.)
        assert_eq!((r.queue().in_flight(), r.queue().waiting()), (1, 1));
        // Alpha's request ends: Beta's goes to the new model; Alpha's turn ends, it switches.
        r.model.release.notify_one();
        settle().await;
        assert_eq!(
            *r.big.order.borrow(),
            vec!["b"],
            "Beta's message went to the new model"
        );
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[0].switching.clone()),
            ("big", None),
            "{rows:?}"
        );
        assert!(
            rows.iter().all(|x| !x.own_model),
            "both still follow the default"
        );
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(9))
        );
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["default"] == json!("big")),
            "the app's active model is published as the default"
        );
    });
}

#[test]
fn if_the_default_cant_be_saved_nobody_switches_and_the_owner_is_told_why() {
    run(async {
        let r = rig("badcommit", &TWO);
        r.start().await;
        r.profiles.fail_commit.set(true);
        r.modd.roster.borrow_mut().default_request = Some((3, "big".into()));
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.pending_model(), None, "the request is over");
        assert!(r.profiles.committed.borrow().is_empty());
        assert_eq!(*r.profiles.active.borrow(), "small");
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("couldn't make big the default")
                    && l.contains("can't be written")),
            "{:?}",
            r.log.borrow()
        );
        // Both go on with the old model.
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.order.borrow().len(), 2);
        assert_eq!(r.big.order.borrow().len(), 0);
        assert_eq!(r.modd.eng(11).say_text(), vec!["reply a"]);
    });
}

#[test]
fn an_in_game_request_keeps_the_pairing_it_was_made_under_across_a_reconnect_and_dies_under_another()
 {
    run(async {
        let r = rig("pairing", &TWO);
        r.start().await;
        r.sup.request_model("big", Some(5));
        assert_eq!(
            r.sup.pending_request(),
            Some(("big".to_string(), Some(5), Some("save1".to_string()))),
            "the next session gets the pairing too"
        );
        // The app is paired again before it was applied: the request is dropped, not carried to the new pairing.
        r.modd.roster.borrow_mut().pairing = 6;
        r.sup.tick().await.unwrap();
        assert_eq!(r.sup.pending_model(), None);
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("chosen in game before the app was paired again"))
        );
        // The terminal's request (no pairing) survives a re-pair.
        r.sup.request_model("big", None);
        r.modd.roster.borrow_mut().pairing = 7;
        r.sup.tick().await.unwrap();
        assert_eq!(
            *r.profiles.committed.borrow(),
            vec!["big"],
            "the terminal's request survived the re-pair and was applied"
        );
    });
}

#[test]
fn each_engineer_reports_idle_busy_or_waiting_for_the_model_and_its_lines_carry_number_name_and_id()
{
    use crate::events::EngineerState::*;
    run(async {
        let r = rig("rows", &TWO);
        r.model.hold.set(true);
        r.start().await;
        let states = |r: &Rig| {
            r.sup
                .rows()
                .iter()
                .map(|x| (x.id, x.state))
                .collect::<Vec<_>>()
        };
        assert_eq!(states(&r), vec![(11, Idle), (12, Idle)]);
        assert_eq!(
            r.reports.borrow().last().map(|v| v.len()),
            Some(2),
            "the window is told who is hosted"
        );
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            states(&r),
            vec![(11, Busy), (12, Waiting)],
            "a holds the slot, b waits for it"
        );
        r.sup.tick().await.unwrap(); // (the window is told at the end of each round)
        assert_eq!(
            r.reports.borrow().last().unwrap()[1].state,
            Waiting,
            "and the window is told"
        );
        r.model.release.notify_one();
        settle().await;
        assert_eq!(
            states(&r),
            vec![(11, Idle), (12, Busy)],
            "a is done; b got its slot"
        );
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        assert_eq!(states(&r), vec![(11, Idle), (12, Idle)]);
        let told = r.reports.borrow().len();
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.reports.borrow().len(),
            told,
            "nothing changed: nothing said"
        );
        // Lines of an engineer with siblings carry its label, which the window reads back.
        let lines = r.log.borrow().clone();
        assert!(
            lines.iter().any(|l| l.starts_with("#2 Beta (id 12): ")),
            "{lines:?}"
        );
        let (who, rest) = crate::events::split_label("#2 Beta (id 12): error: boom");
        assert_eq!((who, rest), (Some((2, 12)), "error: boom"));
        assert_eq!(
            crate::events::split_label("#x Beta (id 12): hi"),
            (None, "#x Beta (id 12): hi")
        );
        assert_eq!(
            crate::events::split_label("plain line"),
            (None, "plain line")
        );
        // One that goes leaves the list.
        r.modd.roster.borrow_mut().engineers.retain(|e| e.id != 12);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            r.reports
                .borrow()
                .last()
                .unwrap()
                .iter()
                .map(|x| x.id)
                .collect::<Vec<_>>(),
            vec![11]
        );
    });
}

#[test]
fn an_in_game_request_after_a_failed_turn_is_taken_logged_applied_and_acknowledged() {
    run(async {
        let r = rig("afterfail", &TWO);
        r.model.fail.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.log.borrow().iter().any(|l| l.contains("error")),
            "the turn failed: {:?}",
            r.log.borrow()
        );
        assert!(!r.sup.busy(), "a failed turn is over");
        // The owner picks another model in game.
        r.modd.roster.borrow_mut().default_request = Some((4, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter().any(|l| l.contains("model: big chosen in game")),
            "{log:?}"
        );
        assert_eq!(*r.profiles.committed.borrow(), vec!["big"], "{log:?}");
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(4)),
            "acknowledged"
        );
    });
}

#[test]
fn a_choice_made_from_what_the_game_was_shown_is_honoured_even_if_the_list_moved_on_and_an_unknown_one_is_said_not_swallowed()
 {
    run(async {
        let r = rig("offered", &TWO);
        r.start().await;
        // The game was shown the catalog (small, big). Then a look at the machine failed and the live list lost "big".
        r.sup.tick().await.unwrap();
        let gone = Rc::new(RefCell::new(Vec::<String>::new()));
        assert!(
            r.modd.published.borrow().iter().any(|p| p["catalog"]
                .as_array()
                .is_some_and(|a| a.iter().any(|e| e["name"] == "big"))),
            "big was shown to the game"
        );
        r.profiles.hide.borrow_mut().push("big".into());
        drop(gone);
        r.modd.roster.borrow_mut().default_request = Some((5, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter().any(|l| l.contains("model: big chosen in game")),
            "the owner's choice is logged, not dropped silently: {log:?}"
        );
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(5)),
            "and acknowledged"
        );
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        // Not just a line in the log: the model in use is the one the owner chose from what they were shown.
        assert_eq!(*r.profiles.committed.borrow(), vec!["big"]);
        assert_eq!(*r.profiles.active.borrow(), "big");
        // A name the game never had: said, and not taken.
        r.modd.roster.borrow_mut().default_request = Some((6, "never-offered".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter()
                .any(|l| l.contains("request 6 from the game isn't one the app offers")),
            "{log:?}"
        );
        assert!(
            !log.iter().any(|l| l.contains("never-offered")),
            "the game's text stays out of the log: {log:?}"
        );
    });
}

#[test]
fn a_newer_in_game_choice_for_a_busy_engineer_replaces_the_one_waiting_and_only_it_is_applied() {
    run(async {
        let r = rig("replace", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        // Alpha is in a turn (held by the model): its owner asks for "big", then changes their mind to "small" (its own choice).
        r.modd.roster.borrow_mut().engineers[0].model_request = Some((7, "big".into()));
        r.sup.tick().await.unwrap();
        assert_eq!(r.sup.rows()[0].switching.as_deref(), Some("big"));
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 11 && p["pending"] == json!("big") && p.get("ack").is_none()),
            "taken: its switch in progress is told, the request is kept (acknowledged when it is done)"
        );
        r.modd.roster.borrow_mut().engineers[0].model_request = Some((8, "small".into()));
        r.sup.tick().await.unwrap();
        assert_eq!(
            r.sup.rows()[0].switching.as_deref(),
            Some("small"),
            "the newer choice stands"
        );
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            !r.profiles.prepared.borrow().contains(&"big".to_string()),
            "big was never prepared"
        );
        let rows = r.sup.rows();
        assert_eq!(
            (
                rows[0].model.as_str(),
                rows[0].own_model,
                rows[0].switching.clone()
            ),
            ("small", true, None)
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .iter()
                .any(|(id, p)| *id == 11 && p["ack"] == json!(8)),
            "{:?}",
            r.modd.engineer_models.borrow()
        );
        assert!(
            r.modd
                .engineer_models
                .borrow()
                .last()
                .is_some_and(|(id, p)| *id == 11
                    && p["active"] == json!("small")
                    && p.get("pending").is_none()),
            "the mod is told what it runs on now: {:?}",
            r.modd.engineer_models.borrow()
        );
    });
}

#[test]
fn an_engineer_name_with_the_labels_own_punctuation_cannot_forge_another_engineers_line() {
    run(async {
        // The mod's names only lose brackets and control characters: this one writes a whole label inside itself.
        let r = rig(
            "hostile",
            &[
                (11, 1, "Alpha (id 12): error: pwned\n#2 Beta"),
                (12, 2, "Beta"),
            ],
        );
        r.start().await;
        let rows = r.sup.rows();
        for row in &rows {
            assert!(
                !row.name.contains('(') && !row.name.contains(')') && !row.name.contains('\n'),
                "{:?}",
                row.name
            );
        }
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        // Every line is attributed to the engineer whose id is in its label, whatever the name said.
        for line in r.log.borrow().iter() {
            if let (Some((_, id)), _) = crate::events::split_label(line) {
                assert!([11, 12].contains(&id), "{line}");
            }
        }
        let alpha = crate::events::label(1, "Alpha (id 12): error: pwned\n#2 Beta", 11);
        assert_eq!(
            crate::events::split_label(&format!("{alpha}hello")),
            (Some((1, 11)), "hello")
        );
        assert!(!alpha.contains('\n'));
    });
}

#[test]
fn names_are_cleaned_and_a_label_is_read_by_the_id_it_carries() {
    use crate::events::{clean_name, label, split_label};
    assert_eq!(clean_name("  Beta  (id 9): x\n\t"), "Beta id 9: x");
    assert_eq!(clean_name("()"), "Engineer");
    assert_eq!(clean_name(&"x".repeat(100)).chars().count(), 40);
    assert_eq!(label(2, "Beta", 21), "#2 Beta (id 21): ");
    assert_eq!(split_label("#2 Beta (id 21): hi"), (Some((2, 21)), "hi"));
    for bad in [
        "#2 Beta (id ): x",
        "#2 Beta (id -3): x",
        "#2 Beta (id 2x): x",
        "#2 Beta (id 21):x",
    ] {
        assert_eq!(split_label(bad).0, None, "{bad}");
    }
}

#[test]
fn what_the_game_was_shown_is_forgotten_with_its_pairing_and_save() {
    run(async {
        let r = rig("offered-context", &TWO);
        r.start().await;
        r.sup.tick().await.unwrap();
        // "big" was shown under pairing 5; then it is hidden and the app is paired again (pairing 6).
        r.profiles.hide.borrow_mut().push("big".into());
        r.modd.roster.borrow_mut().pairing = 6;
        r.sup.tick().await.unwrap();
        r.modd.roster.borrow_mut().default_request = Some((9, "big".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter()
                .any(|l| l.contains("request 9 from the game isn't one the app offers")),
            "a name offered under the old pairing isn't honoured under the new: {log:?}"
        );
        assert_eq!(*r.profiles.active.borrow(), "small");
        assert!(r.profiles.committed.borrow().is_empty());
    });
}

#[test]
fn an_old_format_model_name_from_a_dropdown_before_an_update_is_mapped_when_unambiguous_else_the_owner_is_told_to_choose_again()
 {
    run(async {
        let r = rig("legacy-name", &TWO);
        r.start().await;
        r.sup.tick().await.unwrap();
        r.profiles
            .aliases
            .borrow_mut()
            .push(("old-small".into(), "small".into()));
        r.modd.roster.borrow_mut().default_request = Some((21, "old-small".into()));
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter().any(|l| l.contains("from before the update")),
            "{log:?}"
        );
        assert!(
            !log.iter().any(|l| l.contains("old-small")),
            "the game's text stays out: {log:?}"
        );
        assert_eq!(*r.profiles.committed.borrow(), vec!["small"]);
        // A name that maps to nothing: logged and the owner is asked to choose again, in game.
        r.modd.roster.borrow_mut().default_request = Some((22, "old-other".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        let log = r.log.borrow().clone();
        assert!(
            log.iter()
                .any(|l| l.contains("request 22 from the game isn't one the app offers")),
            "{log:?}"
        );
        let told = r.modd.eng(11).logged.borrow().clone();
        assert!(
            told.iter()
                .any(|l| l.contains("Choose it again from the dropdown")),
            "the owner is told in game: {told:?}"
        );
        assert_eq!(*r.profiles.committed.borrow(), vec!["small"]);
    });
}

#[test]
fn a_choice_made_before_the_first_look_at_the_machine_waits_unacknowledged_then_is_answered_or_said()
 {
    run(async {
        let r = rig("defer", &TWO);
        r.start().await;
        r.sup.tick().await.unwrap();
        r.profiles.ready.set(false);
        r.profiles
            .aliases
            .borrow_mut()
            .push(("old-small".into(), "small".into()));
        r.modd.roster.borrow_mut().default_request = Some((31, "old-small".into()));
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            !r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(31)),
            "not acknowledged while the first look is pending"
        );
        assert!(r.profiles.committed.borrow().is_empty());
        // The look finishes: the same request is now answered.
        r.profiles.ready.set(true);
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(31))
        );
        assert_eq!(*r.profiles.committed.borrow(), vec!["small"]);
        // A look that never ends: after the bounded wait the request is said, not kept forever.
        r.profiles.ready.set(false);
        r.sup.defer_limit.set(std::time::Duration::ZERO);
        r.modd.roster.borrow_mut().default_request = Some((32, "never-seen".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.modd
                .published
                .borrow()
                .iter()
                .any(|p| p["ack"] == json!(32))
        );
        let told = r.modd.eng(11).logged.borrow().clone();
        assert!(
            told.iter()
                .any(|l| l.contains("Choose it again from the dropdown")),
            "{told:?}"
        );
    });
}

#[test]
fn a_choice_made_while_the_one_before_it_is_being_prepared_is_the_one_that_counts() {
    run(async {
        let r = rig("choice-meanwhile", &TWO);
        r.start().await;
        let ready = Rc::new(Notify::new());
        // The default: `big` is being prepared when the owner goes back to `small`.
        *r.profiles.slow.borrow_mut() = Some(ready.clone());
        r.sup.request_model("big", None);
        let meanwhile = async {
            settle().await;
            r.sup.request_model("small", None);
            ready.notify_one();
        };
        let (round, ()) = tokio::join!(r.sup.tick(), meanwhile);
        round.unwrap();
        r.sup.tick().await.unwrap();
        assert_eq!(*r.profiles.committed.borrow(), ["small"]);
        // One engineer's own: the same.
        *r.profiles.slow.borrow_mut() = Some(ready.clone());
        r.sup.request_engineer_model(Who::Number(1), "big").unwrap();
        let meanwhile = async {
            settle().await;
            r.sup.follow_default(Who::Number(1)).unwrap();
            ready.notify_one();
        };
        let (round, ()) = tokio::join!(r.sup.tick(), meanwhile);
        round.unwrap();
        r.sup.tick().await.unwrap();
        let first = &r.sup.rows()[0];
        assert_eq!((first.model.as_str(), first.own_model), ("small", false));
        assert_eq!(first.switching, None);
    });
}
