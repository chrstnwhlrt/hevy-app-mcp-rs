//! MCP server layer: composes domain-specific tool routers into a single
//! [`Server`] handler.

pub mod server;
pub mod tools;

pub use server::Server;
