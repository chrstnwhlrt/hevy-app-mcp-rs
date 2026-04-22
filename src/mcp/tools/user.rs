//! User-info tool.

use rmcp::{Json, handler::server::wrapper::Parameters, tool, tool_router};

use crate::{
    error::HevyError,
    hevy::models::UserInfo,
    mcp::{server::Server, tools::util::AccountOnlyArgs},
};

#[tool_router(router = user_router, vis = "pub(crate)")]
impl Server {
    #[tool(
        name = "get_user_info",
        description = "Return the target account's user profile (id, display name, public profile URL)."
    )]
    pub async fn get_user_info_tool(
        &self,
        Parameters(args): Parameters<AccountOnlyArgs>,
    ) -> Result<Json<UserInfo>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        client
            .user_info()
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }
}
