//! What a run is doing: the game's tools wrapped so silence can be told from work.
use super::*;

/// What a run needs of the game: the tools it offers and runs, and the engineer's words.
#[async_trait(?Send)]
pub trait CliGame: Tools {
    /// A block of the engineer's words: progress while a tool call follows it, else the reply.
    async fn say(&self, text: &str, progress: bool);
    /// The first output arrived, this many seconds after the start.
    fn started(&self, _seconds: f64) {}
    /// The run ended without a word of the CLI's: it was waiting for the model this long (game tool calls not counted).
    fn waited(&self, _seconds: f64) {}
    /// A line for the app's log (never the game's chat).
    fn log(&self, _line: &str) {}
}

/// When a run last showed life, and whether a game tool call of ours is running (time spent there is the game's, not silence).
pub(super) struct Activity {
    pub(super) last: Cell<Instant>,
    pub(super) busy: Cell<u32>,
    pub(super) busy_since: Cell<Instant>,
    pub(super) busy_total: Cell<Duration>,
}

impl Activity {
    pub(super) fn new() -> Activity {
        Activity {
            last: Cell::new(Instant::now()),
            busy: Cell::new(0),
            busy_since: Cell::new(Instant::now()),
            busy_total: Cell::new(Duration::ZERO),
        }
    }
    pub(super) fn mark(&self) {
        self.last.set(Instant::now());
    }
    /// How long nothing has come, zero while a game tool call runs.
    pub(super) fn silent_for(&self) -> Duration {
        if self.busy.get() > 0 {
            Duration::ZERO
        } else {
            self.last.get().elapsed()
        }
    }
    pub(super) fn begin_call(&self) {
        if self.busy.get() == 0 {
            self.busy_since.set(Instant::now());
        }
        self.busy.set(self.busy.get() + 1);
    }
    pub(super) fn end_call(&self) {
        self.busy.set(self.busy.get() - 1);
        if self.busy.get() == 0 {
            self.busy_total
                .set(self.busy_total.get() + self.busy_since.get().elapsed());
        }
        self.mark();
    }
}

/// The run's game tools, with their calls counted as the game's time.
pub(super) struct Tracked<'a> {
    pub(super) game: &'a dyn CliGame,
    pub(super) activity: Rc<Activity>,
}

#[async_trait(?Send)]
impl Tools for Tracked<'_> {
    fn tools(&self) -> Vec<serde_json::Value> {
        self.game.tools()
    }
    async fn call(
        &self,
        name: &str,
        args: &serde_json::Value,
    ) -> Result<super::super::mcp::McpResult, String> {
        self.activity.begin_call();
        let result = self.game.call(name, args).await;
        self.activity.end_call();
        result
    }
}
