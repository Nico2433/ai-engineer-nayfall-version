//! The host supervisor against a fake mod speaking protocol 7: two engineers of one owner (ids 11 and 12, as the roster lists
//! them), each with its own scope, conversation and runner, one local model server with one slot.
use crate::supervisor::*;
use async_trait::async_trait;
use engineer_core::agent::{AgentConfig, ToolResult, format_of};
use engineer_core::api::{ApiError, MessagesApi, Signal};
use engineer_core::config::LocalModel;
use engineer_core::game::{
    Bridge, EngineerGame, Game, Poll, PollItem, PollOptions, Roster, RosterEntry, WorldReply,
};
use engineer_core::inference::QueueSet;
use engineer_core::runner::{Backend, CatalogEntry, ProfileSwitcher};
use engineer_core::tips::Tip;
use engineer_core::tools::Catalog;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use tokio::sync::Notify;

// --- a model per engineer -----------------------------------------------------

use crate::supervisor::Who;

mod choice_tests;
mod hosting_tests;
mod legacy_tests;
mod per_engineer_tests;
mod rig_tests;
mod saved_tests;
use rig_tests::*;
