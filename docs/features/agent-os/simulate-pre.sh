#!/usr/bin/env bash
# Pre-implementation design simulation for the Agent OS pack.
# Stubs only: prints the planned operator-visible flow before code exists.
set -euo pipefail

echo "=== fnscope Agent OS — pre-impl design sim ==="
echo
echo "[1] Boot with OpenCode unplugged"
echo "    engines: builtin (active), opencode (missing: no binary), codex (external manifest, unavailable)"
echo "    answer path: builtin Rust loop; UI pill: Built-in; no OpenCode process spawned"
echo
echo "[2] One setting screen"
echo "    AI Settings -> Provider: https://api.example/v1 / model / key"
echo "    AI Settings -> Engine selector: Auto | OpenCode | Built-in | codex | claude-code"
echo "    Save -> /api/ai/settings { agentRuntimePreference: 'opencode' }; live reload, no restart"
echo
echo "[3] Attach OpenCode driver"
echo "    POST /api/agent/engines/opencode/install -> pinned 1.19.5 binary into engines/opencode/1.19.5/"
echo "    GET /api/agent/engines -> opencode available=true, active=true; config reuses fnscope provider"
echo
echo "[4] Live turn (streaming + UI tools + permissions)"
echo "    OpenCode SSE /event -> ThoughtDelta chunks ... -> ThoughtCompleted (duration real)"
echo "    OpenCode calls fnscope_blueprint_listSchemas -> Observation (canonical name, clean summary)"
echo "    OpenCode calls fnscope_ui_switchView -> fnscope UI bridge emits UiCommand, waits for ack, Observation"
echo "    OpenCode asks bash 'rm -rf build' -> PermissionAsked row; limit access waits for user -> reply -> OpenCode continues"
echo
echo "[5] Visible session log (long id handled carefully)"
echo "    panel shows: OpenCode  ses_d7f6…qwh3  [copy] [log]"
echo "    log drawer lists trace stages: sidecar.spawn, session.reuse, poll.change, mcp.call, turn.finish"
echo
echo "[6] Swap engine (detach OpenCode)"
echo "    add engines/codex.json -> selector shows Codex; choose codex -> next turn starts external adapter process"
echo "    adapter receives FNSCOPE_MCP_URL and streams canonical events; OpenCode untouched"
echo
echo "[7] Cleanup"
echo "    DELETE /api/scopes/{id} -> turn cancelled, sidecar process tree killed, temp config/log/trace removed"
echo "    app exit -> shutdown_all() -> no opencode serve left; stale temp dirs pruned on startup"
echo
echo "DESIGN_OK"
