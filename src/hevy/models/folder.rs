//! Routine folders — user-owned grouping of routines.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RoutineFolder {
    pub id: i64,
    pub index: i64,
    pub title: String,
    pub updated_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RoutineFoldersList {
    pub page: u32,
    pub page_count: u32,
    /// Hevy omits this key entirely when the account has no folders
    /// (empirically verified against the live API). `#[serde(default)]`
    /// makes that case deserialise to an empty list instead of failing.
    #[serde(default)]
    pub routine_folders: Vec<RoutineFolder>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewRoutineFolder {
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NewRoutineFolderRequestBody {
    pub routine_folder: NewRoutineFolder,
}

/// Envelope wrapping the response of `POST /v1/routine_folders`.
///
/// Hevy's actual wire shape is `{"routine_folder": RoutineFolder}` — not
/// the bare `RoutineFolder` the spec advertises. We accept the quirk at
/// the boundary and present a plain `RoutineFolder` to callers.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct CreatedRoutineFolderEnvelope {
    pub routine_folder: RoutineFolder,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn created_folder_envelope_deserialises() {
        // Regression: POST /v1/routine_folders wraps the object in
        // `{"routine_folder": {...}}` despite the spec saying bare.
        let json = serde_json::json!({
            "routine_folder": {
                "id": 42,
                "index": 0,
                "title": "T",
                "updated_at": "2026-04-21T00:00:00Z",
                "created_at": "2026-04-21T00:00:00Z"
            }
        });
        let env: CreatedRoutineFolderEnvelope = serde_json::from_value(json).unwrap();
        assert_eq!(env.routine_folder.id, 42);
    }

    #[test]
    fn folders_list_tolerates_missing_array() {
        // Regression: GET /v1/routine_folders omits `routine_folders`
        // entirely when the account has none.
        let json = serde_json::json!({ "page": 1, "page_count": 1 });
        let list: RoutineFoldersList = serde_json::from_value(json).unwrap();
        assert!(list.routine_folders.is_empty());
    }
}
