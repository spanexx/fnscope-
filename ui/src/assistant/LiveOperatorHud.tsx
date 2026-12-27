import React, { useEffect, useRef, useState } from 'react';
import {
  ArrowUpRight,
  Check,
  ChevronDown,
  ChevronUp,
  Loader2,
  Mic,
  MicOff,
  ShieldAlert,
  Volume2,
  VolumeX,
  XCircle,
} from 'lucide-react';
import {
  HUD_PANEL_DESIRED_WIDTH,
  HUD_PANEL_WIDE_WIDTH,
  HUD_SIZE,
  clampHudPosition,
  defaultHudPosition,
  hudPanelLayout,
  hudPresentationText,
  hudVisible,
  isHudDrag,
  latestReply,
  latestReplySeq,
  type HudPoint,
} from './hud';
import {
  COMPLETION_HOLD_MS,
  deriveLiveStatus,
  liveStatusVisible,
  type LiveStatus,
} from './liveStatus';
import { useAssistant } from './AssistantProvider';
import AssistantComposer from './AssistantComposer';
import PendingQueue from './PendingQueue';
import OperatorMark from '../components/OperatorMark';

export interface LiveOperatorHudProps {
  /** App owns the toggle; false renders nothing at all. */
  enabled: boolean;
  /** Saved pointer-up position of the floating checkpoint; null means bottom-right. */
  position: HudPoint | null;
  onPositionChange(position: HudPoint): void;
  /** Opens the full assistant drawer at the latest reply; never focuses a terminal. */
  onExpand(seq: number | null): void;
  /** The full assistant drawer owns the screen; the floating surface hides. */
  drawerOpen?: boolean;
  /** Opens AI Settings from the shared composer model picker gear. */
  onOpenSettings?: (tab?: 'model' | 'provider') => void;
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
 * Minimized, draggable Live Operator checkpoint. The expanded surface is not a
 * detached card: it stays anchored beside the checkpoint, grows upward (or flips
 * below when near the top), and lets only the reply/progress area scroll. The
 * shared composer stays pinned to the bottom and grows up/down from its own grip,
 * so working output can never push the input off-screen.
 */
export default function LiveOperatorHud({
  enabled,
  position,
  onPositionChange,
  onExpand,
  drawerOpen = false,
  onOpenSettings,
}: LiveOperatorHudProps) {
  const assistant = useAssistant();
  const [expanded, setExpanded] = useState(false);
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

  // Opening the full drawer ends the compact session. The next time the
  // checkpoint appears it is collapsed, not the bar that opened the drawer.
  useEffect(() => {
    if (drawerOpen) setExpanded(false);
  }, [drawerOpen]);

  useEffect(() => {
    if (!expanded) return;
    const frame = window.requestAnimationFrame(() => textareaRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [expanded]);

  const saved = position ? clampHudPosition(position, viewport) : defaultHudPosition(viewport);
  const shown = dragPos ?? saved;
  const wide = assistant.question.length > 72 || assistant.question.includes('\n');
  const panel = hudPanelLayout(
    shown,
    wide ? HUD_PANEL_WIDE_WIDTH : HUD_PANEL_DESIRED_WIDTH,
    viewport
  );
  const sideClass = panel.alignRight ? 'right-[52px]' : 'left-[52px]';
  const reply = latestReply(assistant.turns);
  const chips = reply?.actions ?? [];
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

  // Archived action chips are display-only; the live bridge executes tools
  // inside the turn, so the reply soft-dismisses on the normal 6 s hold.
  useEffect(() => {
    if (!expanded || !reply || dismissedId === reply.id) return;
    const timer = window.setTimeout(() => setDismissedId(reply.id), 6000);
    return () => window.clearTimeout(timer);
  }, [expanded, reply?.id, dismissedId]);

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
    if (!text || assistant.configured === false || !assistant.scope) return;
    dismissReply();
    void assistant.ask(text);
  };

  if (!hudVisible(enabled, drawerOpen)) return null;

  const hasFloat =
    expanded &&
    (assistant.configured === false ||
      Boolean(replyText) ||
      Boolean(assistant.error) ||
      (showReply && chips.length > 0) ||
      assistant.listening);
  const showPeek = peekOpen && Boolean(ticker);
  const hasUpperContent = hasFloat || showPeek;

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
                {step.summary || step.detail ? (
                  <span className="text-faint">
                    {' '}
                    {'\u00b7'} {step.summary || step.detail.split('\n')[0]}
                  </span>
                ) : null}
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
          data-live-operator-panel
          className={`absolute ${panel.placeBelow ? 'top-[52px]' : 'bottom-0'} ${sideClass} flex flex-col gap-2`}
          style={{ width: panel.width, maxHeight: panel.maxHeight }}
        >
          {hasUpperContent ? (
            <div
              data-live-operator-content
              className="flex min-h-0 flex-col gap-2 overflow-y-auto overscroll-contain"
            >
              {hasFloat ? (
                <div
                  className="rounded-xl border border-line/70 bg-surface/90 px-3 py-2.5 text-ink shadow-[0_8px_24px_rgba(0,0,0,0.18)] backdrop-blur"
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
                              <div className="flex items-start gap-1.5">
                                <ShieldAlert className="mt-0.5 h-3 w-3 shrink-0 text-warn" aria-hidden="true" />
                                <p className="min-w-0 flex-1 text-[12px] leading-[1.5] text-ink">
                                  {chip.preview ?? chip.message}
                                </p>
                              </div>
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

              {showPeek ? peekCard : null}
            </div>
          ) : null}

          <div className="shrink-0">
            <PendingQueue compact />
            <AssistantComposer
              variant="floating"
              textareaRef={textareaRef}
              formLabel="Live Operator composer"
              value={assistant.question}
              onChange={(next) => {
                dismissReply();
                assistant.setQuestion(next);
              }}
              onSubmit={send}
              placeholder={
                assistant.configured === false
                  ? 'Configure a model backend first'
                  : assistant.scope
                    ? 'Tell fnscope what to change…'
                    : 'Open a project first'
              }
              ariaLabel={assistant.fn ? `Ask about ${assistant.fn.name}` : 'Live Operator question'}
              disabled={!assistant.scope}
              sendLabel="Send to Live Operator"
              sendIcon="send"
              onOpenSettings={onOpenSettings}
              header={
                ticker ? (
                  <button
                    type="button"
                    data-live-status={ticker.phase}
                    aria-expanded={peekOpen}
                    aria-label={`Live progress: ${ticker.label}`}
                    title={peekOpen ? 'Hide live progress' : 'Show live progress'}
                    onClick={() => setPeekOpen((open) => !open)}
                    className="flex w-full min-w-0 items-center gap-1.5 rounded-md px-0.5 py-0.5 text-left text-[11.5px] text-muted transition-colors hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40"
                  >
                    <StatusIcon status={ticker} />
                    <span className="min-w-0 flex-1 truncate">{ticker.label}</span>
                    {peekOpen ? (
                      <ChevronDown className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                    ) : (
                      <ChevronUp className="h-3 w-3 shrink-0 text-faint" aria-hidden="true" />
                    )}
                  </button>
                ) : undefined
              }
              leading={
                <>
                  {assistant.voicePlugin ? (
                    <button
                      type="button"
                      aria-label={assistant.listening ? 'Stop voice input' : 'Start voice input'}
                      aria-pressed={assistant.listening}
                      onClick={() => void assistant.toggleVoice()}
                      title={assistant.listening ? 'Stop dictation' : 'Dictate with your voice'}
                      className={`grid h-6 w-6 shrink-0 place-items-center rounded-md border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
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
                    className={`grid h-6 w-6 shrink-0 place-items-center rounded-md border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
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
                </>
              }
              trailing={
                <button
                  type="button"
                  aria-label="Open assistant drawer"
                  title="Open the full assistant"
                  onClick={() => onExpand(latestReplySeq(assistant.turns))}
                  className="grid h-7 w-7 shrink-0 place-items-center rounded-lg border border-transparent text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                >
                  <ArrowUpRight className="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              }
            />
          </div>
        </div>
      ) : showPeek ? (
        <div
          className={`absolute ${panel.placeBelow ? 'top-[52px]' : 'bottom-[52px]'} ${sideClass}`}
          style={{ width: Math.min(320, panel.width) }}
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
          } ${sideClass}`}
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
        className="relative z-10 grid h-11 w-11 cursor-grab select-none touch-none place-items-center rounded-full border border-accent/40 bg-surface/95 text-accent shadow-[0_6px_18px_rgba(0,0,0,0.18)] backdrop-blur transition-colors hover:bg-accent/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 active:cursor-grabbing motion-reduce:transition-none"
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
