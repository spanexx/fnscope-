import React, { useEffect, useRef, useState } from 'react';
import {
  ArrowUpRight,
  Loader2,
  Mic,
  MicOff,
  ShieldAlert,
  Volume2,
  VolumeX,
} from 'lucide-react';
import {
  HUD_SIZE,
  clampHudPosition,
  defaultHudPosition,
  hudPresentationText,
  hudVisible,
  isHudDrag,
  latestReply,
  latestReplySeq,
  pendingChips,
  type HudPoint,
} from './hud';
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

/**
 * Minimized, draggable Live Operator. It reads the one shared assistant runtime,
 * so a reply or consent chip started here appears unchanged in the drawer.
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
  const [viewport, setViewport] = useState(viewportSize);
  const [dragPos, setDragPos] = useState<HudPoint | null>(null);
  const [dismissedId, setDismissedId] = useState<number | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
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
  const alignRight = shown.x + HUD_SIZE + 8 + 320 > viewport.width;
  const floatBelow = shown.y < 170;
  const reply = latestReply(assistant.turns);
  const chips = reply?.actions ?? [];
  const pending = pendingChips(reply);
  const showReply = Boolean(expanded && reply && dismissedId !== reply.id);
  const replyText = showReply && reply ? hudPresentationText(reply.content) : '';
  const hasFloat =
    expanded &&
    (assistant.configured === false ||
      Boolean(replyText) ||
      Boolean(assistant.error) ||
      (showReply && chips.length > 0) ||
      assistant.listening);

  useEffect(() => {
    const onResize = () => setViewport(viewportSize());
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  useEffect(() => () => detachRef.current?.(), []);

  useEffect(() => {
    if (!expanded) return;
    const frame = window.requestAnimationFrame(() => inputRef.current?.focus());
    return () => window.cancelAnimationFrame(frame);
  }, [expanded]);

  // A pending consent card never times out on its own; resolving it starts the
  // same 6 s soft-dismiss the text reply uses.
  useEffect(() => {
    if (!expanded || !reply || dismissedId === reply.id || pending.length > 0) return;
    const timer = window.setTimeout(() => setDismissedId(reply.id), 6000);
    return () => window.clearTimeout(timer);
  }, [expanded, reply?.id, pending.length, dismissedId]);

  const dismissReply = () => {
    if (reply) setDismissedId(reply.id);
  };

  const collapse = () => {
    dismissReply();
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
    if (!text || assistant.busy || assistant.configured === false) return;
    if (!assistant.scope) return;
    dismissReply();
    void assistant.ask(text);
  };

  // With no project open the server has no scope to run against; say so instead
  // of leaving a disabled composer with no reason.
  const noScope = !assistant.scope;

  if (!hudVisible(enabled, drawerOpen)) return null;

  const sideClass = alignRight ? 'right-[52px]' : 'left-[52px]';

  return (
    <div
      data-live-operator
      className="fixed z-50"
      style={{ left: shown.x, top: shown.y }}
      onKeyDown={(event) => {
        if (event.key === 'Escape' && expanded) {
          event.stopPropagation();
          event.preventDefault();
          collapse();
        }
      }}
    >
      {hasFloat ? (
        <div
          className={`absolute ${floatBelow ? 'top-[54px]' : 'bottom-[54px]'} ${sideClass} w-[320px] max-w-[calc(100vw-64px)] rounded-lg bg-bg/60 px-2 py-1.5 text-ink backdrop-blur-sm transition-opacity duration-300 motion-reduce:transition-none`}
          style={{ textShadow: '0 1px 3px rgba(0, 0, 0, 0.65)' }}
        >
          {assistant.configured === false ? (
            <p className="text-[12px] leading-5 text-ink">
              No AI provider is configured yet. Set the API URL, model and key in the drawer.
            </p>
          ) : null}
          {noScope ? (
            <p role="status" className="text-[12px] leading-5 text-ink">
              No project open. Add or select a project to use the Live Operator.
            </p>
          ) : null}
          {replyText ? (
            <p aria-live="polite" className="whitespace-pre-wrap text-[12px] leading-5 text-ink">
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
                          <p className="min-w-0 flex-1 text-[11.5px] leading-4 text-ink">
                            {chip.preview ?? chip.message}
                          </p>
                        </div>
                        <div className="mt-1.5 flex gap-1.5">
                          <button
                            type="button"
                            onClick={() => assistant.allowChip(reply.id, chip.id)}
                            className="rounded border border-accent bg-accent px-2 py-0.5 text-[11px] font-medium text-accent-ink hover:bg-accent/90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                          >
                            Allow
                          </button>
                          <button
                            type="button"
                            onClick={() => assistant.cancelPending(reply.id, chip.id)}
                            className="rounded border border-line bg-surface px-2 py-0.5 text-[11px] text-muted hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
                          >
                            Cancel
                          </button>
                        </div>
                      </>
                    ) : (
                      <p className={`text-[11.5px] leading-4 ${chip.status === 'failed' ? 'text-err' : 'text-muted'}`}>
                        {chip.message}
                      </p>
                    )}
                  </li>
                );
              })}
            </ul>
          ) : null}
          {assistant.listening ? (
            <p role="status" className="mt-1 text-[10.5px] text-accent">
              Listening… click the mic to stop
            </p>
          ) : null}
        </div>
      ) : null}

      {expanded ? (
        <form
          aria-label="Live Operator composer"
          onSubmit={(event) => {
            event.preventDefault();
            send();
          }}
          className={`absolute bottom-0 ${sideClass} flex h-11 items-center gap-1 rounded-full border border-line/80 bg-surface/95 px-1.5 shadow-[0_6px_20px_rgba(0,0,0,0.16)] backdrop-blur`}
        >
          <input
            ref={inputRef}
            value={assistant.question}
            onChange={(event) => {
              dismissReply();
              assistant.setQuestion(event.target.value);
            }}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
                event.preventDefault();
                send();
              }
            }}
            maxLength={2000}
            disabled={assistant.busy || assistant.configured === false || noScope}
            placeholder={
              noScope
                ? 'Open a project first'
                : assistant.configured === false
                  ? 'Configure a model backend first'
                  : assistant.fn
                    ? `Ask about ${assistant.fn.name}()…`
                    : 'Tell fnscope what to change…'
            }
            aria-label={assistant.fn ? `Ask about ${assistant.fn.name}` : 'Live Operator question'}
            className="h-8 w-[168px] min-w-0 flex-1 rounded-full bg-bg px-2.5 text-[12px] leading-5 text-ink placeholder:text-faint focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 disabled:opacity-60 sm:w-[220px]"
          />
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
          {assistant.busy ? (
            <Loader2
              className="mr-0.5 h-3.5 w-3.5 shrink-0 animate-spin text-accent motion-reduce:animate-none"
              aria-hidden="true"
            />
          ) : null}
          <button
            type="button"
            aria-label="Open assistant drawer"
            title="Open the full assistant"
            onClick={() => onExpand(latestReplySeq(assistant.turns))}
            className="grid h-8 w-8 shrink-0 place-items-center rounded-full border border-transparent text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <ArrowUpRight className="h-3.5 w-3.5" aria-hidden="true" />
          </button>
        </form>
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
