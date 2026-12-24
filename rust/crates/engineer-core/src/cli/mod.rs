//! Coding CLIs (Claude Code, Codex, OpenCode) as the engineer: locked-down headless runs over a local MCP server.
pub mod auth;
pub mod backends;
pub mod driver;
pub mod events;
#[cfg(windows)]
mod job_windows;
pub mod mcp;
pub mod owner_keys;
pub mod proc;
pub mod resolve;
