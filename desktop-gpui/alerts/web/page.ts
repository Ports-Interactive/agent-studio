// Thin browser API bridge. The paired Rust client owns all network calls,
// session checks and permission transitions.
import {
  applyAppBadge,
  closeNotifications,
  notificationConversation,
  notificationWorkflow,
  readSince,
  type StaleAlert,
} from '../../../src/lib/notifications';
import { allowed } from './policy';

const root = new URL('./', location.href);
const worker = new URL('sw.js', root).href;
const active = () => allowed(new URL(location.href));
const supported = () =>
  active() && 'Notification' in window && 'PushManager' in window && 'serviceWorker' in navigator;
const foreground = () => document.visibilityState === 'visible' && document.hasFocus();

async function registration() {
  if (!active() || !('serviceWorker' in navigator)) return null;
  // The root service worker can be a different Viewer. Never borrow that
  // registration while this application's own worker installs or updates.
  const value = await navigator.serviceWorker.getRegistration(root.href);
  return value?.scope === root.href && value.active?.scriptURL === worker ? value : null;
}

const validHash = (hash: unknown): hash is string =>
  typeof hash === 'string' && !!(notificationConversation(hash) || notificationWorkflow(hash));
type Observer = (name: string, value: string | boolean) => void;
const observers = new Set<Observer>();
let queued: string | undefined;
// A worker message can arrive before the first authenticated workspace
// opens. Once that workspace closes, retire delayed messages and reads.
let generation = 0;
let shown = '';
if ('serviceWorker' in navigator) {
  navigator.serviceWorker.addEventListener('message', async (event) => {
    const started = generation;
    if (started && !observers.size) return;
    const { type, hash } = event.data ?? {};
    if (
      event.origin !== location.origin ||
      type !== 'studio-notification-open' ||
      !validHash(hash) ||
      !event.source ||
      event.source !== (await registration().catch(() => null))?.active ||
      started !== generation
    )
      return;
    if (!observers.size) queued = hash;
    else for (const observer of observers) observer('open', hash);
  });
}
function listen(notify: Observer) {
  const changed = () => notify('foreground', foreground());
  const hide = () => notify('foreground', false);
  const route = () => {
    if (validHash(location.hash)) notify('open', location.hash);
  };
  observers.add(notify);
  window.addEventListener('focus', changed);
  window.addEventListener('blur', hide);
  window.addEventListener('pageshow', changed);
  window.addEventListener('pagehide', hide);
  window.addEventListener('hashchange', route);
  document.addEventListener('visibilitychange', changed);
  queueMicrotask(() => {
    if (!observers.has(notify)) return;
    changed();
    if (queued) {
      const hash = queued;
      queued = undefined;
      notify('open', hash);
    } else route();
  });
  return () => {
    if (observers.delete(notify) && !observers.size) {
      ++generation;
      shown = '';
      queued = undefined;
    }
    window.removeEventListener('focus', changed);
    window.removeEventListener('blur', hide);
    window.removeEventListener('pageshow', changed);
    window.removeEventListener('pagehide', hide);
    window.removeEventListener('hashchange', route);
    document.removeEventListener('visibilitychange', changed);
  };
}

function bytes(publicKey: string) {
  const key = Uint8Array.from(atob(publicKey.replace(/-/g, '+').replace(/_/g, '/')), (c) =>
    c.charCodeAt(0),
  );
  if (key.length !== 65 || key[0] !== 4) throw Error('Invalid server key.');
  return key;
}
let applying = Promise.resolve();
const api = {
  supported,
  foreground,
  listen,
  registration,
  ready: (reg: ServiceWorkerRegistration) => !reg.installing && !reg.waiting,
  clear_hash() {
    if (validHash(location.hash))
      history.replaceState(history.state, '', location.pathname + location.search);
  },
  badge(count: number) {
    if (!active()) return;
    applying = applying.then(() => applyAppBadge(navigator, count)).catch(() => {});
  },
  showing(here: string) {
    shown = here;
  },
  close(current: ServiceWorkerRegistration, here: string, staleJson: string) {
    if (!active()) return;
    const started = generation;
    const stale: StaleAlert[] = JSON.parse(staleJson);
    void closeNotifications(
      current,
      (alert) =>
        started === generation &&
        ((!!here &&
          shown === here &&
          (alert.data as { conversationId?: unknown } | null)?.conversationId === here) ||
          readSince(alert, stale)),
    ).catch(() => {});
  },
  permission: () => (supported() ? Notification.permission : 'default'),
  request_permission: () => (supported() ? Notification.requestPermission() : Promise.reject()),
  subscription: (reg: ServiceWorkerRegistration) =>
    supported() ? reg.pushManager.getSubscription() : Promise.reject(),
  matches(sub: PushSubscription, publicKey: string) {
    const current = sub.options?.applicationServerKey;
    const expected = bytes(publicKey);
    if (!current) return true;
    const key = new Uint8Array(current);
    return key.length === expected.length && key.every((value, i) => value === expected[i]);
  },
  subscribe: (reg: ServiceWorkerRegistration, publicKey: string) =>
    supported()
      ? reg.pushManager.subscribe({
          userVisibleOnly: true,
          applicationServerKey: bytes(publicKey),
        })
      : Promise.reject(),
  unsubscribe: (sub: PushSubscription) => (supported() ? sub.unsubscribe() : Promise.reject()),
  serialize: (sub: PushSubscription) => JSON.stringify(sub.toJSON()),
};
Object.defineProperty(window, 'studioAlerts', { value: Object.freeze(api) });
