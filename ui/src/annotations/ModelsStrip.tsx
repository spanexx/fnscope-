import React, { useCallback, useEffect, useState } from 'react';
import { Boxes } from 'lucide-react';
import { fetchTypes } from '../api';
import type { TypeDefinition } from '../types/typeDefs';
import type { ScopeDescriptor } from '../types/index';
import { AnnotateTargetButton } from './AnnotationsContext';

interface ModelsStripProps {
  scope?: ScopeDescriptor | null;
}

/**
 * Compact Models / Types strip on the Node canvas so a model is a first-class
 * element in the view with its own inline annotate button.
 */
export default function ModelsStrip({ scope }: ModelsStripProps) {
  const [types, setTypes] = useState<TypeDefinition[]>([]);

  const load = useCallback(async () => {
    if (!scope || scope.compatibility) {
      setTypes([]);
      return;
    }
    try {
      setTypes(await fetchTypes(scope));
    } catch {
      setTypes([]);
    }
  }, [scope]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    const refresh = () => void load();
    window.addEventListener('fnscope:context-library-changed', refresh);
    return () => window.removeEventListener('fnscope:context-library-changed', refresh);
  }, [load]);

  if (!types.length) return null;

  return (
    <div
      data-models-strip
      className="mt-3 flex shrink-0 flex-wrap items-center gap-2 rounded-xl border border-line bg-panel/80 px-2.5 py-2"
    >
      <span className="inline-flex items-center gap-1.5 font-mono text-[10px] uppercase tracking-[0.1em] text-faint">
        <Boxes className="h-3.5 w-3.5 text-accent" aria-hidden="true" />
        Models / Types
      </span>
      {types.map((definition) => (
        <div
          key={definition.id}
          data-model-chip={definition.id}
          className="inline-flex items-center gap-1.5 rounded-lg border border-accent/25 bg-surface px-2 py-1"
        >
          <button
            type="button"
            onClick={() => {
              window.dispatchEvent(new CustomEvent('fnscope:open-types'));
            }}
            title={`Open ${definition.name} in Types / Models`}
            className="inline-flex min-w-0 items-center gap-1.5 rounded text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50"
          >
            <span className="rounded border border-accent/30 bg-accent/10 px-1 py-0.5 font-mono text-[8px] uppercase tracking-[0.08em] text-accent">
              {definition.kind}
            </span>
            <span className="max-w-[160px] truncate font-mono text-[11.5px] font-semibold text-ink">
              {definition.name}
            </span>
            <span className="font-mono text-[9.5px] text-faint">
              {definition.fields.length}f
            </span>
          </button>
          <AnnotateTargetButton
            targetKind="type"
            targetId={definition.id}
            targetName={definition.name}
            className="h-5 px-1"
          />
        </div>
      ))}
    </div>
  );
}
