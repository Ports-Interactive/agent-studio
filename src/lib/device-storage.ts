// What this device keeps of its interface: the look chosen in Settings → Appearance, the widths of
// the sidebar and the panels, the accounts' last usage readings, the agent workflows start with and
// the other choices kept for this device alone, never in the workspace, its exports or its sync.
//
// The desktop app keeps them in app data (src-tauri/core/src/device_settings.rs) and hands them to
// its window's page in a script that runs before the page's own (src-tauri/src/page_settings.rs),
// so that a fresh WebView2 profile loses none of them (docs/decisions/one-core.md). The page
// reads them from memory and asks the app to keep each change; a reload of the window keeps what
// its page holds in the session's storage, since the script hands over what was kept when the
// window was made. A browser, or an app that hands nothing over, keeps them in its local storage.

/**
 * What earlier releases of the desktop kept in WebView2's local storage, which the first page to
 * find nothing kept by the app copies over, once.
 */
export const copiedKeys = [
  'agent-studio.theme',
  'agent-studio.appearance',
  'agent-studio.rows',
  'agent-studio.appearance-newer',
  'agent-studio.opening-looks',
  'agent-studio.sidebar-width',
  'agent-studio.artifact-panel-width',
  'agent-studio.subagent-panel-width',
  'agent-studio.workflow-side-width',
  'agent-studio.workflow-chat-share',
  'agent-studio.usage-readings',
  'agent-studio.shown-limits',
  'agent-studio.instruction-warnings',
  'agent-studio.workflow-agent',
  'agent-studio.workflow-alerts',
  'agent-studio.model-lighting',
  'studio-folder-browser-hidden',
] as const;

/** Where a reload of the window finds what its page held: in the session's storage. */
export const reloadKey = 'agent-studio.device-settings';

/** What the desktop app hands its page: none while it keeps nothing. */
export type HandedSettings = { values: Readonly<Record<string, string>> | null };

declare global {
  interface Window {
    /** Defined by the desktop app before the page's own scripts run. */
    __AGENT_STUDIO_SETTINGS__?: HandedSettings;
  }
}

export type DeviceStorage = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
/**
 * Asks the app to keep a change: each name with its new text, or null to forget it. `copied`
 * changes are what an earlier release kept, which the app takes only while it keeps nothing.
 */
export type SendSettings = (
  changes: Record<string, string | null>,
  copied: boolean,
) => Promise<unknown>;

/** What a reload of the window takes up again: what the page held, and what had yet to be kept. */
type Reloaded = {
  values: Record<string, string>;
  copy?: Record<string, string>;
  changed: string[];
};

function reloaded(text: string | null | undefined): Reloaded | undefined {
  try {
    const saved: unknown = JSON.parse(text ?? 'null');
    if (!saved || typeof saved !== 'object') return undefined;
    const { values, copy, changed } = saved as Partial<Record<keyof Reloaded, unknown>>;
    const texts = (value: unknown) =>
      !!value &&
      typeof value === 'object' &&
      !Array.isArray(value) &&
      Object.values(value).every((each) => typeof each === 'string');
    if (!texts(values) || (copy !== undefined && !texts(copy))) return undefined;
    return {
      values: values as Record<string, string>,
      ...(copy !== undefined ? { copy: copy as Record<string, string> } : {}),
      changed: Array.isArray(changed)
        ? changed.filter((name): name is string => typeof name === 'string')
        : [],
    };
  } catch {
    return undefined;
  }
}

/** How long a change the app could not keep waits before it is asked again, by failures so far. */
const retryAfter = (failures: number) => Math.min(60_000, 1000 * 2 ** Math.max(0, failures - 1));

/**
 * This device's settings as the desktop app hands them over, held in memory: each change is kept
 * in the session's storage at once, for a reload, and sent to the app a moment later, one call at
 * a time, in order, again after a failure until the app has kept it.
 */
export function keptSettings({
  handed,
  session,
  legacy,
  later = (work, ms) => setTimeout(work, ms),
}: {
  handed: HandedSettings;
  session?: Pick<Storage, 'getItem' | 'setItem'>;
  /** What an earlier release kept, to copy over. */
  legacy?: Pick<Storage, 'getItem'>;
  later?: (work: () => void, ms: number) => unknown;
}) {
  const values = new Map<string, string>();
  /** Changed, and not sent yet. */
  const dirty = new Set<string>();
  /** Sent, and not answered yet. */
  const flying = new Set<string>();
  /** What an earlier release kept, until the app has taken it. */
  let copy: Record<string, string> | undefined;
  let send: SendSettings | undefined;
  let sending = false;
  let waiting = false;
  let failures = 0;

  const before = reloaded(read(() => session?.getItem(reloadKey)));
  if (before) {
    for (const [name, value] of Object.entries(before.values)) values.set(name, value);
    copy = before.copy;
    for (const name of before.changed) dirty.add(name);
  } else if (handed.values) {
    for (const [name, value] of Object.entries(handed.values)) values.set(name, value);
  } else {
    copy = {};
    for (const name of copiedKeys) {
      const value = read(() => legacy?.getItem(name));
      if (typeof value !== 'string') continue;
      values.set(name, value);
      copy[name] = value;
    }
  }
  keep();
  soon();

  function read(get: () => string | null | undefined) {
    try {
      return get();
    } catch {
      // Storage can be unavailable; what the app handed over stands.
      return undefined;
    }
  }
  /** Keeps what the page holds for a reload of the window. */
  function keep() {
    try {
      session?.setItem(
        reloadKey,
        JSON.stringify({
          values: Object.fromEntries(values),
          ...(copy ? { copy } : {}),
          changed: [...new Set([...flying, ...dirty])],
        }),
      );
    } catch {
      // A reload then takes what the app kept.
    }
  }
  function soon(ms = 0) {
    if (waiting || sending || !send || (!copy && !dirty.size)) return;
    waiting = true;
    later(() => {
      waiting = false;
      void flush();
    }, ms);
  }
  async function flush() {
    if (sending || !send) return;
    const copied = copy;
    const changes: Record<string, string | null> = {};
    if (!copied) {
      if (!dirty.size) return;
      for (const name of dirty) {
        changes[name] = values.get(name) ?? null;
        flying.add(name);
      }
      dirty.clear();
    }
    sending = true;
    let kept = false;
    try {
      await send(copied ?? changes, !!copied);
      kept = true;
    } catch {
      // Asked again a moment later.
    }
    sending = false;
    if (kept) {
      failures = 0;
      if (copied && copy === copied) copy = undefined;
    } else {
      failures++;
      for (const name of flying) dirty.add(name);
    }
    flying.clear();
    keep();
    soon(kept ? 0 : retryAfter(failures));
  }

  const storage: DeviceStorage = {
    getItem: (name) => values.get(name) ?? null,
    setItem(name, value) {
      const text = String(value);
      if (values.get(name) === text) return;
      values.set(name, text);
      dirty.add(name);
      keep();
      soon();
    },
    removeItem(name) {
      if (!values.has(name)) return;
      values.delete(name);
      dirty.add(name);
      keep();
      soon();
    },
  };
  return {
    storage,
    /** Starts sending changes with `sender`, which the page's transport gives. */
    sendWith(sender: SendSettings) {
      send = sender;
      soon();
    },
    /** Whether everything changed has been kept by the app. */
    settled: () => !copy && !dirty.size && !flying.size,
  };
}

let device: ReturnType<typeof keptSettings> | undefined;
let sender: SendSettings | undefined;

function handedSettings(): HandedSettings | undefined {
  if (typeof window === 'undefined') return undefined;
  const handed = window.__AGENT_STUDIO_SETTINGS__;
  return handed && typeof handed === 'object' && 'values' in handed ? handed : undefined;
}
function browserStorage(kind: 'localStorage' | 'sessionStorage'): Storage | undefined {
  try {
    return (globalThis as Partial<Pick<typeof globalThis, typeof kind>>)[kind];
  } catch {
    // Storage can be unavailable, as in a private window.
    return undefined;
  }
}

/** Whether this device's settings are the desktop app's, handed to this page. */
export const appKeepsSettings = () => !!handedSettings();

/**
 * Where this device keeps its settings: the desktop app's, through this page, or the browser's
 * local storage where nothing was handed over, as in the Viewer.
 */
export function deviceStorage(): DeviceStorage | undefined {
  const handed = handedSettings();
  if (!handed) return browserStorage('localStorage');
  if (!device) {
    device = keptSettings({
      handed,
      session: browserStorage('sessionStorage'),
      legacy: browserStorage('localStorage'),
    });
    if (sender) device.sendWith(sender);
  }
  return device.storage;
}

/** How this page asks the app to keep its changes (src/lib/transport.ts). */
export function sendDeviceSettingsWith(send: SendSettings) {
  sender = send;
  device?.sendWith(send);
}
