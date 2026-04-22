//! Body measurement entries keyed by date.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A full body-measurement entry.
///
/// Every metric field is optional — log as few or as many as you
/// measured that day. Circumference fields are all **centimetres**,
/// weights are **kilograms**, `fat_percent` is a percentage on the
/// 0–100 scale.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct BodyMeasurement {
    /// Measurement date in `YYYY-MM-DD` format.
    pub date: String,
    /// Total body weight in kilograms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight_kg: Option<f64>,
    /// Lean body mass (total minus fat) in kilograms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lean_mass_kg: Option<f64>,
    /// Body-fat percentage on the 0–100 scale (e.g. `18.5`, not `0.185`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fat_percent: Option<f64>,
    /// Neck circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neck_cm: Option<f64>,
    /// Shoulder circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shoulder_cm: Option<f64>,
    /// Chest circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chest_cm: Option<f64>,
    /// Left bicep circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_bicep_cm: Option<f64>,
    /// Right bicep circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_bicep_cm: Option<f64>,
    /// Left forearm circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_forearm_cm: Option<f64>,
    /// Right forearm circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_forearm_cm: Option<f64>,
    /// Abdomen circumference in centimetres (at the navel).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abdomen: Option<f64>,
    /// Waist circumference in centimetres (at the narrowest point).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waist: Option<f64>,
    /// Hip circumference in centimetres (at the widest point).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hips: Option<f64>,
    /// Left thigh circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_thigh: Option<f64>,
    /// Right thigh circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_thigh: Option<f64>,
    /// Left calf circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_calf: Option<f64>,
    /// Right calf circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_calf: Option<f64>,
}

/// Metric fields for a replace-update of an existing measurement.
///
/// The target `date` lives on the enclosing [`UpdateMeasurementArgs`]
/// wrapper (not here). Units are identical to [`BodyMeasurement`]:
/// kilograms, centimetres, and a 0–100 percentage for body fat.
///
/// **Replace semantics:** any metric field you omit is reset to `null`
/// server-side. To merge a partial update on top of the existing
/// entry, use the `upsert_body_measurement` tool instead.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct UpdateBodyMeasurement {
    /// Total body weight in kilograms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight_kg: Option<f64>,
    /// Lean body mass (total minus fat) in kilograms.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lean_mass_kg: Option<f64>,
    /// Body-fat percentage on the 0–100 scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fat_percent: Option<f64>,
    /// Neck circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neck_cm: Option<f64>,
    /// Shoulder circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shoulder_cm: Option<f64>,
    /// Chest circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chest_cm: Option<f64>,
    /// Left bicep circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_bicep_cm: Option<f64>,
    /// Right bicep circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_bicep_cm: Option<f64>,
    /// Left forearm circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_forearm_cm: Option<f64>,
    /// Right forearm circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_forearm_cm: Option<f64>,
    /// Abdomen circumference in centimetres (at the navel).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abdomen: Option<f64>,
    /// Waist circumference in centimetres (at the narrowest point).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waist: Option<f64>,
    /// Hip circumference in centimetres (at the widest point).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hips: Option<f64>,
    /// Left thigh circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_thigh: Option<f64>,
    /// Right thigh circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_thigh: Option<f64>,
    /// Left calf circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_calf: Option<f64>,
    /// Right calf circumference in centimetres.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_calf: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BodyMeasurementsList {
    pub page: u32,
    pub page_count: u32,
    /// Defensive `#[serde(default)]` against the Hevy-API quirk of dropping
    /// empty array fields entirely — see `RoutineFoldersList`.
    #[serde(default)]
    pub body_measurements: Vec<BodyMeasurement>,
}

impl BodyMeasurement {
    /// Build the update payload for `PUT /v1/body_measurements/{date}` from
    /// this measurement — same metrics, without the date (it lives in the
    /// URL).
    #[must_use]
    pub const fn to_update(&self) -> UpdateBodyMeasurement {
        UpdateBodyMeasurement {
            weight_kg: self.weight_kg,
            lean_mass_kg: self.lean_mass_kg,
            fat_percent: self.fat_percent,
            neck_cm: self.neck_cm,
            shoulder_cm: self.shoulder_cm,
            chest_cm: self.chest_cm,
            left_bicep_cm: self.left_bicep_cm,
            right_bicep_cm: self.right_bicep_cm,
            left_forearm_cm: self.left_forearm_cm,
            right_forearm_cm: self.right_forearm_cm,
            abdomen: self.abdomen,
            waist: self.waist,
            hips: self.hips,
            left_thigh: self.left_thigh,
            right_thigh: self.right_thigh,
            left_calf: self.left_calf,
            right_calf: self.right_calf,
        }
    }

    /// Overlay `patch` onto `self` — every `Some` field on `patch` overrides
    /// the corresponding field on `self`; `None` fields preserve `self`'s
    /// value. The resulting `date` is taken from `patch` (both should match
    /// anyway).
    #[must_use]
    pub fn merged_with(mut self, patch: Self) -> Self {
        self.date = patch.date;
        self.weight_kg = patch.weight_kg.or(self.weight_kg);
        self.lean_mass_kg = patch.lean_mass_kg.or(self.lean_mass_kg);
        self.fat_percent = patch.fat_percent.or(self.fat_percent);
        self.neck_cm = patch.neck_cm.or(self.neck_cm);
        self.shoulder_cm = patch.shoulder_cm.or(self.shoulder_cm);
        self.chest_cm = patch.chest_cm.or(self.chest_cm);
        self.left_bicep_cm = patch.left_bicep_cm.or(self.left_bicep_cm);
        self.right_bicep_cm = patch.right_bicep_cm.or(self.right_bicep_cm);
        self.left_forearm_cm = patch.left_forearm_cm.or(self.left_forearm_cm);
        self.right_forearm_cm = patch.right_forearm_cm.or(self.right_forearm_cm);
        self.abdomen = patch.abdomen.or(self.abdomen);
        self.waist = patch.waist.or(self.waist);
        self.hips = patch.hips.or(self.hips);
        self.left_thigh = patch.left_thigh.or(self.left_thigh);
        self.right_thigh = patch.right_thigh.or(self.right_thigh);
        self.left_calf = patch.left_calf.or(self.left_calf);
        self.right_calf = patch.right_calf.or(self.right_calf);
        self
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn merged_with_preserves_fields_absent_in_patch() {
        let existing = BodyMeasurement {
            date: "2026-04-20".into(),
            weight_kg: Some(80.0),
            chest_cm: Some(102.5),
            waist: Some(82.0),
            ..Default::default()
        };
        let patch = BodyMeasurement {
            date: "2026-04-20".into(),
            weight_kg: Some(79.5), // override
            // chest_cm and waist not specified → should survive
            ..Default::default()
        };
        let merged = existing.merged_with(patch);
        assert_eq!(merged.weight_kg, Some(79.5));
        assert_eq!(merged.chest_cm, Some(102.5));
        assert_eq!(merged.waist, Some(82.0));
    }

    #[test]
    fn merged_with_takes_date_from_patch() {
        let existing = BodyMeasurement {
            date: "2026-04-19".into(),
            weight_kg: Some(80.0),
            ..Default::default()
        };
        let patch = BodyMeasurement {
            date: "2026-04-20".into(),
            ..Default::default()
        };
        let merged = existing.merged_with(patch);
        assert_eq!(merged.date, "2026-04-20");
        assert_eq!(merged.weight_kg, Some(80.0));
    }

    #[test]
    fn to_update_copies_all_metric_fields() {
        let m = BodyMeasurement {
            date: "2026-04-20".into(),
            weight_kg: Some(80.0),
            fat_percent: Some(18.0),
            left_bicep_cm: Some(36.0),
            ..Default::default()
        };
        let u = m.to_update();
        assert_eq!(u.weight_kg, Some(80.0));
        assert_eq!(u.fat_percent, Some(18.0));
        assert_eq!(u.left_bicep_cm, Some(36.0));
        assert_eq!(u.right_bicep_cm, None);
    }
}
