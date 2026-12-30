import React, { useState } from 'react';
import { Sparkles } from 'lucide-react';
import { detectLanguageSuggestion } from '../files/languageSuggestion';

interface FileEditorLanguageHintProps {
  path: string;
  content: string;
  onRename?: (nextPath: string) => Promise<boolean>;
}

/** Offers a source extension when a new extensionless file clearly contains code. */
export default function FileEditorLanguageHint({
  path,
  content,
  onRename,
}: FileEditorLanguageHintProps) {
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  if (!onRename) return null;
  const suggestion = detectLanguageSuggestion(path, content);
  if (!suggestion || dismissed === path) return null;
  const apply = async () => {
    if (busy) return;
    setBusy(true);
    await onRename(suggestion.path);
    setBusy(false);
  };
  return (
    <div
      data-language-hint={suggestion.extension}
      className="flex flex-wrap items-center gap-2 border-b border-accent/25 bg-accent/[0.06] px-3 py-1.5 text-[11.5px] text-muted"
    >
      <Sparkles className="h-3.5 w-3.5 shrink-0 text-accent" aria-hidden="true" />
      <span className="min-w-0 flex-1">
        Looks like {suggestion.label}. Save this file as{' '}
        <span className="font-mono text-ink">{suggestion.path.split('/').pop()}</span>?
      </span>
      <button
        type="button"
        data-language-hint-apply
        disabled={busy}
        onClick={() => void apply()}
        className="rounded border border-accent/40 bg-accent/15 px-2 py-0.5 text-[11px] font-medium text-accent hover:bg-accent/25 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50 disabled:opacity-50"
      >
        {busy ? 'Renaming…' : `Use ${suggestion.extension}`}
      </button>
      <button
        type="button"
        data-language-hint-dismiss
        onClick={() => setDismissed(path)}
        className="rounded px-1.5 py-0.5 text-[11px] text-faint hover:text-ink focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
      >
        Dismiss
      </button>
    </div>
  );
}
