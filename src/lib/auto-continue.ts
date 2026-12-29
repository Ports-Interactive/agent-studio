import { messageText, type Conversation, type Message } from './domain';
import { limitedReply, namedReset, settle } from './limit-resets';
import type { UsageSnapshot } from './usage';
import { replyUsageLimit, type AutoContinue } from './usage-limits';
import { exhaustedUntil } from './workflow-usage';

/**
 * A chat a usage limit stopped goes on by itself once the limit resets
 * (docs/decisions/a-chat-goes-on-after-its-limit.md). The computer that runs the chat plans when,
 * from the account's usage reading and the provider's own line, reads the account's usage again when
 * the time comes, and sends `continueText` as the chat's next message through the ordinary reply
 * path. The plan is saved with the reply that stopped, so every device shows it and any of them can
 * cancel it. A chat the user moved to History or snoozed while it waited is held for them instead
 * (requested 2026-12-05): it never goes on by itself, and once its limit resets it waits atop the
 * Active tab to be continued or dismissed. Only the user puts such a chat away: the app's own move
 * of every chat to History as it starts leaves one that waits to go on in Active.
 */

/** What the chat is sent once its limit resets. */
export const continueText = 'Continue where you left off.';

/** How long a plan waits for a reading of the account's usage when nothing else names a reset. */
const readingWait = 10 * 60_000;

/** The plan a reply that just stopped at a usage limit begins with, until its time is known. */
export const startedPlan = (now: number): AutoContinue => ({
  changedAt: new Date(now).toISOString(),
});

/** When a chat goes on by itself, as its plan says, while it waits to. */
export function waitingPlan(conversation: Pick<Conversation, 'messages'>) {
  const plan = limitedReply(conversation)?.autoContinue;
  return plan && !plan.off && !plan.held && plan.at ? plan.at : undefined;
}

/**
 * Whether a chat waits to go on by itself after the usage limit that stopped its last reply, its
 * time known or not yet: the app's own move of every chat to History as it starts leaves it in
 * Active, since only the user puts such a chat away (requested 2026-12-05).
 */
export function goesOnByItself(conversation: Pick<Conversation, 'messages'>) {
  const plan = limitedReply(conversation)?.autoContinue;
  return !!plan && !plan.off && !plan.held;
}

/**
 * When a chat held for the user can go on, as its plan says: the time it would have gone on by
 * itself, once its limit reset. From then it waits for them to continue it or dismiss it.
 */
export function heldUntil(conversation: Pick<Conversation, 'messages'>) {
  const plan = limitedReply(conversation)?.autoContinue;
  return plan?.held && !plan.off && plan.at ? plan.at : undefined;
}

/**
 * The plan of a chat the user moved to History or snoozed, which waits for them instead of going
 * on by itself. A plan turned off, or held already, stays as it is. Its time of change stays too:
 * until its time is known it tells when its reply stopped, and a hold wins every merge without it.
 */
export function heldPlan(plan: AutoContinue): AutoContinue {
  return plan.off || plan.held ? plan : { ...plan, held: true };
}

/** Whether a reply did anything before it stopped: reasoning, an answer, a comment or a call. */
function worked(reply: Message) {
  return (
    !!messageText(reply).trim() ||
    reply.blocks.some((block) => block.type !== 'activity' || !!block.tool || !!block.progress)
  );
}

/**
 * How many times in a row, at the chat's end, going on by itself came to nothing: the reply to
 * the message sent stopped at a limit again before doing anything. Each makes the next wait
 * twice as long past the reset, so a provider still refusing after it is not asked every minute.
 */
export function fruitlessContinues(messages: readonly Message[]): number {
  let count = 0;
  for (let index = messages.length - 1; index > 0; index -= 2) {
    const reply = messages[index];
    const sent = messages[index - 1];
    if (
      sent.role !== 'user' ||
      sent.sentBy !== 'limit' ||
      reply.role !== 'assistant' ||
      !replyUsageLimit(reply) ||
      worked(reply)
    )
      break;
    count++;
  }
  return count;
}

export type ContinueStep =
  /** Nothing to do now. */
  | { kind: 'wait' }
  /** Read the usage of the account the chat's next message goes to, then decide again. */
  | { kind: 'read' }
  /** Save this plan with the reply. */
  | { kind: 'plan'; plan: AutoContinue }
  /** Send the chat its next message. */
  | { kind: 'send' };

/**
 * What the computer running a chat does next for the reply a usage limit stopped, given the
 * latest usage reading of the account the chat's next message goes to (`snapshot`), and whether
 * that was just read for this (`read`). Until the plan has a time, it takes the later of the
 * reading's reset and the line's; a reading since the stop that names none, or none within ten
 * minutes, leaves nothing to wait for. Once the time comes, a reading since then that still
 * shows a limit used up moves the time to that limit's reset; otherwise the chat goes on, unless
 * it is held for the user, who continues it.
 */
export function continueStep(
  conversation: Pick<Conversation, 'messages' | 'settings'>,
  snapshot: UsageSnapshot | undefined,
  now: number,
  read = false,
): ContinueStep {
  const reply = limitedReply(conversation);
  const plan = reply?.autoContinue;
  if (!reply || !plan || plan.off) return { kind: 'wait' };
  const chat = { provider: conversation.settings.provider, model: conversation.settings.model };
  const checked = (snapshot?.checkedAt ?? 0) * 1000;
  // A plan begins as its reply stops.
  const stopped = Date.parse(plan.changedAt ?? '') || Date.parse(reply.createdAt) || now;
  const changedAt = new Date(now).toISOString();
  // A plan held for the user stays held through each change of its time.
  const held = plan.held ? { held: true } : {};
  const after = (reset: number): ContinueStep => {
    const delay = settle * 2 ** Math.min(fruitlessContinues(conversation.messages), 5);
    return {
      kind: 'plan',
      plan: { at: new Date(Math.max(reset, stopped) + delay).toISOString(), ...held, changedAt },
    };
  };
  const at = Date.parse(plan.at ?? '');
  if (!Number.isFinite(at)) {
    const reset = Math.max(
      exhaustedUntil(snapshot, chat, now) ?? -Infinity,
      namedReset(replyUsageLimit(reply)!.text, chat.provider, stopped) ?? -Infinity,
    );
    if (reset > -Infinity) return after(reset);
    if (checked >= stopped || now - stopped >= readingWait)
      return { kind: 'plan', plan: { off: true, changedAt } };
    return read ? { kind: 'wait' } : { kind: 'read' };
  }
  if (now < at) return { kind: 'wait' };
  if (checked < at && !read) return { kind: 'read' };
  const until = exhaustedUntil(snapshot, chat, now);
  // A chat held for the user waits for them once its limit reset.
  return until ? after(until) : plan.held ? { kind: 'wait' } : { kind: 'send' };
}

/**
 * What the row of a chat a usage limit holds back (`limitedUntil`) adds to its title, on hover and
 * for assistive technology: the limit, and when the chat goes on by itself.
 */
export function limitNotes(conversation: Pick<Conversation, 'messages'>, now: number): string[] {
  const at = waitingPlan(conversation);
  return ['Usage limit reached', ...(at ? [continueLabel(at, now)] : [])];
}

/** What a reply's card says of its chat going on: when, or that the time has come. */
export function continueLabel(at: string, now: number): string {
  const time = Date.parse(at);
  if (!Number.isFinite(time) || time <= now) return 'Waiting to continue';
  const date = new Date(time);
  const clock = date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
  if (date.toDateString() === new Date(now).toDateString()) return `Continues at ${clock}`;
  // Within the week a weekday names the day without doubt; further on, the date does.
  const day =
    time - now < 6 * 86_400_000
      ? date.toLocaleDateString([], { weekday: 'long' })
      : date.toLocaleDateString([], { month: 'short', day: 'numeric' });
  return `Continues ${day} at ${clock}`;
}
