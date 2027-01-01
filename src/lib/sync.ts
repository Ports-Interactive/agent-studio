import {
  workspaceSchema,
  messageText,
  interruptedReplyError,
  copiedReplyError,
  followedPast,
  type Conversation,
  type Message,
  type Workspace,
} from './domain.ts';
import { z } from 'zod';
import { emptyFleet } from './fleet.ts';
import { latestAwaits, mergeActivityBlocks } from './activity.ts';
import { mergeVisualizations } from './visualizations.ts';
import { mergeArtifactRecords } from './artifact-records.ts';
import { mergeMessageFiles } from './sent-files.ts';
import { mergeScreenCards } from './screens.ts';
import { mergeUndone } from './undone-edits.ts';
import { mergeQuestions } from './questions.ts';
import { mergeElicitations } from './elicitations.ts';
import { mergeSteering, mergeSteeringPlaces } from './steering.ts';
import { mergeImages } from './images.ts';
import { mergeCompactions } from './compaction.ts';
import { mergeProposedPlans } from './proposed-plans.ts';
import { latestFileChanges } from './file-changes.ts';
import { latestAccountUsage, latestTokenUsage } from './spend.ts';
import { latestUsageLimit, mergeAutoContinue } from './usage-limits.ts';
import { latestMemoryUse } from './memory-use.ts';
import { latestTimeSpent } from './time-spent.ts';
import { latestResting, mergeInterim, samePersistence } from './persistent-mode.ts';
import { mergeCutOff, sameMarks, type CutOff } from './cut-off.ts';
import { mergeClaudeInstructions } from './claude-instructions.ts';
import { mergeCodexInstructions } from './codex-instructions.ts';
import { latestGoal } from './codex-goals.ts';
import { mergeAutoCompactDefaults, sameAutoCompactDefaults } from './auto-compact-defaults.ts';
import { mergeAppSessions } from './app-sessions.ts';
import { mergeFolderIcons, sameFolderIcons } from './folder-icons.ts';
import { mergeAccountColors, sameAccountColors } from './account-colors.ts';
import { mergeSnoozes, sameSnoozes } from './snoozes.ts';
import { mergePins, samePins } from './pins.ts';
import { mergeSidebarOrder, sameSidebarOrder } from './sidebar-order.ts';
import { mergeComparisons, sameComparisons } from './comparisons.ts';
import { choiceTime, holdsMessage, mergeQueued, sameQueued } from './queue.ts';
import { sameData } from './json-equal.ts';

export type SharedWorkspace = Pick<
  Workspace,
  | 'fleet'
  | 'conversations'
  | 'workflows'
  | 'inputTemplates'
  | 'claudeInstructions'
  | 'codexInstructions'
  | 'autoCompactDefaults'
  | 'appSessions'
  | 'folderIcons'
  | 'accountColors'
  | 'snoozes'
  | 'pins'
  | 'sidebarOrder'
  | 'comparisons'
  | 'queuedMessages'
>;
export const sharedSchema = workspaceSchema.pick({
  fleet: true,
  conversations: true,
  workflows: true,
  inputTemplates: true,
  claudeInstructions: true,
  codexInstructions: true,
  autoCompactDefaults: true,
  appSessions: true,
  folderIcons: true,
  accountColors: true,
  snoozes: true,
  pins: true,
  sidebarOrder: true,
  comparisons: true,
  queuedMessages: true,
});
/** One conversation as replicated, so a sync can validate and compare it by itself. */
export const sharedChatSchema = sharedSchema.shape.conversations.element;
/** The replicated fields other than the conversations, which move together. */
export const sharedMetaSchema = sharedSchema.omit({ conversations: true });
export type SharedMeta = z.infer<typeof sharedMetaSchema>;
export const sharedMeta = (workspace: Workspace | SharedWorkspace): SharedMeta =>
  sharedMetaSchema.parse(workspace);
/**
 * The replicated workspace from its settings and its conversations, each already validated, with
 * its fields in the order validating the whole of it gives them.
 */
export function sharedOf(meta: SharedMeta, conversations: Conversation[]): SharedWorkspace {
  const shared: Record<string, unknown> = {};
  for (const key of Object.keys(sharedSchema.shape))
    if (key === 'conversations') shared.conversations = conversations;
    else if (key in meta) shared[key] = meta[key as keyof SharedMeta];
  return shared as SharedWorkspace;
}
export const metaOf = (workspace: SharedWorkspace): SharedMeta => {
  const { conversations, ...meta } = workspace;
  return meta;
};
/**
 * Gives the workspace the replicated settings a sync received, every field the shared schema
 * lists, so a setting added later is never left out. Received pins were left out until
 * 2026-11-09: other devices never showed them, and the next merge here took them away everywhere.
 */
export function applySharedMeta(workspace: Workspace, meta: SharedMeta | SharedWorkspace) {
  for (const key of Object.keys(sharedMetaSchema.shape) as (keyof SharedMeta)[])
    (workspace as Record<string, unknown>)[key] = meta[key];
}
/**
 * What a sync merged of the settings (`merged`), merged again with what changed in them here since it
 * read them. Of a computer or an account both changed, the one from here stands: as a conflict, all
 * that came would be lost, and a message sent elsewhere meanwhile would pass for one queued here since.
 */
export function mergeSince(read: SharedMeta, now: SharedMeta, merged: SharedMeta): SharedMeta {
  const whole = (meta: SharedMeta): SharedWorkspace => ({ ...meta, conversations: [] });
  return metaOf(mergeShared(whole(read), whole(now), whole(merged), { newerHere: true }));
}
export type MergeOptions = {
  /**
   * Reports whether this device is the execution host of the run that produced `message`
   * and no longer executes it. Only then may a locally recorded restart interruption outrank
   * a running checkpoint from the relay; any other device's restart keeps following the run.
   */
  deadRun?: (conversation: Conversation, message: Message) => boolean;
  /**
   * Whether this device's copy of the conversation holds only what it received, every change it
   * made, its creation included, having reached the relay. Its copy then never counts as edited,
   * whatever the baseline holds: the relay's stands, with any later step of a reply this copy
   * holds, and a conversation the relay no longer has goes. Only the Viewer knows this
   * (src/lib/change-marks.ts).
   */
  received?: (id: string) => boolean;
  /**
   * Whether the other side is what a sync merged, over what changed here since it read this device. A
   * computer or an account both changed then stands as here, and is no conflict.
   */
  newerHere?: boolean;
  /**
   * Whether a conversation holds a message on this device (`holdsMessage`), for the queued messages of
   * those that are no part of the merge.
   */
  holds?: (conversationId: string, message: string) => boolean;
};
export const emptyShared = (): SharedWorkspace => ({ fleet: emptyFleet(), conversations: [] });
/**
 * Gives an object another copy's fields while keeping the object itself, since views and running
 * replies hold on to live conversations. A field the copy no longer has is removed: `Object.assign`
 * alone kept a removed Undo rewind, which the device then published back to every other one.
 */
export function replaceFields<T extends object>(target: T, source: T): T {
  for (const key of Object.keys(target))
    if (!(key in source)) delete (target as Record<string, unknown>)[key];
  return Object.assign(target, source);
}
// Without writing their JSON texts: copies of a conversation share what did not change, and a merge
// compared megabytes of text several times a poll.
const equal = sameData;
const byId = <T extends { id: string }>(items: T[] = []) =>
  [...items].sort((x, y) => (x.id < y.id ? -1 : x.id > y.id ? 1 : 0));
const same = <T extends { id: string }>(x?: T[], y?: T[]) => equal(byId(x), byId(y));
/**
 * Whether two shared workspaces hold the same data. Lists compare by item id: this device
 * adds new chats at the front, while a merge keeps its base order and appends them. Auto-compaction
 * defaults, app sessions, folder icons, account colors, snoozes, pins, the sidebar's order,
 * comparisons and queued messages compare only when `a`, the relay's copy, holds them: an older
 * relay drops them, and this device keeps its own.
 */
export function sameShared(a: SharedWorkspace, b: SharedWorkspace): boolean {
  return (
    same(a.conversations, b.conversations) &&
    same(a.fleet.computers, b.fleet.computers) &&
    same(a.fleet.environments, b.fleet.environments) &&
    same(a.fleet.accounts, b.fleet.accounts) &&
    same(a.fleet.connections, b.fleet.connections) &&
    same(a.workflows, b.workflows) &&
    same(a.inputTemplates, b.inputTemplates) &&
    a.claudeInstructions === b.claudeInstructions &&
    a.codexInstructions === b.codexInstructions &&
    (!a.autoCompactDefaults ||
      sameAutoCompactDefaults(a.autoCompactDefaults, b.autoCompactDefaults)) &&
    (!a.appSessions || same(a.appSessions, b.appSessions)) &&
    (!a.folderIcons || sameFolderIcons(a.folderIcons, b.folderIcons)) &&
    (!a.accountColors || sameAccountColors(a.accountColors, b.accountColors)) &&
    (!a.snoozes || sameSnoozes(a.snoozes, b.snoozes)) &&
    (!a.pins || samePins(a.pins, b.pins)) &&
    (!a.sidebarOrder || sameSidebarOrder(a.sidebarOrder, b.sidebarOrder)) &&
    (!a.comparisons || sameComparisons(a.comparisons, b.comparisons)) &&
    (!a.queuedMessages || sameQueued(a.queuedMessages, b.queuedMessages))
  );
}
/**
 * Whether two copies of the replicated settings hold the same data, lists compared by item id.
 * A merge keeps its own base's order, so a device that met the computers and accounts in
 * another order, such as a server host that added itself first, keeps another order for good:
 * compared in order, the desktop and the VPS host sent the fleet back and forth on every poll,
 * each saving the whole workspace each time (requested 2026-10-11).
 */
export function sameMeta(a: SharedMeta, b: SharedMeta): boolean {
  return (
    same(a.fleet.computers, b.fleet.computers) &&
    same(a.fleet.environments, b.fleet.environments) &&
    same(a.fleet.accounts, b.fleet.accounts) &&
    same(a.fleet.connections, b.fleet.connections) &&
    same(a.workflows, b.workflows) &&
    same(a.inputTemplates, b.inputTemplates) &&
    a.claudeInstructions === b.claudeInstructions &&
    a.codexInstructions === b.codexInstructions &&
    sameAutoCompactDefaults(a.autoCompactDefaults, b.autoCompactDefaults) &&
    same(a.appSessions, b.appSessions) &&
    sameFolderIcons(a.folderIcons, b.folderIcons) &&
    sameAccountColors(a.accountColors, b.accountColors) &&
    sameSnoozes(a.snoozes, b.snoozes) &&
    samePins(a.pins, b.pins) &&
    sameSidebarOrder(a.sidebarOrder, b.sidebarOrder) &&
    sameComparisons(a.comparisons, b.comparisons) &&
    sameQueued(a.queuedMessages, b.queuedMessages)
  );
}

// Questions are revisioned run history, not deletable conversation settings.
// Older relays/clients can omit them even from a successful save response.
function retainQuestions(selected: Conversation, other?: Conversation): Conversation {
  if (!other) return selected;
  // The other copy's messages by id, the first of each, so a long conversation is passed over once.
  const others = new Map<string, Message>();
  for (const message of other.messages)
    if (!others.has(message.id)) others.set(message.id, message);
  // A device that knows less of a reply's end never undoes what its computer said of it, whatever was
  // chosen there for the chat since.
  const ended = (own: Message) => {
    const previous = others.get(own.id);
    const knows = previous && own !== previous && !!own.runId && own.runId === previous.runId;
    return knows && cutOffThere(previous) ? withItsEnd(own, previous) : own;
  };
  if (
    selected.settings.provider !== other.settings.provider ||
    selected.settings.connectionId !== other.settings.connectionId ||
    !equal(selected.location, other.location)
  ) {
    const messages = selected.messages.map(ended);
    return messages.every((message, index) => message === selected.messages[index])
      ? selected
      : { ...selected, messages };
  }
  const messages = selected.messages.map((own) => {
    const previous = others.get(own.id);
    // A message both copies share has nothing to retain. Copies of a conversation share every
    // message that did not change, so only a reply that moved is merged here.
    if (own === previous) return own;
    const message = ended(own);
    if (
      message.role !== 'assistant' ||
      previous?.role !== 'assistant' ||
      !message.runId ||
      message.runId !== previous.runId ||
      !equal(message.settings, previous.settings) ||
      (!previous.blocks.some((b) => b.type === 'reasoning') &&
        !previous.questions?.length &&
        !previous.elicitations?.length &&
        !previous.steering?.length &&
        !previous.compactions?.length &&
        !previous.proposedPlans?.length &&
        !previous.fileChanges &&
        !previous.filesUndone &&
        !previous.undoneEdits &&
        !previous.accountUsage &&
        !previous.usageLimit &&
        !previous.rerouted &&
        !previous.goal &&
        !previous.timeSpent &&
        !previous.memory &&
        !previous.autoContinue &&
        !previous.cutOff &&
        !previous.tookOver &&
        !previous.interim?.length &&
        !previous.resting &&
        !previous.awaits &&
        previous.usage?.revision == null)
    )
      return own;
    const merged = {
      ...message,
      ...(message.tookOver || previous.tookOver
        ? { tookOver: message.tookOver ?? previous.tookOver }
        : {}),
      ...(message.proposedPlans || previous.proposedPlans
        ? { proposedPlans: mergeProposedPlans(message.proposedPlans, previous.proposedPlans) }
        : {}),
      ...(message.compactions || previous.compactions
        ? { compactions: mergeCompactions(message.compactions, previous.compactions) }
        : {}),
      ...mergeUndone(message, previous),
      blocks: mergeActivityBlocks(
        message.blocks,
        previous.blocks.filter((b) => b.type === 'reasoning'),
      ),
      ...(message.usage || previous.usage
        ? { usage: latestTokenUsage(message.usage, previous.usage) }
        : {}),
      ...(message.accountUsage || previous.accountUsage
        ? { accountUsage: latestAccountUsage(message.accountUsage, previous.accountUsage) }
        : {}),
      ...(message.questions || previous.questions
        ? { questions: mergeQuestions(message.questions, previous.questions) }
        : {}),
      ...(message.elicitations || previous.elicitations
        ? { elicitations: mergeElicitations(message.elicitations, previous.elicitations) }
        : {}),
      ...(message.steering || previous.steering
        ? { steering: mergeSteering(message.steering, previous.steering) }
        : {}),
      ...(message.steeringPlaces || previous.steeringPlaces
        ? {
            steeringPlaces: mergeSteeringPlaces(message.steeringPlaces, previous.steeringPlaces),
          }
        : {}),
      ...(previous.images?.length ? { images: mergeImages(message.images, previous.images) } : {}),
      ...(message.fileChanges || previous.fileChanges
        ? { fileChanges: latestFileChanges(message.fileChanges, previous.fileChanges) }
        : {}),
      ...(message.usageLimit || previous.usageLimit
        ? { usageLimit: latestUsageLimit(message.usageLimit, previous.usageLimit) }
        : {}),
      ...(message.rerouted || previous.rerouted
        ? { rerouted: message.rerouted ?? previous.rerouted }
        : {}),
      ...(message.goal || previous.goal
        ? { goal: latestGoal(message.goal, previous.goal) }
        : {}),
      ...(message.timeSpent || previous.timeSpent
        ? { timeSpent: latestTimeSpent(message.timeSpent, previous.timeSpent) }
        : {}),
      ...(message.memory || previous.memory
        ? { memory: latestMemoryUse(message.memory, previous.memory) }
        : {}),
      ...(message.autoContinue || previous.autoContinue
        ? { autoContinue: mergeAutoContinue(message.autoContinue, previous.autoContinue) }
        : {}),
      ...(message.cutOff || previous.cutOff
        ? { cutOff: mergeCutOff(message.status, message, previous) }
        : {}),
      ...(message.interim || previous.interim
        ? { interim: mergeInterim(message.interim, previous.interim) }
        : {}),
      ...(message.status === 'running' && previous.resting
        ? { resting: latestResting(message.resting, previous.resting) }
        : {}),
      ...(message.status === 'running' && previous.awaits
        ? { awaits: latestAwaits(message.awaits, previous.awaits) }
        : {}),
    };
    // A message that gained nothing stays the object it is, so the copies made after this one
    // go on sharing it: its bytes are written already, and comparing it costs nothing.
    return equal(merged, own) ? own : merged;
  });
  // With nothing retained, the selected copy stays the object it is.
  return messages.every((message, index) => message === selected.messages[index])
    ? selected
    : { ...selected, messages };
}

const rank = { running: 0, cancelled: 1, error: 2, complete: 3 };
// A restarted device only saw its own copy stop; any other copy of the run knows better.
const interrupted = (message: Message) => message.error === interruptedReplyError;
/**
 * Whether this copy is what the computer that ran the reply says of a stop that cut it off, or for
 * which its agent saved where it stood (src/lib/cut-off.ts). Nothing goes on with that run, so a device
 * that still saw it run, that lost its request with the computer or heard only that it was cancelled
 * knows less, and none knows more but one that saw it complete. Until 2026-12-29 a phone that followed a
 * reply as its computer restarted showed it as running from then on, and published that back.
 */
const cutOffThere = (message: Message) =>
  !!message.cutOff && (interrupted(message) || message.status === 'complete');
const score = (message: Message) =>
  !interrupted(message) ? rank[message.status] : message.cutOff ? 2.5 : -1;
/** Whether `own` recorded more of a reply than `other`, as what came after that. */
function recordedMore(own: Message, other: Message): boolean {
  const more =
    own.blocks.length - other.blocks.length ||
    (own.usage?.revision ?? -1) - (other.usage?.revision ?? -1);
  if (more) return more > 0;
  const [text, before] = [messageText(own), messageText(other)];
  return text !== before && text.startsWith(before);
}
/**
 * A reply as the later of its copies `own` and `cut` has it, of which the computer that ran it made
 * `cut`: ended by that stop unless it completed, with what `own` recorded beyond it, as a device that
 * followed the run may have to its last moment.
 */
function withItsEnd(own: Message, cut: Message): Message {
  if (score(own) > score(cut)) return own;
  if (score(own) === score(cut))
    // Both say so, and one of them has more of what came before it.
    return cut.status !== 'complete' && recordedMore(cut, own)
      ? { ...own, blocks: mergeActivityBlocks(cut.blocks, own.blocks) }
      : own;
  if (cut.status === 'complete' || !recordedMore(own, cut)) return cut;
  const { backgroundWait: _wait, awaits: _awaits, resting: _rest, ...rest } = own;
  return { ...rest, status: cut.status, error: cut.error, cutOff: cut.cutOff };
}
/**
 * The later of two copies of one reply, `left` this device's and `right` the relay's. Only the
 * computer running a reply writes it, so its copies differ in time, never in content. Its answer
 * is not one growing text: the text written before a call becomes a progress comment and the
 * answer starts again. So the status decides first, then the blocks and the usage revision the
 * reply recorded, then an answer a new turn emptied (a reply that waited for background work goes
 * on in another turn, which starts its answer again before it records anything), then an answer
 * extending the other; otherwise the relay's copy, which the running computer publishes, is the
 * later one. Requiring one answer to extend the other made a conflict copy of a chat whenever a
 * phone held its reply from an earlier step.
 */
function laterReply(left: Message, right: Message): Message {
  for (const difference of [
    score(left) - score(right),
    left.blocks.length - right.blocks.length,
    (left.usage?.revision ?? -1) - (right.usage?.revision ?? -1),
  ])
    if (difference) return difference > 0 ? left : right;
  const emptied = (message: Message) =>
    !messageText(message) && message.blocks.some((block) => block.type === 'markdown');
  if (emptied(left) !== emptied(right)) return emptied(left) ? left : right;
  return messageText(left).startsWith(messageText(right)) ? left : right;
}
/**
 * The later of the two copies of the reply at `index`, as `laterReply` tells, unless that is a copy
 * still running and the other one interrupted while either conversation went on past the reply
 * (`followedPast`). The interruption is then its computer's own, made as it started again, and the
 * running copy a device's stale one: kept, it brought the reply back on every device, where it
 * read as running in History for days and nothing ended it (reported 2026-12-16).
 */
function laterStep(left: Conversation, right: Conversation, index: number): Message {
  const a = left.messages[index],
    b = right.messages[index];
  const chosen = laterReply(a, b);
  const other = chosen === a ? b : a;
  return chosen.status === 'running' &&
    interrupted(other) &&
    (followedPast(left.messages, index) || followedPast(right.messages, index))
    ? other
    : chosen;
}
/**
 * A conversation without a reply still running that a later reply follows (`followedPast`), which
 * no run would ever end: the merge ends it as interrupted, whichever copy brought it, so a device
 * that published it before this rule cannot bring it back. The conversation itself when it holds
 * none.
 */
function settledReplies(conversation: Conversation): Conversation {
  let messages: Message[] | undefined;
  conversation.messages.forEach((message, index) => {
    if (message.status !== 'running' || !followedPast(conversation.messages, index)) return;
    const { backgroundWait: _wait, awaits: _awaits, resting: _rest, ...ended } = message;
    (messages ??= [...conversation.messages])[index] = {
      ...ended,
      status: 'cancelled',
      error: interruptedReplyError,
    };
  });
  return messages ? { ...conversation, messages } : conversation;
}

/**
 * Whether `copy` holds nothing `other` lacks: its messages begin `other`'s, each the same or an
 * earlier step of the same reply.
 */
function earlierCopy(copy: Conversation, other: Conversation): boolean {
  return (
    copy.messages.length <= other.messages.length &&
    copy.messages.every((message, index) => {
      const later = other.messages[index];
      if (message.id !== later.id) return false;
      return (
        equal(message, later) ||
        (message.role === 'assistant' &&
          later.role === 'assistant' &&
          !!message.runId &&
          message.runId === later.runId &&
          equal(message.settings, later.settings) &&
          laterStep(other, copy, index) === later)
      );
    })
  );
}

function sameRun(
  left: Conversation,
  right: Conversation,
  base?: Conversation,
  options?: MergeOptions,
): Conversation | undefined {
  let { settings, chosenAt } = left;
  let archived = left.archived;
  if (
    (left.historyRevision ?? 0) !== (right.historyRevision ?? 0) ||
    !equal(left.rewind, right.rewind) ||
    left.settings.provider !== right.settings.provider ||
    !equal(left.location, right.location)
  )
    return;
  const archiveDiffers = !!left.archived !== !!right.archived;
  const settingsDiffer = !equal(left.settings, right.settings);
  // The base tells which side made a one-sided change. A device can hold a chat its baseline
  // lacks, as when a phone closed the Viewer after saving what a sync took in but before saving
  // the baseline that came with it (2026-10-15). A copy that holds nothing the other lacks is then
  // the earlier one, and the other's archive and settings are changes made since, such as a move
  // to History on another device, which made a conflict copy of the chat.
  const before =
    base ??
    (!archiveDiffers && !settingsDiffer
      ? undefined
      : earlierCopy(left, right)
        ? left
        : earlierCopy(right, left)
          ? right
          : undefined);
  if (archiveDiffers) {
    // Opening an app session can archive a chat while its owning host publishes a reply.
    // Keep the one-sided archive/restore change together with that response checkpoint.
    if (before && !!left.archived === !!before.archived) archived = right.archived;
    else if (!before || !!right.archived !== !!before.archived) return;
  }
  if (settingsDiffer) {
    // A response checkpoint and a one-sided edit for the next request, such as the account
    // switched to after a usage limit, are independent. Conflicting settings edits still
    // produce the existing conflict copy.
    if (before && equal(left.settings, before.settings)) ({ settings, chosenAt } = right);
    else if (!before || !equal(right.settings, before.settings)) return;
  }
  const messages = [];
  let sharedRun = false;
  for (let i = 0; i < Math.max(left.messages.length, right.messages.length); i++) {
    const a = left.messages[i],
      b = right.messages[i];
    if (!a || !b) {
      messages.push(a ?? b);
      continue;
    }
    if (a.id !== b.id) return;
    if (a.runId && a.runId === b.runId) sharedRun = true;
    if (equal(a, b)) {
      messages.push(a);
      continue;
    }
    if (!a.runId || a.runId !== b.runId) return;
    if (!equal(a.settings, b.settings)) return;
    const chosen = laterStep(left, right, i);
    const other = chosen === a ? b : a;
    // Unless the execution host itself restarted without this run: keep the newest checkpoint
    // content, but nothing will finish it, so its interruption outranks the stale running copy.
    const selected =
      chosen.status === 'running' && interrupted(a) && options?.deadRun?.(left, a)
        ? { ...chosen, status: 'cancelled' as const, error: interruptedReplyError }
        : cutOffThere(chosen) && score(other) < score(chosen)
          ? withItsEnd(other, chosen)
          : chosen;
    messages.push({
      ...selected,
      ...(a.tookOver || b.tookOver ? { tookOver: a.tookOver ?? b.tookOver } : {}),
      ...mergeUndone(a, b),
      ...(a.proposedPlans || b.proposedPlans
        ? { proposedPlans: mergeProposedPlans(a.proposedPlans, b.proposedPlans) }
        : {}),
      ...(a.compactions || b.compactions
        ? { compactions: mergeCompactions(a.compactions, b.compactions) }
        : {}),
      ...(a.usage || b.usage ? { usage: latestTokenUsage(selected.usage, other.usage) } : {}),
      ...(a.accountUsage || b.accountUsage
        ? { accountUsage: latestAccountUsage(a.accountUsage, b.accountUsage) }
        : {}),
      blocks: mergeActivityBlocks(selected.blocks, other.blocks),
      ...(a.fileChanges || b.fileChanges
        ? { fileChanges: latestFileChanges(a.fileChanges, b.fileChanges) }
        : {}),
      ...(a.usageLimit || b.usageLimit
        ? { usageLimit: latestUsageLimit(a.usageLimit, b.usageLimit) }
        : {}),
      ...(selected.rerouted || other.rerouted
        ? { rerouted: selected.rerouted ?? other.rerouted }
        : {}),
      ...(a.goal || b.goal ? { goal: latestGoal(a.goal, b.goal) } : {}),
      ...(a.timeSpent || b.timeSpent
        ? { timeSpent: latestTimeSpent(a.timeSpent, b.timeSpent) }
        : {}),
      ...(a.memory || b.memory ? { memory: latestMemoryUse(a.memory, b.memory) } : {}),
      ...(a.autoContinue || b.autoContinue
        ? { autoContinue: mergeAutoContinue(a.autoContinue, b.autoContinue) }
        : {}),
      ...(a.cutOff || b.cutOff ? { cutOff: mergeCutOff(selected.status, a, b) } : {}),
      ...(a.questions || b.questions
        ? { questions: mergeQuestions(a.questions, b.questions) }
        : {}),
      ...(a.elicitations || b.elicitations
        ? { elicitations: mergeElicitations(a.elicitations, b.elicitations) }
        : {}),
      ...(a.steering || b.steering ? { steering: mergeSteering(a.steering, b.steering) } : {}),
      ...(a.steeringPlaces || b.steeringPlaces
        ? { steeringPlaces: mergeSteeringPlaces(a.steeringPlaces, b.steeringPlaces) }
        : {}),
      ...(a.images || b.images ? { images: mergeImages(a.images, b.images) } : {}),
      ...(a.interim || b.interim ? { interim: mergeInterim(a.interim, b.interim) } : {}),
      ...(selected.status === 'running' && (a.resting || b.resting)
        ? { resting: latestResting(a.resting, b.resting) }
        : {}),
      ...(selected.status === 'running' && (a.awaits || b.awaits)
        ? { awaits: latestAwaits(a.awaits, b.awaits) }
        : {}),
      plan: (a.plan?.revision ?? -1) >= (b.plan?.revision ?? -1) ? a.plan : b.plan,
      ...(a.visualizations || b.visualizations
        ? { visualizations: mergeVisualizations(a.visualizations, b.visualizations) }
        : {}),
      ...(a.artifacts || b.artifacts
        ? { artifacts: mergeArtifactRecords(a.artifacts, b.artifacts) }
        : {}),
      ...(a.sentFiles ||
      b.sentFiles ||
      a.extraSentFiles ||
      b.extraSentFiles ||
      a.laterSentFiles ||
      b.laterSentFiles
        ? mergeMessageFiles(a, b)
        : {}),
      ...(a.screens || b.screens ? { screens: mergeScreenCards(a.screens, b.screens) } : {}),
      workflow:
        (a.workflow?.revision ?? -1) >= (b.workflow?.revision ?? -1) ? a.workflow : b.workflow,
      nativeWorkflows:
        (a.nativeWorkflows?.revision ?? -1) >= (b.nativeWorkflows?.revision ?? -1)
          ? a.nativeWorkflows
          : b.nativeWorkflows,
      ...(a.durationMs != null || b.durationMs != null
        ? { durationMs: Math.max(a.durationMs ?? 0, b.durationMs ?? 0) }
        : {}),
    });
  }
  if (!sharedRun) return;
  const title =
    left.titleStatus === 'generated' ? left : right.titleStatus === 'generated' ? right : left;
  return {
    ...left,
    archived,
    settings,
    chosenAt,
    title: title.title,
    titleStatus: title.titleStatus,
    titleSource: title.titleSource,
    updatedAt: left.updatedAt > right.updatedAt ? left.updatedAt : right.updatedAt,
    messages,
  };
}
export function sharedWorkspace(workspace: Workspace): SharedWorkspace {
  return sharedSchema.parse(workspace);
}

/**
 * Whether `after` is `before` with only its replies further along: the same messages in the same
 * order, the user's unchanged, and the chat itself the same apart from when it was updated. A
 * merge reconciles such copies by itself. Any other change (a message added or removed, a rewind,
 * an archive, settings, a title, a new chat) has to reach the sync checkpoint at once, because
 * after a reload a saved copy the checkpoint lags behind looks edited on that device.
 */
export function onlyRepliesMoved(before: Conversation | undefined, after: Conversation): boolean {
  if (!before || before.messages.length !== after.messages.length) return false;
  for (let i = 0; i < before.messages.length; i++) {
    const a = before.messages[i],
      b = after.messages[i];
    if (a.id !== b.id || a.role !== b.role || (a.role !== 'assistant' && !equal(a, b)))
      return false;
  }
  return equal(
    { ...after, updatedAt: before.updatedAt, messages: [] },
    { ...before, messages: [] },
  );
}

/**
 * The relay's copy of a conversation this device only received, with the later step of any reply
 * this device's copy holds: a device following a reply it started hears its steps from the
 * reply's request before the relay has them.
 */
function receivedChat(
  local: Conversation,
  relay: Conversation,
  options?: MergeOptions,
): Conversation {
  const merged = sameRun(local, relay, local, options);
  return merged ? { ...relay, messages: merged.messages } : retainQuestions(relay, local);
}

/**
 * A conversation kept beside its original as a copy, under an id of its own. A reply it holds as
 * running goes on in the original, which keeps the id its computer reports to, so the copy's ends
 * here: left running, it waited for an end that never came, and its chat could neither be steered
 * nor sent another message (2026-10-15).
 */
function conflictCopy(conversation: Conversation): Conversation {
  return {
    ...conversation,
    id: crypto.randomUUID(),
    title: `${conversation.title} (conflict copy)`,
    titleStatus: 'fallback',
    messages: conversation.messages.map((message) => {
      if (
        message.status !== 'running' &&
        !message.autoContinue &&
        !message.cutOff &&
        !message.usage?.cache
      )
        return message;
      const copy: Message = { ...message };
      // The original goes on by itself after a usage limit, so the copy does not.
      delete copy.autoContinue;
      // And from where a stop cut it off, once its user says so.
      delete copy.cutOff;
      // So does the prompt cache its replies left, which the original's CLI holds: nothing
      // compacts the copy for it (src/lib/idle-compact.ts).
      if (copy.usage?.cache) {
        const { cache: _cache, ...usage } = copy.usage;
        copy.usage = usage;
      }
      if (message.status !== 'running') return copy;
      copy.status = 'cancelled';
      copy.error = copiedReplyError;
      delete copy.backgroundWait;
      delete copy.awaits;
      delete copy.resting;
      return copy;
    }),
  };
}

/**
 * Copies of one conversation, each with what any of them names that never changes of where it came
 * from: the worktree it works in and the chat that started it. A copy without one came through a
 * relay or an app that does not know of it, and neither counts as edited nor takes it from the
 * others.
 */
export function sameOrigin(copies: (Conversation | undefined)[]): (Conversation | undefined)[] {
  for (const field of ['worktree', 'startedBy'] as const) {
    const known = copies.find((copy) => copy?.[field])?.[field];
    if (known)
      copies = copies.map((copy) => (!copy || copy[field] ? copy : { ...copy, [field]: known }));
  }
  return copies;
}

/**
 * Copies of one conversation, each with when the settings it has were chosen: the latest time any of
 * them names for the same ones, so that a copy does not count as edited for that alone. Where the
 * others came from the first (`fromFirst`), settings that differ from its and come with no later time
 * went through an app or a relay that does not know of it, and were chosen after all that is known:
 * those of the copies, and those the messages that wait in it carry (`waiting`).
 */
export function sameChoice(
  copies: (Conversation | undefined)[],
  fromFirst = true,
  waiting: readonly (string | undefined)[] = [],
): (Conversation | undefined)[] {
  const [first] = copies;
  const times = [...copies.map((copy) => copy?.chosenAt), ...waiting];
  return copies.map((copy) => {
    if (!copy) return copy;
    const alike = copies.filter((other) => other && equal(other.settings, copy.settings));
    let chosenAt = alike.map((other) => other!.chosenAt ?? '').reduce((a, b) => (a < b ? b : a));
    if (fromFirst && first && !alike.includes(first) && chosenAt <= (first.chosenAt ?? ''))
      chosenAt = choiceTime(times, new Date(1));
    return (copy.chosenAt ?? '') === chosenAt ? copy : { ...copy, chosenAt };
  });
}

// A stopped host can publish its last checkpoint after another device deletes
// the chat. Only background reply/title updates yield to that deletion; retain
// conflict copies for new messages or deliberate settings/location/title edits.
function backgroundUpdate(before: Conversation, updated: Conversation): boolean {
  const metadata = { ...updated, updatedAt: before.updatedAt, messages: before.messages };
  if (
    before.titleStatus === 'pending' &&
    ((updated.titleStatus === 'generated' && updated.titleSource) ||
      (updated.titleStatus === 'fallback' && updated.title === before.title))
  ) {
    metadata.title = before.title;
    metadata.titleStatus = before.titleStatus;
    metadata.titleSource = before.titleSource;
  }
  if (!equal(metadata, before) || before.messages.length !== updated.messages.length) return false;
  if (equal(before.messages, updated.messages)) return true;
  return (
    !!sameRun(before, updated, before) &&
    before.messages.every(
      (message, index) =>
        equal(message, updated.messages[index]) ||
        (message.status === 'running' &&
          !!message.runId &&
          message.id === updated.messages[index].id),
    )
  );
}

// Preferences and credentials are not replicated. Retain divergent chat edits as a copy;
// stop on metadata conflicts instead of silently changing execution routing.
export function mergeShared(
  base: SharedWorkspace,
  local: SharedWorkspace,
  remote: SharedWorkspace,
  options?: MergeOptions,
): SharedWorkspace {
  const merge = <T extends { id: string }>(
    old: T[],
    ours: T[],
    theirs: T[],
    chats: boolean | 'named' = false,
  ): T[] => {
    const b = new Map(old.map((v) => [v.id, v])),
      l = new Map(ours.map((v) => [v.id, v])),
      r = new Map(theirs.map((v) => [v.id, v]));
    const result: T[] = [];
    for (const id of new Set([...b.keys(), ...l.keys(), ...r.keys()])) {
      let before = b.get(id),
        left = l.get(id),
        right = r.get(id);
      if (chats === true)
        [before, left, right] = sameChoice(
          sameMarks(
            samePersistence(
              sameOrigin([before, left, right] as unknown as (Conversation | undefined)[]),
            ),
          ),
          !options?.newerHere,
        ) as unknown as (T | undefined)[];
      // A conversation this device only received follows the relay, whatever the baseline holds,
      // and goes once the relay no longer has it.
      if (chats === true && left && !equal(left, right) && options?.received?.(id)) {
        if (right)
          result.push(
            receivedChat(
              left as unknown as Conversation,
              right as unknown as Conversation,
              options,
            ) as unknown as T,
          );
        continue;
      }
      if (equal(left, right) || equal(before, right)) {
        if (left)
          result.push(
            chats === true
              ? (retainQuestions(
                  left as unknown as Conversation,
                  right as unknown as Conversation,
                ) as unknown as T)
              : left,
          );
      } else if (equal(before, left)) {
        if (right)
          result.push(
            chats === true
              ? (retainQuestions(
                  right as unknown as Conversation,
                  left as unknown as Conversation,
                ) as unknown as T)
              : right,
          );
      } else if (chats) {
        if (chats === 'named') {
          if (right) result.push(right);
          if (left)
            result.push({
              ...left,
              id: crypto.randomUUID(),
              name: `${(left as T & { name: string }).name} (conflict copy)`,
            });
          continue;
        }
        if (
          before &&
          (!left || !right) &&
          backgroundUpdate(
            before as unknown as Conversation,
            (left ?? right) as unknown as Conversation,
          )
        )
          continue;
        if (left && right) {
          const a = left as unknown as Conversation,
            b = right as unknown as Conversation;
          if ((a.historyRevision ?? 0) !== (b.historyRevision ?? 0)) {
            // Rewind and file Undo replace the history: an older copy yields unless it holds
            // deliberate edits. Its one-sided archive change still applies, as for replies.
            const newer = (a.historyRevision ?? 0) > (b.historyRevision ?? 0) ? a : b;
            const older = newer === a ? b : a;
            const original = before as unknown as Conversation | undefined;
            const archivedOlder =
              !!original &&
              !!older.archived !== !!original.archived &&
              !!newer.archived === !!original.archived;
            result.push(
              (archivedOlder ? { ...newer, archived: older.archived } : newer) as unknown as T,
            );
            if (!original || !backgroundUpdate(original, { ...older, archived: original.archived }))
              result.push(conflictCopy(older) as unknown as T);
            continue;
          }
          const response = sameRun(
            left as unknown as Conversation,
            right as unknown as Conversation,
            before as unknown as Conversation | undefined,
            options,
          );
          if (response) {
            result.push(response as unknown as T);
            continue;
          }
        }
        if (right) result.push(right);
        if (left) result.push(conflictCopy(left as unknown as Conversation) as unknown as T);
      } else if (options?.newerHere) {
        if (left) result.push(left);
      } else
        throw new Error(
          'Computer or account settings changed on both devices. Export this workspace before resolving the conflicting settings.',
        );
    }
    // Whichever side a conversation came from, a reply that ran no longer reads as ended.
    return chats === true
      ? result.map((item) => settledReplies(item as unknown as Conversation) as unknown as T)
      : result;
  };
  // A computer or an account that one side let go of stays where the other connected it since: `needed`
  // are those that the connections and their computers name.
  const mergeFleet = <T extends { id: string }>(
    old: T[],
    ours: T[],
    theirs: T[],
    needed: string[],
  ) => {
    const kept = merge(old, ours, theirs);
    for (const id of needed) {
      const named = [...theirs, ...ours].find((item) => item.id === id);
      if (named && !kept.some((item) => item.id === id)) kept.push(named);
    }
    return kept;
  };
  const [b, l, r] = [base.fleet, local.fleet, remote.fleet];
  const connections = merge(b.connections, l.connections, r.connections);
  const uses = connections.map((c) => c.accountId);
  const accounts = mergeFleet(b.accounts, l.accounts, r.accounts, uses);
  const runsIn = connections.map((c) => c.environmentId);
  const environments = mergeFleet(b.environments, l.environments, r.environments, runsIn);
  const isOn = environments.map((e) => e.computerId);
  const computers = mergeFleet(b.computers, l.computers, r.computers, isOn);
  const conversations = merge(base.conversations, local.conversations, remote.conversations, true);
  const sent = ({ id, conversationId }: { id: string; conversationId: string }) => {
    const conversation = conversations.find((c) => c.id === conversationId);
    return conversation ? holdsMessage(conversation, id) : !!options?.holds?.(conversationId, id);
  };
  return {
    fleet: { computers, environments, accounts, connections },
    conversations,
    ...(local.workflows || remote.workflows || base.workflows
      ? {
          workflows: merge(
            base.workflows ?? [],
            local.workflows ?? [],
            remote.workflows ?? [],
            'named',
          ),
        }
      : {}),
    ...(local.inputTemplates || remote.inputTemplates || base.inputTemplates
      ? {
          inputTemplates: merge(
            base.inputTemplates ?? [],
            local.inputTemplates ?? [],
            remote.inputTemplates ?? [],
            'named',
          ),
        }
      : {}),
    ...claudeInstructionsField(
      mergeClaudeInstructions(
        base.claudeInstructions,
        local.claudeInstructions,
        remote.claudeInstructions,
      ),
    ),
    ...codexInstructionsField(
      mergeCodexInstructions(
        base.codexInstructions,
        local.codexInstructions,
        remote.codexInstructions,
      ),
    ),
    ...autoCompactDefaultsField(
      mergeAutoCompactDefaults(
        base.autoCompactDefaults,
        local.autoCompactDefaults,
        remote.autoCompactDefaults,
      ),
    ),
    ...appSessionsField(mergeAppSessions(base.appSessions, local.appSessions, remote.appSessions)),
    ...folderIconsField(mergeFolderIcons(base.folderIcons, local.folderIcons, remote.folderIcons)),
    ...accountColorsField(
      mergeAccountColors(base.accountColors, local.accountColors, remote.accountColors, {
        accounts,
        connections,
      }),
    ),
    ...snoozesField(mergeSnoozes(base.snoozes, local.snoozes, remote.snoozes)),
    ...pinsField(mergePins(base.pins, local.pins, remote.pins)),
    ...sidebarOrderField(
      mergeSidebarOrder(base.sidebarOrder, local.sidebarOrder, remote.sidebarOrder),
    ),
    ...comparisonsField(mergeComparisons(base.comparisons, local.comparisons, remote.comparisons)),
    ...queuedField(
      mergeQueued(base.queuedMessages, local.queuedMessages, remote.queuedMessages, sent),
    ),
  };
}
// An absent value follows the default text, so it stays absent rather than undefined.
const claudeInstructionsField = (value: string | undefined) =>
  value === undefined ? {} : { claudeInstructions: value };
const codexInstructionsField = (value: string | undefined) =>
  value === undefined ? {} : { codexInstructions: value };
const autoCompactDefaultsField = (value: SharedWorkspace['autoCompactDefaults']) =>
  value === undefined ? {} : { autoCompactDefaults: value };
const appSessionsField = (value: SharedWorkspace['appSessions']) =>
  value === undefined ? {} : { appSessions: value };
const folderIconsField = (value: SharedWorkspace['folderIcons']) =>
  value === undefined ? {} : { folderIcons: value };
const accountColorsField = (value: SharedWorkspace['accountColors']) =>
  value === undefined ? {} : { accountColors: value };
const snoozesField = (value: SharedWorkspace['snoozes']) =>
  value === undefined ? {} : { snoozes: value };
const pinsField = (value: SharedWorkspace['pins']) => (value === undefined ? {} : { pins: value });
const sidebarOrderField = (value: SharedWorkspace['sidebarOrder']) =>
  value === undefined ? {} : { sidebarOrder: value };
const comparisonsField = (value: SharedWorkspace['comparisons']) =>
  value === undefined ? {} : { comparisons: value };
const queuedField = (value: SharedWorkspace['queuedMessages']) =>
  value === undefined ? {} : { queuedMessages: value };
export type Presence = {
  accountUpdates?: import('./live-usage').AccountUpdate[];
  /**
   * What this computer's app takes from other devices beyond chats: `signIn` (its accounts sign
   * in from elsewhere) and `server` (a server no one sits at). Older apps and relays report none.
   */
  features?: string[];
  /**
   * The computer's app sends the messages every device queues for the chats it runs
   * (src/lib/queue.ts). Older apps and relays leave it out: each device then sends its own.
   */
  queues?: true;
  /**
   * The computer's app answers other devices about its folders' git repositories
   * (src/lib/chat-worktrees.ts). Older apps and relays leave it out.
   */
  repositories?: true;
  /**
   * The computer's app takes what a user writes to a sub-agent of the chats it runs, and tells the
   * agent of a chat which one a message is about (`providers/about.rs`). Older apps and relays
   * leave it out: nothing is written to a sub-agent there, which its chat's agent would take for
   * its own.
   */
  subAgents?: true;
  /**
   * The chats this computer's Monitors keep at work, which have not finished though their replies
   * ended (src/lib/monitored-chats.ts). Left out when there are none, and by older apps and relays.
   */
  monitoring?: string[];
  /** The start of the app that speaks for this computer, which a window reload keeps. */
  start?: string;
  environmentId: string;
  seenAt: number;
  online: boolean;
  connections: {
    connectionId: string;
    installed: boolean;
    auth: string;
    detail: string;
    version: string | null;
  }[];
  running: string[];
};
export type RelayJob = {
  id: string;
  source: string;
  target: string;
  method:
    | 'run'
    | 'usage'
    | 'account'
    | 'models'
    | 'title'
    | 'folderIcon'
    | 'folders'
    | 'context'
    | 'mentions'
    | 'nativeInstructions'
    | 'liveOutput'
    | 'toolOutput'
    | 'toolOutputImage'
    | 'toolOutputModel'
    | 'toolOutputModelViews'
    | 'toolOutputTable'
    | 'toolOutputDocument'
    | 'toolOutputFile'
    | 'mcp'
    | 'plugins'
    | 'undoFiles'
    | 'answer'
    | 'elicitation'
    | 'steer'
    | 'release'
    | 'screens'
    | 'repository'
    | 'pulls'
    | 'stopWork'
    | 'tellAgent'
    | 'untellAgent'
    | 'goOn'
    | 'project'
    | 'memories'
    | 'contextFiles'
    | 'signIn'
    | 'signInCode';
  args: Record<string, unknown>;
  status: 'queued' | 'running' | 'complete' | 'error' | 'cancelled';
  events: unknown[];
  result?: unknown;
  error?: string;
  /** What cut off the reply it ran, as its chat has it once that comes. */
  cutOff?: CutOff;
  cancel: boolean;
  /** The relay gave it up, having heard nothing of its computer for a while, which may do it all the same. */
  silent?: true;
};
