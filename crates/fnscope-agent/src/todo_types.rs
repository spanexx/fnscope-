//! Typed `todo_write` schema structs (linked plan/patch/goalRef task fields).

use serde::Deserialize;

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TodoStatus {
    Pending,
    InProgress,
    Completed,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TodoTaskInput {
    id: String,
    title: String,
    status: TodoStatus,
    #[serde(default)]
    plan_id: Option<String>,
    #[serde(default)]
    patch_id: Option<String>,
    #[serde(default)]
    goal_ref: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct TodoWriteArgs {
    tasks: Vec<TodoTaskInput>,
}
