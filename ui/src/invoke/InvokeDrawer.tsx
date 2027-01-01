import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Boxes, ChevronDown, FlaskConical, Loader2, Maximize2, Minimize2, Play, RotateCcw, SquareTerminal, X, Zap } from 'lucide-react';
import Badge from '../components/Badge';
import Button from '../components/Button';
import IconButton from '../components/IconButton';
import { isLiveMode, liveRunnerLabel } from './invokeMode';
import type { InvocationVisual } from './invocation';
import { jsonSummary, parseJsonText } from '../json/jsonPreview'; import { workspaceLabel } from '../scope/workspaceIdentity';
import type { FnRecord, InvokeReceiver, InvokeResponse, ScopeDescriptor } from '../types/index';
import RunStatus from '../views/RunStatus';
import JsonBlock from './JsonBlock';
import TraceOutput from './TraceOutput';
import { buildArgsTemplate, formatSignature, parameterSummary, parseArgsInput } from './args';
import type { ArgsError } from './args';
import { useInvoke } from './useInvoke';
import { PANEL_WINDOW } from '../state/panelRecovery';
import { useFloatingPanelFrame } from '../components/panelWindowChrome';
export interface InvokeDrawerProps {
  scope: ScopeDescriptor;
  fn: FnRecord;
  onClose: () => void;
  /** True when the legacy single-scope API is serving, which has its own route. */
  compatibility?: boolean;
  /** Increment from the shell to run with the current arguments (Ctrl/Cmd+Enter). */
  runSignal?: number;
  /** Wider layout for focused inspection. */
  expanded?: boolean;
  onToggleExpanded?: () => void;
  /** Shared visual replay state owned by the workspace. */
  runVisual?: InvocationVisual | null;
  onRunStart?: (fn: FnRecord) => void;
  onRunSettled?: (fn: FnRecord, response: InvokeResponse | null) => void;
  onRunReset?: () => void;
  /** Per-run override chosen by the user or `app.setInvokeMode`. */
  modeOverride?: 'simulate' | 'live' | null;
  /** Changes the per-run override from the drawer buttons. */
  onModeChange?: (mode: 'simulate' | 'live') => void;
}

type ModeTone = 'neutral' | 'ok' | 'warn';

interface ModeView {
  label: string;
  tone: ModeTone;
  runLabel: string;
  note: string;
}

/**
 * The server decides the mode; the drawer only labels it. A per-run override
 * can force simulation or ask for the live runner.
 */
function modeView(
  scope: ScopeDescriptor,
  legacy: boolean,
  override?: 'simulate' | 'live' | null
): ModeView {
  if (override === 'simulate') {
    return {
      label: 'Simulate',
      tone: 'neutral',
      runLabel: 'Simulate run',
      note: 'This run is forced to simulation; no source executes.',
    };
  }
  if (override === 'live') {
    return {
      label: 'Live',
      tone: 'ok',
      runLabel: 'Run live',
      note: 'This run asks the server for its live runner for the target language; unsupported targets fall back with the exact reason.',
    };
  }
  if (scope.invokeMode === 'node') {
    return {
      label: 'Live Node',
      tone: 'ok',
      runLabel: 'Run live',
      note: 'This scope is configured for live Node execution. The trace below is the runner\u2019s real response.',
    };
  }
  if (scope.invokeMode === 'python') {
    return {
      label: 'Live Python',
      tone: 'ok',
      runLabel: 'Run live',
      note: 'This scope runs the function in a separate Python process with a stripped environment, a hard time limit and output caps. It is not a filesystem or network sandbox.',
    };
  }
  if (scope.invokeMode === 'go') {
    return {
      label: 'Live Go',
      tone: 'ok',
      runLabel: 'Run live',
      note: 'This scope runs an exported free function in a generated Go harness. Primitive parameters only; methods and complex types fall back with an exact reason.',
    };
  }
  if (scope.invokeMode === 'rust') {
    return {
      label: 'Live Rust',
      tone: 'ok',
      runLabel: 'Run live',
      note: 'This scope runs a public, synchronous, non-generic Rust function through a generated crate. Simple primitive, String and &str parameters only; unsupported signatures fall back with the exact reason.',
    };
  }
  if (scope.invokeMode === 'simulate') {
    return {
      label: 'Simulate',
      tone: 'neutral',
      runLabel: 'Simulate run',
      note: 'This scope is simulate-only. No source executes, and every response is labelled simulated.',
    };
  }
  return {
    label: legacy ? 'Legacy API' : 'Mode unknown',
    tone: 'warn',
    runLabel: 'Run function',
    note: legacy
      ? 'The legacy single-scope API does not report an invoke mode; the response is shown exactly as returned.'
      : 'The server did not report an invoke mode, so the drawer cannot promise a live run.',
  };
}

function invokeRoute(scope: ScopeDescriptor, legacy: boolean): string {
  if (legacy) return 'POST /api/invoke';
  return `POST /api/scopes/${encodeURIComponent(scope.id)}/invoke`;
}

/** One function's saved draft; the receiver text never leaves this browser. */
interface DrawerDraft {
  text: string;
  receiverOpen: boolean;
  receiverClass: string;
  receiverText: string;
}

/** Drafts are keyed by scope and function so switching targets never mixes args. */
function draftKey(scope: ScopeDescriptor, fn: FnRecord): string {
  return `fnscope-invoke-draft:${scope.id}:${fn.id}`;
}

/** Read a draft defensively; storage can be unavailable or hold old shapes. */
function loadDraft(key: string): DrawerDraft | null {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return null;
    const value = parsed as Partial<DrawerDraft>;
    return {
      text: typeof value.text === 'string' ? value.text : '',
      receiverOpen: value.receiverOpen === true,
      receiverClass: typeof value.receiverClass === 'string' ? value.receiverClass : '',
      receiverText: typeof value.receiverText === 'string' ? value.receiverText : '',
    };
  } catch {
    return null;
  }
}

/** Persist quietly: a blocked or full store must not break the drawer. */
function saveDraft(key: string, draft: DrawerDraft): void {
  try {
    window.localStorage.setItem(key, JSON.stringify(draft));
  } catch {
    // Ignore quota and privacy-mode failures.
  }
}

/** Drop a draft after a reset so the next open starts clean. */
function clearDraft(key: string): void {
  try {
    window.localStorage.removeItem(key);
  } catch {
    // Ignore storage failures.
  }
}

/** Real arguments in, real InvokeResponse out; nothing is timed or faked here. */
export default function InvokeDrawer({
  scope,
  fn,
  onClose,
  compatibility = false,
  runSignal,
  expanded = false,
  onToggleExpanded,
  runVisual = null,
  onRunStart,
  onRunSettled,
  onRunReset,
  modeOverride = null,
  onModeChange,
}: InvokeDrawerProps) {
  const floatingFrame = useFloatingPanelFrame();
  const hideWindowChrome = PANEL_WINDOW === 'inspector' || floatingFrame;
  const legacy = compatibility || Boolean(scope.compatibility);
  const mode = modeView(scope, legacy, modeOverride);
  const effectiveMode =
    modeOverride ?? (scope.invokeMode === 'simulate' ? 'simulate' : 'live');
  const route = invokeRoute(scope, legacy);
  const template = useMemo(() => buildArgsTemplate(fn), [fn]);
  const summary = useMemo(() => parameterSummary(fn.parameters), [fn.parameters]);
  const signature = useMemo(() => formatSignature(fn), [fn]);

  const [text, setText] = useState(template.text);
  const [error, setError] = useState<ArgsError | null>(null);
  const [receiverOpen, setReceiverOpen] = useState(false);
  const [receiverClass, setReceiverClass] = useState('');
  const [receiverText, setReceiverText] = useState('');
  const [receiverError, setReceiverError] = useState<string | null>(null);
  const { outcome, running, run, reset } = useInvoke(
    scope,
    fn,
    modeOverride === 'live' ? true : modeOverride === 'simulate' ? false : undefined
  );
  const currentDraftKey = useRef<string | null>(null);

  // A new function or scope owns a saved draft; falling back to the template
  // keeps the first run one click away. A discovered owning class fills the
  // receiver automatically, so bare method targets run without retyping it.
  useEffect(() => {
    const key = draftKey(scope, fn);
    currentDraftKey.current = key;
    const saved = loadDraft(key);
    const autoClass = fn.className ?? '';
    setText(saved?.text || template.text);
    setError(null);
    setReceiverOpen(saved?.receiverOpen ?? Boolean(autoClass));
    setReceiverClass(saved?.receiverClass || autoClass);
    setReceiverText(saved?.receiverText ?? '');
    setReceiverError(null);
  }, [template, fn, scope.id]);

  // Persist each keystroke for this function only; the key guard prevents an
  // in-flight change from writing one function's draft under another's key.
  useEffect(() => {
    const key = currentDraftKey.current;
    if (!key || key !== draftKey(scope, fn)) return;
    saveDraft(key, { text, receiverOpen, receiverClass, receiverText });
  }, [text, receiverOpen, receiverClass, receiverText, scope.id, fn]);

  const handleChange = useCallback((next: string) => {
    setText(next);
    setError(null);
  }, []);

  const handleReceiverChange = useCallback((next: string) => {
    setReceiverText(next);
    setReceiverError(null);
  }, []);

  const handleRun = useCallback(async () => {
    if (running) return;
    const parsed = parseArgsInput(text);
    if (!parsed.ok) {
      setError(parsed.error);
      return;
    }

    let receiver: InvokeReceiver | undefined;
    if (receiverOpen) {
      const className = receiverClass.trim();
      const rawReceiver = receiverText.trim();
      let receiverArgs: unknown;
      if (rawReceiver) {
        try {
          receiverArgs = JSON.parse(rawReceiver);
        } catch (parseError) {
          const message = parseError instanceof Error ? parseError.message : String(parseError);
          setReceiverError(`Invalid receiver JSON: ${message}`);
          return;
        }
      }
      if (className || receiverArgs !== undefined) {
        receiver = { className: className || undefined, receiverArgs };
      }
    }

    setError(null);
    setReceiverError(null);
    onRunStart?.(fn);
    const response = await run(parsed.value, receiver);
    onRunSettled?.(fn, response);
  }, [
    running,
    text,
    receiverOpen,
    receiverClass,
    receiverText,
    run,
    fn,
    onRunStart,
    onRunSettled,
  ]);

  const handleReset = useCallback(() => {
    clearDraft(draftKey(scope, fn));
    setText(template.text);
    setError(null);
    setReceiverOpen(false);
    setReceiverClass(fn.className ?? '');
    setReceiverText('');
    setReceiverError(null);
    reset();
    onRunReset?.();
  }, [template, fn, scope, reset, onRunReset]);

  const handleKeyDown = useCallback(
    (event: React.KeyboardEvent<HTMLDivElement>) => {
      if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
        event.preventDefault();
        event.stopPropagation();
        void handleRun();
      }
    },
    [handleRun]
  );

  // The shell can request a run while focus sits outside the drawer; ignore the
  // initial mount value so opening the drawer never fires a request by itself.
  const lastRunSignal = useRef(runSignal);
  useEffect(() => {
    if (runSignal === undefined || runSignal === lastRunSignal.current) return;
    lastRunSignal.current = runSignal;
    void handleRun();
  }, [runSignal, handleRun]);

  const runDisabled = running || !scope.available;
  const runTitle = !scope.available
    ? 'This scope is unavailable'
    : running
      ? 'A request is already in flight'
      : scope.invokeMode === 'simulate'
        ? 'Send the real invoke request; the server returns a simulated trace'
        : isLiveMode(scope.invokeMode)
          ? `Execute the function in the scope\u2019s ${liveRunnerLabel(scope.invokeMode)} runner`
          : 'Send the invoke request';

  const liveTitle = isLiveMode(scope.invokeMode)
    ? `This scope executes the function in its ${liveRunnerLabel(scope.invokeMode)} runtime.`
    : scope.invokeMode === 'simulate'
      ? 'This scope is simulate-only; the server never executes source, so a live run is not available.'
      : 'The server did not report an invoke mode; live execution cannot be promised.';
  const simulateTitle =
    scope.invokeMode === 'simulate'
      ? 'The server returns a simulated trace for this scope.'
      : isLiveMode(scope.invokeMode)
        ? 'This scope runs live source; the server does not offer a separate simulation route.'
        : 'The server did not report an invoke mode; simulation cannot be promised.';

  const receiverPreview = receiverText.trim();
  let receiverShape = receiverClass || 'none';
  if (receiverPreview) {
    const parsed = parseJsonText(receiverPreview);
    receiverShape = `${receiverClass || 'receiver'} \u00b7 ${
      parsed.ok ? jsonSummary(parsed.value) : 'invalid JSON'
    }`;
  }

  const activeStepId =
    runVisual && runVisual.fnId === fn.id && runVisual.stepIndex >= 0
      ? runVisual.stepIds[runVisual.stepIndex]
      : undefined;

  return (
    <div className="flex h-full min-h-0 flex-col" onKeyDown={handleKeyDown}>
      <div className="shrink-0 border-b border-line px-3 pb-2">
        <div className="flex h-10 items-center justify-between gap-1">
          <div className="flex min-w-0 items-center gap-2">
            <SquareTerminal className="h-4 w-4 shrink-0 text-accent" aria-hidden="true" />
            <span className="truncate text-[14px] font-medium text-ink">Invoke sandbox</span>
            <span title={mode.note}>
              <Badge tone={mode.tone}>{mode.label}</Badge>
            </span>
          </div>
          <div className="flex shrink-0 items-center gap-0.5">
            {onToggleExpanded && !hideWindowChrome ? (
              <IconButton
                label={expanded ? 'Collapse invoke sandbox' : 'Expand invoke sandbox'}
                size="sm"
                active={expanded}
                onClick={onToggleExpanded}
                title={expanded ? 'Collapse invoke sandbox' : 'Expand invoke sandbox'}
              >
                {expanded ? (
                  <Minimize2 className="h-3.5 w-3.5" aria-hidden="true" />
                ) : (
                  <Maximize2 className="h-3.5 w-3.5" aria-hidden="true" />
                )}
              </IconButton>
            ) : null}
            {hideWindowChrome ? null : <IconButton label="Close invoke sandbox" size="sm" onClick={onClose}>
              <X className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>}
          </div>
        </div>

        <div className="flex min-w-0 items-baseline gap-1.5">
          <span className="truncate font-mono text-[13.5px] text-ink" title={signature}>
            {fn.name}()
          </span>
          <span className="shrink-0 font-mono text-[10.5px] text-faint">
            {fn.runtime || 'runtime unknown'}
          </span>
        </div>
        <p
          className="truncate font-mono text-[11px] text-muted"
          title={`${workspaceLabel(scope)} \u00b7 ${fn.module} \u00b7 ${route}`}
        >
          {workspaceLabel(scope)} {'\u00b7'} {fn.module}
        </p>
      </div>

      <div className="min-h-0 flex-1 space-y-2.5 overflow-y-auto p-3">
        <div
          role="group"
          aria-label="Run mode"
          className="flex items-center gap-1 rounded-md border border-line bg-bg p-0.5"
        >
          <span title={simulateTitle} className="flex-1">
            <button
              type="button"
              disabled={legacy}
              aria-pressed={effectiveMode === 'simulate'}
              title={simulateTitle}
              onClick={() => onModeChange?.('simulate')}
              className={`flex w-full items-center justify-center gap-1 rounded px-2 py-1 text-[12px] transition-colors ${
                effectiveMode === 'simulate'
                  ? 'bg-active text-ink shadow-sm'
                  : 'text-faint hover:text-ink'
              } ${legacy ? 'cursor-not-allowed opacity-50' : ''}`}
            >
              <FlaskConical className="h-3 w-3" aria-hidden="true" />
              Simulate
            </button>
          </span>
          <span title={liveTitle} className="flex-1">
            <button
              type="button"
              disabled={legacy}
              aria-pressed={effectiveMode === 'live'}
              title={liveTitle}
              onClick={() => onModeChange?.('live')}
              className={`flex w-full items-center justify-center gap-1 rounded px-2 py-1 text-[12px] transition-colors ${
                effectiveMode === 'live'
                  ? 'bg-active text-ink shadow-sm'
                  : 'text-faint hover:text-ink'
              } ${legacy ? 'cursor-not-allowed opacity-50' : ''}`}
            >
              <Zap className="h-3 w-3" aria-hidden="true" />
              {isLiveMode(scope.invokeMode)
                ? liveRunnerLabel(scope.invokeMode)
                : 'Live'}
            </button>
          </span>
        </div>

        {effectiveMode === 'live' ? (
          <p className="text-[10.5px] leading-4 text-faint">
            The server picks a live runner for the target language. Bounded process by default;
            set FNSCOPE_SANDBOX=docker for container isolation.
          </p>
        ) : null}

        <JsonBlock
          label="Arguments"
          text={text}
          onChange={handleChange}
          error={error}
          rows={expanded ? 6 : 4}
          maxPreviewHeight={expanded ? 220 : 110}
          hint={summary}
        />

        <div className="rounded-md border border-line bg-bg">
          <button
            type="button"
            aria-expanded={receiverOpen}
            aria-controls="invoke-receiver"
            onClick={() => setReceiverOpen((open) => !open)}
            className="flex w-full items-center justify-between gap-2 px-2.5 py-1.5 text-left text-[12px] text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <span className="inline-flex min-w-0 items-center gap-1.5">
              <Boxes className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              <span className="shrink-0">Receiver</span>
              <span className="truncate font-mono text-[10.5px] text-faint">{receiverShape}</span>
            </span>
            <ChevronDown
              className={`h-3.5 w-3.5 shrink-0 transition-transform ${receiverOpen ? 'rotate-180' : ''}`}
              aria-hidden="true"
            />
          </button>
          {receiverOpen ? (
            <div id="invoke-receiver" className="space-y-2 border-t border-line px-2.5 py-2">
              <label
                className="block text-[10.5px] font-medium uppercase tracking-[0.12em] text-faint"
                htmlFor="receiver-class"
              >
                Class name
              </label>
              <input
                id="receiver-class"
                value={receiverClass}
                onChange={(event) => {
                  setReceiverClass(event.target.value);
                  setReceiverError(null);
                }}
                placeholder="Calculator"
                spellCheck={false}
                className="w-full rounded border border-line bg-surface px-2 py-1 font-mono text-[12px] text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              />
              <JsonBlock
                label="Constructor"
                text={receiverText}
                onChange={handleReceiverChange}
                error={receiverError ? { message: receiverError, position: null } : null}
                rows={expanded ? 5 : 3}
                maxPreviewHeight={expanded ? 160 : 90}
                hint="Leave blank to construct with no arguments."
              />
            </div>
          ) : null}
        </div>

        <div className="flex gap-2">
          <Button
            variant="primary"
            block
            onClick={() => void handleRun()}
            disabled={runDisabled}
            title={`${runTitle} (Ctrl/Cmd+Enter)`}
          >
            {running ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
            ) : (
              <Play className="h-3.5 w-3.5" aria-hidden="true" />
            )}
            {running ? 'Running\u2026' : mode.runLabel}
          </Button>
          <Button
            variant="secondary"
            onClick={handleReset}
            title="Restore the manifest template, receiver and clear the trace"
          >
            <RotateCcw className="h-3 w-3" aria-hidden="true" />
            Reset
          </Button>
        </div>

        <RunStatus run={runVisual} fn={fn} />

        <div>
          <div className="mb-1.5 flex items-center justify-between gap-2">
            <span className="text-[10.5px] font-medium uppercase tracking-[0.12em] text-muted">
              Trace
            </span>
            <span className="truncate font-mono text-[10.5px] text-faint" title={route}>
              {route}
            </span>
          </div>
          <TraceOutput
            scope={scope}
            fn={fn}
            outcome={outcome}
            route={route}
            onRetry={() => void handleRun()}
            activeStepId={activeStepId}
          />
        </div>
      </div>
    </div>
  );
}
