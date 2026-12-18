import React, { useId, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { Eye, PenLine } from 'lucide-react';

interface MarkdownEditorProps {
  /** Visible field label. */
  label: string;
  /** Markdown source. */
  value: string;
  /** Called with the full editor value when the author types. */
  onChange: (value: string) => void;
  /** Placeholder shown on the Write tab. */
  placeholder?: string;
  /** Height class for the writing and preview panes; must be a literal Tailwind class. */
  minHeightClass?: string;
}

/** Markdown goal editor with an in-place rendered preview tab. */
export default function MarkdownEditor({
  label,
  value,
  onChange,
  placeholder,
  minHeightClass = 'min-h-[280px]',
}: MarkdownEditorProps) {
  const id = useId();
  const [mode, setMode] = useState<'write' | 'preview'>('write');

  return (
    <div className="overflow-hidden rounded-lg border border-line bg-bg shadow-sm">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line bg-surface px-3 py-2">
        <label
          htmlFor={id}
          className="font-mono text-[10.5px] uppercase tracking-[0.08em] text-faint"
        >
          {label}
        </label>
        <div
          role="tablist"
          aria-label={`${label} mode`}
          className="inline-flex rounded-md border border-line bg-bg p-0.5"
        >
          <button
            type="button"
            role="tab"
            aria-selected={mode === 'write'}
            onClick={() => setMode('write')}
            className={`inline-flex items-center gap-1.5 rounded px-2.5 py-1 text-[12px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
              mode === 'write' ? 'bg-raised text-ink' : 'text-muted hover:text-ink'
            }`}
          >
            <PenLine className="h-3.5 w-3.5" aria-hidden="true" />
            Write
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === 'preview'}
            onClick={() => setMode('preview')}
            className={`inline-flex items-center gap-1.5 rounded px-2.5 py-1 text-[12px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
              mode === 'preview' ? 'bg-raised text-ink' : 'text-muted hover:text-ink'
            }`}
          >
            <Eye className="h-3.5 w-3.5" aria-hidden="true" />
            Preview
          </button>
        </div>
      </div>
      {mode === 'write' ? (
        <textarea
          id={id}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          placeholder={placeholder}
          spellCheck
          className={`block w-full resize-y border-0 bg-transparent px-4 py-3 font-sans text-[14px] leading-6 text-ink placeholder:text-faint focus:outline-none ${minHeightClass}`}
        />
      ) : (
        <div
          id={id}
          tabIndex={0}
          role="region"
          aria-label={`${label} preview`}
          className={`overflow-y-auto px-4 py-3 focus:outline-none ${minHeightClass}`}
        >
          {value.trim() ? (
            <div className="assistant-markdown">
              <ReactMarkdown remarkPlugins={[remarkGfm]}>{value}</ReactMarkdown>
            </div>
          ) : (
            <p className="text-[13px] leading-5 text-faint">
              Nothing to preview yet. Write your goal in Markdown on the Write tab.
            </p>
          )}
        </div>
      )}
    </div>
  );
}
