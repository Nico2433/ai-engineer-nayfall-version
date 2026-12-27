//! Reading a CLI's output as it comes.
use super::*;

/// "2 minutes 5 seconds" for the log.
pub(super) fn since(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 60 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

/// What the reading of one run has seen so far.
pub(super) struct Watch<'a, 'b> {
    pub(super) driver: &'a CliDriver,
    pub(super) run: &'a CliRun<'b>,
    pub(super) texts: Vec<String>,
    pub(super) calls: usize,
    pub(super) session_id: Option<String>,
    /// How it says it ended: the failure, or None.
    pub(super) finished: Option<Option<(FailureKind, String)>>,
    /// Why its provider failed, in the CLI's own code.
    pub(super) failing: FailureKind,
    pub(super) violation: Option<String>,
    pub(super) any: bool,
    /// The last block of words waits until the next event says whether a tool call follows it.
    pub(super) held: Option<String>,
    pub(super) started: Instant,
    pub(super) pid: u32,
    pub(super) activity: Rc<Activity>,
    /// Why the CLI's provider last failed, while it retries.
    pub(super) retrying: Option<String>,
}

impl Watch<'_, '_> {
    pub(super) async fn line(&mut self, line: &str) {
        if let Some(inspect) = &self.driver.options.inspect {
            inspect(line);
        }
        if shows_life(self.driver.kind, line) {
            self.activity.mark();
        }
        for event in parse_line(self.driver.kind, line) {
            self.handle(event).await;
        }
    }

    pub(super) async fn handle(&mut self, event: CliEvent) {
        let inspecting = self.driver.options.inspect.is_some();
        let seen_output = matches!(event, CliEvent::Text(_) | CliEvent::Tool(_));
        // (A session id rides on every line of some CLIs, a retry's too: not life either.)
        if matches!(
            event,
            CliEvent::Text(_)
                | CliEvent::Tool(_)
                | CliEvent::Inventory { .. }
                | CliEvent::Done { .. }
        ) {
            self.activity.mark();
            self.retrying = None;
        }
        // A retry is the CLI waiting for its provider: not life, but its reason.
        match event {
            CliEvent::Retry(why) => self.retrying = Some(why),
            CliEvent::Session(id) => self.session_id = Some(id),
            CliEvent::Text(text) => {
                if let Some(held) = self.held.take() {
                    self.run.game.say(&held, true).await;
                    self.texts.push(held);
                }
                self.held = Some(text.trim().to_string());
            }
            CliEvent::Tool(_) => {
                self.calls += 1;
                if let Some(held) = self.held.take() {
                    self.run.game.say(&held, true).await;
                    self.texts.push(held);
                }
            }
            CliEvent::Inventory { names, servers } => {
                // The CLI's own account of its tools: a tool or server that isn't the game's is an alarm.
                if let Some(f) = &self.driver.options.on_inventory {
                    f(&names, &servers);
                }
                let kind = self.driver.kind;
                let strange: Vec<String> = names
                    .iter()
                    .filter(|n| game_tool(kind, n, None).is_none())
                    .cloned()
                    .chain(servers.iter().filter(|n| n.as_str() != SERVER).cloned())
                    .collect();
                if !strange.is_empty() && !inspecting {
                    self.violation.get_or_insert_with(|| {
                        format!(
                            "{} offers tools of its own ({})",
                            self.driver.label(),
                            strange
                                .iter()
                                .take(5)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    });
                    stop_pid(self.pid, Duration::ZERO);
                }
            }
            CliEvent::Violation(what) => {
                if !inspecting {
                    self.violation.get_or_insert(what);
                    stop_pid(self.pid, Duration::ZERO);
                }
            }
            CliEvent::Failing(kind) => self.failing = kind,
            CliEvent::Done { error } => {
                self.finished.get_or_insert(error);
            }
        }
        if seen_output {
            if !self.any {
                self.run.game.started(self.started.elapsed().as_secs_f64());
            }
            self.any = true;
        }
    }
}
