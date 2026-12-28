import React from 'react';
import { Database, Route } from 'lucide-react';
import Badge from '../components/Badge';
import {
  kindLabel,
  linksForFn,
  linksForSchema,
  type FunctionSchemaLink,
} from '../schemas/schemaLinks';
import type { FnRecord, SchemaRecord } from '../types/index';

/** Writes change a row; reads leave it alone. Unknown kinds stay neutral-ish. */
const WRITE_KINDS = new Set(['writes', 'creates', 'deletes']);

/** One uppercase kind chip shared by every canvas surface. */
export function KindChip({ kind }: { kind: string }) {
  const tone = WRITE_KINDS.has(String(kind).trim().toLowerCase()) ? 'warn' : 'info';
  return <Badge tone={tone}>{kindLabel(kind)}</Badge>;
}

function PanelHeading({
  icon,
  label,
  count,
}: {
  icon: React.ReactNode;
  label: string;
  count: number;
}) {
  return (
    <div className="mb-1.5 flex items-center gap-2 text-[12px] uppercase tracking-[0.12em] text-muted">
      {icon}
      {label} <span className="font-mono">{count}</span>
    </div>
  );
}

const ROW_CLASS =
  'flex w-full items-center justify-between gap-2 rounded-md border border-line bg-surface px-2.5 py-1.5 text-left transition-colors hover:border-accent/40 hover:bg-accent/[0.06] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent/50';

/**
 * Scanned functions that touch one schema. The scan is derived data, so a schema
 * with no touchpoint says so instead of borrowing a draft edge.
 */
export function LinkedFunctions({
  links,
  schemaId,
  functions,
  onSelect,
}: {
  links?: FunctionSchemaLink[];
  schemaId: string;
  functions: FnRecord[];
  onSelect: (fnId: string) => void;
}) {
  const hits = linksForSchema(links, schemaId);
  return (
    <div>
      <PanelHeading
        icon={<Route className="h-3.5 w-3.5 text-accent" aria-hidden="true" />}
        label="Linked functions"
        count={hits.length}
      />
      {hits.length ? (
        <div className="space-y-1.5">
          {hits.map((link) => {
            const fn = functions.find((entry) => entry.id === link.fnId);
            return (
              <button
                key={`${link.fnId}:${link.schemaId}`}
                type="button"
                data-schema-link-fn={link.fnId}
                onClick={() => onSelect(link.fnId)}
                className={ROW_CLASS}
              >
                <span className="min-w-0">
                  <span className="block truncate font-mono text-[12.5px] text-ink">
                    {fn ? `${fn.name}()` : link.fnId}
                  </span>
                  {fn ? (
                    <span className="block truncate font-mono text-[10.5px] text-faint">
                      {fn.module}
                    </span>
                  ) : null}
                </span>
                <KindChip kind={link.kind} />
              </button>
            );
          })}
        </div>
      ) : (
        <p className="rounded-lg border border-dashed border-line-strong px-3 py-3 text-center text-[12px] text-faint">
          No scanned function links this schema.
        </p>
      )}
    </div>
  );
}

/**
 * Schemas one scanned function touches, with the strongest verb per pair. Keeps
 * the One Hop function pane honest when the scan found no touchpoint.
 */
export function SchemasTouched({
  links,
  fnId,
  schemas,
  onSelect,
}: {
  links?: FunctionSchemaLink[];
  fnId: string;
  schemas: SchemaRecord[];
  onSelect: (schemaId: string, additive: boolean) => void;
}) {
  const hits = linksForFn(links, fnId);
  return (
    <div>
      <PanelHeading
        icon={<Database className="h-3.5 w-3.5 text-info" aria-hidden="true" />}
        label="Schemas touched"
        count={hits.length}
      />
      {hits.length ? (
        <div className="space-y-1.5">
          {hits.map((link) => {
            const schema = schemas.find((entry) => entry.id === link.schemaId);
            return (
              <button
                key={`${link.fnId}:${link.schemaId}`}
                type="button"
                data-fn-link={link.fnId}
                onClick={() => onSelect(link.schemaId, false)}
                className={ROW_CLASS}
              >
                <span className="min-w-0 truncate font-mono text-[12.5px] text-ink">
                  {schema ? schema.name : link.schemaId}
                </span>
                <KindChip kind={link.kind} />
              </button>
            );
          })}
        </div>
      ) : (
        <p className="rounded-lg border border-dashed border-line-strong px-3 py-3 text-center text-[12px] text-faint">
          No scanned schema touchpoints for this function.
        </p>
      )}
    </div>
  );
}
