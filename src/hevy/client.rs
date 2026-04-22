//! Thin, typed wrapper around the Hevy REST API.
//!
//! The client is responsible for:
//! * Attaching the `api-key` header on every request.
//! * Serialising/deserialising JSON.
//! * Translating HTTP errors into [`HevyError`].
//! * Retrying transient failures (HTTP 429 / 5xx) with exponential backoff,
//!   honouring a `Retry-After` header when present.
//!
//! Everything above that (tool wiring, input validation for LLMs,
//! schema descriptions) lives in `crate::mcp`.

use std::{
    borrow::Cow,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use bytes::{Bytes, BytesMut};
use reqwest::{Method, StatusCode, header};
use rustls::ClientConfig;
use secrecy::ExposeSecret;
use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::Semaphore;
use tracing::{Level, debug, instrument, warn};
use url::Url;

use crate::{
    config::HttpConfig,
    error::{HevyError, HevyResult},
    hevy::models::{
        BodyMeasurement, BodyMeasurementsList, CreatedExerciseTemplate, ExerciseHistory,
        ExerciseTemplate, ExerciseTemplateId, ExerciseTemplatesList, NewCustomExerciseRequestBody,
        NewRoutineFolderRequestBody, NewRoutineRequestBody, NewWorkoutRequestBody, Routine,
        RoutineEnvelope, RoutineFolder, RoutineFoldersList, RoutinesList, UpdateBodyMeasurement,
        UpdateRoutineRequestBody, UserInfo, UserInfoResponse, Workout, WorkoutCount,
        WorkoutEventsPage, WorkoutsList, folder::CreatedRoutineFolderEnvelope,
        routine::RoutineMutationEnvelope, workout::WorkoutMutationEnvelope,
    },
};

const API_KEY_HEADER: &str = "api-key";
/// Upper bound for our own exponential backoff between retries. Keeps
/// tool-call latency predictable — the LLM's tool-call timeout is typically
/// tens of seconds, not minutes.
const MAX_BACKOFF: Duration = Duration::from_secs(5);
/// Upper bound for a `Retry-After` header we're willing to honour. We
/// respect server-provided hints, but a pathological value (say, 3600s)
/// must not stall the LLM indefinitely.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);
/// Maximum characters preserved from an error body. Anything longer is
/// truncated with an ellipsis marker — prevents memory blow-up and log
/// spam when the API returns a large HTML page.
const MAX_ERROR_BODY_CHARS: usize = 500;
/// Defensive ceiling on response-body size.
///
/// Hevy pages cap at 10 items each (at most ~100 KB); 10 MiB is ~100×
/// that, so it only ever trips on an upstream that streams unexpectedly
/// large responses. Without the check a pathological server could OOM
/// us via `response.bytes()`.
pub const MAX_RESPONSE_BODY_BYTES: u64 = 10 * 1024 * 1024;
/// Maximum amount we'll **pre-reserve** for a response body based on the
/// server's `Content-Length` hint. Separate (tighter) than
/// [`MAX_RESPONSE_BODY_BYTES`] because the hard cap gates the *total*
/// decompressed size — while this one guards the initial `BytesMut`
/// allocation against a dishonest/malicious `Content-Length`. Real Hevy
/// responses are < 100 KiB; 1 MiB is a comfortable overshoot.
const PRE_ALLOC_CAP_BYTES: u64 = 1024 * 1024;

/// Shared HTTP stack — one per running server regardless of how many
/// Hevy accounts are configured.
///
/// Holds everything that doesn't depend on which account we're talking
/// to: the `reqwest` client (and its connection pool), the base URL,
/// the retry budget, and the concurrency gate.
///
/// Wrapping this once and `Arc`-sharing it across per-account
/// [`HevyClient`]s means `max_concurrent_requests`, the connection
/// pool, and the TLS handshake cache are **global**, not per-account.
#[derive(Debug)]
pub struct HevyTransport {
    inner: reqwest::Client,
    base_url: Url,
    max_retries: u32,
    /// Bounds the number of **in-flight** HTTP requests the whole
    /// server can have open simultaneously. Defence in depth against a
    /// misbehaving MCP host that might fire off unbounded parallel
    /// tool calls — the HTTP pool itself has no in-flight limit.
    concurrency_limit: Arc<Semaphore>,
}

impl HevyTransport {
    /// Build the shared transport from an [`HttpConfig`]. Returns an
    /// [`Arc`] because every [`HevyClient`] built on top of it holds a
    /// shared reference.
    ///
    /// # Errors
    ///
    /// Returns [`HevyError::Transport`] if the underlying HTTP client
    /// cannot be constructed (TLS backend init, invalid default headers).
    pub fn new(http: &HttpConfig) -> HevyResult<Arc<Self>> {
        let mut headers = header::HeaderMap::new();
        headers.insert(
            header::ACCEPT,
            header::HeaderValue::from_static("application/json"),
        );

        let tls_config = webpki_rustls_config();

        let inner = reqwest::Client::builder()
            .default_headers(headers)
            .user_agent(&http.user_agent)
            .timeout(http.timeout)
            .connect_timeout(Duration::from_secs(10))
            .tcp_nodelay(true)
            .https_only(http.require_https)
            // Defence in depth: refuse to follow redirects so our `api-key`
            // header never leaks to a host we didn't intend to talk to.
            // Hevy's public API doesn't issue 3xx — anything we'd follow
            // here is either a misconfigured proxy or an attacker.
            .redirect(reqwest::redirect::Policy::none())
            // Keep HTTP/2 connections warm through LLM thinking pauses —
            // without these pings the upstream tears the idle TCP+TLS
            // connection down after ~60 s and the next tool call eats a
            // fresh 100–200 ms handshake. In an interactive MCP session
            // with gaps between tool calls this is a real latency win.
            .http2_keep_alive_interval(Duration::from_secs(30))
            .http2_keep_alive_timeout(Duration::from_secs(10))
            .http2_keep_alive_while_idle(true)
            // Single-host client → no reason to grow the idle pool past
            // a handful of entries. Default is `usize::MAX`, which works
            // fine but holds onto sockets indefinitely.
            .pool_max_idle_per_host(8)
            // Hand reqwest a fully-pinned `ClientConfig` instead of
            // letting it default to `rustls-platform-verifier` (which
            // reads the system trust store at build time and breaks in
            // CA-less sandboxes). See `webpki_rustls_config`.
            .use_preconfigured_tls((*tls_config).clone())
            .build()
            .map_err(HevyError::Transport)?;

        // Treat the configured base URL as a directory so `Url::join` always
        // *appends* the endpoint path instead of replacing the last segment.
        // Lets users point at `https://proxy.example.com/hevy/` and still
        // have `/v1/workouts` land on `/hevy/v1/workouts`.
        let mut base_url = http.base_url.clone();
        if !base_url.path().ends_with('/') {
            let new_path = format!("{}/", base_url.path());
            base_url.set_path(&new_path);
        }

        // Clamp to `[1, isize::MAX]` — `0` would deadlock immediately
        // and `isize::MAX` is the backing `Semaphore`'s permit ceiling.
        let permits = http
            .max_concurrent_requests
            .clamp(1, u32::try_from(Semaphore::MAX_PERMITS).unwrap_or(u32::MAX));
        let concurrency_limit = Arc::new(Semaphore::new(permits as usize));

        Ok(Arc::new(Self {
            inner,
            base_url,
            max_retries: http.max_retries,
            concurrency_limit,
        }))
    }
}

/// Thin, `Clone`able handle on the Hevy REST API for a single account.
///
/// Clone-cheap: the shared [`HevyTransport`] is held behind an [`Arc`],
/// so cloning just bumps reference counts. The API key is duplicated
/// (on `SecretString` clone) but that's unavoidable when each account
/// needs its own header value.
#[derive(Debug, Clone)]
pub struct HevyClient {
    transport: Arc<HevyTransport>,
    api_key: secrecy::SecretString,
}

impl HevyClient {
    /// Build a per-account client on top of a shared [`HevyTransport`].
    /// Called once per configured account by
    /// [`Server::new`](crate::mcp::Server::new).
    #[must_use]
    pub const fn new(transport: Arc<HevyTransport>, api_key: secrecy::SecretString) -> Self {
        Self { transport, api_key }
    }

    /// Convenience for one-shot uses (integration tests, embedders
    /// that only talk to a single account): build the transport inline
    /// and wrap it.
    ///
    /// # Errors
    ///
    /// Returns [`HevyError::Transport`] if the underlying HTTP client
    /// cannot be constructed.
    pub fn with_http(http: &HttpConfig, api_key: secrecy::SecretString) -> HevyResult<Self> {
        let transport = HevyTransport::new(http)?;
        Ok(Self::new(transport, api_key))
    }

    // -----------------------------------------------------------------
    // Workouts
    // -----------------------------------------------------------------

    /// List workouts with server-side pagination.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn list_workouts(&self, page: u32, page_size: u32) -> HevyResult<WorkoutsList> {
        let page = page.to_string();
        let page_size = page_size.to_string();
        let url =
            self.url_with_query("/v1/workouts", &[("page", &page), ("pageSize", &page_size)])?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// Fetch a single workout by its UUID.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// HTTP 404 surfaces as [`HevyError::Api`] with `status: 404`.
    pub async fn get_workout(&self, id: &str) -> HevyResult<Workout> {
        let url = self.url(&format!("/v1/workouts/{}", encode_path_segment(id)))?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// Log a completed workout.
    ///
    /// Hevy wraps the response in `{"workout": [Workout]}` (array with
    /// one element, despite spec declaring a bare `Workout`); we unwrap
    /// so callers consume a plain [`Workout`].
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// As a non-idempotent `POST`, this endpoint is **not** retried on
    /// 429 / 5xx — a partial server-side commit would otherwise silently
    /// duplicate the workout.
    pub async fn create_workout(&self, body: &NewWorkoutRequestBody) -> HevyResult<Workout> {
        let url = self.url("/v1/workouts")?;
        let envelope: WorkoutMutationEnvelope = self.send(Method::POST, url, Some(body)).await?;
        first_from_mutation_array(envelope.workout, "workout")
    }

    /// Replace an existing workout. See [`Self::create_workout`] for the
    /// response-shape note.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn update_workout(
        &self,
        id: &str,
        body: &NewWorkoutRequestBody,
    ) -> HevyResult<Workout> {
        let url = self.url(&format!("/v1/workouts/{}", encode_path_segment(id)))?;
        let envelope: WorkoutMutationEnvelope = self.send(Method::PUT, url, Some(body)).await?;
        first_from_mutation_array(envelope.workout, "workout")
    }

    /// Fetch the total workout count on the account.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn workout_count(&self) -> HevyResult<WorkoutCount> {
        let url = self.url("/v1/workouts/count")?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// List workout update/delete events since a given timestamp.
    ///
    /// Omitting `since` substitutes the Unix epoch so the endpoint
    /// returns the full event history — Hevy returns an empty
    /// placeholder envelope otherwise.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn workout_events(
        &self,
        page: u32,
        page_size: u32,
        since: Option<&str>,
    ) -> HevyResult<WorkoutEventsPage> {
        let page = page.to_string();
        let page_size = page_size.to_string();
        // Hevy returns an empty placeholder envelope (with `workouts: []`
        // — the wrong key, even) when `since` is omitted, despite the
        // public spec describing this parameter as optional. Substitute
        // the Unix epoch so the endpoint behaves the way the tool docs
        // promise (i.e. omitting `since` yields the full event history).
        // Live-verified against the API on 2026-04-21.
        let since = since.unwrap_or("1970-01-01T00:00:00Z");
        let query: [(&str, &str); 3] =
            [("page", &page), ("pageSize", &page_size), ("since", since)];
        let url = self.url_with_query("/v1/workouts/events", &query)?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    // -----------------------------------------------------------------
    // Routines
    // -----------------------------------------------------------------

    /// List routines with server-side pagination.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn list_routines(&self, page: u32, page_size: u32) -> HevyResult<RoutinesList> {
        let page = page.to_string();
        let page_size = page_size.to_string();
        let url =
            self.url_with_query("/v1/routines", &[("page", &page), ("pageSize", &page_size)])?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// Fetch a single routine by its ID.
    ///
    /// The wire format wraps the routine in `{"routine": {...}}`; we
    /// unwrap here so callers consume a plain [`Routine`] and don't have
    /// to remember the envelope.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// HTTP 404 surfaces as [`HevyError::Api`] with `status: 404`.
    pub async fn get_routine(&self, id: &str) -> HevyResult<Routine> {
        let url = self.url(&format!("/v1/routines/{}", encode_path_segment(id)))?;
        let envelope: RoutineEnvelope = self.send::<(), _>(Method::GET, url, None).await?;
        Ok(envelope.routine)
    }

    /// Create a routine.
    ///
    /// Hevy wraps the response in `{"routine": [Routine]}` (array with
    /// one element), despite `GET /v1/routines/{id}` returning the
    /// object-envelope form. We unwrap and present a plain [`Routine`].
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// As a non-idempotent `POST`, this endpoint is **not** retried on
    /// 429 / 5xx.
    pub async fn create_routine(&self, body: &NewRoutineRequestBody) -> HevyResult<Routine> {
        let url = self.url("/v1/routines")?;
        let envelope: RoutineMutationEnvelope = self.send(Method::POST, url, Some(body)).await?;
        first_from_mutation_array(envelope.routine, "routine")
    }

    /// Replace an existing routine. See [`Self::create_routine`] for the
    /// response-shape note.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn update_routine(
        &self,
        id: &str,
        body: &UpdateRoutineRequestBody,
    ) -> HevyResult<Routine> {
        let url = self.url(&format!("/v1/routines/{}", encode_path_segment(id)))?;
        let envelope: RoutineMutationEnvelope = self.send(Method::PUT, url, Some(body)).await?;
        first_from_mutation_array(envelope.routine, "routine")
    }

    // -----------------------------------------------------------------
    // Exercise templates
    // -----------------------------------------------------------------

    /// List exercise templates with server-side pagination.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn list_exercise_templates(
        &self,
        page: u32,
        page_size: u32,
    ) -> HevyResult<ExerciseTemplatesList> {
        let page = page.to_string();
        let page_size = page_size.to_string();
        let url = self.url_with_query(
            "/v1/exercise_templates",
            &[("page", &page), ("pageSize", &page_size)],
        )?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// Fetch a single exercise template by its ID.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// HTTP 404 surfaces as [`HevyError::Api`] with `status: 404`.
    pub async fn get_exercise_template(&self, id: &str) -> HevyResult<ExerciseTemplate> {
        let url = self.url(&format!(
            "/v1/exercise_templates/{}",
            encode_path_segment(id)
        ))?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// Create a custom exercise template.
    ///
    /// Hevy's response body is a bare UUID as **plain text** (with a
    /// `text/html` content-type, yes, really) — not the `{"id": ...}`
    /// JSON object the spec advertises. We tolerate both:
    /// * if the body happens to be spec-compliant JSON, use it
    /// * otherwise, treat the trimmed body as a raw UUID string
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// HTTP 403 is returned when the account's custom-exercise quota is
    /// exhausted. As a non-idempotent `POST`, this endpoint is **not**
    /// retried on 429 / 5xx.
    pub async fn create_custom_exercise(
        &self,
        body: &NewCustomExerciseRequestBody,
    ) -> HevyResult<CreatedExerciseTemplate> {
        let url = self.url("/v1/exercise_templates")?;
        let bytes = self.send_raw(Method::POST, url, Some(body)).await?;
        parse_created_exercise_response(&bytes)
    }

    // -----------------------------------------------------------------
    // Routine folders
    // -----------------------------------------------------------------

    /// List routine folders with server-side pagination.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn list_routine_folders(
        &self,
        page: u32,
        page_size: u32,
    ) -> HevyResult<RoutineFoldersList> {
        let page = page.to_string();
        let page_size = page_size.to_string();
        let url = self.url_with_query(
            "/v1/routine_folders",
            &[("page", &page), ("pageSize", &page_size)],
        )?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// Fetch a single routine folder by its integer ID.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// HTTP 404 surfaces as [`HevyError::Api`] with `status: 404`.
    pub async fn get_routine_folder(&self, id: i64) -> HevyResult<RoutineFolder> {
        let url = self.url(&format!("/v1/routine_folders/{id}"))?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// Create a routine folder.
    ///
    /// Hevy wraps the response in `{"routine_folder": RoutineFolder}` —
    /// not the bare `RoutineFolder` the spec advertises. We unwrap.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// As a non-idempotent `POST`, this endpoint is **not** retried on
    /// 429 / 5xx.
    pub async fn create_routine_folder(
        &self,
        body: &NewRoutineFolderRequestBody,
    ) -> HevyResult<RoutineFolder> {
        let url = self.url("/v1/routine_folders")?;
        let envelope: CreatedRoutineFolderEnvelope =
            self.send(Method::POST, url, Some(body)).await?;
        Ok(envelope.routine_folder)
    }

    // -----------------------------------------------------------------
    // Exercise history
    // -----------------------------------------------------------------

    /// Return the full set history for an exercise template, optionally
    /// bounded by a date range.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn exercise_history(
        &self,
        exercise_template_id: &str,
        start_date: Option<&str>,
        end_date: Option<&str>,
    ) -> HevyResult<ExerciseHistory> {
        let mut query: Vec<(&str, &str)> = Vec::new();
        if let Some(s) = start_date {
            query.push(("start_date", s));
        }
        if let Some(e) = end_date {
            query.push(("end_date", e));
        }
        let path = format!(
            "/v1/exercise_history/{}",
            encode_path_segment(exercise_template_id)
        );
        let url = self.url_with_query(&path, &query)?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    // -----------------------------------------------------------------
    // Body measurements
    // -----------------------------------------------------------------

    /// List body-measurement entries with server-side pagination.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn list_body_measurements(
        &self,
        page: u32,
        page_size: u32,
    ) -> HevyResult<BodyMeasurementsList> {
        let page = page.to_string();
        let page_size = page_size.to_string();
        let url = self.url_with_query(
            "/v1/body_measurements",
            &[("page", &page), ("pageSize", &page_size)],
        )?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// Fetch the measurement entry for a given `YYYY-MM-DD` date.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// HTTP 404 surfaces as [`HevyError::Api`] with `status: 404`.
    pub async fn get_body_measurement(&self, date: &str) -> HevyResult<BodyMeasurement> {
        let url = self.url(&format!(
            "/v1/body_measurements/{}",
            encode_path_segment(date)
        ))?;
        self.send::<(), _>(Method::GET, url, None).await
    }

    /// Create a measurement entry. The endpoint returns an empty body on
    /// success, so this fn returns `()` — callers wrap the result in an
    /// acknowledgement type appropriate for their surface.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    /// HTTP 409 surfaces when an entry for the same date already exists.
    /// As a non-idempotent `POST`, this endpoint is **not** retried on
    /// 429 / 5xx.
    pub async fn create_body_measurement(&self, body: &BodyMeasurement) -> HevyResult<()> {
        let url = self.url("/v1/body_measurements")?;
        self.send_ignore_body(Method::POST, url, Some(body)).await
    }

    /// Replace a measurement entry. Omitted metric fields are reset to null
    /// on the server side; callers should include every field they want to
    /// preserve.
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn update_body_measurement(
        &self,
        date: &str,
        body: &UpdateBodyMeasurement,
    ) -> HevyResult<()> {
        let url = self.url(&format!(
            "/v1/body_measurements/{}",
            encode_path_segment(date)
        ))?;
        self.send_ignore_body(Method::PUT, url, Some(body)).await
    }

    // -----------------------------------------------------------------
    // User
    // -----------------------------------------------------------------

    /// Fetch the authenticated user's profile.
    ///
    /// The wire format wraps the user in `{"data": {...}}`; we unwrap
    /// here so callers consume a plain [`UserInfo`].
    ///
    /// # Errors
    /// Propagates [`HevyError`] on transport / HTTP / decode failure.
    pub async fn user_info(&self) -> HevyResult<UserInfo> {
        let url = self.url("/v1/user/info")?;
        let envelope: UserInfoResponse = self.send::<(), _>(Method::GET, url, None).await?;
        Ok(envelope.data)
    }

    // -----------------------------------------------------------------
    // URL helpers
    // -----------------------------------------------------------------

    fn url(&self, path: &str) -> HevyResult<Url> {
        // `Url::join` replaces the last path segment when the base URL has
        // no trailing slash and the reference has no leading slash. We
        // always want to *append* to the `/v1/…` path, so we normalise: the
        // base URL is treated as a directory (trailing `/` guaranteed by
        // `url` crate parsing), and the reference is stripped of its
        // leading slash so `join` treats it as a relative path segment.
        self.transport
            .base_url
            .join(path.trim_start_matches('/'))
            .map_err(|e| HevyError::InvalidInput(format!("invalid URL path `{path}`: {e}")))
    }

    fn url_with_query(&self, path: &str, query: &[(&str, &str)]) -> HevyResult<Url> {
        let mut url = self.url(path)?;
        if !query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in query {
                pairs.append_pair(k, v);
            }
        }
        Ok(url)
    }

    // -----------------------------------------------------------------
    // Core send helpers
    // -----------------------------------------------------------------

    async fn send<B, R>(&self, method: Method, url: Url, body: Option<&B>) -> HevyResult<R>
    where
        B: Serialize + Sync,
        R: DeserializeOwned,
    {
        let bytes = self.send_raw(method, url, body).await?;
        if bytes.is_empty() {
            // Safe only for callers expecting e.g. `serde_json::Value`.
            // Typed callers should never hit this path.
            return serde_json::from_slice(b"null").map_err(HevyError::Deserialize);
        }
        serde_json::from_slice(&bytes).map_err(HevyError::Deserialize)
    }

    async fn send_ignore_body<B>(
        &self,
        method: Method,
        url: Url,
        body: Option<&B>,
    ) -> HevyResult<()>
    where
        B: Serialize + Sync,
    {
        let _ = self.send_raw(method, url, body).await?;
        Ok(())
    }

    /// Instrument this (rather than the thin wrappers above) so every
    /// retry attempt shows up under the same span and the span keeps a
    /// consistent `method`/`path` field — that's what an observer cares
    /// about when diagnosing flaky requests.
    ///
    /// Performance notes:
    /// * The request body is serialised **once** before the retry loop and
    ///   held as a ref-counted [`Bytes`] — each retry just bumps the
    ///   refcount instead of re-encoding a potentially large JSON payload.
    /// * The response body is returned as [`Bytes`] directly (zero-copy
    ///   from reqwest's internal buffer).
    #[instrument(
        level = Level::DEBUG,
        skip_all,
        fields(%method, path = %redact_path_ids(url.path())),
    )]
    // The retry state machine is linear rather than decomposed — every
    // branch needs the shared `permit`/`body_bytes`/`started`/`attempt`
    // state, so splitting it into helpers would fragment that context
    // without reducing cognitive load.
    #[allow(clippy::too_many_lines)]
    async fn send_raw<B>(&self, method: Method, url: Url, body: Option<&B>) -> HevyResult<Bytes>
    where
        B: Serialize + Sync,
    {
        let body_bytes: Option<Bytes> = body
            .map(serde_json::to_vec)
            .transpose()
            .map_err(HevyError::Serialize)?
            .map(Bytes::from);

        // Held for the entire retry loop: a failed attempt keeps its
        // budget slot while backing off so bursty retries can't create
        // a silent concurrency overshoot.
        //
        // `acquire_owned` on a never-closed `Semaphore` is effectively
        // infallible; the `.expect` is scoped narrowly so no other
        // error-prone code can quietly reuse the allow.
        let _permit = {
            #[allow(
                clippy::expect_used,
                reason = "semaphore has process lifetime and is never closed"
            )]
            let p = Arc::clone(&self.transport.concurrency_limit)
                .acquire_owned()
                .await
                .expect("concurrency semaphore never closed");
            p
        };

        let started = Instant::now();
        let mut attempt: u32 = 0;
        let max_attempts = self.transport.max_retries.saturating_add(1);

        loop {
            attempt += 1;

            let mut req = self
                .transport
                .inner
                .request(method.clone(), url.clone())
                .header(API_KEY_HEADER, self.api_key.expose_secret());
            if let Some(b) = &body_bytes {
                // `Bytes::clone` is a cheap refcount bump — no re-encoding.
                req = req
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(b.clone());
            }

            let response = match req.send().await {
                Ok(resp) => resp,
                Err(err) if err.is_timeout() => {
                    let elapsed_ms = started.elapsed().as_millis();
                    return Err(HevyError::Timeout { elapsed_ms });
                }
                Err(err) if attempt < max_attempts && err.is_connect() => {
                    let delay = backoff(attempt);
                    // `.without_url()` strips the request URL from the
                    // `Display` / `Debug` output — it contains unredacted
                    // IDs (workout UUIDs, folder integers, measurement
                    // dates) that the `#[instrument]` span would otherwise
                    // not see.
                    let redacted = err.without_url();
                    warn!(error = %redacted, attempt, ?delay, "connect error, retrying");
                    tokio::time::sleep(delay).await;
                    continue;
                }
                Err(err) => return Err(HevyError::Transport(err.without_url())),
            };

            let status = response.status();
            // Fail-fast: a server that advertises an oversized body via
            // Content-Length is rejected before we open the connection's
            // body socket at all.
            let content_length = response.content_length();
            if let Some(len) = content_length
                && len > MAX_RESPONSE_BODY_BYTES
            {
                return Err(HevyError::ResponseTooLarge {
                    bytes: len,
                    cap: MAX_RESPONSE_BODY_BYTES,
                });
            }

            // We need these from `response` before it is consumed by the
            // streaming read, so pull them eagerly.
            let retry_after = parse_retry_after(response.headers());

            if status.is_success() {
                return stream_body_capped(response, content_length).await;
            }

            // Response-based retries (429 / 5xx) are only safe on
            // idempotent methods: the server may already have applied a
            // non-idempotent `POST` by the time the error reaches us, so
            // a retry would silently create duplicate resources. Connect
            // errors above are different — the request never reached the
            // server, so retry is safe regardless of method.
            let method_is_idempotent = is_idempotent(&method);
            let should_retry = method_is_idempotent
                && (matches!(status, StatusCode::TOO_MANY_REQUESTS) || status.is_server_error());
            // On the error path the body is supplementary — the HTTP status
            // is the primary diagnostic signal. Swallow body-read failures
            // (oversize, transport, decode) rather than masking the status
            // behind a secondary error. `from_utf8_lossy` substitutes
            // U+FFFD for invalid sequences so we never lose information
            // to an encoding glitch either. `redact_secret` scrubs any
            // exact-match occurrence of our API key from the body —
            // belt-and-braces defence in case a future server response
            // ever echoes the header value back into an error message.
            let body_text = stream_body_capped(response, content_length)
                .await
                .map_or_else(
                    |_| String::new(),
                    |bytes| {
                        let raw = String::from_utf8_lossy(&bytes).into_owned();
                        redact_secret(&raw, self.api_key.expose_secret()).into_owned()
                    },
                );

            if should_retry && attempt < max_attempts {
                let delay = retry_after.unwrap_or_else(|| backoff(attempt));
                debug!(%status, attempt, ?delay, "retrying after transient failure");
                tokio::time::sleep(delay).await;
                continue;
            }

            if matches!(status, StatusCode::TOO_MANY_REQUESTS) {
                warn!(%status, attempt, "rate limit exhausted all retries");
                return Err(retry_after.map_or(HevyError::RateLimited, |d| {
                    HevyError::RateLimitedRetryAfter {
                        retry_after_secs: d.as_secs(),
                    }
                }));
            }

            let message = short_message(&body_text, status);
            let truncated_body = truncate_chars(&body_text, MAX_ERROR_BODY_CHARS);
            warn!(
                %status,
                attempt,
                message = %message,
                "Hevy API returned an error",
            );
            return Err(HevyError::Api {
                status: status.as_u16(),
                message,
                body: (!truncated_body.is_empty()).then_some(truncated_body),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------

/// Build (once) and return a rustls [`ClientConfig`] pinned to Mozilla's
/// webpki-roots bundle.
///
/// Called from every [`HevyClient::with_http`]. The `OnceLock` caches
/// the config so repeated client builds don't rebuild the root store.
///
/// The first call also installs a default [`rustls::crypto::ring`]
/// provider; the subsequent `install_default` returns `Err` which we
/// silently discard (idempotent installation by design).
fn webpki_rustls_config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            // Install the ring crypto provider once. Subsequent callers
            // (tests, multiple clients) see an `Err` that we ignore —
            // the provider is already active.
            let _ = rustls::crypto::ring::default_provider().install_default();

            let mut root_store = rustls::RootCertStore::empty();
            root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

            let config = ClientConfig::builder()
                .with_root_certificates(root_store)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

/// Extract the single element from a Hevy `{"<key>": [Obj]}` mutation
/// envelope. If the array is empty (should never happen in practice),
/// surface a clear error instead of silently losing information.
fn first_from_mutation_array<T>(mut items: Vec<T>, key: &'static str) -> HevyResult<T> {
    if items.is_empty() {
        return Err(HevyError::invalid_input(format!(
            "Hevy API returned an empty `{key}` array in the mutation response"
        )));
    }
    // `remove(0)` avoids cloning; we explicitly take ownership of the
    // first (and expected only) element.
    Ok(items.remove(0))
}

/// Handle the peculiar `POST /v1/exercise_templates` response:
/// the spec says `{"id": integer}` but the live API returns a plain-text
/// UUID (with `content-type: text/html`). Try spec-compliant first,
/// fall back to the observed raw-UUID form.
fn parse_created_exercise_response(bytes: &[u8]) -> HevyResult<CreatedExerciseTemplate> {
    if let Ok(parsed) = serde_json::from_slice::<CreatedExerciseTemplate>(bytes) {
        return Ok(parsed);
    }
    let raw = std::str::from_utf8(bytes)
        .map_err(|_| {
            HevyError::invalid_input(
                "create_custom_exercise response was neither JSON nor valid UTF-8",
            )
        })?
        .trim()
        .trim_matches('"')
        .to_owned();
    if raw.is_empty() {
        return Err(HevyError::invalid_input(
            "create_custom_exercise response body was empty",
        ));
    }
    Ok(CreatedExerciseTemplate {
        id: ExerciseTemplateId::String(raw),
    })
}

/// Read the response body chunk-by-chunk, refusing to buffer more than
/// [`MAX_RESPONSE_BODY_BYTES`] **decompressed** bytes.
///
/// This is defence in depth against:
/// * Decompression bombs — `reqwest`'s `gzip`/`brotli` features
///   transparently decompress responses, so a 1 MiB gzipped payload can
///   balloon to gigabytes. `content_length()` reports the *compressed*
///   size, so the pre-read check alone is insufficient.
/// * Servers using chunked transfer encoding (no `Content-Length` at all),
///   where the pre-read check has nothing to inspect.
///
/// `response.chunk()` returns decompressed bytes once reqwest's feature
/// flags opt in to compression, so the counter here tracks real in-memory
/// cost, not wire cost.
///
/// `content_length_hint`, if present, is used **only** to pre-size the
/// backing buffer and is clamped to `MAX_RESPONSE_BODY_BYTES` — a hostile
/// server can't use it to force a huge upfront allocation. We still
/// enforce the cap on the accumulated *decompressed* length in the loop.
async fn stream_body_capped(
    mut response: reqwest::Response,
    content_length_hint: Option<u64>,
) -> HevyResult<Bytes> {
    let mut buf = BytesMut::with_capacity(initial_buffer_capacity(content_length_hint));
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let new_len = buf.len() as u64 + chunk.len() as u64;
                if new_len > MAX_RESPONSE_BODY_BYTES {
                    return Err(HevyError::ResponseTooLarge {
                        bytes: new_len,
                        cap: MAX_RESPONSE_BODY_BYTES,
                    });
                }
                buf.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            // Strip the URL — same reasoning as in `send_raw`.
            Err(err) => return Err(HevyError::Transport(err.without_url())),
        }
    }
    Ok(buf.freeze())
}

/// Decide how many bytes to pre-reserve for a response body.
///
/// * `None` (chunked transfer / unknown size) → an 8 KiB starting buffer
///   covers the typical small Hevy response in one allocation.
/// * `Some(n)` → clamped to [`PRE_ALLOC_CAP_BYTES`] (1 MiB) so a lying
///   or malicious `Content-Length` can't force a multi-megabyte upfront
///   allocation. The hard cap on total decompressed size
///   ([`MAX_RESPONSE_BODY_BYTES`]) is enforced separately inside the
///   streaming loop, so honest responses bigger than 1 MiB still succeed
///   — they just reallocate mid-stream instead of pre-reserving.
fn initial_buffer_capacity(content_length_hint: Option<u64>) -> usize {
    /// Starting buffer size when no hint is available.
    const FALLBACK_CAP: usize = 8 * 1024;
    content_length_hint.map_or(FALLBACK_CAP, |n| {
        usize::try_from(n.min(PRE_ALLOC_CAP_BYTES)).unwrap_or(FALLBACK_CAP)
    })
}

/// Return `true` for HTTP methods whose semantics make it safe to retry
/// a response-based failure (429 / 5xx) — the Hevy server cannot silently
/// end up having applied a partial write, so re-sending is benign.
///
/// `POST` and `PATCH` are **not** idempotent and must not be
/// response-retried: the server may have committed the mutation before
/// the error reached us, and a retry would create a duplicate resource
/// (second workout, second measurement, …). Connect-error retries are a
/// separate code path — there the request never reached the server, so
/// the method doesn't matter.
const fn is_idempotent(method: &Method) -> bool {
    matches!(
        *method,
        Method::GET | Method::HEAD | Method::OPTIONS | Method::PUT | Method::DELETE | Method::TRACE
    )
}

/// Percent-encode a single path segment for use inside a URL path.
///
/// reqwest's builder APIs don't encode path segments for us when we pass
/// the full URL, so we do it explicitly for any value that may legally
/// contain characters requiring encoding (UUIDs don't, but dates with
/// colons do).
fn encode_path_segment(segment: &str) -> String {
    use std::fmt::Write as _;
    const ALLOWED: &[u8] = b"-._~";
    let mut out = String::with_capacity(segment.len());
    for byte in segment.as_bytes() {
        if byte.is_ascii_alphanumeric() || ALLOWED.contains(byte) {
            out.push(*byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Exponential backoff: 200ms, 400ms, 800ms, …, capped at `MAX_BACKOFF`.
fn backoff(attempt: u32) -> Duration {
    let base = Duration::from_millis(200);
    let shift = attempt.saturating_sub(1).min(8);
    let scaled = base.saturating_mul(1u32 << shift);
    scaled.min(MAX_BACKOFF)
}

/// Parse `Retry-After` as delta-seconds. HTTP-date form is not supported —
/// Hevy does not use it in practice and implementing it pulls in a full
/// date parser for marginal benefit.
fn parse_retry_after(headers: &header::HeaderMap) -> Option<Duration> {
    let value = headers.get(header::RETRY_AFTER)?.to_str().ok()?;
    let seconds: u64 = value.trim().parse().ok()?;
    Some(Duration::from_secs(seconds).min(MAX_RETRY_AFTER))
}

fn short_message(body: &str, status: StatusCode) -> String {
    // The Hevy API returns `{"error": "..."}` on validation failures. We
    // deserialise into a minimal struct that only binds the field we care
    // about — avoids allocating the full `serde_json::Value` tree on an
    // error body that may carry unrelated fields.
    #[derive(serde::Deserialize)]
    struct ErrorBody<'a> {
        #[serde(borrow)]
        error: std::borrow::Cow<'a, str>,
    }

    let raw = if let Ok(eb) = serde_json::from_str::<ErrorBody<'_>>(body) {
        truncate_chars(&eb.error, MAX_ERROR_BODY_CHARS)
    } else if body.is_empty() {
        return status.canonical_reason().unwrap_or("unknown").to_owned();
    } else {
        truncate_chars(body.lines().next().unwrap_or(""), MAX_ERROR_BODY_CHARS)
    };
    // Defence against log-injection: a server-controlled error string
    // with embedded newlines or escape sequences would otherwise spawn
    // fake lines in our structured log. Keep the message single-line and
    // free of control characters.
    sanitise_for_log(&raw)
}

/// Defensively redact exact-match occurrences of `secret` from `haystack`.
/// Used on error-response bodies so that if the upstream ever echoes our
/// API key back (a hypothetical bug in Hevy's error pipeline — not
/// live-observed), we don't forward it into logs or MCP error payloads.
///
/// Short secrets are passed through unchanged: an 8-byte lower bound
/// guards against pathological false positives (a 4-character "secret"
/// would clobber perfectly legitimate substrings in an error body).
#[must_use]
fn redact_secret<'a>(haystack: &'a str, secret: &str) -> Cow<'a, str> {
    if secret.len() < 8 || !haystack.contains(secret) {
        return Cow::Borrowed(haystack);
    }
    Cow::Owned(haystack.replace(secret, "[REDACTED]"))
}

/// Collapse UUIDs, short hex tokens, numeric IDs and ISO dates in a URL
/// path to stable placeholder segments (`:id`, `:date`). Used in the
/// tracing span so a `RUST_LOG=debug` trace doesn't accumulate a
/// per-resource leak of workout / folder / measurement identifiers.
///
/// The redaction is purely shape-based — no state, no allocation unless
/// *some* segment was actually redacted (returns `Cow::Borrowed` in the
/// common case of fully-static paths like `/v1/workouts`).
#[must_use]
fn redact_path_ids(path: &str) -> Cow<'_, str> {
    // Fast path: scan once, return borrowed if no segment matches.
    let needs_rewrite = path
        .split('/')
        .any(|seg| looks_like_id_segment(seg) || looks_like_date_segment(seg));
    if !needs_rewrite {
        return Cow::Borrowed(path);
    }

    let mut out = String::with_capacity(path.len());
    let mut first = true;
    for seg in path.split('/') {
        if first {
            first = false;
        } else {
            out.push('/');
        }
        if looks_like_id_segment(seg) {
            out.push_str(":id");
        } else if looks_like_date_segment(seg) {
            out.push_str(":date");
        } else {
            out.push_str(seg);
        }
    }
    Cow::Owned(out)
}

/// Matches UUIDs (36-char 8-4-4-4-12 hex-with-dashes), Hevy's 8-char hex
/// template IDs (`79D0BB3A`), and all-digit integer IDs (`2739507`).
fn looks_like_id_segment(s: &str) -> bool {
    // UUID-v4 shape.
    if s.len() == 36 {
        let bytes = s.as_bytes();
        if bytes[8] == b'-' && bytes[13] == b'-' && bytes[18] == b'-' && bytes[23] == b'-' {
            return bytes
                .iter()
                .enumerate()
                .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit());
        }
    }
    // Hevy's short hex template IDs.
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    // Integer folder IDs (at least 2 digits to avoid flagging `v1`-adjacent segments).
    if s.len() >= 2 && s.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    false
}

/// Matches the `YYYY-MM-DD` segments used for body-measurement lookups.
fn looks_like_date_segment(s: &str) -> bool {
    if s.len() != 10 {
        return false;
    }
    let b = s.as_bytes();
    b[4] == b'-'
        && b[7] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
}

/// Replace ASCII control characters (newlines, tabs, escape codes, ...)
/// with a single space so the result is a clean one-liner safe to embed
/// in a log entry.
fn sanitise_for_log(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_was_space = false;
    for c in s.chars() {
        if c.is_control() {
            if !last_was_space {
                out.push(' ');
                last_was_space = true;
            }
        } else {
            out.push(c);
            last_was_space = c == ' ';
        }
    }
    // Trim trailing space introduced by a dangling control char.
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Truncate `s` to at most `max_chars` Unicode scalar values. Appends
/// `…[truncated]` when truncation actually happened. Char-based (not byte-
/// based) so we never split a UTF-8 multi-byte sequence.
///
/// Single-pass: `char_indices().nth(max_chars)` walks the string exactly
/// once, stopping either at the `max_chars + 1`-th grapheme boundary (in
/// which case we truncate) or at the end (in which case we return the
/// original).
fn truncate_chars(s: &str, max_chars: usize) -> String {
    if let Some((byte_idx, _)) = s.char_indices().nth(max_chars) {
        const SUFFIX: &str = "…[truncated]";
        let mut out = String::with_capacity(byte_idx + SUFFIX.len());
        out.push_str(&s[..byte_idx]);
        out.push_str(SUFFIX);
        out
    } else {
        // Fewer than `max_chars` grapheme clusters — nothing to trim.
        s.to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn path_encoding_leaves_uuids_intact() {
        let uuid = "b459cba5-cd6d-463c-abd6-54f8eafcadcb";
        assert_eq!(encode_path_segment(uuid), uuid);
    }

    #[test]
    fn path_encoding_escapes_colons() {
        assert_eq!(
            encode_path_segment("2024-01-01T12:00:00Z"),
            "2024-01-01T12%3A00%3A00Z"
        );
    }

    #[test]
    fn backoff_is_bounded() {
        for attempt in 1..=20 {
            assert!(backoff(attempt) <= MAX_BACKOFF);
        }
    }

    #[test]
    fn backoff_grows_exponentially() {
        assert_eq!(backoff(1), Duration::from_millis(200));
        assert_eq!(backoff(2), Duration::from_millis(400));
        assert_eq!(backoff(3), Duration::from_millis(800));
    }

    #[test]
    fn backoff_saturates_at_max_backoff_not_retry_after() {
        // The per-attempt ceiling for our own backoff is stricter than the
        // limit we accept on a server-provided Retry-After — make sure the
        // two didn't get swapped.
        assert!(backoff(20) <= MAX_BACKOFF);
        assert!(MAX_BACKOFF < MAX_RETRY_AFTER);
    }

    #[test]
    fn truncate_leaves_short_strings_untouched() {
        let s = "Hello";
        assert_eq!(truncate_chars(s, 10), s);
    }

    #[test]
    fn truncate_respects_char_boundaries() {
        // 5 multi-byte chars; max 3 should produce 3 chars + ellipsis.
        let s = "äöüßé";
        let out = truncate_chars(s, 3);
        assert!(out.starts_with("äöü"));
        assert!(out.ends_with("…[truncated]"));
    }

    #[test]
    fn parse_retry_after_reads_delta_seconds() {
        let mut h = header::HeaderMap::new();
        h.insert(header::RETRY_AFTER, header::HeaderValue::from_static("3"));
        assert_eq!(parse_retry_after(&h), Some(Duration::from_secs(3)));
    }

    #[test]
    fn parse_retry_after_ignores_http_date() {
        let mut h = header::HeaderMap::new();
        h.insert(
            header::RETRY_AFTER,
            header::HeaderValue::from_static("Fri, 31 Dec 2024 23:59:59 GMT"),
        );
        assert_eq!(parse_retry_after(&h), None);
    }

    #[test]
    fn parse_retry_after_caps_long_values() {
        let mut h = header::HeaderMap::new();
        h.insert(
            header::RETRY_AFTER,
            header::HeaderValue::from_static("3600"),
        );
        assert_eq!(parse_retry_after(&h), Some(MAX_RETRY_AFTER));
    }

    #[test]
    fn short_message_extracts_error_field() {
        let body = r#"{"error": "Invalid request body"}"#;
        let msg = short_message(body, StatusCode::BAD_REQUEST);
        assert_eq!(msg, "Invalid request body");
    }

    #[test]
    fn short_message_falls_back_to_status_reason_for_empty_body() {
        let msg = short_message("", StatusCode::NOT_FOUND);
        assert_eq!(msg, "Not Found");
    }

    #[test]
    fn parse_created_exercise_spec_compliant_json() {
        // Future-proofing: if Hevy ever ships the spec-compliant shape.
        // Note: `123_456` in Rust is valid but JSON forbids digit separators,
        // so the literal here is plain `123456`.
        let bytes = br#"{"id": 123456}"#;
        let parsed = parse_created_exercise_response(bytes).unwrap();
        assert!(matches!(
            parsed.id,
            crate::hevy::models::ExerciseTemplateId::Integer(123_456),
        ));
    }

    #[test]
    fn parse_created_exercise_live_api_plaintext_uuid() {
        // Observed live: bare UUID + text/html content-type.
        let bytes = b"6db99b88-6a24-4210-b352-309b71ccc176\n";
        let parsed = parse_created_exercise_response(bytes).unwrap();
        match parsed.id {
            crate::hevy::models::ExerciseTemplateId::String(s) => {
                assert_eq!(s, "6db99b88-6a24-4210-b352-309b71ccc176");
            }
            crate::hevy::models::ExerciseTemplateId::Integer(n) => {
                panic!("expected String variant, got Integer({n})");
            }
        }
    }

    #[test]
    fn parse_created_exercise_quoted_string_form() {
        // Extra tolerance: if the server ever quotes the UUID like a
        // JSON string literal, we still extract the bare value.
        let bytes = br#""abc-123""#;
        let parsed = parse_created_exercise_response(bytes).unwrap();
        match parsed.id {
            crate::hevy::models::ExerciseTemplateId::String(s) => assert_eq!(s, "abc-123"),
            crate::hevy::models::ExerciseTemplateId::Integer(n) => {
                panic!("expected String variant, got Integer({n})");
            }
        }
    }

    #[test]
    fn parse_created_exercise_empty_body_is_rejected() {
        let err = parse_created_exercise_response(b"").unwrap_err();
        assert!(matches!(err, crate::error::HevyError::InvalidInput(_)));
    }

    #[test]
    fn first_from_mutation_array_extracts_single_element() {
        let workouts = vec![Workout {
            id: "w1".into(),
            title: "t".into(),
            description: None,
            routine_id: None,
            start_time: "s".into(),
            end_time: "e".into(),
            updated_at: "u".into(),
            created_at: "c".into(),
            exercises: vec![],
        }];
        let out = first_from_mutation_array(workouts, "workout").unwrap();
        assert_eq!(out.id, "w1");
    }

    #[test]
    fn first_from_mutation_array_rejects_empty_array() {
        let empty: Vec<Workout> = Vec::new();
        let err = first_from_mutation_array(empty, "workout").unwrap_err();
        assert!(matches!(err, crate::error::HevyError::InvalidInput(_)));
    }

    #[test]
    fn short_message_truncates_large_bodies() {
        let big = "x".repeat(2000);
        let msg = short_message(&big, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(msg.ends_with("…[truncated]"));
        // body + ellipsis marker
        assert!(msg.chars().count() <= MAX_ERROR_BODY_CHARS + "…[truncated]".chars().count());
    }

    #[test]
    fn short_message_neutralises_newlines() {
        let body = r#"{"error": "bad input\n[FAKE] admin=true"}"#;
        let msg = short_message(body, StatusCode::BAD_REQUEST);
        assert!(
            !msg.contains('\n'),
            "newline survived sanitisation: {msg:?}"
        );
        assert!(!msg.contains('\r'));
        // The content itself is still present, just on one line.
        assert!(msg.contains("bad input"));
        assert!(msg.contains("FAKE"));
    }

    #[test]
    fn short_message_strips_various_control_chars() {
        // Embed \t, \r, \n, \x07 (bell) — all should collapse to spaces.
        let body = "\"hello\x07\tworld\r\nend\"";
        let msg = short_message(body, StatusCode::INTERNAL_SERVER_ERROR);
        for bad in ['\n', '\r', '\t', '\x07'] {
            assert!(!msg.contains(bad), "{bad:?} leaked: {msg:?}");
        }
    }

    #[test]
    fn sanitise_collapses_consecutive_control_chars() {
        // "a\n\n\nb" should not produce "a   b" — one space is enough.
        assert_eq!(sanitise_for_log("a\n\n\nb"), "a b");
    }

    #[test]
    fn sanitise_trims_trailing_control_chars() {
        assert_eq!(sanitise_for_log("hello\n\n"), "hello");
    }

    #[test]
    fn redact_secret_replaces_exact_match_only() {
        let secret = "12345678-dead-beef-dead-beefdeadbeef";
        let body = format!("Invalid key: {secret} (account disabled)");
        let redacted = redact_secret(&body, secret);
        assert!(!redacted.contains(secret));
        assert!(redacted.contains("[REDACTED]"));
        assert!(redacted.contains("account disabled"));
    }

    #[test]
    fn redact_secret_passthrough_when_absent() {
        let secret = "12345678-dead-beef-dead-beefdeadbeef";
        let body = "nothing sensitive here";
        assert_eq!(redact_secret(body, secret), body);
        // No allocation when the needle is absent.
        assert!(matches!(redact_secret(body, secret), Cow::Borrowed(_)));
    }

    #[test]
    fn redact_secret_ignores_short_secrets() {
        // A 4-char "secret" would produce too many false positives.
        let body = "key: abcd is valid, but abcd-like fragments abound";
        let out = redact_secret(body, "abcd");
        assert_eq!(out, body);
    }

    #[test]
    fn redact_path_ids_rewrites_uuid_segments() {
        assert_eq!(
            redact_path_ids("/v1/workouts/d4c04bea-987f-4c7a-888d-2a9f13567847"),
            "/v1/workouts/:id"
        );
    }

    #[test]
    fn redact_path_ids_rewrites_short_hex_template_ids() {
        assert_eq!(
            redact_path_ids("/v1/exercise_templates/79D0BB3A"),
            "/v1/exercise_templates/:id"
        );
    }

    #[test]
    fn redact_path_ids_rewrites_integer_folder_ids() {
        assert_eq!(
            redact_path_ids("/v1/routine_folders/2739507"),
            "/v1/routine_folders/:id"
        );
    }

    #[test]
    fn redact_path_ids_rewrites_iso_date_segments() {
        assert_eq!(
            redact_path_ids("/v1/body_measurements/2026-04-20"),
            "/v1/body_measurements/:date"
        );
    }

    #[test]
    fn redact_path_ids_preserves_static_paths() {
        // Fast path: pure `/v1/xxx` paths are returned as `Cow::Borrowed`.
        let path = "/v1/workouts";
        assert_eq!(redact_path_ids(path), path);
        assert!(matches!(redact_path_ids(path), Cow::Borrowed(_)));
    }

    #[test]
    fn redact_path_ids_leaves_literal_v1_segment_alone() {
        // `v1` is a 2-char alpha-numeric segment, NOT all-digits — must
        // not be mistaken for an integer ID.
        assert_eq!(redact_path_ids("/v1/user/info"), "/v1/user/info");
    }

    #[test]
    fn initial_buffer_capacity_falls_back_for_unknown_size() {
        // No hint → 8 KiB fallback, regardless of any other state.
        assert_eq!(initial_buffer_capacity(None), 8 * 1024);
    }

    #[test]
    fn initial_buffer_capacity_uses_hint_when_small() {
        assert_eq!(initial_buffer_capacity(Some(4096)), 4096);
        assert_eq!(initial_buffer_capacity(Some(100_000)), 100_000);
    }

    #[test]
    fn initial_buffer_capacity_clamps_dishonest_hint_to_prealloc_cap() {
        // A hostile server promising `Content-Length: 10 MiB` must not
        // make us pre-reserve that much — clamp to 1 MiB regardless.
        let one_mib = usize::try_from(PRE_ALLOC_CAP_BYTES)
            .expect("PRE_ALLOC_CAP_BYTES fits in usize on all supported targets");
        assert_eq!(
            initial_buffer_capacity(Some(MAX_RESPONSE_BODY_BYTES)),
            one_mib
        );
        assert_eq!(initial_buffer_capacity(Some(u64::MAX)), one_mib);
    }

    #[test]
    fn is_idempotent_allows_retry_on_safe_verbs() {
        assert!(is_idempotent(&Method::GET));
        assert!(is_idempotent(&Method::HEAD));
        assert!(is_idempotent(&Method::OPTIONS));
        assert!(is_idempotent(&Method::PUT));
        assert!(is_idempotent(&Method::DELETE));
        assert!(is_idempotent(&Method::TRACE));
    }

    #[test]
    fn is_idempotent_refuses_retry_on_post_and_patch() {
        // The load-bearing assertion: a POST that gets a 5xx after the
        // server committed the create must not be re-sent.
        assert!(!is_idempotent(&Method::POST));
        assert!(!is_idempotent(&Method::PATCH));
    }
}
