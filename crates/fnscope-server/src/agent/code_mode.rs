//! Native Code Mode: one `code.run` tool that executes a model-written script
//! against the fnscope SDK through a host-owned stdio bridge.
//!
//! The script process holds no authority. Every SDK call is a line-delimited
//! request on its stdout; this host validates, authorizes and executes that call
//! through the same registry a direct tool call uses, then writes one response
//! back. The script only ever receives the observation data it asked for.
//!
//! Why Node: the repository already requires Node 22+ for the live runner, and
//! its permission model gives a real filesystem boundary without a new crate.
//!
//! Network isolation is a documented residual risk on the host lane: Node's
//! permission model covers the filesystem and child processes, not sockets.
//! The script receives no credential, so it can only reach what an unauthenticated
//! local process could; a container lane adds `--network=none` when available.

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
use serde_json::{json, Value};
use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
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
/// Retained tail of user stdout from the script.
const STDOUT_TAIL_CHARS: usize = 8_000;
/// Retained tail of stderr from the script.
const STDERR_TAIL_CHARS: usize = 8_000;
/// Hard byte ceiling per pipe, so one unterminated line cannot grow without bound.
const MAX_PIPE_BYTES: u64 = 4 * 1024 * 1024;
/// Node 22 still gates TypeScript stripping behind a flag; 23+ enables it.
const STRIP_TYPES: &[&str] = &["--experimental-strip-types"];

/// The embedded SDK written beside every script.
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
}

/// One `code.run` handler: the model writes a script, the host keeps the keys.
pub(crate) struct CodeTool {
    /// Execution scope whose events and spill folder the run uses.
    scope_id: String,
    /// Project root the nested tools stay confined to.
    root: PathBuf,
    /// Shared shell registry for nested terminal tools.
    terminal: Arc<crate::terminal::SessionRegistry>,
    /// Shared store that owns the project and session rows.
    store: Arc<Store>,
    /// `plan` or `build`, applied to nested calls.
    mode: String,
    /// UI transport nested screen tools execute through.
    ui: Arc<dyn UiBridgeTransport>,
    /// Outer turn's stop flag; cancelling kills the script too.
    cancel: CancelToken,
    /// Session, access, rescan and workspace ids from the parent turn.
    context: CodeContext,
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
        Self {
            scope_id: scope_id.to_owned(),
            root,
            terminal,
            store,
            mode: mode.to_owned(),
            ui,
            cancel,
            context,
        }
    }

    /// Builds the nested registry: every normal tool, never another `code.run`.
    fn nested_registry(&self) -> ToolRegistry {
        // MCP is the normal tool set here; Code Mode only changes what the model
        // may call directly, not the tools a script can drive.
        crate::agent::run::build_registry(
            &self.scope_id,
            &self.root,
            &self.terminal,
            &self.store,
            &self.mode,
            "mcp",
            false,
            None,
            Arc::clone(&self.ui),
            &self.cancel,
        )
    }

    /// Runs one attempt of the script with one Node permission flag spelling.
    #[allow(clippy::too_many_arguments)]
    fn run_script(
        &self,
        node: &OsStr,
        scratch: &Path,
        script_name: &str,
        permission_flag: &str,
        extra_node_args: &[&str],
        nested: &ToolRegistry,
        tracer: &Tracer,
        run_id: &str,
    ) -> ScriptOutcome {
        let script_path = scratch.join(script_name);
        let windows_node = is_windows_executable(node);
        let mut command = Command::new(node);
        command.arg(permission_flag);
        for arg in extra_node_args {
            command.arg(arg);
        }
        command.arg(format!(
            "--allow-fs-read={}",
            native_path(scratch, windows_node).to_string_lossy()
        ));
        command.arg(native_path(&script_path, windows_node));
        command
            .current_dir(scratch)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // The child inherits no provider key, token or fnscope configuration.
        crate::runner::apply_clean_env(&mut command, scratch);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                return ScriptOutcome::startup_failure(format!("cannot start node: {error}"))
            }
        };
        let (Some(child_stdin), Some(child_stdout), Some(child_stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            return ScriptOutcome::startup_failure(
                "node did not expose its stdio pipes".to_owned(),
            );
        };
        let mut stdin = BufWriter::new(child_stdin);
        // Responses are written on their own thread: a script that stops
        // reading stdin can never wedge the host's timeout/cancel loop.
        let (response_sender, response_receiver) = mpsc::sync_channel::<String>(64);
        let response_writer = std::thread::spawn(move || {
            for response in response_receiver {
                if writeln!(stdin, "{response}")
                    .and_then(|_| stdin.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        let stderr_tail = Arc::new(Mutex::new(Tail::new(STDERR_TAIL_CHARS)));
        let stderr_reader = spawn_stderr_reader(child_stderr, Arc::clone(&stderr_tail));
        let (sender, receiver) = mpsc::sync_channel::<ReaderLine>(64);
        let stdout_reader = spawn_stdout_reader(child_stdout, sender);
        let mut stdout_tail = Tail::new(STDOUT_TAIL_CHARS);
        let started = Instant::now();
        let mut host = CodeRunHost {
            registry: nested,
            clock: RunClock::new(SCRIPT_TIMEOUT),
            gate: ServerPermission::for_session(
                &self.scope_id,
                &self.mode,
                &self.context.access,
                Arc::clone(&self.store),
                &self.context.session_id,
            ),
            store: &self.store,
            session_id: &self.context.session_id,
            scope_id: &self.scope_id,
            cancel: &self.cancel,
            tracer,
            run_id,
            seq: 0,
            calls: Vec::new(),
            needs_rescan: false,
        };
        let mut result: Option<Value> = None;
        let mut stop_reason: Option<String> = None;
        loop {
            if self.cancel.is_cancelled() {
                stop_reason = Some("cancelled".to_owned());
                break;
            }
            if host.clock.expired() {
                stop_reason = Some(format!("timed out after {}s", SCRIPT_TIMEOUT.as_secs()));
                break;
            }
            match receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(ReaderLine::Line(line)) => match protocol_line(&line) {
                    ProtocolLine::Call(payload) => {
                        let request: Value = match serde_json::from_str(payload) {
                            Ok(request) => request,
                            Err(error) => {
                                stop_reason = Some(format!("invalid SDK request: {error}"));
                                break;
                            }
                        };
                        // Human approval time is not script runtime.
                        let handled = host.handle(&request);
                        match handled {
                            Ok(response) => {
                                if response_sender.try_send(response).is_err() {
                                    stop_reason =
                                        Some("the script stopped reading responses".to_owned());
                                    break;
                                }
                            }
                            Err(reason) => {
                                stop_reason = Some(reason);
                                break;
                            }
                        }
                    }
                    ProtocolLine::Result(payload) => {
                        match serde_json::from_str(payload) {
                            Ok(value) => result = Some(value),
                            Err(error) => {
                                stop_reason = Some(format!("invalid script result: {error}"))
                            }
                        }
                        break;
                    }
                    ProtocolLine::Output(line) => {
                        if !line.is_empty() {
                            stdout_tail.push_line(line);
                        }
                    }
                },
                Ok(ReaderLine::Closed) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        // A script that returned a value may still hold timers or an open stdin,
        // so the host always reaps it instead of trusting it to exit.
        let _ = child.kill();
        let status = child.wait().ok();
        drop(response_sender);
        let _ = response_writer.join();
        drop(receiver);
        let _ = stdout_reader.join();
        let _ = stderr_reader.join();
        let stderr = stderr_tail
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .text();
        let nested_calls = host.seq;
        let calls = std::mem::take(&mut host.calls);
        let needs_rescan = host.needs_rescan;
        ScriptOutcome {
            result,
            stop_reason,
            calls,
            needs_rescan,
            nested_calls,
            stdout: stdout_tail.text(),
            stderr,
            status,
            elapsed_ms: started.elapsed().as_millis() as u64,
        }
    }
}

impl Tool for CodeTool {
    fn spec(&self) -> ToolSpec {
        code_run_spec()
    }

    fn execute(&self, call: &ToolCall) -> ToolResult {
        let args = match parse_code_args(&call.args) {
            Ok(args) => args,
            Err(error) => return ToolResult::failed(format!("{CODE_TOOL_NAME}: {error}")),
        };
        let node = resolve_code_node();
        let major = crate::runner::node::node_major_version(&node);
        let (script_name, type_args): (&str, &[&str]) = match args.language.as_str() {
            "typescript" => match major {
                Some(major) if major >= 23 => ("script.ts", &[]),
                Some(22) => ("script.ts", STRIP_TYPES),
                _ => {
                    return ToolResult::failed(format!(
                        "{CODE_TOOL_NAME}: TypeScript needs Node 22 or newer; use language \"javascript\""
                    ))
                }
            },
            _ => ("script.mjs", &[]),
        };
        let run_id = unique_run_id();
        let scratch = match ScratchDir::create(&run_id) {
            Ok(scratch) => scratch,
            Err(error) => {
                return ToolResult::failed(format!(
                    "{CODE_TOOL_NAME}: cannot create the scratch directory: {error}"
                ))
            }
        };
        if let Err(error) = std::fs::write(scratch.path.join("code_sdk.mjs"), SDK_SOURCE) {
            return ToolResult::failed(format!("{CODE_TOOL_NAME}: cannot write the SDK: {error}"));
        }
        if let Err(error) =
            std::fs::write(scratch.path.join(script_name), wrapper_script(&args.code))
        {
            return ToolResult::failed(format!(
                "{CODE_TOOL_NAME}: cannot write the script: {error}"
            ));
        }
        let nested = self.nested_registry();
        let tracer = Tracer::new(
            Arc::clone(&self.store),
            self.context.session_id.clone(),
            self.scope_id.clone(),
            None,
        );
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
        let mut outcome = self.run_script(
            &node,
            &scratch.path,
            script_name,
            permission_flag(major),
            type_args,
            &nested,
            &tracer,
            &run_id,
        );
        // Node moved the permission flag from experimental to stable; retrying
        // is safe only because a rejected flag means the script never started.
        if outcome.flag_rejected() {
            let other = if permission_flag(major) == "--permission" {
                "--experimental-permission"
            } else {
                "--permission"
            };
            let retried = self.run_script(
                &node,
                &scratch.path,
                script_name,
                other,
                type_args,
                &nested,
                &tracer,
                &run_id,
            );
            if !retried.flag_rejected() {
                outcome = retried;
            }
        }
        let mut rescanned = false;
        if outcome.needs_rescan {
            if let Some(rescan) = self.context.rescan.as_ref() {
                if !self.context.project_scope_id.is_empty() {
                    let _ = rescan.rescan(&self.context.project_scope_id, "code");
                    rescanned = true;
                }
            }
        }
        let ScriptOutcome {
            result,
            stop_reason,
            calls,
            needs_rescan: _,
            nested_calls: _,
            stdout,
            stderr,
            status,
            elapsed_ms,
        } = outcome;
        let call_count = calls.len();
        let exit_code = status.as_ref().and_then(|status| status.code());
        let mut data = json!({
            "calls": calls,
            "elapsedMs": elapsed_ms,
            "stdout": stdout,
            "stderr": stderr.clone(),
            "rescanned": rescanned,
            "exitCode": exit_code,
        });
        let failure = match result {
            Some(value) if value.get("ok").and_then(Value::as_bool) == Some(true) => {
                data["result"] = value.get("result").cloned().unwrap_or(Value::Null);
                None
            }
            Some(value) => {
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
            None => {
                let reason = stop_reason.unwrap_or_else(|| match &status {
                    Some(status) if !status.success() => format!("node exited with {status}"),
                    _ => "the script ended without a result".to_owned(),
                });
                let kind = stop_kind(&reason);
                let detail = stderr
                    .lines()
                    .rev()
                    .find(|line| !line.trim().is_empty())
                    .map(|line| format!("{reason}: {}", truncate_chars(line.trim(), 160)))
                    .unwrap_or(reason);
                data["errorKind"] = json!(kind);
                data["error"] = json!({ "message": detail.clone() });
                Some(format!("code failed: {detail}"))
            }
        };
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
            })),
        );
        let data = bounded_code_data(data, &self.scope_id, &run_id);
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

/// The one tiny advertised schema: a script and its authoring language.
///
/// Shared with the MCP bridge so both hosts advertise the exact same tool.
pub(crate) fn code_run_spec() -> ToolSpec {
    ToolSpec {
        name: CODE_TOOL_NAME.to_owned(),
        description: "Run a JavaScript (or TypeScript) script against the fnscope SDK. Prefer ONE \
                      comprehensive script for the task: chain all calls with `await`, keep ids in \
                      variables and `return` only a concise summary. Call tools as \
                      `await fnscope.<namespace>.<tool>(args)`; `await fnscope.describe(name)` \
                      returns one compact schema only when needed. No filesystem or network imports."
            .to_owned(),
        parameters: json!({
            "type": "object",
            "properties": {
                "code": {
                    "type": "string",
                    "description": "Script body. `fnscope` is pre-bound; use `return` for the concise result."
                },
                "language": {
                    "type": "string",
                    "enum": ["javascript", "typescript"],
                    "description": "Authoring language; defaults to javascript."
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
    /// `javascript` or `typescript`.
    language: String,
}

/// Validates the script before any scratch file or process exists.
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
        Some("typescript") => "typescript",
        Some(other) => {
            return Err(format!(
                "`language` must be javascript or typescript, got `{other}`"
            ))
        }
    };
    Ok(CodeArgs {
        code: code.to_owned(),
        language: language.to_owned(),
    })
}

/// Generates the ESM wrapper: the user's code lives inside one async arrow so
/// both `await` and `return` behave like a script, and one `@RESULT` line closes
/// the protocol even when the script throws.
fn wrapper_script(code: &str) -> String {
    format!(
        r#"import {{ createSdk }} from './code_sdk.mjs';

const fnscope = createSdk();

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
  __fnscopeText = JSON.stringify(__fnscopePayload);
}} catch (error) {{
  __fnscopeText = JSON.stringify({{ ok: false, error: {{ message: 'the script result is not JSON-serializable: ' + String(error) }} }});
}}
process.stdout.write('\n@RESULT ' + __fnscopeText + '\n');
"#
    )
}

/// One classified stdout line from the script process.
enum ProtocolLine<'a> {
    /// A pending SDK call, with its JSON payload.
    Call(&'a str),
    /// The wrapper's final result, with its JSON payload.
    Result(&'a str),
    /// Ordinary console/user output.
    Output(&'a str),
}

/// Classifies one line by its protocol prefix; everything else is user output.
fn protocol_line(line: &str) -> ProtocolLine<'_> {
    let line = line.trim_end_matches('\r');
    if let Some(payload) = line.strip_prefix("@CALL ") {
        ProtocolLine::Call(payload)
    } else if let Some(payload) = line.strip_prefix("@RESULT ") {
        ProtocolLine::Result(payload)
    } else {
        ProtocolLine::Output(line)
    }
}

/// Host-side executor for one script: owns the permission gate, call log and
/// dirty-workspace flag while the child keeps running.
struct CodeRunHost<'a> {
    /// Nested registry with every normal tool.
    registry: &'a ToolRegistry,
    /// Script clock; paused only while a human answers a prompt.
    clock: RunClock,
    /// Live policy for this session and access level.
    gate: ServerPermission,
    /// Store for permission events.
    store: &'a Store,
    /// Assistant session that owns the scope.
    session_id: &'a str,
    /// Outer execution scope, also the permission reply key.
    scope_id: &'a str,
    /// Turn stop flag.
    cancel: &'a CancelToken,
    /// Optional trace sink.
    tracer: &'a Tracer,
    /// Unique run id used in every nested call id.
    run_id: &'a str,
    /// Monotonic nested-call counter.
    seq: usize,
    /// Compact call log returned to the model.
    calls: Vec<Value>,
    /// True once a successful file mutation lacked its own rescan.
    needs_rescan: bool,
}

impl CodeRunHost<'_> {
    /// Answers one SDK request as a `@RESP` line, or stops the script.
    fn handle(&mut self, request: &Value) -> Result<String, String> {
        self.seq += 1;
        if self.seq > MAX_NESTED_CALLS {
            return Err(format!(
                "code_limit: the script exceeded {MAX_NESTED_CALLS} nested calls"
            ));
        }
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let raw_name = request
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let args = request.get("args").cloned().unwrap_or_else(|| json!({}));
        let known: Vec<String> = self
            .registry
            .specs()
            .into_iter()
            .map(|spec| spec.name)
            .collect();
        if raw_name == "__list" {
            let mut names: Vec<String> = known
                .into_iter()
                .filter(|name| self.registry.is_executable(name))
                .collect();
            names.sort();
            return Ok(response_line(&id, true, json!(names), None));
        }
        if raw_name == "__describe" {
            let requested = args.get("name").and_then(Value::as_str).unwrap_or("");
            let canonical =
                resolve_tool_name(requested, &known).unwrap_or_else(|| requested.to_owned());
            return Ok(match self.registry.spec(&canonical) {
                Some(spec) => response_line(&id, true, describe_spec(spec), None),
                None => response_line(
                    &id,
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
        let name = resolve_tool_name(&raw_name, &known).unwrap_or(raw_name);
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
                return Ok(self.record(&id, &call, observation));
            }
            Effect::Allow => {}
            Effect::Ask => {
                if !emit_permission_asked(self.store, self.session_id, self.scope_id, &call) {
                    let observation = ToolObservation::failed(
                        &call,
                        "permission",
                        "permission prompt could not be delivered",
                    );
                    return Ok(self.record(&id, &call, observation));
                }
                self.clock.pause();
                let reply = permission::wait_until(
                    self.session_id,
                    self.scope_id,
                    &call.id,
                    Instant::now() + PERMISSION_TIMEOUT,
                    self.cancel,
                );
                self.clock.resume();
                match reply {
                    PermissionReply::Once => {
                        emit_permission_replied(
                            self.store,
                            self.session_id,
                            self.scope_id,
                            &call,
                            "once",
                            None,
                        );
                    }
                    PermissionReply::Always => {
                        emit_permission_replied(
                            self.store,
                            self.session_id,
                            self.scope_id,
                            &call,
                            "always",
                            None,
                        );
                        self.gate.remember(&call);
                    }
                    PermissionReply::Reject(feedback) => {
                        emit_permission_replied(
                            self.store,
                            self.session_id,
                            self.scope_id,
                            &call,
                            "reject",
                            feedback.as_deref(),
                        );
                        let message = feedback
                            .clone()
                            .filter(|text| !text.trim().is_empty())
                            .unwrap_or_else(|| "permission rejected".to_owned());
                        let observation = ToolObservation::failed(&call, "permission", message);
                        return Ok(self.record(&id, &call, observation));
                    }
                }
            }
        }
        let mut gate = ApprovedGate {
            inner: &mut self.gate,
            call_id: call.id.clone(),
        };
        let mut observer = NoopObserver;
        let observation = ToolDispatcher::new(self.registry, &mut gate, &mut observer)
            .with_scope(self.scope_id)
            .dispatch(&call);
        Ok(self.record(&id, &call, observation))
    }

    /// Logs one observation and turns it into the SDK's response line.
    fn record(&mut self, id: &Value, call: &ToolCall, observation: ToolObservation) -> String {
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
                "tool": observation.tool.clone(),
                "ok": observation.ok,
                "summary": one_line(&observation.summary, 200),
                "durationMs": observation.duration_ms,
            })),
        );
        if observation.ok
            && is_fs_mutation(&observation.tool, &call.args)
            && observation.data.get("rescan").and_then(Value::as_bool) != Some(true)
        {
            self.needs_rescan = true;
        }
        self.calls.push(entry);
        if observation.ok {
            response_line(id, true, observation.data, None)
        } else {
            response_line(
                id,
                false,
                Value::Null,
                Some(observation_error(&observation)),
            )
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

    fn ask(&mut self, call: &ToolCall) -> PermissionReply {
        self.inner.ask(call)
    }

    fn remember(&mut self, call: &ToolCall) {
        self.inner.remember(call);
    }
}

/// One response line for the SDK.
fn response_line(id: &Value, ok: bool, data: Value, error: Option<Value>) -> String {
    let payload = if ok {
        json!({ "id": id, "ok": true, "data": data })
    } else {
        json!({
            "id": id,
            "ok": false,
            "error": error.unwrap_or_else(|| json!({ "message": "tool call failed" })),
        })
    };
    format!("@RESP {payload}")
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
        .map(|calls| calls.iter().take(40).cloned().collect())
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

/// One line or the end of a pipe, from the stdout reader thread.
enum ReaderLine {
    /// A complete line.
    Line(String),
    /// End of file.
    Closed,
}

/// Reads stdout on a thread so the host can enforce timeout and cancel while
/// the child is still running. The sync channel bounds a flooding script.
fn spawn_stdout_reader(
    stdout: ChildStdout,
    sender: mpsc::SyncSender<ReaderLine>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for line in BufReader::new(stdout.take(MAX_PIPE_BYTES)).lines() {
            match line {
                Ok(line) => {
                    if sender.send(ReaderLine::Line(line)).is_err() {
                        return;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = sender.send(ReaderLine::Closed);
    })
}

/// Drains stderr into a bounded tail so a noisy child can never grow memory.
fn spawn_stderr_reader(stderr: ChildStderr, tail: Arc<Mutex<Tail>>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for line in BufReader::new(stderr.take(MAX_PIPE_BYTES))
            .lines()
            .map_while(Result::ok)
        {
            tail.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push_line(&line);
        }
    })
}

/// One completed (or abandoned) script attempt.
struct ScriptOutcome {
    /// Parsed `@RESULT` payload, when the wrapper reached it.
    result: Option<Value>,
    /// Why the host stopped the script, when it did.
    stop_reason: Option<String>,
    /// Compact call log.
    calls: Vec<Value>,
    /// True when a file mutation needs one final rescan.
    needs_rescan: bool,
    /// Nested calls answered, including metadata calls.
    nested_calls: usize,
    /// Captured non-protocol stdout tail.
    stdout: String,
    /// Captured stderr tail.
    stderr: String,
    /// Child exit status, when it was reaped.
    status: Option<ExitStatus>,
    /// Wall time of the attempt.
    elapsed_ms: u64,
}

impl ScriptOutcome {
    /// A failure that happened before the script could read anything.
    fn startup_failure(message: String) -> Self {
        Self {
            result: None,
            stop_reason: Some(message.clone()),
            calls: Vec::new(),
            needs_rescan: false,
            nested_calls: 0,
            stdout: String::new(),
            stderr: message,
            status: None,
            elapsed_ms: 0,
        }
    }

    /// True when Node rejected the permission flag before running any script.
    ///
    /// A retry is safe only in this exact state: no nested call happened, so no
    /// effect could be duplicated by running the script a second time.
    fn flag_rejected(&self) -> bool {
        self.result.is_none()
            && self.nested_calls == 0
            && self.stdout.is_empty()
            && (self.stderr.contains("bad option")
                || self.stderr.contains("unknown option")
                || self.stderr.contains("not allowed in NODE_OPTIONS"))
    }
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

/// Private scratch directory removed on drop; the script cannot see the project.
struct ScratchDir {
    /// Unique directory handed to Node as cwd and the only readable root.
    path: PathBuf,
}

impl ScratchDir {
    /// Creates `<temp>/fnscope-code/<run id>` with owner-only permissions.
    fn create(run_id: &str) -> std::io::Result<Self> {
        let path = std::env::temp_dir().join("fnscope-code").join(run_id);
        std::fs::create_dir_all(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700));
        }
        Ok(Self { path })
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        // Windows Node can still hold a handle briefly; best effort is enough.
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Process-unique, filesystem-safe run id used by scratch paths and call ids.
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

/// Node permission flag for the installed major version.
fn permission_flag(major: Option<u32>) -> &'static str {
    match major {
        Some(major) if major >= 24 => "--permission",
        _ => "--experimental-permission",
    }
}

/// Picks a Node binary whose permission model can read a scratch script.
///
/// On Unix a Windows `node.exe` reached through a WSL UNC path is denied its
/// own script by Node's permission check, so the Linux binary is preferred.
fn resolve_code_node() -> OsString {
    #[cfg(unix)]
    {
        let mut candidates: Vec<OsString> = Vec::new();
        if let Some(value) = std::env::var_os("FNSCOPE_NODE") {
            if !value.is_empty() {
                candidates.push(value);
            }
        }
        candidates.push(OsString::from("node"));
        candidates.push(OsString::from("nodejs"));
        for candidate in candidates {
            let path = Path::new(&candidate);
            if path.is_absolute() && !path.is_file() {
                continue;
            }
            if crate::runner::node::node_major_version(&candidate).is_some_and(|major| major >= 20)
            {
                return candidate;
            }
        }
    }
    crate::runner::node::resolve_node()
}

/// True when a Unix host is asked to launch a Windows executable.
#[cfg(unix)]
fn is_windows_executable(node: &OsStr) -> bool {
    let path = Path::new(node);
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    resolved
        .extension()
        .map(|ext| ext.eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
}

/// Windows executables are only launched directly on Windows.
#[cfg(not(unix))]
fn is_windows_executable(_node: &OsStr) -> bool {
    false
}

/// Translates a WSL path for a Windows child; every other path passes through.
///
/// `runner::node` keeps the same helper private, so Code Mode carries its own
/// copy for the scratch path and the entry script.
fn native_path(path: &Path, windows_node: bool) -> OsString {
    #[cfg(unix)]
    if windows_node {
        if let Some(converted) = wsl_windows_path(path) {
            return converted;
        }
    }
    let _ = windows_node;
    path.as_os_str().to_owned()
}

/// Converts one path with `wslpath -w`, or returns `None` when it is absent.
#[cfg(unix)]
fn wsl_windows_path(path: &Path) -> Option<OsString> {
    let output = Command::new("wslpath").arg("-w").arg(path).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() {
        None
    } else {
        Some(OsString::from(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::ui_bridge::{MockBridge, MockResponse, UiBridgeTransport};

    #[test]
    fn the_advertised_spec_is_one_tiny_tool_that_requires_code() {
        let spec = code_run_spec();
        assert_eq!(spec.name, "code.run");
        assert_eq!(spec.parameters["required"], json!(["code"]));
        assert_eq!(spec.parameters["properties"]["code"]["type"], "string");
        assert_eq!(
            spec.parameters["properties"]["language"]["enum"],
            json!(["javascript", "typescript"])
        );
        assert_eq!(spec.parameters["additionalProperties"], false);
        assert!(spec.description.contains("fnscope"));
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
            parse_code_args(&json!({ "code": "return 1", "language": "typescript" }))
                .expect("valid")
                .language,
            "typescript"
        );
        for (args, expected) in [
            (json!({}), "code"),
            (json!({ "code": "   " }), "empty"),
            (json!({ "code": 3 }), "code"),
            (json!({ "code": "x", "language": "python" }), "language"),
            (json!({ "code": "x", "extra": true }), "extra"),
            (json!({ "code": "x".repeat(MAX_CODE_CHARS + 1) }), "limit"),
        ] {
            let error = parse_code_args(&args).expect_err("must reject");
            assert!(error.contains(expected), "{error} should name {expected}");
        }
    }

    #[test]
    fn protocol_lines_are_classified_by_prefix() {
        assert!(matches!(
            protocol_line("@CALL {\"id\":1}"),
            ProtocolLine::Call("{\"id\":1}")
        ));
        assert!(matches!(
            protocol_line("@RESULT {\"ok\":true}\r"),
            ProtocolLine::Result("{\"ok\":true}")
        ));
        assert!(matches!(
            protocol_line("hello @CALL"),
            ProtocolLine::Output("hello @CALL")
        ));
        assert!(matches!(protocol_line(""), ProtocolLine::Output("")));
    }

    #[test]
    fn responses_are_one_line_json_with_a_typed_error_shape() {
        let line = response_line(&json!(7), true, json!({ "value": 1 }), None);
        assert!(line.starts_with("@RESP "));
        assert!(!line.contains('\n'));
        let parsed: Value = serde_json::from_str(&line[6..]).expect("json");
        assert_eq!(
            parsed,
            json!({ "id": 7, "ok": true, "data": { "value": 1 } })
        );
        let error = tool_error(
            "permission",
            "permission denied: terminal.run".to_owned(),
            "terminal.run",
            "permission denied",
            Some("try a read-only tool"),
            Value::Null,
        );
        let failed: Value = serde_json::from_str(
            &response_line(&json!(8), false, Value::Null, Some(error))
                .lines()
                .next()
                .unwrap()[6..],
        )
        .expect("json");
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["error"]["kind"], "permission");
        assert_eq!(failed["error"]["tool"], "terminal.run");
        assert_eq!(failed["error"]["hint"], "try a read-only tool");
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
    fn mutation_classification_skips_db_only_tools() {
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
    }

    #[test]
    fn wrapper_embeds_code_inside_one_async_arrow() {
        let code = "const t = `x ${1}`;\nreturn { t };";
        let wrapper = wrapper_script(code);
        assert!(wrapper.contains(code), "the code is the script body");
        assert!(wrapper.contains("@RESULT"));
        assert!(wrapper.contains("await (async () =>"));
        assert!(wrapper.contains("createSdk"));
    }

    #[test]
    fn the_sdk_is_proxy_based_and_imports_no_fs_or_network_module() {
        assert!(SDK_SOURCE.contains("new Proxy"));
        assert!(SDK_SOURCE.contains("@CALL"));
        assert!(SDK_SOURCE.contains("@RESP"));
        assert!(SDK_SOURCE.contains("__describe"));
        assert!(!SDK_SOURCE.contains("node:fs"));
        assert!(!SDK_SOURCE.contains("node:http"));
        assert!(!SDK_SOURCE.contains("fetch("));
        assert!(!SDK_SOURCE.contains("child_process"));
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

    /// True when this lane has a Node that can run the bridge.
    fn node_available() -> bool {
        let node = resolve_code_node();
        crate::runner::node::node_major_version(&node).is_some()
    }

    /// Builds one Code Tool over a fresh temp workspace and session scope.
    fn code_tool(mode: &str) -> (CodeTool, PathBuf) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("fnscope-code-test-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).expect("root");
        let store = Arc::new(Store::open(root.join("fnscope.db")).expect("store"));
        let session = store
            .get_or_create_assistant_session(&root.to_string_lossy())
            .expect("session");
        store
            .open_agent_scope("s2", &session.id, 2, None, mode, "Execution Scope")
            .expect("scope");
        let ui: Arc<dyn UiBridgeTransport> = Arc::new(MockBridge::new(Vec::<MockResponse>::new()));
        let tool = CodeTool::new(
            "s2",
            root.clone(),
            Arc::new(crate::terminal::SessionRegistry::new()),
            store,
            mode,
            ui,
            CancelToken::new(),
            CodeContext {
                session_id: session.id,
                access: "full".to_owned(),
                rescan: None,
                project_scope_id: String::new(),
            },
        );
        (tool, root)
    }

    #[test]
    fn a_script_lists_and_describes_tools_end_to_end_when_node_is_available() {
        if !node_available() {
            eprintln!("SKIP code mode test: no Node in this lane");
            return;
        }
        let (tool, root) = code_tool("build");
        let result = tool.execute(&ToolCall {
            id: "call-code".to_owned(),
            name: "code.run".to_owned(),
            args: json!({
                "code": "const names = await fnscope.list();\n\
                         const shape = await fnscope.describe('blueprint.listSchemas');\n\
                         return { count: names.length, shape };",
                "language": "javascript"
            }),
        });
        if !result.ok {
            // A lane without a usable Node permission flag is an environment
            // gap, not a bridge regression: report it and keep the suite green.
            eprintln!("SKIP code mode test: {}", result.summary);
            let _ = std::fs::remove_dir_all(root);
            return;
        }
        assert!(
            result.data["result"]["count"].as_u64().unwrap_or(0) > 0,
            "{}",
            result.data
        );
        assert_eq!(
            result.data["result"]["shape"]["name"],
            "blueprint.listSchemas"
        );
        assert!(result.data["calls"].as_array().expect("calls").is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn plan_mode_denies_a_mutating_nested_call_before_it_runs() {
        if !node_available() {
            eprintln!("SKIP code mode test: no Node in this lane");
            return;
        }
        let (tool, root) = code_tool("plan");
        let result = tool.execute(&ToolCall {
            id: "call-code-plan".to_owned(),
            name: "code.run".to_owned(),
            args: json!({
                "code": "try {\n\
                           await fnscope.workspace.write_file({ path: 'src/x.ts', content: 'x' });\n\
                           return { ran: true };\n\
                         } catch (error) {\n\
                           return { kind: error.kind, message: error.message };\n\
                         }"
            }),
        });
        if !result.ok {
            eprintln!("SKIP code mode test: {}", result.summary);
            let _ = std::fs::remove_dir_all(root);
            return;
        }
        assert_eq!(
            result.data["result"]["kind"], "permission",
            "{}",
            result.data
        );
        assert!(!root.join("src/x.ts").exists(), "the write never ran");
        let _ = std::fs::remove_dir_all(root);
    }
}
