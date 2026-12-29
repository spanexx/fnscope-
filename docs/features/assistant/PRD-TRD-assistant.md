# PRD-TRD — bounded in-UI assistant (0.3.0)

> **0.4.0 update:** provider setup moved into the browser. The top-bar **AI setup** dialog saves
> the URL, model and key for the assistant and scan enrichment; the assistant's setup card opens
> the same dialog. See `docs/features/ai-settings/`.

## Problem

The explorer shows a function's steps, callers and source, but a reader still has to assemble the
explanation themselves. A general chat window would require pasting the code again and could be
given the whole project. The assistant must live beside the selected function and see only the
context that is on screen.

## Goal

A floating assistant that explains the selected function in plain English using a bounded,
source-grounded context. It must be useful for a six-step, zero-caller function and for a broader
function with many callers, without ever dumping the repository into the model.

## Non-goals

- Whole-project summaries, semantic code search, or autonomous multi-hop traversal.
- Editing code, running functions, or changing the graph.
- A hosted account, telemetry, or a second source of project data.
- Fake answers when no model backend is configured.

## Context ladder

| Level | Content | When |
| --- | --- | --- |
| 0 | Selected function: id, name, module, file, line, signature, description, purity, runtime, inputs, return shape, declared errors, steps | Every request |
| 1 | Selected function source | Every request; head/tail trimmed above 12,000 chars |
| 2 | Immediate callers: name, module, call site, whether resolved in scope | Every request; max 12 |
| 2 | Immediate callees: name, module, file, line, resolved flag | Every request; max 12 |
| 3 | Source of a direct caller or callee the user explicitly includes | On request; max 3 per turn, 6,000 chars each |

Other limits: 40 steps, 500 chars of step code, 300 chars of step detail, 12 prior chat turns,
2,000 chars per question. Nothing outside levels 0–3 enters the prompt. The scope label and the
scope's total function/file counts are disclosure metadata only, not a dump of the graph.

The prompt names the caller section `Callers (colors):` because "colors" was locked to mean callers.

## API (additive to the 0.2.0 contract)

```rust
#[serde(rename_all = "camelCase")]
pub struct AssistantMessage { pub role: String, pub content: String }

#[serde(rename_all = "camelCase")]
pub struct AssistantRequest {
    pub fn_id: String,
    pub question: String,
    #[serde(default)] pub history: Vec<AssistantMessage>,
    #[serde(default)] pub include: Vec<String>,
}

#[serde(rename_all = "camelCase")]
pub struct AssistantContextSummary {
    pub fn_id: String,
    pub name: String,
    pub source_included: bool,
    pub source_truncated: bool,
    pub callers: usize,
    pub callees: usize,
    pub steps: usize,
    pub included: usize,
}

#[serde(rename_all = "camelCase")]
pub struct AssistantResponse {
    pub ok: bool,
    pub answer: Option<String>,
    pub error: Option<String>,
    pub context: Option<AssistantContextSummary>,
}

pub trait AssistantBackend: Send + Sync {
    fn answer(&self, system: &str, history: &[AssistantMessage], prompt: &str)
        -> Result<String, String>;
}
```

Routes:

- `POST /api/scopes/{id}/assistant` — selected scope.
- `POST /api/assistant` — compatibility route, default scope.

Statuses:

| Case | Status | Body |
| --- | --- | --- |
| Answer | 200 | `{ok:true, answer, context}` |
| Empty question / unknown function | 400 | `{ok:false, error}` |
| No model configured | 503 | `{ok:false, error}` naming the variables |
| Backend or model failure | 502 | `{ok:false, error}` |
| Unknown or invalid scope | 404 | existing `{error}` shape |

`GET /api/health` gains `assistant: { configured: boolean }`; `ok` and `tool` are unchanged.

## Backend

The default adapter is OpenAI-compatible chat completions:

- Base URL: `FNSCOPE_LLM_BASE_URL`, default `https://api.openai.com/v1`.
- Model: `FNSCOPE_LLM_MODEL`, default `gpt-4o-mini`.
- Key precedence: `FNSCOPE_ASSISTANT_API_KEY`, `FNSCOPE_LLM_API_KEY`, `OPENAI_API_KEY`.
- A loopback base URL (`127.0.0.1`, `localhost`, `[::1]`) may omit the key; `local` is sent.
- Temperature 0.2, max 800 tokens, 60-second timeout.
- The system prompt forbids inventing callers, callees, steps or behaviour and requires a plain
  statement when the context lacks an answer.

## UI

- Floating robot button bottom-right, present only when a scope and function are selected.
- 380px panel with the selected function and scope; closes with X or Escape; non-modal.
- Context chips: source-first, caller count, callee count, step count.
- Quick prompts: explain, data flow, callers/returns.
- "Go one hop deeper" chips list direct callers (up arrow) and callees (down arrow); up to three
  neighbour sources can be included. The chips are the only way to widen the context.
- Every answer shows the server's context disclosure line.
- Setup state when healthy but no model is configured, and when an ask returns 503.
- Errors are shown verbatim with a retry action; nothing is fabricated.
- Switching function or scope clears the conversation because the context changed.

## Security and privacy

- Same-origin fetch only; the strict CSP and Host/Origin guard are unchanged.
- Source leaves the machine only when a model endpoint is configured. A local endpoint keeps it on
  the machine.
- The system prompt warns that source may contain sensitive strings; the panel says only the
  selected context is sent.
- No new file writes and no new routes beyond the two assistant routes.

## Acceptance criteria

1. The selected source is present in every prompt.
2. Immediate callers are counted and named; unrelated functions never enter the prompt.
3. A caller or callee source enters only when named in `include`, and only if direct.
4. Requesting an unknown function or an empty question returns 400 and calls no model.
5. No configured backend returns 503 and health reports `configured:false`.
6. The panel renders a setup state and never a fake answer.
7. Tests use a mock backend; the full suite needs no network or key.

## Click-away, HUD task dropdown and docked stickers (2026-12-29)

- Full assistant: `useAssistantClickAway(open, onClose)` listens for window pointerdown
  while open; clicks inside `#fnscope-assistant-dock`, the assistant toggle
  (`aria-controls="fnscope-assistant-dock"`), `[data-live-operator]`, task/watcher
  stickers and `[role="dialog"]` are ignored; any other click closes the panel.
- HUD reply footer: when `ticker.tasks` is non-empty, `HudReplySurface` renders a
  `Tasks {done}/{total}` toggle (`data-live-tasks-toggle`) controlling a scrollable
  dropdown (`data-live-tasks-dropdown`, max 200px). While an expanded reply card is
  visible the tall peek card is suppressed (`hidePeekForReply`); the peek card stays
  for collapsed/no-reply progress.
- Sticker placement: `stickerPlacementLayout` pins open-panel stickers to
  `right = panelWidth` regardless of stored horizontal offsets; closed stickers stay
  at viewport right or rightClearance. `useStickerDrag` records only `top`; legacy
  `openRight` values are ignored by `normalizeStickerPosition`.

- HUD markdown preview: `LiveOperatorReply.tsx` renders assistant reply and thread
  assistant turns through `ReactMarkdown` with `remarkGfm`, with `data-live-reply-markdown`
  and `data-live-thread-markdown` hooks; user messages stay plain pre-wrap; HUD passes
  `reply.content` to the surface and compact styling lives in `.hud-markdown`.

- Highlight scrolling: `scrollElementIntoViewInList` in `ui/src/assistant/scroll.ts`
  centers a transcript row inside `listRef` only, never scrolling ancestors; the
  workbench dock rule adds `overflow: clip`.
