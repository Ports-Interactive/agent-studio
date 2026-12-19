import { z } from 'zod';
import type { Conversation, Message } from './domain.ts';

/**
 * A Codex chat's goal, an objective Codex pursues by itself a turn at a time until it is achieved,
 * paused, stalled or out of budget, as Codex reported it last in a reply (requested 2026-12-16,
 * among the gaps between Codex's support and Claude's; `src-tauri/core/src/providers/codex_goals.rs`).
 * The reply keeps the latest, by revision; the chat's goal is its latest reply's.
 */
export const goalSnapshotSchema = z.object({
  revision: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  objective: z.string(),
  // Codex's own words, so a status a later Codex adds still reads.
  status: z.string(),
  tokenBudget: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
  tokensUsed: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  timeUsedSeconds: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  cleared: z.boolean().optional(),
});
export type GoalSnapshot = z.infer<typeof goalSnapshotSchema>;

export function latestGoal(a?: GoalSnapshot, b?: GoalSnapshot) {
  if (!a) return b;
  if (!b) return a;
  return b.revision > a.revision ? b : a;
}

/** The chat's goal, as its latest reply that reported one left it, while it has one. */
export function chatGoal(conversation: Conversation | undefined): GoalSnapshot | undefined {
  const goal = conversation?.messages.findLast(
    (m): m is Message & { goal: GoalSnapshot } => m.role === 'assistant' && !!m.goal,
  )?.goal;
  return goal && !goal.cleared && goal.objective.trim() ? goal : undefined;
}

/** What the goal's state reads as, in the words of Codex's own app. */
export function goalLabel(status: string): string {
  switch (status) {
    case 'active':
      return 'Pursuing goal';
    case 'paused':
      return 'Paused goal';
    case 'complete':
      return 'Goal achieved';
    case 'budgetLimited':
      return 'Goal limited';
    case 'usageLimited':
      return 'Goal usage limited';
    case 'blocked':
      return 'Goal stalled';
    default:
      return 'Goal';
  }
}

/** Whether a goal that stopped can go on: not one achieved, nor one Codex still pursues. */
export const resumable = (goal: GoalSnapshot) =>
  goal.status !== 'active' && goal.status !== 'complete';

export type GoalAction = { action: 'set'; objective: string } | { action: 'resume' | 'clear' };
export type ReviewRequest = { instructions?: string };

/**
 * A composer message that is Codex's `/goal`: `/goal <objective>` sets one, `/goal resume` and
 * `/goal clear` act on the chat's, as in Codex's terminal. Undefined for other text, and an error
 * for `/goal` alone.
 */
export function goalCommand(text: string): GoalAction | { error: string } | undefined {
  const match = /^\/goal(?=\s|$)([\s\S]*)$/.exec(text.trim());
  if (!match) return;
  const rest = match[1].trim();
  if (!rest) return { error: 'Describe the goal after /goal, or use /goal resume or /goal clear.' };
  if (rest === 'resume' || rest === 'clear') return { action: rest };
  return { action: 'set', objective: rest };
}

/** A composer message that is Codex's `/review`: of uncommitted changes, or by its instructions. */
export function reviewCommand(text: string): ReviewRequest | undefined {
  const match = /^\/review(?=\s|$)([\s\S]*)$/.exec(text.trim());
  if (!match) return;
  const instructions = match[1].trim();
  return instructions ? { instructions } : {};
}

/** Tokens as the goal's progress shows them: 1.8K, or 1.8K / 50K with a budget. */
export function goalTokens(goal: GoalSnapshot): string {
  const short = (n: number) =>
    n >= 1_000_000
      ? `${(n / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`
      : n >= 1000
        ? `${(n / 1000).toFixed(1).replace(/\.0$/, '')}K`
        : `${n}`;
  return goal.tokenBudget != null
    ? `${short(goal.tokensUsed)} / ${short(goal.tokenBudget)}`
    : `${short(goal.tokensUsed)} tokens`;
}
