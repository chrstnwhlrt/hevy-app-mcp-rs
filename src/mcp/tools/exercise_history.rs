//! Per-exercise history tool.

use rmcp::{Json, handler::server::wrapper::Parameters, schemars, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{error::HevyError, hevy::models::ExerciseHistory, mcp::server::Server};

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ExerciseHistoryArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Exercise template ID to look up history for. Find IDs via
    /// `list_exercise_templates` or `search_exercise_templates`.
    pub exercise_template_id: String,
    /// Optional inclusive start date in ISO 8601 (e.g. `2024-01-01T00:00:00Z`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    /// Optional inclusive end date in ISO 8601.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
}

#[tool_router(router = exercise_history_router, vis = "pub(crate)")]
impl Server {
    #[tool(
        name = "get_exercise_history",
        description = "Return every set ever performed for a given exercise template, optionally filtered by date range."
    )]
    pub async fn get_exercise_history_tool(
        &self,
        Parameters(args): Parameters<ExerciseHistoryArgs>,
    ) -> Result<Json<ExerciseHistory>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        client
            .exercise_history(
                &args.exercise_template_id,
                args.start_date.as_deref(),
                args.end_date.as_deref(),
            )
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }
}
