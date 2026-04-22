//! Shared types used across multiple Hevy API endpoints.
//!
//! These map directly onto the shapes defined in the Hevy `OpenAPI` spec.
//! Both `serde` (for wire format) and `schemars` (for MCP tool schemas) are
//! derived so the same type can be re-used in tool inputs where it makes
//! sense.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Set type
// ---------------------------------------------------------------------------

/// Marker for set semantics — used in **request** bodies.
///
/// Strict by design: the LLM-facing input schema should only advertise the
/// four values Hevy accepts. For response deserialisation, see
/// [`SetTypeKind`] which is tolerant of future server-side additions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SetType {
    Warmup,
    #[default]
    Normal,
    Failure,
    Dropset,
}

impl SetType {
    /// Return the exact string that appears on the wire for this variant.
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self {
            Self::Warmup => "warmup",
            Self::Normal => "normal",
            Self::Failure => "failure",
            Self::Dropset => "dropset",
        }
    }
}

/// Set-type variant used in **response** bodies.
///
/// Same four documented variants as [`SetType`], plus a catch-all
/// `Unknown` that lets us deserialise future server-side additions
/// without breaking the client. The LLM sees this in the response schema
/// so it can handle the forward-compat case gracefully.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SetTypeKind {
    Warmup,
    Normal,
    Failure,
    Dropset,
    /// The server returned a value we don't recognise. The variant is
    /// surfaced as `"unknown"` rather than the original string — if that
    /// ever matters for your integration, the raw JSON is still available
    /// on the `HevyError::Deserialize` path at the wire boundary.
    #[serde(other)]
    Unknown,
}

// ---------------------------------------------------------------------------
// Exercise / equipment / muscle enums (mirror Hevy catalogue)
// ---------------------------------------------------------------------------

/// Metric type for a custom exercise.
///
/// Determines which set fields are meaningful (e.g. `weight_reps` uses
/// `weight_kg` + `reps`, `duration` uses `duration_seconds`,
/// `distance_duration` uses both `distance_meters` and `duration_seconds`).
//
// ---------------------------------------------------------------------------
// Maintainer notes (not in the LLM-facing schema):
//
// These are the 8 values `POST /v1/exercise_templates` accepts — the
// Hevy server rejects anything else with an explicit Zod enum error
// listing exactly these variants (live-verified 2026-04-21).
//
// Wire-quirk — Hevy aliases two of these on readback:
// * `bodyweight_reps` (POST) → `bodyweight_weighted` (GET response)
// * `bodyweight_assisted_reps` (POST) → `bodyweight_assisted` (GET response)
//
// That's why `super::exercise::ExerciseTemplate::kind` is typed as a
// plain `String` rather than reusing this enum on the read path: the
// catalogue emits a strictly broader set of type strings than Create
// accepts, including the two rewrites above plus values that only
// appear on built-ins (`floors_duration`, `steps_duration`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CustomExerciseType {
    WeightReps,
    RepsOnly,
    BodyweightReps,
    BodyweightAssistedReps,
    Duration,
    WeightDuration,
    DistanceDuration,
    ShortDistanceWeight,
}

impl CustomExerciseType {
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self {
            Self::WeightReps => "weight_reps",
            Self::RepsOnly => "reps_only",
            Self::BodyweightReps => "bodyweight_reps",
            Self::BodyweightAssistedReps => "bodyweight_assisted_reps",
            Self::Duration => "duration",
            Self::WeightDuration => "weight_duration",
            Self::DistanceDuration => "distance_duration",
            Self::ShortDistanceWeight => "short_distance_weight",
        }
    }
}

/// Muscle groups recognised by the Hevy catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MuscleGroup {
    Abdominals,
    Shoulders,
    Biceps,
    Triceps,
    Forearms,
    Quadriceps,
    Hamstrings,
    Calves,
    Glutes,
    Abductors,
    Adductors,
    Lats,
    UpperBack,
    Traps,
    LowerBack,
    Chest,
    Cardio,
    Neck,
    FullBody,
    Other,
}

impl MuscleGroup {
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self {
            Self::Abdominals => "abdominals",
            Self::Shoulders => "shoulders",
            Self::Biceps => "biceps",
            Self::Triceps => "triceps",
            Self::Forearms => "forearms",
            Self::Quadriceps => "quadriceps",
            Self::Hamstrings => "hamstrings",
            Self::Calves => "calves",
            Self::Glutes => "glutes",
            Self::Abductors => "abductors",
            Self::Adductors => "adductors",
            Self::Lats => "lats",
            Self::UpperBack => "upper_back",
            Self::Traps => "traps",
            Self::LowerBack => "lower_back",
            Self::Chest => "chest",
            Self::Cardio => "cardio",
            Self::Neck => "neck",
            Self::FullBody => "full_body",
            Self::Other => "other",
        }
    }
}

/// Equipment categories recognised by the Hevy catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentCategory {
    None,
    Barbell,
    Dumbbell,
    Kettlebell,
    Machine,
    Plate,
    ResistanceBand,
    Suspension,
    Other,
}

impl EquipmentCategory {
    #[must_use]
    pub const fn as_wire_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Barbell => "barbell",
            Self::Dumbbell => "dumbbell",
            Self::Kettlebell => "kettlebell",
            Self::Machine => "machine",
            Self::Plate => "plate",
            Self::ResistanceBand => "resistance_band",
            Self::Suspension => "suspension",
            Self::Other => "other",
        }
    }
}

// ---------------------------------------------------------------------------
// Compound numeric types
// ---------------------------------------------------------------------------

/// A range of reps used for template (routine) sets. Either bound may be
/// absent to mean "open-ended".
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RepRange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
}

/// Rest time between sets.
///
/// The Hevy `OpenAPI` spec is inconsistent: request bodies take an integer,
/// some response bodies return a string. We accept either on the wire and
/// let downstream consumers decide. New code should prefer [`Self::Seconds`].
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum RestSeconds {
    Seconds(i64),
    Text(String),
}

// ---------------------------------------------------------------------------
// Flexible integer deserialisation
// ---------------------------------------------------------------------------

/// `f64`'s mantissa is only 53 bits, so integers above 2^53 can't be
/// represented exactly — that's the safe-integer boundary for JSON numbers
/// as well. Clamping the accepted float range to this window means the
/// subsequent `as i64` cast is always lossless.
const MAX_EXACT_INT_FLOAT: f64 = 9_007_199_254_740_992.0; // 2^53

/// Serde visitor that accepts JSON integers *or* whole-valued floats and
/// produces an `i64` without ever allocating a [`serde_json::Value`]
/// intermediate.
///
/// The Hevy `OpenAPI` spec declares fields like `index` and `reps` as
/// `"type": "number"`, which covers both forms. Some endpoints emit `10`,
/// others emit `10.0` — this visitor normalises both to a plain integer so
/// the LLM consistently sees `10`, not a mix of `10` and `10.0`. Being a
/// zero-allocation visitor matters for response payloads with many such
/// fields (a workout with 50 sets has 50+ of them).
struct FlexI64Visitor;

impl serde::de::Visitor<'_> for FlexI64Visitor {
    type Value = i64;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an integer-valued JSON number")
    }

    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<i64, E> {
        Ok(v)
    }

    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<i64, E> {
        i64::try_from(v).map_err(|_| E::custom("number too large for i64"))
    }

    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<i64, E> {
        if v.is_finite()
            && v.fract() == 0.0
            && (-MAX_EXACT_INT_FLOAT..=MAX_EXACT_INT_FLOAT).contains(&v)
        {
            // Guarded above: `v` is a whole-valued finite float inside the
            // `i64` safe-integer window, so the cast is lossless.
            #[allow(clippy::cast_possible_truncation)]
            Ok(v as i64)
        } else {
            Err(E::custom(format_args!(
                "expected an integer-valued number, got {v}"
            )))
        }
    }
}

/// Wraps [`FlexI64Visitor`] to add transparent `null`/missing handling
/// when the target is `Option<i64>`. The underlying numeric conversion
/// logic stays identical.
struct FlexOptI64Visitor;

impl<'de> serde::de::Visitor<'de> for FlexOptI64Visitor {
    type Value = Option<i64>;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an integer-valued JSON number or null")
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<Option<i64>, E> {
        Ok(None)
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Option<i64>, E> {
        Ok(None)
    }

    fn visit_some<D: serde::de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Option<i64>, D::Error> {
        deserializer.deserialize_any(FlexI64Visitor).map(Some)
    }

    // Fallbacks for deserializers that call the numeric methods directly
    // without first going through an `Option`-aware layer (serde_json does,
    // but other backends may not).
    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Option<i64>, E> {
        FlexI64Visitor.visit_i64(v).map(Some)
    }
    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Option<i64>, E> {
        FlexI64Visitor.visit_u64(v).map(Some)
    }
    fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Option<i64>, E> {
        FlexI64Visitor.visit_f64(v).map(Some)
    }
}

/// Deserialise an `i64` from either a JSON integer *or* a whole-valued
/// JSON float. See [`FlexI64Visitor`] for the details.
pub(crate) fn deserialize_flex_i64<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserializer.deserialize_any(FlexI64Visitor)
}

/// Like [`deserialize_flex_i64`] but accepts `null` / missing → `None`.
pub(crate) fn deserialize_flex_opt_i64<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserializer.deserialize_option(FlexOptI64Visitor)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn set_type_wire_matches_serde() {
        for st in [
            SetType::Warmup,
            SetType::Normal,
            SetType::Failure,
            SetType::Dropset,
        ] {
            let serialised = serde_json::to_string(&st).unwrap();
            let expected = format!("\"{}\"", st.as_wire_str());
            assert_eq!(serialised, expected);
        }
    }

    #[test]
    fn set_type_kind_round_trips_known_variants() {
        for (wire, expected) in [
            ("warmup", SetTypeKind::Warmup),
            ("normal", SetTypeKind::Normal),
            ("failure", SetTypeKind::Failure),
            ("dropset", SetTypeKind::Dropset),
        ] {
            let parsed: SetTypeKind = serde_json::from_str(&format!("\"{wire}\"")).unwrap();
            assert_eq!(parsed, expected);
        }
    }

    #[test]
    fn set_type_kind_maps_unknown_wire_to_unknown_variant() {
        // Forward-compat: an un-heard-of server value does not break
        // deserialisation, it becomes `Unknown`.
        let parsed: SetTypeKind = serde_json::from_str(r#""cluster""#).unwrap();
        assert_eq!(parsed, SetTypeKind::Unknown);
    }

    #[test]
    fn muscle_group_wire_matches_serde() {
        for mg in [
            MuscleGroup::Chest,
            MuscleGroup::UpperBack,
            MuscleGroup::FullBody,
            MuscleGroup::Other,
        ] {
            let serialised = serde_json::to_string(&mg).unwrap();
            let expected = format!("\"{}\"", mg.as_wire_str());
            assert_eq!(serialised, expected);
        }
    }

    #[test]
    fn rest_seconds_accepts_integer_and_string() {
        let as_int: RestSeconds = serde_json::from_str("90").unwrap();
        assert!(matches!(as_int, RestSeconds::Seconds(90)));
        let as_str: RestSeconds = serde_json::from_str(r#""90s""#).unwrap();
        assert!(matches!(as_str, RestSeconds::Text(_)));
    }

    // ---- flex_i64 ----

    #[derive(Debug, Deserialize)]
    struct HasFlex {
        #[serde(deserialize_with = "deserialize_flex_i64")]
        value: i64,
    }

    #[derive(Debug, Deserialize)]
    struct HasFlexOpt {
        #[serde(default, deserialize_with = "deserialize_flex_opt_i64")]
        value: Option<i64>,
    }

    #[test]
    fn flex_i64_accepts_integer() {
        let v: HasFlex = serde_json::from_str(r#"{"value": 42}"#).unwrap();
        assert_eq!(v.value, 42);
    }

    #[test]
    fn flex_i64_accepts_whole_valued_float() {
        let v: HasFlex = serde_json::from_str(r#"{"value": 42.0}"#).unwrap();
        assert_eq!(v.value, 42);
    }

    #[test]
    fn flex_i64_rejects_fractional_float() {
        let err = serde_json::from_str::<HasFlex>(r#"{"value": 42.5}"#);
        assert!(err.is_err());
    }

    #[test]
    fn flex_opt_i64_accepts_null() {
        let v: HasFlexOpt = serde_json::from_str(r#"{"value": null}"#).unwrap();
        assert!(v.value.is_none());
    }

    #[test]
    fn flex_opt_i64_accepts_integer_and_float() {
        let v: HasFlexOpt = serde_json::from_str(r#"{"value": 10}"#).unwrap();
        assert_eq!(v.value, Some(10));
        let v: HasFlexOpt = serde_json::from_str(r#"{"value": 10.0}"#).unwrap();
        assert_eq!(v.value, Some(10));
    }

    #[test]
    fn flex_opt_i64_accepts_missing() {
        let v: HasFlexOpt = serde_json::from_str("{}").unwrap();
        assert!(v.value.is_none());
    }
}
