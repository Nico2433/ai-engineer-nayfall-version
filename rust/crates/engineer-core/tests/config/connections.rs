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
