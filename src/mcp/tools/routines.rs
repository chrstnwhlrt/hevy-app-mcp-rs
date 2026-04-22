//! Tools for listing, inspecting, creating and updating routines
//! (reusable workout templates).

use rmcp::{Json, handler::server::wrapper::Parameters, schemars, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    error::HevyError,
    hevy::models::{
        NewRoutine, NewRoutineExercise, NewRoutineRequestBody, NewRoutineSet, RepRange,
        RestSeconds, Routine, RoutineExercise, RoutineSet, RoutinesList, SetType, SetTypeKind,
        UpdateRoutine, UpdateRoutineRequestBody,
    },
    mcp::{server::Server, tools::util::clamp_page_size},
};

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListRoutinesArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Page number starting at 1. Defaults to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub page: Option<u32>,

    /// Routines per page. Server caps this at 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 10))]
    pub page_size: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetRoutineArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// The routine's UUID, as returned by `list_routines` or `create_routine`.
    pub routine_id: String,
}

/// Single set inside a routine template.
///
/// Every numeric field is optional; include only what's meaningful for
/// the exercise modality (e.g. `weight_kg` + `reps` for a strength
/// exercise, `duration_seconds` for a plank, `distance_meters` +
/// `duration_seconds` for cardio). The `rep_range_*` pair is the one
/// thing routine sets have that workout sets don't.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
pub struct TemplateSetInput {
    /// Kind of set. Defaults to `normal`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_type: Option<SetType>,
    /// Target weight in kilograms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight_kg: Option<f64>,
    /// Target number of repetitions. For open-ended rep targets use the
    /// `rep_range_start` / `rep_range_end` pair instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reps: Option<u32>,
    /// Distance in meters (for cardio templates).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_meters: Option<u32>,
    /// Duration in seconds (for plank / cardio templates).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<u32>,
    /// Custom metric used by e.g. stair-machine exercises (floors / steps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_metric: Option<f64>,
    /// Lower bound of an optional rep range (e.g. `5` for "5–8 reps").
    /// Routine-template-only; workouts log an exact `reps` instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rep_range_start: Option<f64>,
    /// Upper bound of an optional rep range (e.g. `8` for "5–8 reps").
    /// Routine-template-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rep_range_end: Option<f64>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct TemplateExerciseInput {
    /// Exercise template ID, e.g. `D04AC939`. Use `list_exercise_templates`
    /// or `search_exercise_templates` to find IDs.
    pub exercise_template_id: String,
    /// Optional superset grouping. Two or more exercises in the same
    /// routine sharing the same non-null integer form a superset (alternate
    /// sets between them). Example: pass `superset_id: 1` on two exercises
    /// to pair them up. Unique integers per superset group; exercises
    /// without a superset omit the field (or pass `null`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superset_id: Option<i64>,
    /// Rest between sets in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_seconds: Option<u32>,
    /// Free-form notes attached to this exercise in the routine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Prescribed sets for this exercise, in the order they should be performed.
    pub sets: Vec<TemplateSetInput>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateRoutineArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// The routine title, e.g. "April Leg Day".
    pub title: String,
    /// Optional folder ID (as returned by `list_routine_folders`). Omit
    /// to place the new routine in the default "My Routines" folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<i64>,
    /// Free-form notes for the routine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Exercises that make up the routine, in performance order.
    pub exercises: Vec<TemplateExerciseInput>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpdateRoutineArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// UUID of the routine to update, as returned by `list_routines`
    /// or `create_routine`.
    pub routine_id: String,
    /// New title.
    pub title: String,
    /// New notes. Absent means "set to empty".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Full replacement exercise list.
    pub exercises: Vec<TemplateExerciseInput>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct PatchRoutineArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// UUID of the routine to update, as returned by `list_routines`
    /// or `create_routine`.
    pub routine_id: String,
    /// New title. Omit to keep the existing title unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// New exercise list — full replacement, just like on `update_routine`.
    /// Omit to keep the existing exercises (including their sets, notes,
    /// superset groupings and rest periods) unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exercises: Option<Vec<TemplateExerciseInput>>,
}

#[tool_router(router = routines_router, vis = "pub(crate)")]
impl Server {
    #[tool(
        name = "list_routines",
        description = "List routines (reusable workout templates) on the target account, most recent first."
    )]
    pub async fn list_routines_tool(
        &self,
        Parameters(args): Parameters<ListRoutinesArgs>,
    ) -> Result<Json<RoutinesList>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let page = args.page.unwrap_or(1);
        let page_size = clamp_page_size(args.page_size, 10);
        client
            .list_routines(page, page_size)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "get_routine",
        description = "Fetch a single routine by its UUID, including all template exercises and sets."
    )]
    pub async fn get_routine_tool(
        &self,
        Parameters(args): Parameters<GetRoutineArgs>,
    ) -> Result<Json<Routine>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        client
            .get_routine(&args.routine_id)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "create_routine",
        description = "Create a new routine. `folder_id` is the integer ID of an existing routine folder, or omit to use the default folder. Fails with HTTP 403 if the account's routine limit has been reached."
    )]
    pub async fn create_routine_tool(
        &self,
        Parameters(args): Parameters<CreateRoutineArgs>,
    ) -> Result<Json<Routine>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let body = build_create(args);
        client
            .create_routine(&body)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "update_routine",
        description = "Replace an existing routine's title, notes, and exercise list — full replace semantics on all three. Folder membership is not editable via this endpoint. Use `patch_routine` if you only want to change the title and keep exercises untouched (or vice versa)."
    )]
    pub async fn update_routine_tool(
        &self,
        Parameters(args): Parameters<UpdateRoutineArgs>,
    ) -> Result<Json<Routine>, rmcp::ErrorData> {
        let UpdateRoutineArgs {
            account,
            routine_id,
            title,
            notes,
            exercises,
        } = args;
        let client = self
            .client_for(account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let exercises = exercises.into_iter().map(build_exercise).collect();
        let body = UpdateRoutineRequestBody {
            routine: UpdateRoutine {
                title,
                notes,
                exercises,
            },
        };
        client
            .update_routine(&routine_id, &body)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "patch_routine",
        description = "Partially update a routine — fields you omit keep their existing value. Internally does GET + merge + PUT. Supply `title` to rename without rewriting the exercise list, or supply `exercises` to replace the exercise list without having to repeat the title. Caveat: top-level `notes` is not returned on the GET endpoint (Hevy limitation) so this tool cannot round-trip it — if you need to set or keep specific notes, use `update_routine` explicitly."
    )]
    // Race note: same GET-then-PUT shape as `upsert_body_measurement`.
    // Hevy exposes no ETag/If-Match machinery, so a concurrent write
    // against the same routine (e.g. the mobile app editing in
    // parallel) can be lost. The window is narrow — one round trip —
    // and only applies to real parallel edits of *the same* routine;
    // unrelated routines are unaffected. Callers that need tighter
    // guarantees should prefer `update_routine` with the fully
    //-specified replacement body.
    pub async fn patch_routine_tool(
        &self,
        Parameters(args): Parameters<PatchRoutineArgs>,
    ) -> Result<Json<Routine>, rmcp::ErrorData> {
        let PatchRoutineArgs {
            account,
            routine_id,
            title,
            exercises,
        } = args;

        let client = self
            .client_for(account.as_deref())
            .map_err(HevyError::into_mcp_error)?;

        let existing = client
            .get_routine(&routine_id)
            .await
            .map_err(HevyError::into_mcp_error)?;

        let merged_title = title.unwrap_or(existing.title);
        let merged_exercises: Vec<NewRoutineExercise> = match exercises {
            Some(list) => list.into_iter().map(build_exercise).collect(),
            None => existing
                .exercises
                .into_iter()
                .map(routine_exercise_to_new)
                .collect(),
        };

        let body = UpdateRoutineRequestBody {
            routine: UpdateRoutine {
                title: merged_title,
                // Top-level notes are invisible on GET, so we can't
                // round-trip them. Leaving absent; Hevy's behaviour for
                // a missing `notes` on PUT is not observable via the
                // public API. Callers who care about notes should use
                // `update_routine`.
                notes: None,
                exercises: merged_exercises,
            },
        };
        client
            .update_routine(&routine_id, &body)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }
}

fn build_create(args: CreateRoutineArgs) -> NewRoutineRequestBody {
    let exercises = args.exercises.into_iter().map(build_exercise).collect();
    NewRoutineRequestBody {
        routine: NewRoutine {
            title: args.title,
            folder_id: args.folder_id,
            notes: args.notes,
            exercises,
        },
    }
}

fn build_exercise(input: TemplateExerciseInput) -> NewRoutineExercise {
    let sets = input.sets.into_iter().map(build_set).collect();
    NewRoutineExercise {
        exercise_template_id: input.exercise_template_id,
        superset_id: input.superset_id,
        rest_seconds: input.rest_seconds,
        notes: input.notes,
        sets,
    }
}

fn build_set(input: TemplateSetInput) -> NewRoutineSet {
    let rep_range = match (input.rep_range_start, input.rep_range_end) {
        (None, None) => None,
        (start, end) => Some(RepRange { start, end }),
    };
    NewRoutineSet {
        set_type: input.set_type.unwrap_or_default(),
        weight_kg: input.weight_kg,
        reps: input.reps,
        distance_meters: input.distance_meters,
        duration_seconds: input.duration_seconds,
        custom_metric: input.custom_metric,
        rep_range,
    }
}

/// Re-flatten a server-returned [`RoutineExercise`] into the input shape
/// expected by the update endpoint. Used by `patch_routine` to preserve
/// existing exercises verbatim when the caller doesn't supply a new list.
fn routine_exercise_to_new(e: RoutineExercise) -> NewRoutineExercise {
    NewRoutineExercise {
        exercise_template_id: e.exercise_template_id,
        superset_id: e.superset_id,
        rest_seconds: e.rest_seconds.as_ref().and_then(rest_seconds_to_u32),
        notes: e.notes,
        sets: e.sets.into_iter().map(routine_set_to_new).collect(),
    }
}

fn routine_set_to_new(s: RoutineSet) -> NewRoutineSet {
    NewRoutineSet {
        set_type: set_type_kind_to_type(s.set_type),
        weight_kg: s.weight_kg,
        reps: s.reps.and_then(|r| u32::try_from(r).ok()),
        distance_meters: s.distance_meters.and_then(f64_to_u32),
        duration_seconds: s.duration_seconds.and_then(f64_to_u32),
        custom_metric: s.custom_metric,
        rep_range: s.rep_range,
    }
}

/// Best-effort normalise a [`RestSeconds`] back into the `u32` accepted on
/// the input side. Text values like `"90s"` get the unit stripped; any
/// other shape yields `None` so we fall through to no-rest rather than
/// panic.
fn rest_seconds_to_u32(r: &RestSeconds) -> Option<u32> {
    match r {
        RestSeconds::Seconds(n) => u32::try_from(*n).ok(),
        RestSeconds::Text(s) => {
            let trimmed = s.trim();
            let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        }
    }
}

/// Map the forward-compatible read-side enum back to the strict input enum.
/// Unknown variants fall through to `Normal` — pragmatic default that
/// matches how Hevy's own app treats unfamiliar set types on edit.
const fn set_type_kind_to_type(kind: SetTypeKind) -> SetType {
    match kind {
        SetTypeKind::Warmup => SetType::Warmup,
        SetTypeKind::Normal | SetTypeKind::Unknown => SetType::Normal,
        SetTypeKind::Failure => SetType::Failure,
        SetTypeKind::Dropset => SetType::Dropset,
    }
}

/// Narrow a non-negative float to `u32` without silent wrap-around.
fn f64_to_u32(v: f64) -> Option<u32> {
    if v.is_finite() && v >= 0.0 && v <= f64::from(u32::MAX) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(v as u32)
    } else {
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn rest_seconds_to_u32_accepts_integer_form() {
        assert_eq!(rest_seconds_to_u32(&RestSeconds::Seconds(90)), Some(90));
        assert_eq!(rest_seconds_to_u32(&RestSeconds::Seconds(0)), Some(0));
    }

    #[test]
    fn rest_seconds_to_u32_rejects_negative() {
        assert_eq!(rest_seconds_to_u32(&RestSeconds::Seconds(-5)), None);
    }

    #[test]
    fn rest_seconds_to_u32_strips_textual_unit_suffix() {
        assert_eq!(
            rest_seconds_to_u32(&RestSeconds::Text("90s".into())),
            Some(90)
        );
        assert_eq!(
            rest_seconds_to_u32(&RestSeconds::Text("  120 ".into())),
            Some(120)
        );
    }

    #[test]
    fn rest_seconds_to_u32_falls_through_on_garbage() {
        assert_eq!(rest_seconds_to_u32(&RestSeconds::Text("abc".into())), None);
        assert_eq!(rest_seconds_to_u32(&RestSeconds::Text(String::new())), None);
    }

    #[test]
    fn set_type_kind_to_type_maps_each_variant() {
        assert_eq!(set_type_kind_to_type(SetTypeKind::Warmup), SetType::Warmup);
        assert_eq!(set_type_kind_to_type(SetTypeKind::Normal), SetType::Normal);
        assert_eq!(
            set_type_kind_to_type(SetTypeKind::Failure),
            SetType::Failure
        );
        assert_eq!(
            set_type_kind_to_type(SetTypeKind::Dropset),
            SetType::Dropset
        );
        // Unknown falls back to Normal as pragmatic default.
        assert_eq!(set_type_kind_to_type(SetTypeKind::Unknown), SetType::Normal);
    }

    #[test]
    fn f64_to_u32_rejects_out_of_range() {
        assert_eq!(f64_to_u32(-1.0), None);
        assert_eq!(f64_to_u32(f64::INFINITY), None);
        assert_eq!(f64_to_u32(f64::NAN), None);
        assert_eq!(f64_to_u32(f64::from(u32::MAX) + 1.0), None);
    }

    #[test]
    fn f64_to_u32_truncates_fractional_values() {
        assert_eq!(f64_to_u32(42.7), Some(42));
        assert_eq!(f64_to_u32(0.0), Some(0));
        assert_eq!(f64_to_u32(f64::from(u32::MAX)), Some(u32::MAX));
    }
}
