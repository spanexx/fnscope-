//! Server-side permission gate: policy plus a blocking reply channel.
//!
//! The controller calls `ask` from a blocking worker; the HTTP endpoint resolves
//! the matching channel. A timeout becomes a rejection, never a silent allow.

use fnscope_agent::{Effect, PermissionGate, PermissionReply, Policy, ToolCall};
use std::collections::HashMap;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::Duration;

/// How long a scope waits for a human reply.
const PERMISSION_TIMEOUT: Duration = Duration::from_secs(600);

fn pending() -> &'static Mutex<HashMap<String, mpsc::Sender<PermissionReply>>> {
    static PENDING: OnceLock<Mutex<HashMap<String, mpsc::Sender<PermissionReply>>>> =
        OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

fn key(scope_id: &str, call_id: &str) -> String {
    format!("{scope_id}:{call_id}")
}

/// Resolves one pending request; false when it is unknown or expired.
pub fn reply(scope_id: &str, call_id: &str, reply: PermissionReply) -> bool {
    let sender = pending()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&key(scope_id, call_id));
    match sender {
        Some(sender) => sender.send(reply).is_ok(),
        None => false,
    }
}

/// Gate used by one server turn.
pub struct ServerPermission {
    scope_id: String,
    policy: Policy,
}

impl ServerPermission {
    /// Builds the default policy for `plan` or `build`.
    pub fn new(scope_id: &str, mode: &str) -> Self {
        Self {
            scope_id: scope_id.to_owned(),
            policy: if mode == "plan" {
                Policy::plan()
            } else {
                Policy::build()
            },
        }
    }
}

impl PermissionGate for ServerPermission {
    fn check(&self, call: &ToolCall) -> Effect {
        self.policy.evaluate(&call.name, "*")
    }

    fn ask(&mut self, call: &ToolCall) -> PermissionReply {
        let (sender, receiver) = mpsc::channel();
        pending()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(key(&self.scope_id, &call.id), sender);
        let reply = receiver
            .recv_timeout(PERMISSION_TIMEOUT)
            .unwrap_or_else(|_| {
                PermissionReply::Reject(Some("permission request timed out".to_owned()))
            });
        pending()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&key(&self.scope_id, &call.id));
        reply
    }

    fn remember(&mut self, call: &ToolCall) {
        self.policy.remember_allow(&call.name);
    }
}

/// Parses the HTTP reply value.
pub fn parse_reply(reply: &str, feedback: Option<String>) -> Option<PermissionReply> {
    match reply {
        "once" => Some(PermissionReply::Once),
        "always" => Some(PermissionReply::Always),
        "reject" => Some(PermissionReply::Reject(
            feedback.filter(|text| !text.trim().is_empty()),
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_values_are_closed_and_feedback_is_optional() {
        assert_eq!(parse_reply("once", None), Some(PermissionReply::Once));
        assert_eq!(parse_reply("always", None), Some(PermissionReply::Always));
        assert_eq!(
            parse_reply("reject", Some("use a safer path".to_owned())),
            Some(PermissionReply::Reject(Some("use a safer path".to_owned())))
        );
        assert_eq!(
            parse_reply("reject", Some("  ".to_owned())),
            Some(PermissionReply::Reject(None))
        );
        assert_eq!(parse_reply("yes", None), None);
    }

    #[test]
    fn plan_and_build_policies_differ_on_writes() {
        let plan = ServerPermission::new("s2", "plan");
        let build = ServerPermission::new("s2", "build");
        let call = ToolCall {
            id: "call-1".to_owned(),
            name: "blueprint.upsertSchema".to_owned(),
            args: serde_json::json!({}),
        };
        assert_eq!(plan.check(&call), Effect::Deny);
        assert_eq!(build.check(&call), Effect::Allow);
    }

    #[test]
    fn a_pending_ask_blocks_until_the_endpoint_replies() {
        let scope = format!("s{}", std::process::id());
        let call = ToolCall {
            id: "call-resume".to_owned(),
            name: "terminal.run".to_owned(),
            args: serde_json::json!({ "command": "echo hi" }),
        };
        let scope_for_thread = scope.clone();
        let handle = std::thread::spawn(move || {
            let mut gate = ServerPermission::new(&scope_for_thread, "build");
            gate.ask(&call)
        });
        std::thread::sleep(Duration::from_millis(80));
        assert!(reply(
            &scope,
            "call-resume",
            PermissionReply::Reject(Some("stop".to_owned()))
        ));
        assert_eq!(
            handle.join().expect("reply thread"),
            PermissionReply::Reject(Some("stop".to_owned()))
        );
        assert!(!reply(&scope, "call-resume", PermissionReply::Once));
    }
}
