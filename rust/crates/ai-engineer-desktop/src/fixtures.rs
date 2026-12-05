//! Synthetic states for `AIE_UI_FIXTURE=<scenario>`: the window renders one of them with no core behind it (no config, no
//! game, no tray, no network), so what is on screen is the same on every run. For tests and for @pilot's captures.
use crate::model::*;
use crate::ui::UiState;
use crate::wizard::Wizard;
use ai_engineer::commands::{KeyState, ModelView, Overview, ProviderView, ServerView};
use engineer_core::config::Backend;
use engineer_core::credentials::Slot;
use engineer_core::settings::UpdatePolicy;

pub const SCENARIOS: [&str; 23] = [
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
    "wizard-openai",
    "claude-key",
    "settings",
    "logs",
    "wizard1",
    "wizard2",
    "wizard3",
    "wizard4",
    "update",
    "update-ready",
    "mod",
    "mod-current",
];

fn model(name: &str, model: &str, saved: bool) -> ModelView {
    ModelView {
        name: name.into(),
        model: model.into(),
        label: model.into(),
        saved,
    }
}

/// The overview of an install that has no settings yet (the window's first frame, before the core answers).
pub fn empty_overview() -> Overview {
    let mut o = overview();
    o.configured = false;
    o.needs_setup = true;
    o.active_profile.clear();
    o.active_provider_id.clear();
    o.active_provider.clear();
    o.active_model.clear();
    o.providers = vec![ProviderView {
        id: "claude".into(),
        label: "Claude API".into(),
        models: vec![],
        unavailable: Some("needs an API key".into()),
    }];
    o.keys = vec![];
    o.game = None;
    o.server = None;
    o.openai = None;
    o.cheats = None;
    o.think = None;
    o
}

fn overview() -> Overview {
    Overview {
        configured: true,
        config_path: "/fixture/config.json".into(),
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
        humor: 2,
        effort: "medium".into(),
        cheats: Some(false),
        think: Some(true),
        server: Some(ServerView {
            backend: Backend::Local,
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
    let mut v = ViewState::new("0.2.19", overview());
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
    v.found = vec![
        Found {
            label: "Ollama".into(),
            present: true,
        },
        Found {
            label: "llama-server".into(),
            present: false,
        },
        Found {
            label: "Codex".into(),
            present: true,
        },
        Found {
            label: "OpenCode".into(),
            present: false,
        },
    ];
    v
}

/// The state and the page of a scenario (None: no such scenario).
pub fn fixture(name: &str) -> Option<(ViewState, UiState)> {
    let mut ui = UiState::new();
    let mut v = running();
    v.update = Some("Up to date (0.2.19).".into());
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
        "logs" => ui.page = Page::Logs,
        // A newer release is offered and this copy can install it; and the same once it is downloaded and checked.
        "update" | "update-ready" => {
            ui.page = Page::Settings;
            v.self_update = SelfUpdate {
                off: None,
                available: Some("0.2.20".into()),
                staged: (name == "update-ready").then(|| "update 0.2.20".into()),
                previous: Some("0.2.18".into()),
                restart: None,
                interrupted: false,
            };
        }
        // The Factorio mod card: the installed mod is older than the app's (needs updating), or the same.
        "mod" | "mod-current" => {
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
    let args: Vec<String> = std::env::args().skip(1).collect();
    let from_arg = args
        .iter()
        .position(|a| a == "--fixture")
        .and_then(|i| args.get(i + 1).cloned())
        .or_else(|| {
            args.iter()
                .find_map(|a| a.strip_prefix("--fixture=").map(String::from))
        });
    let name = from_arg
        .or_else(|| std::env::var("AIE_UI_FIXTURE").ok())
        .filter(|n| !n.is_empty())?;
    let (v, ui) = fixture(&name).unwrap_or_else(|| {
        eprintln!(
            "AIE_UI_FIXTURE={name}: no such scenario (one of: {})",
            SCENARIOS.join(", ")
        );
        std::process::exit(2)
    });
    let mut ui = ui;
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
fn arg_value(arg: &str, var: &str) -> Option<String> {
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
