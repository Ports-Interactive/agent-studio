import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { copiedKeys, keptSettings, reloadKey, type HandedSettings } from './device-storage';

/** Storage in memory, as a browser's local or session storage. */
function memory(entries: Record<string, string> = {}) {
  const map = new Map(Object.entries(entries));
  return {
    map,
    getItem: (name: string) => map.get(name) ?? null,
    setItem: (name: string, value: string) => void map.set(name, String(value)),
    removeItem: (name: string) => void map.delete(name),
  };
}

/** The desktop app as the page's sends reach it: each call, answered when the test says. */
function app() {
  const calls: { changes: Record<string, string | null>; copied: boolean }[] = [];
  const answers: { resolve: () => void; reject: (error: Error) => void }[] = [];
  const send = (changes: Record<string, string | null>, copied: boolean) => {
    calls.push({ changes, copied });
    return new Promise<void>((resolve, reject) => answers.push({ resolve, reject }));
  };
  return {
    calls,
    send,
    answer: async (error?: Error) => {
      const next = answers.shift()!;
      if (error) next.reject(error);
      else next.resolve();
      await Promise.resolve();
      await Promise.resolve();
    },
  };
}

/** A page's settings, with the moments it waits for run by the test. */
function page(handed: HandedSettings, session = memory(), legacy = memory()) {
  const pending: { work: () => void; ms: number }[] = [];
  const settings = keptSettings({
    handed,
    session,
    legacy,
    later: (work, ms) => void pending.push({ work, ms }),
  });
  return {
    ...settings,
    session,
    /** Runs what waits, and says how long each had to wait. */
    wait: () => pending.splice(0).map(({ work, ms }) => (work(), ms)),
  };
}

describe("the desktop app's settings", () => {
  it('reads what the app handed over and sends nothing until something changes', () => {
    const legacy = memory({ 'agent-studio.theme': 'dark' });
    const settings = page(
      { values: { 'agent-studio.theme': 'light', 'agent-studio.sidebar-width': '300' } },
      memory(),
      legacy,
    );
    const desktop = app();
    settings.sendWith(desktop.send);
    expect(settings.storage.getItem('agent-studio.theme')).toBe('light');
    expect(settings.storage.getItem('agent-studio.sidebar-width')).toBe('300');
    expect(settings.storage.getItem('agent-studio.appearance')).toBeNull();
    expect(settings.wait()).toEqual([]);
    expect(desktop.calls).toEqual([]);
    expect(settings.settled()).toBe(true);
    // The page's own storage is left as it was.
    settings.storage.setItem('agent-studio.theme', 'system');
    expect(legacy.map.get('agent-studio.theme')).toBe('dark');
  });

  it('copies over what an earlier release kept once, before the changes made since', async () => {
    const legacy = memory({
      'agent-studio.theme': 'light',
      'agent-studio.usage-readings': '{"version":1,"readings":{}}',
      'studio-folder-browser-hidden': '1',
      // What is no setting of this device is never copied.
      'agent-studio.window-stall': '{}',
      'agent-studio.private-workspace.v1:x:drafts': '{}',
      unrelated: 'x',
    });
    const settings = page({ values: null }, memory(), legacy);
    expect(settings.storage.getItem('agent-studio.theme')).toBe('light');
    expect(settings.storage.getItem('agent-studio.window-stall')).toBeNull();
    const desktop = app();
    // Nothing goes before the page can send.
    expect(settings.wait()).toEqual([]);
    settings.sendWith(desktop.send);
    settings.storage.setItem('agent-studio.theme', 'system');
    expect(settings.wait()).toEqual([0]);
    expect(desktop.calls).toEqual([
      {
        changes: {
          'agent-studio.theme': 'light',
          'agent-studio.usage-readings': '{"version":1,"readings":{}}',
          'studio-folder-browser-hidden': '1',
        },
        copied: true,
      },
    ]);
    await desktop.answer();
    expect(settings.wait()).toEqual([0]);
    expect(desktop.calls[1]).toEqual({
      changes: { 'agent-studio.theme': 'system' },
      copied: false,
    });
    await desktop.answer();
    expect(settings.wait()).toEqual([]);
    expect(settings.settled()).toBe(true);
    expect(legacy.map.get('agent-studio.theme')).toBe('light');
  });

  it('copies over nothing at all from a fresh install, so that nothing is copied later', async () => {
    const settings = page({ values: null }, memory(), memory({ unrelated: 'x' }));
    const desktop = app();
    settings.sendWith(desktop.send);
    settings.wait();
    expect(desktop.calls).toEqual([{ changes: {}, copied: true }]);
    await desktop.answer();
    expect(settings.settled()).toBe(true);
  });

  it('sends the changes of a moment together, one call at a time, in order', async () => {
    const settings = page({ values: { 'agent-studio.theme': 'light', gone: 'x' } });
    const desktop = app();
    settings.sendWith(desktop.send);
    settings.storage.setItem('agent-studio.theme', 'light');
    settings.storage.removeItem('never kept');
    expect(settings.wait()).toEqual([]);
    settings.storage.setItem('agent-studio.theme', 'dark');
    settings.storage.setItem('agent-studio.sidebar-width', 280 as unknown as string);
    settings.storage.removeItem('gone');
    expect(settings.wait()).toEqual([0]);
    expect(desktop.calls).toEqual([
      {
        changes: {
          'agent-studio.theme': 'dark',
          'agent-studio.sidebar-width': '280',
          gone: null,
        },
        copied: false,
      },
    ]);
    // What changes while a call is on its way waits for its answer.
    settings.storage.setItem('agent-studio.theme', 'system');
    settings.storage.setItem('agent-studio.theme', 'light');
    expect(settings.wait()).toEqual([]);
    expect(settings.settled()).toBe(false);
    await desktop.answer();
    expect(settings.wait()).toEqual([0]);
    expect(desktop.calls[1].changes).toEqual({ 'agent-studio.theme': 'light' });
    await desktop.answer();
    expect(settings.settled()).toBe(true);
    expect(settings.storage.getItem('agent-studio.sidebar-width')).toBe('280');
  });

  it('asks again after a failure, later each time, with what the page holds then', async () => {
    const settings = page({ values: {} });
    const desktop = app();
    settings.sendWith(desktop.send);
    settings.storage.setItem('agent-studio.model-lighting', 'flat');
    settings.wait();
    await desktop.answer(new Error('Cannot keep this device’s settings.'));
    settings.storage.setItem('agent-studio.workflow-agent', '{}');
    expect(settings.wait()).toEqual([1000]);
    await desktop.answer(new Error('Cannot keep this device’s settings.'));
    expect(settings.wait()).toEqual([2000]);
    expect(desktop.calls[2].changes).toEqual({
      'agent-studio.model-lighting': 'flat',
      'agent-studio.workflow-agent': '{}',
    });
    await desktop.answer();
    expect(settings.settled()).toBe(true);
    settings.storage.setItem('agent-studio.model-lighting', 'studio');
    expect(settings.wait()).toEqual([0]);
  });

  it('asks again for a copy that failed, as a copy', async () => {
    const settings = page({ values: null }, memory(), memory({ 'agent-studio.theme': 'light' }));
    const desktop = app();
    settings.sendWith(desktop.send);
    settings.wait();
    await desktop.answer(new Error('Cannot read this device’s settings.'));
    expect(settings.wait()).toEqual([1000]);
    expect(desktop.calls.map((call) => call.copied)).toEqual([true, true]);
    expect(desktop.calls[1].changes).toEqual({ 'agent-studio.theme': 'light' });
  });

  it('takes up again after a reload what the page held and what had yet to be kept', async () => {
    const session = memory();
    const legacy = memory({ 'agent-studio.theme': 'light' });
    const first = page({ values: null }, session, legacy);
    const desktop = app();
    first.sendWith(desktop.send);
    first.wait();
    // The copy is on its way, and a change waits for it, as the window reloads.
    first.storage.setItem('agent-studio.sidebar-width', '320');
    // The script hands over what the app kept when the window was made: nothing.
    const second = page({ values: null }, session, legacy);
    expect(second.storage.getItem('agent-studio.sidebar-width')).toBe('320');
    expect(second.storage.getItem('agent-studio.theme')).toBe('light');
    const after = app();
    second.sendWith(after.send);
    second.wait();
    expect(after.calls).toEqual([{ changes: { 'agent-studio.theme': 'light' }, copied: true }]);
    await after.answer();
    second.wait();
    expect(after.calls[1]).toEqual({
      changes: { 'agent-studio.sidebar-width': '320' },
      copied: false,
    });
    await after.answer();
    expect(second.settled()).toBe(true);
    // A third page finds all of it kept, and sends nothing.
    const third = page({ values: { 'agent-studio.theme': 'dark' } }, session, legacy);
    third.sendWith(app().send);
    expect(third.wait()).toEqual([]);
    expect(third.storage.getItem('agent-studio.theme')).toBe('light');
    expect(third.storage.getItem('agent-studio.sidebar-width')).toBe('320');
  });

  it('sends again after a reload a change still on its way', async () => {
    const session = memory();
    const first = page({ values: { 'agent-studio.theme': 'dark' } }, session);
    const desktop = app();
    first.sendWith(desktop.send);
    first.storage.setItem('agent-studio.theme', 'light');
    first.wait();
    expect(desktop.calls).toHaveLength(1);
    const second = page({ values: { 'agent-studio.theme': 'dark' } }, session);
    const after = app();
    second.sendWith(after.send);
    second.wait();
    expect(after.calls).toEqual([{ changes: { 'agent-studio.theme': 'light' }, copied: false }]);
  });

  it("takes what the app handed over where the session's copy cannot be read", () => {
    for (const text of ['not JSON', '[]', '{"values":{"a":1}}', '{"values":{},"copy":[]}']) {
      const settings = page({ values: { a: 'kept' } }, memory({ [reloadKey]: text }));
      expect(settings.storage.getItem('a'), text).toBe('kept');
    }
    const throwing = {
      getItem: () => {
        throw new Error('The storage is unavailable.');
      },
      setItem: () => {
        throw new Error('The storage is unavailable.');
      },
    };
    const settings = keptSettings({ handed: { values: { a: 'kept' } }, session: throwing });
    expect(settings.storage.getItem('a')).toBe('kept');
    settings.storage.setItem('a', 'changed');
    expect(settings.storage.getItem('a')).toBe('changed');
    const copying = keptSettings({ handed: { values: null }, legacy: throwing });
    expect(copying.storage.getItem('agent-studio.theme')).toBeNull();
  });
});

describe("this device's storage", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.resetModules();
  });

  it("is the app's where it handed its settings over, and else the browser's own", async () => {
    const local = memory({ 'agent-studio.theme': 'light' });
    vi.stubGlobal('localStorage', local);
    vi.stubGlobal('sessionStorage', memory());
    vi.stubGlobal('window', {});
    const browser = await import('./device-storage');
    expect(browser.appKeepsSettings()).toBe(false);
    expect(browser.deviceStorage()).toBe(local);
    vi.resetModules();
    const sent: unknown[] = [];
    vi.stubGlobal('window', {
      __AGENT_STUDIO_SETTINGS__: { values: { 'agent-studio.theme': 'system' } },
    });
    const desktop = await import('./device-storage');
    desktop.sendDeviceSettingsWith(async (changes) => void sent.push(changes));
    expect(desktop.appKeepsSettings()).toBe(true);
    const storage = desktop.deviceStorage()!;
    expect(storage).toBe(desktop.deviceStorage());
    expect(storage.getItem('agent-studio.theme')).toBe('system');
    storage.setItem('agent-studio.theme', 'dark');
    await vi.waitFor(() => expect(sent).toEqual([{ 'agent-studio.theme': 'dark' }]));
    expect(local.map.get('agent-studio.theme')).toBe('light');
  });

  it('is none outside a page', async () => {
    const { deviceStorage, appKeepsSettings } = await import('./device-storage');
    expect(deviceStorage()).toBeUndefined();
    expect(appKeepsSettings()).toBe(false);
  });
});

/**
 * Where the page may still use the browser's own storage on the desktop: what only the Viewer
 * does, and what passes from one page of the window to the next in the same run, which a fresh
 * WebView2 profile cannot meet (it is made only as the app starts). Everything else this device
 * keeps goes through `deviceStorage()`.
 */
const browserStorage: Record<string, { uses: number; why: string }> = {
  'app.html': {
    uses: 2,
    why: 'shows the theme before the app has loaded, from what device-storage.ts reads',
  },
  'lib/device-storage.ts': { uses: 5, why: 'the browser’s storage, where the app hands none over' },
  'lib/transport.ts': {
    uses: 10,
    why: 'the Viewer’s own: its workspace, sessions, installation and drafts',
  },
  'lib/window-answers.ts': {
    uses: 2,
    why: 'a stall’s record, for the next page, written while the app does not answer',
  },
  'lib/chat-calls.ts': { uses: 3, why: 'what a starter has yet to hear, for a reload alone' },
  'routes/+page.svelte': { uses: 2, why: 'the artifacts this window opened, for its session' },
};

/** What the page names in the browser's storage that is no setting of this device. */
const unsettled = [
  // A reload's copy of what the page holds (`reloadKey`).
  'agent-studio.device-settings',
  // What passes from one page of the window to the next.
  'agent-studio.window-stall',
  'agent-studio.unheard-chats',
  'agent-studio.opened-artifacts',
  // The Viewer's own.
  'agent-studio.installation',
  'agent-studio.browser-session-change',
  'agent-studio.private-workspace.v1:',
  'agent-studio.browser.v1',
  'agent-studio.browser-sync',
  'agent-studio.browser-backup',
  'agent-studio.preview.v1',
];

describe("the page's use of the browser's storage", () => {
  const root = 'src';
  const files = (folder: string): string[] =>
    readdirSync(folder, { withFileTypes: true }).flatMap((entry) =>
      entry.isDirectory()
        ? files(join(folder, entry.name))
        : /\.(ts|svelte|html)$/.test(entry.name) && !/\.test\.ts$/.test(entry.name)
          ? [join(folder, entry.name)]
          : [],
    );
  const sources = files(root).map((file) => ({
    file: file.slice(root.length + 1).replaceAll('\\', '/'),
    // What comments say of it is no use of it.
    source: readFileSync(file, 'utf8')
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .replace(/(^|[^:])\/\/.*$/gm, '$1'),
  }));

  it('keeps every setting of this device through deviceStorage()', () => {
    const uses = Object.fromEntries(
      sources
        .map(({ file, source }) => {
          const count = source.match(/\b(localStorage|sessionStorage)\b/g)?.length ?? 0;
          return [file, count] as const;
        })
        .filter(([, count]) => count),
    );
    expect(uses).toEqual(
      Object.fromEntries(Object.entries(browserStorage).map(([file, { uses }]) => [file, uses])),
    );
  });

  it('copies over every setting the page names, and nothing else', () => {
    const named = new Set(
      sources
        .filter(({ file }) => file !== 'lib/device-storage.ts')
        .flatMap(({ source }) => [
          ...source.matchAll(/['"`](agent-studio\.[\w.:-]+|studio-folder-browser-hidden)['"`]/g),
        ])
        .map((match) => match[1]),
    );
    expect(new Set(copiedKeys).size).toBe(copiedKeys.length);
    expect([...named].filter((name) => !unsettled.includes(name)).sort()).toEqual(
      [...copiedKeys].sort(),
    );
    expect(copiedKeys.filter((name) => unsettled.includes(name))).toEqual([]);
  });
});
