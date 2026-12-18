// Keep this handler paired with the GPUI registration. A sibling Viewer,
// whether installed at the origin root or another path, owns its own windows.
import {
  applyAppBadge,
  closeNotifications,
  notificationContent,
  notificationConversation,
  notificationLine,
  notificationWorkflow,
  readSince,
  type PushNotice,
  type StaleAlert,
} from '../../../src/lib/notifications';
import { allowed } from './policy';

const worker = self as unknown as ServiceWorkerGlobalScope;
const root = new URL(worker.registration.scope);
const id = (value: unknown) =>
  typeof value === 'string' ? notificationConversation('#conversation=' + value) : undefined;

function payload(event: PushEvent) {
  const notice: PushNotice = { kind: 'complete', tag: 'studio-reply' };
  let sentAt: number | undefined;
  const stale: StaleAlert[] = [];
  try {
    const value = event.data?.json();
    if (value && ['complete', 'attention', 'error', 'cancelled', 'test'].includes(value.kind)) {
      notice.kind = value.kind;
      notice.tag = notificationLine(value.tag, 100) || notice.tag;
      notice.conversationId = id(value.conversationId);
      notice.workflowId = id(value.workflowId);
      if (Number.isSafeInteger(value.pendingCount) && value.pendingCount >= 0)
        notice.pendingCount = value.pendingCount;
      if (typeof value.title === 'string') notice.title = value.title;
      if (typeof value.body === 'string') notice.body = value.body;
      if (Number.isSafeInteger(value.sentAt) && value.sentAt > 0) sentAt = value.sentAt;
      if (Array.isArray(value.close)) {
        for (const entry of value.close) {
          if (
            Array.isArray(entry) &&
            id(entry[0]) &&
            Number.isSafeInteger(entry[1]) &&
            entry[1] >= 0
          )
            stale.push([entry[0], entry[1]]);
        }
      }
    }
  } catch {
    // Even a malformed or payload-less push must show a visible notification.
  }
  return { notice, sentAt, stale };
}

async function show({ notice, sentAt, stale }: ReturnType<typeof payload>) {
  const { title, body } = notificationContent(notice);
  const unique = String(Date.now()) + ':' + Math.random();
  await Promise.all([
    worker.registration
      .showNotification(title, {
        body,
        tag: notice.tag,
        renotify: true,
        icon: new URL('icon-192.png', root).href,
        data: {
          conversationId: notice.conversationId,
          workflowId: notice.workflowId,
          sentAt,
          id: unique,
        },
      } as NotificationOptions)
      .then(() =>
        // iOS keeps separate alerts with the same tag. Show the replacement
        // before taking back older alerts or ones read on another device.
        closeNotifications(
          worker.registration,
          (alert) =>
            (alert.data as { id?: unknown } | null)?.id !== unique &&
            (alert.tag === notice.tag || readSince(alert, stale)),
        ).catch(() => {}),
      ),
    notice.pendingCount === undefined
      ? undefined
      : applyAppBadge(worker.navigator, notice.pendingCount).catch(() => {}),
  ]);
}

async function open(hash: string) {
  const windows = await worker.clients.matchAll({ type: 'window', includeUncontrolled: true });
  const client = windows.find((c) => {
    const url = new URL(c.url);
    return (
      c.frameType !== 'nested' &&
      allowed(url) &&
      url.origin === root.origin &&
      (url.pathname === root.pathname || url.pathname === root.pathname + 'index.html')
    );
  });
  if (client) {
    // Do not navigate a page with a draft or an outstanding attachment read.
    client.postMessage({ type: 'studio-notification-open', hash });
    await client.focus();
  } else {
    await worker.clients.openWindow(root.href + hash);
  }
}

if (allowed(root)) {
  // Sequence badge writes and withdrawals for pushes received together.
  let previous = Promise.resolve();
  worker.addEventListener('push', (event) => {
    const value = payload(event);
    const task = previous.then(() => show(value));
    previous = task.catch(() => {});
    event.waitUntil(task);
  });
  worker.addEventListener('notificationclick', (event) => {
    event.notification.close();
    const chat = id(event.notification.data?.conversationId);
    const flow = event.notification.data?.workflowId;
    const hash = chat
      ? '#conversation=' + chat
      : typeof flow === 'string' && notificationWorkflow('#workflow=' + flow)
        ? '#workflow=' + flow
        : '';
    event.waitUntil(open(hash));
  });
}
