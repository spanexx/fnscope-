import React, { useState } from 'react';
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  Copy,
  File,
  Folder,
  Info,
  Link2,
  XCircle,
} from 'lucide-react';
import { highlightJson, prettyJson } from '../json/jsonPreview';
import type { TerminalBlock, TerminalDocument, TerminalTone } from './document';

const TONE_TEXT: Record<TerminalTone, string> = {
  default: 'text-ink',
  muted: 'text-muted',
  ok: 'text-ok',
  warn: 'text-warn',
  err: 'text-err',
  accent: 'text-accent',
};

const CALLOUT: Record<'info' | 'ok' | 'warn' | 'err', { icon: React.ReactNode; className: string }> = {
  info: {
    icon: <Info className="h-4 w-4 text-accent" aria-hidden="true" />,
    className: 'border-accent/35 bg-accent/5',
  },
  ok: {
    icon: <CheckCircle2 className="h-4 w-4 text-ok" aria-hidden="true" />,
    className: 'border-ok/35 bg-ok/5',
  },
  warn: {
    icon: <AlertTriangle className="h-4 w-4 text-warn" aria-hidden="true" />,
    className: 'border-warn/40 bg-warn/5',
  },
  err: {
    icon: <XCircle className="h-4 w-4 text-err" aria-hidden="true" />,
    className: 'border-err/40 bg-err/5',
  },
};

function CopyButton({ text, label = 'Copy' }: { text: string; label?: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      type="button"
      onClick={() => {
        void navigator.clipboard
          .writeText(text)
          .then(() => {
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1200);
          })
          .catch(() => setCopied(false));
      }}
      title={label}
      aria-label={label}
      className="grid h-6 w-6 shrink-0 place-items-center text-faint transition-colors hover:bg-raised hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
    >
      {copied ? <Check className="h-3 w-3 text-ok" aria-hidden="true" /> : <Copy className="h-3 w-3" aria-hidden="true" />}
    </button>
  );
}

function RowIcon({ kind }: { kind?: 'dir' | 'file' | 'link' | 'other' }) {
  if (kind === 'dir') return <Folder className="h-3.5 w-3.5 shrink-0 text-warn/80" aria-hidden="true" />;
  if (kind === 'link') return <Link2 className="h-3.5 w-3.5 shrink-0 text-accent" aria-hidden="true" />;
  if (kind === 'file') return <File className="h-3.5 w-3.5 shrink-0 text-muted" aria-hidden="true" />;
  return null;
}

function Block({ block }: { block: TerminalBlock }) {
  switch (block.kind) {
    case 'heading':
      return (
        <div
          className={
            block.level === 1
              ? 'mt-1 font-mono text-[15px] font-semibold text-ink'
              : block.level === 3
                ? 'mt-1 font-mono text-[12px] font-semibold text-ink'
                : 'mt-1 font-mono text-[13px] font-semibold text-ink'
          }
        >
          {block.text}
        </div>
      );

    case 'text':
      return (
        <p className={`whitespace-pre-wrap break-words font-mono text-[12px] leading-5 ${TONE_TEXT[block.tone ?? 'default']}`}>
          {block.text}
        </p>
      );

    case 'code':
      return (
        <div className="border border-line/80 bg-bg/60">
          <div className="flex items-center justify-between border-b border-line/60 px-2 py-1">
            <span className="text-[10px] uppercase tracking-[0.12em] text-faint">
              {block.language ?? 'output'}
            </span>
            <CopyButton text={block.text} label="Copy code" />
          </div>
          <pre className={`max-h-[280px] overflow-auto p-2 font-mono text-[11.5px] leading-5 ${TONE_TEXT[block.tone ?? 'default']}`}>
            {block.text}
          </pre>
        </div>
      );

    case 'table':
      return (
        <div className="min-w-0">
          {block.caption ? (
            <div className="mb-1 font-mono text-[11px] text-faint">{block.caption}</div>
          ) : null}
          <div className="overflow-x-auto border border-line/80">
            <table className="w-full border-collapse font-mono text-[11.5px]">
              <thead>
                <tr className="border-b border-line-strong bg-raised/60">
                  {block.columns.map((column, index) => (
                    <th
                      key={`${column.label}\u0000${index}`}
                      className={`whitespace-nowrap px-2 py-1 text-left text-[10px] font-medium uppercase tracking-[0.1em] text-faint ${
                        column.align === 'right' ? 'text-right' : column.align === 'center' ? 'text-center' : ''
                      }`}
                    >
                      {column.label}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {block.rows.map((row, rowIndex) => (
                  <tr key={rowIndex} className="border-b border-line/40 last:border-b-0">
                    {block.columns.map((column, cellIndex) => {
                      const cell = row[cellIndex] ?? '';
                      const kind = block.rowKinds?.[rowIndex];
                      const align =
                        column.align === 'right'
                          ? 'text-right'
                          : column.align === 'center'
                            ? 'text-center'
                            : 'text-left';
                      return (
                        <td
                          key={`${cellIndex}\u0000${cell}`}
                          className={`px-2 py-1 align-top ${align} ${
                            column.kind === 'name'
                              ? 'text-ink'
                              : column.kind === 'mode'
                                ? 'whitespace-nowrap text-faint'
                                : column.kind === 'date'
                                  ? 'whitespace-nowrap text-muted'
                                  : column.kind === 'size'
                                    ? 'whitespace-nowrap text-muted'
                                    : 'text-muted'
                          }`}
                        >
                          {column.kind === 'name' ? (
                            <span className="flex min-w-0 items-center gap-1.5">
                              <RowIcon kind={kind} />
                              <span className="truncate" title={cell}>
                                {cell}
                              </span>
                            </span>
                          ) : (
                            cell
                          )}
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      );

    case 'keyValue':
      return (
        <div>
          {block.title ? (
            <div className="mb-1 text-[10px] uppercase tracking-[0.12em] text-faint">{block.title}</div>
          ) : null}
          <div className="grid grid-cols-[minmax(72px,140px)_minmax(0,1fr)] gap-x-3 gap-y-1">
            {block.entries.map((entry, index) => (
              <React.Fragment key={`${entry.key}\u0000${index}`}>
                <span className="font-mono text-[11px] uppercase tracking-[0.06em] text-faint">{entry.key}</span>
                <span className={`break-all font-mono text-[11.5px] ${TONE_TEXT[entry.tone ?? 'default']}`}>
                  {entry.value}
                </span>
              </React.Fragment>
            ))}
          </div>
        </div>
      );

    case 'list':
      return (
        <div>
          {block.title ? (
            <div className="mb-1 text-[10px] uppercase tracking-[0.12em] text-faint">{block.title}</div>
          ) : null}
          <ul className="space-y-0.5">
            {block.items.map((item, index) => (
              <li key={index} className="flex min-w-0 gap-1.5 font-mono text-[11.5px] leading-5">
                <span className={`mt-[7px] h-1 w-1 shrink-0 rounded-full ${item.tone === 'err' ? 'bg-err' : 'bg-muted'}`} />
                <span className={`break-words ${TONE_TEXT[item.tone ?? 'default']}`}>{item.text}</span>
              </li>
            ))}
          </ul>
        </div>
      );

    case 'tree':
      return (
        <div>
          {block.title ? (
            <div className="mb-1 text-[10px] uppercase tracking-[0.12em] text-faint">{block.title}</div>
          ) : null}
          <div className="space-y-0.5">
            {block.items.map((item, index) => (
              <div
                key={`${item.name}\u0000${index}`}
                className="flex min-w-0 items-center gap-1.5 font-mono text-[11.5px]"
                style={{ paddingLeft: item.depth * 14 }}
              >
                <RowIcon kind={item.kind} />
                <span className="truncate text-ink">{item.name}</span>
                {item.meta ? <span className="shrink-0 text-faint">{item.meta}</span> : null}
              </div>
            ))}
          </div>
        </div>
      );

    case 'json': {
      const text = prettyJson(block.value);
      return (
        <div>
          <div className="mb-1 flex items-center justify-between gap-2">
            <span className="text-[10px] uppercase tracking-[0.12em] text-faint">
              {block.label ?? 'JSON'}
            </span>
            <CopyButton text={text} label="Copy JSON" />
          </div>
          <pre
            className="json-preview max-h-[320px] overflow-auto border border-line/80 bg-bg/60 p-2"
            // highlightJson escapes the text before adding spans.
            dangerouslySetInnerHTML={{ __html: highlightJson(text) }}
          />
        </div>
      );
    }

    case 'callout': {
      const style = CALLOUT[block.tone];
      return (
        <div className={`flex gap-2 border px-2 py-1.5 ${style.className}`}>
          <span className="mt-0.5 shrink-0">{style.icon}</span>
          <div className="min-w-0">
            {block.title ? (
              <div className="font-mono text-[11.5px] font-semibold text-ink">{block.title}</div>
            ) : null}
            <p className="whitespace-pre-wrap break-words font-mono text-[11.5px] leading-5 text-muted">
              {block.text}
            </p>
          </div>
        </div>
      );
    }

    case 'metrics':
      return (
        <div>
          {block.title ? (
            <div className="mb-1 text-[10px] uppercase tracking-[0.12em] text-faint">{block.title}</div>
          ) : null}
          <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-4">
            {block.items.map((item, index) => (
              <div key={`${item.label}\u0000${index}`} className="border border-line/80 bg-raised/40 px-2 py-1.5">
                <div className="text-[9.5px] uppercase tracking-[0.12em] text-faint">{item.label}</div>
                <div className={`mt-0.5 font-mono text-[15px] font-semibold ${TONE_TEXT[item.tone ?? 'default']}`}>
                  {item.value}
                </div>
              </div>
            ))}
          </div>
        </div>
      );

    case 'diff':
      return (
        <pre className="max-h-[320px] overflow-auto border border-line/80 bg-bg/60 font-mono text-[11px] leading-5">
          {block.lines.map((line, index) => (
            <div
              key={index}
              className={
                line.kind === 'add'
                  ? 'bg-ok/10 text-ok'
                  : line.kind === 'del'
                    ? 'bg-err/10 text-err'
                    : line.kind === 'hunk'
                      ? 'text-accent'
                      : line.kind === 'meta'
                        ? 'text-faint'
                        : 'text-muted'
              }
            >
              {line.text || ' '}
            </div>
          ))}
        </pre>
      );

    case 'raw':
      return (
        <pre className="max-h-[320px] overflow-auto border border-line/80 bg-bg/60 p-2 font-mono text-[11.5px] leading-5 text-muted">
          {block.text}
        </pre>
      );

    default:
      return null;
  }
}

/** Render one terminal document; the only place blocks become JSX. */
export default function RenderDocument({ document }: { document: TerminalDocument }) {
  return (
    <div className="space-y-2">
      {document.blocks.map((block, index) => (
        <Block key={index} block={block} />
      ))}
      {document.truncated ? (
        <p className="font-mono text-[10.5px] text-warn">Output was truncated to keep the panel responsive.</p>
      ) : null}
    </div>
  );
}
