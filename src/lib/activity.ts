import { z } from 'zod';
import { compactionSchema, mergeCompactions } from './compaction.ts';
import { accountUsageSchema, latestAccountUsage } from './spend.ts';
import type { ContentBlock, Message, RunEvent } from './domain';
import { fileChangesSchema, latestFileChanges } from './file-changes.ts';
import { planSchema } from './plans.ts';
import { proposedPlanSchema, mergeProposedPlans } from './proposed-plans.ts';
import { visualizationSchema, mergeVisualizations } from './visualizations.ts';
import { artifactRecordSchema, mergeArtifactRecords } from './artifact-records.ts';
import { mergePublishedArtifacts, publishedArtifactSchema } from './published-artifacts.ts';
import { sentFilesSchema, placeSentFiles } from './sent-files.ts';
import { screenCardSchema, mergeScreenCards } from './screens.ts';
import { questionRequestSchema, mergeQuestions } from './questions.ts';
import { applyQuestionDraft } from './question-drafts.ts';
import { elicitationReceiptSchema, mergeElicitations } from './elicitations.ts';
import {
  aboutSchema,
  steeringReceiptSchema,
  mergeSteering,
  mergeSteeringPlaces,
} from './steering.ts';
import { workflowProgressSchema, nativeWorkflowsSchema } from './workflows.ts';
import { reasoningBlockSchema, mergeReasoningBlocks } from './reasoning.ts';
import { usageLimitSchema, latestUsageLimit } from './usage-limits.ts';
import { reroutedSchema } from './reroutes.ts';
import { goalSnapshotSchema, latestGoal } from './codex-goals.ts';
import { memoryUseSchema, latestMemoryUse } from './memory-use.ts';
import { timeSpentSchema, latestTimeSpent } from './time-spent.ts';
import { latestResting, mergeInterim, restOf } from './persistent-mode.ts';
import { mergeImages, storedImageSchema } from './images.ts';
import { jsonEqual } from './json-equal.ts';

/**
 * The chats a running reply waits for in chat_wait, none once it waits for none. Only the computer that runs
 * it says so, and the later revision of that holds, whatever else two copies of the reply differ in.
 */
export const awaitsSchema = z.object({
  revision: z.number().int().positive().max(Number.MAX_SAFE_INTEGER),
  chats: z.array(z.string().uuid()),
});
export type Awaits = z.infer<typeof awaitsSchema>;
export const latestAwaits = (left?: Awaits, right?: Awaits): Awaits | undefined =>
  (left?.revision ?? -1) >= (right?.revision ?? -1) ? left : right;
export const activityStatusSchema = z.enum([
  'running',
  'complete',
  'error',
  'blocked',
  'cancelled',
  'unknown',
]);
/** The size of a tool result kept on the computer that ran it; its content is read on demand. */
export const toolOutputSummarySchema = z.object({
  lines: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  bytes: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER),
  images: z.number().int().nonnegative().optional(),
  stderr: z.boolean().optional(),
  exitCode: z.number().int().min(-Number.MAX_SAFE_INTEGER).max(Number.MAX_SAFE_INTEGER).optional(),
  truncated: z.boolean().optional(),
});
export type ToolOutputSummary = z.infer<typeof toolOutputSummarySchema>;
export const toolActivitySchema = z.object({
  id: z.string(),
  revision: z.number().int().nonnegative(),
  category: z.enum(['skill', 'search', 'agent', 'tool', 'hook']),
  name: z.string(),
  status: activityStatusSchema,
  // Kept whole. Computers before 2026-10-10 shortened long ones and flagged them truncated.
  command: z.string().optional(),
  commandTruncated: z.boolean().optional(),
  shell: z.enum(['bash', 'sh', 'zsh', 'powershell', 'cmd']).optional(),
  input: z.string().optional(),
  inputTruncated: z.boolean().optional(),
  output: toolOutputSummarySchema.optional(),
  elapsedMs: z.number().int().min(0).max(31_536_000_000).optional(),
  // When the record began, in milliseconds into its reply.
  startMs: z.number().int().min(0).max(31_536_000_000).optional(),
  // How much of that the model took to write the call, before it ran.
  writeMs: z.number().int().min(0).max(31_536_000_000).optional(),
  // Claude Code holds the call back until calls before it in its message end: it has not begun.
  waiting: z.boolean().optional(),
  // How much of elapsedMs the call waited so, once it began; past writeMs, the rest is its own.
  waitMs: z.number().int().min(0).max(31_536_000_000).optional(),
  progress: z
    .object({
      kind: z.enum(['heartbeat', 'output', 'terminal']),
      atElapsedMs: z.number().int().min(0).max(31_536_000_000),
    })
    .optional(),
  parentId: z.string().optional(),
  detail: z.string().optional(),
  query: z.string().optional(),
  path: z.string().optional(),
  operation: z.string().optional(),
  // The sub-agent a message to one went to, by what its CLI knows that by.
  toAgent: z.string().optional(),
  commandRun: z.boolean().optional(),
  // The launch returned while its task kept running; the status then follows that task.
  background: z.boolean().optional(),
  // When a rest of the agent's ends by itself, in milliseconds since 1970 on its computer's clock.
  until: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
  facts: z.array(z.object({ label: z.string(), value: z.string() })).default([]),
  sources: z.array(z.object({ title: z.string(), url: z.string() })).default([]),
  agents: z
    .array(
      z.object({
        id: z.string(),
        agentId: z.string().optional(),
        name: z.string(),
        status: activityStatusSchema,
        parentId: z.string().optional(),
        // A sub-agent's task, messages and result are kept whole. Replies saved before
        // 2026-09-29 kept 16 messages of up to 16,000 UTF-16 units and marked the rest.
        task: z.string().optional(),
        result: z.string().optional(),
        messages: z
          .array(
            z.object({
              id: z.string(),
              text: z.string(),
              complete: z.boolean(),
              // The child's own calls recorded before this message began; older replies lack it.
              after: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
            }),
          )
          .optional(),
        messagesTruncated: z.boolean().optional(),
        background: z.boolean().optional(),
        // When the sub-agent began, in milliseconds into its reply, and how long it ran.
        startMs: z.number().int().min(0).max(31_536_000_000).optional(),
        elapsedMs: z.number().int().min(0).max(31_536_000_000).optional(),
        // The model it runs, as its CLI reported it (claude-sonnet-5-5), and the reasoning
        // effort it runs at, or the one its call asked for until it reported its own. Replies
        // saved before 2026-12-16 have neither.
        model: z.string().optional(),
        reasoning: z.string().optional(),
        // What the chat's user wrote to it on its page while it worked, which it read once `after`
        // of its calls and `said` of its messages were there. One without a place waits for its
        // next step, or was never read. The reply keeps the images too (`applyRunEvent`).
        told: z
          .array(
            z.object({
              id: z.string(),
              text: z.string(),
              at: z.string().optional(),
              images: z.array(storedImageSchema).optional(),
              after: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
              said: z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER).optional(),
            }),
          )
          .optional(),
      }),
    )
    .default([]),
});
export type ToolActivity = Omit<z.infer<typeof toolActivitySchema>, 'facts'> & {
  facts?: z.infer<typeof toolActivitySchema>['facts'];
};

/** How long a call took itself, without the time it waited for the calls before it to end. */
export function toolOwnElapsed(tool: Pick<ToolActivity, 'elapsedMs' | 'waitMs'>) {
  return tool.elapsedMs == null ? undefined : Math.max(0, tool.elapsedMs - (tool.waitMs ?? 0));
}

export function toolElapsed(ms: number): string {
  const seconds = Math.floor(ms / 1000);
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m ${seconds % 60}s`;
  return `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
}

export function toolProgressLabel(tool: ToolActivity): string | undefined {
  if (!tool.progress) return;
  return {
    heartbeat: 'Progress reported',
    output: 'Output received',
    terminal: 'Terminal interaction',
  }[tool.progress.kind];
}

export function safeSourceUrl(value: string): string | undefined {
  try {
    const url = new URL(value);
    if (['http:', 'https:'].includes(url.protocol) && !url.username && !url.password)
      return url.href;
  } catch {
    /* Invalid provider links are never actionable. */
  }
}

// The saved block an incoming one updates: reasoning, a call or a progress message by its id, a
// note by its text.
function blockKey(block: ContentBlock) {
  if (block.type === 'reasoning') return `reasoning\n${block.id}`;
  if (block.type !== 'activity') return;
  if (block.tool) return `tool\n${block.tool.id}`;
  if (block.progress) return `progress\n${block.progress.id}`;
  return `note\n${block.text}`;
}

// The key of a message's answer among its blocks' keys, which name no answer.
const ANSWER = 'answer';

/**
 * Where each block of a message sits by its key, so that an event of a reply with thousands of
 * calls reads one block rather than all of them. Through the page's state proxies, finding one
 * among the 14,708 blocks of a Codex reply took 4.5 ms an event, and following that reply again
 * after its window was built again 66 seconds (2026-12-19), longer than the minute after which
 * the app builds a silent window again. A message's blocks are only appended to, edited in their
 * place, or replaced by another array, which this indexes again.
 */
type Places = {
  blocks: ContentBlock[];
  keys: Map<string, number>;
  indexed: number;
  /** The comments the agent wrote on the way, and its calls that show the user something. */
  comments: number[];
  shows: number[];
};
const placesOf = new WeakMap<Message, Places>();

/** The index of the blocks of `message`, with those that came since it was last read. */
function indexOf(message: Message): Places {
  const blocks = message.blocks;
  let places = placesOf.get(message);
  if (!places || places.blocks !== blocks || places.indexed > blocks.length) {
    places = { blocks, keys: new Map(), indexed: 0, comments: [], shows: [] };
    placesOf.set(message, places);
  }
  for (const length = blocks.length; places.indexed < length; places.indexed++) {
    const block = blocks[places.indexed];
    const found = block.type === 'markdown' ? ANSWER : blockKey(block);
    if (found !== undefined && !places.keys.has(found)) places.keys.set(found, places.indexed);
    if (block.type !== 'activity') continue;
    if (block.tool ? showsUser(block.tool) : block.progress)
      (block.tool ? places.shows : places.comments).push(places.indexed);
  }
  return places;
}

/** Where the first block of `message` with `key` sits, or -1. */
function placeOf(message: Message, key: string): number {
  const blocks = message.blocks;
  const index = indexOf(message).keys.get(key);
  if (index === undefined) return -1;
  const block = blocks[index];
  if ((block.type === 'markdown' ? ANSWER : blockKey(block)) === key) return index;
  // A block became another in its place, which nothing does now: index them all again.
  placesOf.delete(message);
  return placeOf(message, key);
}

/** The first block of `message` with `key`. */
function blockOf(message: Message, key: string): ContentBlock | undefined {
  const index = placeOf(message, key);
  return index < 0 ? undefined : message.blocks[index];
}

/** A message's call by its id, found through the same index rather than by reading every block. */
export function toolOf(message: Message, id: string): ToolActivity | undefined {
  const block = blockOf(message, `tool\n${id}`);
  return block?.type === 'activity' ? block.tool : undefined;
}

/** What a comment of the agent's says, by its id, found the same way. */
export function commentOf(message: Message, id: string): string {
  const block = blockOf(message, `progress\n${id}`);
  return block?.type === 'activity' ? block.text : '';
}

const showing = /^(?:mcp__agent_studio__)?(?:send_files|compare_files|visualize)$/;
/**
 * Whether a call of the reply's own agent shows the user something in the reply: files, a visual,
 * or an image Codex drew.
 */
export const showsUser = (tool: ToolActivity) =>
  !tool.parentId && (showing.test(tool.name) || tool.operation === 'generateImage');

/**
 * Where the comments of a message sit among its blocks, and its calls that show the user
 * something (`showsUser`), in their order and through the same index, so that a reply of thousands
 * of calls reads none of the others.
 */
export function landmarksOf(message: Message): {
  comments: readonly number[];
  shows: readonly number[];
} {
  return indexOf(message);
}

export function mergeActivityBlocks(left: ContentBlock[], right: ContentBlock[]): ContentBlock[] {
  const result = [...left];
  // Where each block sits, so that a reply with thousands of calls merges in one pass.
  const places = new Map<string, number>();
  const place = (block: ContentBlock, index: number) => {
    const key = blockKey(block);
    if (key !== undefined && !places.has(key)) places.set(key, index);
  };
  result.forEach(place);
  const reasoning = mergeReasoningBlocks(
    left.filter((b) => b.type === 'reasoning'),
    right.filter((b) => b.type === 'reasoning'),
  );
  for (const block of reasoning) {
    const index = places.get(blockKey(block)!);
    if (index !== undefined) result[index] = block;
    else place(block, result.push(block) - 1);
  }
  for (const block of right) {
    if (block.type !== 'activity') continue;
    const tool = block.tool;
    const index = places.get(blockKey(block)!);
    if (index === undefined) place(block, result.push(block) - 1);
    else if (tool && tool.revision > ((result[index] as typeof block).tool?.revision ?? -1))
      result[index] = block;
    else if (
      block.progress &&
      block.progress.revision > ((result[index] as typeof block).progress?.revision ?? -1)
    )
      result[index] = block;
  }
  return result;
}

/**
 * Events a reply saves as soon as they arrive: plans, questions, file changes and the like, which
 * a reader must not lose or must see without waiting. Streamed text and tool progress go out with
 * the next sync and reach the disk with the next save.
 */
export function savesAtOnce(event: Pick<RunEvent, 'kind' | 'interim'>): boolean {
  // A message the agent sent the user while its reply goes on.
  if (event.kind === 'progress' && event.interim) return true;
  return [
    'nativeworkflow',
    'plan',
    'proposedplan',
    'visualization',
    'artifact',
    'publishedartifact',
    'sentfiles',
    'screen',
    'filechanges',
    'question',
    'elicitation',
    'steering',
    'compaction',
    'usagelimit',
    'goal',
    'awaits',
  ].includes(event.kind);
}

/** How many calls, comments, notes and reasoning blocks a reply holds: all but its answer. */
const recordedWork = (message: Message) =>
  message.blocks.reduce((count, block) => count + (block.type === 'markdown' ? 0 : 1), 0);

/**
 * Whether two records of a running call differ only in how long it has run: the computer running
 * it reports its elapsed time once a second, and Claude's own heartbeat when it sends one.
 */
function sameButClock(before: ToolActivity, after: ToolActivity): boolean {
  if (before.status !== 'running' || after.status !== 'running') return false;
  // Sub-agent groups and hooks are not timed, and a group's record can be large.
  if (after.category === 'agent' || after.category === 'hook') return false;
  const still = (tool: ToolActivity) => ({
    ...tool,
    revision: 0,
    elapsedMs: 0,
    progress: tool.progress && { ...tool.progress, atElapsedMs: 0 },
  });
  return jsonEqual(still(before), still(after));
}

/**
 * Applies an event of a reply to its message. Returns `'clock'` when the event only moved a
 * running call's elapsed time on, which nobody waits for the way they wait for a call's start or
 * its outcome: the reply is then published without hurry (`marks.quiet`).
 */
export function applyRunEvent(message: Message, event: RunEvent): 'clock' | void {
  if (event.kind === 'backgroundwait') {
    if (message.role !== 'assistant') return;
    if (Number.isSafeInteger(event.wait) && event.wait! > 0) message.backgroundWait = event.wait!;
    else delete message.backgroundWait;
    return;
  }
  if (event.kind === 'awaits') {
    const parsed = awaitsSchema.safeParse(event.awaits);
    if (message.role === 'assistant' && parsed.success)
      message.awaits = latestAwaits(message.awaits, parsed.data);
    return;
  }
  // The reply that sent it takes its place in the conversation when it arrives.
  if (event.kind === 'takeover') return;
  if (event.kind === 'proposedplan') {
    const parsed = proposedPlanSchema.safeParse(event.proposedPlan);
    if (message.role === 'assistant' && parsed.success)
      message.proposedPlans = mergeProposedPlans(message.proposedPlans, [parsed.data]);
    return;
  }
  if (event.kind === 'elicitation') {
    const parsed = elicitationReceiptSchema.safeParse(event.elicitation);
    if (message.role === 'assistant' && parsed.success && parsed.data.runId === message.runId)
      message.elicitations = mergeElicitations(message.elicitations, [parsed.data]);
    return;
  }
  if (event.kind === 'compaction') {
    const parsed = compactionSchema.safeParse(event.compaction);
    if (message.role === 'assistant' && parsed.success) {
      const previous = message.compactions?.find((c) => c.id === parsed.data.id);
      // A marker joins the reply's work where it began: its first arrival records how much the
      // reply held until then, unless its place came with it.
      const marker =
        previous || parsed.data.after != null
          ? parsed.data
          : { ...parsed.data, after: recordedWork(message) };
      message.compactions = mergeCompactions(message.compactions, [marker]);
      if (
        parsed.data.status === 'complete' &&
        parsed.data.revision > (previous?.revision ?? -1) &&
        message.usage &&
        (message.usage.revision ?? 0) <= (parsed.data.usageRevision ?? 0)
      )
        // Replaced, never edited in place: copies of a message share the parts that did not
        // change (src/lib/chat-snapshots.ts).
        message.usage = { ...message.usage, contextInput: null };
    }
    return;
  }
  if (event.kind === 'steering') {
    const parsed = steeringReceiptSchema.safeParse(event.steering);
    if (message.role === 'assistant' && parsed.success && parsed.data.runId === message.runId) {
      const held = message.steering?.length ?? 0;
      message.steering = mergeSteering(message.steering, [parsed.data]);
      const images = z.array(storedImageSchema).safeParse(event.images ?? []).data ?? [];
      const about = aboutSchema.safeParse(event.about).data;
      // A steer divides the reply's work where it arrived: its first arrival records how much
      // the reply held until then. One already held gets no place from what came since.
      if (message.steering.length > held) {
        message.steeringPlaces = mergeSteeringPlaces(message.steeringPlaces, [
          {
            id: parsed.data.id,
            after: recordedWork(message),
            ...(typeof event.at === 'string' && event.at ? { at: event.at } : {}),
            ...(images.length ? { images: images.map((image) => image.id) } : {}),
            ...(about ? { about } : {}),
          },
        ]);
        if (images.length) message.images = mergeImages(message.images, images);
      }
    }
    return;
  }
  if (event.kind === 'usagelimit') {
    const parsed = usageLimitSchema.safeParse(event.usageLimit);
    if (message.role === 'assistant' && parsed.success)
      message.usageLimit = latestUsageLimit(message.usageLimit, parsed.data);
    return;
  }
  if (event.kind === 'goal') {
    const parsed = goalSnapshotSchema.safeParse(event.goal);
    if (message.role === 'assistant' && parsed.success)
      message.goal = latestGoal(message.goal, parsed.data);
    return;
  }
  if (event.kind === 'rerouted') {
    const parsed = reroutedSchema.safeParse(event.rerouted);
    if (message.role === 'assistant' && parsed.success) message.rerouted = parsed.data;
    return;
  }
  if (event.kind === 'timespent') {
    const parsed = timeSpentSchema.safeParse(event.timeSpent);
    if (message.role !== 'assistant' || !parsed.success || parsed.data.runId !== message.runId)
      return;
    message.timeSpent = latestTimeSpent(message.timeSpent, parsed.data);
    // A running reply's reading, which nobody waits for; its last arrives with the reply's end.
    return 'clock';
  }
  if (event.kind === 'memory') {
    const parsed = memoryUseSchema.safeParse(event.memory);
    if (message.role === 'assistant' && parsed.success && parsed.data.runId === message.runId)
      message.memory = latestMemoryUse(message.memory, parsed.data);
    return;
  }
  if (event.kind === 'reasoning') {
    const parsed = reasoningBlockSchema.safeParse({ ...event, type: 'reasoning' });
    if (message.role !== 'assistant' || !parsed.success) return;
    // As `mergeActivityBlocks` merges one block, without copying all of them.
    const index = placeOf(message, blockKey(parsed.data)!);
    if (index < 0) message.blocks.push(parsed.data);
    else {
      const block = message.blocks[index];
      if (block.type === 'reasoning' && parsed.data.revision > block.revision)
        message.blocks[index] = parsed.data;
    }
  } else if (event.kind === 'accountusage') {
    const parsed = accountUsageSchema.safeParse(event.accountUsage);
    if (message.role === 'assistant' && parsed.success && message.runId === parsed.data.runId)
      message.accountUsage = latestAccountUsage(message.accountUsage, parsed.data);
  } else if (event.kind === 'filechanges') {
    const parsed = fileChangesSchema.safeParse(event.fileChanges);
    if (message.role === 'assistant' && parsed.success)
      message.fileChanges = latestFileChanges(message.fileChanges, parsed.data);
  } else if (event.kind === 'question') {
    const parsed = questionRequestSchema.safeParse(event.question);
    if (message.role === 'assistant' && parsed.success)
      message.questions = mergeQuestions(message.questions, [parsed.data]);
  } else if (event.kind === 'visualization') {
    const parsed = visualizationSchema.safeParse(event.visualization);
    if (message.role === 'assistant' && parsed.success)
      message.visualizations = mergeVisualizations(message.visualizations, [parsed.data]);
  } else if (event.kind === 'artifact') {
    const parsed = artifactRecordSchema.safeParse(event.artifact);
    if (message.role === 'assistant' && parsed.success)
      message.artifacts = mergeArtifactRecords(message.artifacts, [parsed.data]);
  } else if (event.kind === 'publishedartifact') {
    const parsed = publishedArtifactSchema.safeParse(event.publishedArtifact);
    if (message.role === 'assistant' && parsed.success)
      message.publishedArtifacts = mergePublishedArtifacts(message.publishedArtifacts, [
        parsed.data,
      ]);
  } else if (event.kind === 'sentfiles') {
    const parsed = sentFilesSchema.safeParse(event.sentFiles);
    // Files belong to the reply's own run on the computer that kept them.
    if (message.role === 'assistant' && parsed.success && message.runId === parsed.data.runId)
      placeSentFiles(message, parsed.data);
  } else if (event.kind === 'screen') {
    const parsed = screenCardSchema.safeParse(event.screen);
    if (message.role === 'assistant' && parsed.success)
      message.screens = mergeScreenCards(message.screens, [parsed.data]);
  } else if (event.kind === 'nativeworkflow') {
    const parsed = nativeWorkflowsSchema.safeParse(event.nativeWorkflows);
    if (parsed.success && parsed.data.revision > (message.nativeWorkflows?.revision ?? -1))
      message.nativeWorkflows = parsed.data;
  } else if (event.kind === 'plan') {
    const parsed = planSchema.safeParse(event.plan);
    if (parsed.success && parsed.data.revision > (message.plan?.revision ?? -1))
      message.plan = parsed.data;
  } else if (event.kind === 'workflow') {
    const parsed = workflowProgressSchema.safeParse(event.workflow);
    if (parsed.success && parsed.data.revision > (message.workflow?.revision ?? -1))
      message.workflow = parsed.data;
  } else if (event.kind === 'tool') {
    const parsed = toolActivitySchema.safeParse(event.tool);
    if (!parsed.success) return;
    const tool = parsed.data;
    const block = blockOf(message, `tool\n${tool.id}`);
    const rest =
      message.role === 'assistant' && message.status === 'running' ? restOf(tool) : undefined;
    if (rest) message.resting = latestResting(rest, message.resting);
    // The images its user showed a sub-agent are the reply's, as those of a steer are: whatever
    // keeps, sends on or exports a chat's images looks there.
    const shown = tool.agents.flatMap((agent) => agent.told ?? []).flatMap((it) => it.images ?? []);
    const held = new Set(message.images?.map((image) => image.id));
    if (shown.some((image) => !held.has(image.id)))
      message.images = mergeImages(message.images, shown);
    if (block?.type === 'activity') {
      if (tool.revision > (block.tool?.revision ?? -1)) {
        const clock = !!block.tool && sameButClock(block.tool, tool);
        block.tool = tool;
        block.text = tool.name;
        if (clock) return 'clock';
      }
    } else {
      message.blocks.push({
        type: 'activity',
        text: tool.name,
        tool,
        order: message.blocks.length,
      });
    }
  } else if (event.kind === 'progress') {
    if (
      typeof event.id !== 'string' ||
      !Number.isInteger(event.revision) ||
      event.revision! < 0 ||
      typeof event.text !== 'string'
    )
      return;
    if (message.role === 'assistant' && typeof event.interim === 'string')
      message.interim = mergeInterim(message.interim, [
        { id: event.id, ...(event.interim ? { at: event.interim } : {}) },
      ]);
    const block = blockOf(message, `progress\n${event.id}`);
    const progress = { id: event.id, revision: event.revision! };
    if (block?.type === 'activity') {
      if (progress.revision > (block.progress?.revision ?? -1)) {
        block.text = event.text;
        block.progress = progress;
      }
    } else {
      message.blocks.push({
        type: 'activity',
        text: event.text,
        progress,
        order: message.blocks.length,
      });
    }
  } else if (event.kind === 'text') {
    // The reply's answer, which each event replaces. An empty one starts it again: Claude went
    // on in another turn, so the text the turn before ended with shows as the comment the
    // reply's work holds it as. Only text makes an answer, so an emptied one is always a later
    // state of the reply than the answer it held (`laterReply`).
    const text = event.text ?? '';
    const block = blockOf(message, ANSWER);
    if (block) block.text = text;
    else if (text) message.blocks.push({ type: 'markdown', text });
  } else if (event.kind === 'activity') {
    if (placeOf(message, `note\n${event.text ?? ''}`) < 0)
      message.blocks.push({
        type: 'activity',
        text: event.text ?? '',
        order: message.blocks.length,
      });
  } else if (event.kind === 'usage') {
    if (message.usage?.revision != null && (event.revision ?? -1) <= message.usage.revision) return;
    const { kind: _kind, text: _text, tool: _tool, id: _id, revision: _revision, ...usage } = event;
    message.usage = { ...usage, ...(event.revision != null ? { revision: event.revision } : {}) };
  } else if (event.kind === 'error') message.error = event.text;
}

// Keep provider-reported state intact on disk. A stopped/disconnected reply must not
// present its last running snapshot as still executing, or invent a successful result.
export function visibleActivityStatus(
  status: ToolActivity['status'],
  replyStatus: Message['status'],
) {
  return status === 'running' && replyStatus !== 'running'
    ? replyStatus === 'cancelled'
      ? 'cancelled'
      : 'unknown'
    : status;
}

/**
 * The timeline status of a call or sub-agent. Work the CLI moved to the background returned
 * to the model, so it never reads as running there: the Background work toggle below its reply
 * shows it instead. A completed reply leaves it running; after a stop or failure its
 * outcome is unknown.
 */
export function activityDisplayStatus(
  item: { status: ToolActivity['status']; background?: boolean },
  replyStatus: Message['status'],
) {
  if (!item.background || item.status !== 'running')
    return visibleActivityStatus(item.status, replyStatus);
  return replyStatus === 'running' ? 'background' : replyStatus === 'complete' ? 'left' : 'unknown';
}
export type ActivityDisplayStatus = ReturnType<typeof activityDisplayStatus>;

/** A sub-agent group runs only while one of its agents runs outside the background. */
/** Whether a call of a running reply waits for the calls before it in its message to end. */
export function toolWaits(tool: ToolActivity, replyStatus: Message['status']) {
  return tool.waiting === true && toolDisplayStatus(tool, replyStatus) === 'running';
}

export function toolDisplayStatus(tool: ToolActivity, replyStatus: Message['status']) {
  const background =
    tool.agents.length > 0 && tool.agents.every((a) => a.status !== 'running' || a.background);
  return activityDisplayStatus(
    { status: tool.status, background: tool.background || background },
    replyStatus,
  );
}

// A relay job sends every event it keeps with each update, every 0.7 seconds, to every device
// following the reply, so it keeps a window of the newest of the events that grow with a reply
// (calls, progress, notes, reasoning and visuals): every event still reaches those devices with
// the conversation the computer running the reply saves and syncs, and nothing a reply records is
// limited by this window. Besides reasoning, a job keeps this many of those events.
const jobEvents = 336;
// Of those, this many calls, progress comments and notes.
const jobCalls = 160;
const jobProgress = 64;
const jobNotes = 30;
const jobReasoning = 64;
// Visuals can be large, so the window keeps this many.
const jobVisuals = 12;

/**
 * A reply records every call, but a remote run's job keeps only the newest in its window. Once
 * it holds as many as that, a new call moves out the oldest finished ones, 64 at a time,
 * so that the device following the job applies its shifted events again only now and then. That
 * device has usually applied them already; otherwise they arrive with the conversation that the
 * computer running the reply saves and syncs, which records every event.
 */
function makeRoomForCall(events: RunEvent[]) {
  if (
    events.filter((e) => e.kind === 'tool').length < jobCalls &&
    events.filter((e) => e.kind !== 'reasoning').length < jobEvents
  )
    return;
  let room = 64;
  let kept = 0;
  for (const event of events)
    if (room > 0 && event.kind === 'tool' && event.tool?.status !== 'running') room--;
    else events[kept++] = event;
  events.length = kept;
}

function retainQuestionDraft(events: RunEvent[], event: RunEvent) {
  const at = (id: string) =>
    events.findIndex((e) => e.kind === 'questiondraft' && e.questionDraft?.id === id);
  const drafts = events.flatMap((e) =>
    e.kind === 'questiondraft' && e.questionDraft ? [e.questionDraft] : [],
  );
  const id = event.kind === 'question' ? event.draft : event.questionDraft?.id;
  const draft = applyQuestionDraft(drafts, event)?.find((d) => d.id === id);
  if (!draft) return;
  const next: RunEvent = { kind: 'questiondraft', questionDraft: draft };
  const index = at(draft.id);
  if (index >= 0) events[index] = next;
  // A question whose draft the job never kept has nothing to close in it. Drafts reach other
  // devices only through the job, so it keeps every one.
  else if (!draft.closed) events.push(next);
}

export function retainRunEvent(events: RunEvent[], event: RunEvent) {
  if (event.kind === 'questiondraft') {
    retainQuestionDraft(events, event);
    return;
  }
  if (event.kind === 'proposedplan') {
    const parsed = proposedPlanSchema.safeParse(event.proposedPlan);
    if (!parsed.success) return;
    const index = events.findIndex(
      (e) => e.kind === 'proposedplan' && e.proposedPlan?.id === parsed.data.id,
    );
    if (index >= 0) {
      const previous = events[index].proposedPlan!;
      if (!previous.complete && parsed.data.revision > previous.revision)
        events[index] = { kind: 'proposedplan', proposedPlan: parsed.data };
    } else events.push({ kind: 'proposedplan', proposedPlan: parsed.data });
    return;
  }
  if (event.kind === 'skillschanged') {
    const previous = events.findIndex((e) => e.kind === 'skillschanged');
    const revision = previous < 0 ? 1 : (events[previous].revision ?? 0) + 1;
    if (previous < 0) events.push({ kind: 'skillschanged', revision });
    else events[previous] = { kind: 'skillschanged', revision };
    return;
  }
  if (event.kind === 'elicitation') {
    const parsed = elicitationReceiptSchema.safeParse(event.elicitation);
    if (!parsed.success) return;
    const index = events.findIndex(
      (e) => e.kind === 'elicitation' && e.elicitation?.id === parsed.data.id,
    );
    const next: RunEvent = { kind: 'elicitation', elicitation: parsed.data };
    if (index < 0) events.push(next);
    else if (
      index >= 0 &&
      events[index].elicitation?.status === 'pending' &&
      (events[index].elicitation?.revision ?? 0) < parsed.data.revision
    )
      events[index] = next;
    return;
  }
  if (event.kind === 'compaction') {
    const parsed = compactionSchema.safeParse(event.compaction);
    if (!parsed.success) return;
    const index = events.findIndex(
      (e) => e.kind === 'compaction' && e.compaction?.id === parsed.data.id,
    );
    if (index >= 0) {
      if (parsed.data.revision > (events[index].compaction?.revision ?? -1))
        events[index] = { kind: 'compaction', compaction: parsed.data };
    } else events.push({ kind: 'compaction', compaction: parsed.data });
    return;
  }
  if (event.kind === 'steering') {
    const parsed = steeringReceiptSchema.safeParse(event.steering);
    if (
      parsed.success &&
      !events.some((e) => e.kind === 'steering' && e.steering?.id === parsed.data.id)
    )
      events.push({
        kind: 'steering',
        steering: parsed.data,
        ...(typeof event.at === 'string' && event.at ? { at: event.at } : {}),
        ...(event.images?.length ? { images: event.images } : {}),
        ...(event.about ? { about: event.about } : {}),
      });
    return;
  }
  if (event.kind === 'reasoning') {
    const parsed = reasoningBlockSchema.safeParse({ ...event, type: 'reasoning' });
    if (!parsed.success) return;
    const { type: _type, ...data } = parsed.data;
    const next: RunEvent = { kind: 'reasoning', ...data };
    const index = events.findIndex((e) => e.kind === 'reasoning' && e.id === next.id);
    if (index >= 0) {
      if (next.revision! > (events[index].revision ?? -1)) events[index] = next;
    } else if (events.filter((e) => e.kind === 'reasoning').length < jobReasoning)
      events.push(next);
    return;
  }
  if (event.kind === 'usage') {
    const previous = events.find((e) => e.kind === 'usage');
    if (previous?.revision != null && (event.revision ?? -1) <= previous.revision) return;
  }
  if (event.kind === 'timespent') {
    const parsed = timeSpentSchema.safeParse(event.timeSpent);
    if (!parsed.success) return;
    const index = events.findIndex((e) => e.kind === 'timespent');
    if (index < 0) events.push({ kind: 'timespent', timeSpent: parsed.data });
    else
      events[index] = {
        kind: 'timespent',
        timeSpent: latestTimeSpent(events[index].timeSpent, parsed.data),
      };
    return;
  }
  if (event.kind === 'memory') {
    const parsed = memoryUseSchema.safeParse(event.memory);
    if (!parsed.success) return;
    const index = events.findIndex((e) => e.kind === 'memory');
    if (index < 0) events.push({ kind: 'memory', memory: parsed.data });
    else
      events[index] = {
        kind: 'memory',
        memory: latestMemoryUse(events[index].memory, parsed.data),
      };
    return;
  }
  if (event.kind === 'accountusage') {
    const parsed = accountUsageSchema.safeParse(event.accountUsage);
    if (!parsed.success) return;
    const index = events.findIndex((e) => e.kind === 'accountusage');
    if (index < 0) events.push({ kind: 'accountusage', accountUsage: parsed.data });
    else
      events[index] = {
        kind: 'accountusage',
        accountUsage: latestAccountUsage(events[index].accountUsage, parsed.data),
      };
    return;
  }
  if (event.kind === 'filechanges') {
    const parsed = fileChangesSchema.safeParse(event.fileChanges);
    if (!parsed.success) return;
    const index = events.findIndex((e) => e.kind === 'filechanges');
    if (index < 0) events.push({ kind: 'filechanges', fileChanges: parsed.data });
    else if (parsed.data.revision > (events[index].fileChanges?.revision ?? -1))
      events[index] = { kind: 'filechanges', fileChanges: parsed.data };
    return;
  }
  if (event.kind === 'question') {
    const parsed = questionRequestSchema.safeParse(event.question);
    if (!parsed.success) return;
    if (event.draft) retainQuestionDraft(events, event);
    const index = events.findIndex(
      (e) => e.kind === 'question' && e.question?.id === parsed.data.id,
    );
    if (index >= 0) {
      if (parsed.data.revision > (events[index].question?.revision ?? -1)) events[index] = event;
    } else events.push(event);
    return;
  }
  if (event.kind === 'visualization') {
    const parsed = visualizationSchema.safeParse(event.visualization);
    if (!parsed.success) return;
    const index = events.findIndex(
      (e) => e.kind === 'visualization' && e.visualization?.id === parsed.data.id,
    );
    if (index >= 0) {
      if (parsed.data.revision > (events[index].visualization?.revision ?? -1))
        events[index] = event;
    } else if (events.filter((e) => e.kind === 'visualization').length < jobVisuals)
      events.push(event);
    return;
  }
  // Each artifact the reply showed, at its latest revision.
  if (event.kind === 'artifact') {
    const parsed = artifactRecordSchema.safeParse(event.artifact);
    if (!parsed.success) return;
    const index = events.findIndex(
      (e) => e.kind === 'artifact' && e.artifact?.id === parsed.data.id,
    );
    if (index >= 0) {
      if (parsed.data.revision > (events[index].artifact?.revision ?? -1)) events[index] = event;
    } else events.push(event);
    return;
  }
  if (event.kind === 'screen') {
    const parsed = screenCardSchema.safeParse(event.screen);
    if (!parsed.success) return;
    const index = events.findIndex((e) => e.kind === 'screen' && e.screen?.id === parsed.data.id);
    if (index >= 0) {
      if (parsed.data.revision > (events[index].screen?.revision ?? -1)) events[index] = event;
    } else events.push(event);
    return;
  }
  // Each claude.ai artifact the reply published or opened, at its latest revision.
  if (event.kind === 'publishedartifact') {
    const parsed = publishedArtifactSchema.safeParse(event.publishedArtifact);
    if (!parsed.success) return;
    const index = events.findIndex(
      (e) => e.kind === 'publishedartifact' && e.publishedArtifact?.id === parsed.data.id,
    );
    if (index >= 0) {
      if (parsed.data.revision > (events[index].publishedArtifact?.revision ?? -1))
        events[index] = event;
    } else events.push(event);
    return;
  }
  if (event.kind === 'sentfiles') {
    const parsed = sentFilesSchema.safeParse(event.sentFiles);
    if (!parsed.success) return;
    const index = events.findIndex((e) => e.kind === 'sentfiles' && e.sentFiles?.id === parsed.data.id);
    if (index >= 0) {
      if (parsed.data.revision > (events[index].sentFiles?.revision ?? -1)) events[index] = event;
    } else events.push(event);
    return;
  }
  const index =
    event.kind === 'tool'
      ? events.findIndex((e) => e.kind === 'tool' && e.tool?.id === event.tool?.id)
      : event.kind === 'progress'
        ? events.findIndex((e) => e.kind === 'progress' && e.id === event.id)
        : event.kind === 'activity'
          ? events.findIndex((e) => e.kind === 'activity' && e.text === event.text)
          : events.findIndex((e) => e.kind === event.kind);
  if (index >= 0) {
    if (
      event.kind === 'nativeworkflow'
        ? (event.nativeWorkflows?.revision ?? -1) > (events[index].nativeWorkflows?.revision ?? -1)
        : event.kind === 'awaits'
          ? (event.awaits?.revision ?? -1) > (events[index].awaits?.revision ?? -1)
          : event.kind === 'plan'
            ? (event.plan?.revision ?? -1) > (events[index].plan?.revision ?? -1)
            : event.kind === 'workflow'
              ? (event.workflow?.revision ?? -1) > (events[index].workflow?.revision ?? -1)
              : event.kind === 'progress'
                ? (event.revision ?? -1) > (events[index].revision ?? -1)
                : event.kind !== 'tool' ||
                  (event.tool?.revision ?? -1) > (events[index].tool?.revision ?? -1)
    )
      events[index] = event;
    return;
  }
  if (event.kind === 'tool') makeRoomForCall(events);
  // What the agent sent the user: a job keeps every such message, as it keeps every question.
  if (event.kind === 'progress' && event.interim) events.push(event);
  else if (
    events.filter((e) => e.kind !== 'reasoning').length < jobEvents &&
    (event.kind !== 'tool' || events.filter((e) => e.kind === 'tool').length < jobCalls) &&
    (event.kind !== 'progress' ||
      events.filter((e) => e.kind === 'progress').length < jobProgress) &&
    (event.kind !== 'activity' || events.filter((e) => e.kind === 'activity').length < jobNotes)
  )
    events.push(event);
}

export function activityCounts(tools: ToolActivity[]) {
  const unique = [...new Map(tools.map((t) => [t.id, t])).values()];
  const calls = unique.filter((t) => t.category !== 'agent' && t.id !== 'activity-limit');
  return {
    calls: calls.length,
    searches: calls.filter((t) => t.category === 'search' && t.name !== 'Open web page').length,
    agents: new Set(unique.flatMap((t) => t.agents.map((a) => a.agentId ?? a.id))).size,
    runs: calls.filter((t) => t.commandRun || t.name === 'Run command' || t.name === 'Bash').length,
    limited: unique.some((t) => t.id === 'activity-limit'),
  };
}
