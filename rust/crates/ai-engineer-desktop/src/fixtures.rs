//! Synthetic states for `AIE_UI_FIXTURE=<scenario>`: the window renders one of them with no core behind it (no config, no
//! game, no tray, no network), so what is on screen is the same on every run. For tests and for @pilot's captures.
use crate::model::*;
use crate::ui::UiState;
use crate::wizard::{BrainKind, Wizard};
use ai_engineer::commands::{KeyState, ModelView, Overview, ProviderView, ServerView};
use engineer_core::config::Backend;
use engineer_core::credentials::Slot;
use engineer_core::effort::Level;
use engineer_core::settings::EffortChoice;
use engineer_core::settings::UpdatePolicy;

pub const SCENARIOS: [&str; 31] = [
    "stopped",
    "running",
    "unpaired",
    "error",
    "activity",
    "model",
    "model-missing-key",
    "model-openai",
    "model-openai-actions",
    "model-providers-open",
    "model-opencode",
    "model-effort",
    "model-effort-opencode",
    "engineers",
    "engineers-logs",
    "engineers-models",
    "wizard-openai",
    "claude-key",
    "settings",
    "games",
    "games-unreachable",
    "logs",
    "wizard1",
    "wizard2",
    "wizard3",
    "wizard4",
    "update",
    "update-ready",
    "mod",
    "mod-current",
    "mod-open",
];

fn model(name: &str, model: &str, saved: bool) -> ModelView {
    ModelView {
        name: name.into(),
        model: model.into(),
        label: model.into(),
        saved,
        effort: Default::default(),
    }
}

fn overview() -> Overview {
    Overview {
        configured: true,
        needs_setup: false,
        active_profile: "local-qwen3-4b".into(),
        active_provider_id: "local".into(),
        active_provider: "Local server".into(),
        active_model: "qwen3:4b".into(),
        providers: vec![
            ProviderView {
                id: "claude".into(),
                label: "Claude API".into(),
                models: vec![],
                unavailable: Some("needs an API key".into()),
            },
            ProviderView {
                id: "openai".into(),
                label: "OpenAI-compatible API".into(),
                models: vec![],
                unavailable: Some("set it up below".into()),
            },
            ProviderView {
                id: "local".into(),
                label: "Local server".into(),
                models: vec![
                    model("local-qwen3-4b", "qwen3:4b", true),
                    model("local-qwen3-8b", "qwen3:8b", false),
                    model("local-llama3-2-3b", "llama3.2:3b", false),
                ],
                unavailable: None,
            },
            ProviderView {
                id: "codex".into(),
                label: "Codex".into(),
                models: vec![model("codex", "default", false)],
                unavailable: None,
            },
            ProviderView {
                id: "opencode".into(),
                label: "OpenCode".into(),
                models: vec![],
                unavailable: Some(
                    "OpenCode 1.0.0 is older than the ones tested (2.4.x): update it.".into(),
                ),
            },
        ],
        keys: vec![
            (Slot::Anthropic, KeyState::NotSet),
            (Slot::Openai, KeyState::NotSet),
            (Slot::Local, KeyState::NotSet),
            (Slot::Rcon, KeyState::Saved),
        ],
        game: Some(("127.0.0.1".into(), 27015)),
        games: vec![ai_engineer::commands::SavedGame {
            name: "This PC".into(),
            address: "127.0.0.1:27015".into(),
            chosen: true,
        }],
        manner: engineer_core::config::Manner::new("medium", Some(2)),
        cheats: Some(false),
        think: Some(true),
        server: Some(ServerView {
            backend: Backend::Local,
            local_api: Default::default(),
            url: "http://127.0.0.1:11434".into(),
            model: "qwen3:4b".into(),
            context: 16384,
            think: true,
            effort: None,
        }),
        openai: None,
        updates: UpdatePolicy::Notify,
        start_with_os: false,
    }
}

fn running() -> ViewState {
    let mut v = ViewState::new(engineer_core::VERSION, overview());
    v.run = RunState::Running;
    v.game = GameLink::Connected {
        host: "127.0.0.1".into(),
        port: 27015,
    };
    v.paired = Some("nico_f".into());
    v.doing = Some("Mining iron ore near (120, -45)".into());
    v.logs = (1..=12)
        .map(|i| format!("[11:{:02}:{:02}] line {i} of the log", 30 + i, i * 3))
        .collect();
    v.activity = vec![
        "[11:40:02] owner: mine some iron".into(),
        "[11:40:09] engineer: On it. Mining iron ore.".into(),
        "[11:41:15] job done: mine iron-ore x50".into(),
        "[11:41:20] engineer: Done, 50 iron ore in my inventory.".into(),
        "[11:42:01] owner: now build a furnace".into(),
        "[11:42:06] engineer: Placing a stone furnace.".into(),
    ];
    // (The names the core sends: worker.rs `push_overview`.)
    let chip = |kind, label: &str, present| Found {
        kind,
        label: label.into(),
        present,
    };
    v.found = vec![chip(BrainKind::Local, "Local server", true)];
    for cli in engineer_core::config::CLI_KINDS {
        let present = cli == engineer_core::config::CliKind::Codex;
        v.found.push(chip(BrainKind::Cli, cli.label(), present));
    }
    v
}

/// The state and the page of a scenario (None: no such scenario).
pub fn fixture(name: &str) -> Option<(ViewState, UiState)> {
    let mut ui = UiState::new();
    let mut v = running();
    v.update = Some(format!("Up to date ({}).", engineer_core::VERSION));
    v.update_checked =
        std::time::Instant::now().checked_sub(std::time::Duration::from_secs(12 * 60));
    match name {
        "stopped" => {
            v.stopped();
            v.activity.clear();
        }
        "running" => {}
        "unpaired" => {
            v.paired = None;
            v.run = RunState::Starting;
            v.pairing_code = Some("482913".into());
            v.doing = None;
        }
        "error" => {
            v.error = Some(Banner {
                time: "11:42".into(),
                text: "The model server didn't answer. Retrying every 5 s.".into(),
                no_mod: false,
            });
        }
        "activity" => ui.activity_open = true,
        "model" => ui.page = Page::Model,
        "model-missing-key" => {
            // The model in use is Claude's and its key isn't set: Start is off and Model & keys says what to do.
            ui.page = Page::Model;
            v.stopped();
            v.activity.clear();
            let o = &mut v.overview;
            o.active_profile = "claude-sonnet".into();
            o.active_provider_id = "claude".into();
            o.active_provider = "Claude API".into();
            o.active_model = "sonnet".into();
            o.server = None;
            ui.provider = "claude".into();
        }
        // An OpenAI-compatible API (OpenRouter) is set up, its key saved and one of its models in use.
        "model-openai" | "model-openai-actions" => {
            ui.page = Page::Model;
            let o = &mut v.overview;
            o.active_profile = "openai-openai-gpt-5-mini".into();
            o.active_provider_id = "openai".into();
            o.active_provider = "OpenAI-compatible API".into();
            o.active_model = "openai/gpt-5-mini".into();
            o.server = Some(ServerView {
                backend: Backend::Openai,
                local_api: Default::default(),
                url: "https://openrouter.ai/api/v1".into(),
                model: "openai/gpt-5-mini".into(),
                context: 128000,
                think: false,
                effort: Some("medium".into()),
            });
            o.openai = o.server.clone();
            o.providers.retain(|p| p.id != "openai");
            o.providers.insert(
                1,
                ProviderView {
                    id: "openai".into(),
                    label: "OpenAI-compatible API".into(),
                    models: vec![
                        model("openai-openai-gpt-5-mini", "openai/gpt-5-mini", true),
                        model(
                            "openai-anthropic-claude-sonnet-4-5",
                            "anthropic/claude-sonnet-4.5",
                            false,
                        ),
                        model(
                            "openai-google-gemini-2-5-pro",
                            "google/gemini-2.5-pro",
                            false,
                        ),
                    ],
                    unavailable: None,
                },
            );
            o.keys.retain(|(s, _)| *s != Slot::Openai);
            o.keys.push((Slot::Openai, KeyState::Saved));
            ui.provider = "openai".into();
            ui.openai = crate::openai::OpenaiForm::from_view(o.openai.as_ref().unwrap());
            ui.openai.models = vec![
                "anthropic/claude-sonnet-4.5".into(),
                "google/gemini-2.5-pro".into(),
                "openai/gpt-5-mini".into(),
            ];
            if name == "model-openai-actions" {
                ui.scroll_to = Some("openai-actions".into());
            }
        }
        // A coding CLI's model in use with a level of its own: Codex's Luna at High, DeepSeek through OpenCode.
        "model-effort" | "model-effort-opencode" => {
            ui.page = Page::Model;
            let (id, label, name, of, levels, default) = if name == "model-effort" {
                (
                    "codex",
                    "Codex",
                    "codex-gpt-6-luna",
                    "gpt-6-luna",
                    &["low", "medium", "high", "xhigh", "max"][..],
                    Some("medium"),
                )
            } else {
                (
                    "opencode",
                    "OpenCode",
                    "opencode-deepseek-v4-flash",
                    "deepseek/deepseek-v4-flash",
                    &["low", "medium", "high", "max"][..],
                    None,
                )
            };
            let mut picked = model(name, of, true);
            picked.effort = EffortChoice {
                levels: levels
                    .iter()
                    .map(|l| Level {
                        id: (*l).into(),
                        hint: None,
                    })
                    .collect(),
                default: default.map(String::from),
                own: Some("high".into()),
                line: None,
            };
            let o = &mut v.overview;
            o.active_profile = name.into();
            o.active_provider_id = id.into();
            o.active_provider = label.into();
            o.active_model = of.into();
            o.server = None;
            o.think = None;
            for f in &mut v.found {
                f.present |= f.label == label;
            }
            o.providers.retain(|p| p.id != id);
            o.providers.push(ProviderView {
                id: id.into(),
                label: label.into(),
                models: vec![picked],
                unavailable: None,
            });
            ui.provider = id.into();
        }
        // The provider list open, with the greyed OpenAI-compatible entry (nothing set up for it yet).
        "model-providers-open" => {
            ui.page = Page::Model;
            ui.open_dropdown = Some("provider".into());
        }
        // OpenCode installed, one provider signed in to in its own home, a terminal available.
        "model-opencode" => {
            use ai_engineer::opencode_api::Integration;
            ui.page = Page::Model;
            let int = |id: &str, name: &str, key_ok: bool, connected: bool| Integration {
                id: id.into(),
                name: name.into(),
                key_ok,
                connected,
            };
            v.opencode = OpenCodeInfo {
                installed: true,
                signed: vec![("openrouter".into(), "OpenRouter".into())],
                has_terminal: true,
                integrations: vec![
                    int("opencode", "OpenCode", true, false),
                    int("opencode-go", "OpenCode Go", true, false),
                    int("anthropic", "Anthropic", true, false),
                    int("openai", "OpenAI", true, false),
                    int("openrouter", "OpenRouter", true, true),
                    int("cloud-x", "Cloud X", false, false),
                ],
            };
            ui.oc_provider = "opencode-go".into();
            ui.scroll_to = Some("opencode".into());
        }
        "claude-key" => {
            ui.page = Page::Model;
            ui.claude_key_open = true;
            ui.provider = "claude".into();
        }
        "settings" => {
            ui.page = Page::Settings;
            v.factorio = Some(FactorioFound {
                source: "Steam · Flatpak".into(),
                path: "~/.var/app/com.valvesoftware.Steam/.factorio/config/config.ini".into(),
                host: "127.0.0.1".into(),
                port: 27015,
                password: "fixture".into(),
            });
        }
        // Three saved games, the second in use: connected, or not to be reached.
        "games" | "games-unreachable" => {
            ui.page = Page::Settings;
            let game = |name: &str, address: &str, chosen| ai_engineer::commands::SavedGame {
                name: name.into(),
                address: address.into(),
                chosen,
            };
            v.overview.game = Some(("10.0.0.12".into(), 27015));
            v.overview.games = vec![
                game("This PC", "127.0.0.1:27015", false),
                game("Ana's game", "10.0.0.12:27015", true),
                game("Server", "factory.example.net:27015", false),
            ];
            // (Not connected: the Game connection section stands open.)
            v.game = GameLink::Disconnected;
            if name == "games-unreachable" {
                ui.page = Page::Status;
                v.run = RunState::Starting;
                v.game = GameLink::Waiting;
                v.paired = None;
                v.doing = None;
                v.waiting = Some((
                    "\"Ana's game\" (10.0.0.12:27015)".into(),
                    engineer_core::rcon::NOT_HOSTING.into(),
                    None,
                ));
            }
        }
        "logs" => {
            ui.page = Page::Logs;
            // (A tool call of a hundred steps: no space to wrap at.)
            let steps = r#"{"action":"pick_up","x":217.5,"y":-453.5},"#.repeat(20);
            for n in 1..=2 {
                v.logs.push(format!(
                    r#"[17:10:12]   tool queue {{"action":"add","args":{{"steps":[{steps}]}},"title":"Pick up the machines {n}/2"}}"#
                ));
                v.logs.push("[17:10:14]   first words after 23.5s".into());
            }
        }
        // Three engineers of one owner, one in each state, with their own lines and the app's in one log.
        "engineers" | "engineers-logs" | "engineers-models" => {
            use ai_engineer::events::{EngineerRow, EngineerState};
            let row = |id, number, name: &str, state, doing: &str| EngineerRow {
                id,
                number,
                name: name.into(),
                state,
                doing: doing.into(),
                // (The second has a model of its own; the others follow the default.)
                model: if id == 2 {
                    "claude-sonnet"
                } else {
                    "local-qwen3"
                }
                .into(),
                model_label: if id == 2 { "Claude Sonnet" } else { "qwen3:4b" }.into(),
                own_model: id == 2,
                switching: None,
            };
            v.engineers = vec![
                row(
                    1,
                    1,
                    "Nayfall's engineer",
                    EngineerState::Busy,
                    "Mining gold-stromatolite near (44, 87)",
                ),
                row(
                    2,
                    2,
                    "Beta",
                    EngineerState::Waiting,
                    "Placing a stone furnace",
                ),
                row(3, 3, "Gamma", EngineerState::Idle, ""),
            ];
            v.doing = Some("Mining gold-stromatolite near (44, 87)".into());
            v.logs = vec![
                "[10:10:01] Connected to Factorio at 127.0.0.1:27015".into(),
                "[10:10:08] Paired with Nayfall (save a9840dba-0). Say hi with /ai in game.".into(),
                "[10:10:09] engineer #1 Nayfall's engineer (id 1) is here".into(),
                "[10:15:32] engineer #2 Beta (id 2) is here".into(),
                "[10:15:38] #1 Nayfall's engineer (id 1): woken by job_failed".into(),
                "[10:15:38] #1 Nayfall's engineer (id 1):   job_failed: placing stone-furnace -> blocked by wooden-chest".into(),
                "[10:15:44] #1 Nayfall's engineer (id 1):   tool place {\"item\":\"stone-furnace\",\"x\":34,\"y\":34}".into(),
                "[10:15:49] #2 Beta (id 2): woken by job_done".into(),
                "[10:15:51] #2 Beta (id 2):   tool craft {\"recipe\":\"iron-gear-wheel\",\"count\":10}".into(),
                "[10:17:08] model: opencode-opencode-deepseek-v4.1-flash-free chosen in game; switching as each turn ends".into(),
                "[10:17:09] #1 Nayfall's engineer (id 1): model: now OpenCode (deepseek-v4.1-flash-free) (coding CLI)".into(),
                "[10:17:09] #2 Beta (id 2): model: now OpenCode (deepseek-v4.1-flash-free) (coding CLI)".into(),
                "[10:17:30] #1 Nayfall's engineer (id 1): error: OpenCode failed: Free usage limit reached.".into(),
                "[10:21:24] #2 Beta (id 2): [Your owner says] Hello".into(),
                "[10:21:26] #2 Beta (id 2): error: OpenCode failed: Free usage limit reached.".into(),
                "[10:22:01] #3 Gamma (id 3): woken by research_finished".into(),
            ];
            v.activity = vec![
                "[10:21:24] #2 Beta (id 2): [Your owner says] Hello".into(),
                "[10:21:26] #2 Beta (id 2): error: OpenCode failed: Free usage limit reached."
                    .into(),
                "[10:22:01] #3 Gamma (id 3): woken by research_finished".into(),
                "[10:22:05] #1 Nayfall's engineer (id 1): job done: mine gold-stromatolite x10"
                    .into(),
            ];
            if name == "engineers-models" {
                ui.page = Page::Model;
            }
            if name == "engineers-logs" {
                ui.page = Page::Logs;
                ui.log_filter = LogFilter::Engineer(2);
            }
        }
        // A newer release is offered and this copy can install it; and the same once it is saved and checked.
        "update" | "update-ready" => {
            ui.page = Page::Settings;
            let newer = shifted_version(1);
            v.self_update = SelfUpdate {
                off: None,
                available: Some(newer.clone()),
                restart: (name == "update-ready").then(|| {
                    format!("/home/player/Apps/AI-Engineer-{newer}-x86_64.AppImage").into()
                }),
            };
        }
        // The Factorio mod card: the installed mod is older than the app's (needs updating), or the same; or another build of
        // this version with Factorio open.
        "mod" | "mod-current" | "mod-open" => {
            ui.page = Page::Settings;
            let app = engineer_core::VERSION.to_string();
            v.mod_status = Some(engineer_core::modinstall::Status {
                dir: "/home/player/.factorio/mods".into(),
                dir_exists: true,
                installed: vec![if name == "mod" {
                    "0.2.30".into()
                } else {
                    app.clone()
                }],
                enabled: Some(true),
                app,
                pinned: None,
                other_build: name == "mod-open",
                running: name == "mod-open",
                leftover: (name == "mod-open")
                    .then(|| {
                        format!(
                            ".aie-old-{}-ai-engineer-nayfall_{}.zip",
                            "0a".repeat(16),
                            engineer_core::VERSION
                        )
                    })
                    .into_iter()
                    .collect(),
            });
        }
        "wizard1" | "wizard2" | "wizard3" | "wizard4" | "wizard-openai" => {
            v.stopped();
            v.overview.needs_setup = true;
            v.overview.configured = false;
            v.overview.active_profile.clear();
            v.factorio = Some(FactorioFound {
                source: "Steam · Flatpak".into(),
                path: "~/.var/app/com.valvesoftware.Steam/.factorio/config/config.ini".into(),
                host: "127.0.0.1".into(),
                port: 27015,
                password: "fixture-password".into(),
            });
            let mut w = Wizard::new(&v);
            w.password = "fixture-password".into();
            w.model = "qwen3:4b".into();
            w.step = match name {
                "wizard1" => 0,
                "wizard2" | "wizard-openai" => 1,
                "wizard3" => 2,
                _ => 3,
            };
            if name == "wizard-openai" {
                // The API step with a model list already asked (what "Load models" fills in).
                w.brain = crate::wizard::BrainKind::Openai;
                w.openai.url = "https://openrouter.ai/api/v1".into();
                w.openai.model = "openai/gpt-5-mini".into();
                w.openai.models = vec![
                    "anthropic/claude-sonnet-4.5".into(),
                    "google/gemini-2.5-pro".into(),
                    "openai/gpt-5-mini".into(),
                ];
                w.openai.effort = 2;
            }
            ui.wizard = Some(w);
        }
        _ => return None,
    }
    Some((v, ui))
}

/// The scenario named by `--fixture <name>` or `AIE_UI_FIXTURE`, if any (the argument is for launchers that clean the
/// environment, like @pilot's capture script).
pub fn from_env() -> Option<(String, ViewState, UiState)> {
    let name = arg_value("--fixture", "AIE_UI_FIXTURE")?;
    let (v, ui) = fixture(&name).unwrap_or_else(|| {
        eprintln!(
            "AIE_UI_FIXTURE={name}: no such scenario (one of: {})",
            SCENARIOS.join(", ")
        );
        std::process::exit(2)
    });
    let mut ui = ui;
    // `--log-filter all|general|<engineer number>`: the Logs page's selector, for captures.
    if let Some(f) = arg_value("--log-filter", "AIE_UI_LOG_FILTER") {
        ui.log_filter = match f.as_str() {
            "all" => LogFilter::All,
            "general" => LogFilter::General,
            n => match n
                .parse::<i64>()
                .ok()
                .and_then(|n| v.log_engineers().into_iter().find(|(_, num, _)| *num == n))
            {
                Some((id, _, _)) => LogFilter::Engineer(id),
                None => {
                    eprintln!(
                        "--log-filter {n}: all, general, or the number of an engineer in the log"
                    );
                    std::process::exit(2)
                }
            },
        };
    }
    if let Some(a) = arg_value("--scroll-to", "AIE_UI_SCROLL_TO") {
        ui.scroll_to = Some(a);
    }
    if let Some(d) = arg_value("--open-dropdown", "AIE_UI_OPEN_DROPDOWN") {
        ui.open_dropdown = Some(d);
    }
    if let Some(page) = arg_value("--page", "AIE_UI_PAGE") {
        ui.page = match page.as_str() {
            "status" => Page::Status,
            "model" => Page::Model,
            "settings" => Page::Settings,
            "logs" => Page::Logs,
            other => {
                eprintln!("--page {other}: one of status, model, settings, logs");
                std::process::exit(2)
            }
        };
    }
    Some((name, v, ui))
}

/// `--name value`, `--name=value`, or the environment variable.
pub fn arg_value(arg: &str, var: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    args.iter()
        .position(|a| a == arg)
        .and_then(|i| args.get(i + 1).cloned())
        .or_else(|| {
            args.iter()
                .find_map(|a| a.strip_prefix(&format!("{arg}=")).map(String::from))
        })
        .or_else(|| std::env::var(var).ok())
        .filter(|v| !v.is_empty())
}

/// The running version with its patch number moved by `by` (for the update fixtures: a newer and an older one).
fn shifted_version(by: i64) -> String {
    let mut parts: Vec<String> = engineer_core::VERSION
        .split('.')
        .map(String::from)
        .collect();
    if let Some(last) = parts.last_mut() {
        let n: i64 = last.parse().unwrap_or(0);
        *last = (n + by).max(0).to_string();
    }
    parts.join(".")
}
