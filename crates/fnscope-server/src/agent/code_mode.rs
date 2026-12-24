//! Native Code Mode: one `code.run` tool that executes a model-written
//! JavaScript script inside an embedded QuickJS-NG runtime.
//!
//! The script holds no authority. Every SDK call crosses one synchronous
//! bridge function into the host, which validates, authorizes and executes it
//! through the same registry a direct tool call uses; the script only receives
//! the observation data it asked for.
//!
//! Why an embedded engine: no child process, no stdio protocol, and no host
//! filesystem or network surface for the script to reach. QuickJS runs on a
//! dedicated worker thread with a hard memory cap, a stack cap and an interrupt
//! handler that enforces the script clock and the turn's cancel flag.

use crate::agent::permission::{self, ServerPermission};
use crate::agent::stream;
use crate::agent::trace::Tracer;
use crate::agent::ui_bridge::UiBridgeTransport;
use fnscope_agent::tool_names::resolve_tool_name;
use fnscope_agent::{
    AgentEvent, CancelToken, Effect, NoopObserver, PermissionGate, PermissionReply, Tool, ToolCall,
    ToolDispatcher, ToolObservation, ToolRegistry, ToolResult, ToolSpec,
};
use fnscope_store::Store;
use rquickjs::{Context, Ctx, Function, Runtime, Value as JsValue};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The single tool advertised in Code Mode.
pub(crate) const CODE_TOOL_NAME: &str = "code.run";
/// A script larger than this is a prompt mistake, not a program.
const MAX_CODE_CHARS: usize = 100_000;
/// Wall-clock ceiling for one script, excluding time spent waiting on a human.
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(120);
/// An unbounded loop must not turn into an unbounded number of nested effects.
const MAX_NESTED_CALLS: usize = 120;
/// Same human-approval window the direct controller uses.
const PERMISSION_TIMEOUT: Duration = Duration::from_secs(600);
/// What the model sees inline; the complete payload is spilled instead.
const MODEL_VISIBLE_CHARS: usize = 16_000;
/// Retained tail of script output captured from `fnscope.log`/`console`.
const STDOUT_TAIL_CHARS: usize = 8_000;
/// Hard ceiling for one result payload before it is spilled to disk.
const MAX_SCRIPT_RESULT_BYTES: usize = 4 * 1024 * 1024;
/// Per-call cap on one logged line, so one `log` cannot flood the tail.
const MAX_LOG_CHARS: usize = 2_000;
/// Hard heap ceiling covering JS objects and array buffers.
const CODE_MEMORY_LIMIT_BYTES: usize = 256 * 1024 * 1024;
/// Recursion ceiling; the engine's own default is a quarter of a megabyte.
const CODE_STACK_LIMIT_BYTES: usize = 1024 * 1024;
/// Native stack reserved for the worker: the engine's 1MB JS stack plus the
/// Rust host frames a nested dispatch can add must fit comfortably.
const CODE_THREAD_STACK_BYTES: usize = 8 * 1024 * 1024;
/// Interrupt reason values shared with the engine's interrupt handler.
const INTERRUPT_NONE: u8 = 0;
/// The script clock expired.
const INTERRUPT_TIMEOUT: u8 = 1;
/// The parent turn was cancelled.
const INTERRUPT_CANCEL: u8 = 2;

/// The embedded SDK prelude written beside every script.
const SDK_SOURCE: &str = include_str!("code_sdk.mjs");

/// Host state the parent turn lends to `code.run`.
///
/// It is absent from the nested registry Code Mode builds for itself, which is
/// what keeps `code.run` from recursing.
#[derive(Clone)]
pub(crate) struct CodeContext {
    /// Assistant session that owns permission rules and persisted events.
    pub(crate) session_id: String,
    /// `full` or `limited`, applied to every nested call.
    pub(crate) access: String,
    /// Coordinator that syncs file mutations back into the graph once per script.
    pub(crate) rescan: Option<Arc<crate::rescan::RescanCoordinator>>,
    /// Workspace scope id the rescan belongs to.
    pub(crate) project_scope_id: String,
    /// True for stateless callers (MCP/REST) that never have an approval UI.
    pub(crate) headless: bool,
    /// Per-session allowlist for nested calls; empty allows every tool.
    pub(crate) allowed_tools: Vec<String>,
    /// Hard read-only flag applied to every nested call.
    pub(crate) read_only: bool,
}

/// One `code.run` handler: the model writes a script, the host keeps the keys.
pub(crate) struct CodeTool {
    /// Execution scope whose events and spill folder the run uses.
    scope_id: String,
    /// Shared store that owns the project and session rows.
    store: Arc<Store>,
    /// `plan` or `build`, applied to nested calls.
    mode: String,
    /// Outer turn's stop flag; cancelling interrupts the script too.
    cancel: CancelToken,
    /// Session, access, rescan and workspace ids from the parent turn.
    context: CodeContext,
    /// Nested registry built once: `spec()` and `execute()` must see the same set.
    nested: Arc<ToolRegistry>,
    /// Test-only override of the script clock; production uses [`SCRIPT_TIMEOUT`].
    #[cfg(test)]
    script_timeout: Option<Duration>,
}

impl CodeTool {
    /// Builds the handler for one Code Mode turn.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        scope_id: &str,
        root: PathBuf,
        terminal: Arc<crate::terminal::SessionRegistry>,
        store: Arc<Store>,
        mode: &str,
        ui: Arc<dyn UiBridgeTransport>,
        cancel: CancelToken,
        context: CodeContext,
    ) -> Self {
        let mode = crate::agent::mode::normalize_mode(mode);
        let mut context = context;
        context.access = crate::agent::mode::normalize_access(&context.access);
        context.allowed_tools =
            crate::agent::permission::normalize_allowed_tools(&context.allowed_tools);
        let nested = Arc::new(build_nested_registry(
            scope_id, &root, &terminal, &store, &mode, &ui, &cancel,
        ));
        Self {
            scope_id: scope_id.to_owned(),
            store,
            mode,
            cancel,
            context,
            nested,
            #[cfg(test)]
            script_timeout: None,
        }
    }

    /// Shortens the script clock for one test without touching production limits.
    #[cfg(test)]
    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.script_timeout = Some(timeout);
        self
    }

    /// Effective script clock for this run.
    fn script_timeout(&self) -> Duration {
        #[cfg(test)]
        if let Some(timeout) = self.script_timeout {
            return timeout;
        }
        SCRIPT_TIMEOUT
    }

    /// Runs one script attempt on its own worker thread and collects the host state.
    fn run_script(&self, code: &str, tracer: &Arc<Tracer>, run_id: &str) -> ScriptOutcome {
        let started = Instant::now();
        let limit = self.script_timeout();
        let clock = Arc::new(Mutex::new(RunClock::new(limit)));
        let interrupt = Arc::new(AtomicU8::new(INTERRUPT_NONE));
        let host = Arc::new(Mutex::new(CodeRunHost {
            registry: Arc::clone(&self.nested),
            clock: Arc::clone(&clock),
            gate: ServerPermission::for_session_with_headless(
                &self.scope_id,
                &self.mode,
                &self.context.access,
                Arc::clone(&self.store),
                &self.context.session_id,
                self.context.headless,
            )
            .with_policy(&self.context.allowed_tools, self.context.read_only),
            store: Arc::clone(&self.store),
            session_id: self.context.session_id.clone(),
            scope_id: self.scope_id.clone(),
            cancel: self.cancel.clone(),
            tracer: Arc::clone(tracer),
            run_id: run_id.to_owned(),
            mode: self.mode.clone(),
            allowed_tools: self.context.allowed_tools.clone(),
            seq: 0,
            calls: Vec::new(),
            needs_rescan: false,
            stop: None,
            stdout: Tail::new(STDOUT_TAIL_CHARS),
        }));
        let worker_host = Arc::clone(&host);
        let worker_clock = Arc::clone(&clock);
        let worker_interrupt = Arc::clone(&interrupt);
        let worker_cancel = self.cancel.clone();
        let worker_code = code.to_owned();
        let spawned = std::thread::Builder::new()
            .name("fnscope-code".to_owned())
            .stack_size(CODE_THREAD_STACK_BYTES)
            .spawn(move || {
                run_quickjs(
                    worker_host,
                    &worker_code,
                    worker_clock,
                    worker_interrupt,
                    worker_cancel,
                    limit,
                )
            });
        let script = match spawned {
            Ok(handle) => match handle.join() {
                Ok(outcome) => outcome,
                Err(panic) => QuickJsRun::failure(format!(
                    "the code runtime panicked: {}",
                    panic_message(panic)
                )),
            },
            Err(error) => {
                QuickJsRun::startup_failure(format!("cannot start the code worker thread: {error}"))
            }
        };
        let elapsed_ms = started.elapsed().as_millis() as u64;
        // The worker has joined, so this lock can never wait on the script.
        let mut host = lock_host(&host);
        let calls = std::mem::take(&mut host.calls);
        let needs_rescan = host.needs_rescan;
        let stdout = host.stdout.text();
        let stopped = host.stop.clone();
        drop(host);
        let mut script = script;
        if script.stop_reason.is_none() {
            if let Some(reason) = stopped {
                script = QuickJsRun::failure(reason);
            }
        }
        ScriptOutcome {
            result: script.result,
            stop_reason: script.stop_reason,
            calls,
            needs_rescan,
            stdout,
            exit_code: script.exit_code,
            elapsed_ms,
        }
    }
}

impl Tool for CodeTool {
    fn spec(&self) -> ToolSpec {
        code_run_spec(&self.nested, &self.mode, &self.context.allowed_tools)
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let args = match parse_code_args(&call.args) {
            Ok(args) => args,
            Err(error) => return ToolResult::failed(format!("{CODE_TOOL_NAME}: {error}")),
        };
        let run_id = unique_run_id();
        let tracer = Arc::new(Tracer::new(
            Arc::clone(&self.store),
            self.context.session_id.clone(),
            self.scope_id.clone(),
            None,
        ));
        tracer.record(
            "code.start",
            format!(
                "run={run_id} language={} code_chars={}",
                args.language,
                args.code.chars().count()
            ),
            Some(json!({
                "run": run_id,
                "language": args.language,
                "codeChars": args.code.chars().count(),
                "mode": self.mode,
                "access": self.context.access,
            })),
        );
        let outcome = self.run_script(&args.code, &tracer, &run_id);
        let mut rescanned = false;
        if outcome.needs_rescan {
            if let Some(rescan) = self.context.rescan.as_ref() {
                if !self.context.project_scope_id.is_empty()
                    && rescan
                        .rescan_code_batch(&self.context.project_scope_id, "code")
                        .is_ok()
                {
                    rescanned = true;
                }
            }
        }
        let ScriptOutcome {
            result,
            stop_reason,
            calls,
            needs_rescan: _,
            stdout,
            exit_code,
            elapsed_ms,
        } = outcome;
        let call_count = calls.len();
        let mut data = json!({
            "calls": calls,
            "elapsedMs": elapsed_ms,
            "stdout": stdout,
            "stderr": String::new(),
            "rescanned": rescanned,
            "exitCode": exit_code,
        });
        let failure = match result {
            Some(mut value) => {
                // A result payload above 4MB is never inlined: the complete JSON
                // goes to the spill folder and the model gets a compact marker.
                cap_script_payload(&mut value, &self.scope_id, &run_id);
                if value.get("ok").and_then(Value::as_bool) == Some(true) {
                    data["result"] = value.get("result").cloned().unwrap_or(Value::Null);
                    None
                } else {
                    let error = value
                        .get("error")
                        .cloned()
                        .unwrap_or_else(|| json!({ "message": "the script failed" }));
                    let message = error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("the script failed")
                        .to_owned();
                    data["errorKind"] = json!("code");
                    data["error"] = error;
                    Some(format!("code failed: {message}"))
                }
            }
            None => {
                let reason =
                    stop_reason.unwrap_or_else(|| "the script ended without a result".to_owned());
                let kind = stop_kind(&reason);
                data["errorKind"] = json!(kind);
                data["error"] = json!({ "message": reason.clone() });
                Some(format!("code failed: {reason}"))
            }
        };
        let data = bounded_code_data(data, &self.scope_id, &run_id);
        tracer.record(
            "code.finish",
            format!(
                "run={run_id} calls={call_count} elapsed_ms={elapsed_ms} ok={}",
                failure.is_none()
            ),
            Some(json!({
                "run": run_id,
                "calls": call_count,
                "elapsedMs": elapsed_ms,
                "ok": failure.is_none(),
                "rescanned": rescanned,
                "spillPath": data.get("spillPath").cloned().unwrap_or(Value::Null),
            })),
        );
        match failure {
            None => ToolResult::done(
                one_line(
                    &format!(
                        "ran code: {call_count} call(s) in {elapsed_ms}ms{}",
                        if rescanned { " (rescanned)" } else { "" }
                    ),
                    180,
                ),
                data,
            ),
            Some(message) => ToolResult::failed_with(
                one_line(&format!("{message} ({call_count} call(s))"), 180),
                data,
            ),
        }
    }
}

/// Builds the nested registry: every normal tool, never another `code.run`.
fn build_nested_registry(
    scope_id: &str,
    root: &Path,
    terminal: &Arc<crate::terminal::SessionRegistry>,
    store: &Arc<Store>,
    mode: &str,
    ui: &Arc<dyn UiBridgeTransport>,
    cancel: &CancelToken,
) -> ToolRegistry {
    // MCP is the normal tool set here; Code Mode only changes what the model
    // may call directly, not the tools a script can drive.
    crate::agent::run::build_registry(
        scope_id,
        root,
        terminal,
        store,
        mode,
        "mcp",
        false,
        None,
        Arc::clone(ui),
        cancel,
    )
}

/// The one tiny advertised schema: a script and its authoring language.
///
/// Shared with the MCP bridge so both hosts advertise the exact same tool; the
/// description is generated from the live registry so it can never drift.
pub(crate) fn code_run_spec(
    registry: &ToolRegistry,
    mode: &str,
    allowed_tools: &[String],
) -> ToolSpec {
    ToolSpec {
        name: CODE_TOOL_NAME.to_owned(),
        description: crate::agent::code_manifest::code_run_description(
            registry,
            mode,
            allowed_tools,
        ),
        parameters: json!({
            "type": "object",
            "properties": {
                "code": {
                    "type": "string",
                    "description": "JavaScript body. `fnscope` is pre-bound; use `return` for the concise result."
                },
                "language": {
                    "type": "string",
                    "enum": ["javascript"],
                    "description": "Authoring language; only JavaScript is accepted."
                }
            },
            "required": ["code"],
            "additionalProperties": false,
        }),
    }
}

/// Validated `code.run` arguments.
#[derive(Debug)]
struct CodeArgs {
    /// Script body embedded in the async wrapper.
    code: String,
    /// Always `javascript`; QuickJS executes no other language.
    language: String,
}

/// Validates the script before any runtime is created.
fn parse_code_args(args: &Value) -> Result<CodeArgs, String> {
    let Some(object) = args.as_object() else {
        return Err("arguments must be an object".to_owned());
    };
    if let Some(extra) = object
        .keys()
        .find(|key| !matches!(key.as_str(), "code" | "language"))
    {
        return Err(format!("unexpected field `{extra}`"));
    }
    let Some(code) = object.get("code").and_then(Value::as_str) else {
        return Err("missing required field `code`".to_owned());
    };
    if code.trim().is_empty() {
        return Err("`code` must not be empty".to_owned());
    }
    let chars = code.chars().count();
    if chars > MAX_CODE_CHARS {
        return Err(format!(
            "`code` is {chars} chars; the limit is {MAX_CODE_CHARS}"
        ));
    }
    let language = match object.get("language").and_then(Value::as_str) {
        None | Some("javascript") => "javascript",
        Some("typescript") => {
            return Err(
                "`language` must be javascript: the embedded runtime executes JavaScript only"
                    .to_owned(),
            )
        }
        Some(other) => return Err(format!("`language` must be javascript, got `{other}`")),
    };
    Ok(CodeArgs {
        code: code.to_owned(),
        language: language.to_owned(),
    })
}

/// Wraps user code in one async arrow so `await` and `return` behave like a
/// script, then stores the JSON result on `globalThis` for the host to read.
fn wrapper_script(code: &str) -> String {
    format!(
        r#"globalThis.__fnscopeResultText = undefined;
const fnscope = globalThis.__fnscopeCreateSdk();
function __fnscopeDescribeError(error) {{
  const payload = {{
    name: error && error.name ? String(error.name) : 'Error',
    message: error && error.message ? String(error.message) : String(error),
  }};
  if (error && error.__fnscope) {{
    payload.tool = error.tool;
    payload.summary = error.summary;
    payload.kind = error.kind;
    payload.hint = error.hint;
    payload.data = error.data === undefined ? null : error.data;
  }} else if (error && typeof error.stack === 'string') {{
    payload.stack = error.stack.split('\n').slice(0, 8).join('\n');
  }}
  return payload;
}}
function __fnscopeStringify(value) {{
  return JSON.stringify(value, function (key, item) {{
    if (typeof item === 'function' || typeof item === 'symbol') {{
      throw new Error('the script result is not JSON-serializable (' + typeof item + ' at ' + key + ')');
    }}
    return item;
  }});
}}
(async () => {{
  let __fnscopePayload;
  try {{
    const __fnscopeValue = await (async () => {{
{code}
    }})();
    __fnscopePayload = {{ ok: true, result: __fnscopeValue === undefined ? null : __fnscopeValue }};
  }} catch (error) {{
    __fnscopePayload = {{ ok: false, error: __fnscopeDescribeError(error) }};
  }}
  let __fnscopeText;
  try {{
    __fnscopeText = __fnscopeStringify(__fnscopePayload);
  }} catch (error) {{
    __fnscopeText = JSON.stringify({{ ok: false, error: {{ message: 'the script result is not JSON-serializable: ' + String(error) }} }});
  }}
  globalThis.__fnscopeResultText = __fnscopeText;
}})();
"#
    )
}

/// Host-side executor for one script: owns the permission gate, call log and
/// dirty-workspace flag while the embedded runtime runs.
struct CodeRunHost {
    /// Nested registry with every normal tool.
    registry: Arc<ToolRegistry>,
    /// Script clock; paused only while a human answers a prompt.
    clock: Arc<Mutex<RunClock>>,
    /// Live policy for this session and access level.
    gate: ServerPermission,
    /// Store for permission events.
    store: Arc<Store>,
    /// Assistant session that owns the scope.
    session_id: String,
    /// Outer execution scope, also the permission reply key.
    scope_id: String,
    /// Turn stop flag.
    cancel: CancelToken,
    /// Optional trace sink.
    tracer: Arc<Tracer>,
    /// Unique run id used in every nested call id.
    run_id: String,
    /// `plan` or `build`, used to filter the SDK listing.
    mode: String,
    /// Normalized per-session allowlist; empty shows every executable tool.
    allowed_tools: Vec<String>,
    /// Monotonic nested-call counter.
    seq: usize,
    /// Compact call log returned to the model.
    calls: Vec<Value>,
    /// True when a successful file mutation needs one final coordinator rescan.
    needs_rescan: bool,
    /// A hard stop (call limit) that the final outcome must report even if the
    /// script catches the rejection.
    stop: Option<String>,
    /// Bounded capture of `fnscope.log`/`console` output.
    stdout: Tail,
}

impl CodeRunHost {
    /// Answers one SDK request with a JSON payload, or stops the script.
    fn handle(&mut self, raw_name: &str, args: Value) -> Result<Value, String> {
        self.seq += 1;
        if self.seq > MAX_NESTED_CALLS {
            return Err(format!(
                "code_limit: the script exceeded {MAX_NESTED_CALLS} nested calls"
            ));
        }
        let known: Vec<String> = self
            .registry
            .specs()
            .into_iter()
            .map(|spec| spec.name)
            .collect();
        if raw_name == "__list" {
            let mut tools: Vec<Value> = known
                .iter()
                .filter(|name| self.registry.is_executable(name.as_str()))
                .filter(|name| {
                    crate::agent::permission::tool_allowed(&self.allowed_tools, name.as_str())
                })
                // Plan mode never offers a statically mutating tool to the
                // script. The listing is schema-only and has no call args, so
                // the static marker stays conservative: arg-dependent reads
                // (`live:false` invokeFn, `dryRun:true` generateCode) are still
                // labeled mutating here, while the gate authorizes them when
                // actually called with those args.
                .filter(|name| {
                    !crate::agent::mode::is_plan_mode(&self.mode)
                        || !crate::agent::catalog::is_mutating(name.as_str())
                })
                .map(|name| {
                    let summary = self
                        .registry
                        .spec(name.as_str())
                        .map(|spec| one_line(&spec.description, 120))
                        .unwrap_or_default();
                    json!({
                        "name": name.as_str(),
                        "mutating": crate::agent::catalog::is_mutating(name.as_str()),
                        "summary": summary,
                    })
                })
                .collect();
            tools.sort_by(|left, right| {
                left.get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .cmp(right.get("name").and_then(Value::as_str).unwrap_or(""))
            });
            return Ok(response_payload(true, Value::Array(tools), None));
        }
        if raw_name == "__describe" {
            let requested = args.get("name").and_then(Value::as_str).unwrap_or("");
            let canonical =
                resolve_tool_name(requested, &known).unwrap_or_else(|| requested.to_owned());
            if !crate::agent::permission::tool_allowed(&self.allowed_tools, &canonical) {
                return Ok(response_payload(
                    false,
                    Value::Null,
                    Some(tool_error(
                        "not_found",
                        format!("unknown tool `{requested}`"),
                        requested,
                        "unknown tool",
                        None,
                        Value::Null,
                    )),
                ));
            }
            return Ok(match self.registry.spec(&canonical) {
                Some(spec) => response_payload(true, describe_spec(spec), None),
                None => response_payload(
                    false,
                    Value::Null,
                    Some(tool_error(
                        "not_found",
                        format!("unknown tool `{requested}`"),
                        requested,
                        "unknown tool",
                        None,
                        Value::Null,
                    )),
                ),
            });
        }
        let name = resolve_tool_name(raw_name, &known).unwrap_or_else(|| raw_name.to_owned());
        let call = ToolCall {
            id: format!("code-{}-{}", self.run_id, self.seq),
            name,
            args,
        };
        match self.gate.check(&call) {
            Effect::Deny => {
                let observation = ToolObservation::failed(
                    &call,
                    "permission",
                    format!("permission denied: {}", call.name),
                );
                return Ok(self.record(&call, observation));
            }
            Effect::Allow => {}
            Effect::Ask => {
                // No attached UI for this session can answer an approval
                // prompt: fail closed at once instead of publishing an
                // unanswerable prompt and waiting out the 600s timeout.
                if !self.gate.can_prompt() {
                    let observation = ToolObservation::failed(
                        &call,
                        "permission_unavailable",
                        "limited-access approval requires an attached UI stream",
                    );
                    return Ok(self.record(&call, observation));
                }
                if !emit_permission_asked(&self.store, &self.session_id, &self.scope_id, &call) {
                    let observation = ToolObservation::failed(
                        &call,
                        "permission",
                        "permission prompt could not be delivered",
                    );
                    return Ok(self.record(&call, observation));
                }
                lock_clock(&self.clock).pause();
                // A listener was attached, but it may close mid-prompt; the
                // wait stays bounded by PERMISSION_TIMEOUT and cancel.
                let reply = permission::wait_until(
                    &self.session_id,
                    &self.scope_id,
                    &call.id,
                    Instant::now() + PERMISSION_TIMEOUT,
                    &self.cancel,
                );
                // Resume even on reject/cancel: one stalled prompt must never
                // consume the rest of the script clock.
                lock_clock(&self.clock).resume();
                match reply {
                    PermissionReply::Once => {
                        emit_permission_replied(
                            &self.store,
                            &self.session_id,
                            &self.scope_id,
                            &call,
                            "once",
                            None,
                        );
                    }
                    PermissionReply::Always => {
                        emit_permission_replied(
                            &self.store,
                            &self.session_id,
                            &self.scope_id,
                            &call,
                            "always",
                            None,
                        );
                        self.gate.remember(&call);
                    }
                    PermissionReply::Reject(feedback) => {
                        emit_permission_replied(
                            &self.store,
                            &self.session_id,
                            &self.scope_id,
                            &call,
                            "reject",
                            feedback.as_deref(),
                        );
                        let message = feedback
                            .clone()
                            .filter(|text| !text.trim().is_empty())
                            .unwrap_or_else(|| "permission rejected".to_owned());
                        let observation = ToolObservation::failed(&call, "permission", message);
                        return Ok(self.record(&call, observation));
                    }
                }
            }
        }
        let mut gate = ApprovedGate {
            inner: &mut self.gate,
            call_id: call.id.clone(),
        };
        let mut observer = NoopObserver;
        let observation = ToolDispatcher::new(self.registry.as_ref(), &mut gate, &mut observer)
            .with_scope(&self.scope_id)
            .dispatch(&call);
        Ok(self.record(&call, observation))
    }

    /// Logs one observation and turns it into the SDK's JSON payload.
    fn record(&mut self, call: &ToolCall, observation: ToolObservation) -> Value {
        let mut entry = json!({
            "tool": observation.tool.clone(),
            "ok": observation.ok,
            "summary": one_line(&observation.summary, 200),
            "durationMs": observation.duration_ms,
        });
        if !observation.ok {
            entry["error"] = json!(observation
                .error
                .as_ref()
                .map(|error| error.kind.as_str())
                .unwrap_or("execution"));
        }
        self.tracer.record(
            "code.call",
            format!(
                "{} ok={} duration_ms={}",
                observation.tool, observation.ok, observation.duration_ms
            ),
            Some(json!({
                "callId": call.id,
                "tool": observation.tool.clone(),
                "ok": observation.ok,
                "summary": one_line(&observation.summary, 200),
                "durationMs": observation.duration_ms,
            })),
        );
        // Even when the tool rescanned itself, only the coordinator publishes
        // GraphChanged; one final coordinator pass per script makes the UI
        // converge once. Per-call internal rescans still cost time - suppressing
        // them needs a store-level flag, which is a documented limitation.
        if requires_final_rescan(observation.ok, &observation.tool, &call.args) {
            self.needs_rescan = true;
        }
        self.calls.push(entry);
        if observation.ok {
            response_payload(true, observation.data, None)
        } else {
            response_payload(false, Value::Null, Some(observation_error(&observation)))
        }
    }
}

/// Gate wrapper for the outer Code Mode turn: `code.run` itself has no effect
/// and must start even in plan mode, while every other call keeps the real
/// policy (including flow steps re-entered through the same gate).
pub(crate) struct CodeEntryGate<'a> {
    /// The turn's real gate.
    inner: &'a mut ServerPermission,
}

impl<'a> CodeEntryGate<'a> {
    /// Wraps the session gate for one Code Mode turn.
    pub(crate) fn new(inner: &'a mut ServerPermission) -> Self {
        Self { inner }
    }
}

impl PermissionGate for CodeEntryGate<'_> {
    fn check(&self, call: &ToolCall) -> Effect {
        if call.name == CODE_TOOL_NAME {
            Effect::Allow
        } else {
            self.inner.check(call)
        }
    }

    fn can_prompt(&self) -> bool {
        self.inner.can_prompt()
    }

    fn ask(&mut self, call: &ToolCall) -> PermissionReply {
        self.inner.ask(call)
    }

    fn remember(&mut self, call: &ToolCall) {
        self.inner.remember(call);
    }
}

/// Gate wrapper for one already-approved call: the dispatcher must not ask a
/// second time, but every other decision still comes from the real gate.
struct ApprovedGate<'a> {
    /// The turn's live gate.
    inner: &'a mut ServerPermission,
    /// Call id the host already approved.
    call_id: String,
}

impl PermissionGate for ApprovedGate<'_> {
    fn check(&self, call: &ToolCall) -> Effect {
        if call.id == self.call_id {
            Effect::Allow
        } else {
            self.inner.check(call)
        }
    }

    fn can_prompt(&self) -> bool {
        self.inner.can_prompt()
    }

    fn ask(&mut self, call: &ToolCall) -> PermissionReply {
        self.inner.ask(call)
    }

    fn remember(&mut self, call: &ToolCall) {
        self.inner.remember(call);
    }
}

/// One JSON response payload for the SDK.
fn response_payload(ok: bool, data: Value, error: Option<Value>) -> Value {
    if ok {
        json!({ "ok": true, "data": data })
    } else {
        json!({
            "ok": false,
            "error": error.unwrap_or_else(|| json!({ "message": "tool call failed" })),
        })
    }
}

/// Error shape the SDK turns into a rejected promise.
fn tool_error(
    kind: &str,
    message: String,
    tool: &str,
    summary: &str,
    hint: Option<&str>,
    data: Value,
) -> Value {
    let mut error = json!({
        "kind": kind,
        "message": message,
        "summary": summary,
        "tool": tool,
        "data": data,
    });
    if let Some(hint) = hint.filter(|hint| !hint.is_empty()) {
        error["hint"] = json!(hint);
    }
    error
}

/// Maps one failed observation to the SDK error shape.
fn observation_error(observation: &ToolObservation) -> Value {
    let kind = observation
        .error
        .as_ref()
        .map(|error| error.kind.as_str())
        .unwrap_or("execution");
    let message = observation
        .error
        .as_ref()
        .map(|error| error.message.clone())
        .unwrap_or_else(|| observation.summary.clone());
    let hint = observation.data.get("hint").and_then(Value::as_str);
    tool_error(
        kind,
        message,
        &observation.tool,
        &observation.summary,
        hint,
        observation.data.clone(),
    )
}

/// Compact schema for `fnscope.describe`: required fields and one-line
/// property shapes, never the full multi-kilobyte nested schema.
fn describe_spec(spec: &ToolSpec) -> Value {
    let required: Vec<String> = spec
        .parameters
        .get("required")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut properties = serde_json::Map::new();
    if let Some(entries) = spec.parameters.get("properties").and_then(Value::as_object) {
        for (name, schema) in entries {
            let mut entry = serde_json::Map::new();
            if let Some(kind) = schema.get("type").and_then(Value::as_str) {
                entry.insert("type".to_owned(), json!(kind));
            }
            if let Some(values) = schema.get("enum") {
                entry.insert("enum".to_owned(), values.clone());
            }
            if let Some(description) = schema.get("description").and_then(Value::as_str) {
                entry.insert(
                    "description".to_owned(),
                    json!(truncate_chars(description, 160)),
                );
            }
            if required.iter().any(|required| required == name) {
                entry.insert("required".to_owned(), json!(true));
            }
            if let Some(nested) = schema.get("properties").and_then(Value::as_object) {
                entry.insert(
                    "fields".to_owned(),
                    json!(nested.keys().cloned().collect::<Vec<_>>()),
                );
            }
            properties.insert(name.clone(), Value::Object(entry));
        }
    }
    let mut out = json!({
        "name": spec.name,
        "description": truncate_chars(&spec.description, 400),
        "required": required,
        "properties": properties,
    });
    let full = spec.parameters.to_string();
    if full.chars().count() <= 2_000 {
        out["schema"] = spec.parameters.clone();
    }
    out
}

/// True when a successful call may have changed project files.
///
/// DB-only blueprint, plan and goal mutations deliberately return false: the
/// graph rescan reads the filesystem, so it cannot repair those rows.
fn is_fs_mutation(tool: &str, args: &Value) -> bool {
    match tool {
        "workspace.write_file"
        | "workspace.patch_file"
        | "workspace.scanProject"
        | "workspace.invokeFn"
        | "workspace.applyFix"
        | "terminal.run" => true,
        "workspace.generateCode" => args.get("dryRun").and_then(Value::as_bool) == Some(false),
        _ => false,
    }
}

/// True when this call obliges the host to run one final coordinator rescan.
///
/// Independent of any per-call `data.rescan`: the coordinator is what publishes
/// `GraphChanged`, so the script always ends with exactly one coordinator pass.
fn requires_final_rescan(ok: bool, tool: &str, args: &Value) -> bool {
    ok && is_fs_mutation(tool, args)
}

/// Persists one permission event and broadcasts it, mirroring the controller's
/// failure-tolerant behavior: a busy store must not abort the script.
fn emit_permission_asked(store: &Store, session_id: &str, scope_id: &str, call: &ToolCall) -> bool {
    emit_event(
        store,
        session_id,
        scope_id,
        AgentEvent::PermissionAsked {
            call_id: call.id.clone(),
            action: call.name.clone(),
            resources: permission_resources(call)
                .into_iter()
                .filter(|resource| resource != "*")
                .collect(),
            preview: one_line(&format!("{} {}", call.name, call.args), 240),
        },
    )
}

/// Persists the user's answer so the UI chip closes with the same call id.
fn emit_permission_replied(
    store: &Store,
    session_id: &str,
    scope_id: &str,
    call: &ToolCall,
    reply: &str,
    feedback: Option<&str>,
) {
    emit_event(
        store,
        session_id,
        scope_id,
        AgentEvent::PermissionReplied {
            call_id: call.id.clone(),
            reply: reply.to_owned(),
            feedback: feedback.map(str::to_owned),
        },
    );
}

/// One append-then-publish step for a host-side agent event.
fn emit_event(store: &Store, session_id: &str, scope_id: &str, event: AgentEvent) -> bool {
    let kind = event.kind();
    let call_id = event.call_id().map(str::to_owned);
    let payload = event.payload().to_string();
    match store.append_agent_event(session_id, scope_id, kind, call_id.as_deref(), &payload) {
        Ok(stored) => {
            stream::publish(session_id, &stored);
            true
        }
        Err(_) => false,
    }
}

/// Resource a permission prompt names: the command, the path or `*`.
fn permission_resources(call: &ToolCall) -> Vec<String> {
    let value = match call.name.as_str() {
        "terminal.run" | "terminal.send" => {
            call.args.get("command").or_else(|| call.args.get("input"))
        }
        _ => call.args.get("path"),
    }
    .and_then(Value::as_str)
    .unwrap_or("*");
    vec![value.to_owned()]
}

/// Bounds one inline payload, spilling the complete JSON when it is too large.
fn bounded_code_data(data: Value, scope_id: &str, run_id: &str) -> Value {
    let text = data.to_string();
    let full = text.chars().count();
    if full <= MODEL_VISIBLE_CHARS {
        return data;
    }
    let spill_path =
        fnscope_agent::spill::write_file(scope_id, &format!("code-{run_id}.json"), &text)
            .ok()
            .map(|path| path.to_string_lossy().into_owned());
    let calls_total = data
        .get("calls")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let calls: Vec<Value> = data
        .get("calls")
        .and_then(Value::as_array)
        .map(|calls| compact_calls(calls, 40))
        .unwrap_or_default();
    let mut compact = json!({
        "truncated": true,
        "fullChars": full,
        "resultPreview": data.get("result").map(|value| truncate_chars(&value.to_string(), 6_000)),
        "error": data.get("error").cloned(),
        "errorKind": data.get("errorKind").cloned(),
        "calls": calls,
        "callsTotal": calls_total,
        "elapsedMs": data.get("elapsedMs").cloned(),
        "stdoutTail": data.get("stdout").and_then(Value::as_str).map(|text| tail_chars(text, 1_500)),
        "stderrTail": data.get("stderr").and_then(Value::as_str).map(|text| tail_chars(text, 1_500)),
        "rescanned": data.get("rescanned").cloned(),
        "spillPath": spill_path,
    });
    compact["hint"] =
        json!("Full code result saved to spillPath; read it with workspace.read_file if needed.");
    compact
}

/// Keeps the newest calls plus every failure outside that tail.
///
/// The failing tail is what the next step needs, so a first-N cut is wrong; an
/// old failure is also kept because it explains an id the script still holds.
fn compact_calls(calls: &[Value], keep: usize) -> Vec<Value> {
    if calls.len() <= keep {
        return calls.to_vec();
    }
    let tail_start = calls.len() - keep;
    let mut kept: Vec<Value> = calls[..tail_start]
        .iter()
        .filter(|call| call.get("ok").and_then(Value::as_bool) == Some(false))
        .cloned()
        .collect();
    kept.extend(calls[tail_start..].iter().cloned());
    kept
}

/// Typed kind for a host-stopped script, so the outer observation is readable.
fn stop_kind(reason: &str) -> &'static str {
    if reason.starts_with("code_limit") {
        "code_limit"
    } else if reason.starts_with("cancelled") {
        "cancelled"
    } else if reason.starts_with("timed out") {
        "code_limit"
    } else {
        "code"
    }
}

/// Keeps the head of a string and marks exactly how much was omitted.
fn truncate_chars(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let marker = format!("\n[... {} chars omitted ...]", count - limit);
    if marker.chars().count() >= limit {
        // A cap smaller than its own marker keeps the cap, not the marker.
        return text.chars().take(limit).collect();
    }
    let keep = limit - marker.chars().count();
    let mut out: String = text.chars().take(keep).collect();
    out.push_str(&marker);
    out
}

/// Keeps the end of a string, where process errors usually are.
fn tail_chars(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let marker = format!("[... {} chars omitted ...]\n", count - limit);
    if marker.chars().count() >= limit {
        return text.chars().skip(count - limit).collect();
    }
    let keep = limit - marker.chars().count();
    let tail: String = text.chars().skip(count - keep).collect();
    format!("{marker}{tail}")
}

/// Collapses whitespace so one summary stays one line.
fn one_line(text: &str, limit: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&joined, limit)
}

/// Cap one script payload, spilling the complete JSON when it exceeds 4MB.
fn cap_script_payload(payload: &mut Value, scope_id: &str, run_id: &str) {
    let text = payload.to_string();
    if text.len() <= MAX_SCRIPT_RESULT_BYTES {
        return;
    }
    let spill_path =
        fnscope_agent::spill::write_file(scope_id, &format!("code-{run_id}-result.json"), &text)
            .ok()
            .map(|path| path.to_string_lossy().into_owned());
    let marker = json!({
        "truncated": true,
        "fullBytes": text.len(),
        "preview": truncate_chars(&text, 4_000),
        "spillPath": spill_path,
        "hint": "The script result exceeded 4MB; the complete JSON is at spillPath.",
    });
    let ok = payload.get("ok").and_then(Value::as_bool) == Some(true);
    *payload = if ok {
        json!({ "ok": true, "result": marker })
    } else {
        json!({
            "ok": false,
            "error": {
                "kind": "code_limit",
                "message": "the script error payload exceeded 4MB",
                "data": marker,
            },
        })
    };
}

/// Bounded tail buffer: keeps the newest characters and remembers the cut.
struct Tail {
    /// Retained suffix.
    text: String,
    /// Maximum retained characters.
    limit: usize,
    /// True once anything was dropped, so the marker is honest.
    truncated: bool,
}

impl Tail {
    /// Empty tail with a hard character limit.
    fn new(limit: usize) -> Self {
        Self {
            text: String::new(),
            limit,
            truncated: false,
        }
    }

    /// Appends one line, dropping the oldest characters beyond the limit.
    fn push_line(&mut self, line: &str) {
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        self.text.push_str(line);
        let count = self.text.chars().count();
        if count > self.limit {
            self.text = self.text.chars().skip(count - self.limit).collect();
            self.truncated = true;
        }
    }

    /// Current suffix with a marker when anything was dropped.
    fn text(&self) -> String {
        if self.truncated {
            format!("[... output truncated ...]\n{}", self.text)
        } else {
            self.text.clone()
        }
    }
}

/// One completed (or abandoned) script attempt.
struct ScriptOutcome {
    /// Parsed result payload, when the wrapper reached it.
    result: Option<Value>,
    /// Why the host stopped the script, when it did.
    stop_reason: Option<String>,
    /// Compact call log.
    calls: Vec<Value>,
    /// True when a file mutation needs one final rescan.
    needs_rescan: bool,
    /// Captured output tail.
    stdout: String,
    /// Runtime exit code: 0 for a reported result, 1 for a stopped run, null
    /// when no runtime ever started.
    exit_code: Option<i32>,
    /// Wall time of the attempt.
    elapsed_ms: u64,
}

/// Script clock that stops while a human permission prompt is open.
struct RunClock {
    /// When the script attempt started.
    started: Instant,
    /// Maximum unpaused runtime.
    limit: Duration,
    /// Total time spent paused so far.
    paused: Duration,
    /// Start of the current pause, when one is open.
    paused_at: Option<Instant>,
}

impl RunClock {
    /// Starts a clock with one runtime limit.
    fn new(limit: Duration) -> Self {
        Self {
            started: Instant::now(),
            limit,
            paused: Duration::ZERO,
            paused_at: None,
        }
    }

    /// Unpaused runtime so far.
    fn elapsed(&self) -> Duration {
        let open_pause = self.paused_at.map(|at| at.elapsed()).unwrap_or_default();
        self.started
            .elapsed()
            .saturating_sub(self.paused + open_pause)
    }

    /// True when the runtime limit is spent.
    fn expired(&self) -> bool {
        self.elapsed() >= self.limit
    }

    /// Stops counting while the host waits for a human.
    fn pause(&mut self) {
        if self.paused_at.is_none() {
            self.paused_at = Some(Instant::now());
        }
    }

    /// Resumes counting and folds the pause into the total.
    fn resume(&mut self) {
        if let Some(at) = self.paused_at.take() {
            self.paused += at.elapsed();
        }
    }
}

/// Locks the script clock, keeping a panicked permission thread from wedging us.
fn lock_clock(clock: &Arc<Mutex<RunClock>>) -> MutexGuard<'_, RunClock> {
    clock
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Locks the host state; a panic in one callback must not poison the whole run.
fn lock_host(host: &Arc<Mutex<CodeRunHost>>) -> MutexGuard<'_, CodeRunHost> {
    host.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Process-unique, filesystem-safe run id used by spill paths and call ids.
fn unique_run_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{}-{nanos:x}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Outcome of one embedded-runtime attempt.
struct QuickJsRun {
    /// Parsed result payload.
    result: Option<Value>,
    /// Human-readable stop reason.
    stop_reason: Option<String>,
    /// Runtime exit code (0/1) or null when the runtime never started.
    exit_code: Option<i32>,
}

impl QuickJsRun {
    /// The runtime could not even be created.
    fn startup_failure(message: String) -> Self {
        Self {
            result: None,
            stop_reason: Some(message),
            exit_code: None,
        }
    }

    /// The runtime ran but produced no result.
    fn failure(message: String) -> Self {
        Self {
            result: None,
            stop_reason: Some(message),
            exit_code: Some(1),
        }
    }

    /// The wrapper produced one JSON payload.
    fn finished(payload: Value) -> Self {
        Self {
            result: Some(payload),
            stop_reason: None,
            exit_code: Some(0),
        }
    }
}

/// Runs the whole QuickJS lifetime on the calling worker thread.
///
/// The runtime and its context are created and dropped here, never on the
/// Tokio runtime thread that owns the request.
fn run_quickjs(
    host: Arc<Mutex<CodeRunHost>>,
    code: &str,
    clock: Arc<Mutex<RunClock>>,
    interrupt: Arc<AtomicU8>,
    cancel: CancelToken,
    limit: Duration,
) -> QuickJsRun {
    let runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            return QuickJsRun::startup_failure(format!("cannot start the code runtime: {error}"))
        }
    };
    runtime.set_memory_limit(CODE_MEMORY_LIMIT_BYTES);
    runtime.set_max_stack_size(CODE_STACK_LIMIT_BYTES);
    {
        let clock = Arc::clone(&clock);
        let reason = Arc::clone(&interrupt);
        runtime.set_interrupt_handler(Some(Box::new(move || {
            if cancel.is_cancelled() {
                let _ = reason.compare_exchange(
                    INTERRUPT_NONE,
                    INTERRUPT_CANCEL,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                );
                return true;
            }
            if lock_clock(&clock).expired() {
                let _ = reason.compare_exchange(
                    INTERRUPT_NONE,
                    INTERRUPT_TIMEOUT,
                    Ordering::SeqCst,
                    Ordering::SeqCst,
                );
                return true;
            }
            false
        })));
    }
    let context = match Context::full(&runtime) {
        Ok(context) => context,
        Err(error) => {
            return QuickJsRun::startup_failure(format!("cannot create the code context: {error}"))
        }
    };
    let runtime_ptr = context.get_runtime_ptr();
    let outcome =
        context.with(|ctx| run_script_in_context(&ctx, runtime_ptr, host, code, &interrupt, limit));
    // Explicit drops keep the engine teardown on this thread, before the join.
    drop(context);
    drop(runtime);
    outcome
}

/// Evaluates the prelude and wrapper, pumps the job queue and reads the result.
fn run_script_in_context(
    ctx: &Ctx<'_>,
    runtime: *mut rquickjs_sys::JSRuntime,
    host: Arc<Mutex<CodeRunHost>>,
    code: &str,
    interrupt: &Arc<AtomicU8>,
    limit: Duration,
) -> QuickJsRun {
    if let Err(error) = install_bridge(ctx, Arc::clone(&host)) {
        return QuickJsRun::failure(format!("cannot install the fnscope bridge: {error}"));
    }
    if let Err(error) = ctx.eval::<(), _>(SDK_SOURCE) {
        return eval_failure(ctx, &error, interrupt, limit);
    }
    if let Err(error) = ctx.eval::<(), _>(wrapper_script(code)) {
        return eval_failure(ctx, &error, interrupt, limit);
    }
    if let Err(message) = pump_jobs(ctx, runtime, &host, interrupt) {
        return QuickJsRun::failure(message);
    }
    if let Some(reason) = interrupted(interrupt, limit) {
        return QuickJsRun::failure(reason);
    }
    let stopped = {
        let host = lock_host(&host);
        host.stop.clone()
    };
    if let Some(reason) = stopped {
        return QuickJsRun::failure(reason);
    }
    read_result(ctx)
}

/// Installs the only two host capabilities: the tool bridge and the log sink.
fn install_bridge(ctx: &Ctx<'_>, host: Arc<Mutex<CodeRunHost>>) -> rquickjs::Result<()> {
    let globals = ctx.globals();
    let call_host = Arc::clone(&host);
    let call = Function::new(ctx.clone(), move |name: String, args: String| -> String {
        let arguments = match serde_json::from_str::<Value>(&args) {
            Ok(value) => value,
            Err(error) => {
                return bridge_failure("execution", format!("invalid fnscope arguments: {error}"))
            }
        };
        let mut host = lock_host(&call_host);
        match host.handle(&name, arguments) {
            Ok(response) => response.to_string(),
            Err(reason) => {
                // A host-side hard stop is sticky: the final outcome reports it
                // even if the script catches the rejection and keeps running.
                let kind = stop_kind(&reason);
                host.stop = Some(reason.clone());
                bridge_failure(kind, reason)
            }
        }
    })?;
    globals.set("__fnscope_call", call)?;
    let log_host = Arc::clone(&host);
    let log = Function::new(ctx.clone(), move |text: String| {
        let mut host = lock_host(&log_host);
        host.stdout.push_line(&truncate_chars(&text, MAX_LOG_CHARS));
    })?;
    globals.set("__fnscope_log", log)?;
    Ok(())
}

/// Error JSON returned by the bridge when a call cannot proceed.
fn bridge_failure(kind: &str, message: String) -> String {
    json!({ "ok": false, "error": { "kind": kind, "message": message } }).to_string()
}

/// Runs queued promise jobs one at a time, so the pump can stop on the result,
/// on the interrupt reason or on a hard host stop instead of draining forever.
fn pump_jobs(
    ctx: &Ctx<'_>,
    runtime: *mut rquickjs_sys::JSRuntime,
    host: &Arc<Mutex<CodeRunHost>>,
    interrupt: &Arc<AtomicU8>,
) -> Result<(), String> {
    loop {
        if interrupt.load(Ordering::SeqCst) != INTERRUPT_NONE {
            return Ok(());
        }
        let stopped = {
            let host = lock_host(host);
            host.stop.is_some()
        };
        if stopped {
            return Ok(());
        }
        if result_ready(ctx) {
            return Ok(());
        }
        let mut raw = ctx.as_raw().as_ptr();
        // SAFETY: `runtime` and `raw` belong to the live runtime/context that
        // own this call on this thread; one queued job neither frees them nor
        // moves them across threads.
        let status = unsafe { rquickjs_sys::JS_ExecutePendingJob(runtime, &mut raw) };
        if status == 0 {
            return Ok(());
        }
        if status < 0 {
            if interrupt.load(Ordering::SeqCst) != INTERRUPT_NONE {
                return Ok(());
            }
            return Err(format!("uncaught: {}", js_error_text(&ctx.catch())));
        }
    }
}

/// True once the wrapper stored its JSON result.
fn result_ready(ctx: &Ctx<'_>) -> bool {
    ctx.globals()
        .get::<_, JsValue>("__fnscopeResultText")
        .map(|value| !value.is_undefined() && !value.is_null())
        .unwrap_or(false)
}

/// Reads the wrapper's stored JSON text and parses it into the host payload.
fn read_result(ctx: &Ctx<'_>) -> QuickJsRun {
    let value: JsValue = match ctx.globals().get("__fnscopeResultText") {
        Ok(value) => value,
        Err(error) => {
            return QuickJsRun::failure(format!("cannot read the script result: {error}"))
        }
    };
    if value.is_undefined() || value.is_null() {
        return QuickJsRun::failure("the script ended without a result".to_owned());
    }
    let Some(text) = value.as_string().and_then(|text| text.to_string().ok()) else {
        return QuickJsRun::failure("the script result is not readable".to_owned());
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(payload) => QuickJsRun::finished(payload),
        Err(error) => QuickJsRun::failure(format!("the script result is not valid JSON: {error}")),
    }
}

/// Maps an eval error to a clean stop reason, preferring the interrupt reason.
fn eval_failure(
    ctx: &Ctx<'_>,
    error: &rquickjs::Error,
    interrupt: &Arc<AtomicU8>,
    limit: Duration,
) -> QuickJsRun {
    if let Some(reason) = interrupted(interrupt, limit) {
        return QuickJsRun::failure(reason);
    }
    let detail = if error.is_exception() {
        js_error_text(&ctx.catch())
    } else {
        error.to_string()
    };
    QuickJsRun::failure(format!("uncaught: {detail}"))
}

/// The stop reason recorded by the interrupt handler, if any.
fn interrupted(reason: &Arc<AtomicU8>, limit: Duration) -> Option<String> {
    match reason.load(Ordering::SeqCst) {
        INTERRUPT_TIMEOUT => Some(timeout_message(limit)),
        INTERRUPT_CANCEL => Some("cancelled".to_owned()),
        _ => None,
    }
}

/// Human-readable clock message that stays honest below one second.
fn timeout_message(limit: Duration) -> String {
    if limit.as_secs() >= 1 {
        format!("timed out after {}s", limit.as_secs())
    } else {
        format!("timed out after {}ms", limit.as_millis())
    }
}

/// Best-effort text for one thrown JavaScript value.
fn js_error_text(value: &JsValue<'_>) -> String {
    if let Some(object) = value.as_object() {
        let name: Option<String> = object.get::<_, String>("name").ok();
        let message: Option<String> = object.get::<_, String>("message").ok();
        let text = match (name, message) {
            (Some(name), Some(message)) => format!("{name}: {message}"),
            (None, Some(message)) => message,
            (Some(name), None) => name,
            (None, None) => String::new(),
        };
        if !text.is_empty() {
            return text;
        }
    }
    if let Some(text) = value.as_string().and_then(|text| text.to_string().ok()) {
        return text;
    }
    "the script threw a non-error value".to_owned()
}

/// Extracts a readable message from a worker-thread panic payload.
fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        return (*message).to_owned();
    }
    if let Some(message) = payload.downcast_ref::<String>() {
        return message.clone();
    }
    "unknown panic".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::ui_bridge::{MockBridge, MockResponse, UiBridgeTransport};

    /// Lock for tests that depend on the global SSE attachment state.
    fn sse_lock() -> MutexGuard<'static, ()> {
        crate::agent::stream::test_sse_lock()
    }

    #[test]
    fn the_advertised_spec_is_one_tiny_javascript_tool() {
        let harness = CodeHarness::build("build", "full");
        let spec = harness.tool.spec();
        assert_eq!(spec.name, "code.run");
        assert_eq!(spec.parameters["required"], json!(["code"]));
        assert_eq!(spec.parameters["properties"]["code"]["type"], "string");
        assert_eq!(
            spec.parameters["properties"]["language"]["enum"],
            json!(["javascript"])
        );
        assert_eq!(spec.parameters["additionalProperties"], false);
        assert!(!spec.description.is_empty(), "the description is generated");
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn arguments_are_validated_before_any_script_runs() {
        assert_eq!(
            parse_code_args(&json!({ "code": "return 1" }))
                .expect("valid")
                .language,
            "javascript"
        );
        assert_eq!(
            parse_code_args(&json!({ "code": "return 1", "language": "javascript" }))
                .expect("valid")
                .language,
            "javascript"
        );
        for (args, expected) in [
            (json!({}), "code"),
            (json!({ "code": "   " }), "empty"),
            (json!({ "code": 3 }), "code"),
            (
                json!({ "code": "x", "language": "typescript" }),
                "javascript",
            ),
            (json!({ "code": "x", "language": "python" }), "javascript"),
            (json!({ "code": "x", "extra": true }), "extra"),
            (json!({ "code": "x".repeat(MAX_CODE_CHARS + 1) }), "limit"),
        ] {
            let error = parse_code_args(&args).expect_err("must reject");
            assert!(error.contains(expected), "{error} should name {expected}");
        }
    }

    #[test]
    fn bridge_payloads_carry_typed_errors() {
        let ok = response_payload(true, json!({ "value": 1 }), None);
        assert_eq!(ok, json!({ "ok": true, "data": { "value": 1 } }));
        let error = tool_error(
            "permission",
            "permission denied: terminal.run".to_owned(),
            "terminal.run",
            "permission denied",
            Some("try a read-only tool"),
            Value::Null,
        );
        let failed = response_payload(false, Value::Null, Some(error));
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["error"]["kind"], "permission");
        assert_eq!(failed["error"]["tool"], "terminal.run");
        assert_eq!(failed["error"]["hint"], "try a read-only tool");
        let bridge: Value =
            serde_json::from_str(&bridge_failure("code_limit", "too many".to_owned()))
                .expect("json");
        assert_eq!(bridge["ok"], false);
        assert_eq!(bridge["error"]["kind"], "code_limit");
    }

    #[test]
    fn describe_stays_compact_even_for_a_huge_nested_schema() {
        let mut spec = ToolSpec::object(
            "blueprint.upsertSchema",
            "Create or update a schema.",
            &[("schema", "object", true)],
        );
        let huge = "x".repeat(10_000);
        spec.parameters["properties"]["schema"]["properties"] = json!({
            "name": { "type": "string" },
            "notes": { "type": "string", "description": huge },
            "relations": { "type": "array", "items": { "type": "object" } },
        });
        let described = describe_spec(&spec);
        assert_eq!(described["name"], "blueprint.upsertSchema");
        assert_eq!(described["required"], json!(["schema"]));
        assert_eq!(
            described["properties"]["schema"]["fields"],
            json!(["name", "notes", "relations"])
        );
        assert!(
            described.get("schema").is_none(),
            "huge schema is not inlined"
        );
        let small = describe_spec(&ToolSpec::object(
            "echo",
            "Echo",
            &[("text", "string", true)],
        ));
        assert_eq!(small["schema"]["properties"]["text"]["type"], "string");
    }

    #[test]
    fn the_entry_gate_opens_only_code_run_and_keeps_plan_denies() {
        let mut inner = ServerPermission::new("s2", "plan");
        let gate = CodeEntryGate::new(&mut inner);
        assert_eq!(
            gate.check(&ToolCall {
                id: "code-1".to_owned(),
                name: "code.run".to_owned(),
                args: json!({ "code": "return 1" }),
            }),
            Effect::Allow
        );
        assert_eq!(
            gate.check(&ToolCall {
                id: "write-1".to_owned(),
                name: "workspace.write_file".to_owned(),
                args: json!({ "path": "src/a.ts", "content": "x" }),
            }),
            Effect::Deny
        );
    }

    #[test]
    fn mutation_classification_skips_db_only_tools_and_drives_final_rescan() {
        assert!(is_fs_mutation("workspace.write_file", &json!({})));
        assert!(is_fs_mutation(
            "terminal.run",
            &json!({ "command": "echo x" })
        ));
        assert!(is_fs_mutation(
            "workspace.generateCode",
            &json!({ "dryRun": false })
        ));
        assert!(!is_fs_mutation(
            "workspace.generateCode",
            &json!({ "dryRun": true })
        ));
        for db_only in [
            "blueprint.upsertSchema",
            "blueprint.upsertDraft",
            "plan.upsert",
            "goal.proposeEdit",
            "workspace.read_file",
        ] {
            assert!(!is_fs_mutation(db_only, &json!({})), "{db_only}");
        }
        // One final coordinator rescan follows every successful fs mutation,
        // even when the tool already rescanned internally.
        assert!(requires_final_rescan(
            true,
            "workspace.write_file",
            &json!({})
        ));
        assert!(!requires_final_rescan(
            false,
            "workspace.write_file",
            &json!({})
        ));
        assert!(!requires_final_rescan(
            true,
            "blueprint.upsertSchema",
            &json!({})
        ));
    }

    #[test]
    fn wrapper_embeds_code_inside_one_async_arrow() {
        let code = "const t = `x ${1}`;\nreturn { t };";
        let wrapper = wrapper_script(code);
        assert!(wrapper.contains(code), "the code is the script body");
        assert!(wrapper.contains("await (async () =>"));
        assert!(wrapper.contains("__fnscopeResultText"));
        assert!(wrapper.contains("__fnscopeCreateSdk"));
        assert!(wrapper.contains("__fnscopeStringify"));
    }

    #[test]
    fn the_sdk_is_proxy_based_and_exposes_no_host_globals() {
        assert!(SDK_SOURCE.contains("__fnscopeCreateSdk"));
        assert!(SDK_SOURCE.contains("new Proxy"));
        assert!(SDK_SOURCE.contains("__fnscope_call"));
        assert!(SDK_SOURCE.contains("FnscopeError"));
        for forbidden in [
            "process",
            "require",
            "Buffer",
            "stdin",
            "stdout",
            "fetch",
            "WebSocket",
            "EventSource",
            "node:",
            "child_process",
            "import",
            "export",
        ] {
            assert!(
                !SDK_SOURCE.contains(forbidden),
                "the SDK must not mention `{forbidden}`"
            );
        }
    }

    #[test]
    fn tails_keep_the_end_and_mark_the_omission() {
        let mut tail = Tail::new(20);
        for line in ["first line", "second line", "third line"] {
            tail.push_line(line);
        }
        let text = tail.text();
        assert!(text.contains("third line"), "{text}");
        assert!(text.contains("truncated"), "{text}");
        assert!(text.chars().count() <= 60, "{text}");
        let clipped = tail_chars(&"a".repeat(100), 60);
        assert!(clipped.ends_with("aaa"));
        assert!(clipped.contains("omitted"));
        assert!(clipped.chars().count() <= 60);
        let head = truncate_chars(&"b".repeat(100), 60);
        assert!(head.starts_with("bbb"));
        assert!(head.contains("omitted"));
        assert!(head.chars().count() <= 60);
        // A cap smaller than the marker still caps.
        assert_eq!(tail_chars("0123456789", 3), "789");
        assert_eq!(truncate_chars("0123456789", 3), "012");
    }

    #[test]
    fn the_compact_call_log_keeps_the_newest_tail_and_every_failure() {
        let call = |index: usize, ok: bool| json!({ "index": index, "ok": ok });
        let calls: Vec<Value> = (0..100).map(|index| call(index, index != 3)).collect();
        let kept = compact_calls(&calls, 10);
        // One old failure plus the newest ten entries.
        assert_eq!(kept.len(), 11);
        assert_eq!(kept[0]["index"], json!(3));
        assert_eq!(kept[1]["index"], json!(90));
        assert_eq!(kept[10]["index"], json!(99));
        // A short log is returned unchanged.
        assert_eq!(compact_calls(&calls[..5], 10).len(), 5);
    }

    #[test]
    fn sandbox_exposes_no_host_globals() {
        let harness = CodeHarness::build("build", "full");
        let result = harness.run(
            "return {
               process: typeof process,
               fetch: typeof fetch,
               WebSocket: typeof WebSocket,
               EventSource: typeof EventSource,
               require: typeof require,
               Buffer: typeof Buffer,
             };",
        );
        assert!(result.ok, "{}", result.summary);
        for name in [
            "process",
            "fetch",
            "WebSocket",
            "EventSource",
            "require",
            "Buffer",
        ] {
            assert_eq!(
                result.data["result"][name], "undefined",
                "{name} must not exist"
            );
        }
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn node_module_imports_are_rejected() {
        let harness = CodeHarness::build("build", "full");
        // eval keeps a script-lane syntax error catchable, so both a missing
        // loader and a parser refusal prove the module never loads.
        let result = harness.run(
            "const out = {};
             for (const name of ['node:http', 'node:fs']) {
               try {
                 await eval(\"import('\" + name + \"')\");
                 out[name] = 'loaded';
               } catch (error) {
                 out[name] = 'rejected';
               }
             }
             return out;",
        );
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["result"]["node:http"], "rejected");
        assert_eq!(result.data["result"]["node:fs"], "rejected");
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn a_script_lists_describes_and_calls_tools_end_to_end() {
        let harness = CodeHarness::build("build", "full");
        let result = harness.run(
            "const listed = await fnscope.list();
             const indexed = await fnscope.index;
             const shape = await fnscope.describe('blueprint.listSchemas');
             const observation = await fnscope.workspace.list_dir({ path: '.' });
             return {
               isArray: Array.isArray(listed),
               indexedIsArray: Array.isArray(indexed),
               first: listed[0],
               shapeName: shape.name,
               entries: observation.entries,
             };",
        );
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["result"]["isArray"], true);
        assert_eq!(result.data["result"]["indexedIsArray"], true);
        assert!(
            result.data["result"]["first"]["name"].as_str().is_some(),
            "{}",
            result.data
        );
        assert!(
            result.data["result"]["first"]["mutating"].is_boolean(),
            "{}",
            result.data
        );
        assert!(result.data["result"]["first"]["summary"].is_string());
        assert_eq!(result.data["result"]["shapeName"], "blueprint.listSchemas");
        let entries = result.data["result"]["entries"]
            .as_array()
            .expect("entries");
        assert!(
            entries.iter().any(|entry| entry
                .as_str()
                .is_some_and(|name| name.trim_end_matches('/') == "src")),
            "{entries:?}"
        );
        let calls = result.data["calls"].as_array().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["tool"], "workspace.list_dir");
        assert_eq!(calls[0]["ok"], true);
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn plan_mode_lists_only_read_only_tools_and_denies_mutation() {
        let harness = CodeHarness::build("plan", "full");
        let result = harness.run(
            "const listed = await fnscope.list();
             const allReadOnly = listed.every((tool) => tool.mutating === false);
             let denied = null;
             try {
               await fnscope.workspace.write_file({ path: 'src/plan.ts', content: 'x' });
             } catch (error) {
               denied = {
                 kind: error.kind,
                 name: error.name,
                 fnscope: error.__fnscope === true,
               };
             }
             return { allReadOnly, count: listed.length, denied };",
        );
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["result"]["allReadOnly"], true);
        assert!(
            result.data["result"]["count"].as_u64().unwrap_or(0) > 0,
            "{}",
            result.data
        );
        assert_eq!(result.data["result"]["denied"]["kind"], "permission");
        assert_eq!(result.data["result"]["denied"]["name"], "FnscopeError");
        assert_eq!(result.data["result"]["denied"]["fnscope"], true);
        assert!(!harness.root.join("src/plan.ts").exists());
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn code_mode_list_marks_arg_dependent_tools_conservatively_and_plan_filters_them() {
        let build = CodeHarness::build("build", "full");
        let listed = build.run(
            "const listed = await fnscope.list();
             const markers = {};
             for (const tool of listed) markers[tool.name] = tool.mutating;
             return markers;",
        );
        assert!(listed.ok, "{}", listed.summary);
        for name in [
            "workspace.invokeFn",
            "workspace.generateCode",
            "workspace.scanProject",
            "workspace.write_file",
        ] {
            assert_eq!(listed.data["result"][name], true, "{name}: {}", listed.data);
        }
        for name in [
            "workspace.read_file",
            "workspace.list_dir",
            "blueprint.listSchemas",
        ] {
            assert_eq!(
                listed.data["result"][name], false,
                "{name}: {}",
                listed.data
            );
        }

        let plan = CodeHarness::build("plan", "full");
        let plan_listed = plan.run(
            "const listed = await fnscope.list();
             return listed.map((tool) => tool.name);",
        );
        assert!(plan_listed.ok, "{}", plan_listed.summary);
        let names: Vec<&str> = plan_listed.data["result"]
            .as_array()
            .expect("names")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        for hidden in [
            "workspace.invokeFn",
            "workspace.generateCode",
            "workspace.scanProject",
            "workspace.write_file",
        ] {
            assert!(
                !names.contains(&hidden),
                "plan listing must hide statically mutating {hidden}: {names:?}"
            );
        }
        assert!(names.contains(&"workspace.read_file"), "{names:?}");
        let _ = std::fs::remove_dir_all(build.root);
        let _ = std::fs::remove_dir_all(plan.root);
    }

    #[test]
    fn allowlist_filters_the_index_listing_and_denies_other_tools() {
        let harness = CodeHarness::build_with_policy(
            "build",
            "full",
            &["workspace.read_file", "blueprint.listSchemas"],
            false,
        );
        std::fs::write(harness.root.join("src/greet.ts"), "export const a = 1;\n").expect("seed");
        let description = harness.tool.spec().description;
        assert!(
            description.contains("fnscope.workspace.read_file("),
            "{description}"
        );
        assert!(
            !description.contains("fnscope.workspace.write_file("),
            "allowlist exclusion must hide write_file from the signature index"
        );
        assert!(!description.contains("fnscope.blueprint.upsertSchema("));
        let result = harness.run(
            "const listed = await fnscope.list();
             const names = listed.map((tool) => tool.name);
             let readWorked = false;
             try { await fnscope.workspace.read_file({ path: 'src/greet.ts' }); readWorked = true; }
             catch (error) { readWorked = error.kind; }
             let denied = null;
             try { await fnscope.workspace.write_file({ path: 'src/blocked.ts', content: 'x' }); }
             catch (error) { denied = { kind: error.kind, tool: error.tool, message: error.message }; }
             let described = null;
             try { await fnscope.describe('workspace.write_file'); }
             catch (error) { described = error.kind; }
             const allowedShape = await fnscope.describe('workspace.read_file');
             return { names, readWorked, denied, described, allowedShape: allowedShape.name };",
        );
        assert!(result.ok, "{}: {}", result.summary, result.data);
        let outcome = &result.data["result"];
        assert_eq!(
            outcome["names"],
            json!(["blueprint.listSchemas", "workspace.read_file"])
        );
        assert_eq!(outcome["readWorked"], true);
        assert_eq!(outcome["denied"]["kind"], "permission");
        assert_eq!(outcome["denied"]["tool"], "workspace.write_file");
        assert!(outcome["denied"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("permission denied"));
        assert_eq!(outcome["described"], "not_found");
        assert_eq!(outcome["allowedShape"], "workspace.read_file");
        assert!(!harness.root.join("src/blocked.ts").exists());
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn read_only_blocks_mutations_and_native_shells_under_full_access() {
        let harness = CodeHarness::build_with_policy("build", "full", &[], true);
        let result = harness.run(
            "let readWorked = false;
             let listed = await fnscope.workspace.list_dir({ path: '.' });
             const readOk = Array.isArray(listed.entries);
             let denied = [];
             for (const [tool, args] of [
               ['workspace.write_file', { path: 'src/blocked.ts', content: 'x' }],
               ['terminal.run', { command: 'echo should-not-run' }],
               ['bash', { command: 'echo should-not-run' }],
               ['edit', { path: 'src/greet.ts' }],
             ]) {
               try { await fnscope.call(tool, args); denied.push('ran'); }
               catch (error) { denied.push(error.kind + ':' + error.tool); }
             }
             return { readOk, denied };",
        );
        assert!(result.ok, "{}: {}", result.summary, result.data);
        let outcome = &result.data["result"];
        assert_eq!(outcome["readOk"], true);
        assert_eq!(
            outcome["denied"],
            json!([
                "permission:workspace.write_file",
                "permission:terminal.run",
                "permission:bash",
                "permission:edit"
            ])
        );
        assert!(!harness.root.join("src/blocked.ts").exists());
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn limited_access_without_a_live_ui_fails_closed_as_permission_unavailable() {
        let _sse = sse_lock();
        let harness = CodeHarness::build("build", "limited");
        let result = harness.run(
            "try { await fnscope.terminal.run({ command: 'echo should-not-run' }); return { ran: true }; }
             catch (error) { return { kind: error.kind, message: error.message }; }",
        );
        assert!(result.ok, "{}", result.summary);
        assert_eq!(
            result.data["result"]["kind"], "permission_unavailable",
            "{}",
            result.data
        );
        assert_eq!(result.data["calls"][0]["error"], "permission_unavailable");
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn headless_code_mode_fails_closed_even_beside_a_live_ui() {
        let _sse = sse_lock();
        let mut harness = CodeHarness::build("build", "limited");
        let _client = stream::attach_sse_client(&harness.session_id);
        harness.tool.context.headless = true;
        let result = harness.run(
            "try { await fnscope.terminal.run({ command: 'echo should-not-run' }); return { ran: true }; }
             catch (error) { return { kind: error.kind }; }",
        );
        assert!(result.ok, "{}", result.summary);
        assert_eq!(
            result.data["result"]["kind"], "permission_unavailable",
            "{}",
            result.data
        );
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn limited_access_with_a_live_ui_waits_for_once_and_executes_exactly_once() {
        let _sse = sse_lock();
        let harness = CodeHarness::build("build", "limited");
        let _client = stream::attach_sse_client(&harness.session_id);
        // The prompt delay is deliberately longer than the script clock: a
        // paused clock is the only way this run can finish successfully.
        let tool = harness.tool.with_timeout(Duration::from_millis(400));
        let responder = answer_permission(
            Arc::clone(&harness.store),
            harness.session_id.clone(),
            harness.scope_id.clone(),
            Duration::from_millis(800),
            PermissionReply::Once,
        );
        let result = run_code(
            &tool,
            "await fnscope.workspace.write_file({ path: 'src/once.ts', content: 'x' });
             return 'ok';",
        );
        assert!(
            responder.join().unwrap_or(false),
            "the permission prompt was answered"
        );
        assert!(result.ok, "{}", result.summary);
        assert!(harness.root.join("src/once.ts").exists());
        assert_eq!(result.data["calls"].as_array().map(Vec::len), Some(1));
        let events = harness
            .store
            .list_agent_events(&harness.session_id, &harness.scope_id, 0)
            .expect("events");
        let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
        assert!(kinds.contains(&"PermissionAsked"), "{kinds:?}");
        assert!(kinds.contains(&"PermissionReplied"), "{kinds:?}");
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn a_permission_reject_returns_a_catchable_permission_error() {
        let _sse = sse_lock();
        let harness = CodeHarness::build("build", "limited");
        let _client = stream::attach_sse_client(&harness.session_id);
        let tool = harness.tool.with_timeout(Duration::from_millis(400));
        let responder = answer_permission(
            Arc::clone(&harness.store),
            harness.session_id.clone(),
            harness.scope_id.clone(),
            Duration::from_millis(200),
            PermissionReply::Reject(Some("not now".to_owned())),
        );
        let result = run_code(
            &tool,
            "try {
               await fnscope.workspace.write_file({ path: 'src/reject.ts', content: 'x' });
               return { ran: true };
             } catch (error) {
               return { kind: error.kind, message: error.message };
             }",
        );
        assert!(responder.join().unwrap_or(false));
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["result"]["kind"], "permission");
        assert!(
            result.data["result"]["message"]
                .as_str()
                .unwrap_or("")
                .contains("not now"),
            "{}",
            result.data
        );
        assert_eq!(result.data["calls"][0]["ok"], false);
        assert!(!harness.root.join("src/reject.ts").exists());
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn an_infinite_loop_is_interrupted_by_cancel() {
        let harness = CodeHarness::build("build", "full");
        let tool = harness.tool.with_timeout(Duration::from_secs(5));
        let cancel = tool.cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            cancel.cancel();
        });
        let result = run_code(&tool, "while (true) {}");
        canceller.join().expect("canceller");
        assert!(!result.ok);
        assert_eq!(result.data["errorKind"], "cancelled", "{}", result.data);
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn an_infinite_loop_is_interrupted_by_the_script_clock() {
        let harness = CodeHarness::build("build", "full");
        let tool = harness.tool.with_timeout(Duration::from_millis(150));
        let started = Instant::now();
        let result = run_code(&tool, "while (true) {}");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!result.ok);
        assert_eq!(result.data["errorKind"], "code_limit", "{}", result.data);
        assert!(result.summary.contains("timed out"), "{}", result.summary);
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn a_memory_bomb_fails_cleanly() {
        let harness = CodeHarness::build("build", "full");
        let tool = harness.tool.with_timeout(Duration::from_secs(5));
        let result = run_code(
            &tool,
            "const held = []; while (true) { held.push(new Uint8Array(1024 * 1024)); }",
        );
        assert!(!result.ok, "{}", result.summary);
        assert!(result.data.get("error").is_some(), "{}", result.data);
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn more_than_the_nested_call_limit_fails() {
        let harness = CodeHarness::build("build", "full");
        let result = harness.run(
            "for (let index = 0; index < 130; index += 1) {
               try { await fnscope.list(); } catch (error) {}
             }
             return 'done';",
        );
        assert!(!result.ok);
        assert_eq!(result.data["errorKind"], "code_limit", "{}", result.data);
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn a_large_result_spills_and_keeps_a_compact_preview() {
        let harness = CodeHarness::build("build", "full");
        let scope_id = harness.scope_id.clone();
        let result = harness.run("return 'x'.repeat(5 * 1024 * 1024);");
        assert!(result.ok, "{}", result.summary);
        let marker = &result.data["result"];
        assert_eq!(marker["truncated"], true, "{}", result.data);
        let spill_path = marker["spillPath"].as_str().expect("spill path");
        let size = std::fs::metadata(spill_path).expect("spilled file").len();
        assert!(size > MAX_SCRIPT_RESULT_BYTES as u64, "{size}");
        assert!(
            marker["preview"].as_str().unwrap_or("").chars().count() <= 4_000,
            "the preview is compact"
        );
        let _ = fnscope_agent::spill::remove_scope_dir(&scope_id);
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn log_output_is_bounded_and_marked() {
        let harness = CodeHarness::build("build", "full");
        let one = harness.run("fnscope.log('z'.repeat(20000)); return 1;");
        assert!(one.ok, "{}", one.summary);
        let capped = one.data["stdout"].as_str().unwrap_or("");
        assert!(capped.contains("chars omitted"), "one log call is capped");
        assert!(capped.chars().count() <= MAX_LOG_CHARS, "{}", capped.len());
        let many = harness.run(
            "for (let index = 0; index < 10; index += 1) {
               fnscope.log('line-' + index + '-' + 'q'.repeat(1000));
             }
             return 1;",
        );
        assert!(many.ok, "{}", many.summary);
        let stdout = many.data["stdout"].as_str().unwrap_or("");
        assert!(stdout.contains("output truncated"), "the tail is bounded");
        assert!(stdout.chars().count() < 8_500, "{}", stdout.chars().count());
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    #[test]
    fn two_file_writes_trigger_exactly_one_coordinator_rescan() {
        let harness = CodeHarness::build("build", "full");
        let config = crate::workspace::WorkspaceConfig {
            scopes: vec![crate::workspace::ScopeConfig {
                id: harness.scope_id.clone(),
                label: "Code test".to_owned(),
                note: String::new(),
                scan_root: harness.root.clone(),
                display_root: ".".to_owned(),
                manifest_path: harness.root.join("fnscope.json"),
                project_root: None,
                default_function_id: None,
                invoke_mode: None,
            }],
            default_scope: harness.scope_id.clone(),
            bind: "127.0.0.1:0".parse().expect("addr"),
            invoke_mode: crate::InvokeMode::Simulate,
            watch: false,
            db_path: None,
        };
        let registry = Arc::new(crate::workspace::ScopeRegistry::new(config));
        let coordinator =
            crate::rescan::RescanCoordinator::new(Some(Arc::clone(&harness.store)), registry);
        let mut changes = coordinator.subscribe(&harness.scope_id);
        let mut tool = harness.tool;
        tool.context.rescan = Some(Arc::clone(&coordinator));
        tool.context.project_scope_id = harness.scope_id.clone();
        let result = run_code(
            &tool,
            "await fnscope.workspace.write_file({ path: 'src/one.ts', content: 'export function one() { return 1; }' });
             await fnscope.workspace.write_file({ path: 'src/two.ts', content: 'export function two() { return 2; }' });
             return 'written';",
        );
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["rescanned"], true, "{}", result.data);
        assert!(changes.try_recv().is_ok(), "exactly one GraphChanged");
        assert!(
            matches!(
                changes.try_recv(),
                Err(tokio::sync::broadcast::error::TryRecvError::Empty)
            ),
            "two writes collapse into one coordinator pass"
        );
        // A DB-only mutation never needs a filesystem rescan.
        let result = run_code(
            &tool,
            "await fnscope.blueprint.upsertSchema({
               schema: { name: 'User', fields: [{ name: 'id', fieldType: 'string', required: true }] },
             });
             return 'ok';",
        );
        assert!(result.ok, "{}", result.summary);
        assert_eq!(result.data["rescanned"], false, "{}", result.data);
        assert!(matches!(
            changes.try_recv(),
            Err(tokio::sync::broadcast::error::TryRecvError::Empty)
        ));
        // A no-op pass still announces once for a Code Mode batch; the legacy
        // trigger keeps its silent no-op for the very same unchanged tree.
        let batch = coordinator.rescan_code_batch(&harness.scope_id, "code");
        assert!(batch.is_ok(), "{:?}", batch.err());
        assert!(changes.try_recv().is_ok(), "a no-op batch still announces");
        assert!(matches!(
            changes.try_recv(),
            Err(tokio::sync::broadcast::error::TryRecvError::Empty)
        ));
        let legacy = coordinator.rescan(&harness.scope_id, "watcher");
        assert!(legacy.is_ok(), "{:?}", legacy.err());
        assert!(matches!(
            changes.try_recv(),
            Err(tokio::sync::broadcast::error::TryRecvError::Empty)
        ));
        drop(tool);
        let _ = std::fs::remove_dir_all(&harness.root);
    }

    /// One Code Tool over a fresh temp workspace, session scope and store.
    struct CodeHarness {
        tool: CodeTool,
        root: PathBuf,
        store: Arc<Store>,
        session_id: String,
        scope_id: String,
    }

    impl CodeHarness {
        /// Builds an isolated harness for one policy.
        fn build(mode: &str, access: &str) -> Self {
            Self::build_with_policy(mode, access, &[], false)
        }

        /// Builds a harness with a per-session allowlist and hard read-only flag.
        fn build_with_policy(
            mode: &str,
            access: &str,
            allowed_tools: &[&str],
            read_only: bool,
        ) -> Self {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let root = std::env::temp_dir()
                .join(format!("fnscope-code-test-{}-{stamp}", std::process::id()));
            std::fs::create_dir_all(root.join("src")).expect("root");
            let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
            let session = store
                .get_or_create_assistant_session(&root.to_string_lossy())
                .expect("session");
            let scope_id = format!("s2-{stamp}");
            store
                .open_agent_scope(&scope_id, &session.id, 2, None, mode, "Execution Scope")
                .expect("scope");
            let ui: Arc<dyn UiBridgeTransport> =
                Arc::new(MockBridge::new(Vec::<MockResponse>::new()));
            let allowed_tools: Vec<String> = allowed_tools
                .iter()
                .map(|name| (*name).to_owned())
                .collect();
            let tool = CodeTool::new(
                &scope_id,
                root.clone(),
                Arc::new(crate::terminal::SessionRegistry::new()),
                Arc::clone(&store),
                mode,
                ui,
                CancelToken::new(),
                CodeContext {
                    session_id: session.id.clone(),
                    access: access.to_owned(),
                    rescan: None,
                    project_scope_id: String::new(),
                    headless: false,
                    allowed_tools,
                    read_only,
                },
            );
            Self {
                tool,
                root,
                store,
                session_id: session.id,
                scope_id,
            }
        }

        /// Runs one script through this harness's tool.
        fn run(&self, code: &str) -> ToolResult {
            run_code(&self.tool, code)
        }
    }

    /// Runs one script body through a tool.
    fn run_code(tool: &CodeTool, code: &str) -> ToolResult {
        tool.execute(&ToolCall {
            id: "call-code".to_owned(),
            name: CODE_TOOL_NAME.to_owned(),
            args: json!({ "code": code }),
        })
    }

    /// Waits for the persisted approval prompt, delays, then answers it.
    fn answer_permission(
        store: Arc<Store>,
        session_id: String,
        scope_id: String,
        delay: Duration,
        reply: PermissionReply,
    ) -> std::thread::JoinHandle<bool> {
        std::thread::spawn(move || {
            let started = Instant::now();
            let call_id = loop {
                if let Ok(events) = store.list_agent_events(&session_id, &scope_id, 0) {
                    if let Some(event) = events.iter().find(|event| event.kind == "PermissionAsked")
                    {
                        break event.call_id.clone().unwrap_or_default();
                    }
                }
                if started.elapsed() > Duration::from_secs(10) {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            std::thread::sleep(delay);
            permission::reply(&session_id, &scope_id, &call_id, reply)
        })
    }
}
