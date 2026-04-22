//! Tools for browsing the exercise template catalogue and creating custom
//! exercises.

use rmcp::{Json, handler::server::wrapper::Parameters, schemars, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    error::HevyError,
    hevy::models::{
        CreatedExerciseTemplate, CustomExerciseType, EquipmentCategory, ExerciseTemplate,
        ExerciseTemplatesList, MuscleGroup, NewCustomExercise, NewCustomExerciseRequestBody,
    },
    mcp::{server::Server, tools::util::clamp_page_size},
};

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct ListTemplatesArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Page number starting at 1. Defaults to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub page: Option<u32>,
    /// Items per page. Server caps this at 100. Defaults to 100 so clients
    /// don't pessimistically paginate through a mostly-static catalogue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 100))]
    pub page_size: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct GetTemplateArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Exercise template ID, as returned by `list_exercise_templates`
    /// or `search_exercise_templates`. Built-in template IDs are short
    /// hex strings (e.g. `79D0BB3A`); custom-exercise IDs are UUIDs.
    pub exercise_template_id: String,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SearchTemplatesArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Case-insensitive substring to match on the exercise title.
    pub query: String,
    /// Optional filter on primary muscle group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_muscle_group: Option<MuscleGroup>,
    /// If true, only match custom (user-owned) exercises.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_only: Option<bool>,
    /// Max results to return. Defaults to 20.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 200))]
    pub limit: Option<u32>,
    /// Hard cap on catalogue pages to scan (`page_size=100` internally, so
    /// `max_pages=5` looks at up to 500 templates). Defaults to 200 pages
    /// (~20 000 templates). Check `catalogue_exhausted` in the response to
    /// tell whether the scan stopped because we hit this limit vs. ran out
    /// of catalogue entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 500))]
    pub max_pages: Option<u32>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct SearchTemplatesResult {
    /// Matching exercise templates, truncated to `limit`.
    pub matches: Vec<ExerciseTemplate>,
    /// Total count of matches across all pages scanned.
    pub total_matches: usize,
    /// Number of pages scanned while searching.
    pub pages_scanned: u32,
    /// `true` if the scan ran all the way through the catalogue (i.e.
    /// `total_matches` is exact). `false` means we stopped at `max_pages`
    /// — there may be further matches on unscanned pages.
    pub catalogue_exhausted: bool,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema)]
pub struct CreateCustomExerciseArgs {
    /// Target account name. Omit when only one account is configured;
    /// required when multiple accounts are configured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,

    /// Title of the custom exercise.
    pub title: String,
    /// Metric type. Determines which set fields are meaningful.
    pub exercise_type: CustomExerciseType,
    /// Equipment used.
    pub equipment_category: EquipmentCategory,
    /// Primary muscle group. Matches the `primary_muscle_group` field
    /// returned by `get_exercise_template` / `list_exercise_templates`.
    pub primary_muscle_group: MuscleGroup,
    /// Optional secondary muscle groups. Matches `secondary_muscle_groups`
    /// on the response side.
    #[serde(default)]
    pub secondary_muscle_groups: Vec<MuscleGroup>,
}

#[tool_router(router = exercise_templates_router, vis = "pub(crate)")]
impl Server {
    #[tool(
        name = "list_exercise_templates",
        description = "List exercise templates available to the target account (Hevy's built-in catalogue plus any custom exercises the account has created). Supports up to 100 per page."
    )]
    pub async fn list_exercise_templates_tool(
        &self,
        Parameters(args): Parameters<ListTemplatesArgs>,
    ) -> Result<Json<ExerciseTemplatesList>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let page = args.page.unwrap_or(1);
        let page_size = clamp_page_size(args.page_size, 100);
        client
            .list_exercise_templates(page, page_size)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    #[tool(
        name = "get_exercise_template",
        description = "Fetch a single exercise template by its ID."
    )]
    pub async fn get_exercise_template_tool(
        &self,
        Parameters(args): Parameters<GetTemplateArgs>,
    ) -> Result<Json<ExerciseTemplate>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        client
            .get_exercise_template(&args.exercise_template_id)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }

    /// Client-side search over the exercise-template catalogue. Walks pages
    /// until it either hits the catalogue's end or the caller-specified
    /// `max_pages` bound.
    #[tool(
        name = "search_exercise_templates",
        description = "Search exercise templates by substring (title match, case-insensitive). Optional filters for primary muscle group and custom-only. Returns up to `limit` matches without requiring explicit pagination. Scans up to `max_pages` (default 200, i.e. 20 000 templates); check the `catalogue_exhausted` flag to know whether `total_matches` is the exact total or a lower bound."
    )]
    pub async fn search_exercise_templates_tool(
        &self,
        Parameters(args): Parameters<SearchTemplatesArgs>,
    ) -> Result<Json<SearchTemplatesResult>, rmcp::ErrorData> {
        const PAGE_SIZE: u32 = 100;
        /// Hard ceiling even if the caller passes a silly value — keeps
        /// tool-call latency bounded.
        const MAX_PAGES_HARD_CAP: u32 = 500;

        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let limit = args.limit.unwrap_or(20) as usize;
        let max_pages = args.max_pages.unwrap_or(200).clamp(1, MAX_PAGES_HARD_CAP);
        // The needle is held verbatim — the matcher is ASCII-case-insensitive,
        // so we don't pay for a `String` allocation per search (and, more
        // importantly, not N allocations per catalogue page) the way
        // `title.to_lowercase().contains(&needle)` would.
        let needle = args.query.as_str();
        let custom_only = args.custom_only.unwrap_or(false);
        let filter_muscle = args.primary_muscle_group.map(MuscleGroup::as_wire_str);

        let mut matches = Vec::new();
        let mut pages_scanned = 0u32;
        let mut page = 1u32;
        let mut catalogue_exhausted = false;

        loop {
            pages_scanned = pages_scanned.saturating_add(1);
            let res = client
                .list_exercise_templates(page, PAGE_SIZE)
                .await
                .map_err(HevyError::into_mcp_error)?;

            let page_count = res.page_count;
            for t in res.exercise_templates {
                if custom_only && !t.is_custom {
                    continue;
                }
                if let Some(m) = filter_muscle
                    && !t.primary_muscle_group.eq_ignore_ascii_case(m)
                {
                    continue;
                }
                if !contains_ignore_ascii_case(&t.title, needle) {
                    continue;
                }
                matches.push(t);
            }

            if page >= page_count {
                catalogue_exhausted = true;
                break;
            }
            if pages_scanned >= max_pages {
                break;
            }
            page = page.saturating_add(1);
        }

        let total_matches = matches.len();
        matches.truncate(limit);

        Ok(Json(SearchTemplatesResult {
            matches,
            total_matches,
            pages_scanned,
            catalogue_exhausted,
        }))
    }

    #[tool(
        name = "create_custom_exercise",
        description = "Create a new custom exercise template. Fails with HTTP 403 if the account's custom-exercise limit has been reached."
    )]
    pub async fn create_custom_exercise_tool(
        &self,
        Parameters(args): Parameters<CreateCustomExerciseArgs>,
    ) -> Result<Json<CreatedExerciseTemplate>, rmcp::ErrorData> {
        let client = self
            .client_for(args.account.as_deref())
            .map_err(HevyError::into_mcp_error)?;
        let body = NewCustomExerciseRequestBody {
            exercise: NewCustomExercise {
                title: args.title,
                exercise_type: args.exercise_type,
                equipment_category: args.equipment_category,
                // The Hevy API itself uses asymmetric names — `muscle_group`
                // on the request side, `primary_muscle_group` on the response.
                // We present the symmetric names to the LLM and translate
                // here at the boundary.
                muscle_group: args.primary_muscle_group,
                other_muscles: args.secondary_muscle_groups,
            },
        };
        client
            .create_custom_exercise(&body)
            .await
            .map(Json)
            .map_err(HevyError::into_mcp_error)
    }
}

/// ASCII-case-insensitive substring check that avoids the allocation
/// `haystack.to_lowercase().contains(&needle.to_lowercase())` would incur.
///
/// We fold on demand while scanning — for a typical catalogue search with
/// thousands of candidate titles, skipping per-candidate `String` allocs is
/// worth the inline arithmetic. Hevy's catalogue titles are all ASCII in
/// practice; non-ASCII bytes are compared byte-for-byte, which is fine for
/// the common `contains` use case (it just won't case-fold Latin-1, CJK,
/// etc. — identical behaviour to `eq_ignore_ascii_case` in the rest of
/// this module).
#[must_use]
fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    let h = haystack.as_bytes();
    if n.len() > h.len() {
        return false;
    }
    // `windows(n.len())` is a tight, bounds-checked iterator; the compiler
    // reliably unrolls the inner byte-by-byte compare on short needles.
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn contains_ignore_ascii_case_matches_plain_substring() {
        assert!(contains_ignore_ascii_case("Bench Press (Barbell)", "bench"));
        assert!(contains_ignore_ascii_case("Bench Press (Barbell)", "BENCH"));
        assert!(contains_ignore_ascii_case(
            "Bench Press (Barbell)",
            "bench press"
        ));
    }

    #[test]
    fn contains_ignore_ascii_case_empty_needle_matches_anything() {
        assert!(contains_ignore_ascii_case("", ""));
        assert!(contains_ignore_ascii_case("whatever", ""));
    }

    #[test]
    fn contains_ignore_ascii_case_rejects_non_matches() {
        assert!(!contains_ignore_ascii_case("Bench Press", "squat"));
        assert!(!contains_ignore_ascii_case(
            "short",
            "longer than the haystack"
        ));
    }

    #[test]
    fn contains_ignore_ascii_case_handles_utf8_passthrough() {
        // Non-ASCII bytes aren't case-folded but shouldn't cause a crash.
        // A byte-exact UTF-8 substring still matches.
        assert!(contains_ignore_ascii_case("Übungs-Titel", "Titel"));
        assert!(contains_ignore_ascii_case("Übungs-Titel", "Übungs"));
    }

    #[test]
    fn contains_ignore_ascii_case_matches_at_boundaries() {
        assert!(contains_ignore_ascii_case("leading", "LEAD"));
        assert!(contains_ignore_ascii_case("trailing", "ING"));
        assert!(contains_ignore_ascii_case("exact", "EXACT"));
    }
}
