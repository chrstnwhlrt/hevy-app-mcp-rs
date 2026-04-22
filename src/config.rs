//! Configuration loading.
//!
//! The configuration lives in a regular Linux-style TOML file. Resolution
//! order:
//!
//! 1. Explicit `--config <path>` CLI argument.
//! 2. `$HEVY_MCP_CONFIG` environment variable.
//! 3. `$XDG_CONFIG_HOME/hevy-app-mcp/config.toml`
//!    (typically `~/.config/hevy-app-mcp/config.toml` on Linux).
//! 4. `$HOME/.config/hevy-app-mcp/config.toml` as a fallback.
//!
//! Accounts are keyed by name inside an `[accounts.<name>]` table. Every
//! account needs at minimum an `api_key`. Tool calls may pass an optional
//! `account` argument — omitted calls resolve to the single configured
//! account if there's exactly one, otherwise the caller must name one
//! explicitly.
//!
//! Example `config.toml`:
//!
//! ```toml
//! [accounts.main]
//! api_key = "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"
//!
//! [accounts.work]
//! api_key = "yyyyyyyy-yyyy-yyyy-yyyy-yyyyyyyyyyyy"
//!
//! [http]
//! base_url                = "https://api.hevyapp.com"
//! timeout_seconds         = 30
//! max_retries             = 3
//! user_agent              = "hevy-app-mcp/0.1"
//! max_concurrent_requests = 16
//! ```
//!
//! `[http]` is global — every account shares the same HTTP stack.

use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
    time::Duration,
};

use directories::ProjectDirs;
use secrecy::SecretString;
use serde::Deserialize;
use url::Url;

use crate::error::ConfigError;

pub const QUALIFIER: &str = "dev";
pub const ORGANIZATION: &str = "hevy-app-mcp";
pub const APPLICATION: &str = "hevy-app-mcp";
pub const CONFIG_FILE: &str = "config.toml";

pub const DEFAULT_BASE_URL: &str = "https://api.hevyapp.com";
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 30;
pub const DEFAULT_MAX_RETRIES: u32 = 3;
pub const DEFAULT_USER_AGENT: &str = concat!("hevy-app-mcp/", env!("CARGO_PKG_VERSION"));
/// Ceiling on simultaneously in-flight HTTP requests.
///
/// Enforced by a process-wide `Semaphore` inside the shared
/// `HevyTransport`, so a misbehaving MCP host can't drive the socket/fd
/// count unbounded by fanning out parallel tool calls. 16 is comfortably
/// above the legitimate LLM-parallel-tool-call width (~6–10) while still
/// capping the damage of a runaway host. Budget is global across every
/// configured account (all accounts share the same HTTP stack).
pub const DEFAULT_MAX_CONCURRENT_REQUESTS: u32 = 16;

/// Parsed and validated runtime configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// One entry per Hevy account, keyed by the caller-supplied name.
    /// `BTreeMap` (not `HashMap`) so iteration order is deterministic —
    /// useful for error messages that list the configured accounts.
    pub accounts: BTreeMap<String, AccountConfig>,
    pub http: HttpConfig,
    pub source: Option<PathBuf>,
}

/// Per-account state. Currently just the API key; the struct leaves
/// room for future per-account HTTP overrides (different `base_url` for
/// a staging account, etc.) without breaking the public shape.
#[derive(Debug, Clone)]
pub struct AccountConfig {
    pub api_key: SecretString,
}

#[derive(Debug, Clone)]
pub struct HttpConfig {
    pub base_url: Url,
    pub timeout: Duration,
    pub max_retries: u32,
    pub user_agent: String,
    /// If `true`, the HTTP client rejects non-HTTPS base URLs at request
    /// time. Always `true` in production; only the integration-test harness
    /// flips it to `false` to exercise a local `wiremock` server over plain
    /// HTTP.
    #[doc(hidden)]
    pub require_https: bool,
    /// Ceiling on simultaneously in-flight HTTP requests — see
    /// [`DEFAULT_MAX_CONCURRENT_REQUESTS`].
    pub max_concurrent_requests: u32,
}

impl Config {
    /// Load configuration using the resolution order documented at the
    /// module level.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] if no config file is found on any candidate
    /// path, if the file cannot be read / parsed, if no accounts are
    /// configured, if any account's API key is missing or contains
    /// characters forbidden in an HTTP header, or if `base_url` is
    /// unparseable or uses an unsupported scheme.
    pub fn load(opts: &LoadOptions) -> Result<Self, ConfigError> {
        let (file_path, raw) = locate_and_read(opts.explicit_path.as_deref())?;
        warn_on_loose_permissions(&file_path);
        let parsed = parse(&file_path, &raw)?;
        parsed.finalize(Some(file_path))
    }

    /// Return an alphabetically-sorted list of configured account names.
    /// Used in error messages when the caller references an unknown or
    /// omitted account.
    #[must_use]
    pub fn account_names(&self) -> Vec<String> {
        self.accounts.keys().cloned().collect()
    }
}

/// Options forwarded from the CLI into [`Config::load`].
#[derive(Debug, Default, Clone)]
pub struct LoadOptions {
    /// Explicit path passed via `--config`.
    pub explicit_path: Option<PathBuf>,
}

// ---------------------------------------------------------------------------
// Raw TOML shape
// ---------------------------------------------------------------------------

/// Deserialisation target for the TOML file. We deliberately do **not**
/// derive `Debug`/`Serialize` — stringifying a raw account's `api_key`
/// would end up in log streams or round-trip through external tools and
/// leak. If you need to inspect a `RawConfig`, use the manual redacting
/// `Debug` impl below.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    accounts: BTreeMap<String, RawAccount>,
    #[serde(default)]
    http: RawHttpConfig,
}

impl fmt::Debug for RawConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RawConfig")
            .field(
                "accounts",
                &self.accounts.keys().map(String::as_str).collect::<Vec<_>>(),
            )
            .field("http", &self.http)
            .finish()
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAccount {
    #[serde(default)]
    api_key: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHttpConfig {
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    timeout_seconds: Option<u64>,
    #[serde(default)]
    max_retries: Option<u32>,
    #[serde(default)]
    user_agent: Option<String>,
    #[serde(default)]
    max_concurrent_requests: Option<u32>,
}

impl RawConfig {
    fn finalize(self, source: Option<PathBuf>) -> Result<Config, ConfigError> {
        if self.accounts.is_empty() {
            return Err(ConfigError::NoAccounts);
        }

        let mut accounts = BTreeMap::new();
        for (name, raw) in self.accounts {
            let name = name.trim().to_owned();
            if name.is_empty() {
                return Err(ConfigError::InvalidAccountName {
                    name: String::new(),
                });
            }
            let api_key = raw
                .api_key
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ConfigError::MissingApiKey {
                    account: name.clone(),
                })?;

            // Reject control chars / newlines early — an API key with a
            // stray `\n` (typical copy-paste hazard) would otherwise
            // break every HTTP request at send time.
            reqwest::header::HeaderValue::from_str(&api_key).map_err(|_| {
                ConfigError::InvalidApiKey {
                    account: name.clone(),
                }
            })?;

            accounts.insert(
                name,
                AccountConfig {
                    api_key: SecretString::from(api_key),
                },
            );
        }

        let base_url_str = self
            .http
            .base_url
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_owned());
        let base_url = match Url::parse(&base_url_str) {
            Ok(u) => u,
            Err(source) => {
                return Err(ConfigError::InvalidBaseUrl {
                    url: base_url_str,
                    source,
                });
            }
        };
        match base_url.scheme() {
            "http" | "https" => {}
            other => {
                return Err(ConfigError::UnsupportedBaseUrlScheme {
                    url: base_url_str,
                    scheme: other.to_owned(),
                });
            }
        }

        Ok(Config {
            accounts,
            http: HttpConfig {
                base_url,
                timeout: Duration::from_secs(
                    self.http.timeout_seconds.unwrap_or(DEFAULT_TIMEOUT_SECONDS),
                ),
                max_retries: self.http.max_retries.unwrap_or(DEFAULT_MAX_RETRIES),
                user_agent: self
                    .http
                    .user_agent
                    .unwrap_or_else(|| DEFAULT_USER_AGENT.to_owned()),
                require_https: true,
                max_concurrent_requests: self
                    .http
                    .max_concurrent_requests
                    .unwrap_or(DEFAULT_MAX_CONCURRENT_REQUESTS),
            },
            source,
        })
    }
}

// ---------------------------------------------------------------------------
// Path resolution
// ---------------------------------------------------------------------------

/// Return the canonical config path for the current user, without checking
/// whether it exists. Callers use this to tell the user where to create it.
#[must_use]
pub fn default_config_path() -> Option<PathBuf> {
    ProjectDirs::from(QUALIFIER, ORGANIZATION, APPLICATION)
        .map(|d| d.config_dir().join(CONFIG_FILE))
}

/// Enumerate every candidate path that would be tried in order, for
/// diagnostics.
#[must_use]
pub fn candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(val) = std::env::var("HEVY_MCP_CONFIG") {
        out.push(PathBuf::from(val));
    }
    if let Some(xdg) = ProjectDirs::from(QUALIFIER, ORGANIZATION, APPLICATION) {
        out.push(xdg.config_dir().join(CONFIG_FILE));
    }
    if let Ok(home) = std::env::var("HOME") {
        out.push(
            PathBuf::from(home)
                .join(".config")
                .join(APPLICATION)
                .join(CONFIG_FILE),
        );
    }
    out
}

fn locate_and_read(explicit: Option<&Path>) -> Result<(PathBuf, String), ConfigError> {
    if let Some(path) = explicit {
        let content = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        return Ok((path.to_path_buf(), content));
    }

    let candidates = candidate_paths();
    for candidate in &candidates {
        match std::fs::read_to_string(candidate) {
            Ok(content) => return Ok((candidate.clone(), content)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(ConfigError::Read {
                    path: candidate.clone(),
                    source,
                });
            }
        }
    }

    Err(ConfigError::NotFound {
        searched: candidates,
    })
}

fn parse(path: &Path, raw: &str) -> Result<RawConfig, ConfigError> {
    toml::from_str(raw).map_err(|source| ConfigError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

// ---------------------------------------------------------------------------
// Permission warning (Unix)
// ---------------------------------------------------------------------------

/// Warn — but don't fail — if the config file is readable by group or other.
/// The file contains the API keys, so `chmod 600` is the minimum we'd like
/// to see on a multi-user system.
///
/// No-op on non-Unix targets (Windows ACLs are a different model).
#[allow(unused_variables)]
fn warn_on_loose_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match std::fs::metadata(path) {
            Ok(meta) => {
                // 0o044 = group-read (0o040) | other-read (0o004).
                let mode = meta.permissions().mode() & 0o777;
                if mode & 0o044 != 0 {
                    tracing::warn!(
                        path = %path.display(),
                        mode = format_args!("{mode:03o}"),
                        "config file is readable by users other than the owner; \
                         it contains API keys — consider `chmod 600`"
                    );
                }
            }
            Err(err) => {
                tracing::debug!(error = %err, "could not check config permissions");
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn raw_from(s: &str) -> RawConfig {
        toml::from_str(s).unwrap_or_else(|e| panic!("bad fixture: {e}"))
    }

    const GOOD_KEY: &str = "deadbeef-dead-beef-dead-beefdeadbeef";

    #[test]
    fn single_account_parses_and_defaults() {
        let cfg = raw_from(&format!(
            r#"
[accounts.main]
api_key = "{GOOD_KEY}"
"#
        ))
        .finalize(None)
        .expect("finalize");
        assert_eq!(cfg.accounts.len(), 1);
        assert_eq!(cfg.account_names(), vec!["main".to_owned()]);
        assert!(cfg.accounts.contains_key("main"));
        assert_eq!(
            cfg.http.base_url.as_str(),
            "https://api.hevyapp.com/",
            "default base URL used when missing",
        );
        assert_eq!(cfg.http.max_retries, DEFAULT_MAX_RETRIES);
        assert_eq!(
            cfg.http.max_concurrent_requests,
            DEFAULT_MAX_CONCURRENT_REQUESTS
        );
        assert!(cfg.http.require_https);
    }

    #[test]
    fn multiple_accounts_are_all_stored() {
        let cfg = raw_from(&format!(
            r#"
[accounts.main]
api_key = "{GOOD_KEY}"

[accounts.work]
api_key = "{GOOD_KEY}"
"#
        ))
        .finalize(None)
        .expect("finalize");
        assert_eq!(cfg.accounts.len(), 2);
        assert_eq!(
            cfg.account_names(),
            vec!["main".to_owned(), "work".to_owned()]
        );
    }

    #[test]
    fn empty_accounts_table_is_rejected() {
        let err = raw_from("").finalize(None).unwrap_err();
        assert!(matches!(err, ConfigError::NoAccounts), "got: {err:?}");
    }

    #[test]
    fn account_with_empty_key_is_rejected() {
        let err = raw_from(
            r#"
[accounts.main]
api_key = "   "
"#,
        )
        .finalize(None)
        .unwrap_err();
        assert!(matches!(err, ConfigError::MissingApiKey { account } if account == "main"));
    }

    #[test]
    fn account_key_with_newline_is_rejected() {
        let err = raw_from(
            r#"
[accounts.main]
api_key = "abc\ndef"
"#,
        )
        .finalize(None)
        .unwrap_err();
        assert!(matches!(err, ConfigError::InvalidApiKey { account } if account == "main"));
    }

    #[test]
    fn account_key_with_nul_byte_is_rejected() {
        // Build the RawConfig directly — embedding a literal NUL in a
        // TOML source string is awkward and distracts from the check.
        let mut raw = RawConfig::default();
        raw.accounts.insert(
            "main".to_owned(),
            RawAccount {
                api_key: Some("abc def".to_owned()),
            },
        );
        let err = raw.finalize(None).unwrap_err();
        assert!(matches!(err, ConfigError::InvalidApiKey { .. }));
    }

    #[test]
    fn unknown_top_level_field_is_rejected() {
        // `deny_unknown_fields` catches typos like leftover `api_key` at
        // the top level from the previous single-account format.
        let err: Result<RawConfig, _> = toml::from_str(
            r#"
api_key = "x"
[accounts.main]
api_key = "x"
"#,
        );
        assert!(
            err.is_err(),
            "top-level api_key must not silently be accepted"
        );
    }

    #[test]
    fn unknown_account_field_is_rejected() {
        let err: Result<RawConfig, _> = toml::from_str(
            r#"
[accounts.main]
api_key = "x"
not_a_field = 42
"#,
        );
        assert!(err.is_err(), "typos inside [accounts.*] must fail");
    }

    #[test]
    fn invalid_base_url_is_rejected() {
        let err = raw_from(&format!(
            r#"
[accounts.main]
api_key = "{GOOD_KEY}"

[http]
base_url = "not a url"
"#
        ))
        .finalize(None)
        .unwrap_err();
        assert!(matches!(err, ConfigError::InvalidBaseUrl { .. }));
    }

    #[test]
    fn unsupported_base_url_scheme_is_rejected() {
        let err = raw_from(&format!(
            r#"
[accounts.main]
api_key = "{GOOD_KEY}"

[http]
base_url = "ftp://example.com/"
"#
        ))
        .finalize(None)
        .unwrap_err();
        match err {
            ConfigError::UnsupportedBaseUrlScheme { scheme, .. } => {
                assert_eq!(scheme, "ftp");
            }
            other => panic!("expected UnsupportedBaseUrlScheme, got {other:?}"),
        }
    }

    #[test]
    fn http_max_concurrent_requests_can_be_overridden() {
        let cfg = raw_from(&format!(
            r#"
[accounts.main]
api_key = "{GOOD_KEY}"

[http]
max_concurrent_requests = 32
"#
        ))
        .finalize(None)
        .expect("finalize");
        assert_eq!(cfg.http.max_concurrent_requests, 32);
    }

    #[test]
    fn raw_config_debug_only_lists_account_names_not_keys() {
        let raw = raw_from(
            r#"
[accounts.main]
api_key = "super-secret-xyz-123"

[accounts.work]
api_key = "another-secret-abc-456"
"#,
        );
        let dbg = format!("{raw:?}");
        assert!(
            !dbg.contains("super-secret"),
            "RawConfig debug leaked api_key: {dbg}"
        );
        assert!(
            !dbg.contains("another-secret"),
            "RawConfig debug leaked api_key: {dbg}"
        );
        assert!(dbg.contains("main") && dbg.contains("work"));
    }
}
