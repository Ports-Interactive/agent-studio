import { z } from 'zod';
import type { Message } from './domain';

export const compactionSchema = z.object({
  id: z.string().min(1),
  revision: z.number().int().nonnegative(),
  status: z.enum(['running', 'complete']),
  trigger: z.enum(['manual', 'auto', 'unknown']),
  preTokens: z.number().int().min(0).max(1_000_000_000).optional(),
  postTokens: z.number().int().min(0).max(1_000_000_000).optional(),
  usageRevision: z.number().int().nonnegative().optional(),
  // The calls, comments and reasoning its reply had recorded before it began, which places it
  // among them in Work history. Markers saved before 2026-10-12 lack it and follow that work.
  after: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
});
export const compactionsSchema = z.array(compactionSchema);
export type Compaction = z.infer<typeof compactionSchema>;
// A device that follows a reply through the relay can miss entries the job no longer carries,
// so it counts fewer before a marker than the computer that ran the reply: the larger place is
// that computer's, and a copy without one, as an older relay returns it, removes none.
const place = (a?: number, b?: number) => (a == null ? b : b == null ? a : Math.max(a, b));
export function mergeCompactions(left: Compaction[] = [], right: Compaction[] = []) {
  const result = [...left];
  for (const next of right) {
    const i = result.findIndex((c) => c.id === next.id);
    if (i >= 0) {
      const kept = next.revision > result[i].revision ? next : result[i];
      const after = place(result[i].after, next.after);
      result[i] = after === kept.after ? kept : { ...kept, after };
    } else result.push(next);
  }
  return result;
}

export function compactionLabel(c: Compaction, status: string) {
  if (c.status === 'running')
    return status === 'running' ? 'Compacting context…' : 'Compaction was not confirmed';
  return c.trigger === 'auto' ? 'Context compacted automatically' : 'Context compacted';
}

// Token counts as the context meter shows them (`compactTokens` in usage.ts): 370K, 1.2M.
const short = new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 });

/**
 * The context a compaction compacted, and what it left where that was measured (`after`: the
 * reading its reply took after it, which a /compact reply asks the CLI for), as the context meter
 * counts them, or nothing when the provider reported no size. Claude's own `postTokens` never
 * stands for the size after: it counts some 20K to 35K where the next request carried 65K to
 * 110K, in the user's chats (requested 2026-12-20, `src-tauri/core/src/protocol/compact_window.rs`).
 */
export function compactionTokens(c: Compaction, after?: number | null) {
  if (c.preTokens == null) return '';
  return after
    ? `${short.format(c.preTokens)} → ${short.format(after)} tokens`
    : `${short.format(c.preTokens)} tokens`;
}

/** The reading a reply took after a compaction completed: what the compacted context holds. */
export function contextAfter(
  message: Pick<Message, 'usage'>,
  compaction: Compaction | undefined,
): number | undefined {
  const reading = message.usage;
  if (compaction?.status !== 'complete' || !reading?.contextInput) return undefined;
  return (reading.revision ?? 0) > (compaction.usageRevision ?? 0)
    ? reading.contextInput
    : undefined;
}

/**
 * What the row of a /compact reply says (requested 2026-12-20: one quiet row in place of a reply
 * of its own): how the compaction went, Agent Studio's while the chat was idle apart from the
 * user's, and the context it compacted with what that left, or what stopped it.
 */
export function compactionRow(
  message: Pick<Message, 'status' | 'compactions' | 'usage' | 'idleCompact' | 'error'>,
  problem?: string,
) {
  const compaction =
    message.compactions?.findLast((c) => c.status === 'complete') ?? message.compactions?.at(-1);
  const done = compaction?.status === 'complete';
  const failed = message.status === 'error';
  // One stopped once the CLI began compacting may have compacted all the same.
  const label = done
    ? message.idleCompact
      ? 'Compacted while idle'
      : 'Context compacted'
    : message.status === 'running'
      ? 'Compacting context…'
      : failed
        ? 'Compaction failed'
        : message.status === 'cancelled' && !compaction
          ? 'Compaction stopped'
          : 'Compaction was not confirmed';
  const after = contextAfter(message, compaction);
  return {
    label,
    done,
    failed,
    /** The words of what stopped it, else the sizes. */
    detail: failed
      ? (problem ?? message.error ?? '')
      : compaction
        ? compactionTokens(compaction, after)
        : '',
    before: compaction?.preTokens,
    after,
  };
}
