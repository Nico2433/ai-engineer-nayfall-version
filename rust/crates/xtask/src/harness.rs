//! The run wrapper every live suite goes through. The lock is taken before anything is made, a `Cleanup` owns the scratch folder
//! and the process groups from before the first spawn, and whatever ends the run (the body, an error, a panic, an interruption at
//! any await, including map creation and readiness) is followed by the same explicit close-and-wait before the lock is let go.
use crate::cleanup::Cleanup;
use crate::server::{Server, StartOptions, root};
use crate::{R, limits};
use futures_util::FutureExt;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::time::Duration;

pub async fn with_server<F>(suite: &str, options: StartOptions, body: F) -> R<()>
where
    F: AsyncFnOnce(&Server) -> R<()>,
{
    with_server_until(
        suite,
        options,
        async { tokio::signal::ctrl_c().await.ok() },
        body,
    )
    .await
}

/// `with_server` with the interruption given (Ctrl-C for real; the tests send their own).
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
    let failed_saves = options.failed_saves.clone();
    let _lock = match &options.lock_file {
        Some(path) => limits::acquire_at(path)?,
        None => limits::acquire()?,
    }; // (dropped last: after every process is reaped and the folder removed)
    let cleanup = Cleanup::new();
    let run = async {
        let server = Server::start(options, &cleanup).await?;
        let result = match AssertUnwindSafe(body(&server)).catch_unwind().await {
            Ok(r) => r,
            Err(p) => Err(format!(
                "panicked: {}",
                p.downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default()
            )),
        };
        if let Err(e) = &result {
            eprintln!("{}", server.log_tail(3000));
            eprintln!("[{suite}] failed: {e}");
            keep_failed_world(suite, &server, failed_saves.as_deref()).await;
        }
        let stopped = server.stop().await;
        match (result, stopped) {
            (Ok(()), Ok(())) => Ok(()),
            (Ok(()), Err(e)) => Err(format!("closing the server: {e}")),
            (Err(e), Ok(())) => Err(e),
            (Err(e), Err(s)) => Err(format!("{e}; and closing the server: {s}")),
        }
    };
    let outcome = tokio::select! {
        r = run => r,
        _ = interrupt => Err("interrupted".to_string()),
    };
    // (After an interruption the dropped run left its server unclosed: the cleanup ends its group and removes its folder.)
    match (outcome, cleanup.finish().await) {
        (r, Ok(())) => r,
        (Ok(()), Err(c)) => Err(format!("cleanup: {c}")),
        (Err(e), Err(c)) => Err(format!("{e}; cleanup: {c}")),
    }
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
        "{suite}-{}.zip",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    ));
    match tokio::time::timeout(Duration::from_secs(90), server.keep_save(&to)).await {
        Ok(Ok(())) => eprintln!("[{suite}] the world was kept at {}", to.display()),
        Ok(Err(x)) => eprintln!("[{suite}] couldn't keep the world: {x}"),
        Err(_) => eprintln!("[{suite}] keeping the world timed out"),
    }
}
