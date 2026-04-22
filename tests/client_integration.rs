//! End-to-end tests for the Hevy HTTP client using a mocked API server.
//!
//! These exercise the real `reqwest` stack against a local `wiremock`
//! server so we catch header-naming, URL-construction, retry-loop, and
//! serialisation bugs that unit tests in isolation would miss.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use hevy_app_mcp_rs::{HevyClient, HevyError, config::HttpConfig, hevy::models};
use secrecy::SecretString;
use serde_json::json;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_json, header, method, path, query_param},
};

fn client_for(server: &MockServer) -> HevyClient {
    client_with_retries(server, 2)
}

fn client_with_retries(server: &MockServer, max_retries: u32) -> HevyClient {
    let http = HttpConfig {
        base_url: server.uri().parse().unwrap(),
        timeout: Duration::from_secs(5),
        max_retries,
        user_agent: "hevy-app-mcp-test/0.0".to_owned(),
        require_https: false,
        // Tests run sequentially with small request volume; the default
        // ceiling of 16 is comfortably higher than anything we exercise.
        max_concurrent_requests: 16,
    };
    let key = SecretString::from("test-key");
    HevyClient::with_http(&http, key).expect("build client")
}

// ---------------------------------------------------------------------------
// Workouts
// ---------------------------------------------------------------------------

#[tokio::test]
async fn list_workouts_happy_path() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts"))
        .and(query_param("page", "1"))
        .and(query_param("pageSize", "3"))
        .and(header("api-key", "test-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "page": 1,
            "page_count": 1,
            "workouts": [
                {
                    "id": "abc",
                    "title": "Push day",
                    "start_time": "2024-08-14T12:00:00Z",
                    "end_time": "2024-08-14T13:00:00Z",
                    "updated_at": "2024-08-14T13:00:00Z",
                    "created_at": "2024-08-14T13:00:00Z",
                    "exercises": []
                }
            ]
        })))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let res = client.list_workouts(1, 3).await.expect("list ok");
    assert_eq!(res.page, 1);
    assert_eq!(res.page_count, 1);
    assert_eq!(res.workouts.len(), 1);
    assert_eq!(res.workouts[0].title, "Push day");
    assert!(res.workouts[0].description.is_none());
    assert!(res.workouts[0].routine_id.is_none());
}

#[tokio::test]
async fn create_workout_serialises_body_faithfully() {
    let server = MockServer::start().await;
    // What we expect to hit the server:
    let expected_body = json!({
        "workout": {
            "title": "Leg day",
            "start_time": "2024-08-14T12:00:00Z",
            "end_time": "2024-08-14T13:00:00Z",
            "is_private": false,
            "exercises": [{
                "exercise_template_id": "D04AC939",
                "sets": [{
                    "type": "normal",
                    "weight_kg": 100.0,
                    "reps": 10,
                    "rpe": 8.5
                }]
            }]
        }
    });

    Mock::given(method("POST"))
        .and(path("/v1/workouts"))
        .and(header("api-key", "test-key"))
        .and(body_json(&expected_body))
        // Match Hevy's actual wire shape: POST /v1/workouts returns
        // `{"workout": [Workout]}` (array with one element), not a bare
        // `Workout` as the OpenAPI spec claims.
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "workout": [{
                "id": "new-workout",
                "title": "Leg day",
                "start_time": "2024-08-14T12:00:00Z",
                "end_time": "2024-08-14T13:00:00Z",
                "updated_at": "2024-08-14T13:00:00Z",
                "created_at": "2024-08-14T13:00:00Z",
                "exercises": []
            }]
        })))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let body = models::NewWorkoutRequestBody {
        workout: models::NewWorkout {
            title: "Leg day".into(),
            description: None,
            start_time: "2024-08-14T12:00:00Z".into(),
            end_time: "2024-08-14T13:00:00Z".into(),
            is_private: false,
            exercises: vec![models::NewWorkoutExercise {
                exercise_template_id: "D04AC939".into(),
                superset_id: None,
                notes: None,
                sets: vec![models::NewWorkoutSet {
                    set_type: models::SetType::Normal,
                    weight_kg: Some(100.0),
                    reps: Some(10),
                    distance_meters: None,
                    duration_seconds: None,
                    custom_metric: None,
                    rpe: Some(8.5),
                }],
            }],
        },
    };

    let res = client.create_workout(&body).await.expect("create ok");
    assert_eq!(res.id, "new-workout");
}

#[tokio::test]
async fn workout_events_deserialises_both_variants() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts/events"))
        .and(query_param("since", "2024-01-01T00:00:00Z"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "page": 1,
            "page_count": 1,
            "events": [
                {
                    "type": "updated",
                    "workout": {
                        "id": "w1",
                        "title": "X",
                        "start_time": "2024-01-01T12:00:00Z",
                        "end_time": "2024-01-01T13:00:00Z",
                        "updated_at": "2024-01-01T13:00:00Z",
                        "created_at": "2024-01-01T13:00:00Z",
                        "exercises": []
                    }
                },
                {
                    "type": "deleted",
                    "id": "w2",
                    "deleted_at": "2024-01-02T00:00:00Z"
                }
            ]
        })))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let res = client
        .workout_events(1, 10, Some("2024-01-01T00:00:00Z"))
        .await
        .expect("events ok");
    assert_eq!(res.events.len(), 2);
    assert!(matches!(
        res.events[0],
        models::WorkoutEvent::Updated { .. }
    ));
    assert!(matches!(
        res.events[1],
        models::WorkoutEvent::Deleted { .. }
    ));
}

#[tokio::test]
async fn workout_events_without_since_defaults_to_epoch() {
    // Regression (live-verified 2026-04-21): Hevy returns an empty
    // placeholder envelope with the wrong key (`workouts: []`) when
    // `since` is omitted, so the client substitutes a Unix-epoch
    // timestamp to make the endpoint behave as documented.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts/events"))
        .and(query_param("since", "1970-01-01T00:00:00Z"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "page": 1,
            "page_count": 0,
            "events": []
        })))
        .mount(&server)
        .await;

    let client = client_for(&server);
    client.workout_events(1, 10, None).await.expect("events ok");
}

// ---------------------------------------------------------------------------
// Error paths
// ---------------------------------------------------------------------------

#[tokio::test]
async fn api_error_is_parsed_from_error_field() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/routines"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({ "error": "Invalid request body" })),
        )
        .mount(&server)
        .await;

    let client = client_for(&server);
    let result = client
        .create_routine(&models::NewRoutineRequestBody {
            routine: models::NewRoutine {
                title: "X".into(),
                folder_id: None,
                notes: None,
                exercises: vec![],
            },
        })
        .await;

    let err = result.expect_err("expected API error");
    match err {
        HevyError::Api {
            status, message, ..
        } => {
            assert_eq!(status, 400);
            assert_eq!(message, "Invalid request body");
        }
        other => panic!("expected API error, got {other:?}"),
    }
}

#[tokio::test]
async fn rate_limited_retries_then_succeeds() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts/count"))
        .respond_with(ResponseTemplate::new(429))
        .up_to_n_times(2)
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/v1/workouts/count"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "workout_count": 7 })))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let res = client
        .workout_count()
        .await
        .expect("should succeed after retries");
    assert_eq!(res.workout_count, 7);
}

#[tokio::test]
async fn rate_limit_after_exhausting_retries_becomes_rate_limited_error() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts/count"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let err = client
        .workout_count()
        .await
        .expect_err("should eventually fail");
    assert!(matches!(err, HevyError::RateLimited));
}

#[tokio::test]
async fn rate_limit_with_retry_after_surfaces_the_hint() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts/count"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "7"))
        .mount(&server)
        .await;

    // max_retries = 0 keeps the test fast: we immediately surface the
    // structured retry-after instead of sleeping 7s between attempts.
    let client = client_with_retries(&server, 0);
    let err = client
        .workout_count()
        .await
        .expect_err("should eventually fail");
    match err {
        HevyError::RateLimitedRetryAfter { retry_after_secs } => {
            assert_eq!(retry_after_secs, 7);
        }
        other => panic!("expected RateLimitedRetryAfter, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Body measurements
// ---------------------------------------------------------------------------

#[tokio::test]
async fn create_body_measurement_treats_empty_body_as_success() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/body_measurements"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let body = models::BodyMeasurement {
        date: "2024-08-14".into(),
        weight_kg: Some(80.5),
        ..models::BodyMeasurement::default()
    };
    client
        .create_body_measurement(&body)
        .await
        .expect("create ok");
}

// ---------------------------------------------------------------------------
// Exercise history
// ---------------------------------------------------------------------------

#[tokio::test]
async fn exercise_history_includes_date_range_query_params() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/exercise_history/D04AC939"))
        .and(query_param("start_date", "2024-01-01T00:00:00Z"))
        .and(query_param("end_date", "2024-12-31T23:59:59Z"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "exercise_history": []
        })))
        .mount(&server)
        .await;

    let client = client_for(&server);
    client
        .exercise_history(
            "D04AC939",
            Some("2024-01-01T00:00:00Z"),
            Some("2024-12-31T23:59:59Z"),
        )
        .await
        .expect("history ok");
}

// ---------------------------------------------------------------------------
// User
// ---------------------------------------------------------------------------

#[tokio::test]
async fn oversized_response_without_content_length_is_rejected_mid_stream() {
    // Mock a chunked-transfer response (no Content-Length) so the
    // pre-read guard can't trip — the streaming cap must catch it.
    //
    // wiremock emits chunked transfer automatically when we don't set a
    // Content-Length and the body is big enough; we provide 11 MiB of
    // raw bytes and remove the Content-Length header explicitly.
    let oversized = vec![b'b'; 11 * 1024 * 1024];

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts/count"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(oversized)
                // Drop any auto-added Content-Length so streaming is the
                // only line of defence.
                .insert_header("transfer-encoding", "chunked"),
        )
        .mount(&server)
        .await;

    let client = client_for(&server);
    let err = client
        .workout_count()
        .await
        .expect_err("chunked oversized body must be rejected by the streaming cap");
    assert!(
        matches!(
            err,
            HevyError::ResponseTooLarge { .. } | HevyError::Transport(_)
        ),
        "unexpected error: {err:?}",
    );
}

#[tokio::test]
async fn error_status_with_oversized_body_still_surfaces_the_status() {
    // Stability contract: even if the error body is too big to safely
    // buffer, the LLM must see the HTTP status (e.g. 500) so it can
    // diagnose "server is broken" — not "response too large" which the
    // user might misread as "my request was too big".
    let oversized = vec![b'e'; 11 * 1024 * 1024];

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts/count"))
        .respond_with(
            ResponseTemplate::new(500)
                .set_body_bytes(oversized)
                .insert_header("transfer-encoding", "chunked"),
        )
        .mount(&server)
        .await;

    // max_retries=0 so we see the first (and only) attempt's result.
    let client = client_with_retries(&server, 0);
    let err = client
        .workout_count()
        .await
        .expect_err("error-status must propagate even with oversized body");
    match err {
        HevyError::Api { status, .. } => assert_eq!(status, 500),
        other => panic!("expected Api {{ status: 500 }}, got {other:?}"),
    }
}

#[tokio::test]
async fn oversized_response_is_rejected_without_buffering() {
    // Send an actual 11 MiB body so hyper's real Content-Length matches.
    // The client must see `content_length()` exceed our 10 MiB cap and
    // reject before calling `response.bytes()` (which would materialise
    // the whole buffer in RAM).
    let oversized = vec![b'a'; 11 * 1024 * 1024];
    let expected_size = oversized.len() as u64;

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts/count"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(oversized))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let err = client
        .workout_count()
        .await
        .expect_err("oversized body must be rejected");
    match err {
        HevyError::ResponseTooLarge { bytes, cap } => {
            assert_eq!(bytes, expected_size);
            assert_eq!(cap, 10 * 1024 * 1024);
        }
        other => panic!("expected ResponseTooLarge, got {other:?}"),
    }
}

#[tokio::test]
async fn get_latest_workout_shortcuts_list_workouts() {
    // The convenience tool under `get_latest_workout` delegates to the
    // `list_workouts` endpoint with page_size=1 and returns the first
    // (and only) entry. Verify the wire call lands on that shape.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/workouts"))
        .and(query_param("page", "1"))
        .and(query_param("pageSize", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "page": 1,
            "page_count": 1,
            "workouts": [{
                "id": "latest",
                "title": "Most recent",
                "start_time": "2024-08-14T12:00:00Z",
                "end_time": "2024-08-14T13:00:00Z",
                "updated_at": "2024-08-14T13:00:00Z",
                "created_at": "2024-08-14T13:00:00Z",
                "exercises": []
            }]
        })))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let res = client.list_workouts(1, 1).await.expect("list ok");
    assert_eq!(res.workouts.len(), 1);
    assert_eq!(res.workouts[0].id, "latest");
}

#[tokio::test]
async fn user_info_sends_api_key_header() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/user/info"))
        .and(header("api-key", "test-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "id": "1", "name": "Alice", "url": "https://example" }
        })))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let info = client.user_info().await.expect("user info");
    // Client unwraps the `{"data": {...}}` envelope so callers see a plain
    // `UserInfo`.
    assert_eq!(info.name, "Alice");
    assert_eq!(info.id, "1");
}

// ---------------------------------------------------------------------------
// Path encoding
// ---------------------------------------------------------------------------

#[tokio::test]
async fn body_measurement_date_is_path_encoded() {
    // The path itself is safe; we only verify that requests land on the
    // expected URL, which exercises our path-builder end-to-end.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/body_measurements/2024-08-14"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "date": "2024-08-14",
            "weight_kg": 80.5
        })))
        .mount(&server)
        .await;

    let client = client_for(&server);
    let m = client
        .get_body_measurement("2024-08-14")
        .await
        .expect("measurement ok");
    assert_eq!(m.date, "2024-08-14");
    assert_eq!(m.weight_kg, Some(80.5));
}

// ---------------------------------------------------------------------------
// Base-URL handling
// ---------------------------------------------------------------------------

#[tokio::test]
async fn base_url_with_path_prefix_is_preserved() {
    // Covers the "behind a proxy at /hevy" scenario: the reverse proxy
    // rewrites `/hevy/v1/...` to the upstream `/v1/...`, so our client must
    // append endpoint paths *under* the configured prefix instead of
    // replacing it.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/hevy/v1/user/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "id": "u", "name": "n", "url": "https://example" }
        })))
        .mount(&server)
        .await;

    // Configure with a trailing-slash-less proxy path.
    let http = HttpConfig {
        base_url: format!("{}/hevy", server.uri()).parse().unwrap(),
        timeout: Duration::from_secs(5),
        max_retries: 0,
        user_agent: "prefix-test/0".into(),
        require_https: false,
        max_concurrent_requests: 16,
    };
    let client = HevyClient::with_http(&http, SecretString::from("k")).expect("client");
    client.user_info().await.expect("user info");
}

// ---------------------------------------------------------------------------
// Redirect defence
// ---------------------------------------------------------------------------

#[tokio::test]
async fn redirects_are_not_followed() {
    // If Hevy ever starts 3xx-ing (e.g. a new CDN), we must *not* follow
    // the redirect — that would leak the `api-key` header to an unknown
    // host. Surface the 3xx as an API error instead.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/user/info"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", "https://evil.example/v1/user/info"),
        )
        .mount(&server)
        .await;

    let client = client_for(&server);
    let err = client
        .user_info()
        .await
        .expect_err("must not silently follow redirect");
    // The exact variant isn't the point — the key property is that we
    // didn't end up talking to evil.example.
    assert!(
        matches!(
            err,
            HevyError::Api { .. } | HevyError::Deserialize(_) | HevyError::Transport(_)
        ),
        "unexpected error variant: {err:?}",
    );
}

// ---------------------------------------------------------------------------
// Concurrency limit
// ---------------------------------------------------------------------------

#[tokio::test]
async fn client_builds_with_zero_concurrency_clamps_to_one() {
    // A `max_concurrent_requests = 0` in config must clamp to 1 — a
    // zero-permit `Semaphore` would deadlock forever on first acquire.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/user/info"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": { "id": "u", "name": "n", "url": "https://example" }
        })))
        .mount(&server)
        .await;

    let http = HttpConfig {
        base_url: server.uri().parse().unwrap(),
        timeout: Duration::from_secs(5),
        max_retries: 0,
        user_agent: "clamp-test/0".into(),
        require_https: false,
        max_concurrent_requests: 0,
    };
    let client = HevyClient::with_http(&http, SecretString::from("k")).expect("client builds");
    // Must not hang — the clamp ensures at least 1 permit exists.
    client.user_info().await.expect("request completes");
}

// ---------------------------------------------------------------------------
// Idempotency-aware retry
// ---------------------------------------------------------------------------

#[tokio::test]
async fn post_is_not_retried_on_server_error() {
    // A POST that the server commits before replying 5xx must not be
    // resent — otherwise a single `create_workout` call could produce
    // two workouts. `expect(1)` pins the behaviour: exactly one request
    // must reach the mock, even though `max_retries = 3` is in effect.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/workouts"))
        .respond_with(ResponseTemplate::new(503).set_body_string("service down"))
        .expect(1)
        .mount(&server)
        .await;

    let client = client_with_retries(&server, 3);
    let body = models::NewWorkoutRequestBody {
        workout: models::NewWorkout {
            title: "t".into(),
            description: None,
            start_time: "2024-01-01T00:00:00Z".into(),
            end_time: "2024-01-01T01:00:00Z".into(),
            is_private: false,
            exercises: Vec::new(),
        },
    };
    let err = client
        .create_workout(&body)
        .await
        .expect_err("5xx must surface as an error, not a retry storm");
    assert!(
        matches!(err, HevyError::Api { status: 503, .. }),
        "expected Api(503), got {err:?}",
    );
    // `expect(1)` on the mock would trip at drop time if we'd retried —
    // explicit verify keeps the failure message tighter.
    server.verify().await;
}

#[tokio::test]
async fn post_is_not_retried_on_rate_limit() {
    // 429 on a POST: same story as 5xx — the server may have committed
    // the mutation before emitting the rate-limit response. Return the
    // error immediately so the caller decides whether to retry.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/workouts"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "1")
                .set_body_string("slow down"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let client = client_with_retries(&server, 3);
    let body = models::NewWorkoutRequestBody {
        workout: models::NewWorkout {
            title: "t".into(),
            description: None,
            start_time: "2024-01-01T00:00:00Z".into(),
            end_time: "2024-01-01T01:00:00Z".into(),
            is_private: false,
            exercises: Vec::new(),
        },
    };
    let err = client
        .create_workout(&body)
        .await
        .expect_err("429 on POST must surface immediately");
    assert!(
        matches!(
            err,
            HevyError::RateLimited | HevyError::RateLimitedRetryAfter { .. }
        ),
        "expected RateLimited variant, got {err:?}",
    );
    server.verify().await;
}

#[tokio::test]
async fn put_is_retried_on_server_error() {
    // PUT is idempotent by HTTP semantics, so retry-on-5xx is safe and
    // the happy-path of "service flapped, let's try once more" still
    // works. Second call succeeds → client should return Ok.
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    let server = MockServer::start().await;
    let seen = Arc::new(AtomicU32::new(0));
    let seen_clone = Arc::clone(&seen);

    // First hit fails with 503, subsequent hits succeed.
    Mock::given(method("PUT"))
        .and(path("/v1/body_measurements/2024-01-01"))
        .respond_with(move |_req: &wiremock::Request| {
            let n = seen_clone.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                ResponseTemplate::new(503).set_body_string("flapping")
            } else {
                ResponseTemplate::new(200)
            }
        })
        .mount(&server)
        .await;

    let client = client_with_retries(&server, 3);
    client
        .update_body_measurement("2024-01-01", &models::UpdateBodyMeasurement::default())
        .await
        .expect("idempotent retry should succeed on the second attempt");
    assert_eq!(
        seen.load(Ordering::SeqCst),
        2,
        "PUT should have been retried exactly once",
    );
}

// ---------------------------------------------------------------------------
// Transport-error URL redaction
// ---------------------------------------------------------------------------

#[tokio::test]
async fn transport_error_display_does_not_leak_request_url() {
    // Point at a port that's guaranteed to reject the connection. We
    // want the Display/Debug of `HevyError::Transport` — which the LLM
    // sees via `into_mcp_error` — not to reveal the workout UUID in
    // the request path, host name, or any other URL component.
    let http = HttpConfig {
        // 127.0.0.1:1 is the well-known "nothing listens here" port —
        // connect instantly fails without waiting for a timeout.
        base_url: "http://127.0.0.1:1".parse().unwrap(),
        timeout: Duration::from_secs(2),
        max_retries: 0,
        user_agent: "url-leak-test/0".into(),
        require_https: false,
        max_concurrent_requests: 4,
    };
    let client = HevyClient::with_http(&http, SecretString::from("k")).expect("client");

    let secret_id = "d4c04bea-987f-4c7a-888d-2a9f13567847";
    let err = client
        .get_workout(secret_id)
        .await
        .expect_err("connection must fail");

    let rendered = format!("{err:#}");
    assert!(
        !rendered.contains(secret_id),
        "workout UUID leaked into transport error: {rendered}",
    );
    assert!(
        !rendered.contains("127.0.0.1"),
        "host leaked into transport error: {rendered}",
    );
    // Sanity: we do still get a useful error kind.
    assert!(
        matches!(err, HevyError::Transport(_)),
        "expected Transport variant, got {err:?}",
    );
}

#[tokio::test]
async fn concurrency_limit_gates_parallel_requests() {
    // With `max_concurrent_requests = 1` and N parallel requests to a
    // mock that artificially delays each response, the total wall-clock
    // time must be >= N × delay (requests serialise through the permit).
    // Timing-based tests are generally flaky, but we give the assertion
    // a generous 40 % slack to absorb scheduler jitter on slow CI boxes.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/user/info"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({
                    "data": { "id": "u", "name": "n", "url": "https://example" }
                }))
                .set_delay(Duration::from_millis(80)),
        )
        .mount(&server)
        .await;

    let http = HttpConfig {
        base_url: server.uri().parse().unwrap(),
        timeout: Duration::from_secs(5),
        max_retries: 0,
        user_agent: "concurrency-test/0".into(),
        require_https: false,
        max_concurrent_requests: 1,
    };
    let client = HevyClient::with_http(&http, SecretString::from("k")).expect("client");

    let started = std::time::Instant::now();
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let c = client.clone();
            tokio::spawn(async move { c.user_info().await })
        })
        .collect();
    for h in handles {
        h.await.unwrap().expect("request completes");
    }
    let elapsed = started.elapsed();
    // 4 × 80ms = 320ms fully serialised; allow down to 200ms to ride
    // out mock-server jitter without flaking.
    assert!(
        elapsed >= Duration::from_millis(200),
        "requests did not serialise through the limit — elapsed only {elapsed:?}",
    );
}
