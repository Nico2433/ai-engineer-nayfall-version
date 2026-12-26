//! A real game client joined to a test server, so a suite has a real player: its own character, windows, keys and mouse. The client runs
//! in a `bwrap` box with a private X server (`client_driver.py`): no /home, /run or /tmp of this PC, no network but loopback (the only
//! way out is a UDP relay to the test server), software rendering, sound off, its own config and write-data, and a `steam_appid.txt` in
//! its own folder so the Steam build doesn't restart through Steam. The box ends with xtask, however xtask ends.
use super::atlas::Atlas;
use super::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};

const DRIVER: &str = include_str!("client_driver.py");
/// The port the client connects to inside its box, where nothing else listens.
const INSIDE_PORT: u16 = 34197;
/// The two ends' records of the relay, in the client's folder (`client_driver.py` writes the second).
const HARNESS_RELAY: &str = "relay-harness.log";
const BOX_RELAY: &str = "relay-box.log";
/// The threads each client draws with (software GL takes one a core otherwise): the client already in the game draws without end,
/// and in the one box of a run it left a joining one too little to answer the server in time.
const DRAW_THREADS: &str = "2";

/// Why this PC can't run a game client: not Linux, a tool missing, or a headless Factorio.
pub fn client_missing() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return Some("the client's box needs Linux (bwrap)".into());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    for tool in ["bwrap", "Xvfb", "python3", "import"] {
        if !std::env::split_paths(&path).any(|d| d.join(tool).is_file()) {
            return Some(format!(
                "no `{tool}` on PATH (bwrap, Xvfb, python3, ImageMagick)"
            ));
        }
    }
    let binary = match factorio_binary() {
        Ok(b) => b,
        Err(e) => return Some(e),
    };
    match std::process::Command::new(&binary)
        .arg("--version")
        .output()
    {
        Ok(o) if String::from_utf8_lossy(&o.stdout).contains("headless") => {
            Some("the Factorio found is the headless one: a client needs the full game".into())
        }
        Ok(_) => None,
        Err(e) => Some(format!("{}: {e}", binary.display())),
    }
}

/// The line in which a client's log says it gave up connecting, when it does.
fn gave_up(log: &str) -> Option<String> {
    let at = log.find("changing state from(Connecting) to(InitializationFailed)")?;
    let said = log[..at]
        .lines()
        .rev()
        .find(|l| l.contains("MultiplayerManager failed:"));
    Some(
        said.unwrap_or("Connecting -> InitializationFailed")
            .trim()
            .to_string(),
    )
}

pub struct Client {
    pub name: String,
    /// `LuaPlayer.index` on the server.
    pub index: i64,
    dir: PathBuf,
    stdin: ChildStdin,
    replies: Lines<BufReader<ChildStdout>>,
    owned: Arc<Owned>,
    log: Arc<Log>,
}

impl Server {
    /// Starts a client named `name` and waits until it is in the game. (A world that must stay a test world has had its first test
    /// operation before: they are refused once a player has joined a world that never had one.) A client that gives up connecting
    /// is started once more, and that is said: on a loaded machine the handshake can miss the game's own few seconds.
    pub async fn join(&self, name: &str) -> R<Client> {
        match self.join_once(name).await? {
            Ok(client) => Ok(client),
            Err(line) => {
                println!(
                    "  {name}'s client gave up connecting: {line}\n  starting it again, a second try"
                );
                let again = self.join_once(name).await?;
                again.map_err(|line| {
                    format!("{name}'s client gave up connecting on a second try too: {line}")
                })
            }
        }
    }

    /// One start of the client: the client once it is in the game, or the line in which its log says it gave up connecting.
    async fn join_once(&self, name: &str) -> R<Result<Client, String>> {
        if let Some(why) = client_missing() {
            return Err(format!("this suite needs a game client: {why}"));
        }
        // (The watcher would turn its player into a spectator, destroy its character and stop the clock of every wait.)
        if self.watch.lock().unwrap().on {
            return Err("a suite with clients starts its server with `unwatched`".into());
        }
        let io = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        let dir = self.root.join(format!("client-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["", "relay", "write"] {
            std::fs::create_dir_all(dir.join(d)).map_err(|e| io(&dir, e))?;
        }
        copy_dir(&self.root.join("mods"), &dir.join("mods"))?;
        let binary = factorio_binary()?;
        // (`<factorio>/bin/x64/factorio`: the game's folder, read-only in the box.)
        let game = binary
            .ancestors()
            .nth(3)
            .ok_or("Factorio's folder")?
            .to_path_buf();
        let files = [
            (
                "config.ini",
                format!(
                    // (The main menu's simulations: a joining client passes through it, and drawing one held its main loop for seconds.)
                    "[path]\nread-data={}\nwrite-data=/tmp/client/write\n[other]\ncheck-updates=false\n[graphics]\nfull-screen=false\n\
                     show-game-simulations-in-background=false\ncache-sprite-atlas=true\n",
                    game.join("data").display()
                ),
            ),
            (
                "write/player-data.json",
                json!({"service-username": name, "service-token": ""}).to_string(),
            ),
            ("steam_appid.txt", "427520\n".to_string()),
            ("driver.py", DRIVER.to_string()),
        ];
        for (file, text) in files {
            std::fs::write(dir.join(file), text).map_err(|e| io(&dir.join(file), e))?;
        }
        let atlas = Atlas::put(&binary, &dir.join("write"))?;
        self.relay(&dir)?;
        let (game_dir, client_dir) = (
            game.to_string_lossy().into_owned(),
            dir.to_string_lossy().into_owned(),
        );
        let mut args: Vec<&str> = vec![
            "--die-with-parent",
            "--unshare-net",
            "--unshare-pid",
            "--unshare-ipc",
            "--ro-bind",
            "/",
            "/",
            "--dev",
            "/dev",
            "--proc",
            "/proc",
        ];
        // Nothing of this PC's users, sessions or other disks: no saves, config, Steam, desktop sockets or keys to reach.
        for hidden in ["/home", "/root", "/run", "/tmp", "/mnt", "/media", "/var"] {
            if Path::new(hidden).is_dir() {
                args.extend(["--tmpfs", hidden]);
            }
        }
        args.extend(["--ro-bind", &game_dir, &game_dir]);
        args.extend([
            "--bind",
            &client_dir,
            "/tmp/client",
            "--chdir",
            "/tmp/client",
        ]);
        args.push("--clearenv");
        for (k, v) in [
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/tmp/client/home"),
            ("XDG_RUNTIME_DIR", "/tmp/xdg"),
            ("LANG", "C.UTF-8"),
            ("SteamAppId", "427520"),
            ("LIBGL_ALWAYS_SOFTWARE", "1"),
            ("LP_NUM_THREADS", DRAW_THREADS),
            ("__GLX_VENDOR_LIBRARY_NAME", "mesa"),
        ] {
            args.extend(["--setenv", k, v]);
        }
        let port = INSIDE_PORT.to_string();
        let binary_text = binary.to_string_lossy().into_owned();
        args.extend([
            "python3",
            "-I",
            "/tmp/client/driver.py",
            &binary_text,
            &port,
        ]);
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let (program, full) = crate::limits::limited_parts("3G", "bwrap", &args)?;
        let mut cmd = Command::new(program);
        cmd.args(full)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        cmd.process_group(0);
        let mut child = cmd.spawn().map_err(|e| format!("bwrap: {e}"))?;
        let stdin = child.stdin.take().expect("piped");
        let replies = BufReader::new(child.stdout.take().expect("piped")).lines();
        let log = Arc::new(Log::default());
        pump(child.stderr.take().expect("piped"), log.clone());
        let owned = self
            .cleanup
            .adopt(child)
            .ok_or("the client's box ended before it could be followed")?;
        let mut client = Client {
            name: name.to_string(),
            index: 0,
            dir,
            stdin,
            replies,
            owned,
            log,
        };
        let joined = self
            .until(&format!("{name} to join"), 300.0, async || {
                if client.owned.has_exited() {
                    return Err(format!("the client ended:\n{}", client.tail().await));
                }
                if let Some(line) = ["stdout.log", "write/factorio-current.log"]
                    .iter()
                    .filter_map(|f| std::fs::read_to_string(client.dir.join(f)).ok())
                    .find_map(|log| gave_up(&log))
                {
                    return Ok(Some(Err(line)));
                }
                let n = self
                    .lua(&format!("local p = game.get_player('{name}') rcon.print(p and p.connected and p.index or 0)"))
                    .await?;
                Ok(n.trim().parse::<i64>().ok().filter(|i| *i > 0).map(Ok))
            })
            .await;
        match joined {
            Ok(Ok(index)) => {
                atlas.keep(&client.dir.join("write"));
                client.index = index;
                Ok(Ok(client))
            }
            Ok(Err(line)) => {
                println!("{}", client.relayed());
                client.owned.terminate(Duration::from_secs(5)).await?;
                Ok(Err(line))
            }
            Err(e) => Err(format!("{e}\n{}", client.tail().await)),
        }
    }

    /// The client's UDP, carried between `dir/relay` (a unix socket each side, the only thing that leaves its box) and this server's
    /// game port. (Unix socket paths are short, so they are named through the folder's open descriptor.)
    #[cfg(unix)]
    fn relay(&self, dir: &Path) -> R<()> {
        use std::os::fd::AsRawFd;
        use tokio::net::{UdpSocket, UnixDatagram};
        let relay = dir.join("relay");
        let folder =
            std::fs::File::open(&relay).map_err(|e| format!("{}: {e}", relay.display()))?;
        let short = format!("/proc/self/fd/{}", folder.as_raw_fd());
        let box_side =
            UnixDatagram::bind(format!("{short}/s")).map_err(|e| format!("relay socket: {e}"))?;
        let std = std::net::UdpSocket::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        std.connect(("127.0.0.1", self.port - 1))
            .and_then(|()| std.set_nonblocking(true))
            .map_err(|e| format!("relay port: {e}"))?;
        let server_side = UdpSocket::from_std(std).map_err(|e| e.to_string())?;
        let mut record =
            std::fs::File::create(dir.join(HARNESS_RELAY)).map_err(|e| e.to_string())?;
        self.cleanup.add_task(tokio::spawn(async move {
            use std::io::Write;
            // (The first datagrams each way: what a client that gave up connecting was sent, and said.)
            let (began, mut seen) = (std::time::Instant::now(), [0u32; 2]);
            let mut note = move |way: usize, bytes: usize| {
                seen[way] += 1;
                if seen[way] <= 12 {
                    let at = began.elapsed().as_secs_f64();
                    let _ = writeln!(record, "{at:.3} {} {bytes}", ["up", "down"][way]);
                }
            };
            let _folder = folder;
            let client = format!("{short}/c");
            let (mut up, mut down) = (vec![0u8; 65536], vec![0u8; 65536]);
            loop {
                tokio::select! {
                    Ok(n) = box_side.recv(&mut up) => { note(0, n); let _ = server_side.send(&up[..n]).await; }
                    Ok(n) = server_side.recv(&mut down) => { note(1, n); let _ = box_side.send_to(&down[..n], &client).await; }
                }
            }
        }));
        Ok(())
    }

    #[cfg(not(unix))]
    fn relay(&self, _: &Path) -> R<()> {
        Err("a game client needs Linux".into())
    }

    /// An error when the server or `client` saw a desync.
    pub fn in_step(&self, client: &Client) -> R<()> {
        let written =
            std::fs::read_to_string(client.dir.join("write").join("factorio-current.log"))
                .unwrap_or_default();
        for (who, text) in [("client", written), ("server", self.log.get())] {
            if let Some(line) = text.lines().find(|l| l.to_lowercase().contains("desync")) {
                return Err(format!("desync with {} ({who}'s log): {line}", client.name));
            }
        }
        Ok(())
    }
}

impl Client {
    /// Where what the mod writes with `helpers.write_file` to `name` lands on this peer.
    pub fn script_output(&self, name: &str) -> PathBuf {
        self.dir.join("write").join("script-output").join(name)
    }

    /// The end of what the box and the game wrote, for an error.
    async fn tail(&self) -> String {
        self.log.drained(READ_OUT).await;
        let game = std::fs::read_to_string(self.dir.join("stdout.log")).unwrap_or_default();
        let at = game.len().saturating_sub(2000);
        let end = game.get(at..).unwrap_or(&game);
        format!(
            "{}client box: {}\nclient game: {end}",
            self.relayed(),
            self.log.tail(1000)
        )
    }

    /// When the first datagrams crossed each end of the relay, and their sizes.
    fn relayed(&self) -> String {
        [HARNESS_RELAY, BOX_RELAY]
            .map(|f| {
                let lines = std::fs::read_to_string(self.dir.join(f)).unwrap_or_default();
                format!("{f} (seconds, way, bytes):\n{lines}")
            })
            .concat()
    }

    async fn order(&mut self, cmd: Value) -> R<()> {
        let line = format!("{cmd}\n");
        let sent = self.stdin.write_all(line.as_bytes()).await;
        if let Err(e) = sent {
            let said = self.tail().await;
            return Err(format!("{}'s client is gone ({e}):\n{said}", self.name));
        }
        let answer = tokio::time::timeout(Duration::from_secs(60), self.replies.next_line())
            .await
            .map_err(|_| format!("{}'s client didn't answer {cmd} in 60 s", self.name))?
            .map_err(|e| e.to_string())?;
        match answer.as_deref() {
            Some("ok") => Ok(()),
            other => Err(format!(
                "{}'s client, {cmd}: {}\n{}",
                self.name,
                other.unwrap_or("it ended"),
                self.tail().await
            )),
        }
    }

    /// Presses a key or chord, as the player does: `ENTER`, `CONTROL+SHIFT+E`, `r`.
    pub async fn key(&mut self, chord: &str) -> R<()> {
        self.order(json!({"do": "key", "key": chord})).await
    }

    /// Types into whatever has the keyboard (a text field).
    pub async fn type_text(&mut self, text: &str) -> R<()> {
        self.order(json!({"do": "type", "text": text})).await
    }

    /// Types a line in the game's console and sends it: chat, or a command such as `/ai stop`. (An open window's message box keeps
    /// the keyboard, so the ground beside it is clicked first: nothing may be in the cursor. On the right: the chat's lines are
    /// over the ground at the bottom left, and a click on a `[gps]` one opens the map.)
    pub async fn say(&mut self, text: &str) -> R<()> {
        self.click(1150.0, 500.0, 1, 0.1).await?;
        self.key("`").await?;
        // (The console takes a few frames to open.)
        tokio::time::sleep(Duration::from_millis(700)).await;
        self.type_text(text).await?;
        tokio::time::sleep(Duration::from_millis(300)).await;
        self.key("ENTER").await
    }

    /// Moves the mouse to a pixel of the window (1280x720).
    pub async fn point(&mut self, x: f64, y: f64) -> R<()> {
        self.order(json!({"do": "point", "at": [x, y]})).await
    }

    /// Clicks there; `button` 1 is the left one, 3 the right one, kept down for `seconds` (mining takes a while).
    pub async fn click(&mut self, x: f64, y: f64, button: u8, seconds: f64) -> R<()> {
        self.order(json!({"do": "click", "at": [x, y], "button": button, "hold": seconds}))
            .await
    }

    /// A picture of the client's screen, copied to `to`.
    pub async fn screenshot(&mut self, to: &Path) -> R<()> {
        self.order(json!({"do": "shot", "name": "shot.png"}))
            .await?;
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::copy(self.dir.join("shot.png"), to)
            .map(|_| ())
            .map_err(|e| format!("{}: {e}", to.display()))
    }

    /// Quits the game, as a player leaving does, and waits until the server has let the player go.
    pub async fn leave(mut self, server: &Server) -> R<()> {
        server.in_step(&self)?;
        self.order(json!({"do": "quit"})).await?;
        let index = self.index;
        server
            .until(&format!("{} to leave", self.name), 90.0, async || {
                let gone = server
                    .lua(&format!(
                        "rcon.print(game.get_player({index}).connected and 0 or 1)"
                    ))
                    .await?;
                Ok((gone.trim() == "1").then_some(()))
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::gave_up;

    #[test]
    fn a_log_that_says_the_client_gave_up_connecting_gives_that_line() {
        let joining = " 159.781 Info X.cpp:610: changing state from(Ready) to(Connecting)\n";
        let failed = " 174.477 Error X.cpp:86: MultiplayerManager failed: \"Could not establish network communication with server.\"\n\
                      \x20174.478 Info X.cpp:610: changing state from(Connecting) to(InitializationFailed)\n";
        assert_eq!(gave_up(joining), None);
        let line = gave_up(&format!("{joining}{failed}")).unwrap();
        assert!(
            line.starts_with("174.477 Error") && line.contains("Could not establish"),
            "{line}"
        );
    }
}
