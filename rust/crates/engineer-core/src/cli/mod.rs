//! Coding CLIs (Claude Code, Codex, OpenCode) as the engineer: locked-down headless runs over a local MCP server.
pub mod backends;
pub mod driver;
#[cfg(windows)]
mod job_windows;
pub mod mcp;
pub mod proc;
pub mod resolve;
