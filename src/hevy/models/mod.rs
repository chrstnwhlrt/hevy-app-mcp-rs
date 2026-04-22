//! Serde + schemars models that mirror the Hevy REST API.
//!
//! These shapes are intentionally faithful to the on-the-wire JSON so that
//! the client module stays a thin request/response wrapper. Tool-input
//! types live in `crate::mcp::tools` and are mapped into these shapes at
//! the boundary.

pub mod common;
pub mod exercise;
pub mod folder;
pub mod measurement;
pub mod routine;
pub mod user;
pub mod workout;

pub use common::{
    CustomExerciseType, EquipmentCategory, MuscleGroup, RepRange, RestSeconds, SetType, SetTypeKind,
};
pub use exercise::{
    CreatedExerciseTemplate, ExerciseHistory, ExerciseHistoryEntry, ExerciseTemplate,
    ExerciseTemplateId, ExerciseTemplatesList, NewCustomExercise, NewCustomExerciseRequestBody,
};
pub use folder::{
    NewRoutineFolder, NewRoutineFolderRequestBody, RoutineFolder, RoutineFoldersList,
};
pub use measurement::{BodyMeasurement, BodyMeasurementsList, UpdateBodyMeasurement};
pub use routine::{
    NewRoutine, NewRoutineExercise, NewRoutineRequestBody, NewRoutineSet, Routine, RoutineEnvelope,
    RoutineExercise, RoutineSet, RoutinesList, UpdateRoutine, UpdateRoutineRequestBody,
};
pub use user::{UserInfo, UserInfoResponse};
pub use workout::{
    NewWorkout, NewWorkoutExercise, NewWorkoutRequestBody, NewWorkoutSet, Workout, WorkoutCount,
    WorkoutEvent, WorkoutEventsPage, WorkoutExercise, WorkoutSet, WorkoutsList,
};
