//! Tools for managing body measurements.

use rmcp::{Json, handler::server::wrapper::Parameters, schemars, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    error::HevyError,
    hevy::models::{BodyMeasurement, BodyMeasurementsList, UpdateBodyMeasurement},
    mcp::{
        server::Server,
        tools::util::{OperationAck, clamp_page_size},
    },
};

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListMeasurementsArgs {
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
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct MeasurementDateArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Measurement date in `YYYY-MM-DD` format.
    pub date: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateMeasurementArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    #[serde(flatten)]
    pub measurement: BodyMeasurement,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpdateMeasurementArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Measurement date in `YYYY-MM-DD` format.
    pub date: String,
    #[serde(flatten)]
    pub body: UpdateBodyMeasurement,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct UpsertMeasurementArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    #[serde(flatten)]
    pub measurement: BodyMeasurement,
}

#[tool_router(router = body_measurements_router, vis = "pub(crate)")]
impl Server {
    #[tool(
        name = "list_body_measurements",
        description = "List body-measurement entries, most recent first."
    )]
    pub async fn list_body_measurements_tool(
        &self,
        Parameters(args): Parameters<ListMeasurementsArgs>,
    ) -> Result<Json<BodyMeasurementsList>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let page = args.page.unwrap_or(1);
        let page_size = clamp_page_size(args.page_size, 10);
        client
            .list_body_measurements(page, page_size)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "get_body_measurement",
        description = "Fetch the measurement entry for a specific date (YYYY-MM-DD)."
    )]
    pub async fn get_body_measurement_tool(
        &self,
        Parameters(args): Parameters<MeasurementDateArgs>,
    ) -> Result<Json<BodyMeasurement>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        client
            .get_body_measurement(&args.date)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "create_body_measurement",
        description = "Create a new body-measurement entry. All metric fields are optional — include only what you measured. Fails with HTTP 409 if an entry for that date already exists; for the common case of \"log what I measured today, keep any previously-logged fields intact\", prefer `upsert_body_measurement`."
    )]
    pub async fn create_body_measurement_tool(
        &self,
        Parameters(args): Parameters<CreateMeasurementArgs>,
    ) -> Result<Json<OperationAck>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        client
            .create_body_measurement(&args.measurement)
            .await
            .map(|()| Json(OperationAck::success()))
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "update_body_measurement",
        description = "Replace the measurement entry for a date. WARNING: any metric field you omit is reset to null — include every field you want to preserve. Use `upsert_body_measurement` if you want partial-update semantics (merge on top of existing)."
    )]
    pub async fn update_body_measurement_tool(
        &self,
        Parameters(args): Parameters<UpdateMeasurementArgs>,
    ) -> Result<Json<OperationAck>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        client
            .update_body_measurement(&args.date, &args.body)
            .await
            .map(|()| Json(OperationAck::success()))
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "upsert_body_measurement",
        description = "Insert or partially update a body-measurement entry with merge semantics — fields you omit keep whatever value the existing entry (if any) had. One tool call for the common case: \"record today's weight, leave yesterday's skinfolds alone\". Returns the full merged measurement as it now sits on the server."
    )]
    // Race note: merge is implemented as GET-then-PUT, and Hevy's public
    // API has no ETag / If-Match primitive we could use to make it
    // atomic. If a concurrent writer (e.g. the Hevy mobile app) updates
    // the same date between the GET and the PUT, our PUT overwrites the
    // other write. In practice this is a single-user, single-session
    // path and the race window is narrow (one round trip); callers who
    // cannot tolerate it should fall back to `update_body_measurement`
    // with the fully-specified body.
    pub async fn upsert_body_measurement_tool(
        &self,
        Parameters(args): Parameters<UpsertMeasurementArgs>,
    ) -> Result<Json<BodyMeasurement>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let patch = args.measurement;
        match client.get_body_measurement(&patch.date).await {
            Ok(existing) => {
                let merged = existing.merged_with(patch);
                client
                    .update_body_measurement(&merged.date, &merged.to_update())
                    .await
                    .map_err(HevyError::into_mcp_error)?;
                Ok(Json(merged))
            }
            Err(HevyError::Api { status: 404, .. }) => {
                client
                    .create_body_measurement(&patch)
                    .await
                    .map_err(HevyError::into_mcp_error)?;
                Ok(Json(patch))
            }
            Err(e) => Err(HevyError::into_mcp_error(e)),
        }
    }
}
