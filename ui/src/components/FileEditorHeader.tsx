import React from 'react';
import {
  Check,
  ExternalLink,
  Eye,
  FileCode,
  Loader2,
  Network,
  PanelBottom,
  PenLine,
  X,
} from 'lucide-react';
import Badge from './Badge';
import IconButton from './IconButton';

interface FileEditorHeaderProps {
  path: string;
  language: string;
  saving: boolean;
  dirty: boolean;
  notice: string | null;
  hasFunctions: boolean;
  detached: boolean;
  markdown: boolean;
  markdownPreview: boolean;
  onToggleMarkdownPreview: () => void;
  onToggleDetach?: () => void;
  onClose: () => void;
  onFocusNode: () => void;
}

/** File path, delivery state and compact editor actions for the open file. */
export default function FileEditorHeader({
  path,
  language,
  saving,
  dirty,
  notice,
  hasFunctions,
  detached,
  markdown,
  markdownPreview,
  onToggleMarkdownPreview,
  onToggleDetach,
  onClose,
  onFocusNode,
}: FileEditorHeaderProps) {
  return (
    <div
      className="flex shrink-0 items-center gap-1.5 border-b border-line px-3 py-2"
      data-file-editor-header
    >
      <FileCode className="h-3.5 w-3.5 shrink-0 text-info" aria-hidden="true" />
      <span
        className="min-w-0 flex-1 truncate font-mono text-[12px] text-ink"
        title={path}
      >
        {path}
      </span>
      {markdown ? (
        <button
          type="button"
          data-file-markdown-toggle
          aria-pressed={markdownPreview}
          aria-label={markdownPreview ? 'Edit Markdown source' : 'Preview Markdown'}
          title={markdownPreview ? 'Edit Markdown source' : 'Preview Markdown'}
          onClick={onToggleMarkdownPreview}
          className={`inline-flex shrink-0 items-center gap-1 rounded border px-1.5 py-1 text-[10px] font-medium uppercase tracking-[0.06em] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 ${
            markdownPreview
              ? 'border-accent/50 bg-accent/10 text-ink'
              : 'border-line bg-panel text-muted hover:bg-raised hover:text-ink'
          }`}
        >
          {markdownPreview ? (
            <PenLine className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
          ) : (
            <Eye className="h-3 w-3 shrink-0 text-accent" aria-hidden="true" />
          )}
          <span>{markdownPreview ? 'Edit' : 'Preview'}</span>
        </button>
      ) : null}
      <Badge tone="neutral">{language}</Badge>
      {saving ? (
        <span className="inline-flex items-center gap-1 whitespace-nowrap text-[11.5px] text-muted">
          <Loader2 className="h-3 w-3 animate-spin" aria-hidden="true" />
          Saving…
        </span>
      ) : dirty ? (
        <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[11.5px] text-muted">
          <span className="h-1.5 w-1.5 rounded-full bg-accent" aria-hidden="true" />
          Unsaved changes
        </span>
      ) : notice ? (
        <span className="inline-flex items-center gap-1 whitespace-nowrap text-[11px] text-faint">
          <Check className="h-3 w-3 text-ok" aria-hidden="true" />
          {notice}
        </span>
      ) : null}
      <IconButton
        label="Focus on Node canvas"
        size="sm"
        disabled={!hasFunctions}
        title={
          hasFunctions
            ? 'Focus on Node canvas'
            : 'This file has no parsed functions'
        }
        onClick={onFocusNode}
      >
        <Network className="h-3.5 w-3.5" aria-hidden="true" />
      </IconButton>
      {onToggleDetach ? (
        <IconButton
          label={detached ? 'Dock file editor' : 'Detach file editor'}
          size="sm"
          title={detached ? 'Dock file editor' : 'Detach file editor'}
          onClick={onToggleDetach}
        >
          {detached ? (
            <PanelBottom className="h-3.5 w-3.5" aria-hidden="true" />
          ) : (
            <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
          )}
        </IconButton>
      ) : null}
      <IconButton label="Close file editor" size="sm" onClick={onClose}>
        <X className="h-3.5 w-3.5" aria-hidden="true" />
      </IconButton>
    </div>
  );
}
