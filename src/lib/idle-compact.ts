import type { ChatSettings, Conversation, TokenUsage } from './domain';
import { jsonEqual } from './json-equal';

/**
 * Compacting an idle Claude chat before its prompt cache expires (requested 2026-12-06). Claude
 * keeps a conversation cached for an hour from its latest request, on a subscription within its
 * plan's usage (src-tauri/src/protocol/prompt_cache.rs). A message sent after that writes the
 * whole context again at twice the price of input, where reading it costs a tenth, so a large chat
 * left over an hour costs its next message many times what it would have cost before. Compacting
 * shortly before the cache lapses reads it once and leaves a summary that costs little to write
 * again. Claude Code does the same for the sessions of its terminal (`idleCompaction`, 90% into
 * the hour, from 200K tokens) but never for those an SDK starts, as Agent Studio's chats are.
 *
 * The computer that runs a chat compacts it, while this device's preference names the context it
 * takes (`preferences.idleCompactTokens`), with a /compact of its own that raises no alert
 * (`idleCompact` on the message and its reply).
 */

/** The context sizes from which Settings offers to compact idle chats. */
export const idleCompactSizes = [100_000, 200_000, 300_000] as const;
/** Only the hour's cache outlasts a reader's pause; five minutes pass before a compaction pays. */
const HOUR = 3600;
/** How far into the cache's lifetime an idle chat compacts, as Claude Code's own does. */
const DUE = 0.9;
/**
 * The latest a compaction starts before the cache lapses: its request must read the cache
 * first, and the cache was refreshed moments before the reading's time, as the request began.
 */
const MARGIN_MS = 3 * 60_000;

export type PromptCache = {
  /** When the latest request began, in milliseconds. */
  at: number;
  /** How long the cache lasts from then, in seconds. */
  ttl: number;
  /** When it lapses unless another request reads it first. */
  expiresAt: number;
};

/** The prompt cache a reading says its request left, when it says. */
export function cacheOf(usage: Pick<TokenUsage, 'cache'> | undefined): PromptCache | undefined {
  const at = Date.parse(usage?.cache?.at ?? '');
  const ttl = usage?.cache?.ttl;
  if (!Number.isFinite(at) || !ttl || ttl <= 0) return undefined;
  return { at, ttl, expiresAt: at + ttl * 1000 };
}

/**
 * The prompt cache of a chat as its last reply left it, running or ended. A compaction replaced
 * whatever was cached before it, so a /compact reply leaves none.
 */
export function chatCache(
  conversation: Pick<Conversation, 'messages' | 'settings'> | undefined,
): PromptCache | undefined {
  if (conversation?.settings.provider !== 'claude') return undefined;
  const reply = conversation.messages.findLast((m) => m.role === 'assistant');
  return reply && !reply.compact ? cacheOf(reply.usage) : undefined;
}

/** When the prompt cache lapses, or that it did. */
export function cacheLabel(cache: PromptCache, now: number): string {
  return cache.expiresAt <= now
    ? 'Prompt cache expired'
    : `Prompt cache until ${clockTime(cache.expiresAt)}`;
}

export const clockTime = (time: number) =>
  new Date(time).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });

/** When an idle chat compacts: from `due`, until `until`, after which its cache may be gone. */
export type IdleCompactPlan = { replyId: string; due: number; until: number };

/**
 * When an idle chat compacts before its prompt cache expires, or nothing when it does not: an
 * Active Claude chat whose last message is a reply that ended, not a compaction, with at least
 * `tokens` of context and the hour's cache. Its next message must go out as that reply did, on
 * the same account, model and settings, since another process, model or thinking budget misses
 * the cache, and no rewind can be undone, which /compact waits for.
 */
export function idleCompactPlan(
  conversation: Pick<Conversation, 'archived' | 'rewind' | 'settings' | 'messages'>,
  tokens: number,
): IdleCompactPlan | undefined {
  if (conversation.archived || conversation.rewind || conversation.settings.provider !== 'claude')
    return undefined;
  const reply = conversation.messages.at(-1);
  if (
    reply?.role !== 'assistant' ||
    reply.compact ||
    (reply.status !== 'complete' && reply.status !== 'cancelled') ||
    !reply.settings ||
    !sameSettings(reply.settings, conversation.settings) ||
    (reply.usage?.contextInput ?? 0) < tokens
  )
    return undefined;
  const cache = cacheOf(reply.usage);
  if (!cache || cache.ttl < HOUR) return undefined;
  return {
    replyId: reply.id,
    due: cache.at + cache.ttl * 1000 * DUE,
    until: cache.expiresAt - MARGIN_MS,
  };
}

/** Whether a compaction planned so starts now: its time came, and its cache still holds. */
export const idleCompactDue = (plan: IdleCompactPlan, now: number) =>
  now >= plan.due && now < plan.until;

/** Every setting the same, as the reply that left the cache ran with. */
function sameSettings(a: ChatSettings, b: ChatSettings): boolean {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)]) as Set<keyof ChatSettings>;
  for (const key of keys) if (!jsonEqual(a[key], b[key])) return false;
  return true;
}
