import { z } from 'zod';
import { providerIds, type ProviderId } from './domain';
import { jsonEqual } from './json-equal';
import { staticRun, type WorkflowHost } from './workflow-engine';
import { arrangeSteps } from './workflow-layout';
import {
  configSchemas,
  freshNodeId,
  graphIssues,
  hoursSchema,
  isNodeType,
  keyFrom,
  nodeConfig,
  nodeIdSchema,
  nodeKeySchema,
  nodeSchema,
  readDefinition,
  readRun,
  restartSchedules,
  runActive,
  triggerOf,
  webhookSecret,
  type Actor,
  type GraphIssue,
  type WorkflowDefinition,
  type WorkflowEdge,
  type WorkflowEvent,
  type WorkflowGraph,
  type WorkflowNode,
  type WorkflowRun,
  type WorkflowSummary,
} from './workflow-model';
import { newMission } from './workflow-mission';
import type { PutResult } from './workflow-store';

/**
 * The workflow tools every saved Claude and Codex chat gets (docs/WORKFLOWS.md), answered by the
 * window of the computer running the chat: definitions to list, read and save, runs to start
 * and follow, and dynamic workflows to start.
 */
export interface StoreAccess {
  summaries(): WorkflowSummary[];
  read(
    id: string,
    events?: number,
  ): Promise<
    { body: unknown; revision: number; kind: string; events: WorkflowEvent[] } | undefined
  >;
  put(
    id: string,
    kind: 'definition' | 'run',
    expected: number | null,
    body: unknown,
  ): Promise<PutResult>;
  /**
   * Sends a run a pause, resume or stop, as its buttons do: the run as its driver left it once it
   * took the command, or nothing while none has yet.
   */
  command(id: string, kind: RunControl): Promise<WorkflowRun | undefined>;
}

export const generalTools = [
  'workflow_list',
  'workflow_read',
  'workflow_save',
  'workflow_run',
  'workflow_status',
  'workflow_control',
  'dynamic_start',
] as const;
export type GeneralTool = (typeof generalTools)[number];
const controls = ['pause', 'resume', 'stop'] as const;
export type RunControl = (typeof controls)[number];

const nodeInput = z
  .object({
    id: z.string().optional(),
    key: z.string().optional(),
    type: z.string().min(1),
    title: z.string().optional(),
    config: z.record(z.string(), z.unknown()).optional(),
    position: z.object({ x: z.number(), y: z.number() }).optional(),
    onError: z.enum(['stop', 'continue']).optional(),
    retries: z.number().int().nonnegative().optional(),
    retryDelay: z.number().nonnegative().optional(),
    notes: z.string().optional(),
  })
  .loose();
const edgeInput = z
  .object({
    id: z.string().optional(),
    source: z.string().min(1),
    sourcePort: z.string().optional(),
    target: z.string().min(1),
  })
  .loose();
/** What each tool takes, which the app reads its calls by too (src/lib/workflow-schema.test.ts). */
export const inputs = {
  workflow_list: z.object({}).loose(),
  workflow_read: z.object({ id: z.string() }).strict(),
  workflow_save: z
    .object({
      id: z.string().optional(),
      revision: z.number().int().nonnegative().optional(),
      name: z.string().trim().min(1),
      description: z.string().optional(),
      nodes: z.array(nodeInput),
      edges: z.array(edgeInput),
      // False pauses its triggers, true starts them again; left out, it stays as it was.
      automatic: z.boolean().optional(),
    })
    .strict(),
  workflow_run: z
    .object({
      id: z.string(),
      inputs: z.record(z.string(), z.string()).optional(),
      trigger: z.string().optional(),
      computer: z.string().optional(),
    })
    .strict(),
  workflow_status: z.object({ id: z.string(), wait: z.boolean().optional() }).strict(),
  workflow_control: z.object({ id: z.string(), action: z.enum(controls) }).strict(),
  dynamic_start: z
    .object({
      goal: z.string().trim().min(1),
      title: z.string().optional(),
      folder: z.object({ computer: z.string().optional(), path: z.string() }).strict().optional(),
      orchestrator: z
        .object({
          provider: z.enum(providerIds).optional(),
          account: z.string().optional(),
          model: z.string().optional(),
          reasoning: z.string().optional(),
        })
        .strict()
        .optional(),
    })
    .strict(),
};

/**
 * A graph an agent or the editor wrote, made whole: ids and keys where missing, connections by
 * key or id, step settings with defaults, and positions laid out for steps without one.
 */
export function normalizeGraph(
  nodes: z.infer<typeof nodeInput>[],
  edges: z.infer<typeof edgeInput>[],
): { graph: WorkflowGraph; issues: GraphIssue[] } {
  const issues: GraphIssue[] = [];
  const keys = new Set<string>();
  const ids = new Set<string>();
  const result: WorkflowNode[] = [];
  for (const input of nodes) {
    const id =
      input.id && nodeIdSchema.safeParse(input.id).success && !ids.has(input.id)
        ? input.id
        : freshNodeId();
    ids.add(id);
    const key =
      input.key && nodeKeySchema.safeParse(input.key).success && !keys.has(input.key)
        ? input.key
        : keyFrom(input.key || input.title || input.id || input.type, keys);
    keys.add(key);
    let config = input.config ?? {};
    if (isNodeType(input.type)) {
      const read = configSchemas[input.type].safeParse(config);
      if (read.success) config = read.data as Record<string, unknown>;
      else
        issues.push({
          nodeId: id,
          message: `${input.title || key}: ${read.error.issues.map((i) => `${i.path.join('.') || 'config'} ${i.message}`).join('; ')}`,
          blocking: true,
        });
    }
    result.push(
      nodeSchema.parse({
        id,
        key,
        type: input.type,
        title: input.title ?? '',
        config,
        ...(input.position ? { position: input.position } : {}),
        ...(input.onError ? { onError: input.onError } : {}),
        ...(input.retries !== undefined ? { retries: input.retries } : {}),
        ...(input.retryDelay !== undefined ? { retryDelay: input.retryDelay } : {}),
        ...(input.notes ? { notes: input.notes } : {}),
      }),
    );
  }
  // Connections may name steps by key or id, as given or as made.
  const byName = new Map<string, string>();
  nodes.forEach((input, i) => {
    if (input.id) byName.set(input.id, result[i].id);
    if (input.key) byName.set(input.key, result[i].id);
    byName.set(result[i].id, result[i].id);
    byName.set(result[i].key, result[i].id);
  });
  const resultEdges: WorkflowEdge[] = [];
  const edgeIds = new Set<string>();
  for (const input of edges) {
    const source = byName.get(input.source);
    const target = byName.get(input.target);
    if (!source || !target) {
      issues.push({
        message: `A connection names a missing step: ${input.source} to ${input.target}.`,
        blocking: true,
      });
      continue;
    }
    const id =
      input.id && !edgeIds.has(input.id) ? input.id : `e${crypto.randomUUID().slice(0, 8)}`;
    edgeIds.add(id);
    resultEdges.push({ id, source, target, sourcePort: input.sourcePort || 'out' });
  }
  if (nodes.some((n) => !n.position)) {
    const positions = arrangeSteps(result, resultEdges);
    for (const node of result) node.position = positions.get(node.id) ?? node.position;
  }
  const graph = { nodes: result, edges: resultEdges };
  return { graph, issues: [...issues, ...graphIssues(graph)] };
}

function findComputer(host: WorkflowHost, text?: string) {
  if (!text) return undefined;
  const wanted = text.trim().toLowerCase();
  const computers = host.computers();
  return (
    computers.find((c) => c.environmentId === text || c.computerId === text) ??
    computers.find((c) => c.name.toLowerCase() === wanted)
  );
}

/**
 * The run a workflow_status call waits for: with `wait`, the call answers only once its run has
 * ended (`WorkflowClient` holds it until then), so that a reply that needs a run's result goes on
 * when it ends instead of ending its turn to wait, which nothing would have woken it from.
 */
export function statusWait(raw: unknown): string | undefined {
  const parsed = inputs.workflow_status.safeParse(raw ?? {});
  return parsed.success && parsed.data.wait ? parsed.data.id : undefined;
}

/** What a run started by a tool says of how to wait for it. */
const waitHint =
  'Nothing tells you when it ends: to continue with its result, call workflow_status with this id and wait: true once nothing else is left to do.';

/** Answers a general workflow tool for the chat `conversationId`. */
export async function generalCall(
  store: StoreAccess,
  host: WorkflowHost,
  tool: GeneralTool,
  raw: unknown,
  caller: { conversationId: string; title: string },
): Promise<string> {
  const parsed = inputs[tool].safeParse(raw ?? {});
  if (!parsed.success)
    throw new Error(
      `Invalid ${tool} input: ${parsed.error.issues.map((i) => `${i.path.join('.') || 'input'} ${i.message}`).join('; ')}`,
    );
  const actor: Actor = {
    kind: 'agent',
    conversationId: caller.conversationId,
    title: caller.title,
  };
  const now = host.now();
  switch (tool) {
    case 'workflow_list': {
      const summaries = store.summaries();
      return JSON.stringify(
        {
          workflows: summaries
            .filter((s) => s.kind === 'definition')
            .map((s) => ({
              id: s.id,
              name: s.title,
              description: s.description,
              steps: s.steps,
              revision: s.revision,
              schedules: s.schedules,
              automatic: s.automatic !== false,
            })),
          runs: summaries
            .filter((s) => s.kind === 'run')
            .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
            .map((s) => ({
              id: s.id,
              title: s.title,
              mode: s.mode === 'dynamic' ? 'dynamic' : 'static',
              status: s.status,
              waits: s.detail || undefined,
              updatedAt: s.updatedAt,
            })),
        },
        null,
        2,
      );
    }
    case 'workflow_read': {
      const { id } = parsed.data as z.infer<typeof inputs.workflow_read>;
      const doc = await store.read(id);
      if (!doc || doc.kind !== 'definition')
        throw new Error('No saved workflow has that id. workflow_list lists them.');
      const definition = readDefinition(doc.body);
      if (!definition) throw new Error('This workflow cannot be read by this release.');
      return JSON.stringify(
        {
          id,
          revision: doc.revision,
          name: definition.name,
          description: definition.description,
          automatic: definition.automatic !== false,
          nodes: definition.graph.nodes,
          edges: definition.graph.edges,
          issues: graphIssues(definition.graph),
        },
        null,
        2,
      );
    }
    case 'workflow_save': {
      const input = parsed.data as z.infer<typeof inputs.workflow_save>;
      // A trigger's days and hours are on the clock of the time zone they name, or this
      // computer's, and ones that do not read are refused rather than left out.
      const local = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
      for (const node of input.nodes) {
        const config = node.config;
        if (node.type !== 'start' || !config || !('hours' in config)) continue;
        if (config.hours == null) {
          delete config.hours;
          continue;
        }
        const name = node.key || node.title || 'A trigger';
        const given = config.hours as { timezone?: unknown };
        const zone = typeof given.timezone === 'string' && given.timezone ? given.timezone : local;
        const read = hoursSchema.safeParse(
          typeof given === 'object' && !Array.isArray(given) ? { ...given, timezone: zone } : given,
        );
        if (!read.success)
          throw new Error(
            `The hours of ${name} do not read: days are 0 to 6 (0 for Sunday), from and to are HH:MM.`,
          );
        try {
          new Intl.DateTimeFormat('en-US', { timeZone: read.data.timezone });
        } catch {
          throw new Error(
            `The hours of ${name} name a time zone this computer does not know: ${read.data.timezone}.`,
          );
        }
        config.hours = read.data;
      }
      const { graph, issues } = normalizeGraph(input.nodes, input.edges);
      const existing = input.id ? await store.read(input.id) : undefined;
      if (input.id && (!existing || existing.kind !== 'definition'))
        throw new Error('No saved workflow has that id. Omit id to create one.');
      if (existing && input.revision !== undefined && input.revision !== existing.revision)
        throw new Error(
          `This workflow changed since revision ${input.revision} (now ${existing.revision}). Read it again with workflow_read.`,
        );
      const before = existing ? readDefinition(existing.body) : undefined;
      const at = new Date(now).toISOString();
      // A webhook keeps the secret it had, or gets one; agents leave it empty.
      for (const node of graph.nodes) {
        if (node.type !== 'start' || triggerOf(node) !== 'webhook') continue;
        const config = node.config as { webhook?: { secret?: string } };
        if ((config.webhook?.secret ?? '').length >= 16) continue;
        const old = before?.graph.nodes.find((n) => n.id === node.id);
        const kept = old ? nodeConfig(old, 'start').webhook.secret : '';
        config.webhook = { ...config.webhook, secret: kept.length >= 16 ? kept : webhookSecret() };
      }
      // A schedule runs from when it was set: one added now from now, so a slot earlier today never
      // starts a run at once, and one kept keeps its time.
      for (const node of graph.nodes) {
        if (node.type !== 'start' || triggerOf(node) !== 'schedule') continue;
        const config = node.config as { schedules?: { id: string; since?: string }[] };
        const old = before?.graph.nodes.find((n) => n.id === node.id);
        const kept = old ? nodeConfig(old, 'start').schedules : [];
        for (const schedule of config.schedules ?? [])
          schedule.since ??= kept.find((k) => k.id === schedule.id)?.since ?? at;
      }
      // A change of a trigger's days and hours never lets the slots they held back start late.
      for (const node of graph.nodes) {
        if (node.type !== 'start') continue;
        const config = node.config as { hours?: unknown; schedules?: { since?: string }[] };
        const old = before?.graph.nodes.find((n) => n.id === node.id);
        if (!jsonEqual(config.hours, old ? nodeConfig(old, 'start').hours : undefined))
          for (const schedule of config.schedules ?? []) schedule.since = at;
      }
      // A workflow its triggers start runs on a computer of its own: this one unless it has one.
      const triggered = graph.nodes.some((n) => n.type === 'start' && triggerOf(n) !== 'manual');
      // Paused or not: as it was, unless the call says. Starting again never lets the slots held
      // back while it was paused start late.
      const automatic = input.automatic ?? before?.automatic !== false;
      const restarted = automatic && before?.automatic === false;
      const definition: WorkflowDefinition = {
        name: input.name,
        description: input.description ?? before?.description ?? '',
        graph: restarted ? restartSchedules({ graph }, at).graph : graph,
        runsOn: before?.runsOn || (triggered ? host.self().environmentId : ''),
        elsewhere: before?.elsewhere ?? true,
        ...(before?.continueOn ? { continueOn: before.continueOn } : {}),
        ...(before?.assistant ? { assistant: before.assistant } : {}),
        ...(automatic ? {} : { automatic: false }),
        createdAt: before?.createdAt ?? at,
        updatedAt: at,
        createdBy: before?.createdBy ?? actor,
        updatedBy: actor,
      };
      const id = input.id ?? crypto.randomUUID();
      const result = await store.put(id, 'definition', existing?.revision ?? null, definition);
      if (!result.ok)
        throw new Error('This workflow changed meanwhile. Read it again with workflow_read.');
      return JSON.stringify(
        {
          id,
          revision: result.doc.revision,
          steps: graph.nodes.map((n) => ({ id: n.id, key: n.key, type: n.type })),
          issues: issues.map((i) => `${i.blocking ? 'Blocks running' : 'Note'}: ${i.message}`),
        },
        null,
        2,
      );
    }
    case 'workflow_run': {
      const input = parsed.data as z.infer<typeof inputs.workflow_run>;
      const doc = await store.read(input.id);
      const definition = doc?.kind === 'definition' ? readDefinition(doc.body) : undefined;
      if (!doc || !definition)
        throw new Error('No saved workflow has that id. workflow_list lists them.');
      const blocking = graphIssues(definition.graph).filter((i) => i.blocking);
      if (blocking.length)
        throw new Error(
          `This workflow cannot run yet: ${blocking.map((i) => i.message).join(' ')}`,
        );
      const computer = input.computer ? findComputer(host, input.computer) : undefined;
      if (input.computer && !computer) throw new Error(`No computer is called ${input.computer}.`);
      const trigger = input.trigger
        ? definition.graph.nodes.find((n) => n.type === 'start' && n.key === input.trigger)
        : undefined;
      if (input.trigger && !trigger)
        throw new Error(`No trigger step has the key ${input.trigger}.`);
      const run = staticRun(
        input.id,
        definition,
        doc.revision,
        input.inputs ?? {},
        {
          preferred: computer?.environmentId ?? host.self().environmentId,
          elsewhere: definition.elsewhere,
          ...(definition.continueOn ? { continueOn: definition.continueOn } : {}),
        },
        actor,
        now,
        trigger ? { nodeId: trigger.id, kind: 'manual' } : undefined,
      );
      const id = crypto.randomUUID();
      await host.createRun(id, run);
      // It works for this chat in the background, as a sub-agent would (`backgroundRun`).
      return `Started run ${id} of "${definition.name}". It works for you in the background: the user hears only what it asks them, not its end, so tell them what came of it. ${waitHint}`;
    }
    case 'workflow_status': {
      const { id } = parsed.data as z.infer<typeof inputs.workflow_status>;
      const doc = await store.read(id, 0);
      const run = doc?.kind === 'run' ? readRun(doc.body) : undefined;
      if (!doc || !run) throw new Error('No run has that id. workflow_list lists them.');
      return JSON.stringify(runStatus(host, run, doc.events), null, 2);
    }
    case 'workflow_control': {
      const { id, action } = parsed.data as z.infer<typeof inputs.workflow_control>;
      const doc = await store.read(id, 0);
      if (doc?.kind === 'definition') {
        const definition = readDefinition(doc.body);
        if (!definition) throw new Error('This workflow cannot be read by this release.');
        return controlWorkflow(store, id, definition, action, caller, actor, now);
      }
      const run = doc?.kind === 'run' ? readRun(doc.body) : undefined;
      if (!doc || !run)
        throw new Error('No run or saved workflow has that id. workflow_list lists them.');
      return controlRun(store, id, run, action, caller);
    }
    case 'dynamic_start': {
      const input = parsed.data as z.infer<typeof inputs.dynamic_start>;
      const self = host.self();
      const computer = input.folder?.computer
        ? findComputer(host, input.folder.computer)
        : host.computers().find((c) => c.environmentId === self.environmentId);
      if (input.folder?.computer && !computer)
        throw new Error(`No computer is called ${input.folder.computer}.`);
      const provider = (input.orchestrator?.provider ??
        host.conversation(caller.conversationId)?.settings.provider ??
        'claude') as ProviderId;
      const account = input.orchestrator?.account
        ? host
            .accounts()
            .find(
              (a) =>
                a.provider === provider &&
                (a.connectionId === input.orchestrator!.account ||
                  a.name.toLowerCase() === input.orchestrator!.account!.toLowerCase()),
            )
        : undefined;
      const run = newMission({
        title: input.title ?? '',
        text: input.goal,
        ...(input.folder?.path && computer
          ? {
              location: {
                computerId: computer.computerId,
                environmentId: computer.environmentId,
                path: input.folder.path,
              },
            }
          : {}),
        orchestrator: {
          provider,
          connectionId: account?.connectionId ?? '',
          model: input.orchestrator?.model ?? '',
          reasoning: (input.orchestrator?.reasoning ?? '') as never,
        },
        driver: { preferred: self.environmentId, elsewhere: true },
        actor,
        now,
      });
      const id = crypto.randomUUID();
      await host.createRun(id, run);
      return `Started the dynamic workflow ${id} "${run.title}". The user follows it under Workflows. ${waitHint}`;
    }
  }
}

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);
/** What a run does once its driver takes a command it has not taken yet. */
const pendingControl: Record<RunControl, string> = {
  pause: 'pauses',
  resume: 'goes on',
  stop: 'stops',
};

/**
 * Pauses, resumes or stops a run for workflow_control, as its buttons in the Workflows view do
 * (requested 2026-12-19, after an agent told the user only those buttons could stop or pause a
 * run, and asked them to).
 */
async function controlRun(
  store: StoreAccess,
  id: string,
  run: WorkflowRun,
  action: RunControl,
  caller: { conversationId: string },
): Promise<string> {
  const it = `run ${id} "${run.title}"`;
  if (!runActive(run.status)) {
    if (action === 'resume')
      throw new Error(
        `${capital(it)} has ended (${run.status}) and cannot go on. workflow_run starts another.`,
      );
    return `${capital(it)} has already ended (${run.status}).`;
  }
  if (action === 'pause' && run.status === 'paused') return `${capital(it)} is already paused.`;
  if (action === 'resume' && run.status === 'running')
    return `${capital(it)} is running, not paused.`;
  // An orchestrator ends its dynamic workflow with what came of it, rather than stopping its own
  // reply.
  if (
    action === 'stop' &&
    run.mode === 'dynamic' &&
    run.sessions.some((s) => !s.endedAt && s.conversationId === caller.conversationId)
  )
    throw new Error('You orchestrate this dynamic workflow: end it with dynamic_complete.');
  const after = await store.command(id, action);
  if (!after)
    return `${capital(it)} ${pendingControl[action]} once the computer driving it takes the change. ${
      action === 'stop'
        ? 'workflow_status with wait: true answers once it has stopped.'
        : 'workflow_status shows when it has.'
    }`;
  if (action === 'pause' && after.status === 'paused')
    return `Paused ${it}: nothing more of it starts until workflow_control resumes it, while replies already running end by themselves.`;
  // A run resumed may go on to its end at once.
  if (action === 'resume')
    return `Resumed ${it}.${after.status === 'running' ? '' : ` It is ${after.status} now.`}`;
  if (action === 'stop' && after.status === 'stopped')
    return `Stopped ${it}, with its running replies and commands.`;
  // It ended otherwise before its driver took the command.
  return `${capital(it)} is ${after.status}.`;
}

/** The runs of a workflow still going, as workflow_control's answers list them. */
function runsGoing(runs: WorkflowSummary[]) {
  return runs.length
    ? `\nIts runs still going: ${runs.map((r) => `${r.id} "${r.title}" (${r.status})`).join(', ')}. workflow_control pauses, resumes or stops each by its id.`
    : '\nNo run of it is going on.';
}

/**
 * Pauses or resumes a saved workflow's triggers for workflow_control, as Automatic runs in its
 * settings does, its schedules going on from now so the slots held back never start late; or
 * stops every run of it still going.
 */
async function controlWorkflow(
  store: StoreAccess,
  id: string,
  definition: WorkflowDefinition,
  action: RunControl,
  caller: { conversationId: string },
  actor: Actor,
  now: number,
): Promise<string> {
  const going = () =>
    store
      .summaries()
      .filter((s) => s.kind === 'run' && s.definitionId === id && runActive(s.status));
  if (action === 'stop') {
    const triggered =
      definition.automatic !== false &&
      definition.graph.nodes.some((n) => n.type === 'start' && triggerOf(n) !== 'manual');
    const more = triggered
      ? '\nIts triggers still start runs by themselves: pause it to keep them from starting more.'
      : '';
    const runs = going();
    if (!runs.length) return `No run of "${definition.name}" is going on.${more}`;
    const lines = await Promise.all(
      runs.map(async (summary) => {
        try {
          const doc = await store.read(summary.id, 0);
          const run = doc?.kind === 'run' ? readRun(doc.body) : undefined;
          if (!run) return `Run ${summary.id} is no longer saved.`;
          return await controlRun(store, summary.id, run, 'stop', caller);
        } catch (failure) {
          return String(failure).replace(/^Error: /, '');
        }
      }),
    );
    return lines.join('\n') + more;
  }
  const at = new Date(now).toISOString();
  for (let attempt = 0; attempt < 8; attempt++) {
    const doc = await store.read(id);
    const current = doc?.kind === 'definition' ? readDefinition(doc.body) : undefined;
    if (!doc || !current) throw new Error('This workflow is no longer saved.');
    const paused = current.automatic === false;
    if (action === 'pause' ? paused : !paused)
      return `"${current.name}" ${
        paused
          ? 'is already paused: its triggers start no run by themselves.'
          : 'is not paused: its triggers start runs by themselves.'
      }${runsGoing(going())}`;
    if (action === 'pause') current.automatic = false;
    else {
      delete current.automatic;
      current.graph = restartSchedules(current, at).graph;
    }
    current.updatedAt = at;
    current.updatedBy = actor;
    const result = await store.put(id, 'definition', doc.revision, current);
    // Someone else saved it first: the change applies again over their copy.
    if (!result.ok) continue;
    return `${
      action === 'pause'
        ? `Paused "${current.name}": its triggers start no run by themselves until workflow_control resumes it, while Run and workflow_run still start it.`
        : `Resumed "${current.name}": its triggers start runs by themselves again, its schedules from now.`
    }${runsGoing(going())}`;
  }
  throw new Error('This workflow kept changing. Try again.');
}

/** A run as workflow_status reports it. */
export function runStatus(host: WorkflowHost, run: WorkflowRun, events: WorkflowEvent[]) {
  const text = (conversationId?: string, messageId?: string) => {
    const message = conversationId
      ? host.conversation(conversationId)?.messages.find((m) => m.id === messageId)
      : undefined;
    return message
      ? message.blocks
          .filter((b) => b.type === 'markdown')
          .map((b) => (b as { text: string }).text)
          .join('\n\n')
      : undefined;
  };
  return {
    title: run.title,
    mode: run.mode === 'dynamic' ? 'dynamic' : 'static',
    status: run.status,
    ...(run.detail ? { waits: run.detail } : {}),
    ...(run.output !== undefined ? { output: run.output } : {}),
    ...(run.mode === 'static'
      ? {
          steps: run.activations.map((a) => {
            const node = run.graph.nodes.find((n) => n.id === a.nodeId);
            return {
              step: node?.key ?? a.nodeId,
              status: a.status,
              ...(a.scope ? { item: a.scope } : {}),
              ...(a.wait ? { waits: a.wait } : {}),
              ...(a.error ? { error: a.error } : {}),
              ...(a.output
                ? {
                    output:
                      a.output.text ??
                      text(a.output.ref?.conversationId, a.output.ref?.messageId) ??
                      a.output.json,
                  }
                : {}),
              ...(a.conversationId ? { chat: a.conversationId } : {}),
            };
          }),
        }
      : {
          plan: run.tasks.map(({ id, title, status, dependsOn, result }) => ({
            id,
            title,
            status,
            dependsOn,
            result,
          })),
          agents: run.agents.map(({ conversationId, title, role, status, wait }) => ({
            chat: conversationId,
            title,
            role,
            status,
            ...(wait ? { waits: wait } : {}),
          })),
          notes: run.notes.filter((n) => !n.deleted).map(({ title, text }) => ({ title, text })),
        }),
    questions: run.questions
      .filter((q) => q.status === 'pending')
      .map((q) => q.questions.map((x) => x.question).join(' / ')),
    history: events.slice(-40).map(({ at, kind, text }) => ({ at, kind, text })),
  };
}
