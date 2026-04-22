//! Library entry point.
//!
//! The crate is split into three layers:
//!
//! * [`hevy`] — the Hevy REST client (thin, typed `reqwest` wrapper).
//! * [`mcp`] — the MCP server that exposes Hevy functionality as
//!   LLM-ergonomic tools.
//! * [`config`] / [`error`] — shared plumbing.
//!
//! Binary callers typically only need [`Config`], [`HevyClient`] and
//! [`mcp::Server`].

pub mod config;
pub mod error;
pub mod hevy;
pub mod mcp;

pub use config::Config;
pub use error::{ConfigError, HevyError, HevyResult};
pub use hevy::HevyClient;
pub use mcp::Server;
