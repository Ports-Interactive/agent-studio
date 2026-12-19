import { z } from 'zod';
import { toolActivitySchema, type ToolActivity } from './activity';
import type { Message } from './domain';
import { nativeWorkflowsSchema } from './workflows';

export type BackgroundRun = {
  id: string;
  kind: 'command' | 'monitor';
  label: string;
  elapsedMs?: number;
  /** When the host measured elapsedMs, so the time keeps advancing between its lists. */
  since?: number;
};

/**
 * Work the CLI moved to the background that still runs, in launch order: shell commands and
 * Monitor watches whose launch returned to the model while they kept going. Sub-agents launched
 * in the background are listed with the reply's other sub-agents instead. Only reported
 * descriptions label them; commands themselves stay private.
 */
export function runningBackgroundWork(tools: ToolActivity[]): BackgroundRun[] {
  const runs: BackgroundRun[] = [];
  for (const tool of tools) if (stillRuns(tool)) runs.push(backgroundRun(tool));
  return runs;
}

const stillRuns = (tool: ToolActivity) => !!tool.background && tool.status === 'running';

function backgroundRun(tool: ToolActivity): BackgroundRun {
  const monitor = tool.operation === 'monitor';
  return {
    id: tool.id,
    kind: monitor ? 'monitor' : 'command',
    label: tool.detail || (monitor ? 'Monitor' : 'Background command'),
    elapsedMs: tool.elapsedMs,
  };
}

const replyCalls = (message: Message) =>
  message.blocks.flatMap((b) => (b.type === 'activity' && b.tool ? [b.tool] : []));

/** Background work of a reply while it runs, from its reported calls. */
export function replyBackgroundWork(message?: Message): BackgroundRun[] {
  if (message?.status !== 'running') return [];
  return runningBackgroundWork(replyCalls(message));
}

const identity = z.string().min(1);
const hostRunSchema = z.object({
  id: identity,
  runId: identity,
  kind: z.enum(['command', 'monitor']),
  label: z.string(),
  elapsedMs: z.number().int().min(0).max(31_536_000_000),
});
// What the turns a chat's CLI began by itself since its last reply did, which no reply records
// (`OwnTurns` in src-tauri/core/src/background_work.rs).
const ownTurnsSchema = z.object({
  running: z.boolean(),
  requested: z.string().optional(),
  ttl: z.number().int().positive().optional(),
  compacted: z.boolean().optional(),
});
// The executing computer lists work its chat processes still run, including after the
// reply that started it, and reports each later outcome for that saved reply. A reply that
// handed its process to the next message also receives its sub-agents' and workflows' progress.
export const backgroundWorkEventSchema = z.discriminatedUnion('kind', [
  z.object({
    kind: z.literal('snapshot'),
    conversationId: identity,
    runs: z.array(hostRunSchema),
    // Whether the chat goes on by itself once its reply ended: a Monitor runs, or the CLI is in a
    // turn it began for what one reported (src/lib/monitored-chats.ts).
    monitored: z.boolean().optional(),
    own: ownTurnsSchema.optional(),
  }),
  z.object({
    kind: z.literal('tool'),
    conversationId: identity,
    runId: identity,
    tool: toolActivitySchema,
  }),
  z.object({
    kind: z.literal('workflow'),
    conversationId: identity,
    runId: identity,
    nativeWorkflows: nativeWorkflowsSchema,
  }),
]);
export type BackgroundWorkEvent = z.infer<typeof backgroundWorkEventSchema>;
export type HostBackgroundWork = {
  runs: z.infer<typeof hostRunSchema>[];
  at: number;
  monitored?: boolean;
};

/** What the host's list says of a chat, or nothing once it runs nothing more for it. */
export function heardBackgroundWork(
  event: Extract<BackgroundWorkEvent, { kind: 'snapshot' }>,
  at = Date.now(),
): HostBackgroundWork | undefined {
  const monitored = event.monitored || event.runs.some((run) => run.kind === 'monitor');
  return event.runs.length || monitored ? { runs: event.runs, at, monitored } : undefined;
}

/**
 * The turns a chat's CLI began by itself since its last reply, for a Monitor's event or a
 * background command's end: each of their requests read and refreshed the prompt cache the reply
 * left, as a reply's request does, and no reply records it (src/lib/idle-compact.ts).
 */
export type OwnTurns = {
  /** One runs now: the CLI is at work by itself. */
  running: boolean;
  /** When the latest of their requests began, in milliseconds. */
  requestedAt?: number;
  /** The lifetime the latest of them that wrote to the cache gave it, in seconds. */
  ttl?: number;
  /** One compacted the conversation, which replaced what the reply left cached. */
  compacted?: boolean;
};

/** What the host's list says of the turns the chat's CLI began by itself, once one began. */
export function heardOwnTurns(
  event: Extract<BackgroundWorkEvent, { kind: 'snapshot' }>,
): OwnTurns | undefined {
  const own = event.own;
  if (!own) return undefined;
  const requestedAt = Date.parse(own.requested ?? '');
  return {
    running: own.running,
    ...(Number.isFinite(requestedAt) ? { requestedAt } : {}),
    ...(own.ttl ? { ttl: own.ttl } : {}),
    ...(own.compacted ? { compacted: true } : {}),
  };
}

const none: BackgroundRun[] = [];

/**
 * Where a reply stands among its chat's replies: in a take-over (`carriedSubagents` in
 * src/lib/subagents.ts), and whether it is the latest.
 */
export type BackgroundTakeOver = {
  /** The replies this running reply took over, nearest first. */
  earlier?: readonly Message[];
  /** A later running reply took this one over. */
  carried?: boolean;
  /**
   * Whether it is its chat's latest reply (`latestReply`), which lists everything the host
   * still runs for the chat after its own work: what earlier replies left running, and what
   * turns the CLI began by itself started, which no reply records. Its earlier replies list
   * none of it, so the work shows where the chat ends. Left out, a reply lists what the host
   * runs for it alone.
   */
  latest?: boolean;
};

/**
 * Background work a reply started: its own calls while it runs, then what the host still
 * runs for it, including after the reply ended. A running reply that took over a reply waiting
 * for background work goes on waiting for what that reply and the replies it took over still
 * run, listed after its own, and those replies list none of it meanwhile, so the work shows
 * with the reply that waits for it. In a chat, the latest reply lists all the host still runs.
 */
export function messageBackgroundWork(
  message: Message,
  host?: HostBackgroundWork,
  takeOver: BackgroundTakeOver = {},
  now = Date.now(),
): BackgroundRun[] {
  if (message.role !== 'assistant' || takeOver.carried) return none;
  const own = replyBackgroundWork(message);
  const listed = new Set(own.map((run) => run.id));
  const later =
    takeOver.latest === false
      ? []
      : hostRuns(host, (runId) => !!message.runId && runId === message.runId, listed);
  if (takeOver.latest) later.push(...hostRuns(host, () => true, listed));
  const carried = (takeOver.earlier ?? []).flatMap((earlier) =>
    carriedRuns(earlier, host, listed, now),
  );
  if (!own.length && !later.length && !carried.length) return none;
  return [...own, ...later, ...carried];
}

/** The id of a chat's latest reply, which lists the background work the chat still runs. */
export function latestReply(messages: readonly Message[]): string | undefined {
  for (let index = messages.length - 1; index >= 0; index--)
    if (messages[index].role === 'assistant') return messages[index].id;
  return undefined;
}

// What the host still runs for the replies `belongs` names, with the time it measured, apart
// from what is listed.
function hostRuns(
  host: HostBackgroundWork | undefined,
  belongs: (runId: string) => boolean,
  listed: Set<string>,
): BackgroundRun[] {
  const runs: BackgroundRun[] = [];
  if (!host) return runs;
  for (const run of host.runs) {
    if (!belongs(run.runId) || listed.has(run.id)) continue;
    listed.add(run.id);
    runs.push({
      id: run.id,
      kind: run.kind,
      label: run.label,
      elapsedMs: run.elapsedMs,
      since: host.at,
    });
  }
  return runs;
}

// What a reply that was taken over still runs: what the host lists for it, then what its calls
// still show running. No reply reports their time any more, so each counts from when it began.
function carriedRuns(
  earlier: Message,
  host: HostBackgroundWork | undefined,
  listed: Set<string>,
  now: number,
): BackgroundRun[] {
  const runs = hostRuns(host, (runId) => !!earlier.runId && runId === earlier.runId, listed);
  const began = Date.parse(earlier.createdAt);
  for (const tool of replyCalls(earlier)) {
    if (!stillRuns(tool) || listed.has(tool.id)) continue;
    listed.add(tool.id);
    const start = tool.startMs != null && Number.isFinite(began) ? began + tool.startMs : null;
    runs.push({
      ...backgroundRun(tool),
      elapsedMs: start == null ? undefined : Math.max(0, now - start),
      ...(start == null ? {} : { since: now }),
    });
  }
  return runs;
}
