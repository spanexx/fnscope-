#![allow(unused_imports, dead_code)]
//! Server agent-turn tests.

use super::*;
use crate::agent::ui_bridge::{
    BridgeError, MockBridge, MockResponse, UiBridge, UiBridgeTransport, UiCommand, UiCommandResult,
};
use crate::assistant::{AssistantBackend, BackendReply, NativeToolCall};
use fnscope_agent::{
    flow_run_spec, NoopObserver, Tool, ToolCall, ToolDispatcher, ToolResult, ToolSpec,
};
use fnscope_store::Store;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[path = "tests_parts/core.rs"]
mod core;
#[path = "tests_parts/details.rs"]
mod details;
#[path = "tests_parts/extras.rs"]
mod extras;
#[path = "tests_parts/helpers.rs"]
mod helpers;
#[path = "tests_parts/orchestrator.rs"]
mod orchestrator;
#[path = "tests_parts/runtime.rs"]
mod runtime;
#[path = "tests_parts/support.rs"]
mod support;
use core::a_turn_reads_then_archives_a_final_reply_and_seals_the_scope;
use core::read_file_failure_is_an_observation_not_a_claim;
use core::temp_root;
use core::Scripted;
use core::ScriptedReply;
use details::code_mode_registers_code_run_only_with_a_code_context;
use details::wave1_golden_tool_manifest_and_typed_specs;
use details::AckBridge;
use details::UiAndTodo;
use extras::mock_bridge_headless_turn_mixes_backend_and_frontend_tools_and_seals_final;
use extras::ui_calls_are_bridged_acknowledged_and_observed_once_without_blocking_final;
use extras::FlowApproveRecordTool;
use extras::FlowCreateRecordTool;
use extras::FlowRejectRecordTool;
use extras::MixedBackend;
use helpers::limited_access_without_a_live_ui_fails_closed_without_persisting_a_prompt;
use helpers::native_tool_calls_for_blueprint_are_validated_and_executed_without_a_fence;
use helpers::plan_mode_denies_a_server_mutation;
use helpers::write_file_then_rescan_sees_the_new_function;
use runtime::a_scope_id_is_the_assistant_seq;
use runtime::a_task_call_spawns_a_nested_scope_and_returns_its_summary;
use runtime::assistant_messages_round_trip_utf8_without_loss;
use runtime::generated_step_code_reaches_the_file_on_disk;
use runtime::live_invoke_returns_the_real_python_output;
use runtime::walk_files;
use runtime::Delegating;
use support::flow_run_executes_a_four_step_dependent_chain_with_a_conditional_branch_and_logs_trace;
use support::flow_test_registry;
use support::FlowAuditTool;
use support::FlowNotifyTool;
