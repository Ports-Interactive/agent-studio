/**
 * What each Claude reply cost by itself, where its saved cost holds more.
 *
 * Claude Code's `total_cost_usd` runs on within a CLI process and beyond it: the CLI saves its
 * total in the session's transcript as it exits, and the next one to resume or fork that session
 * goes on from there. A reply's cost is the change of that total, and until 2026-12-06 Agent Studio
 * took a fresh process to start from zero, so a chat's first reply after its CLI was released (a
 * move to History, an update, a restart) saved the chat's whole cost so far again as its own.
 * Checked that day against the requests Claude Code's own transcripts keep, at the CLI's prices,
 * 2,906 replies of one workspace had saved 1.95 times what they really cost.
 *
 * Replies now save where their cost was counted from (`costFrom`, src-tauri/core/src/protocol.rs). For
 * those that did not, this reads it from what the chat's replies saved: which of them ran on a CLI
 * of their own, and where its total began, so that the costs left fit what each reply's tokens
 * cost. The whole chat is decided at once, since one wrong turn would put every later reply wrong.
 * Those 2,906 replies then come to 1% more than they really cost together, and 95% of them to
 * within 5% of it each.
 *
 * Nothing saved changes: this is worked out each time costs are read.
 */
import type { Message, TokenUsage } from './domain';
import { syntheticModel } from './usage-limits.ts';

/** One Claude reply, as its cost is read. Times are in milliseconds. */
export type CostedReply = {
  /** The cost it saved, in USD; none when its CLI reported no total. */
  cost: number | null;
  /** The running total that cost was counted from, where it was known. */
  from: number | null;
  /** What its own tokens cost (`tokenCost`), without its sub-agents'. */
  tokens: number | null;
  start: number;
  end: number;
  /** How long its CLI took to be ready, where its time was recorded. */
  startup: number | null;
};

/**
 * USD per million tokens of cached input, of other input at the price of the hour-long cache Claude
 * Code writes it to, and of output, by model, as Claude Code 2.1.337's own catalog has them. Only
 * replies saved before `costFrom` are priced with it, so it needs no later models.
 */
const PRICES: Record<string, readonly [cached: number, input: number, output: number]> = {
  'opus-5-5': [0.2, 8, 20],
  'opus-5': [0.5, 10, 25],
  'opus-4-8': [0.5, 10, 25],
  'opus-4-7': [0.5, 10, 25],
  'opus-4-6': [0.5, 10, 25],
  'opus-4-5': [0.5, 10, 25],
  'fable-5-2': [0.2, 16, 40],
  'fable-5-1': [0.25, 20, 50],
  'fable-5': [1, 20, 50],
  'mythos-5-2': [0.2, 16, 40],
  'mythos-5-1': [0.25, 20, 50],
  'mythos-5': [1, 20, 50],
  'sonnet-5-5': [0.1, 4, 10],
  'sonnet-5': [0.2, 4, 10],
  'sonnet-4-6': [0.3, 6, 15],
  'sonnet-4-5': [0.3, 6, 15],
  'haiku-5-5': [0.01, 0.2, 0.5],
  'haiku-4-5': [0.1, 2, 5],
};
const FAST_PRICE = 2;

/** What a reply's own tokens cost, its model named by id or as it shows (`claude-opus-5-5`, `Opus 5.5`). */
function tokenCost(usage: TokenUsage, modelName: string | undefined, fast: boolean) {
  const model = usage.model && usage.model !== syntheticModel ? usage.model : modelName;
  const [, line, major, minor] =
    /(opus|sonnet|fable|haiku|mythos)[ -]?(\d+)(?:[.-](\d)(?!\d))?/i.exec(model ?? '') ?? [];
  const price = line && PRICES[[line.toLowerCase(), major, minor].filter(Boolean).join('-')];
  if (!price || usage.input == null) return null;
  const cached = Math.min(usage.cachedInput ?? 0, usage.input);
  const cost =
    cached * price[0] + (usage.input - cached) * price[1] + (usage.output ?? 0) * price[2];
  return (fast ? cost * FAST_PRICE : cost) / 1e6;
}

/** A Claude reply's cost as it was saved, and what tells its own part; none without a reply's usage. */
export function costedReply(
  message: Pick<Message, 'usage' | 'modelName' | 'createdAt' | 'durationMs'>,
  fast: boolean,
  startup: number | null,
): CostedReply | null {
  const { usage } = message;
  if (usage?.scope !== 'reply') return null;
  const start = Date.parse(message.createdAt) || 0;
  return {
    cost: usage.costUsd ?? null,
    from: usage.costFrom ?? null,
    tokens: tokenCost(usage, message.modelName, fast),
    start,
    end: start + (message.durationMs ?? 0),
    startup,
  };
}

/**
 * How likely a reply ran on a CLI of its own rather than on the one the reply before it left. A
 * parked CLI is ready at once and a fresh one takes seconds: of replies whose time was recorded,
 * 0.2% of those ready within 0.3 seconds and 88% or more of those that took a second went on from a
 * saved total. Before that, the longer the chat had rested the likelier its CLI was gone: 4% within
 * 15 minutes, 28% at 30 to 60, 74% at 2 to 8 hours and 91% or more after that.
 */
function ownCli(reply: CostedReply, previous: CostedReply | undefined) {
  if (reply.startup != null) return reply.startup >= 1000 ? 0.97 : 0.003;
  if (!previous) return 0.97;
  const idleMinutes = Math.max(0.1, (reply.start - previous.end) / 60_000);
  return Math.max(0.03, 1 / (1 + (120 / idleMinutes) ** 1.3));
}
/** How likely a fresh CLI's total began at the chat's, at an older one, or else at nothing. */
const FROM_TOTAL = 0.87;
const FROM_SAVED = 0.1;
/** Until v0.9.1 Agent Studio killed the CLIs it released, and a killed one saves no total. */
const SAVED_SINCE = Date.parse('2026-10-11T15:10:00Z');
const SAVED_BEFORE = 0.2;

/**
 * How badly a cost fits what the reply's own tokens cost, as a negative logarithm: never below it,
 * most often the same (88% of replies), and above it by whatever sub-agents and compactions cost,
 * the less likely the more. `slack` is how far off the total it was counted from may be.
 */
function misfit(cost: number, tokens: number | null, slack: number) {
  if (cost < -1e-6) return Infinity;
  if (!tokens) return 1;
  if (cost < 0.99 * tokens) return 8 + 5 * (1 - cost / tokens);
  const over = cost - tokens - slack;
  return over <= 0.02 * tokens ? 0 : 3 + 2 * Math.log(1 + over / tokens);
}

/** One reading of the chat so far. */
type Way = {
  /** How unlikely it is, as a sum of negative logarithms. */
  off: number;
  /** The session's running total, and the one last saved in its transcript. */
  total: number;
  saved: number;
  /** What its last reply cost by itself, and the way there. */
  own: number | null;
  before: Way | null;
};
/** Readings kept from one reply to the next. */
const WAYS = 8;

/** What each reply of one chat, in order, cost by itself. */
export function ownCosts(replies: readonly CostedReply[]): (number | null)[] {
  if (replies.every((reply) => reply.cost == null || reply.from != null))
    return replies.map((reply) => reply.cost);
  let ways: Way[] = [{ off: 0, total: 0, saved: 0, own: null, before: null }];
  replies.forEach((reply, index) => {
    const { cost, from, tokens } = reply;
    const fresh = ownCli(reply, replies[index - 1]);
    const saves = reply.start >= SAVED_SINCE ? 1 : SAVED_BEFORE;
    const next = new Map<string, Way>();
    for (const way of ways) {
      const take = (off: number, total: number, saved: number, own: number | null) => {
        const key = `${total.toFixed(2)} ${saved.toFixed(2)}`;
        const known = next.get(key);
        if (off !== Infinity && !(known && known.off <= way.off + off))
          next.set(key, { off: way.off + off, total, saved, own, before: way });
      };
      if (cost == null) {
        take(0, way.total + (tokens ?? 0), way.saved, null);
        continue;
      }
      if (from != null) {
        take(0, from + cost, way.saved, cost);
        continue;
      }
      // On the CLI the reply before it left, whose total its runner knew.
      take(misfit(cost, tokens, 0) - Math.log(1 - fresh), way.total + cost, way.saved, cost);
      const began = (base: number, chance: number) => {
        const part = cost - base;
        // A total put together from the replies' costs misses what none of them reported.
        const slack = base && 0.02 * base + 3;
        const own = tokens && part > tokens && part <= tokens + slack ? tokens : Math.max(0, part);
        take(misfit(part, tokens, slack) - Math.log(fresh * chance), cost, cost - own, own);
      };
      const fromTotal = way.total > 0 ? saves * FROM_TOTAL : 0;
      const fromSaved = way.saved > 0 ? saves * FROM_SAVED : 0;
      if (fromTotal) began(way.total, fromTotal);
      // A CLI that ended without saving leaves the next one the total saved before it.
      if (fromSaved && Math.abs(way.saved - way.total) > 0.005) began(way.saved, fromSaved);
      began(0, 1 - fromTotal - fromSaved);
    }
    ways = [...next.values()].sort((a, b) => a.off - b.off).slice(0, WAYS);
  });
  const costs: (number | null)[] = [];
  for (let way: Way | null = ways[0]; way?.before; way = way.before) costs.push(way.own);
  return costs.reverse();
}

/** What each reply of a Claude chat cost by itself, by message id, where its cost is known. */
export function claudeCosts(messages: readonly Message[]): Map<string, number> {
  const found: { id: string; reply: CostedReply }[] = [];
  for (const message of messages) {
    if (message.role !== 'assistant') continue;
    const spent = message.timeSpent?.spent;
    const reply = costedReply(
      message,
      !!message.settings?.fastMode,
      spent ? (spent.startup ?? 0) : null,
    );
    if (reply) found.push({ id: message.id, reply });
  }
  const costs = new Map<string, number>();
  ownCosts(found.map(({ reply }) => reply)).forEach((cost, n) => {
    if (cost != null) costs.set(found[n].id, cost);
  });
  return costs;
}
