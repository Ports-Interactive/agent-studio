// The release entrypoint is guarded before it starts. Test origins
// serve only the matching build and use inert platform objects.
import { readFileSync } from 'node:fs';
import { browserEntry } from '../web/entry.mjs';
import { buildAlerts } from '../alerts/build.mjs';
import { phone } from './phone.mjs';

const staticFile = (name) => readFileSync(new URL('../target/web/' + name, import.meta.url));
const release = await buildAlerts(true);
const moduleBytes = staticFile('studio_bg.wasm');
const { id, script } = browserEntry(moduleBytes);
export const files = new Map([
  ['prepare.html', ['text/html', '<!doctype html><title>Setup</title>']],
  ['index.html', ['text/html', staticFile('index.html')]],
  ['studio_bg.wasm?v=' + id, ['application/wasm', moduleBytes]],
  ['studio.js', ['text/javascript', staticFile('studio.js')]],
  ['usage-worker.js', ['text/javascript', staticFile('usage-worker.js')]],
  ['usage_bg.wasm', ['application/wasm', staticFile('usage_bg.wasm')]],
  ['usage.js', ['text/javascript', staticFile('usage.js')]],
  ['appearance.js', ['text/javascript', staticFile('appearance.js')]],
  [
    'app.js',
    [
      'text/javascript',
      'if (!window.fixture?.worker || navigator.serviceWorker !== window.fixture.worker || Notification !== window.fixture.permission) throw Error("Expected an isolated notification test");\n' +
        release.page +
        script,
    ],
  ],
  ['icon-192.png', ['image/png', staticFile('icon-192.png')]],
  ['icon-512.png', ['image/png', staticFile('icon-512.png')]],
  ['apple-touch-icon.png', ['image/png', staticFile('apple-touch-icon.png')]],
  ['manifest.webmanifest', ['application/manifest+json', staticFile('manifest.webmanifest')]],
]);
export const routes = [
  '/v1/browser-session',
  '/v1/heartbeat',
  '/v1/state/revision',
  '/v1/state/meta',
  '/v1/state/manifest',
  '/v1/state/chats',
  '/v1/state/patch',
  '/v1/drafts/read',
  '/v1/drafts/write',
  '/v1/notification-view',
  '/v1/push',
  '/v1/push/test',
  '/v1/workflows/list',
  '/v1/workflows/read',
  '/v1/workspace-admin',
  '/v1/workspace-admin/workspaces',
];

export async function alertContext(browser) {
  // Playwright's built-in blocker reads navigator.serviceWorker in every
  // sandboxed iframe and triggers SecurityError even in a blank document.
  // Reject real registrations at the prototype, replace the top-level
  // Navigator with the inert test object and fail closed before app startup.
  const context = await browser.newContext(phone);
  await context.addInitScript(() => {
    if (typeof ServiceWorkerContainer !== 'undefined')
      Object.defineProperty(ServiceWorkerContainer.prototype, 'register', {
        value() {
          throw Error('Unexpected service worker registration');
        },
      });
  });
  return context;
}
