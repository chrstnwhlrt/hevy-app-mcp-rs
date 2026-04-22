//! One module per Hevy API domain.
//!
//! Each module contributes a sub-router to the top-level
//! [`crate::mcp::Server`] via the `#[tool_router]` macro — the routers
//! are then merged with `+` in [`crate::mcp::Server::new`].

pub mod body_measurements;
pub mod exercise_history;
pub mod exercise_templates;
pub mod routine_folders;
pub mod routines;
pub mod user;
pub mod util;
pub mod workouts;
