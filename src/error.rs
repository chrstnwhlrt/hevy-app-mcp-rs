//! Typed, user-actionable errors used across the crate.
//!
//! Errors are split into two layers:
//! * [`ConfigError`] — anything that prevents the server from starting
//!   (bad config file, missing API key, unreadable path).
//! * [`HevyError`] — anything that can go wrong talking to the Hevy REST API
//!   at runtime. These are mapped into rich `rmcp::ErrorData` responses so
//!   that LLM clients receive actionable diagnostics.

use std::path::PathBuf;

use thiserror::Error;

/// Errors that can occur while resolving / loading configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("config file not found; tried {searched:?}")]
    NotFound { searched: Vec<PathBuf> },

    #[error("failed to read config file {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to parse TOML config at {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    /// No `[accounts.<name>]` tables are present in the config file.
    /// Every config needs at least one account.
    #[error("no accounts configured — add at least one `[accounts.<name>]` table")]
    NoAccounts,

    /// An account name is the empty string (only possible via a TOML
    /// quoted empty key, but we reject it for clarity).
    #[error("account name {name:?} is invalid — names must be non-empty")]
    InvalidAccountName { name: String },

    #[error("account {account:?}: missing `api_key`")]
    MissingApiKey { account: String },

    /// Key is syntactically present but contains characters HTTP headers
    /// forbid (newlines, NULs, etc.). Common cause: copy-paste with a
    /// trailing `\n` stuck to the value.
    #[error(
        "account {account:?}: `api_key` contains characters that are not permitted in an HTTP header \
         value — check for stray newlines or control characters"
    )]
    InvalidApiKey { account: String },

    #[error("invalid base URL `{url}`: {source}")]
    InvalidBaseUrl {
        url: String,
        #[source]
        source: url::ParseError,
    },

    /// Syntactically parseable URL with a scheme we don't support. We
    /// refuse early so the user doesn't discover the problem only on the
    /// first request.
    #[error(
        "unsupported base URL scheme `{scheme}` for `{url}` — \
         only `http` and `https` are supported"
    )]
    UnsupportedBaseUrlScheme { url: String, scheme: String },
}

/// Errors that can occur while interacting with the Hevy API.
#[derive(Debug, Error)]
pub enum HevyError {
    #[error("HTTP transport error: {0}")]
    Transport(#[from] reqwest::Error),

    #[error("failed to serialize request body: {0}")]
    Serialize(#[source] serde_json::Error),

    #[error("failed to deserialize response body: {0}")]
    Deserialize(#[source] serde_json::Error),

    #[error("Hevy API returned HTTP {status}: {message}")]
    Api {
        status: u16,
        message: String,
        /// Raw response body (truncated) if available — useful for debugging.
        body: Option<String>,
    },

    /// Rate limit hit, and no (or an unreadable) `Retry-After` header was
    /// attached. The LLM should wait a few seconds and retry the same call.
    #[error(
        "Hevy API rate limit exceeded (HTTP 429); retries exhausted — try again in a few seconds"
    )]
    RateLimited,

    /// Rate limit hit with an explicit server-suggested cooldown. The LLM
    /// should ideally wait at least `retry_after_secs` before retrying.
    #[error(
        "Hevy API rate limit exceeded (HTTP 429); retries exhausted — try again after ~{retry_after_secs} seconds"
    )]
    RateLimitedRetryAfter { retry_after_secs: u64 },

    #[error("request timed out after {elapsed_ms}ms")]
    Timeout { elapsed_ms: u128 },

    /// The server announced a response body larger than our defensive
    /// ceiling. We refuse to buffer it so a misbehaving or compromised
    /// upstream can't exhaust memory.
    #[error("response body of {bytes} bytes exceeds the {cap} byte cap")]
    ResponseTooLarge { bytes: u64, cap: u64 },

    #[error("invalid input: {0}")]
    InvalidInput(String),
}

impl HevyError {
    /// Convenience constructor for invalid-input errors so call sites read tersely.
    pub fn invalid_input(msg: impl Into<String>) -> Self {
        Self::InvalidInput(msg.into())
    }

    /// Map into an `rmcp::ErrorData` so tool handlers can `?`-return.
    ///
    /// The message is kept short and user-actionable; the technical detail is
    /// attached as structured `data` so the LLM client can surface it if
    /// helpful without polluting the summary.
    #[must_use]
    pub fn into_mcp_error(self) -> rmcp::ErrorData {
        let (code, message) = match &self {
            Self::InvalidInput(_) => (rmcp::model::ErrorCode::INVALID_PARAMS, self.to_string()),
            // 404 is almost always a client error (bad ID) — surface it as such
            // so the LLM retries with a valid ID instead of giving up.
            Self::Api { status: 404, .. } => {
                (rmcp::model::ErrorCode::INVALID_PARAMS, self.to_string())
            }
            _ => (rmcp::model::ErrorCode::INTERNAL_ERROR, self.to_string()),
        };

        let mut data = serde_json::json!({
            "kind": self.kind(),
            "detail": format!("{self:#}"),
        });
        // Surface retry-after as a machine-readable field so the LLM can
        // act on it without regex-ing the message.
        if let Self::RateLimitedRetryAfter { retry_after_secs } = &self {
            data["retry_after_seconds"] = (*retry_after_secs).into();
        }

        rmcp::ErrorData::new(code, message, Some(data))
    }

    const fn kind(&self) -> &'static str {
        match self {
            Self::Transport(_) => "transport",
            Self::Serialize(_) => "serialize",
            Self::Deserialize(_) => "deserialize",
            Self::Api { .. } => "api",
            Self::RateLimited | Self::RateLimitedRetryAfter { .. } => "rate_limited",
            Self::Timeout { .. } => "timeout",
            Self::ResponseTooLarge { .. } => "response_too_large",
            Self::InvalidInput(_) => "invalid_input",
        }
    }
}

/// Shorthand result type used throughout the crate.
pub type HevyResult<T> = Result<T, HevyError>;
