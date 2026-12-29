/**
 * Reads the replies of the chats for the limit estimate (src/lib/limit-use.ts) and the cost report:
 * when each ran and worked, what it cost, and the account readings it saved.
 */
import { untrack } from 'svelte';
import { costedReply, ownCosts, type CostedReply } from './claude-costs';
import { detached, liveField } from './detached';
import type { TokenUsage } from './domain';
import type { ReplyRecord, Waits } from './limit-use';
import { replyTokens, type AccountUsage } from './spend';
import type { TimeSpent } from './time-spent';
import { syntheticModel } from './usage-limits';

const noWaits: Waits = [];

/**
 * What a reply records as waiting for someone or something else, using no model. Sub-agents it left
 * in the background use theirs while it waits for them, but few replies do (3% of those measured).
 */
const WAITING = ['user', 'held', 'slot', 'turn', 'reading', 'commands', 'background', 'resting'];
/** Waits shorter than this in all change no hour and no climb worth telling. */
const WAITS_FROM_MS = 60_000;

/**
 * The stretches of a reply that began at `start` (seconds) in which it only waited: for the user's
 * answer, for the computer, a build slot or its turn, for its commands and background work, or for
 * the end of a rest of its own (`TimeSpent`). A reply saved before its time was recorded has none.
 */
export function replyWaits(timeSpent: object | undefined, start: number): Waits {
  const spent = timeSpent && (liveField(timeSpent, 'spent') as object | undefined);
  if (!spent) return noWaits;
  const waited = WAITING.reduce((ms, kind) => ms + Number(liveField(spent, kind) ?? 0), 0);
  if (waited < WAITS_FROM_MS) return noWaits;
  const timeline = detached(liveField(timeSpent, 'timeline')) as TimeSpent['timeline'];
  if (!timeline) return noWaits;
  const waits: [number, number][] = [];
  let at = start;
  for (let n = 0; n + 1 < timeline.runs.length; n += 2) {
    const to = at + timeline.runs[n + 1] / 1000;
    if (WAITING.includes(timeline.kinds[timeline.runs[n]])) {
      const last = waits[waits.length - 1];
      if (last?.[1] === at) last[1] = to;
      else waits.push([at, to]);
    }
    at = to;
  }
  return waits.length ? waits : noWaits;
}

/**
 * Codex's credits per million tokens of fresh input, cached input and output, by model, from its
 * rate card (https://help.openai.com/en/articles/20001106-codex-rate-card, read 2026-12-06), which
 * charges nothing for cache writes. Fast mode spends twice as much.
 */
const CODEX_RATES: Record<string, readonly [number, number, number]> = {
  '6.2-astra': [200, 10, 1000],
  '6.2-sol': [50, 2.5, 250],
  '6.1-sol': [50, 2.5, 250],
  '6.1-terra': [25, 1.25, 125],
  '6-astra': [250, 25, 1250],
  '6-sol': [50, 5, 250],
  '6-luna': [2.5, 0.25, 12.5],
  '5.6-sol': [125, 12.5, 750],
  '5.6-terra': [50, 5, 300],
  '5.6-luna': [5, 0.5, 30],
  '5.3-codex': [43.75, 4.375, 350],
  '5.2': [43.75, 4.375, 350],
};
const FAST_RATE = 2;

/**
 * A Codex model's rates, named as its replies save it (`gpt-6.2-astra`, `GPT-6.1 Terra`,
 * `gpt-6.2-astra-law`): those of the longest name it starts with, else those of its line's nearest
 * version for a model the card does not list yet, else GPT-6.2 Sol's.
 */
export function codexRates(model: string | null | undefined): readonly [number, number, number] {
  const name = (model ?? '')
    .trim()
    .toLowerCase()
    .replace(/[\s_]+/g, '-')
    .replace(/^gpt-/, '');
  const names = Object.keys(CODEX_RATES);
  const listed = names
    .filter((key) => name === key || name.startsWith(`${key}-`))
    .sort((a, b) => b.length - a.length)[0];
  if (listed) return CODEX_RATES[listed];
  const [, version, line] = /^(\d+(?:\.\d+)?)-([a-z]+)/.exec(name) ?? [];
  const nearest = names
    .filter((key) => line && key.endsWith(`-${line}`))
    .map((key) => ({ key, off: Math.abs(parseFloat(key) - parseFloat(version)) }))
    .sort((a, b) => a.off - b.off || parseFloat(b.key) - parseFloat(a.key))[0];
  return CODEX_RATES[nearest?.key ?? '6.2-sol'];
}

/**
 * Gemini's USD per million tokens of fresh input, cached input and output (its thinking included),
 * by model, from the Gemini API's paid Standard tier (https://aistudio.google.com/docs/pricing, read
 * 2026-12-10). Gemini 4 Argon is deprecated and routes to Carbon from 2026-12-15. The two Flash
 * models cost these through 2026-12-31 and $1.50, $0.15 and $7.50 from 2027-01-01.
 */
const GEMINI_RATES: Record<string, readonly [number, number, number]> = {
  '4-carbon': [4, 0.2, 20],
  '4-neon': [3, 0.15, 15],
  '4-hydrogen': [1.5, 0.075, 7.5],
  '4-argon': [4, 0.2, 20],
  '3.8-flash': [0.75, 0.075, 3.75],
  '3.6-flash': [0.75, 0.075, 3.75],
  '3.5-flash-lite': [0.3, 0.03, 2.5],
};
const geminiVersion = /^(\d+(?:\.\d+)?)-(.+)$/;

/**
 * A Gemini model's rates, named as its replies save it (`gemini-4-neon`, `gemini-4-neon-high`,
 * `Gemini 4 Neon`): those of its listed model, else those of its line's nearest version, else none,
 * since a line the list lacks has no price to borrow.
 */
export function geminiRates(
  model: string | null | undefined,
): readonly [number, number, number] | null {
  const name = (model ?? '')
    .trim()
    .toLowerCase()
    .replace(/[\s_]+/g, '-')
    .replace(/^gemini-/, '')
    .replace(/-(low|medium|high|xhigh|max)$/, '');
  const names = Object.keys(GEMINI_RATES);
  const listed = names
    .filter((key) => name === key || name.startsWith(`${key}-`))
    .sort((a, b) => b.length - a.length)[0];
  if (listed) return GEMINI_RATES[listed];
  const [, version, line] = geminiVersion.exec(name) ?? [];
  const nearest = names
    .map((key) => ({ key, parts: geminiVersion.exec(key)! }))
    .filter(({ parts }) => line && parts[2] === line)
    .map(({ key }) => ({ key, off: Math.abs(parseFloat(key) - parseFloat(version)) }))
    .sort((a, b) => a.off - b.off || parseFloat(b.key) - parseFloat(a.key))[0];
  return nearest ? GEMINI_RATES[nearest.key] : null;
}

/**
 * What a reply cost: the USD a Claude reply saved, which holds more than its own where its chat
 * says so (src/lib/claude-costs.ts), the credits a Codex reply used, as Codex estimated them where
 * it reports them, otherwise its own tokens at its model's rates (`replyTokens`, from `previous`,
 * the usage of the chat's latest earlier reply that reported tokens), or a Gemini reply's tokens at
 * the Gemini API's prices in USD. Every Gemini reply ran in a process of its own, so its counts are
 * its own whatever its scope says; `model` names its model where its usage does not.
 */
export function replyWeight(
  provider: string,
  usage: TokenUsage | undefined,
  previous?: TokenUsage,
  fast = false,
  model = usage?.model,
): number | null {
  if (provider === 'gemini') {
    const rates = geminiRates(usage?.model ?? model);
    if (!usage || usage.input == null || usage.output == null || !rates) return null;
    // Antigravity counts input without its cached part, and output with its thinking.
    const [fresh, cached, output] = rates;
    return (usage.input * fresh + (usage.cachedInput ?? 0) * cached + usage.output * output) / 1e6;
  }
  if (!usage || usage.scope !== 'reply') return null;
  if (provider === 'claude') return usage.costUsd ?? null;
  if (provider !== 'codex') return null;
  if (usage.replyCredits != null && usage.replyCredits > 0) return usage.replyCredits;
  const tokens = replyTokens(provider, usage, previous);
  if (tokens.input == null || tokens.output == null) return null;
  const [fresh, cached, output] = codexRates(usage.model);
  const reused = Math.min(tokens.cachedInput ?? 0, tokens.input);
  const credits =
    ((tokens.input - reused) * fresh + reused * cached + tokens.output * output) / 1e6;
  return fast ? credits * FAST_RATE : credits;
}

type Kept = {
  inputs: unknown[];
  /** The reply as its message has it, and with what it cost by itself. */
  read: ReplyRecord | null;
  record: ReplyRecord | null;
  /** What tells that cost, for a Claude reply. */
  costed: CostedReply | null;
};

/** The replies of one chat: the same object as long as none of them changed. */
export type ChatReplies = { id: string; records: readonly ReplyRecord[] };

/**
 * Reads the replies of the page's live conversations for the estimate, chat by chat in their order,
 * through src/lib/detached.ts. A reply is read again only when a field the estimate uses was
 * replaced, as every change of a message replaces the part it changes (src/lib/chat-snapshots.ts).
 *
 * Looking at every reply to find those takes long enough to see: 40 ms for 4,092 of them on
 * 2026-12-07, every few seconds while any reply ran, which made the window stutter
 * (docs/standards/performance.md). So with `changed`, the chats that changed since the last reading
 * (src/lib/change-marks.ts), only those and the ones it never read are looked at, and the reading
 * stops after each chat it looked at, for the window to go on (`inSlices`).
 */
export function createReplyReader() {
  const kept = new WeakMap<object, Kept>();
  const charged = new WeakMap<object, { costed: CostedReply[]; own: (number | null)[] }>();
  // Each chat as it was last read.
  let chats = new Map<string, { chat: object; replies: ChatReplies }>();
  // Claude replies count what each cost by itself, which the whole chat tells
  // (src/lib/claude-costs.ts); it is worked out again once one of them changed.
  const charge = (chat: object, replies: readonly Kept[]) => {
    const costed = replies.flatMap((reply) => reply.costed ?? []);
    let known = charged.get(chat);
    if (
      !known ||
      known.costed.length !== costed.length ||
      known.costed.some((reply, n) => reply !== costed[n])
    )
      charged.set(chat, (known = { costed, own: ownCosts(costed) }));
    let n = 0;
    for (const reply of replies) {
      if (!reply.costed) continue;
      const weight = known.own[n++];
      if (reply.read && reply.record?.weight !== weight)
        reply.record = reply.read.weight === weight ? reply.read : { ...reply.read, weight };
    }
  };
  const readChat = (chat: object, chatId: string): ReplyRecord[] => {
    const messages = liveField(chat, 'messages') as object | undefined;
    if (!messages) return [];
    const chatSettings = liveField(chat, 'settings') as object | undefined;
    const length = (liveField(messages, 'length') as number | undefined) ?? 0;
    // The usage of the latest reply that reported tokens, which a Codex reply's own count from.
    let previous: object | undefined;
    const replies: Kept[] = [];
    for (let m = 0; m < length; m++) {
      const message = liveField(messages, m) as object | undefined;
      if (!message || liveField(message, 'role') !== 'assistant') continue;
      const settings = (liveField(message, 'settings') as object | undefined) ?? chatSettings;
      const usage = liveField(message, 'usage') as object | undefined;
      const earlier = previous;
      if (usage && liveField(usage, 'input') != null) previous = usage;
      const inputs = [
        chatId,
        liveField(message, 'accountUsage'),
        usage,
        settings,
        settings && liveField(settings, 'connectionId'),
        chatSettings && liveField(chatSettings, 'connectionId'),
        liveField(message, 'status'),
        liveField(message, 'durationMs'),
        liveField(message, 'runId'),
        earlier,
        settings && liveField(settings, 'fastMode'),
        liveField(message, 'executionLabel'),
        liveField(message, 'timeSpent'),
      ];
      let reply = kept.get(message);
      if (!reply || reply.inputs.some((value, n) => value !== inputs[n])) {
        const was = reply;
        const readings = was?.inputs[1] === inputs[1] ? was?.read : null;
        const next = readReply(message, chatId, settings, chatSettings, readings, earlier);
        const cost = readCost(message, settings);
        // A running reply replaces its usage with each request; its record stays the same
        // object while nothing the estimate reads changed.
        const read = was?.read && next && sameRecord(was.read, next) ? was.read : next;
        const record = was && read === was.read ? was.record : read;
        const costed = was?.costed && cost && sameCost(was.costed, cost) ? was.costed : cost;
        kept.set(message, (reply = { inputs, read, record, costed }));
      }
      replies.push(reply);
    }
    charge(chat, replies);
    return replies.flatMap(({ record }) => record ?? []);
  };

  return function* (
    conversations: unknown,
    changed?: ReadonlySet<string>,
  ): Generator<void, ChatReplies[]> {
    // As they are now, whatever the list becomes while the reading is stopped.
    const list = untrack(() => {
      if (!conversations || typeof conversations !== 'object') return [];
      const count = (liveField(conversations, 'length') as number | undefined) ?? 0;
      return Array.from({ length: count }, (_, c) => {
        const chat = liveField(conversations, c) as object | undefined;
        return chat && { chat, id: liveField(chat, 'id') as string };
      });
    });
    const read: typeof chats = new Map();
    for (const item of list) {
      if (!item) continue;
      const { chat, id } = item;
      const was = chats.get(id);
      if (changed && was?.chat === chat && !changed.has(id)) {
        read.set(id, was);
        continue;
      }
      const records = untrack(() => readChat(chat, id));
      const same =
        was?.replies.records.length === records.length &&
        was.replies.records.every((record, n) => record === records[n]);
      read.set(id, { chat, replies: same ? was.replies : { id, records } });
      yield;
    }
    chats = read;
    return [...read.values()].map(({ replies }) => replies);
  };
}

/** The longest stretch of reading the window waits for, in milliseconds. */
const SLICE_MS = 5;
// A task of its own, which a hidden window's timers would put off by up to a minute.
const nextTask = () =>
  new Promise<void>((resolve) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      resolve();
    };
    port2.postMessage(null);
  });

/** Reads to the end a little at a time, or not at all once the reading is no longer `wanted`. */
export async function inSlices<T>(
  reading: Generator<void, T>,
  wanted: () => boolean = () => true,
): Promise<T | undefined> {
  for (let since = performance.now(); ;) {
    const step = reading.next();
    if (step.done) return step.value;
    if (performance.now() - since < SLICE_MS) continue;
    await nextTask();
    if (!wanted()) return;
    since = performance.now();
  }
}

/** A Claude reply's saved cost, and what tells how much of it is its own. */
function readCost(message: object, settings: object | undefined): CostedReply | null {
  if (!settings || liveField(settings, 'provider') !== 'claude') return null;
  const timeSpent = liveField(message, 'timeSpent') as object | undefined;
  const spent = timeSpent && (liveField(timeSpent, 'spent') as object | undefined);
  return costedReply(
    {
      usage: detached(liveField(message, 'usage')) as TokenUsage | undefined,
      modelName: liveField(message, 'modelName') as string | undefined,
      createdAt: String(liveField(message, 'createdAt')),
      durationMs: liveField(message, 'durationMs') as number | undefined,
    },
    Boolean(liveField(settings, 'fastMode')),
    spent ? Number(liveField(spent, 'startup') ?? 0) : null,
  );
}
const sameCost = (a: CostedReply, b: CostedReply) =>
  a.cost === b.cost &&
  a.from === b.from &&
  a.tokens === b.tokens &&
  a.start === b.start &&
  a.end === b.end &&
  a.startup === b.startup;

const sameWaits = (a: Waits, b: Waits) =>
  a.length === b.length && a.every(([from, to], n) => from === b[n][0] && to === b[n][1]);
const sameRecord = (a: ReplyRecord, b: ReplyRecord) =>
  a.run === b.run &&
  a.conversationId === b.conversationId &&
  a.connectionId === b.connectionId &&
  a.accountLabel === b.accountLabel &&
  a.timed === b.timed &&
  sameWaits(a.waits, b.waits) &&
  a.provider === b.provider &&
  a.model === b.model &&
  a.start === b.start &&
  a.end === b.end &&
  a.weight === b.weight &&
  a.before === b.before &&
  a.after === b.after;

/**
 * `readings` are the record's readings read before, when its `accountUsage` is the same, and
 * `earlier` the usage of the chat's latest earlier reply that reported tokens.
 */
function readReply(
  message: object,
  conversationId: string,
  settings: object | undefined,
  chatSettings: object | undefined,
  readings: Pick<ReplyRecord, 'before' | 'after'> | null | undefined,
  earlier?: object,
): ReplyRecord | null {
  const status = liveField(message, 'status');
  const usage = detached(liveField(message, 'usage')) as TokenUsage | undefined;
  const provider = String((settings && liveField(settings, 'provider')) ?? '');
  // Claude Code's own messages name no model that ran.
  const model =
    (usage?.model === syntheticModel ? undefined : usage?.model) ??
    (liveField(message, 'modelName') as string | undefined) ??
    ((settings && liveField(settings, 'model')) as string | undefined) ??
    '';
  const weight = replyWeight(
    provider,
    usage,
    detached(earlier) as TokenUsage | undefined,
    Boolean(settings && liveField(settings, 'fastMode')),
    model,
  );
  // A reply whose account could not be read still cost what it says. One without either, such as
  // an imported chat's, tells nothing.
  if (!liveField(message, 'accountUsage') && weight == null && status !== 'running') return null;
  const observed = readings
    ? undefined
    : (detached(liveField(message, 'accountUsage')) as AccountUsage | undefined);
  const createdAt = Date.parse(String(liveField(message, 'createdAt'))) / 1000;
  const before = readings ? readings.before : (observed?.before ?? null);
  const after = readings ? readings.after : (observed?.after ?? null);
  const start = before?.checkedAt ?? (Number.isFinite(createdAt) ? createdAt : null);
  if (start == null) return null;
  const durationMs = liveField(message, 'durationMs');
  const connectionId =
    ((settings && liveField(settings, 'connectionId')) as string | undefined) ??
    ((chatSettings && liveField(chatSettings, 'connectionId')) as string | undefined) ??
    null;
  // Saved as the account and its computer: `Work · Desktop / Windows`.
  const label = liveField(message, 'executionLabel') as string | undefined;
  const timeSpent = liveField(message, 'timeSpent') as object | undefined;
  return {
    run: (liveField(message, 'runId') as string | undefined) ?? String(liveField(message, 'id')),
    conversationId,
    connectionId,
    accountLabel: label?.split(' · ')[0] || null,
    provider,
    model: model.toLowerCase(),
    waits: replyWaits(timeSpent, start),
    timed: !!(timeSpent && liveField(timeSpent, 'timeline')),
    start,
    end:
      status === 'running'
        ? null
        : (after?.checkedAt ??
          (typeof durationMs === 'number' ? start + durationMs / 1000 : start)),
    weight,
    before,
    after,
  };
}
