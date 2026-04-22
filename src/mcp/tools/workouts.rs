//! Tools for listing, inspecting, creating and updating workouts.

use rmcp::{Json, handler::server::wrapper::Parameters, schemars, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    error::{HevyError, HevyResult},
    hevy::models::{
        NewWorkout, NewWorkoutExercise, NewWorkoutRequestBody, NewWorkoutSet, SetType, Workout,
        WorkoutCount, WorkoutEventsPage, WorkoutsList,
    },
    mcp::{
        server::Server,
        tools::util::{AccountOnlyArgs, clamp_page_size},
    },
};

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListWorkoutsArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Page number starting at 1. Defaults to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub page: Option<u32>,

    /// Number of workouts per page. Server caps this at 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 10))]
    pub page_size: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetWorkoutArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// The workout's UUID, as returned by `list_workouts` or `list_workout_events`.
    pub workout_id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct WorkoutEventsArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Page number starting at 1. Defaults to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub page: Option<u32>,

    /// Items per page. Server caps this at 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 10))]
    pub page_size: Option<u32>,

    /// Only return events strictly after this ISO 8601 timestamp
    /// (e.g. `2024-08-14T12:00:00Z`). Omit to receive the full event
    /// history (the server defaults to the Unix epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

/// Single set inside a workout body.
///
/// Every numeric field is optional; include only what's meaningful for the
/// exercise modality.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
pub struct SetInput {
    /// Kind of set. Defaults to `normal`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_type: Option<SetType>,
    /// Weight lifted in kilograms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight_kg: Option<f64>,
    /// Number of repetitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reps: Option<u32>,
    /// Distance covered in meters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_meters: Option<u32>,
    /// Duration in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<u32>,
    /// Custom metric used by e.g. stair-machine exercises (floors/steps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_metric: Option<f64>,
    /// Rating of Perceived Exertion. Accepted values: 6, 7, 7.5, 8, 8.5, 9, 9.5, 10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpe: Option<f64>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ExerciseInput {
    /// Exercise template ID, e.g. `D04AC939`. Use `list_exercise_templates`
    /// or `search_exercise_templates` to find IDs.
    pub exercise_template_id: String,
    /// Optional superset grouping. Two or more exercises in the same
    /// workout sharing the same non-null integer form a superset (sets
    /// alternate between them). Example: pass `superset_id: 1` on two
    /// exercises to pair them. Unique integers per superset group;
    /// standalone exercises omit the field (or pass `null`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superset_id: Option<i64>,
    /// Free-form notes attached to this exercise in the workout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Sets performed for this exercise, in the order they were executed.
    pub sets: Vec<SetInput>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateWorkoutArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// The workout title, e.g. "Friday Leg Day".
    pub title: String,
    /// Optional free-form description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// ISO 8601 timestamp of when the workout started (required).
    pub start_time: String,
    /// ISO 8601 timestamp of when the workout ended (required).
    pub end_time: String,
    /// If true, the workout is not visible to other users. Defaults to false.
    #[serde(default)]
    pub is_private: bool,
    /// Exercises performed during the workout.
    pub exercises: Vec<ExerciseInput>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpdateWorkoutArgs {
    /// UUID of the workout to update, as returned by `list_workouts`
    /// or `list_workout_events`.
    pub workout_id: String,
    #[serde(flatten)]
    pub body: CreateWorkoutArgs,
}

/// Envelope for [`Server::get_latest_workout_tool`] — keeps the MCP output
/// schema a proper object (MCP forbids non-object roots) while still
/// expressing "maybe there's no workout yet".
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct LatestWorkoutResult {
    /// The most recent workout, or `null` if the account has no workouts yet.
    pub workout: Option<Workout>,
}

#[tool_router(router = workouts_router, vis = "pub(crate)")]
impl Server {
    #[tool(
        name = "list_workouts",
        description = "List workouts (most recent first) with pagination. Defaults to page 1 with up to 10 items."
    )]
    pub async fn list_workouts_tool(
        &self,
        Parameters(args): Parameters<ListWorkoutsArgs>,
    ) -> Result<Json<WorkoutsList>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let page = args.page.unwrap_or(1);
        let page_size = clamp_page_size(args.page_size, 10);
        client
            .list_workouts(page, page_size)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "get_workout",
        description = "Fetch a single workout by its UUID, including every exercise and set."
    )]
    pub async fn get_workout_tool(
        &self,
        Parameters(args): Parameters<GetWorkoutArgs>,
    ) -> Result<Json<Workout>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        client
            .get_workout(&args.workout_id)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "count_workouts",
        description = "Return the total number of workouts on the target account."
    )]
    pub async fn count_workouts_tool(
        &self,
        Parameters(args): Parameters<AccountOnlyArgs>,
    ) -> Result<Json<WorkoutCount>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        client
            .workout_count()
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "list_workout_events",
        description = "List workout update/delete events since a given ISO 8601 timestamp. Newest first. Use this to keep a local cache in sync without re-fetching every workout."
    )]
    pub async fn list_workout_events_tool(
        &self,
        Parameters(args): Parameters<WorkoutEventsArgs>,
    ) -> Result<Json<WorkoutEventsPage>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let page = args.page.unwrap_or(1);
        let page_size = clamp_page_size(args.page_size, 10);
        client
            .workout_events(page, page_size, args.since.as_deref())
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "create_workout",
        description = "Log a new completed workout. `start_time` and `end_time` are required ISO 8601 timestamps; weights in kilograms, distances in meters, durations in seconds."
    )]
    pub async fn create_workout_tool(
        &self,
        Parameters(args): Parameters<CreateWorkoutArgs>,
    ) -> Result<Json<Workout>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let body = build_workout_body(args).map_err(HevyError::into_mcp_error)?;
        client
            .create_workout(&body)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "update_workout",
        description = "Replace the title, timing, privacy flag and exercise list of an existing workout. Full replace semantics — supply everything you want the workout to contain. (Unlike routines and body measurements, workouts do not have a patch/upsert variant.)"
    )]
    pub async fn update_workout_tool(
        &self,
        Parameters(args): Parameters<UpdateWorkoutArgs>,
    ) -> Result<Json<Workout>, rmcp::ErrorData> {
        let UpdateWorkoutArgs { workout_id, body } = args;
        let client = self
            .client_for(body.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let request = build_workout_body(body).map_err(HevyError::into_mcp_error)?;
        client
            .update_workout(&workout_id, &request)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "get_latest_workout",
        description = "Fetch the most recently logged workout in full (all exercises and sets). Shortcut for `list_workouts(page_size=1)`. Returns `{\"workout\": null}` if the account has no workouts yet."
    )]
    pub async fn get_latest_workout_tool(
        &self,
        Parameters(args): Parameters<AccountOnlyArgs>,
    ) -> Result<Json<LatestWorkoutResult>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let page = client
            .list_workouts(1, 1)
            .await
            .map_err(HevyError::into_mcp_error)?;
        Ok(Json(LatestWorkoutResult {
            workout: page.workouts.into_iter().next(),
        }))
    }
}

fn build_workout_body(args: CreateWorkoutArgs) -> HevyResult<NewWorkoutRequestBody> {
    let exercises = args
        .exercises
        .into_iter()
        .map(build_exercise)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(NewWorkoutRequestBody {
        workout: NewWorkout {
            title: args.title,
            description: args.description,
            start_time: args.start_time,
            end_time: args.end_time,
            is_private: args.is_private,
            exercises,
        },
    })
}

fn build_exercise(input: ExerciseInput) -> HevyResult<NewWorkoutExercise> {
    let sets = input
        .sets
        .into_iter()
        .map(build_set)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(NewWorkoutExercise {
        exercise_template_id: input.exercise_template_id,
        superset_id: input.superset_id,
        notes: input.notes,
        sets,
    })
}

fn build_set(input: SetInput) -> HevyResult<NewWorkoutSet> {
    if let Some(rpe) = input.rpe
        && !is_valid_rpe(rpe)
    {
        return Err(HevyError::invalid_input(format!(
            "rpe must be one of 6, 7, 7.5, 8, 8.5, 9, 9.5, 10 (got {rpe})"
        )));
    }
    Ok(NewWorkoutSet {
        set_type: input.set_type.unwrap_or_default(),
        weight_kg: input.weight_kg,
        reps: input.reps,
        distance_meters: input.distance_meters,
        duration_seconds: input.duration_seconds,
        custom_metric: input.custom_metric,
        rpe: input.rpe,
    })
}

/// The API accepts only these discrete RPE values. We check with a small
/// absolute tolerance so JSON round-trips (e.g. 7.5 → 7.5000000001) don't
/// spuriously fail.
fn is_valid_rpe(value: f64) -> bool {
    const ACCEPTED: [f64; 8] = [6.0, 7.0, 7.5, 8.0, 8.5, 9.0, 9.5, 10.0];
    const TOLERANCE: f64 = 1e-6;
    ACCEPTED.iter().any(|v| (v - value).abs() < TOLERANCE)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn rpe_validation_accepts_exact_steps() {
        for v in [6.0, 7.0, 7.5, 8.0, 8.5, 9.0, 9.5, 10.0] {
            assert!(is_valid_rpe(v), "rpe {v} should be valid");
        }
    }

    #[test]
    fn rpe_validation_rejects_off_steps() {
        for v in [5.9, 6.5, 7.25, 10.5] {
            assert!(!is_valid_rpe(v), "rpe {v} should be invalid");
        }
    }

    #[test]
    fn rpe_validation_tolerates_rounding() {
        assert!(is_valid_rpe(7.500_000_000_1));
        assert!(is_valid_rpe(8.499_999_999_9));
    }

    #[test]
    fn set_type_defaults_to_normal_when_absent() {
        let input = SetInput {
            set_type: None,
            weight_kg: Some(100.0),
            reps: Some(5),
            distance_meters: None,
            duration_seconds: None,
            custom_metric: None,
            rpe: None,
        };
        let set = build_set(input).unwrap();
        assert_eq!(set.set_type, SetType::Normal);
    }

    #[test]
    fn invalid_rpe_in_build_set_returns_error() {
        let input = SetInput {
            set_type: None,
            weight_kg: None,
            reps: None,
            distance_meters: None,
            duration_seconds: None,
            custom_metric: None,
            rpe: Some(7.25),
        };
        let err = build_set(input).unwrap_err();
        assert!(matches!(err, HevyError::InvalidInput(_)));
    }
}
