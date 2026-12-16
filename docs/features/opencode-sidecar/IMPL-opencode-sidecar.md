# IMPL — OpenCode sidecar integration

## Files

- `crates/fnscope-store/src/lib.rs`
  - Adds `opencode_sessions` table; bumps `STORE_SCHEMA_VERSION` to 15.
  - Adds `opencode_session_id` and `set_opencode_session`.
- `crates/fnscope-server/src/agent/mcp_bridge.rs`
  - Builds the normal per-scope `ToolRegistry` and exposes backend tools over HTTP.
  - Adds `list_tools`, `call_tool`, and `handle_json_rpc` (MCP Streamable HTTP stateless
    JSON-RPC: initialize/ping/tools/list/tools/call/notifications).
- `crates/fnscope-server/src/agent/opencode.rs`
  - `OpencodeSettings`/`OpencodeManager`: env + saved preference resolution, auto binary
    discovery, health-checked per-scope sidecar spawn/reuse, generated remote-MCP config.
  - `TurnState`: OpenCode message snapshot translator to `AgentEvent` rows.
  - `run_turn(&manager, OpencodeTurnInput)`: opens/seals the scope, creates/reuses the
    mapped OpenCode session, sends the prompt, polls until idle/cancel/timeout, updates
    the assistant message and persists/broadcasts events.
- `crates/fnscope-server/src/agent/run/mod.rs`
  - Makes `build_registry` `pub(crate)` for the MCP bridge.
- `crates/fnscope-server/src/agent/mod.rs`
  - Declares `mcp_bridge` and `opencode`.
- `crates/fnscope-server/src/ai_settings.rs`
  - Adds `agentRuntime` preference (`auto`/`opencode`/`builtin`) to saved/effective/view/update
    settings with normalization and preservation on omitted updates.
- `crates/fnscope-server/src/lib.rs`
  - Adds `/api/scopes/{id}/agent/mcp` Streamable HTTP route alongside tools/call.
  - AppState owns `OpencodeManager`, applies saved preference at startup and on settings
    reload; health and AI settings expose runtime status; assistant route passes the live
    server loopback URL to the sidecar config.
- `crates/fnscope-cli/src/cli.rs`, `main.rs`, `mcp.rs`
  - Adds `fnscope mcp --scope <id>` native tool proxy for external MCP clients (kept).
- `ui/src/lib/types.ts`, `ui/src/ai/status.ts`, `ui/src/ai/AiSettingsDialog.tsx`
  - Runtime types, status pill, Auto/OpenCode/Built-in selector and active/availability line.
- `ui/src/assistant/AssistantProvider.tsx`, `ui/src/assistant/AssistantPanel.tsx`
  - Health runtime state and `OpenCode`/`Built-in` header pill.
- `ui/dist/*`: rebuilt embedded UI bundle.
- `docs/features/opencode-sidecar/*`: this pack.

## Usage

No CLI flag is required when OpenCode is installed; the assistant uses it automatically.
To force a runtime, choose it in AI Settings or set `FNSCOPE_AGENT_RUNTIME=opencode|builtin`.
External stdio MCP access remains:

```bash
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' \
  | fnscope mcp --db <store.db> --scope <scope-id>
```

## Known limits

- Native MCP calls use `permission: allow` in the generated OpenCode config and do not
  consult fnscope's `full`/`limited` access gate yet.
- Browser/UI frontend tools are not exposed through the stateless MCP endpoint.
- Image attachments are rejected in the OpenCode path.
- OpenCode uses its own provider/model configuration; optional `FNSCOPE_OPENCODE_MODEL`
  overrides it per process.
- Polling adds ~300ms latency; reasoning text arrives complete when its part finishes
  rather than token-by-token.
