//! Settings saved while the app runs.
use super::per_engineer_tests::model_key;
use super::*;

// --- settings saved while the app runs ------------------------------------------------------------------------------

pub(super) fn saved(active: &str, changed: &[&str]) -> engineer_core::catalog::SavedChange {
    engineer_core::catalog::SavedChange {
        active: active.into(),
        changed: changed.iter().map(|c| c.to_string()).collect(),
        manner: engineer_core::config::Manner::new("medium", None),
    }
}

#[test]
fn an_engineer_on_its_own_model_whose_settings_changed_is_refreshed_and_one_on_another_model_isnt()
{
    run(async {
        let r = rig("refresh-own", &TWO);
        r.start().await;
        r.sup.request_engineer_model(Who::Number(2), "big").unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let before = r.profiles.prepared.borrow().len();
        // Only `big` (Beta's own, not the default) changed in the saved settings.
        *r.profiles.saved.borrow_mut() = Some(saved("small", &["big"]));
        r.sup.apply_saved_settings().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let prepared = r.profiles.prepared.borrow().clone();
        assert_eq!(
            &prepared[before..],
            ["big"],
            "Beta alone is made again: {prepared:?}"
        );
        assert!(
            r.log
                .borrow()
                .iter()
                .any(|l| l.contains("#2 Beta: settings applied")),
            "{:?}",
            r.log.borrow()
        );
        assert!(
            !r.log
                .borrow()
                .iter()
                .any(|l| l.contains("#1 Alpha: settings applied"))
        );
        assert_eq!(
            r.sup
                .rows()
                .iter()
                .map(|x| x.model.clone())
                .collect::<Vec<_>>(),
            ["small", "big"]
        );
    });
}

#[test]
fn a_changed_profile_never_replaces_the_switch_an_engineer_is_waiting_for() {
    run(async {
        let r = rig("refresh-pending", &TWO);
        r.start().await;
        // Alpha is asked to go to `big`; before the round that does it, the saved settings of `small` (its model now) change.
        r.sup.request_engineer_model(Who::Number(1), "big").unwrap();
        *r.profiles.saved.borrow_mut() = Some(saved("small", &["small"]));
        r.sup.apply_saved_settings().await;
        r.sup.tick().await.unwrap();
        settle().await;
        let rows = r.sup.rows();
        assert_eq!(
            (rows[0].model.as_str(), rows[0].own_model),
            ("big", true),
            "the choice is kept"
        );
        assert!(
            !r.log
                .borrow()
                .iter()
                .any(|l| l.contains("#1 Alpha: settings applied"))
        );
    });
}

#[test]
fn a_default_moved_to_another_model_in_model_and_keys_is_followed_and_the_followers_keep_no_old_refresh()
 {
    run(async {
        let r = rig("refresh-default", &TWO);
        r.start().await;
        *r.profiles.saved.borrow_mut() = Some(saved("big", &["big", "small"]));
        r.sup.apply_saved_settings().await;
        r.sup.tick().await.unwrap();
        settle().await;
        assert_eq!(*r.profiles.active.borrow(), "big");
        assert!(r.sup.rows().iter().all(|x| x.model == "big"));
        assert!(
            !r.log
                .borrow()
                .iter()
                .any(|l| l.contains("settings applied"))
        );
    });
}

#[test]
fn saving_what_a_waiting_engineers_model_lacked_wakes_it() {
    run(async {
        let r = rig("saved-missing", &TWO);
        r.profiles.hide.borrow_mut().push("big".into());
        std::fs::write(r.dir.join(format!("{}.model", model_key(12))), "big").unwrap();
        r.start().await;
        assert!(r.sup.rows()[1].model_label.contains("not available"));
        r.say(12, "b");
        r.sup.tick().await.unwrap();
        settle().await;
        assert!(r.big.order.borrow().is_empty(), "on hold");
        // Its key is saved in Model & keys: the model can be made now.
        r.profiles.hide.borrow_mut().clear();
        *r.profiles.saved.borrow_mut() = Some(saved("small", &["big"]));
        r.sup.tick().await.unwrap();
        r.sup.tick().await.unwrap();
        settle().await;
        let row = r.sup.rows()[1].clone();
        assert_eq!(
            (row.model.as_str(), row.own_model, row.model_label.as_str()),
            ("big", true, "big"),
            "{:?}",
            r.log.borrow()
        );
        assert_eq!(*r.big.order.borrow(), vec!["b"], "what waited is answered");
    });
}
