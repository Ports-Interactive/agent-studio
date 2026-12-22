import { z } from 'zod';
import { claudeCosts } from './claude-costs.ts';
import type { Conversation, Message, TokenUsage } from './domain';

const amount = z.number().finite().nonnegative().max(Number.MAX_SAFE_INTEGER).nullable();
const pointSchema = z.object({
  checkedAt: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  windows: z.array(
    z.object({
      id: z.string(),
      label: z.string(),
      usedPercent: z.number().min(0).max(100).nullable(),
      resetsAt: z.union([z.string(), amount]),
    }),
  ),
  balance: amount,
  extraUsed: amount,
  currency: z
    .string()
    .regex(/^[A-Z]{3}$/)
    .nullable(),
});
export const accountUsageSchema = z.object({
  version: z.literal(1),
  revision: z.union([z.literal(1), z.literal(2)]),
  runId: z.string().uuid(),
  before: pointSchema.nullable(),
  after: pointSchema.nullable(),
  runDurationMs: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).nullable().optional(),
});
export type AccountUsage = z.infer<typeof accountUsageSchema>;
export function latestAccountUsage(a?: AccountUsage, b?: AccountUsage) {
  return !a ? b : !b || a.runId !== b.runId || a.revision >= b.revision ? a : b;
}
export function latestTokenUsage(a?: TokenUsage, b?: TokenUsage) {
  return (b?.revision ?? -1) > (a?.revision ?? -1) ? b : a;
}

export type ReplyTokens = {
  input: number | null;
  output: number | null;
  cachedInput: number | null;
  reasoningOutput: number | null;
};
type Counts = { [K in keyof ReplyTokens]?: number | null };
const counts = (usage: Counts | null | undefined): ReplyTokens => ({
  input: usage?.input ?? null,
  output: usage?.output ?? null,
  cachedInput: usage?.cachedInput ?? null,
  reasoningOutput: usage?.reasoningOutput ?? null,
});

/**
 * The tokens a reply used. Codex reports its thread's running totals (`input` and the rest), which
 * go on across the chat's replies, parked or resumed: a reply its runner counted keeps its own
 * beside them (`own`, src-tauri/core/src/providers/codex_usage.rs), and one saved before that counts how
 * far they moved since `previous`, the usage of the chat's latest earlier reply that reported
 * them, or all of them when one went back, as a new thread's start again from nothing.
 */
export function replyTokens(
  provider: string | undefined,
  usage: TokenUsage | undefined,
  previous?: TokenUsage,
): ReplyTokens {
  if (provider !== 'codex' || !usage) return counts(usage);
  if (usage.own) return counts(usage.own);
  const now = counts(usage);
  if (usage.scope !== 'reply' || previous?.scope !== 'reply' || now.input == null) return now;
  const was = counts(previous);
  const keys = ['input', 'output', 'cachedInput', 'reasoningOutput'] as const;
  if (
    was.input == null ||
    keys.some((key) => {
      const a = now[key],
        b = was[key];
      return a != null && b != null && a < b;
    })
  )
    return now;
  const less = (a: number | null, b: number | null) => (a == null ? null : a - (b ?? 0));
  return {
    input: less(now.input, was.input),
    output: less(now.output, was.output),
    cachedInput: less(now.cachedInput, was.cachedInput),
    reasoningOutput: less(now.reasoningOutput, was.reasoningOutput),
  };
}

/** The usage of each reply's latest earlier reply that reported tokens, by message id. */
export function earlierUsage(messages: readonly Message[]) {
  const earlier = new Map<string, TokenUsage>();
  let previous: TokenUsage | undefined;
  for (const message of messages) {
    if (message.role !== 'assistant') continue;
    if (previous) earlier.set(message.id, previous);
    if (message.usage?.input != null) previous = message.usage;
  }
  return earlier;
}

export function chatSpend(conversation: Conversation) {
  const replies = conversation.messages.filter((m) => m.role === 'assistant');
  const provider = conversation.settings.provider;
  // Codex replies saved before their usage was scoped to the reply hold counts of unknown
  // meaning; scoped ones hold the thread's running totals, each reply's own counted apart.
  const measured =
    provider === 'codex' ? replies.filter((m) => m.usage?.scope === 'reply') : replies;
  // Claude replies saved before costs were reply-scoped hold the CLI's running total.
  const runningTotals = replies.filter(
    (m) => provider === 'claude' && m.usage?.costUsd != null && m.usage.scope !== 'reply',
  ).length;
  const latest = replies.at(-1)?.usage;
  const earlier = provider === 'codex' ? earlierUsage(replies) : undefined;
  const add = (values: (number | null | undefined)[]) => {
    const known = values.filter((value): value is number => value != null);
    return known.length ? known.reduce((a, b) => a + b, 0) : null;
  };
  const tokens = (key: 'input' | 'output') =>
    add(measured.map((m) => replyTokens(provider, m.usage, earlier?.get(m.id))[key]));
  const missing = replies.filter(
    (m) =>
      m.usage?.input == null ||
      m.usage?.output == null ||
      (provider === 'codex' ? m.usage?.scope !== 'reply' : m.usage?.costUsd == null) ||
      (provider === 'claude' && m.usage?.scope !== 'reply') ||
      m.status === 'running',
  ).length;
  return {
    input: tokens('input'),
    output: tokens('output'),
    cost:
      provider === 'codex'
        ? (latest?.sessionCostUsd ?? null)
        : add(
            provider === 'claude'
              ? [...claudeCosts(replies).values()]
              : measured.map((m) => m.usage?.costUsd),
          ),
    credits: provider === 'codex' ? (latest?.sessionCredits ?? null) : null,
    // Older Claude replies saved the conversation's running cost total; leaving it out makes the
    // total incomplete too.
    partial: missing > 0 || runningTotals > 0,
  };
}
/**
 * What the account's credit balance and extra usage did while a reply ran: account-wide
 * readings that other chats may share. How much of each limit the reply used is estimated
 * apart (src/lib/limit-use.ts).
 */
export function accountChanges(message?: Message) {
  const observation = message?.accountUsage;
  const before = observation?.before,
    after = observation?.after;
  if (!before || !after || after.checkedAt < before.checkedAt) return [];
  const rows: { label: string; value: string }[] = [];
  if (before.balance != null && after.balance != null)
    rows.push({
      label: 'Account credit balance',
      value: `${Number((after.balance - before.balance).toFixed(6)) >= 0 ? '+' : ''}${Number((after.balance - before.balance).toFixed(6))} credits`,
    });
  if (
    before.extraUsed != null &&
    after.extraUsed != null &&
    before.currency &&
    before.currency === after.currency
  ) {
    // Claude supplies no reset identity for this monthly total. Keep the raw
    // observed change visibly distinct from attributed spend, including resets.
    const delta = after.extraUsed - before.extraUsed;
    rows.push({
      label: 'Account extra usage',
      value: `${delta >= 0 ? '+' : '−'}${money(Math.abs(delta), before.currency)}`,
    });
  }
  return rows;
}
export function money(value: number | null, currency = 'USD'): string {
  if (value != null && value > 0 && value < 0.000001) return `<${money(0.000001, currency)}`;
  return value == null
    ? 'Not reported'
    : new Intl.NumberFormat('en-US', {
        style: 'currency',
        currency,
        maximumFractionDigits: 6,
      }).format(value);
}
