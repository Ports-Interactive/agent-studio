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
// The executing computer lists work its chat processes still run, including after the
// reply that started it, and reports each later outcome for that saved reply. A reply that
// handed its process to the next message also receives its sub-agents' and workflows' progress.
export const backgroundWorkEventSchema = z.discriminatedUnion('kind', [
  z.object({
    kind: z.literal('snapshot'),
    conversationId: identity,
    runs: z.array(hostRunSchema),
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
export type HostBackgroundWork = { runs: z.infer<typeof hostRunSchema>[]; at: number };

const none: BackgroundRun[] = [];

/** Where a reply stands in a take-over (`carriedSubagents` in src/lib/subagents.ts). */
export type BackgroundTakeOver = {
  /** The replies this running reply took over, nearest first. */
  earlier?: readonly Message[];
  /** A later running reply took this one over. */
  carried?: boolean;
};

/**
 * Background work a reply started: its own calls while it runs, then what the host still
 * runs for it, including after the reply ended. A running reply that took over a reply waiting
 * for background work goes on waiting for what that reply and the replies it took over still
 * run, listed after its own, and those replies list none of it meanwhile, so the work shows
 * with the reply that waits for it.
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
  const later = hostRuns(host, message.runId, listed);
  const carried = (takeOver.earlier ?? []).flatMap((earlier) =>
    carriedRuns(earlier, host, listed, now),
  );
  if (!own.length && !later.length && !carried.length) return none;
  return [...own, ...later, ...carried];
}

// What the host still runs for a reply, with the time it measured, apart from what is listed.
function hostRuns(
  host: HostBackgroundWork | undefined,
  runId: string | undefined,
  listed: Set<string>,
): BackgroundRun[] {
  const runs: BackgroundRun[] = [];
  if (!host || !runId) return runs;
  for (const run of host.runs) {
    if (run.runId !== runId || listed.has(run.id)) continue;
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
  const runs = hostRuns(host, earlier.runId, listed);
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
