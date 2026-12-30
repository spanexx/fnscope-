/** Shared JSON HTTP primitives; domain API modules depend on this narrow facade. */

/** HTTP failure with the status kept for the compatibility fallback decision. */
export class ApiError extends Error {
  readonly status: number;
  /** Parsed JSON error body, when the server returned one (409 referrers). */
  readonly body?: unknown;

  constructor(message: string, status: number, body?: unknown) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.body = body;
  }
}

/** Boolean record guard shared by every response normalizer. */
export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** String field reader with a typed fallback. */
export function asString(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

/** Finite number field reader with a typed fallback. */
export function asNumber(value: unknown, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

/** First non-nullish alias across wire spellings. */
export function firstDefined(...values: unknown[]): unknown {
  return values.find((value) => value !== undefined && value !== null);
}

/** Throws `ApiError` on a non-2xx status without reading the body. */
export async function requestJson(url: string, init?: RequestInit): Promise<unknown> {
  const response = await fetch(url, {
    headers: { Accept: 'application/json' },
    ...init,
  });
  if (!response.ok) {
    throw new ApiError(`${url} returned HTTP ${response.status}`, response.status);
  }
  const text = await response.text();
  try {
    return JSON.parse(text);
  } catch {
    throw new SyntaxError(`${url} did not return JSON`);
  }
}

/** Keeps a readable server `error` message instead of only the HTTP status. */
export async function requestJsonDetailed(url: string, init?: RequestInit): Promise<unknown> {
  const response = await fetch(url, {
    ...init,
    headers: { Accept: 'application/json', ...(init?.headers || {}) },
  });
  let raw: unknown = null;
  let text: string | null = null;
  try {
    if (typeof response.text === 'function') {
      text = await response.text();
      raw = JSON.parse(text);
    } else {
      raw = await response.json();
    }
  } catch {
    if (!response.ok) {
      throw new ApiError(
        text?.trim() || `${url} returned HTTP ${response.status}`,
        response.status
      );
    }
    throw new SyntaxError(`${url} returned a non-JSON body`);
  }
  if (!response.ok) {
    const message = isRecord(raw)
      ? asString(raw.error, `${url} returned HTTP ${response.status}`)
      : `${url} returned HTTP ${response.status}`;
    throw new ApiError(message, response.status, raw);
  }
  return raw;
}

/** Fetch wrapper for 204 routes; keeps the server's JSON error text. */
export async function requestNoContent(url: string, init?: RequestInit): Promise<void> {
  const response = await fetch(url, {
    ...init,
    headers: { Accept: 'application/json', ...(init?.headers || {}) },
  });
  if (response.ok) return;
  let raw: unknown = null;
  try {
    raw = await response.json();
  } catch {
    // A non-JSON error still carries its status.
  }
  const message = isRecord(raw) ? asString(raw.error, `${url} returned HTTP ${response.status}`) : `${url} returned HTTP ${response.status}`;
  throw new ApiError(message, response.status, raw);
}
