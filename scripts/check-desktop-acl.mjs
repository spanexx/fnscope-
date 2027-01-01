#!/usr/bin/env node
/**
 * Guards the Tauri capability allowlist against the desktop UI.
 *
 * The loopback webview is a remote origin, so every app command it invokes has
 * to be named in `permissions/app.toml`. A command missing there fails at
 * runtime ("not allowed by ACL") only after a user clicks; this check turns
 * that into a build failure.
 */
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const PERMISSIONS = join(ROOT, 'apps/desktop/src-tauri/permissions/app.toml');
const DESKTOP_SRC = join(ROOT, 'apps/desktop/src-tauri/src');
const UI_SRC = join(ROOT, 'ui/src');

function walk(dir, out = []) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === 'node_modules' || entry.name === 'target') continue;
    const full = join(dir, entry.name);
    if (entry.isDirectory()) walk(full, out);
    else out.push(full);
  }
  return out;
}

/** App commands the webview calls through `desktopInvoke`. */
function invokedCommands() {
  const found = new Set();
  const call = /desktopInvoke(?:<[^>]*>)?\(\s*['"]([a-z0-9_]+)['"]/g;
  for (const file of walk(UI_SRC)) {
    if (!/\.(ts|tsx)$/.test(file)) continue;
    for (const match of readFileSync(file, 'utf8').matchAll(call)) found.add(match[1]);
  }
  return found;
}

/** Commands registered on the Tauri app builder. */
function registeredCommands() {
  const found = new Set();
  const command = /#\[tauri::command\]\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([a-z0-9_]+)/g;
  for (const file of walk(DESKTOP_SRC)) {
    if (!file.endsWith('.rs')) continue;
    for (const match of readFileSync(file, 'utf8').matchAll(command)) found.add(match[1]);
  }
  return found;
}

/** Commands granted by the app's capability allowlist. */
function allowedCommands() {
  const text = readFileSync(PERMISSIONS, 'utf8');
  const block = text.match(/commands\.allow\s*=\s*\[([\s\S]*?)\]/);
  if (!block) throw new Error(`${PERMISSIONS} has no commands.allow list`);
  return new Set([...block[1].matchAll(/"([a-z0-9_]+)"/g)].map((match) => match[1]));
}

function main() {
  for (const path of [PERMISSIONS, DESKTOP_SRC, UI_SRC]) {
    if (!existsSync(path)) throw new Error(`missing ${path}`);
  }
  const invoked = invokedCommands();
  const registered = registeredCommands();
  const allowed = allowedCommands();

  const unknown = [...invoked].filter((name) => !registered.has(name));
  const denied = [...invoked].filter((name) => registered.has(name) && !allowed.has(name));

  if (unknown.length > 0) {
    throw new Error(`UI invokes a command that is not registered: ${unknown.join(', ')}`);
  }
  if (denied.length > 0) {
    throw new Error(
      `desktop ACL denies ${denied.join(', ')}; add them to ${PERMISSIONS}`,
    );
  }
  console.log(`DESKTOP_ACL_OK (${invoked.size} invoked, ${registered.size} registered)`);
}

try {
  main();
} catch (error) {
  console.error(`DESKTOP_ACL_FAIL: ${error.message}`);
  process.exit(1);
}
