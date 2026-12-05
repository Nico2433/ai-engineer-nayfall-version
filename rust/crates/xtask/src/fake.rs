//! A stand-in for the `factorio` binary, for the lifecycle tests (`xtask __fake-factorio <flags> <factorio's own arguments>`): it
//! makes a "map" for `--create`, and for `--start-server` serves RCON on `--rcon-bind` with `--rcon-password` the way Factorio does,
//! answering the few commands the harness itself sends. Not a game: nothing here runs Lua.
//!
//! Flags (before Factorio's own arguments): `--startup-value V` (what a startup-setting query answers; default: no such setting),
//! `--no-save` (`game.server_save()` leaves the save untouched), `--create-fail`, `--create-hang`, `--echo-password` (prints the
//! RCON password on stdout, to see it redacted), `--slow-save` (the save is written in two parts, a pause between), `--leave-descendant` (starts a descendant that ignores SIGTERM in the same group).
use engineer_core::rcon::encode;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

fn read_packet(s: &mut TcpStream) -> Option<(i32, i32, String)> {
    let mut size = [0u8; 4];
    s.read_exact(&mut size).ok()?;
    let size = i32::from_le_bytes(size) as usize;
    let mut rest = vec![0u8; size];
    s.read_exact(&mut rest).ok()?;
    let id = i32::from_le_bytes(rest[0..4].try_into().ok()?);
    let kind = i32::from_le_bytes(rest[4..8].try_into().ok()?);
    Some((
        id,
        kind,
        String::from_utf8_lossy(&rest[8..size - 2]).into_owned(),
    ))
}

pub fn run(args: Vec<String>) -> i32 {
    let mut startup: Option<String> = None;
    let (mut no_save, mut create_fail, mut create_hang, mut echo, mut descendant) =
        (false, false, false, false, false);
    let mut slow_save = false;
    let mut rest: Vec<String> = vec![];
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--startup-value" => startup = it.next(),
            "--no-save" => no_save = true,
            "--create-fail" => create_fail = true,
            "--create-hang" => create_hang = true,
            "--echo-password" => echo = true,
            "--leave-descendant" => descendant = true,
            "--slow-save" => slow_save = true,
            _ => rest.push(a),
        }
    }
    let value_of = |flag: &str| {
        rest.iter()
            .position(|a| a == flag)
            .and_then(|i| rest.get(i + 1))
            .cloned()
    };
    if let Some(path) = value_of("--create") {
        if create_fail {
            println!("fake: creating the map failed on purpose");
            return 3;
        }
        if create_hang {
            std::thread::sleep(Duration::from_secs(600));
        }
        return std::fs::write(path, b"PK-fake-map").map_or(1, |_| 0);
    }
    let (Some(save), Some(bind), Some(password)) = (
        value_of("--start-server"),
        value_of("--rcon-bind"),
        value_of("--rcon-password"),
    ) else {
        eprintln!("fake: nothing to do");
        return 2;
    };
    if descendant {
        // A helper in this group that ignores SIGTERM, outliving a leader that exits on it.
        let _ = std::process::Command::new("/bin/sh")
            .args(["-c", "trap '' TERM; sleep 600"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    let listener = match TcpListener::bind(&bind) {
        Ok(l) => l,
        Err(e) => {
            println!("fake: Network error has occurred: {e}");
            return 1;
        }
    };
    if echo {
        println!("fake: rcon password is {password}");
    }
    println!("fake: listening on {bind}");
    for stream in listener.incoming().flatten() {
        let (password, save, startup) = (password.clone(), save.clone(), startup.clone());
        std::thread::spawn(move || {
            let mut s = stream;
            while let Some((id, kind, body)) = read_packet(&mut s) {
                let ok = if kind == 3 {
                    if body == password {
                        s.write_all(&encode(id, 0, "")).is_ok()
                            && s.write_all(&encode(id, 2, "")).is_ok()
                    } else {
                        let _ = s.write_all(&encode(-1, 2, ""));
                        false
                    }
                } else {
                    let answer = if body.contains("settings.startup[") {
                        startup
                            .clone()
                            .unwrap_or_else(|| "(no such setting)".into())
                    } else if body == "/server-save" {
                        if !no_save {
                            let append = |bytes: &'static [u8], path: String| {
                                if let Ok(mut f) =
                                    std::fs::OpenOptions::new().append(true).open(path)
                                {
                                    let _ = f.write_all(bytes);
                                }
                            };
                            if slow_save {
                                // Written in two goes, a pause between: a copy taken after the first is incomplete.
                                append(b"sa", save.clone());
                                let path = save.clone();
                                std::thread::spawn(move || {
                                    std::thread::sleep(Duration::from_millis(1200));
                                    append(b"ved", path);
                                    println!("Saving finished");
                                });
                            } else {
                                append(b"saved", save.clone());
                                println!("Saving finished");
                            }
                        }
                        "ok".to_string()
                    } else if body.contains("rcon.print(1)") {
                        "1".to_string()
                    } else {
                        "ok".to_string()
                    };
                    s.write_all(&encode(id, 0, &answer)).is_ok()
                };
                if !ok {
                    break;
                }
            }
        });
    }
    0
}
