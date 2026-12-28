import React, { useEffect, useId, useRef, useState } from 'react';
import { Check, Copy, Eye, Pencil } from 'lucide-react';
import JsonExplorer from '../components/JsonExplorer';
import { jsonSummary, parseJsonText } from '../json/jsonPreview';

export interface JsonFieldError {
  message: string;
  position?: number | null;
}

interface JsonBlockProps {
  /** Short uppercase caption, such as Arguments or Payload. */
  label: string;
  /** Raw JSON text; the preview colours it exactly as written. */
  text: string;
  /** Enables the compact editor; omit for a read-only preview. */
  onChange?: (text: string) => void;
  /** Parse/runtime failure shown under the field. */
  error?: JsonFieldError | null;
  /** Parsed value, used only for the shape summary. */
  value?: unknown;
  /** Overrides the computed shape summary. */
  summary?: string;
  /** Breadcrumb root; defaults to the lowercase label. */
  rootLabel?: string;
  /** Editor height in rows; ignored in preview mode. */
  rows?: number;
  /** Preview scroll height in pixels. */
  maxPreviewHeight?: number;
  disabled?: boolean;
  hint?: string;
  className?: string;
}

/**
 * Flashcards-style compact JSON block: a read-only highlighted preview by
 * default, with one Edit/Preview toggle. Editing stays a small textarea so the
 * Invoke drawer never opens on a giant empty box.
 */
export default function JsonBlock({
  label,
  text,
  onChange,
  error = null,
  value,
  summary,
  rootLabel,
  rows = 5,
  maxPreviewHeight = 120,
  disabled = false,
  hint,
  className = '',
}: JsonBlockProps) {
  const [editing, setEditing] = useState(false);
  const [copied, setCopied] = useState(false);
  const fieldRef = useRef<HTMLTextAreaElement>(null);
  const labelId = useId();
  const editable = Boolean(onChange) && !disabled;
  const blank = text.trim() === '';
  const parsed = blank ? ({ ok: true, value: {} } as const) : parseJsonText(text);
  const shape =
    summary ??
    (value !== undefined
      ? jsonSummary(value)
      : blank
        ? 'empty'
        : parsed.ok
          ? jsonSummary(parsed.value)
          : 'invalid JSON');

  useEffect(() => {
    if (error && editable) setEditing(true);
  }, [error, editable]);

  useEffect(() => {
    if (!error || !editing) return;
    const field = fieldRef.current;
    if (!field) return;
    field.focus();
    if (error.position !== null && error.position !== undefined && error.position >= 0) {
      const at = Math.min(error.position, field.value.length);
      field.setSelectionRange(at, at);
    }
  }, [error, editing]);

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch {
      setCopied(false);
    }
  }

  return (
    <div className={`rounded-md border border-line bg-bg ${className}`}>
      <div className="flex min-h-[30px] items-center justify-between gap-2 px-2 py-1">
        <div className="flex min-w-0 items-baseline gap-1.5">
          <span
            id={labelId}
            className="shrink-0 text-[10.5px] font-medium uppercase tracking-[0.12em] text-muted"
          >
            {label}
          </span>
          <span className="truncate font-mono text-[10.5px] text-faint" title={shape}>
            {shape}
          </span>
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          {text ? (
            <button
              type="button"
              onClick={() => void copy()}
              title={copied ? 'Copied' : 'Copy JSON'}
              aria-label={copied ? 'Copied' : 'Copy JSON'}
              className="grid h-6 w-6 place-items-center rounded text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              {copied ? (
                <Check className="h-3 w-3 text-ok" aria-hidden="true" />
              ) : (
                <Copy className="h-3 w-3" aria-hidden="true" />
              )}
            </button>
          ) : null}
          {editable ? (
            <button
              type="button"
              onClick={() => setEditing((current) => !current)}
              aria-pressed={editing}
              aria-controls={`${labelId}-field`}
              className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] text-muted transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
            >
              {editing ? (
                <Eye className="h-3 w-3" aria-hidden="true" />
              ) : (
                <Pencil className="h-3 w-3" aria-hidden="true" />
              )}
              {editing ? 'Explorer' : 'Source'}
            </button>
          ) : null}
        </div>
      </div>

      <div className="px-2 pb-2">
        {editing ? (
          <textarea
            ref={fieldRef}
            id={`${labelId}-field`}
            aria-labelledby={labelId}
            aria-invalid={error ? true : undefined}
            value={text}
            onChange={(event) => onChange?.(event.target.value)}
            rows={rows}
            disabled={disabled}
            spellCheck={false}
            autoComplete="off"
            className={`w-full resize-y rounded border bg-surface px-2 py-1.5 font-mono text-[12px] leading-5 text-ink placeholder:text-faint focus:outline-none focus:ring-1 disabled:cursor-not-allowed disabled:opacity-60 ${
              error
                ? 'border-err/50 focus:border-err/60 focus:ring-err/20'
                : 'border-line focus:border-accent/50 focus:ring-accent/30'
            }`}
          />
        ) : parsed.ok ? (
          <JsonExplorer
            value={parsed.value}
            onChange={
              editable
                ? (next) => onChange?.(JSON.stringify(next, null, 2))
                : undefined
            }
            rootLabel={rootLabel ?? label.toLowerCase()}
            readOnly={!editable}
            maxHeight={maxPreviewHeight}
          />
        ) : (
          <div className="rounded border border-err/30 bg-err/5 px-2 py-3 text-[12px] leading-4 text-err">
            Invalid JSON. Switch to Source to fix it.
          </div>
        )}
        {error ? (
          <p role="alert" className="mt-1 text-[12px] leading-4 text-err">
            {error.message}
          </p>
        ) : hint ? (
          <p className="mt-1 text-[11px] leading-4 text-faint">{hint}</p>
        ) : null}
      </div>
    </div>
  );
}
