//! The run wrapper every live suite goes through. The lock is taken before anything is made, a `Cleanup` owns the scratch folder
//! and the process groups from before the first spawn, and whatever ends the run (the body, an error, a panic, an interruption at
//! any await, including map creation and readiness) is followed by the same explicit close-and-wait before the lock is let go.
use crate::cleanup::Cleanup;
use crate::server::{Server, StartOptions, root};
use crate::{R, limits, spots, timing};
use futures_util::FutureExt;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::time::Duration;

/// One suite's run: the lock is held for all of it, and each server of it (a suite that stops a server and loads its save in
/// another asks for them one after the other) has its own cleanup, all of which end before the lock is let go.
pub struct Session {
    suite: String,
    failed_saves: Option<std::path::PathBuf>,
    cleanups: std::sync::Mutex<Vec<Cleanup>>,
}

impl Session {
    /// Starts a server, runs `body` on it (a panic is an error) and closes it: whatever ends the body, the server is stopped and
    /// waited for. A failed body prints the server's log tail and keeps the world for loading again, as the body left it: a case
    /// cleans up only after success (`?` on the body before the cleanup).
    pub async fn server<F>(&self, options: StartOptions, body: F) -> R<()>
    where
        F: AsyncFnOnce(&Server) -> R<()>,
    {
        let cleanup = Cleanup::new();
        self.cleanups.lock().unwrap().push(cleanup.clone());
        let server = Server::start(options, &cleanup).await?;
        crate::case::server_started();
        let watched = spots::watched(&self.suite);
        let run = async {
            if watched {
                spots::watch(&server).await?;
            }
            body(&server).await?;
            if watched {
                spots::check(&server).await?;
            }
            Ok(())
        };
        let result = match AssertUnwindSafe(run).catch_unwind().await {
            Ok(r) => r,
            Err(p) => Err(format!("panicked: {}", panic_text(&p))),
        };
        // (A case fails at the speed it ran at: back to 1 at once, or the world that is kept has run on that many times as far.)
        if result.is_err() {
            let slow = server.command_raw("/sc game.speed = 1");
            let _ = tokio::time::timeout(Duration::from_secs(5), slow).await;
        }
        // An error in the game's log fails the run as a failed check does (its tail is shown and the world kept).
        let result = match (result, server.faults().await) {
            (r, Ok(())) => r,
            (Ok(()), Err(f)) => Err(f),
            (Err(e), Err(f)) => Err(timing::besides(&e, &f)),
        };
        if let Err(e) = &result {
            eprintln!("{}", server.log_tail(3000));
            eprintln!("[{}] failed: {e}", self.suite);
            keep_failed_world(&self.suite, &server, self.failed_saves.as_deref()).await;
        }
        let stopped = server.stop().await;
        match (result, stopped) {
            (Ok(()), Ok(())) => Ok(()),
            (Ok(()), Err(e)) => Err(format!("closing the server: {e}")),
            (Err(e), Ok(())) => Err(e),
            (Err(e), Err(s)) => Err(timing::besides(&e, &format!("and closing the server: {s}"))),
        }
    }
}

/// Resolves when the run is told to stop: SIGINT (Ctrl-C), SIGTERM (`timeout`, a supervisor) or SIGHUP (the terminal closed). With
/// only Ctrl-C handled, any other signal killed xtask on the spot and left the game server and the app running.
pub async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let (Ok(mut int), Ok(mut term), Ok(mut hup)) = (
            signal(SignalKind::interrupt()),
            signal(SignalKind::terminate()),
            signal(SignalKind::hangup()),
        ) else {
            return std::future::pending().await;
        };
        tokio::select! { _ = int.recv() => {}, _ = term.recv() => {}, _ = hup.recv() => {} }
    }
    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c().await.ok();
    }
}

pub async fn with_session<F>(suite: &str, body: F) -> R<()>
where
    F: AsyncFnOnce(&Session) -> R<()>,
{
    with_session_until(suite, None, None, shutdown_signal(), body).await
}

pub async fn with_session_until<F, I>(
    suite: &str,
    lock_file: Option<std::path::PathBuf>,
    failed_saves: Option<std::path::PathBuf>,
    interrupt: I,
    body: F,
) -> R<()>
where
    F: AsyncFnOnce(&Session) -> R<()>,
    I: Future,
{
    let _lock = match &lock_file {
        Some(path) => limits::acquire_at(path)?,
        None => limits::acquire()?,
    }; // (dropped last: after every process is reaped and every folder removed)
    let session = Session {
        suite: suite.to_string(),
        failed_saves,
        cleanups: Default::default(),
    };
    // A panic anywhere in the session (starting a server, between two of them, tearing one down) is an error here, not an unwind past
    // the cleanups below.
    let outcome = tokio::select! {
        r = AssertUnwindSafe(body(&session)).catch_unwind() => match r {
            Ok(r) => r,
            Err(p) => Err(format!("panicked: {}", panic_text(&p))),
        },
        _ = interrupt => Err("interrupted".to_string()),
    };
    // (After an interruption the dropped run left its server unclosed: the cleanups end its group and remove its folder.)
    let cleanups: Vec<Cleanup> = std::mem::take(&mut *session.cleanups.lock().unwrap());
    let mut errors = vec![];
    for c in cleanups {
        if let Err(e) = c.finish().await {
            errors.push(e);
        }
    }
    match (outcome, errors.is_empty()) {
        (r, true) => r,
        (Ok(()), false) => Err(format!("cleanup: {}", errors.join("; "))),
        (Err(e), false) => Err(timing::besides(
            &e,
            &format!("cleanup: {}", errors.join("; ")),
        )),
    }
}

pub async fn with_server<F>(suite: &str, options: StartOptions, body: F) -> R<()>
where
    F: AsyncFnOnce(&Server) -> R<()>,
{
    with_server_until(suite, options, shutdown_signal(), body).await
}

/// One server for one suite, with the interruption given (Ctrl-C for real; the tests send their own).
pub async fn with_server_until<F, I>(
    suite: &str,
    options: StartOptions,
    interrupt: I,
    body: F,
) -> R<()>
where
    F: AsyncFnOnce(&Server) -> R<()>,
    I: Future,
{
    let (lock, saves) = (options.lock_file.clone(), options.failed_saves.clone());
    with_session_until(suite, lock, saves, interrupt, async |s: &Session| {
        s.server(options, body).await
    })
    .await
}

/// The world as it was, for loading again (`save` option): off with XTASK_NO_FAILURE_SAVE=1; bounded by a minute and a half. Said
/// plainly when it didn't work.
async fn keep_failed_world(suite: &str, server: &Server, dir: Option<&std::path::Path>) {
    if std::env::var_os("XTASK_NO_FAILURE_SAVE").is_some() {
        return;
    }
    let dir = dir
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| root().join(".local").join("failed-saves"));
    let to = dir.join(format!(
        "{suite}-{}-{}.zip",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        std::process::id()
    ));
    match tokio::time::timeout(Duration::from_secs(90), server.keep_save(&to)).await {
        Ok(Ok(())) => eprintln!("[{suite}] the world was kept at {}", to.display()),
        Ok(Err(x)) => eprintln!("[{suite}] couldn't keep the world: {x}"),
        Err(_) => eprintln!("[{suite}] keeping the world timed out"),
    }
}

fn panic_text(p: &Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<String>()
        .cloned()
        .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}
