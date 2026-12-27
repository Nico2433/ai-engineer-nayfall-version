//! The AI Engineer app's front-end layer: the console's subcommands and run loop, and what the desktop window shares with
//! them (events, commands). The core is `engineer-core`.
pub mod appcmd;
#[cfg(test)]
mod appcmd_tests;
pub mod cmd;
pub mod commands;
#[cfg(test)]
mod commands_tests;
pub mod console;
pub mod events;
pub mod games;
pub mod host;
pub mod opencode;
pub mod opencode_api;
pub mod session;
#[cfg(test)]
mod session_tests;
pub mod supervisor;
#[cfg(test)]
mod supervisor_tests;
pub mod updating;
#[cfg(test)]
mod updating_tests;
