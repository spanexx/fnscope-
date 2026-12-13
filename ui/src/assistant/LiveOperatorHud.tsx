import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import {
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronUp,
  Loader2,
  Mic,
  MicOff,
  Send,
  ShieldAlert,
  Volume2,
  VolumeX,
  XCircle,
} from 'lucide-react';
import {
  COMPOSER_EXPANDED_ROWS,
  COMPOSER_LINE_HEIGHT,
  COMPOSER_MAX_ROWS,
  COMPOSER_PADDING_Y,
  HUD_SIZE,
  clampHudPosition,
  composerContentHeight,
  composerRows,
  composerWide,
  defaultHudPosition,
  hudPresentationText,
  hudVisible,
  isHudDrag,
  latestReply,
  latestReplySeq,
  pendingChips,
  showsComposerToggle,
  type HudPoint,
} from './hud';
import {
  COMPLETION_HOLD_MS,
  deriveLiveStatus,
  liveStatusVisible,
  type LiveStatus,
} from './liveStatus';
import { useAssistant } from './AssistantProvider';
import OperatorMark from '../components/OperatorMark';

export interface LiveOperatorHudProps {
  /** App owns the toggle; false renders nothing at all. */
  enabled: boolean;
  /** Saved pointer-up position; null means the bottom-right default. */
  position: HudPoint | null;
  onPositionChange(position: HudPoint): void;
  /** Opens the full assistant drawer at the latest reply; never focuses a terminal. */
  onExpand(seq: number | null): void;
  /** The full assistant drawer owns the screen; the floating surface hides. */
  drawerOpen?: boolean;
}

interface Gesture {
  pointerId: number;
  startX: number;
  startY: number;
  origin: HudPoint;
  moved: boolean;
}

/** Browser viewport in CSS pixels; a fixed fallback keeps SSR import safe. */
function viewportSize(): { width: number; height: number } {
  if (typeof window === 'undefined') return { width: 1024, height: 768 };
  return { width: window.innerWidth, height: window.innerHeight };
}

/** One icon that matches the live phase, reused by the ticker and the badge. */
function StatusIcon({ status }: { status: LiveStatus }) {
  if (status.phase === 'approval') {
    return <ShieldAlert className="h-3 w-3 shrink-0 text-warn" aria-hidden="true" />;
  }
  if (status.phase === 'issues') {
    return <XCircle className="h-3 w-3 shrink-0 text-err" aria-hidden="true" />;
  }
  if (status.sealed) {
    return <Check className="h-3 w-3 shrink-0 text-ok" aria-hidden="true" />;
  }
  return <Loader2 className="h-3 w-3 shrink-0 animate-spin text-accent motion-reduce:animate-none" aria-hidden="true" />;
}

/** One task row in the mini-peek, identical to the drawer's checklist. */
function PeekTask({ task }: { task: NonNullable<LiveStatus['tasks']>[number] }) {
  return (
    <li className="flex min-w-0 items-start gap-1.5 text-[12px] leading-[1.5]">
      {task.status === 'completed' ? (
        <Check className="mt-0.5 h-3 w-3 shrink-0 text-ok" aria-hidden="true" />
      ) : task.status === 'in_progress' ? (
        <Loader2 className="mt-0.5 h-3 w-3 shrink-0 animate-spin text-accent motion-reduce:animate-none" aria-hidden="true" />
      ) : (
        <span className="mt-[5px] h-2 w-2 shrink-0 rounded-sm border border-faint" aria-hidden="true" />
      )}
      <span className={task.status === 'completed' ? 'min-w-0 break-words text-faint line-through' : 'min-w-0 break-words text-muted'}>
        {task.title}
      </span>
    </li>
  );
}

/**
 * Minimized, draggable Live Operator. It reads the one shared assistant runtime,
 * so a reply or consent chip started here appears unchanged in the drawer. The
 * live ticker is a pure projection of the same events the drawer renders.
 */
export default function LiveOperatorHud({
  enabled,
  position,
  onPositionChange,
  onExpand,
  drawerOpen = false,
}: LiveOperatorHudProps) {
  const assistant = useAssistant();
  const [expanded, setExpanded] = useState(false);
  const [inputExpanded, setInputExpanded] = useState(false);
  const [rows, setRows] = useState(1);
  const [contentRows, setContentRows] = useState(1);
  const [peekOpen, setPeekOpen] = useState(false);
  const [viewport, setViewport] = useState(viewportSize);
  const [dragPos, setDragPos] = useState<HudPoint | null>(null);
  const [dismissedId, setDismissedId] = useState<number | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const dragRef = useRef<Gesture | null>(null);
  const detachRef = useRef<(() => void) | null>(null);
  const viewportRef = useRef(viewport);
  const suppressClickRef = useRef(false);
  viewportRef.current = viewport;

  // Opening the full drawer ends the compact session. The next time the icon
  // appears it is collapsed, not the bar that opened the drawer.
  useEffect(() => {
    if (drawerOpen) setExpanded(false);
  }, [drawerOpen]);

  const saved = position ? clampHudPosition(position, viewport) : defaultHudPosition(viewport);
  const shown = dragPos ?? saved;
  const wide = composerWide(assistant.question, rows);
  const barWidth = Math.min(wide ? 520 : 380, Math.max(280, viewport.width - 64));
  const alignRight = shown.x + HUD_SIZE + 8 + barWidth > viewport.width;
  const floatBelow = shown.y < 220;
  const reply = latestReply(assistant.turns);
  const chips = reply?.actions ?? [];
  const pending = pendingChips(reply);
  const showReply = Boolean(expanded && reply && dismissedId !== reply.id);
  const replyText = showReply && reply ? hudPresentationText(reply.content) : '';

  // One clock for the whole surface: a second while a turn is open, one wake-up
  // for the six-second completion hold, and no timers when idle.
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    setNow(Date.now());
  }, [assistant.turns]);
  const live = deriveLiveStatus(assistant.turns, now);
  const liveVisible = liveStatusVisible(live, now);
  const ticker = liveVisible ? live : null;
  const ticking = Boolean(ticker);
  const sealed = ticker?.sealed === true;
  const sealedAt = ticker?.sealedAt ?? null;
  useEffect(() => {
    if (!ticking) return;
    if (sealed) {
      if (sealedAt === null) return;
      const delay = Math.max(0, sealedAt + COMPLETION_HOLD_MS - Date.now()) + 100;
      const timer = window.setTimeout(() => setNow(Date.now()), delay);
      return () => window.clearTimeout(timer);
    }
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [ticking, sealed, sealedAt]);

  useEffect(() => {
    if (!ticker) setPeekOpen(false);
  }, [ticker === null]);

  useEffect(() => {
    const onResize = () => setViewport(viewportSize());
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  useEffect(() => () => detachRef.current?.(), []);

  useEffect(() => {
    if (!expanded) return;
    const frame = window.requestAnimationFrame(() => textareaRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [expanded]);

  // Grow the textarea with its content: one row at rest, six before scrolling,
  // sixteen when the explicit expand toggle is on. `scrollHeight` includes the
  // composer's vertical padding, which must not count as a text line.
  useLayoutEffect(() => {
    const element = textareaRef.current;
    if (!element) return;
    element.style.height = 'auto';
    const padding = COMPOSER_PADDING_Y;
    const content = composerContentHeight(element.scrollHeight);
    const maxRows = inputExpanded ? COMPOSER_EXPANDED_ROWS : COMPOSER_MAX_ROWS;
    const wanted = Math.min(content + padding, maxRows * COMPOSER_LINE_HEIGHT);
    element.style.height = `${Math.max(COMPOSER_LINE_HEIGHT, wanted)}px`;
    element.style.overflowY = content > maxRows * COMPOSER_LINE_HEIGHT ? 'auto' : 'hidden';
    setRows(composerRows(content, inputExpanded));
    setContentRows(composerRows(content, true));
  }, [assistant.question, inputExpanded, expanded]);

  // A pending consent card never times out on its own; resolving it starts the
  // same 6 s soft-dismiss the text reply uses.
  useEffect(() => {
    if (!expanded || !reply || dismissedId === reply.id || pending.length > 0) return;
    const timer = window.setTimeout(() => setDismissedId(reply.id), 6000);
    return () => window.clearTimeout(timer);
  }, [expanded, reply?.id, pending.length, dismissedId]);

  // The mini-peek closes on an outside pointer so the canvas stays usable.
  useEffect(() => {
    if (!peekOpen) return;
    const onPointerDown = (event: PointerEvent) => {
      const root = rootRef.current;
      if (root && !root.contains(event.target as Node)) setPeekOpen(false);
    };
    window.addEventListener('pointerdown', onPointerDown);
    return () => window.removeEventListener('pointerdown', onPointerDown);
  }, [peekOpen]);

  const dismissReply = () => {
    if (reply) setDismissedId(reply.id);
  };

  const collapse = () => {
    dismissReply();
    setPeekOpen(false);
    setExpanded(false);
  };

  const toggle = () => {
    if (expanded) collapse();
    else setExpanded(true);
  };

  const handleOperatorClick = () => {
    if (suppressClickRef.current) {
      suppressClickRef.current = false;
      return;
    }
    toggle();
  };

  const beginDrag = (event: React.PointerEvent<HTMLButtonElement>) => {
    if (event.button !== 0) return;
    detachRef.current?.();
    const origin = shown;
    dragRef.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      origin,
      moved: false,
    };
    setDragPos(null);

    const move = (moveEvent: PointerEvent) => {
      const gesture = dragRef.current;
      if (!gesture || moveEvent.pointerId !== gesture.pointerId) return;
      const dx = moveEvent.clientX - gesture.startX;
      const dy = moveEvent.clientY - gesture.startY;
      if (!gesture.moved && !isHudDrag({ x: gesture.startX, y: gesture.startY }, { x: moveEvent.clientX, y: moveEvent.clientY })) return;
      gesture.moved = true;
      setDragPos(
        clampHudPosition(
          { x: gesture.origin.x + dx, y: gesture.origin.y + dy },
          viewportRef.current
        )
      );
    };

    const finish = (upEvent: PointerEvent) => {
      const gesture = dragRef.current;
      if (!gesture || upEvent.pointerId !== gesture.pointerId) return;
      detach();
      dragRef.current = null;
      const dx = upEvent.clientX - gesture.startX;
      const dy = upEvent.clientY - gesture.startY;
      if (!gesture.moved && !isHudDrag({ x: gesture.startX, y: gesture.startY }, { x: upEvent.clientX, y: upEvent.clientY })) {
        setDragPos(null);
        return;
      }
      // A drag must not also count as a click on pointer-up.
      suppressClickRef.current = true;
      window.setTimeout(() => {
        suppressClickRef.current = false;
      }, 0);
      const next = clampHudPosition(
        { x: gesture.origin.x + dx, y: gesture.origin.y + dy },
        viewportRef.current
      );
      setDragPos(null);
      onPositionChange(next);
    };

    const cancel = (cancelEvent: PointerEvent) => {
      const gesture = dragRef.current;
      if (!gesture || cancelEvent.pointerId !== gesture.pointerId) return;
      detach();
      dragRef.current = null;
      setDragPos(null);
    };

    const detach = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('pointercancel', cancel);
      detachRef.current = null;
    };

    detachRef.current = detach;
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', finish);
    window.addEventListener('pointercancel', cancel);
  };

  const onOperatorKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>) => {
    if (event.key === 'Enter' || event.key === ' ' || event.key === 'Spacebar') {
      event.preventDefault();
      toggle();
      return;
    }
    if (event.key === 'Escape' && expanded) {
      event.preventDefault();
      collapse();
    }
  };

  const send = () => {
    const text = assistant.question.trim();
    if (!text || assistant.busy || assistant.configured === false || !assistant.scope) return;
    dismissReply();
    void assistant.ask(text);
  };

  if (!hudVisible(enabled, drawerOpen)) return null;

  const sideClass = alignRight ? 'right-[52px]' : 'left-[52px]';
  const hasFloat =
    expanded &&
    (assistant.configured === false ||
      Boolean(replyText) ||
      Boolean(assistant.error) ||
      (showReply && chips.length > 0) ||
      assistant.listening);

  const peekCard = ticker ? (
    <div
      data-live-peek
      role="dialog"
      aria-label={`Live progress for ${ticker.scopeId}`}
      className="rounded-xl border border-line/80 bg-surface/95 px-2.5 py-2 text-ink shadow-[0_10px_30px_rgba(0,0,0,0.24)] backdrop-blur"
    >
      <div className="mb-1.5 flex items-center gap-1.5">
        <StatusIcon status={ticker} />
        <span className="font-mono text-[11.5px] text-faint">#{ticker.scopeId}</span>
        <span className="min-w-0 flex-1 truncate text-[12px] font-medium text-ink">
          {ticker.label}
        </span>
      </div>
      {ticker.tasks.length ? (
        <ul aria-label="Live tasks" className="mb-1.5 max-h-40 space-y-0.5 overflow-y-auto overscroll-contain">
          {ticker.tasks.map((task) => (
            <PeekTask key={task.id} task={task} />
          ))}
        </ul>
      ) : null}
      {ticker.recent.length ? (
        <ul
          aria-label="Latest events"
          className="space-y-1 border-t border-line/60 pt-1.5"
        >
          {ticker.recent.map((step) => (
            <li key={step.id} data-peek-step={step.state} className="flex min-w-0 items-start gap-1.5 text-[11.5px] leading-[1.5]">
              <span className="mt-[5px] h-1.5 w-1.5 shrink-0 rounded-full bg-faint" aria-hidden="true" />
              <span className="min-w-0 break-words text-muted">
                <span className="font-medium text-ink">{step.label}</span>
                {step.detail ? <span className="text-faint"> {'\u00b7'} {step.detail.split('\n')[0]}</span> : null}
              </span>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  ) : null;

  return (
    <div
      ref={rootRef}
      data-live-operator
      className="fixed z-50"
      style={{ left: shown.x, top: shown.y }}
      onKeyDown={(event) => {
        if (event.key !== 'Escape') return;
        if (peekOpen) {
          event.stopPropagation();
          event.preventDefault();
          setPeekOpen(false);
          return;
        }
        if (expanded) {
          event.stopPropagation();
          event.preventDefault();
          collapse();
        }
      }}
    >
      {expanded ? (
        <div
          className={`absolute bottom-0 ${sideClass} flex flex-col gap-2`}
          style={{ width: barWidth }}
        >
          {hasFloat ? (
            <div
              className="rounded-lg bg-bg/60 px-2 py-1.5 text-ink backdrop-blur-sm transition-opacity duration-300 motion-reduce:transition-none"
              style={{ textShadow: '0 1px 3px rgba(0, 0, 0, 0.65)' }}
            >
              {assistant.configured === false ? (
                <p className="text-[12px] leading-5 text-ink">
                  No AI provider is configured yet. Set the API URL, model and key in the drawer.
                </p>
              ) : null}
              {assistant.scope ? null : (
                <p role="status" className="text-[12px] leading-5 text-ink">
                  No project open. Add or select a project to use the Live Operator.
                </p>
              )}
              {replyText ? (
                <p aria-live="polite" className="whitespace-pre-wrap text-[12.5px] leading-[1.5] text-ink">
                  {replyText}
                </p>
              ) : null}
              {assistant.error ? (
                <p role="alert" className="whitespace-pre-wrap text-[12px] leading-5 text-err">
                  {assistant.error}
                </p>
              ) : null}
              {showReply && chips.length ? (
                <ul className="mt-2 space-y-1.5" aria-label="Latest actions">
                  {chips.map((chip) => {
                    const needsConsent = chip.status === 'confirmation-required';
                    return (
                      <li
                        key={chip.id}
                        data-hud-chip={chip.status}
                        className={`rounded border px-2 py-1.5 ${
                          needsConsent
                            ? 'border-warn/35 bg-warn/10'
                            : chip.status === 'failed'
                              ? 'border-err/35 bg-err/10'
                              : 'border-line/70 bg-surface/90'
                        }`}
                      >
                        {needsConsent ? (
                          <>
                            <div className="flex items-start gap-1.5">
                              <ShieldAlert className="mt-0.5 h-3 w-3 shrink-0 text-warn" aria-hidden="true" />
                              <p className="min-w-0 flex-1 text-[12px] leading-[1.5] text-ink">
                                {chip.preview ?? chip.message}
                              </p>
                            </div>
                            <div className="mt-1.5 flex gap-1.5">
                              <button
                                type="button"
                                onClick={() => assistant.allowChip(reply.id, chip.id)}
                                className="rounded border border-accent bg-accent px-2 py-0.5 text-[11.5px] font-medium text-accent-ink hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                              >
                                Allow
                              </button>
                              <button
                                type="button"
                                onClick={() => assistant.cancelPending(reply.id, chip.id)}
                                className="rounded border border-line bg-surface px-2 py-0.5 text-[11.5px] text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                              >
                                Cancel
                              </button>
                            </div>
                          </>
                        ) : (
                          <p className={`text-[11.5px] leading-[1.5] ${chip.status === 'failed' ? 'text-err' : 'text-muted'}`}>
                            {chip.message}
                          </p>
                        )}
                      </li>
                    );
                  })}
                </ul>
              ) : null}
              {assistant.listening ? (
                <p role="status" className="mt-1 text-[11px] text-accent">
                  Listening… click the mic to stop
                </p>
              ) : null}
            </div>
          ) : null}

          {peekOpen ? peekCard : null}

          <form
            aria-label="Live Operator composer"
            onSubmit={(event) => {
              event.preventDefault();
              send();
            }}
            className="flex flex-col gap-1 rounded-2xl border border-line/80 bg-surface/95 px-2.5 py-2 shadow-[0_6px_20px_rgba(0,0,0,0.16)] backdrop-blur"
          >
            {ticker ? (
              <button
                type="button"
                data-live-status={ticker.phase}
                aria-expanded={peekOpen}
                aria-label={`Live progress: ${ticker.label}`}
                title={peekOpen ? 'Hide live progress' : 'Show live progress'}
                onClick={() => setPeekOpen((open) => !open)}
                className="flex min-w-0 items-center gap-1.5 rounded-md px-0.5 py-0.5 text-left text-[11.5px] text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
              >
                <StatusIcon status={ticker} />
                <span className="min-w-0 flex-1 truncate">{ticker.label}</span>
                {peekOpen ? (
                  <ChevronDown className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                ) : (
                  <ChevronUp className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                )}
              </button>
            ) : null}
            <textarea
              ref={textareaRef}
              value={assistant.question}
              onChange={(event) => {
                dismissReply();
                assistant.setQuestion(event.target.value);
              }}
              onKeyDown={(event) => {
                if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return;
                event.preventDefault();
                send();
              }}
              rows={1}
              maxLength={2000}
              disabled={assistant.busy || assistant.configured === false}
              placeholder={
                assistant.configured === false
                  ? 'Configure a model backend first'
                  : assistant.scope
                    ? 'Tell fnscope what to change…'
                    : 'Open a project first'
              }
              aria-label={assistant.fn ? `Ask about ${assistant.fn.name}` : 'Live Operator question'}
              className="w-full resize-none bg-transparent px-0.5 py-0.5 text-[13px] leading-5 text-ink placeholder:text-faint focus-visible:outline-none disabled:opacity-60"
              style={{
                minHeight: COMPOSER_LINE_HEIGHT,
                maxHeight: (inputExpanded ? COMPOSER_EXPANDED_ROWS : COMPOSER_MAX_ROWS) * COMPOSER_LINE_HEIGHT,
              }}
            />
            <div className="flex items-center gap-1">
              {assistant.voicePlugin ? (
                <button
                  type="button"
                  aria-label={assistant.listening ? 'Stop voice input' : 'Start voice input'}
                  aria-pressed={assistant.listening}
                  onClick={() => void assistant.toggleVoice()}
                  title={assistant.listening ? 'Stop dictation' : 'Dictate with your voice'}
                  className={`grid h-8 w-8 shrink-0 place-items-center rounded-full border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                    assistant.listening
                      ? 'border-accent/40 bg-accent/15 text-accent'
                      : 'border-transparent text-muted hover:bg-raised hover:text-ink'
                  }`}
                >
                  {assistant.listening ? (
                    <MicOff className="h-3.5 w-3.5" aria-hidden="true" />
                  ) : (
                    <Mic className="h-3.5 w-3.5" aria-hidden="true" />
                  )}
                </button>
              ) : null}
              <button
                type="button"
                aria-label="Read replies aloud"
                aria-pressed={assistant.autoSpeak}
                onClick={() => assistant.setAutoSpeak(!assistant.autoSpeak)}
                title={assistant.autoSpeak ? 'Stop reading replies aloud' : 'Read replies aloud'}
                className={`grid h-8 w-8 shrink-0 place-items-center rounded-full border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
                  assistant.autoSpeak
                    ? 'border-accent/40 bg-accent/15 text-accent'
                    : 'border-transparent text-muted hover:bg-raised hover:text-ink'
                }`}
              >
                {assistant.autoSpeak ? (
                  <Volume2 className="h-3.5 w-3.5" aria-hidden="true" />
                ) : (
                  <VolumeX className="h-3.5 w-3.5" aria-hidden="true" />
                )}
              </button>
              {showsComposerToggle(contentRows) ? (
                <button
                  type="button"
                  aria-label={inputExpanded ? 'Collapse prompt editor' : 'Expand prompt editor'}
                  aria-pressed={inputExpanded}
                  title={inputExpanded ? 'Collapse the prompt editor' : 'Expand the prompt editor'}
                  onClick={() => setInputExpanded((value) => !value)}
                  className="grid h-8 w-8 shrink-0 place-items-center rounded-full border border-transparent text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  {inputExpanded ? (
                    <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
                  ) : (
                    <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
                  )}
                </button>
              ) : null}
              <button
                type="button"
                aria-label="Open assistant drawer"
                title="Open the full assistant"
                onClick={() => onExpand(latestReplySeq(assistant.turns))}
                className="ml-auto grid h-8 w-8 shrink-0 place-items-center rounded-full border border-transparent text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
              >
                <ArrowUpRight className="h-3.5 w-3.5" aria-hidden="true" />
              </button>
              <button
                type="submit"
                aria-label="Send to Live Operator"
                title="Send (Enter)"
                disabled={!assistant.question.trim() || assistant.busy || assistant.configured === false || !assistant.scope}
                className="grid h-8 w-8 shrink-0 place-items-center rounded-full border border-accent bg-accent text-accent-ink transition-colors hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:cursor-not-allowed disabled:border-line disabled:bg-raised disabled:text-faint"
              >
                <Send className="h-3.5 w-3.5" aria-hidden="true" />
              </button>
            </div>
          </form>
        </div>
      ) : peekOpen && ticker ? (
        <div
          className={`absolute ${floatBelow ? 'top-[54px]' : 'bottom-[54px]'} ${sideClass} w-[320px] max-w-[calc(100vw-64px)]`}
        >
          {peekCard}
        </div>
      ) : null}

      {ticker && !expanded ? (
        <button
          type="button"
          data-live-badge={ticker.phase}
          aria-label={`Live progress: ${ticker.label}`}
          aria-expanded={peekOpen}
          title={ticker.label}
          onClick={() => setPeekOpen((open) => !open)}
          className={`absolute top-1/2 -translate-y-1/2 whitespace-nowrap rounded-full border px-2 py-1 text-[11px] font-medium shadow-[0_4px_14px_rgba(0,0,0,0.18)] backdrop-blur transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 ${
            ticker.phase === 'approval'
              ? 'border-warn/40 bg-warn/10 text-warn'
              : ticker.phase === 'issues'
                ? 'border-err/40 bg-err/10 text-err'
                : ticker.sealed
                  ? 'border-ok/40 bg-ok/10 text-ok'
                  : 'border-accent/30 bg-surface/95 text-muted hover:text-ink'
          } ${alignRight ? 'right-[52px]' : 'left-[52px]'}`}
        >
          <span className="flex items-center gap-1.5">
            <StatusIcon status={ticker} />
            <span>{ticker.badge}</span>
          </span>
        </button>
      ) : null}

      <button
        type="button"
        onPointerDown={beginDrag}
        onClick={handleOperatorClick}
        onKeyDown={onOperatorKeyDown}
        aria-label={expanded ? 'Collapse Live Operator' : 'Open Live Operator'}
        aria-expanded={expanded}
        title={expanded ? 'Collapse Live Operator' : 'Open Live Operator'}
        className="grid h-11 w-11 cursor-grab select-none touch-none place-items-center rounded-full border border-accent/40 bg-surface/95 text-accent shadow-[0_6px_18px_rgba(0,0,0,0.18)] backdrop-blur transition-colors hover:bg-accent/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 active:cursor-grabbing motion-reduce:transition-none"
        style={{ width: HUD_SIZE, height: HUD_SIZE }}
      >
        {assistant.busy ? (
          <Loader2 className="h-4 w-4 animate-spin motion-reduce:animate-none" aria-hidden="true" />
        ) : (
          <OperatorMark size={18} />
        )}
      </button>
    </div>
  );
}
