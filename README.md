# hevy-app-mcp-rs

A Rust-based [Model Context Protocol](https://modelcontextprotocol.io)
server that exposes the [Hevy App](https://hevy.com) REST API as
LLM-ergonomic tools over stdio. Built for Claude Code, Claude Desktop,
Cursor, and any other MCP host.

## API compatibility

| | |
|---|---|
| Spec | OpenAPI 3.0.0, version **0.0.1** — [docs](https://api.hevyapp.com/docs/) |
| Base URL | `https://api.hevyapp.com/` |
| URL prefix | `/v1/` (every endpoint is mounted here) |
| Auth | `api-key` header (Hevy **PRO** API key, per account) |
| Multi-account | Arbitrary number of named accounts; every tool takes an optional `account` parameter |

All 22 documented `/v1/` endpoints are surfaced. Where the live wire
format diverges from the published OpenAPI spec (see
[Wire-format quirks](#wire-format-quirks-handled-transparently)) the
client transparently reconciles the two.

## What you get

Twenty-six MCP tools across seven domains:

| Domain | Tools |
|---|---|
| Workouts | `list_workouts`, `get_workout`, `get_latest_workout`, `count_workouts`, `list_workout_events`, `create_workout`, `update_workout` |
| Routines | `list_routines`, `get_routine`, `create_routine`, `update_routine`, `patch_routine` |
| Exercise templates | `list_exercise_templates`, `get_exercise_template`, `search_exercise_templates`, `create_custom_exercise` |
| Routine folders | `list_routine_folders`, `get_routine_folder`, `create_routine_folder` |
| Exercise history | `get_exercise_history` |
| Body measurements | `list_body_measurements`, `get_body_measurement`, `create_body_measurement`, `update_body_measurement`, `upsert_body_measurement` |
| User | `get_user_info` |

Four of these are ergonomic additions on top of the raw Hevy endpoints:

- **`upsert_body_measurement`** — insert or merge-on-top-of-existing in a
  single call, instead of forcing the LLM to guess whether the date is
  already present and fall back on 409.
- **`patch_routine`** — partial update with GET + merge + PUT under the
  hood, so the caller can rename a routine without having to resend the
  exercise list.
- **`get_latest_workout`** — shortcut for `list_workouts(page_size=1)`
  that unwraps the single-element array; returns `{"workout": null}`
  when the account has no workouts yet.
- **`search_exercise_templates`** — substring search across the full
  catalogue with optional muscle-group / custom-only filters, so the
  LLM can ask for "bench press" directly instead of paginating through
  the thousands of entries Hevy ships.

### Highlights

- **Structured output** via `rmcp::Json<T>`, so clients receive full
  output schemas for every tool.
- **Typed enums** for `set_type`, muscle groups, equipment categories,
  and custom-exercise types — the LLM gets the exact accepted values in
  the schema instead of a free-form string. Responses use a tolerant
  `SetTypeKind` variant with an `Unknown` catch-all so a future Hevy
  addition never breaks deserialisation.
- **Consistent integer types** for `index`, `reps`, and superset ids
  across every endpoint, even though the Hevy OpenAPI spec mixes
  `"number"` and `"integer"`. A zero-allocation `flex_i64` visitor
  normalises `10` and `10.0` to the same integer so the LLM never sees
  both forms.
- **Envelope-free responses**: where the Hevy wire format wraps a
  payload (`{"workout": [Workout]}`, `{"routine": Routine}`,
  `{"routine": [Routine]}`, `{"routine_folder": RoutineFolder}`,
  `{"data": UserInfo}`), tools unwrap so the LLM gets the resource
  directly.
- **Symmetric field naming**: `create_custom_exercise` accepts
  `primary_muscle_group` / `secondary_muscle_groups` — matching the
  names you see when reading exercise templates back — and the handler
  translates to Hevy's asymmetric `muscle_group` / `other_muscles`
  at the wire boundary.
- **Merge vs. replace is explicit in the API surface**: `update_*`
  endpoints mirror Hevy's replace semantics (omitted fields become
  null); the `patch_routine` / `upsert_body_measurement` helpers
  expose a safer merge alternative for partial updates.
- **RPE validation** against the discrete set the Hevy backend accepts
  (`6, 7, 7.5, 8, 8.5, 9, 9.5, 10`), with a small tolerance for
  JSON round-tripping — invalid values are rejected client-side
  without a wasted round trip.
- **`search_exercise_templates`** — client-side paginated substring
  search over the catalogue, ASCII-case-insensitive and zero-allocation
  in the matcher, with optional muscle-group and custom-only filters
  plus a `catalogue_exhausted` flag so the LLM can tell whether
  `total_matches` is exact or a lower bound.
- **Structured rate-limit hints**: on HTTP 429 with a `Retry-After`
  header, the error carries a machine-readable `retry_after_seconds`
  data field so the LLM knows how long to wait.

### Wire-format quirks handled transparently

The live Hevy API diverges from its public OpenAPI spec in several
places; the client reconciles each one so the tool surface stays
clean:

1. `POST /v1/workouts` and `PUT /v1/workouts/{id}` return
   `{"workout": [Workout]}` (an array with one element), not a bare
   `Workout`. Same for the routine mutations.
2. `POST /v1/routine_folders` returns `{"routine_folder": {…}}`, not
   the bare object the spec advertises.
3. `POST /v1/exercise_templates` returns a bare UUID as plain text
   (with `content-type: text/html`), not the `{"id": …}` JSON
   envelope the spec describes. The client tolerates both forms.
4. `POST /v1/routines` rejects the request unless `folder_id` is
   explicitly present in the body (null is accepted; missing is not).
5. `GET /v1/workouts/events` returns an empty placeholder with the
   wrong key (`workouts: []`) when `since` is omitted. The client
   substitutes a Unix-epoch timestamp so omitting `since` means
   "full history" as documented.
6. `GET /v1/routines/{id}` and friends emit `superset_id` (singular);
   the spec documents `supersets_id` (plural). We follow the wire.
7. List endpoints for an empty account drop the array field entirely
   instead of emitting `[]`. Every list response treats missing
   arrays as empty.
8. `create_custom_exercise` accepts eight `exercise_type` values on
   POST, but two of them (`bodyweight_reps`,
   `bodyweight_assisted_reps`) are rewritten on read-back to
   `bodyweight_weighted` / `bodyweight_assisted`. The catalogue also
   emits read-only `floors_duration` / `steps_duration` values.
   Response models keep `kind` as a plain `String` so none of this
   breaks parsing.

Each quirk has a dedicated regression test.

## Quick start with Nix

Requires [Nix](https://nixos.org) with flakes enabled. If you want
the `.envrc` to activate automatically, install
[nix-direnv](https://github.com/nix-community/nix-direnv) as well.

```bash
# Build
nix build

# Run directly
nix run . -- --help

# Install into your user profile
nix profile add .

# Drop into a dev shell with rust-analyzer, clippy, rustfmt, cargo-nextest,
# cargo-outdated, cargo-audit, cargo-deny, and nixpkgs-fmt
nix develop
```

`nix flake check` runs the full CI matrix via
[crane](https://github.com/ipetkov/crane):
`cargo clippy --all-targets --all-features -- -D warnings`,
`cargo fmt --check`, and `cargo nextest`. Crane builds the crate
(with dependency caching) as part of each check.

Reproducibility: `rust-toolchain.toml` asks for the current stable
channel; `flake.lock` pins exact revisions of `nixpkgs`,
`rust-overlay`, `flake-utils`, and `crane`, so a given flake revision
always resolves to the same Rust version inside Nix. Plain
`cargo build` outside Nix reads the same `rust-toolchain.toml` and
uses the matching channel via `rustup`. The crate's MSRV is
**1.85** (Edition 2024), enforced via `rust-version` in `Cargo.toml`.

## Quick start with Cargo

MSRV: Rust **1.85** (Edition 2024).

```bash
cargo build --release
./target/release/hevy-app-mcp --help
```

## Configuration

A Hevy **PRO** API key is required — generate one at
<https://hevy.com/settings?developer>.

The server reads a regular TOML config file. Resolution order:

1. `--config <path>` CLI argument
2. `$HEVY_MCP_CONFIG` environment variable
3. `$XDG_CONFIG_HOME/hevy-app-mcp/config.toml`
4. `$HOME/.config/hevy-app-mcp/config.toml`

On first launch without a config, the server auto-creates a template
at path 3 (the XDG default) with secure `0o600` permissions on Unix,
and exits with an instruction to fill in the API key — so a fresh
`nix profile add` → set key → ready workflow.

```bash
# See where the config will be read from
hevy-app-mcp --print-config-path
# /home/you/.config/hevy-app-mcp/config.toml

# Emit a sample config
hevy-app-mcp --print-example-config
```

Example `config.toml` — one account:

```toml
[accounts.main]
api_key = "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"

[http]
base_url                = "https://api.hevyapp.com"
timeout_seconds         = 30
max_retries             = 3
user_agent              = "hevy-app-mcp/0.1"
max_concurrent_requests = 16
```

Multiple accounts — add another `[accounts.<name>]` table; the
`[http]` block stays the same (one shared HTTP stack for all):

```toml
[accounts.main]
api_key = "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"

[accounts.work]
api_key = "yyyyyyyy-yyyy-yyyy-yyyy-yyyyyyyyyyyy"
```

Every tool call then takes an optional `account` argument:

```jsonc
// Two accounts configured → the LLM must name one:
{"tool": "list_workouts", "account": "work", "page_size": 5}

// One account configured → the arg may be omitted:
{"tool": "list_workouts", "page_size": 5}
```

All `[http]` fields are optional; the defaults shown above kick in
when a key is missing. **`[http]` is global across every account** —
one shared `reqwest` client, one connection pool, one retry budget,
one `Semaphore`. `max_concurrent_requests` is therefore a total
ceiling, not per-account, and the TLS handshake cache plus HTTP/2
keep-alives are shared too.

`base_url` must point at the root of the API — paths are joined
against it, so a trailing slash is normalised automatically.

## Wiring it into an MCP host

### Claude Code / Claude Desktop

Add an entry to your MCP config (usually
`~/.config/claude/claude_desktop_config.json` or the Claude Code
equivalent):

```json
{
  "mcpServers": {
    "hevy": {
      "command": "/absolute/path/to/hevy-app-mcp"
    }
  }
}
```

If you built with Nix and want to run straight from the flake:

```json
{
  "mcpServers": {
    "hevy": {
      "command": "nix",
      "args": ["run", "/absolute/path/to/hevy-app-mcp-rs", "--"]
    }
  }
}
```

### Any other MCP host

The binary speaks MCP over stdio. Launch it with no arguments (it
reads the config from the XDG path) or with `--config <path>`.

## Repository layout

```
src/
├── main.rs                           # stdio bootstrap + CLI
├── lib.rs                            # public re-exports
├── config.rs                         # TOML config loader
├── error.rs                          # typed error hierarchy
├── hevy/
│   ├── client.rs                     # reqwest-based Hevy REST client
│   └── models/                       # serde + schemars types
│       ├── common.rs                 # shared enums, flex_i64 visitor
│       ├── workout.rs
│       ├── routine.rs
│       ├── exercise.rs
│       ├── folder.rs
│       ├── measurement.rs
│       └── user.rs
└── mcp/
    ├── server.rs                     # ServerHandler, composes routers
    └── tools/                        # one sub-router per domain
        ├── workouts.rs
        ├── routines.rs
        ├── exercise_templates.rs
        ├── routine_folders.rs
        ├── exercise_history.rs
        ├── body_measurements.rs
        ├── user.rs
        └── util.rs                   # AccountOnlyArgs, clamp_page_size, OperationAck
tests/
├── client_integration.rs             # wiremock-driven HTTP tests
└── tool_schemas.rs                   # registered-tool + schema checks
flake.nix                             # Nix dev shell + build + CI
rust-toolchain.toml                   # Rust channel (stable, MSRV 1.85)
config.example.toml                   # user-facing reference
```

## Security & reliability

- **Memory safety** — `unsafe_code` is denied at the crate level.
- **Secret handling** — the API key is wrapped in
  `secrecy::SecretString`; neither `Debug` nor `Display` impls print
  it, and the `RawConfig` TOML struct has a manual redacting `Debug`
  impl so accidental `{:?}` cannot leak it.
- **TLS** — `reqwest` is built with the `rustls-no-provider` feature
  and driven through an explicit `rustls::ClientConfig` pinned to
  Mozilla's `webpki-roots` bundle via `use_preconfigured_tls`. The
  `ring` crypto provider is installed once at startup. No OpenSSL,
  no system trust store read — the binary is fully self-contained.
- **HTTPS enforced** — `https_only(true)` unless explicitly disabled
  in a test harness (`HttpConfig::require_https = false`,
  `#[doc(hidden)]`).
- **No redirects** — `redirect::Policy::none()` so the `api-key`
  header cannot be leaked to an unexpected host via a 3xx.
- **URL path encoding** — every user-provided ID is percent-encoded
  before being interpolated into a URL; integer IDs are typed so
  nothing outside `[0-9-]` can reach the path.
- **Defence-in-depth body cap** — responses larger than 10 MiB
  (decompressed) are rejected mid-stream, so a decompression bomb or
  misbehaving upstream can't exhaust memory. A tighter 1 MiB cap
  guards the initial buffer pre-allocation against a lying
  `Content-Length` header.
- **Idempotency-aware retries** — HTTP 429 and 5xx responses trigger
  an exponential backoff (capped at 5 s/step, plus `Retry-After` up
  to 30 s) only for GET / HEAD / OPTIONS / PUT / DELETE / TRACE.
  POST and PATCH are surfaced to the caller immediately, so a
  `create_workout` that times out mid-response never produces a
  duplicate server-side.
- **Concurrency ceiling** — a process-wide `Semaphore` bounds
  in-flight HTTP requests (default 16, configurable) across every
  configured account, so a misbehaving host can't exhaust file
  descriptors.
- **URL redaction in traces** — workout / routine / folder / date
  segments are rewritten to `:id` / `:date` placeholders before
  reaching the tracing span or a `HevyError::Transport` surfaced via
  `reqwest::Error::without_url()`, so `DEBUG` logs don't accumulate
  a per-resource identifier trail.
- **Secret redaction in error bodies** — if a future server response
  ever echoed the API key into an error message, it would be
  replaced with `[REDACTED]` before the body reaches logs or the
  MCP error surface.
- **Error-body truncation** — error responses are truncated to 500
  Unicode characters and stripped of control characters before being
  surfaced, preventing log-spam from large HTML error pages or
  log-injection via embedded newlines.
- **Secret-aware logging** — tracing writes to stderr only so it
  never corrupts MCP's stdout framing.
- **Config file permissions** — the auto-bootstrap writes `0o600`
  with `create_new` + `mode` so there is no race window, and a
  warning is logged on every launch if the file is group- or
  world-readable.
- **Cargo audit clean** — 236 transitive dependencies, zero known
  vulnerabilities at release time.

## Performance

- **Zero-allocation `flex_i64` visitor** for the five
  `index`/`reps`/`superset_id` fields across Workout, Routine, Set,
  and Event types — a list response with 10 × 20 sets has ~200 such
  fields.
- **HTTP/2 keep-alive pings** every 30 s keep the connection to
  `api.hevyapp.com` warm across LLM thinking pauses, eliminating the
  100–200 ms TLS rehandshake when a tool call follows an idle gap.
- **Retry bodies are reference-counted** — a `Bytes` copy of the
  serialised request body is cloned cheaply across retries instead
  of re-encoding the JSON.
- **Response pre-allocation** — when the server advertises a
  `Content-Length`, the response buffer is pre-sized (clamped to 1
  MiB) to avoid the usual `BytesMut` growth reallocations.
- **Zero-allocation catalogue search** — the ASCII-case-insensitive
  `contains_ignore_ascii_case` matcher scans up to 20 000 template
  titles without allocating a lowercase `String` per candidate.

## Running tests

```bash
cargo test --all-targets                               # 139 tests
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Under Nix:

```bash
nix flake check
```

`Cargo.lock` is committed for reproducible builds.

## Disclaimer

This is an independent hobby project. **Not affiliated with, endorsed
by, or otherwise associated with Hevy (the app) or its parent
company.** "Hevy" and any related trademarks are property of their
respective owners; this project merely speaks to the publicly
documented HTTP API using a user-supplied API key.

Provided **as-is, without warranty of any kind, express or implied**.
Use at your own risk. See [LICENSE](LICENSE) for the full MIT terms.

## License

MIT.
