//! Entry point: boots the MCP server on stdio.
//!
//! The CLI is intentionally minimal — this binary is meant to be launched
//! by an MCP host (Claude Code, Claude Desktop, Cursor, etc.). The only
//! user-facing options are:
//!
//! * `--config <PATH>` to point at a non-default config file.
//! * `--print-config-path` / `--print-example-config` for first-time setup.

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use anyhow::anyhow;
use clap::Parser;
use hevy_app_mcp_rs::{Config, Server, config, error::ConfigError};
use rmcp::{ServiceExt, transport::stdio};
use tracing_subscriber::EnvFilter;

#[derive(Debug, Parser)]
#[command(
    name = "hevy-app-mcp",
    version,
    about = "MCP (stdio) server that exposes the Hevy App API as LLM-ergonomic tools."
)]
struct Cli {
    /// Path to a TOML config file. If omitted, the following are tried, in order:
    ///   `$HEVY_MCP_CONFIG`, `$XDG_CONFIG_HOME/hevy-app-mcp/config.toml`,
    ///   `$HOME/.config/hevy-app-mcp/config.toml`.
    #[arg(short = 'c', long = "config", value_name = "PATH")]
    config: Option<PathBuf>,

    /// Print the default config path and exit (useful for first-time setup).
    #[arg(long)]
    print_config_path: bool,

    /// Print a minimal example config.toml and exit.
    #[arg(long)]
    print_example_config: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    if cli.print_config_path {
        if let Some(p) = config::default_config_path() {
            println!("{}", p.display());
            return ExitCode::SUCCESS;
        }
        eprintln!("could not determine user config directory");
        return ExitCode::FAILURE;
    }

    if cli.print_example_config {
        print!("{EXAMPLE_CONFIG}");
        return ExitCode::SUCCESS;
    }

    // Build a Tokio runtime explicitly so we can keep main() as a plain fn
    // and return ExitCode cleanly on config errors.
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("hevy-mcp")
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("failed to start tokio runtime: {e}");
            return ExitCode::FAILURE;
        }
    };

    match rt.block_on(run(cli)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "fatal error");
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    init_tracing();

    let config = load_or_bootstrap_config(cli.config)?;

    if let Some(source) = &config.source {
        let source_display = source.display().to_string();
        tracing::info!(source = %source_display, "loaded config");
    } else {
        tracing::info!("loaded config from environment only");
    }

    // Build the MCP server — one HevyClient per configured account.
    let server = Server::new(&config)?;

    tracing::info!(
        base_url = %config.http.base_url,
        user_agent = %config.http.user_agent,
        accounts = ?config.account_names(),
        "starting MCP server on stdio"
    );

    let service = server.serve(stdio()).await.inspect_err(|e| {
        tracing::error!(error = %e, "failed to start MCP service");
    })?;

    service.waiting().await?;
    tracing::info!("MCP server stopped");
    Ok(())
}

/// Load the config, or — if *and only if* we're on the default XDG path
/// with no explicit override — bootstrap a template there and guide the
/// user to fill in their API key before re-running.
///
/// The auto-bootstrap is deliberately conservative:
/// * An *explicit* `--config <path>` that doesn't exist is a hard error
///   (that's a typo, not a first-run scenario).
/// * A `HEVY_MCP_CONFIG` env var pointing at a missing file is likewise a
///   hard error — the user said "read from here", and silently writing a
///   template at the XDG default would land in the wrong place.
fn load_or_bootstrap_config(explicit: Option<PathBuf>) -> anyhow::Result<Config> {
    // Record whether we're on the "truly default" resolution path before
    // moving `explicit` into `LoadOptions`.
    let is_implicit_default = explicit.is_none() && std::env::var_os("HEVY_MCP_CONFIG").is_none();

    let opts = config::LoadOptions {
        explicit_path: explicit,
    };

    match Config::load(&opts) {
        Ok(cfg) => Ok(cfg),
        Err(ConfigError::NotFound { .. }) if is_implicit_default => {
            let path = config::default_config_path()
                .ok_or_else(|| anyhow!("could not determine default config directory"))?;
            bootstrap_config(&path).map_err(|e| {
                anyhow!("could not write template config at {}: {e}", path.display())
            })?;
            eprintln!();
            eprintln!("  ✔ Wrote a template config at:");
            eprintln!("      {}", path.display());
            eprintln!();
            eprintln!("  Open it, set `api_key` to your Hevy PRO key, and start the");
            eprintln!("  server again. You can generate the key at:");
            eprintln!("      https://hevy.com/settings?developer");
            eprintln!();
            Err(anyhow!(
                "initial config created; fill in `api_key` at {} and re-run",
                path.display()
            ))
        }
        Err(e) => Err(anyhow!("configuration error: {e}")),
    }
}

/// Create the config directory (if missing) and write [`EXAMPLE_CONFIG`]
/// into `path`. On Unix the file is `chmod 600` **at creation time** — no
/// race window during which the file would be world-readable — using
/// `OpenOptions::mode` + `create_new` so we also refuse to clobber an
/// existing file if one races in between the caller's not-found check and
/// this write.
fn bootstrap_config(path: &Path) -> std::io::Result<()> {
    use std::io::Write as _;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }

    let mut file = opts.open(path)?;
    file.write_all(EXAMPLE_CONFIG.as_bytes())?;
    file.sync_data()?;
    Ok(())
}

/// Route tracing output to stderr so it never contaminates the MCP stdio
/// framing on stdout. Uses `RUST_LOG` via `EnvFilter` with a sane default.
fn init_tracing() {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("hevy_app_mcp_rs=info,rmcp=warn,reqwest=warn"));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(true)
        .with_level(true)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

const EXAMPLE_CONFIG: &str = include_str!("../config.example.toml");

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Isolated temp dir unique to this test invocation. We avoid `tempfile`
    /// so no extra dep just for tests.
    fn unique_tmp(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let dir = std::env::temp_dir().join(format!(
            "hevy-mcp-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        // Start clean in case of a stale leftover.
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn bootstrap_writes_template_with_secure_mode() {
        let root = unique_tmp("bootstrap-mode");
        let target = root.join("nested/config.toml");

        bootstrap_config(&target).expect("bootstrap should succeed");

        // File exists with the template content.
        let content = std::fs::read_to_string(&target).expect("read back");
        assert!(
            content.starts_with("# hevy-app-mcp configuration"),
            "template content missing: {content:?}",
        );

        // On Unix, permissions are 0o600 — set *at creation time*, no race.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
            assert_eq!(
                mode, 0o600,
                "bootstrap must create file 0o600, got {mode:o}"
            );
        }

        // Cleanup.
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bootstrap_refuses_to_clobber_existing_file() {
        // A race where the file appears between our `NotFound` probe and
        // the write must not silently overwrite someone else's state.
        // `create_new(true)` enforces that.
        let root = unique_tmp("bootstrap-clobber");
        let target = root.join("config.toml");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&target, b"DO_NOT_OVERWRITE").unwrap();

        let err = bootstrap_config(&target).expect_err("must fail on existing file");
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::AlreadyExists,
            "expected AlreadyExists, got {err:?}"
        );

        // Original content preserved.
        let content = std::fs::read(&target).unwrap();
        assert_eq!(content, b"DO_NOT_OVERWRITE");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bootstrap_creates_parent_directories() {
        let root = unique_tmp("bootstrap-mkdirs");
        let target = root.join("a/b/c/config.toml");

        bootstrap_config(&target).expect("bootstrap should create the path");
        assert!(target.is_file());

        let _ = std::fs::remove_dir_all(&root);
    }
}
