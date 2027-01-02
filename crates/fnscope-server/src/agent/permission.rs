//! Server-side permission gate: policy plus a blocking reply channel.
//!
//! Access level and mode decide the policy; "Always" rules are persisted per
//! session so a command family does not ask again. A timeout rejects, and an
//! approval with no attached SSE stream fails closed with permission_unavailable.

use fnscope_agent::{CancelToken, Effect, PermissionGate, PermissionReply, Policy, ToolCall};
use fnscope_store::Store;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long a scope waits for a human reply.
const PERMISSION_TIMEOUT: Duration = Duration::from_secs(600);

fn pending() -> &'static Mutex<HashMap<String, mpsc::Sender<PermissionReply>>> {
    static PENDING: OnceLock<Mutex<HashMap<String, mpsc::Sender<PermissionReply>>>> =
        OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Composite key includes the assistant session: execution scope ids (`s2`) repeat per project.
fn key(session_id: &str, scope_id: &str, call_id: &str) -> String {
    format!("{session_id}\u{1f}{scope_id}\u{1f}{call_id}")
}

/// Resolves one pending request in its session; false when unknown or expired.
pub fn reply(session_id: &str, scope_id: &str, call_id: &str, reply: PermissionReply) -> bool {
    let sender = pending()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&key(session_id, scope_id, call_id));
    match sender {
        Some(sender) => sender.send(reply).is_ok(),
        None => false,
    }
}

/// Blocks until a UI reply arrives, the cancel flag fires or the deadline passes.
///
/// Shared by server-side engines that receive approval requests over their own
/// protocol (OpenCode SSE, external adapters) and route them through the same
/// `POST .../permissions/{call_id}` reply route the built-in loop uses.
pub fn wait_until(
    session_id: &str,
    scope_id: &str,
    call_id: &str,
    deadline: Instant,
    cancel: &CancelToken,
) -> PermissionReply {
    let (sender, receiver) = mpsc::channel();
    pending()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(key(session_id, scope_id, call_id), sender);
    let reply = loop {
        if cancel.is_cancelled() {
            break PermissionReply::Reject(Some("cancelled".to_owned()));
        }
        if Instant::now() >= deadline {
            break PermissionReply::Reject(Some("permission request timed out".to_owned()));
        }
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(reply) => break reply,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break PermissionReply::Reject(Some("permission channel closed".to_owned()));
            }
        }
    };
    pending()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&key(session_id, scope_id, call_id));
    reply
}

/// Gate used by one server turn.
pub struct ServerPermission {
    scope_id: String,
    session_id: String,
    mode: String,
    access: String,
    store: Option<Arc<Store>>,
    rules: Vec<(String, String)>,
    /// Detached headless callers (MCP/REST) have no UI stream to answer an ask.
    headless: bool,
    /// Per-session allowlist; empty allows every tool.
    allowed_tools: Vec<String>,
    /// Hard read-only flag: denies every mutating tool and native shell/edit.
    read_only: bool,
}

impl ServerPermission {
    /// Builds a default full-access gate; used by tests that do not persist rules.
    pub fn new(scope_id: &str, mode: &str) -> Self {
        Self {
            scope_id: scope_id.to_owned(),
            session_id: String::new(),
            mode: crate::agent::mode::normalize_mode(mode),
            access: "full".to_owned(),
            store: None,
            rules: Vec::new(),
            headless: false,
            allowed_tools: Vec::new(),
            read_only: false,
        }
    }

    /// Builds the gate for one session and access level, loading "Always" rules.
    ///
    /// `headless` marks a stateless MCP/REST caller with no UI stream attached:
    /// any approval fails closed with `permission_unavailable` instead of
    /// blocking a detached watcher for 600 s.
    pub fn for_session(
        scope_id: &str,
        mode: &str,
        access: &str,
        store: Arc<Store>,
        session_id: &str,
    ) -> Self {
        Self::for_session_with_headless(scope_id, mode, access, store, session_id, false)
    }

    /// Builds a gate that can be marked headless explicitly.
    pub fn for_session_with_headless(
        scope_id: &str,
        mode: &str,
        access: &str,
        store: Arc<Store>,
        session_id: &str,
        headless: bool,
    ) -> Self {
        let rules = store
            .list_agent_permission_rules(session_id)
            .unwrap_or_default();
        Self {
            scope_id: scope_id.to_owned(),
            session_id: session_id.to_owned(),
            mode: crate::agent::mode::normalize_mode(mode),
            access: crate::agent::mode::normalize_access(access),
            store: Some(store),
            rules,
            headless,
            allowed_tools: Vec::new(),
            read_only: false,
        }
    }

    /// Applies a per-session allowlist and hard read-only flag to this gate.
    ///
    /// An empty allowlist keeps every tool allowed; a non-empty set admits only
    /// the listed tools (accepting canonical dotted, `fnscope_` and underscore
    /// spellings). Read-only denies every mutating tool and native shell/edit
    /// even under full access or a remembered "Always" rule.
    pub fn with_policy(mut self, allowed_tools: &[String], read_only: bool) -> Self {
        self.allowed_tools = normalize_allowed_tools(allowed_tools);
        self.read_only = read_only;
        self
    }

    /// True when an attached UI stream can receive and answer an approval prompt.
    ///
    /// The stream must belong to this gate's assistant session: another
    /// project's tab can receive frames but cannot answer this prompt.
    /// Headless callers (stateless MCP/REST) never can; every other caller
    /// still needs at least one live SSE stream for its own session.
    pub fn approvals_available(&self) -> bool {
        !self.headless && crate::agent::stream::has_live_sse_client(&self.session_id)
    }

    /// True when a persisted "Always" rule matches this call.
    fn allowed_by_memory(&self, call: &ToolCall) -> bool {
        let resource = resource(call);
        self.rules.iter().any(|(tool, pattern)| {
            tool == &call.name && (pattern == "*" || resource.starts_with(pattern.as_str()))
        })
    }

    fn limited(&self, call: &ToolCall, resource: &str) -> Effect {
        match call.name.as_str() {
            "terminal.run" | "terminal.send" | "terminal.close" => Effect::Ask,
            "workspace.write_file"
            | "workspace.patch_file"
            | "workspace.applyFix"
            | "annotation.note"
            | "annotation.setStatus"
            | "annotation.reply"
            | "annotation.markInProgress" => Effect::Ask,
            "workspace.generateCode" => {
                let dry_run = call
                    .args
                    .get("dryRun")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(true);
                if dry_run {
                    Effect::Allow
                } else {
                    Effect::Ask
                }
            }
            "blueprint.deleteSchema" | "blueprint.deleteDraft" => Effect::Ask,
            // Every other tool that changes project state needs approval too,
            // not just the shell/file/delete cases above. Arg-aware: a simulated
            // invokeFn (`live:false`) is a read, while live:true still asks.
            _ if crate::agent::opencode::tool_is_mutating(&call.name, &call.args) => Effect::Ask,
            _ => Policy::build().evaluate(&call.name, resource),
        }
    }

    /// Plan mode is read-only, and no call may widen it by running live code
    /// or delegating to another mode.
    fn plan(&self, call: &ToolCall) -> Effect {
        match call.name.as_str() {
            // A build child would inherit a build gate from a plan-only turn.
            "task" => Effect::Deny,
            // Live invoke runs project code; only an explicit simulate is a read.
            "workspace.invokeFn" => {
                if call.args.get("live").and_then(serde_json::Value::as_bool) == Some(false) {
                    Effect::Allow
                } else {
                    Effect::Deny
                }
            }
            // A flow is a read only when every step is one.
            "flow.run" => {
                let read_only = call
                    .args
                    .get("steps")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|steps| steps.iter().all(plan_safe_flow_step));
                if read_only {
                    Effect::Allow
                } else {
                    Effect::Deny
                }
            }
            // The shared classifier wins over the read allow-list, so a tool
            // later marked mutating (for example `workspace.scanProject`) can
            // never stay allowed in plan mode by accident.
            name if crate::agent::catalog::is_mutating(name) => Effect::Deny,
            _ => Policy::plan().evaluate(&call.name, "*"),
        }
    }
}

/// One flow step is plan-safe when it is a read and cannot execute code.
fn plan_safe_flow_step(step: &serde_json::Value) -> bool {
    let tool = step
        .get("tool")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if tool.is_empty() || tool == "task" || tool == "flow.run" {
        return false;
    }
    if tool == "workspace.invokeFn" {
        return step
            .pointer("/args/live")
            .and_then(serde_json::Value::as_bool)
            == Some(false);
    }
    if crate::agent::catalog::is_mutating(tool) {
        return false;
    }
    Policy::plan().evaluate(tool, "*") == Effect::Allow
}

impl PermissionGate for ServerPermission {
    fn check(&self, call: &ToolCall) -> Effect {
        // A destructive shell is refused before any remembered rule or policy.
        // `terminal.run` carries the command; `terminal.send` types into a live shell.
        if matches!(call.name.as_str(), "terminal.run" | "terminal.send") {
            let field = if call.name == "terminal.send" {
                "input"
            } else {
                "command"
            };
            let text = call
                .args
                .get(field)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if fnscope_agent::destructive_shell(text) {
                return Effect::Deny;
            }
        }
        // Hard read-only and the per-session allowlist are checked before mode,
        // access and remembered "Always" rules, so none of them can widen them.
        if self.read_only && read_only_denied(call) {
            return Effect::Deny;
        }
        if !tool_allowed(&self.allowed_tools, &call.name) {
            return Effect::Deny;
        }
        if crate::agent::mode::is_plan_mode(&self.mode) {
            return self.plan(call);
        }
        let resource = resource(call);
        if self.allowed_by_memory(call) {
            return Effect::Allow;
        }
        if crate::agent::mode::is_limited_access(&self.access) {
            self.limited(call, &resource)
        } else {
            Policy::full().evaluate(&call.name, &resource)
        }
    }

    fn can_prompt(&self) -> bool {
        self.approvals_available()
    }

    fn ask(&mut self, call: &ToolCall) -> PermissionReply {
        // No attached UI (or a stateless caller that never has one) can answer
        // an approval prompt: fail closed at once rather than publishing an
        // unanswerable request and blocking for 600s.
        if !self.approvals_available() {
            return PermissionReply::Reject(Some("permission_unavailable".to_owned()));
        }
        let (sender, receiver) = mpsc::channel();
        pending()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(key(&self.session_id, &self.scope_id, &call.id), sender);
        let reply = receiver
            .recv_timeout(PERMISSION_TIMEOUT)
            .unwrap_or_else(|_| {
                PermissionReply::Reject(Some("permission request timed out".to_owned()))
            });
        pending()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&key(&self.session_id, &self.scope_id, &call.id));
        reply
    }

    fn remember(&mut self, call: &ToolCall) {
        let pattern = pattern_for(call);
        if self
            .rules
            .iter()
            .any(|(tool, saved)| tool == &call.name && saved == &pattern)
        {
            return;
        }
        self.rules.push((call.name.clone(), pattern.clone()));
        if let Some(store) = &self.store {
            if !self.session_id.is_empty() {
                // Persistence is best effort; the in-memory rule already allows
                // this turn, and a storage failure must not break the run.
                let _ = store.add_agent_permission_rule(&self.session_id, &call.name, &pattern);
            }
        }
    }
}

/// Trims allowlist entries and drops blanks; empty means every tool is allowed.
pub(crate) fn normalize_allowed_tools(allowed_tools: &[String]) -> Vec<String> {
    let mut normalized: Vec<String> = Vec::new();
    for entry in allowed_tools {
        let name = entry.trim();
        if name.is_empty() || normalized.iter().any(|existing| existing == name) {
            continue;
        }
        normalized.push(name.to_owned());
    }
    normalized
}

/// True when the tool name is admitted by an allowlist; empty admits all.
pub(crate) fn tool_allowed(allowed_tools: &[String], name: &str) -> bool {
    if allowed_tools.is_empty() {
        return true;
    }
    let target = allowlist_key(name);
    allowed_tools
        .iter()
        .any(|entry| allowlist_key(entry) == target)
}

/// Canonical comparison key across dotted, `fnscope_` and underscore spellings.
fn allowlist_key(name: &str) -> String {
    let trimmed = name.trim();
    let unprefixed = trimmed.strip_prefix("fnscope_").unwrap_or(trimmed);
    unprefixed.replace('.', "_")
}

/// True when a hard read-only session must never dispatch this call.
fn read_only_denied(call: &ToolCall) -> bool {
    matches!(
        call.name.as_str(),
        "shell" | "bash" | "edit" | "write" | "patch"
    ) || crate::agent::opencode::tool_is_mutating(&call.name, &call.args)
}

/// Resource compared by a rule: command text, file path or `*`.
fn resource(call: &ToolCall) -> String {
    match call.name.as_str() {
        "terminal.run" | "terminal.send" => call
            .args
            .get("command")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("*")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        "workspace.write_file"
        | "workspace.patch_file"
        | "workspace.read_file"
        | "workspace.list_dir"
        | "workspace.search_file"
        | "workspace.delete_temp_file" => call
            .args
            .get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("*")
            .to_owned(),
        _ => "*".to_owned(),
    }
}

/// A remembered rule: command prefix for shells, tool-wide for everything else.
fn pattern_for(call: &ToolCall) -> String {
    if !matches!(call.name.as_str(), "terminal.run" | "terminal.send") {
        return "*".to_owned();
    }
    let command = call
        .args
        .get("command")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let tokens: Vec<&str> = command
        .split(' ')
        .filter(|token| !token.is_empty())
        .collect();
    match tokens.as_slice() {
        [] => "*".to_owned(),
        [one] => (*one).to_owned(),
        [first, second, ..] => {
            // `pytest -q` remembers `pytest`; `cargo check --all` remembers both.
            const COMPOUND: [&str; 11] = [
                "cargo", "go", "npm", "pnpm", "yarn", "git", "docker", "kubectl", "dotnet", "mvn",
                "gradle",
            ];
            if second.starts_with('-') || !COMPOUND.contains(first) {
                (*first).to_owned()
            } else {
                format!("{first} {second}")
            }
        }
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
    use fnscope_model::ProjectBlueprint;
    use serde_json::json;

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

    fn call(name: &str, args: serde_json::Value) -> ToolCall {
        ToolCall {
            id: "call-1".to_owned(),
            name: name.to_owned(),
            args,
        }
    }

    #[test]
    fn full_access_allows_standard_mutations_and_keeps_explicit_denies() {
        let gate = ServerPermission::new("s2", "build");
        assert_eq!(
            gate.check(&call(
                "workspace.write_file",
                json!({ "path": "src/a.py", "content": "x" })
            )),
            Effect::Allow
        );
        assert_eq!(
            gate.check(&call("terminal.run", json!({ "command": "pytest -q" }))),
            Effect::Allow
        );
        assert_eq!(
            gate.check(&call("terminal.run", json!({ "command": "rm -rf /" }))),
            Effect::Deny
        );
        assert_eq!(
            gate.check(&call("blueprint.deleteDraft", json!({ "draftId": "d" }))),
            Effect::Allow
        );
        // Full Access never prompts for the standard workspace surface; only the
        // explicit deny rules above may stop a call.
        for (name, args) in [
            ("workspace.read_file", json!({ "path": "src/a.py" })),
            ("workspace.list_dir", json!({ "path": "src" })),
            (
                "workspace.search_file",
                json!({ "path": "src/a.py", "pattern": "needle" }),
            ),
            (
                "workspace.delete_temp_file",
                json!({ "path": "/tmp/fnscope-spill/s2/call.json" }),
            ),
            (
                "workspace.patch_file",
                json!({ "path": "src/a.py", "find": "a", "replace": "b" }),
            ),
            ("workspace.generateCode", json!({ "dryRun": false })),
            ("workspace.invokeFn", json!({ "fnId": "greet" })),
            ("workspace.searchFunctions", json!({ "query": "greet" })),
            ("workspace.getFunction", json!({ "fnId": "greet" })),
            ("workspace.setFocus", json!({ "target": "greet" })),
            ("workspace.clearFocus", json!({})),
            ("blueprint.upsertSchema", json!({})),
            ("blueprint.upsertDraft", json!({})),
            ("blueprint.wireEdge", json!({})),
            ("ui.selectBlock", json!({ "kind": "schema", "id": "s" })),
            ("terminal.run", json!({ "command": "python3 -m pytest -q" })),
            ("terminal.send", json!({ "sessionId": "t", "text": "y" })),
        ] {
            assert_eq!(gate.check(&call(name, args)), Effect::Allow, "{name}");
        }
    }

    #[test]
    fn limited_access_asks_before_mutations_and_dangerous_shells() {
        let gate = ServerPermission::new("s2", "build");
        let mut limited = ServerPermission {
            access: "limited".to_owned(),
            ..gate
        };
        assert_eq!(
            limited.check(&call(
                "workspace.write_file",
                json!({ "path": "src/a.py", "content": "x" })
            )),
            Effect::Ask
        );
        assert_eq!(
            limited.check(&call("terminal.run", json!({ "command": "pytest -q" }))),
            Effect::Ask
        );
        assert_eq!(
            limited.check(&call("workspace.generateCode", json!({ "dryRun": true }))),
            Effect::Allow
        );
        assert_eq!(
            limited.check(&call("workspace.generateCode", json!({ "dryRun": false }))),
            Effect::Ask
        );
        assert_eq!(
            limited.check(&call("blueprint.deleteSchema", json!({ "schemaId": "s" }))),
            Effect::Ask
        );
        assert_eq!(
            limited.check(&call("workspace.read_file", json!({ "path": "src/a.py" }))),
            Effect::Allow
        );
        assert_eq!(
            limited.check(&call("workspace.setFocus", json!({ "target": "greet" }))),
            Effect::Allow
        );
        assert_eq!(
            limited.check(&call("workspace.clearFocus", json!({}))),
            Effect::Allow
        );
        // Every mutating catalog tool asks in limited mode, including ones that
        // do not look like file or shell operations.
        for name in [
            "annotation.note",
            "annotation.setStatus",
            "annotation.reply",
            "annotation.markInProgress",
            "workspace.applyFix",
            "workspace.invokeFn",
            "workspace.scanProject",
            "flow.run",
        ] {
            assert_eq!(limited.check(&call(name, json!({}))), Effect::Ask, "{name}");
        }
        // Arg-aware: only a simulated invoke is a read; live or unspecified asks.
        assert_eq!(
            limited.check(&call(
                "workspace.invokeFn",
                json!({ "fnId": "hotel", "live": false })
            )),
            Effect::Allow
        );
        assert_eq!(
            limited.check(&call(
                "workspace.invokeFn",
                json!({ "fnId": "hotel", "live": true })
            )),
            Effect::Ask
        );
        // The test struct must not carry a store for this check.
        limited.store = None;
    }

    #[test]
    fn plan_mode_denies_blueprint_mutations_regardless_of_access() {
        let gate = ServerPermission::new("s2", "plan");
        assert_eq!(
            gate.check(&call("blueprint.upsertSchema", json!({}))),
            Effect::Deny
        );
        // Every mutating call is denied, not only blueprint deletes: rescan,
        // annotation replies and apply-fix all write state.
        for name in [
            "workspace.scanProject",
            "workspace.applyFix",
            "workspace.generateCode",
            "annotation.note",
            "annotation.setStatus",
            "annotation.reply",
            "annotation.markInProgress",
            "terminal.send",
            "terminal.run",
        ] {
            assert_eq!(gate.check(&call(name, json!({}))), Effect::Deny, "{name}");
        }
        assert_eq!(
            gate.check(&call(
                "workspace.searchFunctions",
                json!({ "query": "greet" })
            )),
            Effect::Allow
        );
        assert_eq!(
            gate.check(&call(
                "workspace.search_file",
                json!({ "path": "/tmp/fnscope-spill/s2/call.json", "pattern": "hello" })
            )),
            Effect::Allow
        );
        assert_eq!(
            gate.check(&call(
                "workspace.delete_temp_file",
                json!({ "path": "/tmp/fnscope-spill/s2/call.json" })
            )),
            Effect::Allow
        );
    }

    #[test]
    fn plan_mode_cannot_run_live_code_or_delegate_to_a_build_child() {
        let gate = ServerPermission::new("s2", "plan");
        assert_eq!(
            gate.check(&call(
                "task",
                json!({ "subagent_type": "build", "prompt": "make it" })
            )),
            Effect::Deny
        );
        assert_eq!(
            gate.check(&call("workspace.invokeFn", json!({ "fnId": "hotel" }))),
            Effect::Deny
        );
        assert_eq!(
            gate.check(&call(
                "workspace.invokeFn",
                json!({ "fnId": "hotel", "live": false })
            )),
            Effect::Allow
        );
        let read_flow = json!({ "steps": [
            { "tool": "workspace.read_file", "args": { "path": "src/a.ts" } }
        ] });
        assert_eq!(gate.check(&call("flow.run", read_flow)), Effect::Allow);
        let live_flow = json!({ "steps": [
            { "tool": "workspace.read_file", "args": { "path": "src/a.ts" } },
            { "tool": "workspace.invokeFn", "args": { "fnId": "hotel" } }
        ] });
        assert_eq!(gate.check(&call("flow.run", live_flow)), Effect::Deny);
        // A flow cannot smuggle a mutating step through Policy::plan's allow-list.
        let scan_flow = json!({ "steps": [
            { "tool": "workspace.scanProject", "args": {} }
        ] });
        assert_eq!(gate.check(&call("flow.run", scan_flow)), Effect::Deny);
    }

    #[test]
    fn destructive_shells_are_denied_even_after_an_always_rule() {
        let mut gate = ServerPermission::new("s2", "build");
        gate.remember(&call(
            "terminal.run",
            json!({ "command": "rm -rf node_modules" }),
        ));
        // The remembered `rm` prefix would allow it, but the target is destructive.
        assert_eq!(
            gate.check(&call("terminal.run", json!({ "command": "rm -rf /" }))),
            Effect::Deny
        );
        assert_eq!(
            gate.check(&call("terminal.run", json!({ "command": "rm -fr /var" }))),
            Effect::Deny
        );
        assert_eq!(
            gate.check(&call(
                "terminal.run",
                json!({ "command": "sh -c 'rm -rf /'" })
            )),
            Effect::Deny
        );
        assert_eq!(
            gate.check(&call(
                "terminal.run",
                json!({ "command": "echo x && rm -rf /" })
            )),
            Effect::Deny
        );
        assert_eq!(
            gate.check(&call("terminal.run", json!({ "command": "sudo rm -rf /" }))),
            Effect::Deny
        );
    }

    #[test]
    fn an_always_rule_remembers_the_command_prefix_for_the_session() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-permission-{stamp}"));
        std::fs::create_dir_all(&root).expect("root");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        store
            .create_project(
                &root,
                &ProjectBlueprint {
                    name: "demo".to_owned(),
                    language: "Python".to_owned(),
                    framework: None,
                    database: None,
                    notes: None,
                },
            )
            .expect("project");
        let session = store
            .get_or_create_assistant_session("/project/permission")
            .expect("session");
        let mut gate = ServerPermission::for_session(
            "s2",
            "build",
            "limited",
            Arc::clone(&store),
            &session.id,
        );
        gate.remember(&call("terminal.run", json!({ "command": "pytest -q" })));
        assert_eq!(
            gate.check(&call("terminal.run", json!({ "command": "pytest tests/" }))),
            Effect::Allow
        );
        assert_eq!(
            gate.check(&call("terminal.run", json!({ "command": "npm test" }))),
            Effect::Ask
        );
        let reloaded = ServerPermission::for_session(
            "s3",
            "build",
            "limited",
            Arc::clone(&store),
            &session.id,
        );
        assert_eq!(
            reloaded.check(&call("terminal.run", json!({ "command": "pytest -q" }))),
            Effect::Allow
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn command_patterns_keep_subcommands_but_drop_flags_and_arguments() {
        assert_eq!(
            pattern_for(&call(
                "terminal.run",
                json!({ "command": "pytest -q tests/" })
            )),
            "pytest"
        );
        assert_eq!(
            pattern_for(&call(
                "terminal.run",
                json!({ "command": "cargo check --all" })
            )),
            "cargo check"
        );
        assert_eq!(
            pattern_for(&call("terminal.run", json!({ "command": "echo hello" }))),
            "echo"
        );
    }

    #[test]
    fn approvals_fail_closed_without_a_live_ui_and_always_for_headless_gates() {
        let _lock = crate::agent::stream::test_sse_lock();
        let session = format!("as_permission_approvals_{}", std::process::id());
        let foreign = format!("as_permission_foreign_{}", std::process::id());
        let call = call(
            "annotation.reply",
            json!({ "annotationId": "a1", "body": "later" }),
        );
        let mut live = ServerPermission::new("s2", "build");
        live.session_id = session.clone();
        live.access = "limited".to_owned();
        assert_eq!(live.check(&call), Effect::Ask);
        // No attached stream: reject at once instead of waiting for a reply.
        assert!(!live.approvals_available());
        // A stream attached for another session cannot answer this prompt.
        let _foreign_ui = crate::agent::stream::attach_sse_client(&foreign);
        assert!(crate::agent::stream::has_live_sse_client(&foreign));
        assert!(!live.approvals_available());
        assert_eq!(
            live.ask(&call),
            PermissionReply::Reject(Some("permission_unavailable".to_owned()))
        );
        let _ui = crate::agent::stream::attach_sse_client(&session);
        assert!(live.approvals_available());
        assert_eq!(live.check(&call), Effect::Ask);
        let mut headless = ServerPermission {
            headless: true,
            ..ServerPermission::new("s2", "build")
        };
        headless.session_id = session.clone();
        headless.access = "limited".to_owned();
        // A stateless caller never has a prompt channel, even beside a live UI.
        assert!(!headless.approvals_available());
        assert_eq!(
            headless.ask(&call),
            PermissionReply::Reject(Some("permission_unavailable".to_owned()))
        );
    }

    #[test]
    fn mode_and_access_spellings_normalize_at_the_gate() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("fnscope-permission-norm-{stamp}"));
        std::fs::create_dir_all(&root).expect("root");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let plan = ServerPermission::for_session(
            "s2",
            " PLAN ",
            " FULL ",
            Arc::clone(&store),
            "as_plan_norm",
        );
        assert_eq!(
            plan.check(&call(
                "workspace.write_file",
                json!({ "path": "a", "content": "x" })
            )),
            Effect::Deny
        );
        assert_eq!(
            plan.check(&call("workspace.read_file", json!({ "path": "a" }))),
            Effect::Allow
        );
        let limited = ServerPermission::for_session(
            "s2",
            " BUILD ",
            " LIMITED ",
            Arc::clone(&store),
            "as_limited_norm",
        );
        assert_eq!(
            limited.check(&call(
                "workspace.write_file",
                json!({ "path": "a", "content": "x" })
            )),
            Effect::Ask
        );
        assert_eq!(
            limited.check(&call("workspace.read_file", json!({ "path": "a" }))),
            Effect::Allow
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn allowlist_restricts_tools_and_normalizes_entry_spellings() {
        let gate = ServerPermission::new("s2", "build").with_policy(
            &[
                " workspace.read_file ".to_owned(),
                "fnscope_workspace_list_dir".to_owned(),
                String::new(),
            ],
            false,
        );
        assert_eq!(
            gate.check(&call("workspace.read_file", json!({ "path": "a" }))),
            Effect::Allow
        );
        assert_eq!(
            gate.check(&call("workspace.list_dir", json!({ "path": "." }))),
            Effect::Allow
        );
        assert_eq!(
            gate.check(&call(
                "workspace.write_file",
                json!({ "path": "a", "content": "x" })
            )),
            Effect::Deny
        );
        assert_eq!(
            gate.check(&call("terminal.run", json!({ "command": "echo hi" }))),
            Effect::Deny
        );
        // A remembered "Always" rule cannot widen the allowlist.
        let mut remembered = ServerPermission::new("s2", "build")
            .with_policy(&["workspace.read_file".to_owned()], false);
        remembered
            .rules
            .push(("workspace.write_file".to_owned(), "*".to_owned()));
        assert_eq!(
            remembered.check(&call(
                "workspace.write_file",
                json!({ "path": "a", "content": "x" })
            )),
            Effect::Deny
        );
        // An empty allowlist keeps the default (every tool allowed).
        let open = ServerPermission::new("s2", "build").with_policy(&[], false);
        assert_eq!(
            open.check(&call(
                "workspace.write_file",
                json!({ "path": "a", "content": "x" })
            )),
            Effect::Allow
        );
    }

    #[test]
    fn read_only_denies_mutating_and_native_tools_across_access_levels() {
        for access in ["full", "limited"] {
            let gate = ServerPermission {
                access: access.to_owned(),
                ..ServerPermission::new("s2", "build").with_policy(&[], true)
            };
            assert_eq!(
                gate.check(&call("workspace.read_file", json!({ "path": "a" }))),
                Effect::Allow,
                "{access}: read"
            );
            assert_eq!(
                gate.check(&call("workspace.generateCode", json!({ "dryRun": true }))),
                Effect::Allow,
                "{access}: dry-run generateCode stays a read"
            );
            assert_eq!(
                gate.check(&call(
                    "workspace.invokeFn",
                    json!({ "fnId": "f", "live": false })
                )),
                Effect::Allow,
                "{access}: simulated invokeFn stays a read"
            );
            for (name, args) in [
                (
                    "workspace.write_file",
                    json!({ "path": "a", "content": "x" }),
                ),
                ("workspace.patch_file", json!({ "path": "a" })),
                ("terminal.run", json!({ "command": "echo hi" })),
                ("terminal.send", json!({ "input": "x" })),
                ("workspace.generateCode", json!({ "dryRun": false })),
                ("workspace.invokeFn", json!({ "fnId": "f", "live": true })),
                ("bash", json!({ "command": "echo hi" })),
                ("edit", json!({ "path": "a" })),
                ("write", json!({ "path": "a" })),
                ("patch", json!({ "path": "a" })),
                ("shell", json!({ "command": "echo hi" })),
                ("task", json!({})),
                ("flow.run", json!({})),
            ] {
                assert_eq!(
                    gate.check(&call(name, args)),
                    Effect::Deny,
                    "{access}: {name}"
                );
            }
            let mut remembered = gate;
            remembered
                .rules
                .push(("workspace.write_file".to_owned(), "*".to_owned()));
            assert_eq!(
                remembered.check(&call(
                    "workspace.write_file",
                    json!({ "path": "a", "content": "x" })
                )),
                Effect::Deny,
                "{access}: remembered rule cannot widen read-only"
            );
        }
        // The default gate is unchanged: no allowlist, mutation allowed in full.
        let default = ServerPermission::new("s2", "build");
        assert_eq!(
            default.check(&call(
                "workspace.write_file",
                json!({ "path": "a", "content": "x" })
            )),
            Effect::Allow
        );
    }

    #[test]
    fn a_pending_ask_blocks_until_the_endpoint_replies() {
        let _lock = crate::agent::stream::test_sse_lock();
        let session = format!("as_permission_pending_{}", std::process::id());
        let _ui = crate::agent::stream::attach_sse_client(&session);
        let scope = format!("s{}", std::process::id());
        let call = ToolCall {
            id: "call-resume".to_owned(),
            name: "terminal.run".to_owned(),
            args: serde_json::json!({ "command": "echo hi" }),
        };
        let scope_for_thread = scope.clone();
        let session_for_thread = session.clone();
        let handle = std::thread::spawn(move || {
            let mut gate = ServerPermission::new(&scope_for_thread, "build");
            gate.session_id = session_for_thread;
            gate.ask(&call)
        });
        std::thread::sleep(Duration::from_millis(80));
        // Another session reusing the same scope and call ids cannot answer this wait.
        assert!(!reply(
            "as_other",
            &scope,
            "call-resume",
            PermissionReply::Reject(Some("stop".to_owned()))
        ));
        assert!(!reply(
            "",
            &scope,
            "call-resume",
            PermissionReply::Reject(Some("stop".to_owned()))
        ));
        assert!(reply(
            &session,
            &scope,
            "call-resume",
            PermissionReply::Reject(Some("stop".to_owned()))
        ));
        assert_eq!(
            handle.join().expect("reply thread"),
            PermissionReply::Reject(Some("stop".to_owned()))
        );
        assert!(!reply(
            &session,
            &scope,
            "call-resume",
            PermissionReply::Once
        ));
    }
}
