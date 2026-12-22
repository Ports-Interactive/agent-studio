// The page reaches the app only through its one interface API (docs/RUST-MIGRATION.md, ticket 11;
// src-tauri/core/src/api.rs): every call it makes is one the API takes, or one of what only its
// window has (src-tauri/src/forward.rs), and every event it listens to is one the API tells, or the
// window's own. Both sides declare theirs in a surface.json, which their Rust tests keep current.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

type Surface = { calls: string[]; events: string[] };
const read = (file: string): Surface => JSON.parse(readFileSync(file, 'utf8'));
const api = read('src-tauri/core/src/api/surface.json');
const window = read('src-tauri/src/surface.json');
/** The window's calls for its native smoke scripts, which read and set up a whole workspace. */
const smokeOnly = ['load_workspace', 'save_workspace'];

function sources(folder: string): { file: string; text: string }[] {
  return readdirSync(folder).flatMap((name) => {
    const path = join(folder, name);
    if (statSync(path).isDirectory()) return sources(path);
    if (!/\.(ts|svelte)$/.test(name) || /\.test\.ts$/.test(name)) return [];
    return [{ file: path.replaceAll('\\', '/'), text: readFileSync(path, 'utf8') }];
  });
}
const page = sources('src');

/** Each name a page file calls the app by: `invoke('name')`, and the names it routes. */
function calledIn(text: string): string[] {
  const direct = [...text.matchAll(/\binvoke(?:<[^()]*?>)?\(\s*'([a-z0-9_]+)'/g)].map((m) => m[1]);
  // A request another device could make of this computer, by method (`routed`).
  const routed = [
    ...(/const commands = \{([\s\S]*?)\};/.exec(text)?.[1] ?? '').matchAll(/'([a-z0-9_]+)'/g),
  ].map((m) => m[1]);
  // The conversations of a saved file, read by the command it names.
  const stored = [...text.matchAll(/'(read_[a-z_]+_chats)'/g)].map((m) => m[1]);
  return [...direct, ...routed, ...stored];
}

/** Each event a page file listens to. */
function heardIn(text: string): string[] {
  return [...text.matchAll(/\b(?:listen(?:<[^()]*?>)?|hear)\(\s*'([a-z0-9-]+)'/g)].map((m) => m[1]);
}

describe('the interface API', () => {
  it('finds the calls and events of page code', () => {
    const code = `
      await invoke('relay_sync', { urgent });
      const list = await invoke<unknown[]>('background_work');
      const opened = await invoke<Opened | null>('open_workspace');
      const commands = { models: 'list_models', usage: 'read_usage' };
      readStored('read_saved_chats', refused, take);
      listen<string>('studio-notification-open', open);
      hear('studio-draw-model', draw);`;
    expect(calledIn(code)).toEqual([
      'relay_sync',
      'background_work',
      'open_workspace',
      'list_models',
      'read_usage',
      'read_saved_chats',
    ]);
    expect(heardIn(code)).toEqual(['studio-notification-open', 'studio-draw-model']);
  });

  it('keeps each call either the API’s or the window’s own', () => {
    expect(api.calls.filter((name) => window.calls.includes(name))).toEqual([]);
    expect(api.events.filter((name) => window.events.includes(name))).toEqual([]);
  });

  it('is all the page calls the app by and listens to', () => {
    const called = new Set(page.flatMap(({ text }) => calledIn(text)));
    const heard = new Set(page.flatMap(({ text }) => heardIn(text)));
    // The scan finds the page's calls, not nothing.
    expect(called.size).toBeGreaterThan(100);
    expect(heard.size).toBeGreaterThan(15);
    const known = new Set([...api.calls, ...window.calls]);
    expect(
      [...called].filter((name) => !known.has(name)).sort(),
      'The page calls the app only through its API (src-tauri/core/src/api.rs) or the window’s ' +
        'own commands (src-tauri/src/surface.json).',
    ).toEqual([]);
    expect(
      [...called].filter((name) => smokeOnly.includes(name)),
      'No interface reads or writes the whole workspace: these are for native smoke scripts.',
    ).toEqual([]);
    const told = new Set([...api.events, ...window.events]);
    expect([...heard].filter((name) => !told.has(name)).sort()).toEqual([]);
  });

  it('leaves Tauri to the page’s transport', () => {
    const tauri = page
      .filter(({ text }) => /from '@tauri-apps\/|import\('@tauri-apps\//.test(text))
      .map(({ file }) => file)
      .sort();
    expect(
      tauri,
      'Components reach the app through src/lib/transport.ts, never Tauri itself (CLAUDE.md).',
    ).toEqual(['src/lib/transport.ts', 'src/lib/window-answers.ts']);
  });
});
