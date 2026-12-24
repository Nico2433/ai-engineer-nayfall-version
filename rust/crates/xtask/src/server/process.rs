//! The game's process: its log, its private folders and its start.
use super::*;

/// The last `max` bytes (on a character boundary).
pub(super) fn tail_of(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut i = s.len() - max;
    while !s.is_char_boundary(i) {
        i += 1;
    }
    &s[i..]
}

pub(super) const LOG_KEEP: usize = 40_000;

pub(super) const SECRET_SHOWN: &str = "<rcon-password>";

/// What a log line says when a script died, a mod didn't load or the mod caught a bug of its own (`util.unexpected`).
const FAULTS: [&str; 6] = [
    "raised an unexpected error",
    "Error while running event",
    "stack traceback",
    "non-recoverable error",
    "Failed to load mod",
    "Error when running interface function",
];
/// After one of these the game says why on lines of their own, without its timestamp.
const SAYS_WHY: [&str; 3] = [
    "Error while running event",
    "non-recoverable error",
    "stack traceback",
];
/// Fault lines kept (the rest are only counted), and how many lines of why go with one.
const FAULTS_KEEP: usize = 20;
const WHY_KEEP: usize = 12;

/// Whether a line is the game's own next message (`  127.205 Error …`), which ends the why of the one before.
fn timestamped(line: &str) -> bool {
    let first = line.trim_start().split_once(' ');
    first.is_some_and(|(t, _)| t.parse::<f64>().is_ok())
}

pub fn errors_in(log: &str) -> Vec<String> {
    log.lines()
        .filter(|l| FAULTS.iter().any(|e| l.contains(e)))
        .map(str::to_string)
        .collect()
}

/// What the watch of the log has seen and not yet reported.
#[derive(Default)]
pub(super) struct Faults {
    lines: Vec<String>,
    more: usize,
    /// Lines of why still to be kept with the last fault.
    why: usize,
    /// Texts a case provokes on purpose: a line holding one is no fault.
    expected: Vec<String>,
}

/// What the game printed, bounded, with the RCON password redacted wherever it is read (also when it was split across chunks).
/// Every line is also looked at as it arrives (the kept text is only a tail), and the faults among them are kept until a run
/// asks for them.
#[derive(Default)]
pub struct Log {
    pub(super) text: StdMutex<String>,
    pub(super) secret: StdMutex<Option<String>>,
    pub(super) saves_finished: std::sync::atomic::AtomicU64,
    faults: StdMutex<Faults>,
    /// Output streams still being read.
    pub(super) open: std::sync::atomic::AtomicUsize,
}

impl Log {
    pub fn set_secret(&self, secret: &str) {
        *self.secret.lock().unwrap() = Some(secret.to_string());
    }

    /// A case provokes this fault on purpose: lines holding `text` don't fail the run (those only).
    pub fn expect_fault(&self, text: &str) {
        self.faults.lock().unwrap().expected.push(text.to_string());
    }

    /// What has gone wrong in the log since the last call, as one message; `None` when nothing has.
    pub fn take_faults(&self) -> Option<String> {
        let mut f = self.faults.lock().unwrap();
        let (mut lines, more) = (std::mem::take(&mut f.lines), std::mem::take(&mut f.more));
        f.why = 0;
        lines.retain(|l| !f.expected.iter().any(|t| l.contains(t.as_str())));
        if lines.is_empty() {
            return None;
        }
        if more > 0 {
            lines.push(format!("({more} more)"));
        }
        let said = format!("the game's log has errors:\n  {}", lines.join("\n  "));
        Some(self.redacted(said))
    }

    /// What an ended process printed, its last lines included: its exit can be seen before the pipes have been read to their end.
    pub(super) async fn of_ended(&self) -> String {
        self.drained(READ_OUT).await;
        self.get()
    }

    /// Waits until the game's output has been read to its end (it has, once its processes are gone), at most `wait`.
    pub(super) async fn drained(&self, wait: Duration) {
        let end = Instant::now() + wait;
        while self.open.load(Ordering::SeqCst) > 0 && Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    fn redacted(&self, text: String) -> String {
        match self.secret.lock().unwrap().as_deref() {
            Some(s) if !s.is_empty() => text.replace(s, SECRET_SHOWN),
            _ => text,
        }
    }

    fn watch(&self, lines: &str) {
        let mut f = self.faults.lock().unwrap();
        for line in lines.lines() {
            if FAULTS.iter().any(|e| line.contains(e)) {
                f.why = 0;
                if f.expected.iter().any(|t| line.contains(t.as_str())) {
                    continue;
                }
                if f.lines.len() < FAULTS_KEEP {
                    f.lines.push(line.to_string());
                    if SAYS_WHY.iter().any(|e| line.contains(e)) {
                        f.why = WHY_KEEP;
                    }
                } else {
                    f.more += 1;
                }
            } else if f.why > 0 && !line.trim().is_empty() {
                f.why = if timestamped(line) { 0 } else { f.why - 1 };
                if !timestamped(line)
                    && let Some(last) = f.lines.last_mut()
                {
                    last.push_str("\n    ");
                    last.push_str(line);
                }
            }
        }
    }

    /// Output of the game, in whole lines.
    pub fn push(&self, chunk: &str) {
        self.watch(chunk);
        let mut l = self.text.lock().unwrap();
        const FINISHED: &[u8] = b"Saving finished";
        let start = l.len().saturating_sub(FINISHED.len() - 1);
        l.push_str(chunk);
        if l.as_bytes()[start..]
            .windows(FINISHED.len())
            .any(|w| w == FINISHED)
        {
            self.saves_finished.fetch_add(1, Ordering::SeqCst);
        }
        let cut = l.len().saturating_sub(LOG_KEEP);
        if cut > 0 {
            let mut i = cut;
            while !l.is_char_boundary(i) {
                i += 1;
            }
            l.drain(..i);
        }
    }

    pub fn get(&self) -> String {
        let text = self.text.lock().unwrap().clone();
        self.redacted(text)
    }

    pub fn tail(&self, n: usize) -> String {
        tail_of(&self.get(), n).to_string()
    }
}

/// How long the report of an ended process waits for the rest of its output (something it started may hold the pipe).
pub(super) const READ_OUT: Duration = Duration::from_secs(2);

pub(super) fn pump<T: tokio::io::AsyncRead + Unpin + Send + 'static>(mut from: T, log: Arc<Log>) {
    log.open.fetch_add(1, Ordering::SeqCst);
    tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        // Whole lines only: the watch reads them, and a phrase cut between two reads would slip past it.
        let mut held: Vec<u8> = vec![];
        loop {
            let n = match from.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            held.extend_from_slice(&buf[..n]);
            let end = held.iter().rposition(|b| *b == b'\n').map(|i| i + 1);
            // (A line longer than what is kept goes as it is.)
            if let Some(end) = end.or_else(|| (held.len() > LOG_KEEP).then_some(held.len())) {
                log.push(&String::from_utf8_lossy(&held[..end]));
                held.drain(..end);
            }
        }
        if !held.is_empty() {
            log.push(&String::from_utf8_lossy(&held));
        }
        log.open.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Starts Factorio with `args` under the game's limits (4G, no swap, low priority) in its own process group, registered with
/// `cleanup` before it can do anything.
pub(super) fn spawn_factorio(
    binary: &Path,
    common: &[String],
    args: &[String],
    log: &Arc<Log>,
    cleanup: &Cleanup,
) -> R<Arc<Owned>> {
    let mut all: Vec<String> = vec![];
    all.extend(common.iter().cloned());
    all.extend(args.iter().cloned());
    let (program, full) = crate::limits::limited_parts("4G", &binary.to_string_lossy(), &all)?;
    let mut cmd = Command::new(program);
    cmd.args(full)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    // (Also when xtask is killed outright, which runs no cleanup: the kernel ends the game with it. Every runtime here is
    // current-thread, so the thread that spawns lives as long as xtask.)
    #[cfg(target_os = "linux")]
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{}: {e}", binary.display()))?;
    pump(child.stdout.take().expect("piped"), log.clone());
    pump(child.stderr.take().expect("piped"), log.clone());
    cleanup
        .adopt(child)
        .ok_or_else(|| format!("{} ended before it could be followed", binary.display()))
}

/// `<repository>/<parts…>` as real, canonical directories (made when missing, never through a link): the base the harness puts
/// what it makes under.
pub fn private_dir(parts: &[&str]) -> R<PathBuf> {
    let mut base = root();
    for part in parts {
        base.push(part);
        match base.symlink_metadata() {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(format!(
                    "{} is a link: refusing to put anything under it",
                    base.display()
                ));
            }
            Ok(m) if !m.is_dir() => return Err(format!("{} is not a directory", base.display())),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&base).map_err(|e| format!("{}: {e}", base.display()))?;
            }
            Err(e) => return Err(format!("{}: {e}", base.display())),
        }
    }
    if base.canonicalize().map_err(|e| e.to_string())? != base {
        return Err(format!(
            "{} resolves elsewhere: refusing to use it",
            base.display()
        ));
    }
    Ok(base)
}

/// A new directory under `base` with a fresh name (`<prefix>-<ms>-<pid>-<n>`), made exclusively (`create_dir`, so an existing path
/// is never reused) and private to the user.
pub fn exclusive_dir(base: &Path, prefix: &str) -> R<PathBuf> {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    for _ in 0..100 {
        let name = format!(
            "{prefix}-{}-{}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0),
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        let dir = base.join(name);
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
    }
    Err(format!(
        "couldn't find an unused name under {}",
        base.display()
    ))
}

/// The scratch folder for one server: exclusive, private, under `.local/test-server`. Only this folder is ever removed.
pub(super) fn make_scratch() -> R<PathBuf> {
    // (Names start with the time: the lifecycle tests find their own by `-<pid>-`.)
    let base = private_dir(&[".local", "test-server"])?;
    let dir = exclusive_dir(&base, "w")?;
    Ok(dir)
}

/// The mod's folder the harness copies from: this tree's `mod/` when none is given.
pub(super) fn tree_mod() -> PathBuf {
    root().join("mod")
}

/// Whether a server's early output says a port was taken (so the next pair is worth trying) rather than anything else.
pub(super) fn bind_collision(log: &str) -> bool {
    let l = log.to_lowercase();
    [
        "already in use",
        "couldn't bind",
        "could not bind",
        "cannot bind",
        "failed to bind",
    ]
    .iter()
    .any(|p| l.contains(p))
}

pub(super) enum Boot {
    Ready(Rcon),
    PortTaken,
    Failed(String),
}

/// Waits for the server's RCON to answer: connect every 300 ms until `timeout`, and give up at once when the process ends first.
pub(super) async fn boot(
    child: &Owned,
    port: u16,
    password: &str,
    log: &Log,
    timeout: Duration,
) -> Boot {
    let mut rcon = Rcon::new(RconOptions::new("127.0.0.1", port, password));
    let deadline = Instant::now() + timeout;
    while !rcon.connected() {
        let gone = child.has_exited();
        if gone || Instant::now() > deadline {
            let text = if gone {
                log.of_ended().await
            } else {
                log.get()
            };
            if gone && bind_collision(&text) {
                return Boot::PortTaken;
            }
            return Boot::Failed(format!("Factorio server didn't start:\n{text}"));
        }
        if rcon.connect().await.is_err() {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
    Boot::Ready(rcon)
}
