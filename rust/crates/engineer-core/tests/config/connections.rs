//! Saved game connections: each password kept on its own, the one in use where 0.2.79 reads it, nothing new in the file of a
//! player with one.
use super::*;
use engineer_core::connections;
use engineer_core::secret::Secret;

fn resave(fx: &Fx, f: impl FnOnce(&mut Config, &mut SaveOptions<'_>)) -> Config {
    let mut c = load(fx).unwrap().unwrap();
    let mut save = SaveOptions {
        config: fx.opts(),
        previous: Some(c.clone()),
        ..Default::default()
    };
    f(&mut c, &mut save);
    save_config(&mut c, &save).unwrap();
    c
}

fn password(fx: &Fx) -> String {
    let c = load(fx).unwrap().unwrap();
    let found = resolve_credential(&c, Slot::Rcon, &fx.opts());
    found
        .value
        .map(|v| v.expose().to_string())
        .unwrap_or_default()
}

fn stored(fx: &Fx, ep: &str) -> Vec<String> {
    values_for(&fx.store, Slot::Rcon, Some(ep))
}

#[test]
fn one_connection_from_an_older_release_loads_as_one_and_the_file_stays_as_it_was() {
    let fx = Fx::filled();
    fx.write(&migrated());
    let c = load(&fx).unwrap().unwrap();
    let names: Vec<&str> = connections::list(&c)
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, ["This PC"]);
    assert_eq!(connections::chosen(&c).unwrap().name, "This PC");
    resave(&fx, |_, _| {});
    assert!(fx.disk_json().get("connections").is_none());
}

#[test]
fn games_keep_their_own_passwords_and_the_chosen_one_is_where_rcon_is() {
    let fx = Fx::filled();
    fx.write(&migrated());
    resave(&fx, |c, save| {
        let name = connections::add(c, "", "10.0.0.5", 34197).unwrap();
        assert_eq!(name, "10.0.0.5");
        save.passwords.insert(name, Secret::new("FRIEND-pw"));
    });
    assert_eq!(stored(&fx, "10.0.0.5:34197"), ["FRIEND-pw"]);
    assert_eq!(fx.disk_json()["rcon"]["host"], "127.0.0.1");
    assert!(!fx.on_disk().contains("FRIEND-pw"));
    assert_eq!(password(&fx), secret(Slot::Rcon));

    // Choosing: `rcon` and its binding are the chosen one's, both passwords stay.
    resave(&fx, |c, _| connections::choose(c, "10.0.0.5").unwrap());
    let disk = fx.disk_json();
    assert_eq!(disk["rcon"], json!({"host": "10.0.0.5", "port": 34197}));
    assert_eq!(disk["credentials"]["rcon"]["endpoint"], "10.0.0.5:34197");
    assert_eq!(password(&fx), "FRIEND-pw");
    resave(&fx, |c, _| connections::choose(c, "This PC").unwrap());
    assert_eq!(password(&fx), secret(Slot::Rcon));
    assert_eq!(stored(&fx, "10.0.0.5:34197"), ["FRIEND-pw"]);

    // A new password for the one not in use replaces its old one; removing it takes the password too.
    resave(&fx, |_, save| {
        save.passwords
            .insert("10.0.0.5".into(), Secret::new("NEW-pw"));
    });
    assert_eq!(stored(&fx, "10.0.0.5:34197"), ["NEW-pw"]);
    resave(&fx, |c, _| {
        assert!(
            connections::remove(c, "This PC")
                .unwrap_err()
                .contains("in use")
        );
        connections::remove(c, "10.0.0.5").unwrap();
    });
    assert!(stored(&fx, "10.0.0.5:34197").is_empty());
    assert_eq!(password(&fx), secret(Slot::Rcon));
    assert!(fx.disk_json().get("connections").is_none());
}

#[test]
fn an_address_and_a_name_are_saved_once_and_a_moved_game_leaves_no_password_behind() {
    let fx = Fx::filled();
    fx.write(&migrated());
    resave(&fx, |c, save| {
        connections::add(c, "Friend", "10.0.0.5", 27015).unwrap();
        save.passwords
            .insert("Friend".into(), Secret::new("FRIEND-pw"));
        assert!(connections::add(c, "Friend", "10.0.0.6", 27015).is_err());
        assert!(
            connections::add(c, "Other", "10.0.0.5", 27015)
                .unwrap_err()
                .contains("Friend")
        );
        assert!(connections::add(c, "Other", "a b", 27015).is_err());
        assert!(connections::add(c, "Other", "host", 0).is_err());
    });
    resave(&fx, |c, save| {
        connections::change(c, "Friend", "Ana", "10.0.0.7", 27015).unwrap();
        save.passwords.insert("Ana".into(), Secret::new("ANA-pw"));
    });
    assert!(stored(&fx, "10.0.0.5:27015").is_empty());
    assert_eq!(stored(&fx, "10.0.0.7:27015"), ["ANA-pw"]);
}

#[test]
fn the_only_plain_connection_given_another_address_by_setup_is_not_kept_twice() {
    let fx = Fx::filled();
    fx.write(&migrated());
    resave(&fx, |c, save| {
        c.rcon = Some(RconSettings {
            host: "10.0.0.9".into(),
            port: 27015,
            password: Secret::default(),
        });
        save.changes
            .insert(Slot::Rcon, Change::Value("MOVED".into()));
    });
    let c = load(&fx).unwrap().unwrap();
    assert_eq!(connections::list(&c).len(), 1);
    assert!(stored(&fx, "127.0.0.1:27015").is_empty());
}

#[test]
fn factorios_own_settings_are_one_entry_that_follows_them() {
    let fx = Fx::filled();
    fx.write(&migrated());
    let found = |port| RconSettings {
        host: "127.0.0.1".into(),
        port,
        password: Secret::new("INI-pw"),
    };
    let c = resave(&fx, |c, _| {
        connections::add(c, "Friend", "10.0.0.5", 27015).unwrap();
        assert_eq!(
            connections::from_factorio(c, &found(27015)).unwrap(),
            "This PC"
        );
    });
    assert_eq!(connections::list(&c).len(), 2);
    // Another port in config.ini: the same entry moves.
    let c = resave(&fx, |c, _| {
        assert_eq!(
            connections::from_factorio(c, &found(30000)).unwrap(),
            "This PC"
        );
    });
    assert_eq!(connections::list(&c).len(), 2);
    assert!(connections::find(&c, "This PC").unwrap().factorio);
}

/// Everything kept: the store's names and values, and the private file.
fn kept(fx: &Fx) -> (Vec<(String, String)>, String) {
    let mut names = fx.store.names();
    names.sort();
    let store = names
        .into_iter()
        .map(|n| (n.clone(), fx.store.value(&n).unwrap_or_default()))
        .collect();
    (
        store,
        std::fs::read_to_string(fx.creds_file()).unwrap_or_default(),
    )
}

/// Three games, "This PC" in use.
fn three(fx: &Fx) {
    fx.write(&migrated());
    resave(fx, |c, save| {
        for (name, host) in [("Ana", "10.0.0.5"), ("Server", "10.0.0.6")] {
            connections::add(c, name, host, 27015).unwrap();
            save.passwords
                .insert(name.into(), Secret::new(format!("{name}-pw")));
        }
    });
}

type Change1 = fn(&mut Config, &mut SaveOptions<'_>);

const CHANGES: [(&str, Change1); 5] = [
    ("add", |c, save| {
        connections::add(c, "Late", "10.0.0.7", 27015).unwrap();
        save.passwords.insert("Late".into(), Secret::new("NEW-pw"));
    }),
    ("change another", |c, save| {
        connections::change(c, "Ana", "Ana", "10.0.0.8", 27015).unwrap();
        save.passwords.insert("Ana".into(), Secret::new("NEW-pw"));
    }),
    ("change the chosen one", |_, save| {
        save.changes
            .insert(Slot::Rcon, Change::Value("NEW-pw".into()));
    }),
    ("choose", |c, _| connections::choose(c, "Ana").unwrap()),
    ("remove", |c, _| connections::remove(c, "Ana").unwrap()),
];

#[test]
fn a_save_that_fails_half_way_leaves_every_password_as_it_was_and_names_none() {
    for (what, change) in CHANGES {
        let fx = Fx::filled();
        three(&fx);
        let (before, disk) = (kept(&fx), fx.on_disk());
        let mut c = load(&fx).unwrap().unwrap();
        let mut save = SaveOptions {
            config: fx.opts(),
            previous: Some(c.clone()),
            ..Default::default()
        };
        // (The new password is in the store by now; config.json can't be put in place.)
        save.config.write.rename = Some(|_, _| Err(std::io::Error::other("disk full")));
        change(&mut c, &mut save);
        let why = save_config(&mut c, &save).unwrap_err().to_string();
        assert_eq!(kept(&fx), before, "{what}");
        assert_eq!(fx.on_disk(), disk, "{what}");
        let said = format!("{why}{}", fx.warnings());
        assert!(
            !said.contains("-pw") && !said.contains(secret(Slot::Rcon)),
            "{what}: {said}"
        );
    }
}

#[test]
fn each_change_removes_the_password_it_replaces_and_no_other_games() {
    for (what, change) in CHANGES {
        let fx = Fx::filled();
        three(&fx);
        resave(&fx, change);
        let has = |p: &str| kept(&fx).0.iter().any(|(_, v)| v == p);
        let (own, ana) = (secret(Slot::Rcon), "Ana-pw");
        let expected = match what {
            "change the chosen one" => [false, true, true],
            "change another" | "remove" => [true, false, true],
            _ => [true, true, true],
        };
        assert_eq!([has(own), has(ana), has("Server-pw")], expected, "{what}");
        assert_eq!(
            has("NEW-pw"),
            !matches!(what, "choose" | "remove"),
            "{what}"
        );
        assert!(!fx.on_disk().contains("-pw"), "{what}");
        assert!(!fx.warnings().contains("-pw"), "{what}");
    }
}

#[test]
fn without_a_keyring_a_password_is_refused_or_kept_in_the_private_file_and_removed_from_it() {
    let fx = Fx::filled();
    fx.write(&migrated());
    let opts = || ConfigOptions {
        store: Some(Arc::new(engineer_core::store::NoStore)),
        ..fx.opts()
    };
    let add = |allow: bool| {
        let mut c = load(&fx).unwrap().unwrap();
        let mut save = SaveOptions {
            config: opts(),
            previous: Some(c.clone()),
            allow_fallback: Some(Arc::new(move |_| allow)),
            ..Default::default()
        };
        connections::add(&mut c, "Ana", "10.0.0.5", 27015).unwrap();
        save.passwords.insert("Ana".into(), Secret::new("Ana-pw"));
        save_config(&mut c, &save)
    };
    let why = add(false).unwrap_err().to_string();
    assert!(!why.contains("Ana-pw") && kept(&fx).1.is_empty(), "{why}");
    add(true).unwrap();
    assert!(kept(&fx).1.contains("Ana-pw"));
    let mut c = load(&fx).unwrap().unwrap();
    let save = SaveOptions {
        config: opts(),
        previous: Some(c.clone()),
        ..Default::default()
    };
    connections::remove(&mut c, "Ana").unwrap();
    save_config(&mut c, &save).unwrap();
    assert!(!kept(&fx).1.contains("Ana-pw"));
    assert!(!fx.warnings().contains("Ana-pw"));
}
