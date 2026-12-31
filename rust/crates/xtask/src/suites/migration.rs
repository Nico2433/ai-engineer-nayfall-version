//! Characterization of a 0.2.40 save, and the migration that keeps it working.
//!
//! 1. A save is built by the 0.2.40 mod itself (`OLD_REF`'s mod/ folder, taken from git): two owners (the test owner 0 and owner 7),
//!    each with a running job, goals, pings and pending events, one with a task queue, shared chat lines, a pairing code waiting, two
//!    paired apps with published models, a model request, a walk whose path request is still outstanding when the game is saved, and a
//!    tick-paused save.
//! 2. It is loaded by the mod under test (`MOD=old` loads it with 0.2.40 again: the characterization checks itself against the code it
//!    describes), with a newer version number, so on_configuration_changed runs as it does for a real update. What is checked is what
//!    an owner sees: the same engineers, kits, goals, queue, chat, pings, pairing and event cursors, jobs that go on to their ends,
//!    protocol answers shaped as `rust/crates/xtask/fixtures/protocol-8.json` (`protocol-6.json` with `MOD=old`) says, and one-engineer
//!    regressions (death and respawn, research, tasks).
//! 3. The result is saved and loaded under yet another version: nothing changes (the migration is idempotent).
//!
//! An `OLD_REF` from before the mod's rename is made loadable as the current mod (`adopt_current_name`): info.json name and title,
//! and `__ai-engineer__` paths in its Lua, are rewritten to the current ones, so the save loads under the same mod name.
//!
//! Before all that, a save whose mod was removed (`gone.rs`; `CASE=gone` runs only it), and the migration run again on work under
//! way (`again.rs`; `CASE=again`).
//!
//! `UPDATE_FIXTURES=1` rewrites the fixture: an explicit act, never a parity step. `KEEP_SAVES=1` keeps the two saves under `.local/` (their names end in the run's process id).
//! An `OLD_REF` of a later release (its saves have engineer ids, several per player) is built and checked by `migration_recent.rs`.
//! The state is read through `snap()` below, which understands both storage shapes (an engineer's key is its `id` when it has one,
//! else its owner), so the same assertions hold before and after the migration.
use super::util::{Feed, LUA_OWN_GOALS, PRELUDE, list, listy, num, und, undefined};
use crate::case::filter;
use crate::cleanup::remove_scratch;
use crate::game::ToolResult;
use crate::harness::{Session, with_session};
use crate::server::{Server, StartOptions, exclusive_dir, private_dir, root};
use crate::suites::ports;
use crate::suites::util::OwnSave;
use crate::{R, check, check_eq, check_match};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

mod again;
mod built;
mod compare;
pub(super) mod gone;
mod loaded;
mod old_mod;
use built::build;
use compare::{normalize, same_goals_and_chat, same_static, snapshot};
use loaded::{again, check};
pub use old_mod::old_mod_dir;

const SNAP: &str = concat!(
    "local function snap() ",
    "local out = {engineers = {}, goals = {}, tasks = {}, chat = {}, status = {}, pings = {}, keep_busy = {}, options = {}, ",
    "apps = storage.apps, app_pairing = storage.app_pairing, pairing = {}, models = {}, session = storage.session, pairing_seq = storage.pairing_seq} ",
    "for k, rec in pairs(storage.engineers) do ",
    "local key = rec.id or k local o = tostring(rec.owner) local e = rec.entity local kit = {} ",
    "if e and e.valid then for _, inv in ipairs({defines.inventory.character_main, defines.inventory.character_guns, defines.inventory.character_ammo}) do ",
    "for _, s in ipairs(e.get_inventory(inv).get_contents()) do kit[s.name] = (kit[s.name] or 0) + s.count end end end ",
    "out.engineers[o] = {name = rec.name, unit = (e and e.valid) and e.unit_number or nil, kit = kit, kit_given = rec.kit_given == true, has_entity = (e and e.valid) or false} ",
    "local gl = {} for _, g in ipairs(own_goals((storage.goals or {})[key])) do gl[#gl + 1] = {id = g.id, item = g.item, origin = g.origin} end out.goals[o] = gl ",
    "local tl = {} for _, t in ipairs(((storage.tasks or {})[key] or {}).list or {}) do tl[#tl + 1] = {id = t.id, title = t.title, tool = t.tool} end out.tasks[o] = tl ",
    "out.chat[o] = (storage.chat_log or {})[key] or {} ",
    "out.status[o] = (storage.status or {})[key] ",
    "local pl = {} for _, p in ipairs((storage.pings or {})[key] or {}) do pl[#pl + 1] = {by = p.by, x = p.x, y = p.y} end out.pings[o] = pl ",
    "out.keep_busy[o] = ((storage.keep_busy or {})[key] == true) ",
    // (By owner until 0.2.79, on the engineer since.)
    "out.options[o] = rec.app_cheats == true or ((storage.options or {})[rec.owner] or {}).cheats == true ",
    "end ",
    "for code, p in pairs(storage.pairing) do out.pairing[code] = p.app end ",
    "out.paths = {} for req, r in pairs(storage.path_requests) do out.paths[tostring(req)] = tostring(r.owner) end ",
    "out.turn = {} for _, x in ipairs((storage.outpost_turn or {q = {}}).q) do out.turn[#out.turn + 1] = {x[1], x[2]} end ",
    "for app, m in pairs(storage.models or {}) do local c = {} for _, x in ipairs(m.catalog or {}) do c[#c + 1] = x.name end out.models[app] = {catalog = c, active = m.default or m.active, request = m.request and m.request.name or nil} end ",
    "return out end",
);

const IDENTITY: &str = concat!(
    "local o = {schema = storage.schema, next = storage.next_engineer, e = {}} for k, r in pairs(storage.engineers) do o.e[#o.e + 1] = {key = k, id = r.id, owner = r.owner, number = r.number} end ",
    "table.sort(o.e, function(x, y) return x.key < y.key end) rcon.print(helpers.table_to_json(o))",
);

pub async fn run() -> R<()> {
    let old_ref = std::env::var("OLD_REF")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "a05b0b3".into()); // the commit whose mod/ is 0.2.40
    let load_old = crate::case::selector("MOD").is_some_and(|v| v == "old");
    let built = std::cell::RefCell::new(None);
    let checked = std::cell::RefCell::new(None);
    with_session("migration", async |s: &Session| {
        let only = filter(
            "CASE",
            &[
                "gone",
                "again",
                "fetch",
                "mend",
                "robotsleft",
                "stopmarks",
                "arming",
                "putmarks",
            ],
        )?;
        if !only.names("again")
            && !only.names("fetch")
            && !only.names("mend")
            && !only.names("robotsleft")
            && !only.names("stopmarks")
            && !only.names("arming")
            && !only.names("putmarks")
        {
            gone::run(s).await?;
        }
        if only.names("gone") {
            return Ok(());
        }
        if !only.names("fetch")
            && !only.names("mend")
            && !only.names("robotsleft")
            && !only.names("stopmarks")
            && !only.names("arming")
            && !only.names("putmarks")
        {
            again::run(s).await?;
        }
        if only.names("again") {
            return Ok(());
        }
        // (Everything that touches disk or git is under the shared lock: the old mod's cache, the saves.)
        let top = root();
        let old_mod = old_mod_dir(&top, &private_dir(&[".local", "old-mod"])?, &old_ref)?;
        // (A later release than the 0.2.40 this file knows: its saves have another shape.)
        let info = std::fs::read_to_string(old_mod.join("info.json")).map_err(|e| e.to_string())?;
        if !info.contains("\"0.2.40\"") {
            return super::migration_recent::run(s, old_mod, &old_ref).await;
        }
        let keep = crate::case::selector("KEEP_SAVES").is_some();
        let save1 = OwnSave::new("migration-save-1")?.keep(keep);
        let save2 = OwnSave::new("migration-save-2")?.keep(keep);
        let fixture = top.join("rust/crates/xtask/fixtures").join(if load_old {
            "protocol-6.json"
        } else {
            "protocol-8.json"
        });
        let ctx = Ctx {
            load_old,
            old_mod,
            fixture,
            save1: save1.to_path_buf(),
            save2: save2.to_path_buf(),
        };
        // 1. Build the 0.2.40 save.
        let mut o = StartOptions::port(ports::MIGRATION);
        o.mod_dir = Some(ctx.old_mod.clone());
        s.server(o, async |server: &Server| {
            *built.borrow_mut() = Some(build(server, &ctx).await?);
            Ok(())
        })
        .await?;
        // 2. Load it and check what an owner sees.
        let mut o = StartOptions::port(ports::MIGRATION_2);
        o.save = Some(ctx.save1.clone());
        if ctx.load_old {
            o.mod_dir = Some(ctx.old_mod.clone());
            o.mod_version = Some("0.2.41".into());
        }
        let b = built.borrow().clone().expect("built");
        s.server(o, async |server: &Server| {
            *checked.borrow_mut() = Some(check(server, &ctx, &b).await?);
            Ok(())
        })
        .await?;
        // 3. Loading the result again under another version changes nothing.
        let mut o = StartOptions::port(ports::MIGRATION_3);
        o.save = Some(ctx.save2.clone());
        if ctx.load_old {
            o.mod_dir = Some(ctx.old_mod.clone());
        }
        o.mod_version = Some(if ctx.load_old { "0.2.42" } else { "0.2.43" }.into());
        let (first, ident) = checked.borrow().clone().expect("checked");
        s.server(o, async |server: &Server| {
            again(server, &ctx, &first, &ident).await
        })
        .await?;
        println!(
            "Migration test passed ({}).",
            if ctx.load_old {
                "0.2.40 loading its own save"
            } else {
                "current mod loading a 0.2.40 save"
            }
        );
        Ok(())
    })
    .await
}

struct Ctx {
    load_old: bool,
    old_mod: PathBuf,
    fixture: PathBuf,
    save1: PathBuf,
    save2: PathBuf,
}

#[derive(Clone)]
struct Built {
    before: Value,
    outstanding: f64,
    pre_a: Vec<Value>,
    pre_b: Vec<Value>,
}

async fn modl(server: &Server, code: &str) -> R<String> {
    server.mod_lua(&format!("{PRELUDE} {code}")).await
}

fn tool_json(r: &ToolResult) -> Value {
    if r.ok {
        json!({"ok": true, "result": r.result})
    } else {
        json!({"ok": false, "error": r.error})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-oldmod-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_reference_is_resolved_to_a_commit_and_the_cache_is_named_by_it() {
        let (top, c) = (root(), cache("ok"));
        let dir = old_mod_dir(&top, &c, "HEAD").unwrap();
        let id = String::from_utf8(
            std::process::Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(&top)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        assert_eq!(dir, c.join(id.trim()).join("mod"));
        assert!(dir.join("info.json").exists());
        // Again: the published folder is used, nothing is extracted or removed.
        std::fs::write(c.join(id.trim()).join("marker"), b"kept").unwrap();
        assert_eq!(old_mod_dir(&top, &c, "HEAD").unwrap(), dir);
        assert!(c.join(id.trim()).join("marker").exists());
        // No temporary directory is left.
        assert_eq!(std::fs::read_dir(&c).unwrap().count(), 1);
        std::fs::remove_dir_all(&c).unwrap();
    }

    #[test]
    fn dots_options_and_unknown_references_are_refused_and_leave_the_cache_alone() {
        let (top, c) = (root(), cache("bad"));
        std::fs::write(c.join("precious"), b"x").unwrap();
        for bad in [
            "",
            "-x",
            "--output=/tmp/x",
            "../..",
            "a b",
            "no-such-ref-at-all",
        ] {
            assert!(old_mod_dir(&top, &c, bad).is_err(), "{bad:?}");
        }
        // A blob is not a commit; a tree-ish that isn't a commit is refused.
        assert!(old_mod_dir(&top, &c, "HEAD:LICENSE").is_err());
        let names: Vec<_> = std::fs::read_dir(&c)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            vec!["precious".to_string()],
            "the cache gained or lost something: {names:?}"
        );
        std::fs::remove_dir_all(&c).unwrap();
    }
}
