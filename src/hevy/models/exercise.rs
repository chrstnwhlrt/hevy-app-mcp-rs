//! Exercise templates (catalogue) and per-exercise history.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::common::{
    CustomExerciseType, EquipmentCategory, MuscleGroup, SetTypeKind, deserialize_flex_opt_i64,
};

// ---------------------------------------------------------------------------
// Exercise templates
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExerciseTemplate {
    pub id: String,
    pub title: String,
    /// Metric type, e.g. `weight_reps`, `duration`, `bodyweight_weighted`.
    ///
    /// Kept as a plain `String` rather than reusing
    /// [`super::common::CustomExerciseType`] on purpose: the read
    /// catalogue is a superset of the writeable types. Live-verified
    /// values include `bodyweight_weighted`, `bodyweight_assisted`,
    /// `floors_duration`, `steps_duration` — none of which are valid
    /// `POST /v1/exercise_templates` inputs. Using `String` lets us
    /// round-trip any catalogue entry without a server-side enum
    /// extension breaking us.
    #[serde(rename = "type")]
    pub kind: String,
    pub primary_muscle_group: String,
    #[serde(default)]
    pub secondary_muscle_groups: Vec<String>,
    pub is_custom: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExerciseTemplatesList {
    pub page: u32,
    pub page_count: u32,
    /// Defensive `#[serde(default)]` — some Hevy list endpoints drop
    /// the array field when empty. Treat that as an empty list.
    #[serde(default)]
    pub exercise_templates: Vec<ExerciseTemplate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewCustomExercise {
    pub title: String,
    pub exercise_type: CustomExerciseType,
    pub equipment_category: EquipmentCategory,
    pub muscle_group: MuscleGroup,
    #[serde(default)]
    pub other_muscles: Vec<MuscleGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewCustomExerciseRequestBody {
    pub exercise: NewCustomExercise,
}

/// The Hevy `OpenAPI` spec declares the POST response as `{ id: integer }`
/// but the catalogue's canonical `id` type is `string` (UUID-ish) on GET
/// endpoints. We accept both to remain forward-compatible.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ExerciseTemplateId {
    Integer(i64),
    String(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreatedExerciseTemplate {
    pub id: ExerciseTemplateId,
}

// ---------------------------------------------------------------------------
// Exercise history
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExerciseHistoryEntry {
    pub workout_id: String,
    pub workout_title: String,
    pub workout_start_time: String,
    pub workout_end_time: String,
    pub exercise_template_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight_kg: Option<f64>,
    /// Number of repetitions. The spec says `integer`; we accept whole-
    /// valued floats too so we stay symmetric with the other endpoints.
    #[serde(
        default,
        deserialize_with = "deserialize_flex_opt_i64",
        skip_serializing_if = "Option::is_none"
    )]
    pub reps: Option<i64>,
    /// Same `number` vs `integer` spec inconsistency as elsewhere — we
    /// use `f64` for uniformity with other distance fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_meters: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpe: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_metric: Option<f64>,
    pub set_type: SetTypeKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExerciseHistory {
    /// Defensive `#[serde(default)]` — Hevy omits empty array fields
    /// on some list endpoints; tolerate the same here.
    #[serde(default)]
    pub exercise_history: Vec<ExerciseHistoryEntry>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn exercise_template_id_accepts_integer_and_string() {
        let int_id: ExerciseTemplateId = serde_json::from_str("123").unwrap();
        assert!(matches!(int_id, ExerciseTemplateId::Integer(123)));
        let str_id: ExerciseTemplateId = serde_json::from_str(r#""abc123""#).unwrap();
        assert!(matches!(str_id, ExerciseTemplateId::String(_)));
    }

    #[test]
    fn template_kind_accepts_server_aliased_type_strings() {
        // Regression (live-verified 2026-04-21): Hevy's GET response
        // exposes type strings the Create-side enum doesn't advertise —
        // because POST-side aliases are rewritten, and built-in
        // templates can use types you can't POST at all.
        //
        // Parsing must not choke on any of these. That's why `kind` is
        // a plain `String`, not a `CustomExerciseType`.
        for wire_type in [
            "weight_reps",
            "reps_only",
            "bodyweight_weighted", // alias for bodyweight_reps (POST)
            "bodyweight_assisted", // alias for bodyweight_assisted_reps (POST)
            "duration",
            "weight_duration",
            "distance_duration",
            "short_distance_weight",
            "floors_duration", // built-in only
            "steps_duration",  // built-in only
        ] {
            let json = serde_json::json!({
                "id": "X",
                "title": "T",
                "type": wire_type,
                "primary_muscle_group": "chest",
                "is_custom": false,
            });
            let tpl: ExerciseTemplate = serde_json::from_value(json)
                .unwrap_or_else(|e| panic!("failed to parse template with type={wire_type}: {e}"));
            assert_eq!(tpl.kind, wire_type);
        }
    }

    #[test]
    fn history_entry_accepts_integer_or_float_reps() {
        let int = serde_json::json!({
            "workout_id": "w",
            "workout_title": "t",
            "workout_start_time": "s",
            "workout_end_time": "e",
            "exercise_template_id": "x",
            "set_type": "normal",
            "reps": 12
        });
        let e: ExerciseHistoryEntry = serde_json::from_value(int).unwrap();
        assert_eq!(e.reps, Some(12));
        assert_eq!(e.set_type, SetTypeKind::Normal);

        let float = serde_json::json!({
            "workout_id": "w",
            "workout_title": "t",
            "workout_start_time": "s",
            "workout_end_time": "e",
            "exercise_template_id": "x",
            "set_type": "normal",
            "reps": 12.0
        });
        let e: ExerciseHistoryEntry = serde_json::from_value(float).unwrap();
        assert_eq!(e.reps, Some(12));
    }
}
