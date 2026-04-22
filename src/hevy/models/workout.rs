//! Workout resource — logged training sessions.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::common::{SetType, SetTypeKind, deserialize_flex_i64, deserialize_flex_opt_i64};

// ---------------------------------------------------------------------------
// Responses (as returned by the API)
// ---------------------------------------------------------------------------

/// A logged set as part of a completed workout exercise.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkoutSet {
    /// Position of the set inside the exercise (0-based, stable ordering).
    #[serde(deserialize_with = "deserialize_flex_i64")]
    pub index: i64,
    #[serde(rename = "type")]
    pub set_type: SetTypeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight_kg: Option<f64>,
    #[serde(
        default,
        deserialize_with = "deserialize_flex_opt_i64",
        skip_serializing_if = "Option::is_none"
    )]
    pub reps: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_meters: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpe: Option<f64>,
    /// Used for e.g. floors or steps on a stair machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_metric: Option<f64>,
}

/// An exercise performed inside a workout.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkoutExercise {
    /// Position of the exercise inside the workout (0-based).
    #[serde(deserialize_with = "deserialize_flex_i64")]
    pub index: i64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub exercise_template_id: String,
    /// `null` means the exercise is not in a superset. Otherwise, exercises
    /// sharing the same `superset_id` form a superset.
    ///
    /// Live-verified against `GET /v1/workouts/{id}` on 2026-04-21:
    /// the wire key is `superset_id` (singular) on both request and
    /// response. An earlier revision of this model used the plural
    /// `supersets_id`, which silently deserialised to `None` and made
    /// supersets appear absent even when the server had stored them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superset_id: Option<i64>,
    pub sets: Vec<WorkoutSet>,
}

/// A full workout record as returned from the API.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Workout {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Set if the workout was logged from a routine template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine_id: Option<String>,
    pub start_time: String,
    pub end_time: String,
    pub updated_at: String,
    pub created_at: String,
    pub exercises: Vec<WorkoutExercise>,
}

/// List response for `GET /v1/workouts`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkoutsList {
    pub page: u32,
    pub page_count: u32,
    /// Defensive: Hevy has been observed to drop array fields entirely
    /// on empty accounts (see `RoutineFoldersList`). Treat a missing
    /// `workouts` key as an empty list rather than a hard deserialise
    /// error.
    #[serde(default)]
    pub workouts: Vec<Workout>,
}

/// Response for `GET /v1/workouts/count`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkoutCount {
    pub workout_count: u64,
}

/// A single event in the `/v1/workouts/events` feed.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum WorkoutEvent {
    /// A workout was created or updated.
    Updated { workout: Box<Workout> },
    /// A workout was deleted.
    Deleted { id: String, deleted_at: String },
}

/// Envelope wrapping the response of `POST /v1/workouts` and
/// `PUT /v1/workouts/{id}`.
///
/// Hevy's actual wire shape is `{"workout": [Workout]}` (array with one
/// element) — not the bare `Workout` the spec advertises. We accept the
/// quirk at the boundary and present a plain `Workout` to callers.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct WorkoutMutationEnvelope {
    pub workout: Vec<Workout>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkoutEventsPage {
    pub page: u32,
    pub page_count: u32,
    /// Hevy omits this key when the account has no events in the window
    /// (empirically verified against the live API). Tolerate by defaulting
    /// to an empty list.
    #[serde(default)]
    pub events: Vec<WorkoutEvent>,
}

// ---------------------------------------------------------------------------
// Requests (inputs accepted by the API)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewWorkoutSet {
    #[serde(rename = "type")]
    pub set_type: SetType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight_kg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reps: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_meters: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_metric: Option<f64>,
    /// Rating of Perceived Exertion. Only the values accepted by the API
    /// pass validation server-side: 6, 7, 7.5, 8, 8.5, 9, 9.5, 10.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rpe: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewWorkoutExercise {
    pub exercise_template_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub superset_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub sets: Vec<NewWorkoutSet>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewWorkout {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// ISO 8601 timestamp of when the workout started.
    pub start_time: String,
    /// ISO 8601 timestamp of when the workout ended.
    pub end_time: String,
    #[serde(default)]
    pub is_private: bool,
    pub exercises: Vec<NewWorkoutExercise>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewWorkoutRequestBody {
    pub workout: NewWorkout,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn workout_event_updated_deserialises() {
        let json = serde_json::json!({
            "type": "updated",
            "workout": {
                "id": "w1",
                "title": "T",
                "start_time": "2024-01-01T00:00:00Z",
                "end_time": "2024-01-01T01:00:00Z",
                "updated_at": "2024-01-01T01:00:00Z",
                "created_at": "2024-01-01T01:00:00Z",
                "exercises": []
            }
        });
        let event: WorkoutEvent = serde_json::from_value(json).unwrap();
        assert!(matches!(event, WorkoutEvent::Updated { .. }));
    }

    #[test]
    fn workout_event_deleted_deserialises() {
        let json = serde_json::json!({
            "type": "deleted",
            "id": "w2",
            "deleted_at": "2024-01-02T00:00:00Z"
        });
        let event: WorkoutEvent = serde_json::from_value(json).unwrap();
        match event {
            WorkoutEvent::Deleted { id, .. } => assert_eq!(id, "w2"),
            WorkoutEvent::Updated { .. } => panic!("expected Deleted"),
        }
    }

    #[test]
    fn workout_without_optional_fields_deserialises() {
        let json = serde_json::json!({
            "id": "w1",
            "title": "T",
            "start_time": "2024-01-01T00:00:00Z",
            "end_time": "2024-01-01T01:00:00Z",
            "updated_at": "2024-01-01T01:00:00Z",
            "created_at": "2024-01-01T01:00:00Z",
            "exercises": []
        });
        let workout: Workout = serde_json::from_value(json).unwrap();
        assert!(workout.description.is_none());
        assert!(workout.routine_id.is_none());
    }

    #[test]
    fn workout_set_accepts_integer_and_float_reps() {
        // Hevy emits `number`, not `integer`, for this field — handle both.
        let int_reps: WorkoutSet = serde_json::from_value(serde_json::json!({
            "index": 0,
            "type": "normal",
            "reps": 10
        }))
        .unwrap();
        assert_eq!(int_reps.reps, Some(10));
        assert_eq!(int_reps.index, 0);

        let float_reps: WorkoutSet = serde_json::from_value(serde_json::json!({
            "index": 0.0,
            "type": "normal",
            "reps": 10.0
        }))
        .unwrap();
        assert_eq!(float_reps.reps, Some(10));
        assert_eq!(float_reps.index, 0);
    }

    #[test]
    fn workout_mutation_envelope_deserialises_array_form() {
        // Regression: POST /v1/workouts and PUT /v1/workouts/{id} wrap
        // the result in `{"workout": [Workout]}` — array, not object.
        let json = serde_json::json!({
            "workout": [{
                "id": "w1",
                "title": "T",
                "description": null,
                "start_time": "2026-04-21T12:00:00Z",
                "end_time": "2026-04-21T13:00:00Z",
                "updated_at": "2026-04-21T13:00:00Z",
                "created_at": "2026-04-21T13:00:00Z",
                "exercises": []
            }]
        });
        let env: WorkoutMutationEnvelope = serde_json::from_value(json).unwrap();
        assert_eq!(env.workout.len(), 1);
        assert_eq!(env.workout[0].id, "w1");
    }

    #[test]
    fn events_page_tolerates_missing_events_array() {
        // Regression: Hevy omits `events` entirely on empty accounts.
        // Live-observed payload: `{"page":1,"page_count":1}` (col 39 is
        // the closing brace).
        let json = serde_json::json!({ "page": 1, "page_count": 1 });
        let page: WorkoutEventsPage = serde_json::from_value(json).unwrap();
        assert_eq!(page.page, 1);
        assert!(page.events.is_empty());
    }

    #[test]
    fn workouts_list_tolerates_missing_workouts_array() {
        let json = serde_json::json!({ "page": 1, "page_count": 0 });
        let list: WorkoutsList = serde_json::from_value(json).unwrap();
        assert!(list.workouts.is_empty());
    }

    #[test]
    fn workout_set_with_unknown_set_type_does_not_crash() {
        // Forward-compat guarantee: unknown `type` value deserialises as
        // `SetTypeKind::Unknown` rather than failing.
        let set: WorkoutSet = serde_json::from_value(serde_json::json!({
            "index": 0,
            "type": "cluster"
        }))
        .unwrap();
        assert_eq!(set.set_type, SetTypeKind::Unknown);
    }

    #[test]
    fn workout_exercise_reads_superset_id_singular_wire_key() {
        // Regression: live-verified 2026-04-21 that Hevy emits the
        // singular `superset_id` on GET responses — an earlier version
        // of the model used the plural `supersets_id`, silently
        // dropping the field to `None`.
        let exercise: WorkoutExercise = serde_json::from_value(serde_json::json!({
            "index": 0,
            "title": "Bench Press (Barbell)",
            "exercise_template_id": "79D0BB3A",
            "superset_id": 1,
            "sets": []
        }))
        .unwrap();
        assert_eq!(exercise.superset_id, Some(1));
    }
}
