//! The models the owner can choose from and switching between them, from the saved settings (what is installed on the
//! machine is `detect`'s). `Profiles` builds the runner's `ProfileSwitcher`.
use crate::agent::{AgentConfig, format_of};
use crate::anthropic::AnthropicApi;
use crate::api::MessagesApi;
use crate::config::*;
use crate::credentials::{Env, Slot};
use crate::detect::{Detection, LOCAL_ENGINES};
use crate::openai::OpenAiApi;
use crate::profiles::{
    active_name, as_active, attach, claude_name, detected_name, endpoint_detected_name, is_claude,
    label_of, materialize, model_alias, safe_model, slug, stored_key, token_like, unique_name,
};
pub use crate::runner::SavedChange;
use crate::runner::{Backend as Ready, CatalogEntry, ProfileSwitcher};
use crate::secret::Secret;
use async_trait::async_trait;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

mod backend;
mod list;
mod live;
pub use backend::*;
pub use list::*;
pub use live::*;

#[cfg(test)]
mod local_limits_tests;

#[cfg(test)]
mod reload_saved_tests;
