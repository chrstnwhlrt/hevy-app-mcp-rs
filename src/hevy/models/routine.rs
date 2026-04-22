//! Routine resource — reusable workout templates.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::common::{
    RepRange, RestSeconds, SetType, SetTypeKind, deserialize_flex_i64, deserialize_flex_opt_i64,
};

// ---------------------------------------------------------------------------
// Responses
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RoutineSet {
    /// Position of the set inside the exercise (0-based).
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
    pub rep_range: Option<RepRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_meters: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpe: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_metric: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RoutineExercise {
    /// Position of the exercise inside the routine (0-based).
    #[serde(deserialize_with = "deserialize_flex_i64")]
    pub index: i64,
    pub title: String,
    /// Rest time between sets. See [`RestSeconds`] — the server returns
    /// either an integer or a string depending on the endpoint, which we
    /// surface faithfully.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_seconds: Option<RestSeconds>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub exercise_template_id: String,
    /// `null` means the exercise is not in a superset. See also the note on
    /// [`super::workout::WorkoutExercise::superset_id`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superset_id: Option<i64>,
    pub sets: Vec<RoutineSet>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Routine {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<i64>,
    pub updated_at: String,
    pub created_at: String,
    pub exercises: Vec<RoutineExercise>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RoutinesList {
    pub page: u32,
    pub page_count: u32,
    /// Defensive `#[serde(default)]` — same pattern as the other list
    /// responses; guards against the Hevy-API habit of omitting empty
    /// arrays.
    #[serde(default)]
    pub routines: Vec<Routine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RoutineEnvelope {
    pub routine: Routine,
}

/// Envelope wrapping the response of `POST /v1/routines` and
/// `PUT /v1/routines/{id}`.
///
/// Hevy's actual wire shape is `{"routine": [Routine]}` (array with one
/// element), even though `GET /v1/routines/{id}` returns
/// `{"routine": Routine}` (object, not array). We accept the quirk at the
/// boundary and present a plain `Routine` to callers.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct RoutineMutationEnvelope {
    pub routine: Vec<Routine>,
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewRoutineSet {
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
    /// Rep range, only applicable to routine (template) sets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rep_range: Option<RepRange>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewRoutineExercise {
    pub exercise_template_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub superset_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rest_seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub sets: Vec<NewRoutineSet>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewRoutine {
    pub title: String,
    /// Folder id. `None` is serialised as explicit JSON `null`, which
    /// Hevy's POST endpoint requires — omitting the key entirely surfaces
    /// as `Invalid routine folder id: undefined` server-side. `null`
    /// drops the routine into the default "My Routines" folder.
    pub folder_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub exercises: Vec<NewRoutineExercise>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewRoutineRequestBody {
    pub routine: NewRoutine,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateRoutine {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub exercises: Vec<NewRoutineExercise>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateRoutineRequestBody {
    pub routine: UpdateRoutine,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn new_routine_serialises_absent_folder_id_as_null() {
        // Regression: Hevy's POST /v1/routines rejects the request with
        // `Invalid routine folder id: undefined` when the `folder_id` key
        // is missing. Make sure we serialise `None` as explicit JSON null.
        let body = NewRoutineRequestBody {
            routine: NewRoutine {
                title: "T".into(),
                folder_id: None,
                notes: None,
                exercises: vec![],
            },
        };
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(
            json.get("routine")
                .and_then(|r| r.get("folder_id"))
                .cloned(),
            Some(serde_json::Value::Null),
            "folder_id must be present (even if null), got: {json}",
        );
    }

    #[test]
    fn routine_mutation_envelope_deserialises_array_form() {
        // POST /v1/routines and PUT /v1/routines/{id} wrap in an array.
        let json = serde_json::json!({
            "routine": [{
                "id": "r1",
                "title": "T",
                "folder_id": null,
                "updated_at": "2026-04-21T00:00:00Z",
                "created_at": "2026-04-21T00:00:00Z",
                "exercises": []
            }]
        });
        let env: RoutineMutationEnvelope = serde_json::from_value(json).unwrap();
        assert_eq!(env.routine.len(), 1);
        assert_eq!(env.routine[0].id, "r1");
    }

    #[test]
    fn routine_exercise_reads_superset_id_singular_wire_key() {
        // Regression: live-verified 2026-04-21 — wire key is singular.
        let exercise: RoutineExercise = serde_json::from_value(serde_json::json!({
            "index": 0,
            "title": "Bench Press (Barbell)",
            "exercise_template_id": "79D0BB3A",
            "superset_id": 7,
            "sets": []
        }))
        .unwrap();
        assert_eq!(exercise.superset_id, Some(7));
    }
}
