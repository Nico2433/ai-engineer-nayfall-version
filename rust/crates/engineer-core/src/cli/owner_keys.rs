//! The API keys the owner saved in their own OpenCode, lent to the app's private OpenCode at the start of each turn.
//!
//! OpenCode 2.5 keeps its credentials in the `credential` table of its SQLite database (a legacy `auth.json` is only
//! imported once, when a database is created). Only static API keys (`{"type":"key"}`) are copied: an OAuth credential
//! (`oauth`, whose tokens rotate: a copy could log the owner out) and an `external` one are never copied; the app signs in
//! for those on its own. The owner's database is opened read-only and closed at once, never written; the app's own database is
//! only upserted. A key the app saved itself for the same provider wins over a copied one. No value is ever logged: the
//! errors here are fixed sentences.
use crate::paths;
use crate::secret::Secret;
use rusqlite::{Connection, OpenFlags, params};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A row of OpenCode's `credential` table (a static API key; `value` is its JSON, kept as it is).
#[derive(Clone, PartialEq, Eq)]
pub struct KeyRow {
    pub id: String,
    pub integration_id: String,
    pub label: String,
    pub value: Secret,
    pub connector_id: Option<String>,
    pub method_id: Option<String>,
    pub active: Option<i64>,
    pub time_created: i64,
    pub time_updated: i64,
}

// (No Debug: a row holds a key.)

/// What a sync did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub copied: usize,
    pub removed: usize,
}

/// Why nothing was copied this turn (a fixed sentence, never a value).
#[derive(Debug, PartialEq, Eq)]
pub enum Skip {
    /// The app's database has no `credential` table yet (OpenCode never ran in it).
    NoTable,
    /// A database is locked (a running OpenCode) or can't be read; the turn goes on without the copy.
    Busy,
    Failed(&'static str),
}

fn lookup(env: &[(String, String)], key: &str) -> Option<String> {
    env.iter()
        .find(|(k, v)| k == key && !v.is_empty())
        .map(|(_, v)| v.clone())
}

/// Where the owner's OpenCode keeps its database: `OPENCODE_DB` (an absolute path, or a name inside the data folder),
/// else `$XDG_DATA_HOME/opencode/opencode.db` (when absolute), else `~/.local/share/opencode/opencode.db` (OpenCode uses the
/// same folder on Windows). None when there is no home to say.
pub fn owner_db(env: &[(String, String)]) -> Option<PathBuf> {
    let data = match lookup(env, "XDG_DATA_HOME").map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => paths::home_in(&|k| lookup(env, k).map(OsString::from), cfg!(windows))
            .ok()?
            .join(".local")
            .join("share"),
    }
    .join("opencode");
    match lookup(env, "OPENCODE_DB") {
        Some(name) if name == ":memory:" => None,
        Some(name) if Path::new(&name).is_absolute() => Some(PathBuf::from(name)),
        Some(name) => Some(data.join(name)),
        None => Some(data.join("opencode.db")),
    }
}

fn busy(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

/// The owner's static API keys, read-only. Ok(empty) when there is no database or no such table.
pub fn read_owner_keys(path: &Path) -> Result<Vec<KeyRow>, Skip> {
    if !path.is_file() {
        return Ok(vec![]);
    }
    let fail = |e: rusqlite::Error| {
        if busy(&e) {
            Skip::Busy
        } else {
            Skip::Failed("the saved keys couldn't be read")
        }
    };
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(fail)?;
    db.busy_timeout(Duration::from_millis(300)).map_err(fail)?;
    let has_table: bool = db
        .query_row(
            "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'credential'",
            [],
            |r| r.get(0),
        )
        .map_err(fail)?;
    if !has_table {
        return Ok(vec![]);
    }
    // Only a row whose JSON says it is a plain key with a non-empty key: anything else (oauth, external, unknown) is skipped.
    let mut stmt = db
        .prepare(
            "SELECT id, integration_id, label, value, connector_id, method_id, active, time_created, time_updated \
             FROM credential \
             WHERE integration_id IS NOT NULL AND integration_id <> '' AND json_valid(value) \
               AND json_extract(value, '$.type') = 'key' \
               AND typeof(json_extract(value, '$.key')) = 'text' AND json_extract(value, '$.key') <> ''",
        )
        .map_err(fail)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(KeyRow {
                id: r.get(0)?,
                integration_id: r.get(1)?,
                label: r.get(2)?,
                value: Secret::new(r.get::<_, String>(3)?),
                connector_id: r.get(4)?,
                method_id: r.get(5)?,
                active: r.get(6)?,
                time_created: r.get(7)?,
                time_updated: r.get(8)?,
            })
        })
        .map_err(fail)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(fail)?;
    Ok(rows)
}

fn copied_ids(sidecar: &Path) -> HashSet<String> {
    std::fs::read_to_string(sidecar)
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

/// Upserts the owner's keys into the app's database, which the app's own OpenCode created. `sidecar` lists the ids that were
/// copied (never values): a row of the app's database that isn't in it was saved by the app itself, and wins over a copy for
/// the same provider. A key the owner no longer has is removed from the copies. Err(NoTable): OpenCode has not made its
/// tables there yet (the caller starts it once and tries again).
pub fn sync_into(private_db: &Path, sidecar: &Path, rows: &[KeyRow]) -> Result<Synced, Skip> {
    let fail = |e: rusqlite::Error| {
        if busy(&e) {
            Skip::Busy
        } else {
            Skip::Failed("the app's own database couldn't be updated")
        }
    };
    if !private_db.is_file() {
        return Err(Skip::NoTable);
    }
    let mut db = Connection::open_with_flags(
        private_db,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(fail)?;
    db.busy_timeout(Duration::from_secs(2)).map_err(fail)?;
    let has_table: bool = db
        .query_row(
            "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'credential'",
            [],
            |r| r.get(0),
        )
        .map_err(fail)?;
    if !has_table {
        return Err(Skip::NoTable);
    }
    let before = copied_ids(sidecar);
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(fail)?;
    let existing: Vec<(String, Option<String>)> = {
        let mut stmt = tx
            .prepare("SELECT id, integration_id FROM credential")
            .map_err(fail)?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(fail)?
            .collect::<Result<_, _>>()
            .map_err(fail)?
    };
    // The app's own: whatever is there that this module didn't put there.
    let own_ids: HashSet<&str> = existing
        .iter()
        .filter(|(id, _)| !before.contains(id))
        .map(|(id, _)| id.as_str())
        .collect();
    let own_providers: HashSet<&str> = existing
        .iter()
        .filter(|(id, _)| !before.contains(id))
        .filter_map(|(_, p)| p.as_deref())
        .collect();
    let mut now = HashSet::new();
    for k in rows {
        if own_providers.contains(k.integration_id.as_str()) || own_ids.contains(k.id.as_str()) {
            continue;
        }
        tx.execute(
            "INSERT INTO credential (id, integration_id, label, value, connector_id, method_id, active, time_created, time_updated) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
             ON CONFLICT(id) DO UPDATE SET integration_id = excluded.integration_id, label = excluded.label, \
               value = excluded.value, connector_id = excluded.connector_id, method_id = excluded.method_id, \
               active = excluded.active, time_updated = excluded.time_updated",
            params![
                k.id,
                k.integration_id,
                k.label,
                k.value.expose(),
                k.connector_id,
                k.method_id,
                k.active,
                k.time_created,
                k.time_updated
            ],
        )
        .map_err(fail)?;
        now.insert(k.id.clone());
    }
    let mut removed = 0;
    for gone in before.difference(&now) {
        removed += tx
            .execute("DELETE FROM credential WHERE id = ?1", params![gone])
            .map_err(fail)?;
    }
    tx.commit().map_err(fail)?;
    drop(db);
    let mut ids: Vec<&String> = now.iter().collect();
    ids.sort();
    let text = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into());
    crate::fsx::write_private(sidecar, &text)
        .map_err(|_| Skip::Failed("the list of copied keys couldn't be saved"))?;
    Ok(Synced {
        copied: now.len(),
        removed,
    })
}

/// One turn's copy: read the owner's keys, then upsert them; `init` is called once (OpenCode started in the app's home so it
/// makes its tables) when the app's database has none yet. The line is for the log: it names no provider and no value.
pub fn lend(
    owner: &Path,
    private_db: &Path,
    sidecar: &Path,
    init: impl FnOnce(),
) -> Result<Synced, Skip> {
    let rows = read_owner_keys(owner)?;
    if rows.is_empty() && !sidecar.exists() {
        return Ok(Synced::default());
    }
    match sync_into(private_db, sidecar, &rows) {
        Err(Skip::NoTable) => {
            init();
            sync_into(private_db, sidecar, &rows)
        }
        other => other,
    }
}

pub fn skip_line(skip: &Skip) -> String {
    match skip {
        Skip::NoTable => "OpenCode: the API keys saved in your own OpenCode weren't lent this turn (the app's OpenCode has no tables yet).".into(),
        Skip::Busy => "OpenCode: the API keys saved in your own OpenCode weren't lent this turn (a database is busy); the turn goes on.".into(),
        Skip::Failed(why) => format!("OpenCode: the API keys saved in your own OpenCode weren't lent this turn ({why}); the turn goes on."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    // OpenCode's own migration's table.
    const SCHEMA: &str = "CREATE TABLE `credential` (
        `id` text PRIMARY KEY, `integration_id` text, `label` text NOT NULL, `value` text NOT NULL,
        `connector_id` text, `method_id` text, `active` integer,
        `time_created` integer NOT NULL, `time_updated` integer NOT NULL);";

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aie-ownerkeys-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn make(path: &Path, rows: &[(&str, &str, &str)]) {
        let db = Connection::open(path).unwrap();
        db.execute_batch(SCHEMA).unwrap();
        for (id, integration, value) in rows {
            db.execute(
                "INSERT INTO credential VALUES (?1, ?2, ?3, ?4, NULL, NULL, 1, 1, 1)",
                params![id, integration, integration, value],
            )
            .unwrap();
        }
    }

    fn ids(path: &Path) -> Vec<String> {
        let db = Connection::open(path).unwrap();
        let mut s = db.prepare("SELECT id FROM credential ORDER BY id").unwrap();
        s.query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    }

    fn hash(path: &Path) -> String {
        format!("{:x}", Sha256::digest(std::fs::read(path).unwrap()))
    }

    const KEY: &str = r#"{"type":"key","key":"sk-fake-1"}"#;
    const OAUTH: &str = r#"{"type":"oauth","methodID":"m","refresh":"r","access":"a","expires":1}"#;
    const EXTERNAL: &str = r#"{"type":"external","methodID":"m"}"#;

    /// A full path on every platform (Windows needs a drive).
    fn abs(p: &str) -> String {
        if cfg!(windows) {
            format!("C:{p}")
        } else {
            p.to_string()
        }
    }

    #[test]
    fn the_owners_database_is_found_by_the_same_overrides_opencode_honours() {
        let e = |v: &[(&str, &str)]| -> Vec<(String, String)> {
            v.iter()
                .map(|(k, v)| {
                    let v = if v.starts_with('/') && cfg!(windows) {
                        format!("C:{v}")
                    } else {
                        v.to_string()
                    };
                    (k.to_string(), v)
                })
                .collect()
        };
        assert_eq!(
            owner_db(&e(&[("HOME", "/h")])),
            Some(PathBuf::from(abs("/h/.local/share/opencode/opencode.db")))
        );
        assert_eq!(
            owner_db(&e(&[("HOME", "/h"), ("XDG_DATA_HOME", "/x")])),
            Some(PathBuf::from(abs("/x/opencode/opencode.db")))
        );
        // A relative XDG_DATA_HOME is ignored; Windows has only USERPROFILE.
        assert_eq!(
            owner_db(&e(&[("USERPROFILE", "/u"), ("XDG_DATA_HOME", "rel")])),
            Some(PathBuf::from(abs("/u/.local/share/opencode/opencode.db")))
        );
        assert_eq!(
            owner_db(&e(&[("HOME", "/h"), ("OPENCODE_DB", "/elsewhere/o.db")])),
            Some(PathBuf::from(abs("/elsewhere/o.db")))
        );
        assert_eq!(
            owner_db(&e(&[("HOME", "/h"), ("OPENCODE_DB", "o2.db")])),
            Some(PathBuf::from(abs("/h/.local/share/opencode/o2.db")))
        );
        assert_eq!(
            owner_db(&e(&[("HOME", "/h"), ("OPENCODE_DB", ":memory:")])),
            None
        );
        assert_eq!(owner_db(&e(&[])), None);
    }

    #[test]
    fn only_static_keys_are_read_and_the_owners_database_is_left_exactly_as_it_was() {
        let d = tmp("read");
        let owner = d.join("owner.db");
        make(
            &owner,
            &[
                ("a", "anthropic", KEY),
                ("b", "openai", OAUTH),
                ("c", "claude-agent", EXTERNAL),
                ("d", "weird", r#"{"type":"key"}"#),
                ("e", "bad", "not json"),
                ("f", "empty", r#"{"type":"key","key":""}"#),
            ],
        );
        let before = hash(&owner);
        let rows = read_owner_keys(&owner).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["a"]
        );
        assert_eq!(hash(&owner), before);
        // No database, or one with no credential table: nothing, not an error.
        assert!(read_owner_keys(&d.join("none.db")).unwrap().is_empty());
        let blank = d.join("blank.db");
        Connection::open(&blank)
            .unwrap()
            .execute_batch("CREATE TABLE x(a);")
            .unwrap();
        assert!(read_owner_keys(&blank).unwrap().is_empty());
    }

    #[test]
    fn keys_are_copied_updated_removed_and_the_apps_own_login_wins() {
        let d = tmp("sync");
        let (owner, own, side) = (d.join("o.db"), d.join("p.db"), d.join("copied.json"));
        make(
            &owner,
            &[
                ("a", "anthropic", KEY),
                ("g", "groq", KEY),
                ("b", "openai", OAUTH),
            ],
        );
        // The app's own: a key it saved for groq, and an OAuth sign-in for openai.
        make(
            &own,
            &[
                ("mine", "groq", r#"{"type":"key","key":"app"}"#),
                ("mine2", "openai", OAUTH),
            ],
        );
        let owner_before = hash(&owner);
        let rows = read_owner_keys(&owner).unwrap();
        let s = sync_into(&own, &side, &rows).unwrap();
        assert_eq!(
            s,
            Synced {
                copied: 1,
                removed: 0
            }
        );
        // anthropic copied; groq kept the app's; the owner's OAuth never copied.
        assert_eq!(ids(&own), ["a", "mine", "mine2"]);
        assert_eq!(hash(&owner), owner_before);
        // The owner changes the key: the copy follows. The next sync keeps the app's rows.
        Connection::open(&owner)
            .unwrap()
            .execute("UPDATE credential SET value = '{\"type\":\"key\",\"key\":\"sk-fake-2\"}' WHERE id = 'a'", [])
            .unwrap();
        sync_into(&own, &side, &read_owner_keys(&owner).unwrap()).unwrap();
        let v: String = Connection::open(&own)
            .unwrap()
            .query_row("SELECT value FROM credential WHERE id = 'a'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(v.contains("sk-fake-2"));
        // The owner deletes it: the copy goes, the app's own rows stay.
        Connection::open(&owner)
            .unwrap()
            .execute("DELETE FROM credential WHERE id = 'a'", [])
            .unwrap();
        let s = sync_into(&own, &side, &read_owner_keys(&owner).unwrap()).unwrap();
        assert_eq!(
            s,
            Synced {
                copied: 0,
                removed: 1
            }
        );
        assert_eq!(ids(&own), ["mine", "mine2"]);
        // The app signs in to anthropic itself after a copy: its row wins and the copy is dropped.
        Connection::open(&owner)
            .unwrap()
            .execute(
                "INSERT INTO credential VALUES ('a2','anthropic','A',?1,NULL,NULL,1,1,1)",
                [KEY],
            )
            .unwrap();
        sync_into(&own, &side, &read_owner_keys(&owner).unwrap()).unwrap();
        assert_eq!(ids(&own), ["a2", "mine", "mine2"]);
        Connection::open(&own)
            .unwrap()
            .execute(
                "INSERT INTO credential VALUES ('app-a','anthropic','A',?1,NULL,NULL,1,1,1)",
                [r#"{"type":"key","key":"x"}"#],
            )
            .unwrap();
        sync_into(&own, &side, &read_owner_keys(&owner).unwrap()).unwrap();
        assert_eq!(ids(&own), ["app-a", "mine", "mine2"]);
    }

    #[test]
    fn a_database_without_tables_asks_for_the_init_once_and_a_locked_one_is_skipped() {
        let d = tmp("init");
        let (owner, own, side) = (d.join("o.db"), d.join("p.db"), d.join("c.json"));
        make(&owner, &[("a", "anthropic", KEY)]);
        // No database yet: init runs (here it makes the table), then the copy happens.
        let mut asked = 0;
        let s = lend(&owner, &own, &side, || {
            asked += 1;
            Connection::open(&own)
                .unwrap()
                .execute_batch(SCHEMA)
                .unwrap();
        })
        .unwrap();
        assert_eq!((asked, s.copied), (1, 1));
        // Locked: another connection holds a write lock on the app's database.
        let lock = Connection::open(&own).unwrap();
        lock.execute_batch("BEGIN EXCLUSIVE;").unwrap();
        let r = sync_into(&own, &side, &read_owner_keys(&owner).unwrap());
        assert_eq!(r, Err(Skip::Busy));
        lock.execute_batch("ROLLBACK;").unwrap();
        // The owner's database locked exclusively (a running OpenCode mid-write): skipped, not an error for the turn.
        let hold = Connection::open(&owner).unwrap();
        hold.execute_batch("BEGIN EXCLUSIVE;").unwrap();
        assert_eq!(read_owner_keys(&owner).map(|_| ()), Err(Skip::Busy));
        hold.execute_batch("ROLLBACK;").unwrap();
        // The lines for the log name no value.
        assert!(!skip_line(&Skip::Busy).contains("sk-"));
    }
}
