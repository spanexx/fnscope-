//! Event observers bridging dispatcher lifecycle hooks into the agent event stream.

use super::contract::EventSink;
use super::labels::{describe_action, describe_permission, permission_resources};
use crate::events::AgentEvent;
use crate::tool::DispatchObserver;
use crate::tools::ToolCall;

/// Bridges top-level dispatcher lifecycle hooks into the existing agent event stream.
pub(super) struct ControllerObserver<'a, S: EventSink> {
    pub(super) sink: &'a mut S,
    pub(super) args_preview_chars: usize,
}

impl<S: EventSink> DispatchObserver for ControllerObserver<'_, S> {
    fn permission_asked(&mut self, call: &ToolCall) {
        self.sink.emit(AgentEvent::PermissionAsked {
            call_id: call.id.clone(),
            action: call.name.clone(),
            resources: permission_resources(call),
            preview: describe_permission(call, self.args_preview_chars.max(400)),
        });
    }

    fn permission_replied(&mut self, call: &ToolCall, reply: &str, feedback: Option<&str>) {
        self.sink.emit(AgentEvent::PermissionReplied {
            call_id: call.id.clone(),
            reply: reply.to_owned(),
            feedback: feedback.map(str::to_owned),
        });
    }

    fn action_started(&mut self, call: &ToolCall) {
        self.sink.emit(AgentEvent::ActionStarted {
            call_id: call.id.clone(),
            label: describe_action(call),
        });
    }
}

/// Observer for nested flow steps: permission prompts stay visible, while the
/// flow's own trace row is the single readable record of each step.
pub(super) struct FlowControllerObserver<'a, S: EventSink> {
    pub(super) sink: &'a mut S,
    pub(super) args_preview_chars: usize,
}

impl<S: EventSink> DispatchObserver for FlowControllerObserver<'_, S> {
    fn permission_asked(&mut self, call: &ToolCall) {
        self.sink.emit(AgentEvent::PermissionAsked {
            call_id: call.id.clone(),
            action: call.name.clone(),
            resources: permission_resources(call),
            preview: describe_permission(call, self.args_preview_chars.max(400)),
        });
    }

    fn permission_replied(&mut self, call: &ToolCall, reply: &str, feedback: Option<&str>) {
        self.sink.emit(AgentEvent::PermissionReplied {
            call_id: call.id.clone(),
            reply: reply.to_owned(),
            feedback: feedback.map(str::to_owned),
        });
    }

    fn action_started(&mut self, _call: &ToolCall) {}
}
