//! Watcher constants, verdict/run shapes and engine injection types.

use crate::agent::engine::EngineRegistry;
use crate::agent::runs::AgentRuns;
use crate::agent::ui_bridge::UiBridgeTransport;
use crate::assistant::AssistantBackend;
use crate::rescan::RescanCoordinator;
use crate::terminal::SessionRegistry;
use fnscope_store::Store;
use std::sync::Arc;

/// Cap on findings accepted from one model verdict.
pub(super) const MAX_LLM_FINDINGS: usize = 20;
/// Allowlist sentinel that admits no real tool when the profile lists none.
pub(super) const NO_TOOLS_SENTINEL: &str = "__watcher_no_tools__";
/// Stable key for the fail-closed malformed-verdict finding.
pub const MALFORMED_VERDICT_KEY: &str = "watcher-malformed-verdict";
/// Stable key for the max-consecutive-turns finding.
pub const TURN_LIMIT_KEY: &str = "watcher-turn-limit";
/// Stable key for a watcher engine blocked in this phase.
pub const ENGINE_BLOCKED_KEY: &str = "watcher-engine-blocked";
/// Stable key for a watcher model turn that failed or sealed abnormally.
pub const TURN_FAILED_KEY: &str = "watcher-turn-failed";
/// Stable key for a wake blocked because no Built-in model backend is configured.
pub const MODEL_UNAVAILABLE_KEY: &str = "watcher-model-unavailable";
/// Stable key for an auto-continue turn that the assistant route rejected.
pub const DISPATCH_FAILED_KEY: &str = "watcher-auto-continue-failed";
/// Stable key for a watcher that repeated the exact same automatic next prompt.
pub const REPEATED_PROMPT_KEY: &str = "watcher-repeated-prompt";
/// Stable key for a watcher whose findings did not change since the last automatic run.
pub const NO_PROGRESS_KEY: &str = "watcher-no-progress";

/// Read-only tools a watcher may use by default.
pub const DEFAULT_WATCHER_TOOLS: [&str; 20] = [
    "goal.get",
    "goal.list",
    "skill.get",
    "skill.list",
    "blueprint.listSchemas",
    "blueprint.listDrafts",
    "blueprint.getSchema",
    "blueprint.getDraft",
    "blueprint.checkBlueprint",
    "workspace.searchFunctions",
    "workspace.getFunction",
    "workspace.read_file",
    "workspace.search_file",
    "workspace.list_dir",
    "workspace.traceSymbol",
    "plan.list",
    "plan.get",
    "strategy.list",
    "strategy.get",
    "annotation.list",
];

/// One finding raised by a watcher check or parsed from its verdict.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatcherFinding {
    /// Stable dedupe key for the open-findings table.
    pub key: String,
    /// `error`, `warn` or `info`.
    pub severity: String,
    /// One-line headline.
    pub title: String,
    /// What the reader should do.
    pub detail: String,
}

/// Parsed watcher answer; malformed text halts instead of continuing blindly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatcherVerdict {
    /// continue | nudge | halt | complete.
    pub verdict: String,
    /// Prompt to stage in the composer, when the watcher proposed one.
    pub next_prompt: Option<String>,
    /// Short explanation shown in the supervisor strip.
    pub rationale: String,
    /// Findings parsed from the answer.
    pub findings: Vec<WatcherFinding>,
}

/// Result of one manual check, returned by the run route.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatcherRun {
    /// Always true for a completed check; HTTP errors carry the failure body.
    pub ok: bool,
    /// continue | nudge | halt | complete.
    pub verdict: String,
    /// Short explanation.
    pub rationale: String,
    /// Prompt staged for review, never sent automatically.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_prompt: Option<String>,
    /// Stored findings.
    pub findings: Vec<WatcherFinding>,
    /// Mapped persistent `agent_sessions` id once a wake turn has run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// What started one watcher wake turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatcherTrigger {
    /// The human pressed Run check.
    Manual,
    /// The Project Conductor turn sealed clean with this final reply.
    FinalSeal {
        /// Final Project Conductor answer, passed as bounded untrusted context.
        answer: String,
    },
    /// A direct human message in the watcher's own read-only session.
    HumanChat {
        /// Normalized human chat message; also the archived question.
        message: String,
    },
}

/// Engine adapter that executes one bounded watcher turn.
pub enum WatcherEngine {
    /// Built-in loop with a resolved model backend.
    Builtin {
        /// Shared backend used by the bounded read-only turn.
        backend: Arc<dyn AssistantBackend>,
    },
    /// External NDJSON adapter that declared read-only policy support.
    External {
        /// Engine registry that owns the resolved adapter.
        registry: Arc<EngineRegistry>,
        /// Stable adapter id from the watcher profile.
        engine_id: String,
    },
    /// Isolated OpenCode sidecar bound to this watcher's deny-by-default policy.
    Opencode {
        /// Manager that owns the per-watcher sidecar and tracer.
        manager: Arc<crate::agent::opencode::OpencodeManager>,
        /// Provider settings projected into the watcher sidecar config.
        provider: Option<crate::agent::opencode::OpencodeProvider>,
        /// Resolved thinking variant for this watcher turn.
        thinking: Option<String>,
    },
}

impl WatcherEngine {
    /// Stable engine id recorded on the mapped agent session row.
    pub fn engine_id(&self) -> &str {
        match self {
            WatcherEngine::Builtin { .. } => "builtin",
            WatcherEngine::External { engine_id, .. } => engine_id.as_str(),
            WatcherEngine::Opencode { .. } => "opencode",
        }
    }
}

/// Runtime services one watcher wake needs that the store does not own.
pub struct WatcherWakeDeps {
    /// Shared store that owns the watcher session and findings.
    pub store: Arc<Store>,
    /// Shared shell registry handed to the bounded agent turn.
    pub terminal: Arc<SessionRegistry>,
    /// Live-turn registry so a project delete can cancel the wake.
    pub runs: Arc<AgentRuns>,
    /// Single-flight coordinator used to sync any external edit before sealing.
    pub rescan: Arc<RescanCoordinator>,
    /// Runtime-composed UI transport, when an embedding installed one.
    pub ui: Option<Arc<dyn UiBridgeTransport>>,
    /// Engine adapter used to form the verdict.
    pub engine: WatcherEngine,
    /// Local fnscope server base URL hosting MCP for external adapters.
    pub mcp_base_url: String,
    /// Effective model label recorded on the mapped agent session row.
    pub model: Option<String>,
    /// Effective thinking label recorded on the mapped agent session row.
    pub thinking: Option<String>,
    /// Token ceiling copied into a newly created watcher session.
    pub token_ceiling: i64,
    /// Compaction mode copied into a newly created watcher session.
    pub compaction_mode: String,
    /// Cancel token owned by the turn controller for this watcher turn.
    pub cancel: fnscope_agent::CancelToken,
    /// Durable turn id bound to the watcher's archived messages and scope.
    pub turn_id: Option<String>,
}

/// Builds one normalized finding.
pub(super) fn finding(
    severity: &str,
    key: String,
    title: String,
    detail: String,
) -> WatcherFinding {
    WatcherFinding {
        key,
        severity: severity.to_owned(),
        title,
        detail,
    }
}
