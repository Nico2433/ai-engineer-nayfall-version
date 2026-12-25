//! Engineers hosted, removed, rewound and cleared.
use super::*;

#[test]
fn two_engineers_each_get_their_own_scope_runner_and_files_and_take_turns_at_the_one_model_slot() {
    run(async {
        let r = rig("two", &TWO);
        r.model.hold.set(true);
        r.start().await;
        assert_eq!(r.sup.ids(), vec![11, 12], "a host per id of the roster");
        assert_eq!(r.modd.eng(11).pairing, 5);
        // Both owners' engineers get a message in the same round: their turns start together, the model serves one.
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a"],
            "one request at the server"
        );
        assert_eq!(r.model.max.get(), 1);
        assert_eq!(
            (r.queue().in_flight(), r.queue().waiting()),
            (1, 1),
            "the other waits in line"
        );
        r.model.release.notify_one();
        settle().await;
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a", "b"],
            "first come, first served"
        );
        assert_eq!(r.model.max.get(), 1, "never two at once");
        r.model.release.notify_one();
        settle().await;
        assert_eq!(
            r.modd.eng(11).say_text(),
            vec!["reply a"],
            "each reply goes to its own engineer"
        );
        assert_eq!(r.modd.eng(12).say_text(), vec!["reply b"]);
        // Conversations are saved per engineer under (save, owner, id).
        for id in [11, 12] {
            let key = engineer_key("save1", 7, id);
            assert!(r.dir.join(format!("{key}.json")).exists(), "{key}.json");
        }
        assert!(!r.dir.join("save1.json").exists());
    });
}

#[test]
fn removing_an_engineer_while_its_request_is_queued_takes_it_out_of_the_line_and_closes_its_conversation()
 {
    run(async {
        let r = rig("queued", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!((r.queue().in_flight(), r.queue().waiting()), (1, 1));
        // Beta leaves the roster.
        r.modd.roster.borrow_mut().engineers.retain(|e| e.id != 12);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.ids(), vec![11]);
        assert_eq!(r.queue().waiting(), 0, "its request left the line");
        r.model.release.notify_one();
        settle().await;
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a"],
            "it never reached the server"
        );
        assert_eq!(
            r.modd.eng(11).say_text(),
            vec!["reply a"],
            "the sibling went on"
        );
        let eng12 = r.modd.eng(12);
        assert!(
            eng12.revoked.get() && eng12.say_text().is_empty() && eng12.after_revoke.get() == 0,
            "nothing was said for the removed one"
        );
        let key = engineer_key("save1", 7, 12);
        assert!(
            !r.dir.join(format!("{key}.json")).exists()
                && !r.dir.join(format!("{key}.state")).exists(),
            "its files are gone"
        );
    });
}

#[test]
fn removing_the_engineer_whose_request_is_in_flight_frees_the_slot_for_the_next_and_its_late_reply_is_never_told()
 {
    run(async {
        let r = rig("flight", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.model.order.borrow(), vec!["a"]);
        r.modd.roster.borrow_mut().engineers.retain(|e| e.id != 11);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a", "b"],
            "the slot went to Beta"
        );
        r.model.release.notify_one();
        settle().await;
        let alpha = r.modd.eng(11);
        assert!(
            alpha.say_text().is_empty() && alpha.after_revoke.get() == 0,
            "Alpha's aborted request told nothing"
        );
        assert_eq!(r.modd.eng(12).say_text(), vec!["reply b"]);
        assert!(
            r.model.done.borrow().iter().all(|w| w == "b"),
            "only Beta's request ever completed: {:?}",
            r.model.done.borrow()
        );
    });
}

#[test]
fn a_new_pairing_lets_every_host_go_and_a_reply_that_comes_late_never_reaches_the_game() {
    run(async {
        let r = rig("repair", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.active.get(), 1);
        // The app is paired again (another generation): the old scopes are revoked, the hosts made again under 6.
        r.modd.roster.borrow_mut().pairing = 6;
        r.sup.tick().await.unwrap();
        settle().await;
        let old = r
            .modd
            .scopes
            .borrow()
            .iter()
            .filter(|e| e.pairing == 5)
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(old.len(), 2);
        assert!(
            old.iter().all(|e| e.revoked.get()),
            "the old scopes are revoked"
        );
        assert!(
            r.modd
                .scopes
                .borrow()
                .iter()
                .filter(|e| e.pairing == 6)
                .count()
                == 2,
            "new hosts under the new generation"
        );
        r.model.release.notify_one();
        settle().await;
        assert!(
            old.iter()
                .all(|e| e.say_text().is_empty() && e.after_revoke.get() == 0),
            "the old turn's reply told nothing"
        );
        assert!(r.log.borrow().iter().any(|l| l.contains("paired again")));
    });
}

#[test]
fn a_save_loaded_from_earlier_starts_every_cursor_again() {
    run(async {
        let r = rig("rewind", &TWO);
        r.start().await;
        r.say(11, "a");
        let before = r.modd.scopes_of(11);
        // The game tick goes back: an older point of the save was loaded.
        r.modd.roster.borrow_mut().tick = Some(400);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.scopes_of(11), before + 1, "the host was made again");
        assert!(
            r.modd.eng(11).items.borrow().is_empty(),
            "with a fresh stream"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("earlier point of the save"))
        );
    });
}

#[test]
fn a_lost_connection_is_the_sessions_to_handle_and_a_stale_pairing_ends_the_round() {
    run(async {
        let r = rig("lost", &TWO);
        r.start().await;
        *r.modd.roster_error.borrow_mut() = Some("RCON closed".into());
        assert!(r.sup.tick().await.is_err());
        *r.modd.roster_error.borrow_mut() = Some("Stale pairing: this app was paired again".into());
        assert!(r.sup.tick().await.is_err());
        r.sup.shutdown().await;
        assert!(r.sup.ids().is_empty());
        assert!(
            r.modd.scopes.borrow().iter().all(|e| e.revoked.get()),
            "every scope is let go with the session"
        );
    });
}

#[test]
fn engineers_added_to_the_roster_later_are_hosted_with_their_own_files_and_a_label() {
    run(async {
        let r = rig("added", &[(11, 1, "Alpha")]);
        r.start().await;
        assert_eq!(r.sup.ids(), vec![11]);
        r.modd.roster.borrow_mut().engineers.push(RosterEntry {
            id: 14,
            number: 2,
            name: "Gamma".into(),
            ..Default::default()
        });
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.ids(), vec![11, 14], "ids are the roster's, in order");
        assert_eq!(r.sup.host(14).unwrap().number(), 2);
        // `/ai name` in game: the row and the log prefix follow.
        r.modd.roster.borrow_mut().engineers[1].name = "Delta".into();
        r.sup.tick().await.unwrap();
        assert_eq!(r.sup.host(14).unwrap().name(), "Delta");
        assert!(r.sup.rows().iter().any(|row| row.name == "Delta"));
        let mut q: VecDeque<i64> = r.sup.ids().into();
        assert_eq!(q.pop_front(), Some(11));
    });
}

#[test]
fn a_clear_in_game_drops_the_running_turn_of_that_engineer_only_and_its_reply_is_never_told() {
    run(async {
        let r = rig("clear", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.active.get(), 1);
        // The owner cleared Alpha's chat while its model request is out; Beta (idle) is untouched.
        // (The mod counts the clear in the poll and tells it as an event too.)
        r.modd.eng(11).clear_gen.set(1);
        r.modd.eng(11).push("reset", json!({}));
        r.sup.tick().await.unwrap();
        settle().await;
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(
            r.modd.eng(11).say_text().is_empty(),
            "the cleared conversation's reply isn't told: {:?}",
            r.modd.eng(11).say_text()
        );
        // Beta carries on as before.
        r.model.hold.set(false);
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.eng(12).say_text(), vec!["reply b"]);
    });
}

#[test]
fn a_game_tick_that_goes_back_by_one_with_the_same_events_drops_what_was_queued_and_what_was_running()
 {
    run(async {
        let r = rig("rewind1", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.active.get(), 1, "a turn is out");
        let key = engineer_key("save1", 7, 11);
        let had_state = r.dir.join(format!("{key}.state")).exists();
        // One tick back, the same event sequence: an earlier point of the same save.
        r.modd.roster.borrow_mut().tick = Some(999);
        let scopes = r.modd.scopes_of(11);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.scopes_of(11), scopes + 1, "the host was made again");
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("earlier point of the save"))
        );
        let saved = std::fs::read_to_string(r.dir.join(format!("{key}.state"))).unwrap_or_default();
        assert!(
            !saved.contains("queued") && !saved.contains("awaiting"),
            "no queued work or resume marker survives: {saved} (before: {had_state})"
        );
        r.model.release.notify_one();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            *r.model.order.borrow(),
            vec!["a"],
            "the turn of the other timeline wasn't run again"
        );
        assert!(r.modd.eng(11).say_text().is_empty());
    });
}

#[test]
fn dropped_events_drop_the_stale_turn_and_the_engineer_starts_again_from_what_is_left() {
    run(async {
        let r = rig("overflow", &TWO);
        r.model.hold.set(true);
        r.start().await;
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.model.active.get(), 1);
        r.modd.eng(11).overflow.set(true);
        r.sup.tick().await.unwrap();
        settle().await;
        r.modd.eng(11).overflow.set(false);
        r.model.release.notify_one();
        settle().await;
        assert!(
            r.modd.eng(11).say_text().is_empty(),
            "the turn made from a stream with a hole is not told"
        );
        assert!(r.log.borrow().iter().any(|l| l.contains("dropped events")));
        // It goes on from there.
        r.model.hold.set(false);
        r.say(11, "a2");
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.modd.eng(11).say_text().len(), 1);
    });
}

#[test]
fn a_clear_shows_in_the_polls_generation_even_when_its_event_was_never_seen_and_survives_a_restart()
{
    run(async {
        let r = rig("cleargen", &[(11, 1, "Alpha")]);
        r.modd.clear_gen.set(2);
        r.model_free();
        r.start().await;
        // A turn runs to its end (so the conversation and the saved state exist).
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        let host = r.sup.host(11).unwrap();
        assert!(host.agent.history_len() > 0);
        // Cleared in game: only the generation says so (no `reset` event).
        r.modd.eng(11).clear_gen.set(3);
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        assert_eq!(
            host.agent.history_len(),
            0,
            "the conversation started again"
        );
        // The app restarts while the game is at generation 4: the saved state knew 3, so the clear made meanwhile still applies.
        r.say(11, "a");
        r.sup.tick().await.unwrap();
        settle().await;
        let seq = r.modd.eng(11).seq.get();
        r.sup.shutdown().await;
        r.modd.next_seq.set(seq);
        r.modd.clear_gen.set(4);
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let again = r.sup.host(11).unwrap();
        assert_eq!(
            again.agent.history_len(),
            0,
            "a clear made while the app was away is applied"
        );
    });
}

#[test]
fn a_warm_up_belongs_to_its_engineer_and_goes_with_it_leaving_the_queue_free() {
    run(async {
        let r = rig_with("warm", &TWO, true);
        r.model.hold.set(true);
        r.start().await;
        assert!(
            r.queue().in_flight() + r.queue().waiting() >= 1,
            "the warm-ups are in the queue"
        );
        r.modd.roster.borrow_mut().engineers.clear();
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            (r.queue().in_flight(), r.queue().waiting()),
            (0, 0),
            "no warm-up outlives its engineer"
        );
    });
}

impl Rig {
    /// The model answers at once from here on.
    pub(super) fn model_free(&self) {
        self.model.hold.set(false);
    }
}

#[test]
fn a_message_a_clear_and_a_message_in_one_batch_keep_only_what_came_after_the_clear() {
    run(async {
        let r = rig("order", &[(11, 1, "Alpha")]);
        r.start().await;
        let e = r.modd.eng(11);
        e.push("message", json!({"text": "from-a"}));
        e.clear_gen.set(1);
        e.push("reset", json!({}));
        e.push("message", json!({"text": "from-b"}));
        r.sup.tick().await.unwrap();
        settle().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            *r.model.order.borrow(),
            vec!["b"],
            "what was asked before the clear is gone, what came after stays"
        );
        assert_eq!(e.say_text(), vec!["reply b"]);
    });
}

#[test]
fn a_poll_that_goes_back_in_time_while_the_roster_did_not_is_a_rewind_too() {
    run(async {
        let r = rig("pollrewind", &TWO);
        r.start().await;
        let scopes = r.modd.scopes_of(12);
        // Only Beta's poll shows it: the roster still says 1000.
        r.modd.eng(12).tick.set(700);
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(r.sup.ids().is_empty(), "every host was let go at once");
        // The game is at 700 now: the hosts made from the roster poll at 700, and nothing is a rewind from there.
        r.modd.roster.borrow_mut().tick = Some(700);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(
            r.modd.scopes_of(12),
            scopes + 1,
            "made again from the roster"
        );
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        assert_eq!(r.modd.scopes_of(12), scopes + 1, "no second rewind");
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("earlier point of the save"))
        );
    });
}

#[test]
fn a_model_chosen_in_game_is_dropped_when_another_save_is_loaded_even_under_the_same_pairing_number()
 {
    run(async {
        let r = rig("modelsave", &TWO);
        r.sup
            .restore_request("big", Some(5), Some("another-save".into()));
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(r.sup.pending_model(), None);
        assert!(r.profiles.committed.borrow().is_empty());
    });
}

#[test]
fn a_conversation_or_state_that_cant_be_read_is_kept_aside_and_the_owner_is_told() {
    run(async {
        let r = rig("unreadable", &[(11, 1, "Alpha")]);
        let key = engineer_key("save1", 7, 11);
        for end in ["json", "state"] {
            std::fs::write(r.dir.join(format!("{key}.{end}")), format!("{{ torn {end}")).unwrap();
        }
        r.start().await;
        let kept: Vec<String> = std::fs::read_dir(&r.dir)
            .unwrap()
            .filter_map(|e| std::fs::read_to_string(e.unwrap().path()).ok())
            .collect();
        for end in ["json", "state"] {
            assert!(kept.contains(&format!("{{ torn {end}")), "{end} is lost");
            let file = format!("{key}.{end}");
            let said = |l: &String| l.contains(&file) && l.contains("can't be read");
            assert_eq!(r.log.borrow().iter().filter(|l| said(l)).count(), 1);
        }
    });
}

/// One engineer's files can't be written (its disk is full): it is said once, and the others go on, the connection with them.
#[test]
fn an_engineer_whose_state_cannot_be_written_does_not_end_the_round_of_the_others() {
    run(async {
        let r = rig("full", &TWO);
        r.start().await;
        let state = r
            .dir
            .join(format!("{}.state", engineer_key("save1", 7, 11)));
        std::fs::remove_file(&state).unwrap();
        std::fs::create_dir(&state).unwrap();
        r.say(11, "a");
        r.say(12, "b");
        for _ in 0..4 {
            r.sup.tick().await.expect("the connection is fine");
            settle().await;
        }
        assert_eq!(r.modd.eng(12).say_text(), vec!["reply b"]);
        let log = r.log.borrow();
        let told: Vec<_> = log.iter().filter(|l| l.contains(".state")).collect();
        // (Once by the round and once by the turn it cost, whatever the number of rounds.)
        assert!((1..=2).contains(&told.len()), "{told:?}");
        assert!(told.iter().all(|l| l.contains("Alpha")), "{told:?}");
    });
}

/// A CLI that only notes whose homes it was told to delete.
#[derive(Default)]
struct Homes(RefCell<Vec<String>>);

#[async_trait::async_trait(?Send)]
impl engineer_core::agent::CliHandle for Homes {
    fn kind(&self) -> &str {
        "opencode"
    }
    async fn run(
        &self,
        _: engineer_core::cli::driver::CliRun<'_>,
    ) -> Result<engineer_core::cli::driver::CliOutcome, engineer_core::cli::driver::CliError> {
        unreachable!("nobody says anything to it")
    }
    fn forget(&self, conversation: &str) {
        self.0.borrow_mut().push(conversation.to_string());
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[test]
fn a_removed_engineers_cli_homes_go_with_its_conversation() {
    run(async {
        let homes = Rc::new(Homes::default());
        let r = rig_cli("homes", &TWO, homes.clone());
        r.start().await;
        r.modd.roster.borrow_mut().engineers.retain(|e| e.id != 12);
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*homes.0.borrow(), vec![engineer_key("save1", 7, 12)]);
        // Letting everyone go (the game was left) keeps the conversations, and so the homes.
        r.sup.drop_all("left").await;
        assert_eq!(homes.0.borrow().len(), 1);
    });
}

#[test]
fn an_engineer_that_cant_be_made_is_tried_less_and_less_often_and_said_once() {
    run(async {
        let r = rig("unmakeable", &[(11, 1, "Ada")]);
        // A file where the conversations' folder should be.
        std::fs::remove_dir_all(&r.dir).unwrap();
        std::fs::write(&r.dir, "").unwrap();
        for _ in 0..6 {
            r.sup.tick().await.unwrap();
        }
        let attempts = || r.modd.scopes.borrow().len();
        let told = || {
            (r.log.borrow().iter())
                .filter(|l| l.contains("couldn't start"))
                .count()
        };
        assert_eq!((attempts(), told()), (1, 1));
        // Later it is tried again, and it isn't said again.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        r.sup.tick().await.unwrap();
        assert_eq!((attempts(), told()), (2, 1));
        // Once it can be made, it is.
        std::fs::remove_file(&r.dir).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2100));
        r.sup.tick().await.unwrap();
        assert_eq!(r.sup.ids(), vec![11]);
    });
}

#[test]
fn an_unknown_engineer_sends_the_owner_to_the_command_that_lists_them() {
    run(async {
        let r = rig("unknown-engineer", &TWO);
        r.start().await;
        let said = r.sup.follow_default(Who::Number(9)).unwrap_err();
        assert!(said.ends_with("`model` lists them."), "{said}");
    });
}
