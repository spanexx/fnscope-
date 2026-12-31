use crate::*;
use axum::body::{Body, Bytes};
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine as _;
use fnscope_model::{
    DraftFnRecord, FnGraph, FnRecord, InvokeRequest, InvokeResponse, ProjectBlueprint,
    SchemaRecord, TraceEntry,
};
use fnscope_store::{
    CreateDraftOutcome, CreateSchemaOutcome, DeleteDraftOutcome, DeleteSchemaOutcome,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tokio_stream::wrappers::{BroadcastStream, ReceiverStream};
use tokio_stream::StreamExt as _;
/// Builds the complete route table with state attached, so tests need no socket.
pub fn router(config: ServerConfig) -> Router {
    let workspace =
        workspace::WorkspaceConfig::single(config.manifest_path, config.bind, config.invoke_mode);
    workspace::workspace_router(workspace)
}
/// Builds the shared route table for a workspace-backed state.
pub(crate) fn build_router(state: Arc<AppState>) -> Router {
    agent::waits::spawn_engine(Arc::clone(&state));
    agent::subagents::suspend_all(&state);
    agent::recovery::spawn_auto_resume(Arc::clone(&state));
    session::resume_pending_inboxes(&state);
    Router::new()
        .route("/", get(index))
        .route("/theme.js", get(theme_js))
        .route("/app.js", get(app_js))
        .route("/app.css", get(app_css))
        .route("/api/health", get(health))
        .route("/api/agent/engines", get(agent_engines))
        .route("/api/agent/catalog", get(agent_catalog))
        .route("/api/agent/ab", post(agent_ab))
        .route(
            "/api/agent/engines/opencode/install",
            post(agent_engine_install),
        )
        .route("/api/workspace/refresh", post(refresh_workspace))
        .route("/api/workspace/open", post(open_workspace))
        .route("/api/workspace/create", post(create_workspace))
        .route("/api/workspace/blueprint", get(workspace_blueprint))
        .route("/api/env/probe", get(env_probe_handler))
        .route("/api/scopes", get(scopes))
        .route("/api/tools", get(tool_manifest))
        .route("/api/scopes/{id}", delete(remove_scope))
        .route("/api/scopes/{id}/fn-graph.json", get(scoped_fn_graph))
        .route("/api/scopes/{id}/blueprint", get(scoped_blueprint))
        .route(
            "/api/scopes/{id}/blueprint/check",
            post(scoped_blueprint_check),
        )
        .route(
            "/api/scopes/{id}/blueprint/inspect",
            post(scoped_blueprint_inspect),
        )
        .route(
            "/api/scopes/{id}/blueprint/inspect/fix",
            post(scoped_blueprint_inspect_fix),
        )
        .route(
            "/api/scopes/{id}/blueprint/inspect/annotations",
            post(scoped_blueprint_inspect_annotations),
        )
        .route("/api/scopes/{id}/generate", post(scoped_generate))
        .route(
            "/api/scopes/{id}/schemas",
            get(scoped_schemas).post(create_scoped_schema),
        )
        .route(
            "/api/scopes/{id}/schemas/{schema_id}",
            put(update_scoped_schema).delete(delete_scoped_schema),
        )
        .route("/api/scopes/{id}/schema-links", get(scoped_schema_links))
        .route(
            "/api/scopes/{id}/goals",
            get(goals::list_goals).post(goals::create_goal),
        )
        .route(
            "/api/scopes/{id}/goals/{goal_id}",
            get(goals::goal_detail)
                .put(goals::update_goal)
                .delete(goals::delete_goal),
        )
        .route(
            "/api/scopes/{id}/goals/{goal_id}/revisions/{revision}/approve",
            post(goals::approve_goal),
        )
        .route(
            "/api/scopes/{id}/goals/{goal_id}/revisions/{revision}/reject",
            post(goals::reject_goal),
        )
        .route(
            "/api/scopes/{id}/skills",
            get(goals::list_skills).post(goals::create_skill),
        )
        .route(
            "/api/scopes/{id}/skills/{skill_id}",
            put(goals::update_skill).delete(goals::delete_skill),
        )
        .route(
            "/api/scopes/{id}/plans",
            get(goals::list_plans).post(goals::save_plan),
        )
        .route(
            "/api/scopes/{id}/plans/{plan_id}",
            get(goals::plan_detail).delete(goals::delete_plan),
        )
        .route(
            "/api/scopes/{id}/goal-state",
            get(goals::get_goal_state).put(goals::put_goal_state),
        )
        .route("/api/strategies", get(goals::list_strategies))
        .route(
            "/api/scopes/{id}/types",
            get(types::list_types).post(types::create_type),
        )
        .route(
            "/api/scopes/{id}/types/{type_id}",
            get(types::type_detail)
                .put(types::update_type)
                .delete(types::delete_type),
        )
        .route(
            "/api/scopes/{id}/annotations",
            get(annotations::list_annotations).post(annotations::create_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}",
            get(annotations::annotation_detail).put(annotations::update_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/reply",
            post(annotations::reply_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/resolve",
            post(annotations::resolve_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/dismiss",
            post(annotations::dismiss_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/in-progress",
            post(annotations::in_progress_annotation),
        )
        .route(
            "/api/scopes/{id}/annotations/{annotation_id}/reopen",
            post(annotations::reopen_annotation),
        )
        .route(
            "/api/scopes/{id}/change-blueprints",
            get(source_control::list_change_blueprints)
                .post(source_control::create_change_blueprint),
        )
        .route(
            "/api/scopes/{id}/change-blueprints/{change_id}",
            get(source_control::change_blueprint_detail),
        )
        .route(
            "/api/scopes/{id}/change-blueprints/{change_id}/apply",
            post(source_control::apply_change_blueprint),
        )
        .route(
            "/api/scopes/{id}/change-blueprints/{change_id}/promote",
            post(source_control::promote_change_blueprint),
        )
        .route(
            "/api/scopes/{id}/change-blueprints/{change_id}/reject",
            post(source_control::reject_change_blueprint),
        )
        .route("/api/scopes/{id}/breadcrumbs", get(scoped_breadcrumbs))
        .route(
            "/api/scopes/{id}/files",
            get(list_scope_files)
                .post(create_scope_file)
                .layer(DefaultBodyLimit::max(FILE_SAVE_BODY_LIMIT_BYTES)),
        )
        .route("/api/scopes/{id}/folders", post(create_scope_folder))
        .route("/api/scopes/{id}/search", get(search_scope_files))
        .route(
            "/api/scopes/{id}/file",
            get(scoped_file)
                .put(save_scope_file)
                .patch(rename_scope_file)
                .delete(delete_scope_file)
                .layer(DefaultBodyLimit::max(FILE_SAVE_BODY_LIMIT_BYTES)),
        )
        .route(
            "/api/scopes/{id}/file/content",
            get(read_scope_file_content),
        )
        .route(
            "/api/scopes/{id}/drafts",
            get(scoped_drafts).post(create_scoped_draft),
        )
        .route(
            "/api/scopes/{id}/drafts/{fn_id}",
            put(update_scoped_draft).delete(delete_scoped_draft),
        )
        .route("/api/scopes/{id}/invoke", post(scoped_invoke))
        .route("/api/scopes/{id}/invoke/stream", post(scoped_invoke_stream))
        .route(
            "/api/scopes/{id}/api/endpoints",
            get(api_list_endpoints).post(api_create_endpoint),
        )
        .route(
            "/api/scopes/{id}/api/endpoints/{endpoint_id}",
            put(api_update_endpoint).delete(api_delete_endpoint),
        )
        .route(
            "/api/scopes/{id}/api/scenarios",
            get(api_list_scenarios).post(api_create_scenario),
        )
        .route(
            "/api/scopes/{id}/api/scenarios/{scenario_id}",
            put(api_update_scenario).delete(api_delete_scenario),
        )
        .route(
            "/api/scopes/{id}/api/scenarios/{scenario_id}/run",
            post(api_run_scenario),
        )
        .route(
            "/api/scopes/{id}/api/auth",
            get(api_list_auth).post(api_create_auth),
        )
        .route(
            "/api/scopes/{id}/api/auth/{profile_id}",
            put(api_update_auth).delete(api_delete_auth),
        )
        .route("/api/scopes/{id}/api/send", post(api_send))
        .route("/api/scopes/{id}/api/load", post(api_load))
        .route(
            "/api/api-workbench/capabilities",
            get(api_workbench_capabilities),
        )
        .route("/api/scopes/{id}/assistant", post(scoped_assistant))
        .route(
            "/api/scopes/{id}/assistant/activity",
            post(scoped_assistant_activity),
        )
        .route(
            "/api/scopes/{id}/assistant/inbox",
            get(session::scoped_assistant_inbox_list).post(session::scoped_assistant_inbox),
        )
        .route(
            "/api/scopes/{id}/assistant/inbox/{item_id}/steer",
            post(session::scoped_assistant_inbox_steer),
        )
        .route(
            "/api/scopes/{id}/assistant/inbox/{item_id}/queue",
            post(session::scoped_assistant_inbox_queue),
        )
        .route(
            "/api/scopes/{id}/assistant/inbox/{item_id}/cancel",
            post(session::scoped_assistant_inbox_cancel),
        )
        .route(
            "/api/scopes/{id}/assistant/cancel",
            post(session::cancel_scoped_assistant),
        )
        .route(
            "/api/scopes/{id}/assistant/status",
            get(session::scoped_assistant_status),
        )
        .merge(kernel_router())
        .route(
            "/api/scopes/{id}/assistant/session",
            get(scoped_assistant_session),
        )
        .route(
            "/api/scopes/{id}/assistant/session/settings",
            post(scoped_assistant_session_settings),
        )
        .route(
            "/api/scopes/{id}/assistant/scopes/{scope_id}/events",
            get(scoped_agent_scope_events),
        )
        .route(
            "/api/scopes/{id}/assistant/scopes/{scope_id}/trace",
            get(scoped_agent_scope_trace),
        )
        .route(
            "/api/scopes/{id}/assistant/engine",
            get(scoped_assistant_engine),
        )
        .route(
            "/api/scopes/{id}/assistant/scopes/{scope_id}/permissions/{call_id}",
            post(scoped_agent_permission_reply),
        )
        .route(
            "/api/scopes/{id}/assistant/ui-ack/{command_id}",
            post(scoped_ui_ack),
        )
        .route(
            "/api/scopes/{id}/assistant/stream",
            get(scoped_agent_stream),
        )
        .route("/api/scopes/{id}/events", get(scoped_graph_events))
        .route("/api/scopes/{id}/sessions", get(scoped_agent_sessions))
        .route(
            "/api/scopes/{id}/sessions/{session_id}/events",
            get(scoped_agent_session_events),
        )
        .route(
            "/api/scopes/{id}/changes",
            get(source_control::scoped_project_changes),
        )
        .route(
            "/api/scopes/{id}/changes/review",
            post(source_control::scoped_review_changes),
        )
        .route(
            "/api/scopes/{id}/source-control",
            get(source_control::scoped_source_control),
        )
        .route(
            "/api/scopes/{id}/source-control/review",
            post(source_control::scoped_review_source_control),
        )
        .route(
            "/api/watchers",
            get(watcher_profiles).post(watcher_profile_create),
        )
        .route(
            "/api/watchers/{id}",
            put(watcher_profile_update).delete(watcher_profile_delete),
        )
        .route("/api/scopes/{id}/watchers", get(scoped_watchers))
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/enable",
            post(scoped_watcher_enable),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/run",
            post(scoped_watcher_run),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/reset",
            post(scoped_watcher_reset),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/countdown",
            post(scoped_watcher_countdown),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/session",
            get(scoped_watcher_session),
        )
        .route(
            "/api/scopes/{id}/watchers/{watcher_id}/chat",
            post(scoped_watcher_chat),
        )
        .route(
            "/api/scopes/{id}/findings",
            get(source_control::scoped_findings),
        )
        .route("/api/scopes/{id}/agent/tools", get(scoped_agent_tools))
        .route(
            "/api/scopes/{id}/agent/tools/call",
            post(scoped_agent_tool_call),
        )
        .route(
            "/api/scopes/{id}/agent/mcp",
            post(scoped_agent_mcp)
                .get(scoped_agent_mcp_no_stream)
                .delete(scoped_agent_mcp_no_stream),
        )
        .route("/api/assistant/session", get(assistant_session))
        .route(
            "/api/assistant/session/reset",
            post(assistant_session_reset),
        )
        .route(
            "/api/assistant/session/settings",
            post(assistant_session_settings),
        )
        .route("/api/voice/status", get(voice_status))
        .route("/api/voice/tts", post(voice_tts))
        .route("/api/voice/stt", post(voice_stt))
        .route(
            "/api/terminal/sessions",
            get(terminal_sessions_list).post(terminal_sessions_create),
        )
        .route("/api/terminal/scope-cwd", get(terminal_scope_cwd))
        .route(
            "/api/terminal/sessions/{id}",
            delete(terminal_session_delete),
        )
        .route(
            "/api/terminal/sessions/{id}/input",
            post(terminal_session_input),
        )
        .route(
            "/api/terminal/sessions/{id}/resize",
            post(terminal_session_resize),
        )
        .route(
            "/api/terminal/sessions/{id}/output",
            get(terminal_session_output),
        )
        .route(
            "/api/terminal/sessions/{id}/stream",
            get(terminal_session_stream),
        )
        .route(
            "/api/ai/settings",
            get(ai_settings_get)
                .put(ai_settings_put)
                .delete(ai_settings_delete),
        )
        .route("/api/ai/test", post(ai_test))
        .route(
            "/api/ai/profiles",
            get(ai_profiles_list).post(ai_profile_create),
        )
        .route("/api/ai/profiles/models", post(ai_profile_models))
        .route(
            "/api/ai/profiles/{id}",
            put(ai_profile_update).delete(ai_profile_delete),
        )
        .route("/api/ai/profiles/{id}/activate", post(ai_profile_activate))
        .route("/api/fn-graph.json", get(fn_graph))
        .route("/api/invoke", post(invoke))
        .route("/api/invoke/stream", post(invoke_stream))
        .route("/api/assistant", post(assistant_compat))
        .layer(DefaultBodyLimit::max(workspace::MAX_INVOKE_BODY_BYTES))
        .layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            security_guard,
        ))
        .with_state(state)
}
