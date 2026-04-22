//! Tools for listing, inspecting and creating routine folders.

use rmcp::{Json, handler::server::wrapper::Parameters, schemars, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    error::HevyError,
    hevy::models::{
        NewRoutineFolder, NewRoutineFolderRequestBody, RoutineFolder, RoutineFoldersList,
    },
    mcp::{server::Server, tools::util::clamp_page_size},
};

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListFoldersArgs {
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
pub struct GetFolderArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// The folder ID (positive integer, as returned by
    /// `list_routine_folders` or `create_routine_folder`).
    pub folder_id: u64,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateFolderArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Title of the new folder, e.g. "Push Pull".
    pub title: String,
}

#[tool_router(router = routine_folders_router, vis = "pub(crate)")]
impl Server {
    #[tool(
        name = "list_routine_folders",
        description = "List routine folders on the target account, ordered by folder index."
    )]
    pub async fn list_routine_folders_tool(
        &self,
        Parameters(args): Parameters<ListFoldersArgs>,
    ) -> Result<Json<RoutineFoldersList>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let page = args.page.unwrap_or(1);
        let page_size = clamp_page_size(args.page_size, 10);
        client
            .list_routine_folders(page, page_size)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "get_routine_folder",
        description = "Fetch a single routine folder by its integer ID."
    )]
    pub async fn get_routine_folder_tool(
        &self,
        Parameters(args): Parameters<GetFolderArgs>,
    ) -> Result<Json<RoutineFolder>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        // The wire type on Hevy's side is `i64`, but the tool input is
        // `u64` to rule out negative IDs at the boundary. Values above
        // `i64::MAX` are not reachable in practice (Hevy IDs are ~7
        // digits), so the reject here is a type-hygiene failsafe, not a
        // real attack vector.
        let folder_id = i64::try_from(args.folder_id).map_err(|_| {
            HevyError::invalid_input(format!(
                "folder_id {} is outside the server's supported range",
                args.folder_id
            ))
            .into_mcp_error()
        })?;
        client
            .get_routine_folder(folder_id)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "create_routine_folder",
        description = "Create a new routine folder. New folders are inserted at index 0; all other folders' indexes increment."
    )]
    pub async fn create_routine_folder_tool(
        &self,
        Parameters(args): Parameters<CreateFolderArgs>,
    ) -> Result<Json<RoutineFolder>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let body = NewRoutineFolderRequestBody {
            routine_folder: NewRoutineFolder { title: args.title },
        };
        client
            .create_routine_folder(&body)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn get_folder_args_accept_reasonable_positive_ids() {
        // Plain JSON with the kind of ID Hevy actually issues (~7 digits).
        let json = serde_json::json!({ "folder_id": 2_739_507u64 });
        let args: GetFolderArgs = serde_json::from_value(json).unwrap();
        assert_eq!(args.folder_id, 2_739_507);
    }

    #[test]
    fn get_folder_args_reject_negative_ids_at_deserialization() {
        // `u64` forbids negatives at the serde layer — the tool handler
        // never has to deal with `-1`.
        let json = serde_json::json!({ "folder_id": -1i64 });
        let err = serde_json::from_value::<GetFolderArgs>(json).unwrap_err();
        assert!(
            err.to_string().contains("invalid value"),
            "expected negative-value rejection, got: {err}",
        );
    }

    #[test]
    fn get_folder_args_accept_max_i64_value() {
        // The type-hygiene failsafe: `i64::MAX` is acceptable on both
        // sides of the wire, the handler should convert without error.
        #[allow(clippy::cast_sign_loss)]
        let max_as_u64 = i64::MAX as u64;
        let json = serde_json::json!({ "folder_id": max_as_u64 });
        let args: GetFolderArgs = serde_json::from_value(json).unwrap();
        assert_eq!(
            i64::try_from(args.folder_id).expect("fits"),
            i64::MAX,
            "boundary value should survive the u64→i64 conversion",
        );
    }
}
