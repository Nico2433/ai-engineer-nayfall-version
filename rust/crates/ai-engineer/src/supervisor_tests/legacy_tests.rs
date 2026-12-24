//! The one-engineer app's conversation adopted.
use super::*;

pub(super) fn legacy_entry(id: i64, number: i64, name: &str, legacy: bool) -> RosterEntry {
    RosterEntry {
        id,
        number,
        name: name.into(),
        legacy,
        ..Default::default()
    }
}

#[test]
fn the_old_conversation_goes_to_the_one_engineer_the_mod_says_was_there_before_ids_and_only_once() {
    let d = dir("legacy");
    std::fs::write(d.join("save1.json"), "{}").unwrap();
    std::fs::write(
        d.join("save1.state"),
        "{\"after\":3,\"autoTurns\":0,\"owner\":7}",
    )
    .unwrap();
    std::fs::write(d.join("save1.json.handoff"), "{}").unwrap();
    let k1 = engineer_key("save1", 7, 11);
    let k2 = engineer_key("save1", 7, 12);
    let alpha = legacy_entry(11, 1, "Alpha", true);
    assert_eq!(
        adopt_legacy(&d, "save1", 7, &k1, &alpha, 1),
        Adoption::Adopted
    );
    assert!(
        d.join(format!("{k1}.json")).exists()
            && d.join(format!("{k1}.state")).exists()
            && d.join(format!("{k1}.json.handoff")).exists()
    );
    assert!(!d.join("save1.json").exists() && !d.join("save1.state").exists());
    assert!(
        d.join("save1.adopted").exists(),
        "the marker is written once everything moved"
    );
    assert_eq!(
        adopt_legacy(&d, "save1", 7, &k2, &legacy_entry(12, 2, "Beta", true), 1),
        Adoption::None,
        "nobody inherits it a second time"
    );
    assert!(!d.join(format!("{k2}.json")).exists());
    // A save with nothing old has nothing to adopt.
    assert_eq!(
        adopt_legacy(&dir("legacy2"), "save1", 7, &k1, &alpha, 1),
        Adoption::None
    );
}

#[test]
fn an_old_conversation_whose_owner_cant_be_told_is_left_exactly_where_it_is() {
    let k = engineer_key("save1", 7, 11);
    let files = |d: &std::path::Path| {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        v.sort();
        v
    };
    let setup = |tag: &str, state: &str| {
        let d = dir(tag);
        std::fs::write(d.join("save1.json"), "{}").unwrap();
        std::fs::write(d.join("save1.state"), state).unwrap();
        d
    };
    // The state records no owner (what the one-engineer app wrote): nobody can be shown to be its owner.
    let d = setup("amb0", "{\"after\":0,\"autoTurns\":0}");
    let before = files(&d);
    assert!(
        matches!(adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 1), Adoption::Ambiguous(w) if w.contains("doesn't record whose it is"))
    );
    assert_eq!(files(&d), before, "untouched, no marker");
    // The engineer wasn't there before ids: not its to take.
    let d = setup("amb1", "{\"after\":0,\"autoTurns\":0,\"owner\":7}");
    let before = files(&d);
    assert!(matches!(
        adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", false), 1),
        Adoption::Ambiguous(_)
    ));
    assert_eq!(files(&d), before, "untouched, no marker");
    // Two engineers of the save are from before ids (two owners in the save): whose conversation this machine kept is unknown.
    let d = setup("amb2", "{\"after\":0,\"autoTurns\":0,\"owner\":7}");
    assert!(
        matches!(adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 2), Adoption::Ambiguous(w) if w.contains("2 of them"))
    );
    assert!(d.join("save1.json").exists() && !d.join("save1.adopted").exists());
    // The old state was kept for another player: not this owner's.
    let d = setup("amb3", "{\"after\":0,\"autoTurns\":0,\"owner\":9}");
    assert!(
        matches!(adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 1), Adoption::Ambiguous(w) if w.contains("player 9"))
    );
    assert!(d.join("save1.state").exists() && !d.join("save1.adopted").exists());
    // The engineer has a conversation of its own already.
    let d = setup("amb4", "{\"after\":0,\"autoTurns\":0,\"owner\":7}");
    std::fs::write(d.join(format!("{k}.json")), "{}").unwrap();
    assert!(matches!(
        adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 1),
        Adoption::Ambiguous(_)
    ));
    assert!(d.join("save1.json").exists());
}

#[test]
fn a_failed_move_puts_every_file_back_and_writes_no_marker() {
    let d = dir("fail");
    std::fs::write(d.join("save1.json"), "{}").unwrap();
    std::fs::write(
        d.join("save1.state"),
        "{\"after\":0,\"autoTurns\":0,\"owner\":7}",
    )
    .unwrap();
    let k = engineer_key("save1", 7, 11);
    // A directory where the history is to go: that rename fails after the state's (sorted before it) has moved.
    std::fs::create_dir_all(d.join(format!("{k}.state")).join("blocker")).ok();
    std::fs::remove_dir_all(d.join(format!("{k}.state"))).ok();
    std::fs::create_dir(d.join(format!("{k}.json"))).unwrap();
    std::fs::write(d.join(format!("{k}.json")).join("x"), "x").unwrap();
    let r = adopt_legacy(&d, "save1", 7, &k, &legacy_entry(11, 1, "Alpha", true), 1);
    assert!(matches!(r, Adoption::Ambiguous(_)), "{r:?}");
    assert!(
        d.join("save1.json").exists() && d.join("save1.state").exists(),
        "both old files are back"
    );
    assert!(!d.join(format!("{k}.state")).exists());
    assert!(
        !d.join("save1.adopted").exists(),
        "no marker without success"
    );
}

#[test]
fn the_first_engineer_of_a_one_engineer_save_picks_up_its_old_conversation_when_the_mod_vouches_for_it()
 {
    run(async {
        let r = rig("adopt", &TWO);
        r.modd.roster.borrow_mut().engineers[0].legacy = true;
        std::fs::write(
            r.dir.join("save1.state"),
            "{\"after\":0,\"autoTurns\":0,\"owner\":7}",
        )
        .unwrap();
        r.start().await;
        let k1 = engineer_key("save1", 7, 11);
        assert!(
            r.dir.join(format!("{k1}.state")).exists(),
            "#1 took it over"
        );
        assert!(!r.dir.join("save1.state").exists());
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("took over the conversation"))
        );
        let k2 = engineer_key("save1", 7, 12);
        assert!(
            !r.dir.join(format!("{k2}.json")).exists(),
            "#2 starts empty"
        );
    });
}

#[test]
fn without_the_mods_word_the_old_conversation_stays_and_the_owner_is_told() {
    run(async {
        let r = rig("noadopt", &TWO);
        std::fs::write(r.dir.join("save1.state"), "{\"after\":0,\"autoTurns\":0}").unwrap();
        r.start().await;
        assert!(r.dir.join("save1.state").exists(), "left where it is");
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("left as it is") && l.contains("starts clean"))
        );
    });
}
