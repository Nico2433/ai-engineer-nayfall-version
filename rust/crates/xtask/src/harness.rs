//! The run wrapper every live suite goes through: the shared lock before the map is made, the server, the body (a panic or an
//! interruption is an error, not an abort), a failure save and the log tail on failure, and an explicit close-and-wait before
//! the lock is let go.
use crate::server::{Server, StartOptions, root};
use crate::{R, limits};
use futures_util::FutureExt;
use std::panic::AssertUnwindSafe;
use std::time::Duration;

pub async fn with_server<F>(suite: &str, options: StartOptions, body: F) -> R<()>
where
    F: AsyncFnOnce(&Server) -> R<()>,
{
    let _lock = limits::acquire()?; // (dropped last: after the server's process is reaped and its folder removed)
    let server = Server::start(options).await?;
    let result = tokio::select! {
        r = AssertUnwindSafe(body(&server)).catch_unwind() => match r {
            Ok(r) => r,
            Err(p) => Err(format!(
                "panicked: {}",
                p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()
            )),
        },
        _ = tokio::signal::ctrl_c() => Err("interrupted".to_string()),
    };
    if let Err(e) = &result {
        eprintln!("{}", server.log_tail(3000));
        eprintln!("[{suite}] failed: {e}");
        // The world as it was, for loading again (`save` option): off with XTASK_NO_FAILURE_SAVE=1; bounded by a minute and a half.
        if std::env::var_os("XTASK_NO_FAILURE_SAVE").is_none() && e != "interrupted" {
            let to = root().join(".local").join("failed-saves").join(format!(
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
    }
    server.stop().await;
    result
}
