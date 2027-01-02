import type { AssistantCompactionMode, AssistantTokenCeiling } from './assistant';

/** Who opened a PTY session; agent sessions are background by default. */
export type TerminalOwner = 'user' | 'agent';

/** Lifecycle the server reports for one PTY session. */
export type TerminalStatus = 'idle' | 'running' | 'awaiting_input' | 'exited';

/** One row from GET /api/terminal/sessions. */
export interface TerminalSessionView {
  id: string;
  title: string;
  owner: TerminalOwner;
  status: TerminalStatus;
  exitCode: number | null;
  command: string | null;
  /** Active scope whose root seeded this session, when the server reports it. */
  scopeId?: string | null;
}

/** The stripped tail plus the post-exit digest from the output route. */
export interface TerminalOutput {
  sessionId: string;
  status: TerminalStatus;
  exitCode: number | null;
  command: string | null;
  digest: string | null;
  durationMs: number | null;
  text: string;
}

/** Effective assistant runtime/engine id chosen by the server. */
export type AgentRuntime = string;

/** Saved assistant runtime preference: auto, builtin, opencode or an external engine id. */
export type AgentRuntimePreference = string;

/** Tool interface the assistant sees: the MCP bridge, Code Mode, the fnscope CLI, or both. */
export type ToolMode = 'mcp' | 'code' | 'cli' | 'both';

/** Declared capabilities of one agent engine. */
export interface AgentEngineCapabilities {
  streaming: boolean;
  thoughts: boolean;
  permissions: boolean;
  uiTools: boolean;
  images: boolean;
  resume: boolean;
}

/** One engine entry returned by GET /api/agent/engines. */
export interface AgentEngineDescriptor {
  id: string;
  name: string;
  source: string;
  version: string;
  active: boolean;
  available: boolean;
  binary?: string;
  reason?: string;
  capabilities: AgentEngineCapabilities;
}

/** Engine registry response. */
export interface AgentEnginesResponse {
  active: string;
  preference: string;
  envForced: boolean;
  engines: AgentEngineDescriptor[];
}

/** One curated or custom engine in the setup catalog. */
export interface CuratedAgentEngine {
  id: string;
  name: string;
  description: string;
  source: string;
  command: string;
  package?: string;
  installKind: string;
  installHint: string;
  curated: boolean;
  custom: boolean;
  installed: boolean;
  available: boolean;
  active: boolean;
  capabilities: AgentEngineCapabilities;
}

/** One selectable model with advertised thinking variants. */
export interface AgentModelOption {
  id: string;
  label: string;
  /** Provider group label shown in the picker (for example `OpenCode`). */
  provider?: string;
  /** Where the model is served: `opencode` or `provider`. */
  source?: 'opencode' | 'provider' | string;
  /** True when the engine reports zero input and output cost. */
  free?: boolean;
  vision: boolean;
  thinking: string[];
}

/** Response of GET /api/agent/catalog. */
export interface AgentCatalogResponse {
  engines: CuratedAgentEngine[];
  models: AgentModelOption[];
  current: { model: string; thinking: string; source?: string };
}

/** One engine-session binding for a conversation. */
export interface EngineSessionBinding {
  engineId: string;
  externalSessionId: string;
  directory: string;
  updatedAt: string;
}

/** Response of GET /api/scopes/{id}/assistant/engine. */
export interface AssistantEngineInfo {
  assistantSessionId: string | null;
  engineId: string;
  engine?: AgentEngineDescriptor | null;
  session: EngineSessionBinding | null;
  sessions: EngineSessionBinding[];
}

/** Health payload; assistant setup is separate from server liveness. */
export interface HealthStatus {
  ok: boolean;
  tool: string;
  assistant?: {
    configured: boolean;
    agentRuntime?: AgentRuntime;
    opencodeAvailable?: boolean;
    opencodeVersion?: string | null;
  };
}

/** Where the effective AI settings came from. */
export type AiSource = 'saved' | 'environment' | 'defaults';

/** Masked view of one reusable OpenAI-compatible provider profile. */
export interface ProviderProfile {
  id: string;
  name: string;
  baseUrl: string;
  apiKeySet: boolean;
  apiKeyHint: string | null;
  loopback: boolean;
  model: string;
  thinking: string;
  models: string[];
  active: boolean;
}

/** Create/update payload for one provider profile. */
export interface ProviderProfileUpdate {
  name: string;
  baseUrl: string;
  apiKey?: string;
  clearApiKey?: boolean;
  model: string;
  thinking?: string;
  models?: string[];
  activate?: boolean;
}

/** Response from fetching `/models` for a saved or draft provider profile. */
export interface ProviderModelsResult {
  ok: boolean;
  models: AgentModelOption[];
  profile?: ProviderProfile;
  error?: string;
}

/** Browser-safe AI settings; the key itself is never returned. */
export interface AiSettings {
  configured: boolean;
  baseUrl: string;
  model: string;
  /** Saved reasoning/thinking variant; empty means provider default. */
  thinking?: string;
  /** Model source: empty/provider or `opencode`. */
  modelSource?: string;
  /** Server-derived model capability; absent on older servers. */
  vision?: boolean;
  apiKeySet: boolean;
  apiKeyHint: string | null;
  enrichScans: boolean;
  source: AiSource;
  /** Prompt budget persisted in ai.json; defaults to 200000 on newer files. */
  tokenCeiling: AssistantTokenCeiling;
  /** Culture-note compaction mode persisted in ai.json. */
  compactionMode: AssistantCompactionMode;
  /** Automatic conversation compaction; defaults to true on older servers. */
  autoCompaction?: boolean;
  /** Context-window percentage kept free before compaction; defaults to "15%". */
  compactionBuffer?: string;
  /** Recent history tokens kept verbatim after compaction; defaults to 15000. */
  compactionKeepTokens?: number;
  /** Read-only auto-detected context window; null/absent falls back to 200,000. */
  contextWindow?: number | null;
  /** Effective assistant runtime reported by the server. */
  agentRuntime?: AgentRuntime;
  /** Saved runtime preference: auto, opencode or builtin. */
  agentRuntimePreference?: AgentRuntimePreference;
  /** True when the server discovered an OpenCode binary. */
  opencodeAvailable?: boolean;
  /** Display path of the discovered OpenCode binary. */
  opencodeBinary?: string;
  /** Actual version reported by the system OpenCode binary, when known. */
  opencodeVersion?: string | null;
  /** Why OpenCode is unavailable, when it is. */
  opencodeReason?: string | null;
  /** Effective tool interface for assistant turns; defaults to MCP. */
  toolMode: ToolMode;
  /** True when FNSCOPE_OPENCODE_TOOL_MODE overrides the saved tool mode. */
  toolModeEnvOverride?: boolean;
  /** `provider/model` forced by FNSCOPE_OPENCODE_MODEL, when set. */
  opencodeModelEnvOverride?: string | null;
  /** True when the fnscope CLI binary resolved for CLI/Both turns. */
  cliAvailable?: boolean;
  /** Resolved fnscope executable path; empty when unresolved. */
  cliBinary?: string;
  /** Why the CLI binary is unavailable, when it is. */
  cliReason?: string | null;
  /** Saved reusable provider profiles (keys masked). */
  profiles?: ProviderProfile[];
  /** Currently active provider profile id, empty when none is selected. */
  activeProfileId?: string;
  error?: string;
}

/** Update payload; a blank key preserves the saved one. */
export interface AiSettingsUpdate {
  baseUrl: string;
  model: string;
  /** Empty/default clears the saved thinking variant. */
  thinking?: string;
  /** Model source: `provider` or `opencode`; omitted preserves the saved value. */
  modelSource?: string;
  apiKey?: string;
  clearApiKey?: boolean;
  enrichScans: boolean;
  tokenCeiling: AssistantTokenCeiling;
  compactionMode: AssistantCompactionMode;
  /** Additive conversation-compaction controls; omitted keeps server defaults. */
  autoCompaction?: boolean;
  compactionBuffer?: string;
  compactionKeepTokens?: number;
  agentRuntime?: AgentRuntimePreference;
  /** Tool interface to persist; omitted preserves the saved value. */
  toolMode?: ToolMode;
}

/** Result of one tiny model request. */
export interface AiTestResult {
  ok: boolean;
  message?: string;
  error?: string;
  latencyMs: number;
}

