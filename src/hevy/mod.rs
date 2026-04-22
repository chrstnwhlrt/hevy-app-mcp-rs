//! The Hevy REST API client layer.
//!
//! Sub-modules:
//! * [`models`] — typed request/response shapes.
//! * [`client`] — [`HevyClient`], an async `reqwest`-based API client.

pub mod client;
pub mod models;

pub use client::HevyClient;
