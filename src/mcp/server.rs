//! MCP server state and lifecycle.
//!
//! The server composes one [`ToolRouter`] per domain (workouts, routines,
//! exercise templates, etc.) so each domain lives in its own file without
//! giant match statements. Routers are merged with the `+` operator that
//! rmcp implements on [`ToolRouter`].
//!
//! Multi-account: each configured Hevy account gets its own
//! [`HevyClient`]. Tool handlers receive an optional `account` argument
//! which is resolved against the client map via [`Server::client_for`].

use std::collections::BTreeMap;

use rmcp::{
    ServerHandler,
    handler::server::router::tool::ToolRouter,
    model::{Implementation, ServerCapabilities, ServerInfo},
    tool_handler,
};

use crate::{
    config::Config,
    error::{HevyError, HevyResult},
    hevy::{HevyClient, client::HevyTransport},
};

/// Runtime state shared by every tool call.
///
/// Clone-cheap: each inner `HevyClient` wraps an `Arc<reqwest::Client>`
/// and the router is backed by reference-counted slots too.
#[derive(Clone)]
pub struct Server {
    /// One client per configured account, keyed by account name. Sorted
    /// (`BTreeMap`) so error messages listing configured accounts come
    /// back in a stable order.
    pub(crate) clients: BTreeMap<String, HevyClient>,
    pub(crate) tool_router: ToolRouter<Self>,
}

impl Server {
    /// Build a server from a fully-validated [`Config`]. One
    /// [`HevyClient`] is constructed per configured account, all sharing
    /// the same HTTP stack.
    ///
    /// # Errors
    ///
    /// Returns [`HevyError::Transport`] if the underlying HTTP client
    /// cannot be constructed for any account (TLS backend init, bad
    /// default headers).
    pub fn new(config: &Config) -> HevyResult<Self> {
        // One transport shared across every account: the connection
        // pool, retry budget and concurrency semaphore all live there,
        // so `max_concurrent_requests` is a **global** ceiling rather
        // than a per-account one.
        let transport = HevyTransport::new(&config.http)?;
        let mut clients = BTreeMap::new();
        for (name, account) in &config.accounts {
            let client =
                HevyClient::new(std::sync::Arc::clone(&transport), account.api_key.clone());
            clients.insert(name.clone(), client);
        }

        let tool_router = Self::workouts_router()
            + Self::routines_router()
            + Self::exercise_templates_router()
            + Self::routine_folders_router()
            + Self::exercise_history_router()
            + Self::body_measurements_router()
            + Self::user_router();

        Ok(Self {
            clients,
            tool_router,
        })
    }

    /// Build a server from a pre-constructed `(name, client)` map.
    /// Primarily for the integration test harness, which wants direct
    /// control over the `HevyClient` used for each account.
    #[must_use]
    pub fn from_clients(clients: BTreeMap<String, HevyClient>) -> Self {
        let tool_router = Self::workouts_router()
            + Self::routines_router()
            + Self::exercise_templates_router()
            + Self::routine_folders_router()
            + Self::exercise_history_router()
            + Self::body_measurements_router()
            + Self::user_router();

        Self {
            clients,
            tool_router,
        }
    }

    /// Read-only access to the composed tool router.
    ///
    /// Useful for introspection (e.g. logging the registered tool names at
    /// startup) and for schema-level tests.
    #[must_use]
    pub const fn tools(&self) -> &ToolRouter<Self> {
        &self.tool_router
    }

    /// Resolve the caller's `account` argument against the client map.
    ///
    /// * `Some(name)` → direct lookup, error if not configured.
    /// * `None` and exactly one account configured → that account.
    /// * `None` with multiple accounts → error asking the caller to
    ///   pick one.
    ///
    /// # Errors
    ///
    /// Returns [`HevyError::InvalidInput`] describing the configured
    /// accounts. Callers typically `?`-propagate to `rmcp::ErrorData`
    /// via `HevyError::into_mcp_error`.
    pub(crate) fn client_for(&self, account: Option<&str>) -> HevyResult<&HevyClient> {
        if let Some(name) = account {
            return self.clients.get(name).ok_or_else(|| {
                HevyError::invalid_input(format!(
                    "unknown account {:?} — configured accounts: [{}]",
                    name,
                    self.account_names().join(", ")
                ))
            });
        }

        // No account requested. Auto-select if exactly one is
        // configured; otherwise demand an explicit choice.
        let mut iter = self.clients.iter();
        match (iter.next(), iter.next()) {
            (Some((_, client)), None) => Ok(client),
            (Some(_), Some(_)) => Err(HevyError::invalid_input(format!(
                "multiple accounts configured — specify `account` explicitly; \
                 known accounts: [{}]",
                self.account_names().join(", ")
            ))),
            // `Config::load` rejects empty-account configs before they
            // reach us, so this branch is unreachable in practice.
            (None, _) => Err(HevyError::invalid_input(
                "no accounts configured — add at least one `[accounts.<name>]` entry",
            )),
        }
    }

    /// List of configured account names in sorted order. Used only in
    /// error messages.
    fn account_names(&self) -> Vec<String> {
        self.clients.keys().cloned().collect()
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerInfo {
        // We intentionally don't pin a `ProtocolVersion` here — rmcp's
        // default matches the spec version it was built against, and
        // overriding it forces clients onto that exact wire version.
        ServerInfo::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::from_build_env())
            .with_instructions(INSTRUCTIONS.to_owned())
    }
}

const INSTRUCTIONS: &str = "\
Hevy App MCP server — manage and query your Hevy workouts, routines, \
exercise templates, folders, exercise history, body measurements, and \
user info.

Multi-account: every tool accepts an optional `account` argument. \
If only one account is configured it may be omitted; with more than one \
it must name the target account.

Conventions:
- Units: weight in kilograms, distance in meters, duration in seconds.
- Timestamps: ISO 8601 with timezone (e.g. 2024-08-14T12:00:00Z).
- Body-measurement dates: YYYY-MM-DD.
- Pagination: most list tools accept `page` (1-based) and `page_size` \
(each endpoint caps differently; exercise templates 100, everything else 10).
- IDs: workouts, routines and exercise templates use string IDs; \
routine folders use integer IDs.
- Sets: `set_type` is one of `warmup`, `normal`, `failure`, `dropset`.
- RPE (Rating of Perceived Exertion) accepts only 6, 7, 7.5, 8, 8.5, 9, 9.5, 10.
- Supersets: exercises sharing the same integer `superset_id` form one group.
- Update vs patch: `update_*` tools replace every field (any metric you \
omit becomes null). `upsert_body_measurement` and `patch_routine` merge on \
top of the existing record instead — prefer those for partial edits.";
