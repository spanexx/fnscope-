import type { CreateProjectPayload } from '../types/index';

/**
 * Pure helpers for the New project flow. Stack values are freeform: a preset only
 * fills the inputs, and only blank required fields are ever rejected.
 */

export interface ProjectPreset {
  id: string;
  label: string;
  language: string;
  framework: string;
  database: string;
}

export const PROJECT_PRESETS: readonly ProjectPreset[] = [
  {
    id: 'typescript-nestjs-prisma',
    label: 'TypeScript + NestJS + Prisma',
    language: 'TypeScript',
    framework: 'NestJS',
    database: 'PostgreSQL + Prisma',
  },
  {
    id: 'python-fastapi-sqlalchemy',
    label: 'Python + FastAPI + SQLAlchemy',
    language: 'Python',
    framework: 'FastAPI',
    database: 'PostgreSQL + SQLAlchemy',
  },
  {
    id: 'go-gin',
    label: 'Go + Gin',
    language: 'Go',
    framework: 'Gin',
    database: 'PostgreSQL',
  },
  {
    id: 'rust-axum',
    label: 'Rust + Axum',
    language: 'Rust',
    framework: 'Axum',
    database: 'PostgreSQL + SQLx',
  },
];

/** Form state: every field is text while editing; optional blanks are dropped on submit. */
export interface BlueprintDraft {
  path: string;
  name: string;
  language: string;
  framework?: string;
  database?: string;
  notes?: string;
}

export type BlueprintField = 'path' | 'name' | 'language';

export type BlueprintErrors = Partial<Record<BlueprintField, string>>;

/** Copies a preset's stack into the draft; path, name and notes are left as typed. */
export function applyPreset(draft: BlueprintDraft, preset: ProjectPreset): BlueprintDraft {
  return {
    ...draft,
    language: preset.language,
    framework: preset.framework,
    database: preset.database,
  };
}

/** Trims every value and removes optional fields that are blank. */
export function normalizeBlueprintDraft(draft: BlueprintDraft): BlueprintDraft {
  const normalized: BlueprintDraft = {
    path: draft.path.trim(),
    name: draft.name.trim(),
    language: draft.language.trim(),
  };
  const framework = draft.framework?.trim();
  if (framework) normalized.framework = framework;
  const database = draft.database?.trim();
  if (database) normalized.database = database;
  const notes = draft.notes?.trim();
  if (notes) normalized.notes = notes;
  return normalized;
}

/** The request body for POST /api/workspace/create; blank options never reach the wire. */
export function buildCreatePayload(draft: BlueprintDraft): CreateProjectPayload {
  return normalizeBlueprintDraft(draft);
}

/** A project name is one folder component: no separators and not `.` or `..`. */
export function isSafeProjectName(name: string): boolean {
  const trimmed = name.trim();
  if (!trimmed || trimmed === '.' || trimmed === '..') return false;
  return !/[\\/]/.test(trimmed);
}

/** Returns one message per invalid required field; an empty object means the draft may be sent. */
export function validateBlueprintDraft(draft: BlueprintDraft): BlueprintErrors {
  const errors: BlueprintErrors = {};
  if (!draft.path.trim()) {
    errors.path = 'Choose a folder or type its path.';
  }
  const name = draft.name.trim();
  if (!name) {
    errors.name = 'Give the project a name.';
  } else if (!isSafeProjectName(name)) {
    errors.name = 'Use one folder name: no slashes, "." or "..".';
  }
  if (!draft.language.trim()) {
    errors.language = 'Name the language, for example TypeScript.';
  }
  return errors;
}
