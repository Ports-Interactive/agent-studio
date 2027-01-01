import { createHmac, randomUUID } from 'node:crypto';
import { closeSync, fsyncSync, openSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import webpush from 'web-push';
import { z } from 'zod';
import type { RelayJob } from '../src/lib/sync.ts';
import type { NamingMessage } from '../src/lib/pieces.ts';
import type { NamingWorkspace } from './saved-state.ts';
import { ownStop, stopCause } from '../src/lib/cut-off.ts';
import { endedWithoutRun, type Message } from '../src/lib/domain.ts';
import { toolActivitySchema } from '../src/lib/activity.ts';
import {
  attentionKeys,
  awaitingAnswer,
  chatNotification,
  messageKeys,
  noticeBodyLimit,
  noticeTitleLimit,
  notificationLine,
  requestsAttention,
  type PushNotice,
  type StaleAlert,
} from '../src/lib/notifications.ts';
import { MonitorReports, putAway } from '../src/lib/monitored-chats.ts';
import { toldEnd } from '../src/lib/started-chats.ts';
import { questionRequestSchema, type QuestionRequest } from '../src/lib/questions.ts';
import { elicitationReceiptSchema, type ElicitationReceipt } from '../src/lib/elicitations.ts';
import { proposedPlanSchema, type ProposedPlan } from '../src/lib/proposed-plans.ts';

/** The questions and MCP forms a run's job reports, newer than its conversation's checkpoint. */
function jobRequests(job: RelayJob) {
  const questions = job.events.flatMap((event) => {
    const value = event as { kind?: string; question?: unknown };
    const parsed = questionRequestSchema.safeParse(value?.question);
    return value?.kind === 'question' && parsed.success ? [parsed.data] : [];
  });
  const elicitations = job.events.flatMap((event) => {
    const value = event as { kind?: string; elicitation?: unknown };
    const parsed = elicitationReceiptSchema.safeParse(value?.elicitation);
    return value?.kind === 'elicitation' && parsed.success && parsed.data.runId === job.id
      ? [parsed.data]
      : [];
  });
  return { questions, elicitations };
}
/** The messages a run's agent sent the user while its reply goes on, as its job reports them. */
function jobInterim(job: RelayJob): NonNullable<Message['interim']> {
  return job.events.flatMap((event) => {
    const value = event as { kind?: unknown; id?: unknown; interim?: unknown };
    return value?.kind === 'progress' &&
      typeof value.id === 'string' &&
      typeof value.interim === 'string'
      ? [{ id: value.id, at: value.interim }]
      : [];
  });
}
/** A running reply's job waits for the user's answer, so its chat counts as pending. */
export function jobAwaitsAnswer(job: RelayJob): boolean {
  return job.method === 'run' && job.status === 'running' && awaitingAnswer(jobRequests(job));
}

const day = 24 * 60 * 60 * 1000;
// How long a device's alerts are remembered so reading their chat can take them back.
const week = 7 * day;
// Chats a device was alerted about, and the stale alerts its next alert takes back.
const alertsPerDevice = 64;
const staleAlertsPerPush = 20;
// A phone alert waits this long for the chat to be opened on a computer instead. A reply
// often ends while its reader is at their desk with the app behind another window, where
// only its own notification shows it; the phone should ring for what they leave unread.
const hold = 20_000;
// Browser-supplied endpoints must never turn the relay into an HTTP proxy.
export function validPushEndpoint(value: string): boolean {
  try {
    const url = new URL(value);
    return (
      url.protocol === 'https:' &&
      !url.username &&
      !url.password &&
      !url.port &&
      !url.hash &&
      (url.hostname === 'fcm.googleapis.com' ||
        url.hostname === 'updates.push.services.mozilla.com' ||
        url.hostname === 'web.push.apple.com' ||
        url.hostname.endsWith('.push.apple.com'))
    );
  } catch {
    return false;
  }
}
const base64 = (length: number) =>
  z
    .string()
    .regex(/^[a-zA-Z0-9_-]+={0,2}$/)
    .refine((s) => Buffer.from(s, 'base64url').length === length);
export const subscriptionSchema = z.object({
  endpoint: z.string().refine(validPushEndpoint),
  expirationTime: z.number().nullable().optional(),
  keys: z.object({
    p256dh: base64(65).refine((s) => Buffer.from(s, 'base64url')[0] === 4),
    auth: base64(16),
  }),
});
const noticeSchema = z.object({
  kind: z.enum(['complete', 'attention', 'error', 'cancelled', 'test']),
  conversationId: z.string().uuid().optional(),
  // A workflow's alert opens the workflow instead of a chat.
  workflowId: z.string().uuid().optional(),
  tag: z.string().max(100),
  // Bounded by chatNotification in code points, at most two UTF-16 units each; these count
  // units, with room to spare so a longer limit never makes saved alerts unreadable.
  title: z
    .string()
    .max(noticeTitleLimit * 2 + 40)
    .optional(),
  body: z
    .string()
    .max(noticeBodyLimit * 2 + 40)
    .optional(),
});
const pendingSchema = z.object({
  id: z.string().uuid(),
  subscriber: z.string().uuid(),
  notice: noticeSchema,
  // What the alert announces, so a newer line for it can replace the one still held.
  receipt: z.string().max(120).optional(),
  // The computer whose Monitors keep the chat at work: its reply completed, but the chat has not
  // finished, so the alert waits until that computer says they no longer do.
  monitor: z.string().uuid().optional(),
  // The start of that computer's app that has them, and whether the reply was read meanwhile.
  start: z.string().uuid().optional(),
  read: z.literal(true).optional(),
  // It waited so. The user moving the chat to History ends its Monitors too, which the relay can
  // hear before the move.
  waited: z.literal(true).optional(),
  created: z.number().optional(),
  expires: z.number(),
  next: z.number(),
  attempts: z.number(),
});
const subscriberSchema = z.object({
  id: z.string().uuid(),
  session: z.string(),
  actor: z.string().uuid(),
  subject: z.string(),
  subscription: subscriptionSchema,
  lastError: z.boolean().default(false),
  lastSent: z.number().optional(),
  testAt: z.number().default(0),
});
// A chat a device was alerted about. Reading it on any device makes those alerts stale, and
// the device takes them back the next time it runs: with its next alert, or in its page.
const shownSchema = z.object({
  subscriber: z.string().uuid(),
  conversationId: z.string().uuid(),
  // When the device was last sent an alert for the chat.
  sent: z.number().optional(),
  // When the chat was read after an alert: alerts sent up to then are stale.
  read: z.number().optional(),
});
const diskSchema = z.object({
  version: z.literal(1),
  keyId: z.string(),
  keys: z.object({ publicKey: base64(65), privateKey: base64(32) }),
  // No device is told of anything until this is taken back, as one of the user's computers asked.
  muted: z.literal(true).optional(),
  subscribers: z.array(subscriberSchema),
  seen: z.array(z.tuple([z.string().max(120), z.number()])).max(4000),
  // An alert this version cannot read is dropped rather than making the whole file, and
  // with it the workspace's notifications, unreadable.
  pending: z
    .array(z.unknown())
    .max(4000)
    .transform((items) =>
      items.flatMap((item) => {
        const parsed = pendingSchema.safeParse(item);
        return parsed.success ? [parsed.data] : [];
      }),
    ),
  // Absent from files written before alerts could be taken back.
  shown: z
    .array(z.unknown())
    .max(4000)
    .optional()
    .transform((items = []) =>
      items.flatMap((item) => {
        const parsed = shownSchema.safeParse(item);
        return parsed.success ? [parsed.data] : [];
      }),
    ),
});
type State = z.infer<typeof diskSchema>;
type Shown = State['shown'][number];
type Reply = Parameters<typeof chatNotification>[2];

// A job can end before the execution host's final checkpoint reaches the relay. Its retained
// events hold the current answer (each text event repeats all of it), progress comments,
// proposed plans and any error.
function jobReply(
  job: RelayJob,
  questions: QuestionRequest[],
  elicitations: ElicitationReceipt[],
): Reply {
  const blocks: Message['blocks'] = [];
  const proposedPlans: ProposedPlan[] = [];
  let answer = '';
  let error = job.error;
  for (const event of job.events) {
    const value = event as { kind?: unknown; id?: unknown; text?: unknown; proposedPlan?: unknown };
    if (value?.kind === 'proposedplan') {
      const plan = proposedPlanSchema.safeParse(value.proposedPlan);
      if (plan.success) proposedPlans.push(plan.data);
    } else if (typeof value?.text === 'string') {
      if (value.kind === 'text') answer = value.text;
      else if (value.kind === 'progress' && typeof value.id === 'string')
        blocks.push({
          type: 'activity',
          text: value.text,
          progress: { id: value.id, revision: 0 },
        });
      else if (value.kind === 'error') error ??= value.text;
    }
  }
  if (answer) blocks.push({ type: 'markdown', text: answer });
  return { blocks, error, questions, elicitations, proposedPlans, interim: jobInterim(job) };
}
export type PushSender = (
  subscription: webpush.PushSubscription,
  payload: string,
  options: webpush.RequestOptions,
) => Promise<unknown>;

export function pushService({
  directory,
  token,
  now,
  sessionActive,
  send = webpush.sendNotification,
  pendingCount,
  conversationTitle = () => undefined,
  conversationExists = () => true,
  quiet = () => false,
  isolated = () => false,
  monitors = new MonitorReports(),
  passed = () => false,
  work = ({ blocks }) => blocks as Message['blocks'],
  active = () => true,
}: {
  directory: string;
  token: string;
  now: () => number;
  sessionActive: (session: string) => boolean;
  send?: PushSender;
  pendingCount?: () => number;
  // A job reports its run's events but not the title of the chat it belongs to.
  conversationTitle?: (conversationId: string) => string | undefined;
  // An alert held for a chat deleted meanwhile is dropped.
  conversationExists?: (conversationId: string) => boolean;
  // Whether the end of a run of a chat, its latest unless one is named, tells nobody: a workflow reports it
  // instead (docs/promises/workflows.md), or the chat's agent it was for goes on with it.
  quiet?: (conversationId: string, run?: string) => boolean;
  // A chat that belongs to a workflow run, whose questions its run reports too.
  isolated?: (conversationId: string) => boolean;
  // The chats each computer's Monitors keep at work, as its heartbeats say.
  monitors?: MonitorReports;
  // Whether a chat left this reply behind: it is gone, or replied again since.
  passed?: (conversationId: string, runId: string) => boolean;
  // The blocks of a message with those it names (src/lib/pieces.ts), but for what `except` names already.
  work?: (message: NamingMessage, except?: NamingMessage) => Message['blocks'];
  active?: () => boolean;
}) {
  const file = join(directory, 'web-push.json');
  const keyId = createHmac('sha256', token).update('web-push-v1').digest('hex');
  let state: State;
  let saved = '';
  let unavailable = false;
  const views = new Map<
    string,
    {
      revision: number;
      conversationId: string | null;
      seenAt: number;
      session?: string;
    }
  >();
  // When each chat was last open in a visible, focused window, so an alert held for a
  // computer is dropped even when its reader has since moved on to another chat. A few
  // readings per chat, newest last: a session revoked later must not hide an earlier one.
  const read = new Map<string, { at: number; session?: string }[]>();
  function viewing(notice: PushNotice): boolean {
    return (
      notice.kind !== 'test' &&
      !!notice.conversationId &&
      [...views.values()].some(
        (view) =>
          view.conversationId === notice.conversationId &&
          now() - view.seenAt < 15_000 &&
          (!view.session || sessionActive(view.session)),
      )
    );
  }
  function covered(item: State['pending'][number]): boolean {
    const id = item.notice.conversationId;
    if (!id) return false;
    if (!conversationExists(id) || viewing(item.notice) || item.read) return true;
    const since = item.created ?? item.expires - day;
    return (read.get(id) ?? []).some(
      (last) => last.at >= since && (!last.session || sessionActive(last.session)),
    );
  }
  /** The run of the reply an alert announces the end of. */
  const announced = (item: State['pending'][number]) => item.receipt?.split(':')[0] ?? '';
  /** The computer whose Monitors keep the chat at work, though this reply of it completed. */
  function keeper(kind: PushNotice['kind'], conversationId?: string): string | undefined {
    return kind === 'complete' && conversationId
      ? monitors.keeper(conversationId, now())
      : undefined;
  }
  /**
   * Alerts as the computers' Monitors leave them. One whose chat they keep at work waits, also when
   * that is heard only after its reply's end. Once their computer says they no longer do, the chat
   * finishes: its alert starts its wait for a computer now, whoever read the chat before, unless
   * the chat is on screen, left that reply behind or ends quietly. A computer that fell silent, as
   * one turned off, or whose app started anew, finishes nothing: its alert goes out only if nobody
   * read the reply since, and otherwise waits for a silent computer to come back, for a day.
   */
  function monitored(next: State): State {
    next.pending = next.pending.flatMap((item) => {
      const chat = item.notice.conversationId;
      const by = keeper(item.notice.kind, chat);
      if (by) {
        const start = monitors.start(by);
        if (item.monitor === by && item.start === start) return [item];
        return [{ ...item, monitor: by, ...(start ? { start } : {}) }];
      }
      if (!item.monitor || !chat) return [item];
      const word = monitors.word(item.monitor, now(), item.start);
      if (word === 'awaited') return [item];
      if (passed(chat, announced(item)) || quiet(chat, announced(item))) return [];
      if (word !== 'said' && covered(item))
        return word === 'silent' && item.expires > now() ? [item] : [];
      if (viewing(item.notice)) return [];
      const { monitor, start, read, ...finished } = item;
      const created = word === 'said' ? now() : item.created;
      return [{ ...finished, waited: true, created, next: now() + hold, expires: now() + day }];
    });
    return next;
  }
  function save(next: State) {
    // A rotated/disabled workspace can be replaced while a delivery is in
    // flight. Its old instance must never overwrite the replacement's file.
    if (!active()) throw new Error('Notification workspace is no longer active.');
    const bytes = JSON.stringify(next);
    if (bytes === saved) return;
    const temporary = `${file}.tmp`;
    writeFileSync(temporary, bytes, { mode: 0o600 });
    const fd = openSync(temporary, 'r+');
    try {
      fsyncSync(fd);
    } finally {
      closeSync(fd);
    }
    renameSync(temporary, file);
    state = next;
    saved = bytes;
    unavailable = false;
  }
  try {
    state = diskSchema.parse(JSON.parse(readFileSync(file, 'utf8')));
    saved = JSON.stringify(state);
    if (state.keyId !== keyId)
      save({ ...state, keyId, subscribers: [], pending: [], seen: [], shown: [] });
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'ENOENT')
      throw new Error('Push notification data is unreadable; preserved without overwriting.');
    state = {
      version: 1,
      keyId,
      keys: webpush.generateVAPIDKeys(),
      subscribers: [],
      pending: [],
      seen: [],
      shown: [],
    };
    save(state);
  }
  function pruned(): State {
    const subscribers = state.subscribers.filter(
      (s) =>
        sessionActive(s.session) &&
        (s.subscription.expirationTime == null || s.subscription.expirationTime > now()),
    );
    const devices = new Set(subscribers.map((s) => s.id));
    return {
      ...state,
      subscribers,
      seen: state.seen.filter(([, expires]) => expires > now()),
      pending: state.pending.filter(
        (p) => (p.monitor || p.expires > now()) && subscribers.some((s) => s.id === p.subscriber),
      ),
      shown: state.shown.filter(
        (s) => devices.has(s.subscriber) && Math.max(s.sent ?? 0, s.read ?? 0) > now() - week,
      ),
    };
  }
  /** Records that `subscriber` was sent an alert for the chat at `at`. */
  function alerted(next: State, subscriber: string, conversationId: string, at: number) {
    const entry = next.shown.find(
      (s) => s.subscriber === subscriber && s.conversationId === conversationId,
    );
    const others = next.shown.filter((s) => s !== entry);
    const own = others.filter((s) => s.subscriber === subscriber);
    // Newest last, so the bounds drop the chats a device was alerted about longest ago.
    const dropped = new Set(own.slice(0, Math.max(0, own.length - (alertsPerDevice - 1))));
    next.shown = [
      ...others.filter((s) => !dropped.has(s)),
      { ...entry, subscriber, conversationId, sent: at },
    ].slice(-4000);
  }
  // Alerts sent for the chat that no reading has covered yet.
  const unread = (s: Shown, conversationId: string) =>
    s.conversationId === conversationId && s.sent !== undefined && (s.read ?? -1) < s.sent;
  /** The chat was read, or deleted: every device's alerts for it so far are stale. */
  function readAlerts(next: State, conversationId: string) {
    next.shown = next.shown.map((s) => (unread(s, conversationId) ? { ...s, read: now() } : s));
  }
  /** The stale alerts a device still shows, newest reading first. */
  function staleFor(next: State, subscriber: string): StaleAlert[] {
    return next.shown
      .filter((s) => s.subscriber === subscriber && s.read !== undefined)
      .sort((a, b) => b.read! - a.read!)
      .map((s) => [s.conversationId, s.read!]);
  }
  /**
   * Queues the alert `receipt` names once, building its text only when it goes out. An alert
   * still waiting takes the newest line for what it announces: a question tool alerts as it
   * begins, and its question is recorded seconds later, within the hold.
   */
  function enqueue(next: State, receipt: string, build: () => PushNotice, only?: string) {
    if (next.seen.some(([key]) => key === receipt)) {
      if (!next.pending.some((p) => p.receipt === receipt)) return;
      const { title, body } = build();
      next.pending = next.pending.map((p) =>
        p.receipt === receipt ? { ...p, notice: { ...p.notice, title, body } } : p,
      );
      return;
    }
    const notice = build();
    next.seen = [...next.seen.slice(-3999), [receipt, now() + day]];
    // Nor later, once alerts are wanted again.
    if (next.muted && notice.kind !== 'test') return;
    const monitor = keeper(notice.kind, notice.conversationId);
    // Record the receipt even when read in foreground; never replay it on blur. A chat its Monitors
    // keep at work has not finished yet, so whoever reads it now has not read its end.
    if (!monitor && viewing(notice)) return;
    for (const subscriber of next.subscribers) {
      if (only && subscriber.id !== only) continue;
      next.pending.push({
        id: randomUUID(),
        subscriber: subscriber.id,
        notice,
        receipt,
        ...(monitor ? { monitor, start: monitors.start(monitor) } : {}),
        created: now(),
        expires: now() + day,
        // A test is a button the reader is waiting on; chat alerts wait for the computer.
        next: notice.kind === 'test' ? now() : now() + hold,
        attempts: 0,
      });
    }
    // Keep bounded storage even if every push provider is offline for a day.
    next.pending = next.pending.slice(-4000);
  }
  let draining = false;
  let waking: ReturnType<typeof setTimeout> | undefined;
  // The server sweeps every ten seconds, which is coarse for a held alert. Wake at the
  // moment the next one is due so its delay stays the one this service decided on.
  function wake() {
    if (waking) clearTimeout(waking);
    waking = undefined;
    // Unwritable storage is the server's ten-second sweep to keep retrying, not this.
    if (unavailable) return;
    const due = state.pending.reduce(
      (soonest, p) => (p.monitor ? soonest : Math.min(soonest, p.next)),
      Number.POSITIVE_INFINITY,
    );
    if (!Number.isFinite(due)) return;
    waking = setTimeout(
      () => {
        waking = undefined;
        void drain();
      },
      Math.min(60_000, Math.max(250, due - now())),
    );
    waking.unref();
  }
  async function drain() {
    if (draining || !active()) return;
    draining = true;
    try {
      save(monitored(pruned()));
      // Bounded sequential delivery. No response bodies or endpoints in errors/logs.
      for (let count = 0; count < 20; count++) {
        const item = state.pending.find((p) => !p.monitor && p.next <= now());
        if (!item) break;
        const subscriber = state.subscribers.find((s) => s.id === item.subscriber);
        if (!subscriber || !sessionActive(subscriber.session)) {
          save(pruned());
          continue;
        }
        // A reader may open the chat while the hold or a failed delivery waits.
        if (covered(item)) {
          save({ ...state, pending: state.pending.filter((p) => p.id !== item.id) });
          continue;
        }
        // In the clock readings use, and recorded before the alert goes out so reading its
        // chat while it is in flight still takes it back.
        const sentAt = now();
        const stale = staleFor(state, subscriber.id).slice(0, staleAlertsPerPush);
        if (item.notice.conversationId) {
          const next = pruned();
          alerted(next, subscriber.id, item.notice.conversationId, sentAt);
          save(next);
        }
        let failed = false,
          gone = false;
        try {
          // Read the current total for every attempt, including delayed retries.
          // Do not increment per notification: one chat can send several alerts.
          const notice = {
            ...item.notice,
            ...(pendingCount ? { pendingCount: pendingCount() } : {}),
            sentAt,
            // Every alert repeats them until the device's page takes them, because a push
            // service replaces an alert it still holds with a later one of the same topic.
            ...(stale.length ? { close: stale } : {}),
          };
          await send(subscriber.subscription, JSON.stringify(notice), {
            TTL: Math.max(0, Math.floor((item.expires - now()) / 1000)),
            // A reply the reader is waiting for is time-sensitive: normal urgency lets a
            // push service hold it for a dozing phone until its next maintenance window,
            // which delivered alerts minutes after the answer they announce.
            urgency: 'high',
            timeout: 10_000,
            topic: createHmac('sha256', token)
              .update(item.notice.tag)
              .digest('base64url')
              .slice(0, 32),
            vapidDetails: { subject: subscriber.subject, ...state.keys },
          });
        } catch (error) {
          failed = true;
          gone = [404, 410].includes((error as { statusCode?: number }).statusCode ?? 0);
        }
        if (!active()) return;
        const next = pruned();
        const current = next.subscribers.find((s) => s.id === subscriber.id);
        if (
          current &&
          JSON.stringify(current.subscription) !== JSON.stringify(subscriber.subscription)
        ) {
          // A browser may renew its endpoint while an older delivery is in flight.
          // An old 410 must not revoke the replacement subscription.
          save(next);
          continue;
        }
        if (gone) {
          next.subscribers = next.subscribers.filter((s) => s.id !== subscriber.id);
          next.pending = next.pending.filter((p) => p.subscriber !== subscriber.id);
          next.shown = next.shown.filter((s) => s.subscriber !== subscriber.id);
        } else {
          next.subscribers = next.subscribers.map((s) =>
            s.id === subscriber.id
              ? { ...s, lastError: failed, ...(failed ? {} : { lastSent: now() }) }
              : s,
          );
          next.pending = next.pending.flatMap((p) =>
            p.id !== item.id
              ? [p]
              : failed
                ? [
                    {
                      ...p,
                      attempts: p.attempts + 1,
                      next: now() + Math.min(300_000, 10_000 * 2 ** Math.min(p.attempts, 5)),
                    },
                  ]
                : [],
          );
        }
        save(next);
      }
    } catch {
      unavailable = true;
    } finally {
      draining = false;
      if (active()) wake();
    }
  }
  function changed(before: NamingWorkspace, after: NamingWorkspace) {
    try {
      const next = pruned();
      const earlier = new Map(before.conversations.map((c) => [c.id, c]));
      for (const conversation of after.conversations) {
        const previous = earlier.get(conversation.id);
        // The user put the chat away, and its Monitors with it: their end tells nothing.
        if (previous && putAway(previous, conversation))
          next.pending = next.pending.filter(
            (p) => p.notice.conversationId !== conversation.id || !(p.monitor || p.waited),
          );
        // What it answers another chat's agent is that one's news, but for what it asks the user meanwhile, and
        // leaves the reply before it the last they hear of.
        const { messages } = conversation;
        for (const message of new Set([messages[toldEnd(messages) - 1], messages.at(-1)])) {
          // A compaction a computer ran while the chat was idle is no news (src/lib/idle-compact.ts).
          if (!message || message.role !== 'assistant' || !message.runId || message.idleCompact)
            continue;
          // A conflict copy's reply, or one its computer found abandoned, ended without its run.
          // Its run's own end alerts once, under the receipt a copy's would have taken.
          if (endedWithoutRun(message)) continue;
          const old = previous?.messages.find((m) => m.id === message.id);
          // Ignore imported history and old checkpoint replays, but include fast
          // replies that finish between two relay syncs.
          const created = Date.parse(message.createdAt);
          if (
            !old &&
            (!Number.isFinite(created) || created < now() - 300_000 || created > now() + 60_000)
          )
            continue;
          const base = { conversationId: conversation.id, tag: `studio-${message.runId}` };
          const status = message.status;
          if (isolated(conversation.id)) continue;
          // What it said is there whatever it names, and what it did is read where an alert tells of it.
          const said = message as Message;
          const did = () => work(message);
          // One a stop cut off waits for its user to go on. A stop of their own doing is no news to them.
          const cut = status === 'running' ? undefined : message.cutOff;
          if (cut && ownStop(cut)) {
            // Nor is the end of the request that ran it, which may have come first.
            next.pending = next.pending.filter((p) => p.receipt !== `${message.runId}:terminal`);
            continue;
          }
          if (cut && (!old || old.status === 'running')) {
            if (quiet(conversation.id, message.runId)) continue;
            enqueue(next, `${message.runId}:terminal`, () => ({
              ...base,
              kind: 'attention',
              title: notificationLine(conversation.title, noticeTitleLimit),
              body: `Cut off as ${stopCause(cut)}`,
            }));
          } else if (status !== 'running' && (!old || old.status === 'running')) {
            // One its Monitors keep at work is judged when it finishes.
            if (!keeper(status, conversation.id) && quiet(conversation.id, message.runId)) continue;
            enqueue(next, `${message.runId}:terminal`, () => ({
              ...base,
              kind: status,
              ...chatNotification(status, conversation, said, 'terminal', did),
            }));
          } else if (status === 'running') {
            // What a reply is asking may have come as part of a piece it closed meanwhile.
            const asking = { ...said, blocks: work(message, old) };
            // Keys already announced still refresh an alert that is being held.
            for (const key of attentionKeys(asking))
              enqueue(next, `${message.runId}:${key}`, () => ({
                ...base,
                kind: 'attention',
                ...chatNotification('attention', conversation, asking, key),
              }));
            // What its agent tells the user while the reply goes on, perhaps for days.
            if (message.interim?.length && !quiet(conversation.id, message.runId))
              for (const key of messageKeys(message, now()))
                enqueue(next, `${message.runId}:${key}`, () => ({
                  ...base,
                  kind: 'complete',
                  ...chatNotification('complete', conversation, said, key, did),
                }));
          }
        }
      }
      // A deleted chat's alerts lead nowhere.
      const kept = new Set(after.conversations.map((c) => c.id));
      for (const { id } of before.conversations) if (!kept.has(id)) readAlerts(next, id);
      save(next);
      void drain();
    } catch {
      unavailable = true;
    }
  }
  return {
    changed,
    drain,
    /** A computer said which chats its Monitors keep at work, which concerns few alerts. */
    monitorsHeard(computer: string) {
      const moved = state.pending.some((p) => {
        const by = keeper(p.notice.kind, p.notice.conversationId);
        return by !== p.monitor && (by === computer || p.monitor === computer);
      });
      if (moved) void drain();
    },
    view(source: string, revision: number, conversationId: string | null, session?: string) {
      for (const [id, view] of views)
        if (now() - view.seenAt >= day || (view.session && !sessionActive(view.session)))
          views.delete(id);
      const old = views.get(source);
      if (old && revision <= old.revision) return;
      views.set(source, { revision, conversationId, seenAt: now(), session });
      if (!conversationId || (session && !sessionActive(session))) return;
      // Newest last, so the oldest records are the ones this bounded map drops.
      const readings = [...(read.get(conversationId) ?? []), { at: now(), session }].slice(-8);
      read.delete(conversationId);
      read.set(conversationId, readings);
      for (const [id, last] of read) {
        if (read.size <= 1000 && now() - (last.at(-1)?.at ?? 0) < day) break;
        read.delete(id);
      }
      // Its alerts so far are stale wherever they show, and one its Monitors hold back remembers
      // that, should their computer never tell how they ended. Most readings find none left.
      const waits = (p: State['pending'][number]) =>
        !!p.monitor && !p.read && p.notice.conversationId === conversationId;
      if (state.shown.some((s) => unread(s, conversationId)) || state.pending.some(waits))
        try {
          const next = pruned();
          readAlerts(next, conversationId);
          next.pending = next.pending.map((p) => (waits(p) ? { ...p, read: true } : p));
          save(next);
        } catch {
          unavailable = true;
        }
    },
    /** Hands a device's page its alerts for chats read since they arrived, to close them. */
    stale(session: string): StaleAlert[] {
      const subscriber = state.subscribers.find((s) => s.session === session);
      if (!subscriber || !sessionActive(session)) return [];
      const alerts = staleFor(state, subscriber.id);
      if (alerts.length)
        try {
          const next = pruned();
          next.shown = next.shown.flatMap((s) => {
            if (s.subscriber !== subscriber.id || s.read === undefined) return [s];
            // An alert sent after the reading stays until its chat is read again.
            const { read, ...rest } = s;
            return rest.sent !== undefined && rest.sent > read ? [rest] : [];
          });
          save(next);
        } catch {
          unavailable = true;
        }
      return alerts;
    },
    jobUpdated(job: RelayJob) {
      if (job.method !== 'run') return;
      const request = z
        .object({
          runId: z.string().uuid(),
          conversationId: z.string().uuid(),
          // The chat whose agent hears what comes of it, of which its own chat may have yet to tell here.
          worksFor: z.string().uuid().optional(),
        })
        .safeParse(job.args.request);
      if (!request.success || request.data.runId !== job.id) return;
      const { questions, elicitations } = jobRequests(job);
      const attention =
        questions.length || elicitations.length
          ? attentionKeys({ blocks: [], questions, elicitations }).length > 0
          : job.events.some((event) => {
              const value = event as { kind?: string; tool?: unknown };
              const tool = toolActivitySchema.safeParse(value?.tool);
              return (
                value?.kind === 'tool' &&
                tool.success &&
                requestsAttention({ blocks: [{ type: 'activity', text: '', tool: tool.data }] })
              );
            });
      const kind = ['complete', 'error', 'cancelled'].includes(job.status)
        ? (job.status as 'complete' | 'error' | 'cancelled')
        : attention
          ? 'attention'
          : undefined;
      const chat = request.data.conversationId;
      const endsQuietly = () => !!request.data.worksFor || quiet(chat, job.id);
      // What its agent told the user while the reply goes on.
      const told =
        job.status === 'running' && !endsQuietly()
          ? messageKeys({ interim: jobInterim(job) }, now())
          : [];
      if ((!kind && !told.length) || isolated(chat)) return;
      // One its Monitors keep at work is judged when it finishes, but for what an agent hears, which stays that
      // one's.
      const judged = !request.data.worksFor && !!kind && !!keeper(kind, chat);
      if (kind && kind !== 'attention' && !judged && endsQuietly()) return;
      // As `changed` tells of the chat itself, which may come after its request ended.
      const cut = job.status === 'running' ? undefined : job.cutOff;
      if (cut && (ownStop(cut) || endsQuietly())) return;
      try {
        const next = pruned();
        // Built at most once per update, and only for an alert that goes out or is refreshed.
        let reply: Reply | undefined;
        const alert = (kind: 'complete' | 'error' | 'cancelled' | 'attention', key: string) =>
          enqueue(next, `${job.id}:${key}`, () => ({
            kind,
            conversationId: request.data.conversationId,
            tag: `studio-${job.id}`,
            ...chatNotification(
              kind,
              { title: conversationTitle(request.data.conversationId) ?? '' },
              (reply ??= jobReply(job, questions, elicitations)),
              key,
            ),
          }));
        if (cut)
          enqueue(next, `${job.id}:terminal`, () => ({
            kind: 'attention',
            conversationId: chat,
            tag: `studio-${job.id}`,
            title: notificationLine(conversationTitle(chat) ?? '', noticeTitleLimit),
            body: `Cut off as ${stopCause(cut)}`,
          }));
        else if (kind)
          for (const key of kind === 'attention'
            ? questions.length || elicitations.length
              ? attentionKeys({ blocks: [], questions, elicitations })
              : ['attention']
            : ['terminal'])
            alert(kind, key);
        for (const key of told) alert('complete', key);
        save(next);
        void drain();
      } catch {
        unavailable = true;
      }
    },
    /**
     * The alerts a workflow run raised (a question, a Notify step, its end), each once, under
     * the workflow's title.
     */
    workflowAlerts(
      runId: string,
      title: string,
      alerts: { id: string; kind: 'question' | 'notify' | 'completed' | 'failed'; text: string }[],
    ) {
      if (!alerts.length) return;
      try {
        const next = pruned();
        for (const alert of alerts)
          enqueue(next, `workflow:${runId}:${alert.id}`, () => ({
            kind:
              alert.kind === 'question'
                ? 'attention'
                : alert.kind === 'failed'
                  ? 'error'
                  : 'complete',
            workflowId: runId,
            tag: `studio-workflow-${runId}`,
            title: notificationLine(title, noticeTitleLimit),
            body: notificationLine(
              alert.kind === 'question' ? `Question: ${alert.text}` : alert.text,
              noticeBodyLimit,
            ),
          }));
        save(next);
        void drain();
      } catch {
        unavailable = true;
      }
    },
    /**
     * Commands of these chats on a computer wait for PowerShell, which was found at `since` not to start
     * there: told once, however often the computer says so.
     */
    commandsHang(computer: string, { since, chats }: { since: number; chats: string[] }) {
      const receipt = `powershell:${computer}:${since}`;
      const chat = chats.find((id) => conversationExists(id));
      if (!chat || state.seen.some(([key]) => key === receipt)) return;
      try {
        const next = pruned();
        const waits =
          chats.length === 1 ? 'A command waits' : `Commands of ${chats.length} chats wait`;
        enqueue(next, receipt, () => ({
          kind: 'attention',
          conversationId: chat,
          tag: `studio-powershell-${computer}`,
          title: 'PowerShell does not start',
          body: `${waits} for it. Only a restart of the computer helps.`,
        }));
        save(next);
        void drain();
      } catch {
        unavailable = true;
      }
    },
    status(session: string) {
      const subscriber = pruned().subscribers.find((s) => s.session === session);
      return {
        publicKey: state.keys.publicKey,
        enabled: !!subscriber,
        unavailable,
        deliveryFailed: subscriber?.lastError ?? false,
        lastSent: subscriber?.lastSent,
        ...(state.muted ? { muted: true } : {}),
      };
    },
    /** The sessions whose devices take alerts. */
    subscribed: () => new Set(pruned().subscribers.map((s) => s.session)),
    /** Whether the devices are told of chats. */
    tells: () => !state.muted,
    /** Has every device told of chats again, or none. */
    tell(on: boolean) {
      const { muted: _, ...next } = pruned();
      save(on ? next : { ...next, muted: true, pending: [] });
    },
    subscribe(session: string, actor: string, value: unknown, origin: string) {
      const subscription = subscriptionSchema.parse(value);
      const next = pruned();
      const existing = next.subscribers.find((s) => s.session === session);
      // Re-pairing the same browser replaces ownership without duplicating pushes.
      next.subscribers = next.subscribers.filter(
        (s) => s.session !== session && s.subscription.endpoint !== subscription.endpoint,
      );
      next.subscribers.push({
        id: existing?.id ?? randomUUID(),
        session,
        actor,
        subscription,
        subject: origin.startsWith('https:') ? origin : 'mailto:admin@localhost',
        lastError: false,
        testAt: existing?.testAt ?? 0,
      });
      save(next);
    },
    unsubscribe(session: string) {
      const next = pruned();
      const ids = new Set(next.subscribers.filter((s) => s.session === session).map((s) => s.id));
      next.subscribers = next.subscribers.filter((s) => s.session !== session);
      next.pending = next.pending.filter((p) => !ids.has(p.subscriber));
      next.shown = next.shown.filter((s) => !ids.has(s.subscriber));
      save(next);
    },
    test(session: string) {
      const next = pruned();
      const subscriber = next.subscribers.find((s) => s.session === session);
      if (!subscriber) throw new Error('Enable notifications on this device first.');
      next.subscribers = next.subscribers.map((s) =>
        s.id === subscriber.id ? { ...s, testAt: now() } : s,
      );
      enqueue(next, randomUUID(), () => ({ kind: 'test', tag: 'studio-test' }), subscriber.id);
      save(next);
      void drain();
    },
  };
}
