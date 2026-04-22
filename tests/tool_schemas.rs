//! Verify that every registered MCP tool produces a well-formed JSON schema
//! and that the `#[serde(flatten)]` tricks used by the update-* tools land
//! in the right shape.
//!
//! These tests don't hit the network; they only inspect the rmcp tool router.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use hevy_app_mcp_rs::{HevyClient, Server, config::HttpConfig};
use secrecy::SecretString;
use serde_json::Value;

fn server() -> Server {
    let http = HttpConfig {
        base_url: "https://example.test".parse().unwrap(),
        timeout: Duration::from_secs(5),
        max_retries: 0,
        user_agent: "test".into(),
        require_https: true,
        max_concurrent_requests: 16,
    };
    let client = HevyClient::with_http(&http, SecretString::from("key")).unwrap();
    let mut clients = std::collections::BTreeMap::new();
    clients.insert("default".to_owned(), client);
    Server::from_clients(clients)
}

fn tool_schema(server: &Server, name: &str) -> Value {
    let tool = server
        .tools()
        .list_all()
        .into_iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("tool `{name}` not registered"));
    serde_json::to_value(&tool.input_schema).unwrap()
}

#[test]
fn every_expected_tool_is_registered() {
    let s = server();
    let names: Vec<String> = s
        .tools()
        .list_all()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();

    // 26 tools total across 7 domains.
    for expected in [
        // workouts
        "list_workouts",
        "get_workout",
        "count_workouts",
        "list_workout_events",
        "create_workout",
        "update_workout",
        "get_latest_workout",
        // routines
        "list_routines",
        "get_routine",
        "create_routine",
        "update_routine",
        "patch_routine",
        // exercise templates
        "list_exercise_templates",
        "get_exercise_template",
        "search_exercise_templates",
        "create_custom_exercise",
        // routine folders
        "list_routine_folders",
        "get_routine_folder",
        "create_routine_folder",
        // exercise history
        "get_exercise_history",
        // body measurements
        "list_body_measurements",
        "get_body_measurement",
        "create_body_measurement",
        "update_body_measurement",
        "upsert_body_measurement",
        // user
        "get_user_info",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "expected tool `{expected}` to be registered (found: {names:?})"
        );
    }
}

#[test]
fn tools_report_descriptions() {
    let s = server();
    for tool in s.tools().list_all() {
        let desc = tool
            .description
            .as_ref()
            .expect("every tool must have a description");
        assert!(
            !desc.is_empty(),
            "tool `{}` has an empty description",
            tool.name
        );
    }
}

#[test]
fn update_workout_schema_flattens_body_correctly() {
    // `UpdateWorkoutArgs { workout_id, #[serde(flatten)] body: CreateWorkoutArgs }`
    // must produce a flat schema whose top-level properties include both
    // `workout_id` AND all fields from `CreateWorkoutArgs`.
    let schema = tool_schema(&server(), "update_workout");
    let props = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("schema has `properties`");

    for field in ["workout_id", "title", "start_time", "end_time", "exercises"] {
        assert!(
            props.contains_key(field),
            "update_workout schema missing `{field}` (properties: {:?})",
            props.keys().collect::<Vec<_>>()
        );
    }
}

#[test]
fn update_body_measurement_schema_flattens_body_correctly() {
    let schema = tool_schema(&server(), "update_body_measurement");
    let props = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("schema has `properties`");

    // `date` is the path key, `weight_kg` is a representative body field.
    for field in ["date", "weight_kg", "fat_percent"] {
        assert!(
            props.contains_key(field),
            "update_body_measurement schema missing `{field}`"
        );
    }
}

#[test]
fn create_workout_set_input_declares_set_type_as_enum() {
    // After the refactor, `SetInput.set_type` is `Option<SetType>`, so the
    // schema must declare the four allowed variants so the LLM gets
    // autocomplete — not a free-form string.
    let schema = tool_schema(&server(), "create_workout");

    // Walk down into `exercises[].sets[].set_type` — the nested schema
    // lives in `$defs`/`definitions` or is inlined depending on schemars.
    // We look for the string "warmup" anywhere inside the serialised
    // schema as a proxy for "the enum made it into the schema".
    let s = schema.to_string();
    for variant in ["warmup", "normal", "failure", "dropset"] {
        assert!(
            s.contains(variant),
            "create_workout schema does not advertise `{variant}` — SetType enum not surfaced"
        );
    }
}

#[test]
fn search_exercise_templates_schema_declares_muscle_group_enum() {
    let schema = tool_schema(&server(), "search_exercise_templates");
    let s = schema.to_string();
    for variant in ["chest", "upper_back", "full_body"] {
        assert!(
            s.contains(variant),
            "search_exercise_templates schema missing MuscleGroup variant `{variant}`"
        );
    }
}

#[test]
fn create_custom_exercise_schema_declares_all_enums() {
    let schema = tool_schema(&server(), "create_custom_exercise");
    let s = schema.to_string();
    // CustomExerciseType
    assert!(s.contains("weight_reps"));
    assert!(s.contains("bodyweight_reps"));
    // EquipmentCategory
    assert!(s.contains("barbell"));
    assert!(s.contains("resistance_band"));
    // MuscleGroup (already tested above, but together they prove the
    // custom-exercise payload makes all three enums visible)
    assert!(s.contains("chest"));
}

#[test]
fn all_schemas_are_valid_json_objects() {
    let s = server();
    for tool in s.tools().list_all() {
        let schema = serde_json::to_value(&tool.input_schema).unwrap();
        assert!(
            schema.is_object(),
            "tool `{}` input schema is not a JSON object",
            tool.name
        );
        // MCP input schemas must be `"type": "object"` at the top level.
        assert_eq!(
            schema.get("type").and_then(Value::as_str),
            Some("object"),
            "tool `{}` input schema is not `type: object`",
            tool.name
        );
    }
}
