# PRD-TRD — assistant UI upgrade + Blueprint Issues modal

## Goal

Upgrade the assistant drawer/window to the reference mockups' calm, borderless action stream
while keeping FN Scope's warm dark graphite + amber tokens and every locked view/contract.
Add the server-owned Blueprint inspection model, the centered Blueprint Issues modal
(auto-fix / annotate / dismiss / re-check) and structured OpenCode tool observations.

## Non-goals

- No palette change, no new `ViewId`, no `ScreenSnapshot` mutation.
- No new failure buckets beyond the five deterministic checks.
- No agent resolve/dismiss/edit authority; no Change Blueprint bypass.
- No watcher/main session isolation change (D-75 stays as implemented).

## Behavioral spec

### 1. Header, session pill popover, flattened Blueprint strip

1. Single-line header: amber outline operator mark + untruncated `{target} · {project} ▾`
   (`target` is `fn.name()` when a function is focused, else `Project`/scope label).
2. Right controls: one pill button `● {engine} · {mode} · {count} ▾` where `count` is the
   loaded session count (hidden when zero), then `⋯` (opens the same popover), detach `↗`
   (pop-out when available, else float) and close `×`. Inside a detached panel window the
   detach/pop-out action is hidden and `×` closes the native window.
3. Popover anchored below the pill, right-aligned, closed by Esc/outside click:
   - `ENGINE`: engine display name, live/offline chip (`engineInfo.engine.available`) and
     `v{version}` from the descriptor.
   - `MODE`: segmented `MCP | Both | CLI | Code`. Active = `aiSettings.toolMode`. Click calls
     `saveToolMode(mode)`; when `toolModeEnvOverride` is true the switch is disabled and
     `toolModeEnvOverrideNote` is shown.
   - `SESSION`: full copyable external session id (or "No engine session yet") and
     `Open trace & logs ›` which opens the existing session log modal.
   - `SESSIONS (N)`: default first 3 rows (orchestrator `main` first, then newest), amber left
     tick on the active viewed session, relative updated time, `View all (N) ›` opens the
     existing all-sessions strip. Selecting a row switches the read-only viewer; selecting the
     orchestrator row returns to the main thread.
   - Footer icon-label buttons: `Clear`, `Export` (toggles inline MD/JSON choices), `Dock`
     (shown when floating/popped out; docked shows disabled "Docked"), `Settings`.
4. Flattened Blueprint strip: full-width hairline row (no inner rounded card). Left:
   amber shield + `Blueprint · {status} · {steps} steps · {callers} callers`; right quiet
   `Inspect →`. Clicking calls `runInspection()` and opens the modal. `status` is `Not run`,
   `Inspecting…`, `N issues` (or `N issue`), or `Ready`.

### 2. Blueprint Issues modal

1. Dismissible modal shell (`BlueprintIssuesModal.tsx`): focus trap via `useFocusTrap`, `×`
   close, Esc closes, backdrop click closes; all blocked while a re-check, fix or annotation
   batch is in flight (`busy`). Opening never triggers a page refresh.
2. Header: shield icon, title `Blueprint Issues`, subtitle `{target} · {project}`, summary chip
   `{N} issues · {X} auto-fixable · {Y} need review`, `Re-check` button, `×`.
3. Tabs: `All (N)`, `Errors (n)`, `Warnings (n)`, `Info (n)` filtering the list; right toggle
   `Select all auto-fixable`.
4. Sections:
   - `AUTO-FIXABLE (n)`: checkbox per row (selected by default when the modal opens/resets),
     severity chip, bold title, monospace target suffix, detail line, per-row `Fix` button
     (applies that issue immediately via the fix route, then refreshes inspection + rescans).
   - `NEEDS REVIEW / ANNOTATION (n)`: checkbox, severity chip, title, target, detail,
     per-row `+ Create Annotation` (when not already created), `Dismiss` on `info` rows
     (session-local hide).
5. Sticky footer: left `{x} auto-fix selected · {y} annotations queued` and `Close`; right
   `Create Annotations (y)` and primary amber `Apply Auto-Fixes (x)`.
6. After either action the modal re-reads the inspection (`runInspection`) and the panel strip
   updates live from the shared provider state.

### 3. Backend contract (additive, contract §59, store schema 30)

- `AnnotationAnchor { afterStep?, field?, lineRange? }`, `AnnotationLineRange { start, end }`;
  `Annotation` gains `anchor?` and `authorKind` (`user` | `agent`).
- `BlueprintInspection { issues, checked, unreviewedChanges, activeAnnotations }`;
  `BlueprintIssue { id, rule, severity, title, detail, targetKind, targetId, targetName?,
  anchor?, autoFixable, patch? }`.
- `POST /api/scopes/{id}/blueprint/inspect` → `BlueprintInspection`.
- `POST /api/scopes/{id}/blueprint/inspect/fix { issueIds }` → `{ inspection, applied, skipped }`.
- `POST /api/scopes/{id}/blueprint/inspect/annotations { issueIds }` →
  `{ annotations, skipped, inspection }`.
- Agent tool `workspace.inspectBlueprint` (read-only, plan mode + annotation turn allowed);
  `annotation.note` accepts optional `anchor` / afterStep / field / lineRange.
- OpenCode native tool observations emit structured JSON for file changes, shell runs and
  searches; native labels read `Read`/`Edit`/`Write`/`Patch`/`Grep`.

### 4. Action stream, tool coloring, grouping

1. Routine rows drop the green `✓` (only failures get a crimson icon, approvals the shield,
   working a spinner/amber dot); `Run read`→`Read`, `Run edit`→`Edit`, `Run write`→`Write`,
   `Run grep`→`Grep`, `Run` stripped generally. Verbs in `--muted`, targets in `--ink`,
   inline flags (`offset=`, `limit=`) in `--faint`, right-aligned fixed-width tabular durations.
   Duration formatting: `<1s` → one decimal (`0.4s`), `<10s` → one decimal (`4.2s`), `>=10s` →
   integer seconds; suppressed entirely for Thought rows `<= 1s`.
2. Group header: borderless button with `Ran N commands · M searches · K failed · Read N file ·
   Edited N file · Wrote N file ▾` and right-aligned group duration; click toggles rows.
3. Thought rows: compact muted `Thought` + summary, hairline left border; streaming detail kept
   in a bounded scroller; clicking expands the full thought.
4. File edit cards: consecutive file-change steps inside a group collapse into one thin card.
   Each file row shows a type badge (`TS`, `TSX`, `JS`, `RS`, `MD`, …), dim directory + bold
   filename, amber `NEW` badge for created files, `+N`/`-N`, `...` and `↕` toggle. The expanded
   diff is a recessed code surface with old/new line-number gutters, thin red/green left bars,
   soft line washes and token-level highlights computed by LCS over word tokens.
5. Shell / search / test blocks:
   - Search rows show `Grep`, dim scope, monospace pattern and a neutral match-count pill; the
     row toggles indented hits (`path` taupe + amber line number + text).
   - Failed commands show a crimson `Exit N` pill and a concise indented error line; successful
     commands show no exit pill and hide trivial one-line output toggles.
   - Test-runner commands (`npm test`, `node --test`, `vitest`, `jest`, `pytest`, `cargo test`)
     render a thin bordered card: terminal icon + command, `{p} passed` emerald pill,
     `{f} failed` crimson pill, duration, a collapsed PowerShell stderr-wrapper row
     (`▸ PowerShell stderr wrapper collapsed · NativeCommandError (N lines)`), emerald passing
     rows with durations and a crimson left-gutter failure block with expected/received detail.

### 5. Composer, GO DEEPER, jump button, status strip, responsive

1. `.assistant-col` centers transcript + `GO DEEPER` + composer; on containers `>= 900px` its
   max width is `62%` (min 520px). On narrow/docked it is full width.
2. Floating `↓` button appears centered in its own zero-height slot above `GO DEEPER` only when
   the user is scrolled away from the bottom; clicking re-pins (`stickToBottom = true`) and
   scrolls to bottom. Streaming growth follows via `ResizeObserver` only while pinned.
3. Composer: subtle centered top resize handle (`h-1 w-10`), single-line context row
   (`Hospitality`, `Focus: applyToFranchise() ×`, `@`), tight input, bottom toolbar with model
   pill, `Build`/`Plan`, `Full`/`Limited`, compact matte amber `↑` send button. Floating HUD
   reuses the same component with its existing controls.
4. Bottom live status strip (full width, top hairline): left `● {live label}` (or `Ready`),
   `Move to background` button while busy (closes the dock without stopping the run) and
   `CTRL` `B` keycaps. The strip never repeats `invoke: {mode}` or the Live Operator toggle;
   those controls live only in the bottom workspace status bar (`ProvenanceStrip`).
5. Wide/detached (`container >= 900px`): left rail (`236px` default; drag-resizable 200–420px
   from its right-edge separator `data-assistant-rail-resizer`, ArrowLeft/ArrowRight 24px steps,
   double-click resets to 236px, viewport-clamped to keep 280px for the transcript and persisted
   in `fnscope.assistantSideRailWidth`) with Tasks, Watchers and Blueprint
   State cards; inline stickers hidden. Each card has a bounded max height (Tasks `196px`,
   Watchers `204px`, Blueprint `212px`), a fixed header, and an internal scroller with hidden
   scrollbars plus a short animated up/down arrow hint (disabled under `prefers-reduced-motion`)
   shown only when more content exists in that direction; the Blueprint `Inspect Blueprint`
   button stays pinned outside the scroller so it is always visible. The Watchers card lists
   only enabled watchers, keeps the `{enabled}/{total}` header count, shows `No enabled
   watchers` plus the enable hint when none are enabled, and when any are off shows a clickable
   Eye hint (`{N} off · open Watchers to enable`) and the header Eye button to open the
   Watchers workspace and enable them. The rail stays full height and scrolls itself with a
   hidden scrollbar on very short viewports. Narrow: sticker bar at the top of the panel (no
   overlap with transcript); docked edge stickers stay on the divider beside the panel.

### 6. Scroll chaining

Nested scrollable blocks inside the Assistant thread/panel (thought detail, `code.run`
input/result/logs/raw JSON, tool observations, shell output/live tail, file diffs, orchestrator
cards, Live Operator thread/tasks/HUD, Tasks sticker, session list and side rail) never trap
wheel/trackpad input at their top/bottom boundary: scrolling immediately continues on the
parent Assistant thread without moving the pointer or losing focus, including while a block is
hovered or focused and when a block is too short to overflow. These scrollers use
`overflow-auto`/`overflow-y-auto` with the default `overscroll-behavior: auto` (no
`overscroll-contain`) and no wheel handlers that call `preventDefault`/`stopPropagation`.
The Blueprint Issues modal body is the single intentional exception: as a modal overlay it
keeps `overscroll-contain` so scrolling its issue list never moves the panel behind the dialog.

## Interfaces (UI)

```ts
// ui/src/assistant/streamFormat.ts (pure)
export function formatDuration(ms: number | undefined): string;
export function normalizeToolVerb(label: string): { verb: string; target: string; flags: string[] };
export function summarizeGroup(steps: readonly ScopeEventStep[]): GroupSummary;
export interface DiffRow { type: 'context'|'add'|'del'|'hunk'; oldLine?: number; newLine?: number; text: string; segments?: DiffSegment[] }
export function parseUnifiedDiff(diff: string): DiffRow[];
export function tokenSegments(before: string, after: string): { removed: DiffSegment[]; added: DiffSegment[] };
export function parseSearchRun(step: ScopeEventStep): SearchRun | null;
export function parseTestOutput(output: string): TestOutputModel;
export function parseShellRun(step: ScopeEventStep): ShellRunView;
export function isTestCommand(command: string): boolean;
export function fileTypeBadge(path: string): string;
export function isNewFileChange(file: ScopeFileChange): boolean;
export function shouldShowThoughtDuration(ms: number | undefined): boolean;

// ui/src/assistant/header.ts (pure)
export function sessionPillSummary(input: { engineName: string; mode: string; sessionCount: number }): string;
export function blueprintStripSummary(input: { inspection: BlueprintInspection | null; inspecting: boolean; error: string | null; steps: number; callers: number }): { status: string; metric: string; label: string };
export function toolModeOrder(): ToolMode[]; // ['mcp','both','cli','code']
export function relativeSessionTime(iso: string, nowMs: number): string;

// ui/src/lib/blueprintInspect.ts (pure)
export function normalizeBlueprintInspection(value: unknown): BlueprintInspection;
export function isAutoFixableIssue(issue: BlueprintIssue): boolean;
export function inspectionCounts(issues: readonly BlueprintIssue[]): { errors: number; warnings: number; info: number; autoFixable: number; needReview: number };
export function filterInspectionIssues(issues, filter: 'all'|'error'|'warning'|'info'): BlueprintIssue[];
export function issueTargetLabel(issue: BlueprintIssue): string;
```

## Edge cases

- Scope/compatibility scopes: Inspect route is `404`/unsupported; the strip shows `Not run` and
  Inspect opens the modal with a clear "inspection is unavailable for this scope" message; no
  fabricated issues.
- A partial patch failure in the fix route leaves successful fixes applied and reports the
  refreshed inspection; the UI shows a toast and never claims failure as success.
- Creating annotations twice for the same issue skips active duplicates without error.
- A read-only/watcher viewer has no composer; the Blueprint modal is a human UI action and
  still creates `agent`-authored notes only through the dedicated route.
- Empty tool groups, zero-duration steps, missing exit codes and CRLF/ANSI output never crash
  the parsers; unknown test output falls back to a plain shell output block.
- `prefers-reduced-motion`: all new transitions/animations use motion-reduce or the global
  reduced-motion rule.

## Tests

- UI (`ui/scripts/test-lib.mjs`): pure helpers above (durations, verb normalization, diff/token
  LCS, test/shell/search parsers, file badges/new-file detection, headers, inspection
  normalizer/filters/counts), source invariants (header popover, modal a11y/busy close guard,
  no green routine check, sticker rail classes, reduced motion, composer max-width CSS,
  nested assistant scroll blocks chain wheel/trackpad input with no wheel listeners and only
  the Blueprint Issues modal retaining `overscroll-contain`), API route + normalizer tests.
- Rust: `fnscope-core` inspect builder (five checks, patches, determinism, counts);
  `fnscope-store` schema 30 migration + anchor/author_kind round trip + annotation note
  creation; `fnscope-server` opencode native observation enrichment/labels, inspect/fix/
  annotations routes (or function-level handler tests), catalog/permission/plan visibility
  for `workspace.inspectBlueprint`, watcher checks still pass.
- Gates listed in IMPL; surface rebuild + visual checks at docked ~520px and detached
  ~1440px, plus modal open/fix/annotate/close.

## Out of scope

A palette redesign, canvas view changes, watcher orchestration changes, release tags.

## Detached assistant footer addendum (2027-01-01)

- Detached Assistant windows now render the shared minimal `DetachedWindowStatusBar` at the
  bottom (workspace identity, current window title, and tabs for other open detached windows
  with focus shortcut hints). It never repeats main-only status controls (Live Operator,
  invoke mode, Source Control, Workspace, API workspace trigger); those remain on the main
  window's `ProvenanceStrip`. `AssistantPanel.tsx` is unchanged. Detached Assistant hides the
  File/Edit/View menu bar on Windows/Linux; macOS shares its global NSApp menu.
