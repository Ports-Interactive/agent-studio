import { toolOf, type ToolActivity } from './activity';
import type { ActivitySource } from './activity-groups';
import { providerIds, reasoningSchema, type Message } from './domain';
import { modelMark, type ModelMark } from './model-marks';
import { reasoningName } from './models';
import { formatModelName } from './replies';

/** One sub-agent of a reply, as the call that started it records it. */
export type Subagent = ToolActivity['agents'][number];

export type SubagentRuns = {
  /** Its model, named and marked as a reply's (Sonnet 5.5). */
  model?: { name: string; mark: ModelMark };
  /** Its reasoning effort, by the name the Reasoning picker gives it (Extra high). */
  reasoning?: string;
};

/**
 * What a sub-agent runs on, as its CLI reported it: its model (Claude Code names it on each of
 * the sub-agent's messages, Codex as it creates the sub-agent) and its reasoning effort (Claude
 * Code tells it to the hooks of the sub-agent's calls, until which its call's request stands).
 * Replies saved before either was recorded have none, and a level the picker does not know
 * reads as its CLI wrote it.
 */
export function subagentRuns(holder: ToolActivity, agent: Subagent): SubagentRuns {
  const runs: SubagentRuns = {};
  // Its group is its provider's: claude:agents, codex:agents.
  const prefix = holder.id.split(':')[0];
  const provider = providerIds.find((id) => id === prefix) ?? 'claude';
  const model = agent.model?.trim();
  if (model) {
    const name = formatModelName(model);
    runs.model = { name, mark: modelMark(provider, name) };
  }
  const level = agent.reasoning?.trim();
  if (level) {
    const known = reasoningSchema.safeParse(level);
    runs.reasoning =
      known.success && known.data
        ? reasoningName(known.data)
        : `${level[0].toUpperCase()}${level.slice(1)}`;
  }
  return runs;
}

/** A reply's recorded calls, in order. */
export function replyTools(message: Message): ToolActivity[] {
  return message.blocks.flatMap((b) => (b.type === 'activity' && b.tool ? [b.tool] : []));
}

/** A reply's sub-agent by the id of its record, with the call that holds it. */
export function findSubagent(
  tools: ToolActivity[],
  id: string,
): { holder: ToolActivity; agent: Subagent } | undefined {
  for (const holder of tools) {
    const agent = holder.agents.find((a) => a.id === id);
    if (agent) return { holder, agent };
  }
}

/** The sub-agent that started this one, when another sub-agent delegated it. */
export function delegatingSubagent(holder: ToolActivity, agent: Subagent): Subagent | undefined {
  return agent.parentId ? holder.agents.find((a) => a.id === agent.parentId) : undefined;
}

/**
 * The status a sub-agent's own conversation reads with: its outcome once it has one, else the
 * reply's, so that its calls left running after the reply ended read as unconfirmed.
 */
export function subagentReplyStatus(
  agent: Subagent,
  replyStatus: Message['status'],
): Message['status'] {
  switch (agent.status) {
    case 'running':
      return replyStatus;
    case 'error':
    case 'blocked':
      return 'error';
    case 'cancelled':
      return 'cancelled';
    default:
      return 'complete';
  }
}

export type RunningSubagent = {
  id: string;
  name: string;
  background: boolean;
  /** Its latest call, which says what it is doing now. */
  latest?: ToolActivity;
  calls: number;
  /** The earlier reply that holds it, for one a reply inherited from a reply it took over. */
  messageId?: string;
};

const none: RunningSubagent[] = [];

/** The sub-agents a running reply still runs, in launch order, background ones included. */
export function runningSubagents(
  tools: ToolActivity[],
  replyStatus: Message['status'],
): RunningSubagent[] {
  if (replyStatus !== 'running') return none;
  const running: RunningSubagent[] = [];
  for (const holder of tools)
    for (const agent of holder.agents)
      if (agent.status === 'running')
        running.push({
          id: agent.id,
          name: agent.name,
          background: !!agent.background,
          calls: 0,
        });
  if (!running.length) return none;
  // One pass over the reply's calls, however many sub-agents still run.
  const byId = new Map<string, RunningSubagent[]>();
  for (const agent of running) byId.set(agent.id, [...(byId.get(agent.id) ?? []), agent]);
  for (const tool of tools)
    for (const agent of (tool.parentId && byId.get(tool.parentId)) || []) {
      agent.latest = tool;
      agent.calls++;
    }
  return running;
}

/** A sub-agent at work, as the sidebar shows it under its chat's row. */
export type WorkingSubagent = {
  id: string;
  name: string;
  /** The reply whose call started it. */
  messageId: string;
  /** When it began, in milliseconds since the epoch, when its reply recorded that. */
  startedAt?: number;
  /** Its model as a reply names it, and the provider whose sub-agent it is. */
  model?: string;
  provider: (typeof providerIds)[number];
};

/**
 * The sub-agents a chat's running reply runs now, background ones included, then those of the
 * replies it took over that it waits for (`carriedSubagents`), each once, in launch order. Every
 * sub-agent of a reply is held by its agent's one call (`claude:agents`, `codex:agents`), which
 * the index the reply's events use finds without reading its other blocks, so a sidebar row reads
 * this at every update of a reply with thousands of calls.
 */
export function workingSubagents(messages: Message[]): WorkingSubagent[] {
  const running = messages.findLast((m) => m.role === 'assistant' && m.status === 'running');
  if (!running) return [];
  const working: WorkingSubagent[] = [];
  const seen = new Set<string>();
  const collect = (reply: Message) => {
    const began = Date.parse(reply.createdAt);
    for (const provider of providerIds) {
      const holder = toolOf(reply, `${provider}:agents`);
      if (!holder?.agents.length) continue;
      for (const agent of holder.agents) {
        if (agent.status !== 'running' || seen.has(`${reply.id}:${agent.id}`)) continue;
        seen.add(`${reply.id}:${agent.id}`);
        const model = agent.model?.trim();
        working.push({
          id: agent.id,
          name: agent.name,
          messageId: reply.id,
          provider,
          ...(Number.isFinite(began) && agent.startMs !== undefined
            ? { startedAt: began + agent.startMs }
            : {}),
          ...(model ? { model: formatModelName(model) } : {}),
        });
      }
    }
  };
  collect(running);
  if (running.tookOver) {
    const byId = new Map(messages.map((message) => [message.id, message]));
    const chain = new Set([running.id]);
    for (
      let earlier = byId.get(running.tookOver);
      earlier?.role === 'assistant' && earlier.status !== 'running' && !chain.has(earlier.id);
      earlier = earlier.tookOver ? byId.get(earlier.tookOver) : undefined
    ) {
      chain.add(earlier.id);
      collect(earlier);
    }
  }
  return working;
}

export type CarriedSubagents = {
  /** The sub-agents that earlier replies started and still run, by the reply that waits for them. */
  inherited: ReadonlyMap<string, RunningSubagent[]>;
  /** Replies a later running reply took over, whose sub-agents and background work it waits for. */
  carried: ReadonlySet<string>;
  /** The replies each running reply took over, nearest first, whose background work it lists. */
  earlier: ReadonlyMap<string, readonly Message[]>;
};

const nothingCarried: CarriedSubagents = {
  inherited: new Map(),
  carried: new Set(),
  earlier: new Map(),
};

/**
 * What the running replies of a conversation wait for that earlier replies started. A message
 * that takes over a reply waiting for background work goes on waiting for that reply's
 * sub-agents and background work, whose records stay with that reply: each running reply names
 * the reply it took over (`tookOver`), which may have taken over another in turn. A running
 * reply in that chain lists its own.
 */
export function carriedSubagents(messages: Message[]): CarriedSubagents {
  let byId: Map<string, Message> | undefined;
  let found:
    | {
        inherited: Map<string, RunningSubagent[]>;
        carried: Set<string>;
        earlier: Map<string, Message[]>;
      }
    | undefined;
  for (const reply of messages) {
    if (reply.status !== 'running' || !reply.tookOver) continue;
    byId ??= new Map(messages.map((message) => [message.id, message]));
    found ??= { inherited: new Map(), carried: new Set(), earlier: new Map() };
    const agents: RunningSubagent[] = [];
    const chain: Message[] = [];
    const seen = new Set([reply.id]);
    for (
      let earlier = byId.get(reply.tookOver);
      earlier?.role === 'assistant' && earlier.status !== 'running' && !seen.has(earlier.id);
      earlier = earlier.tookOver ? byId.get(earlier.tookOver) : undefined
    ) {
      seen.add(earlier.id);
      found.carried.add(earlier.id);
      chain.push(earlier);
      for (const agent of runningSubagents(replyTools(earlier), 'running'))
        agents.push({ ...agent, messageId: earlier.id });
    }
    if (agents.length) found.inherited.set(reply.id, agents);
    if (chain.length) found.earlier.set(reply.id, chain);
  }
  return found ?? nothingCarried;
}

/**
 * The sub-agents a sub-agent started, as one call of its own conversation, like the call that
 * holds a reply's sub-agents. Its status summarizes theirs.
 */
export function nestedSubagents(holder: ToolActivity, agent: Subagent): ToolActivity | undefined {
  const agents = holder.agents.filter((a) => a.parentId === agent.id);
  if (!agents.length) return;
  const statuses = new Set(agents.map((a) => a.status));
  return {
    ...holder,
    id: `${holder.id}:${agent.id}`,
    parentId: undefined,
    detail: undefined,
    elapsedMs: undefined,
    progress: undefined,
    background: false,
    agents,
    status: statuses.has('running')
      ? 'running'
      : statuses.has('error') || statuses.has('blocked')
        ? 'error'
        : statuses.has('unknown')
          ? 'unknown'
          : statuses.has('cancelled')
            ? 'cancelled'
            : 'complete',
  };
}

/**
 * Whether the chat's user wrote to a sub-agent of the reply on that one's page. The reply alone holds
 * those words, so it stays as it is tried again, as one that was steered does.
 */
export const toldSubagents = (reply: Pick<Message, 'blocks'>) =>
  reply.blocks.some(
    (block) =>
      block.type === 'activity' && !!block.tool?.agents.some((agent) => agent.told?.length),
  );

/**
 * A sub-agent's conversation as activity blocks: its messages among its own calls in the order
 * they came, with what the chat's user wrote to it where it read that, then the sub-agents it
 * started. Messages saved before their place was recorded follow the calls. Once it has finished,
 * the closing messages that its result repeats are left to the result.
 */
export function subagentTimeline(
  agent: Subagent,
  calls: ToolActivity[],
  options: { nested?: ToolActivity; result?: string } = {},
): ActivitySource[] {
  const ordered = (agent.messages ?? [])
    .filter((message) => message.text.trim())
    .map((message, index) => ({
      message,
      at: Math.min(message.after ?? calls.length, calls.length),
      index,
    }))
    .sort((a, b) => a.at - b.at || a.index - b.index);
  const result = options.result?.trim();
  let end = ordered.length;
  while (
    result &&
    end > 0 &&
    ordered[end - 1].at >= calls.length &&
    result.includes(ordered[end - 1].message.text.trim())
  )
    end--;
  const blocks: ActivitySource[] = [];
  const comment = (id: string, text: string) =>
    blocks.push({ type: 'activity', text, progress: { id, revision: 0 } });
  const told = [...(agent.told ?? [])];
  let next = 0;
  // What its user wrote comes after the messages it had said by then, before call `index`.
  const hear = (index: number) => {
    while (told.length) {
      const { id, text, after, said = 0 } = told[0];
      const saysMore = next < end && next < said && ordered[next].at <= index;
      if (after === undefined || after > index || saysMore) return;
      comment(`told:${id}`, `**You:** ${text}`);
      told.shift();
    }
  };
  const say = (index: number) => {
    hear(index);
    while (next < end && ordered[next].at <= index) {
      const { message } = ordered[next++];
      comment(`message:${message.id}`, message.text);
      hear(index);
    }
  };
  for (const [index, call] of calls.entries()) {
    say(index);
    blocks.push({ type: 'activity', text: call.name, tool: call });
  }
  say(calls.length);
  for (const { id, text } of told) comment(`told:${id}`, `**You, not read yet:** ${text}`);
  if (options.nested)
    blocks.push({ type: 'activity', text: options.nested.name, tool: options.nested });
  return blocks;
}

/** A partial message that stopped before it finished, left by a sub-agent that is done. */
export function interruptedMessage(agent: Subagent): boolean {
  return agent.status !== 'running' && !!agent.messages?.some((m) => !m.complete);
}

/**
 * A sub-agent's result as its panel shows it. Until 2026-12-16 a sub-agent that another one
 * started kept what its parent's model read instead of its report (`subagents::handed_back` in
 * the decoder): the report inside Claude Code's frame, or the placeholder of a report too large
 * for that model, whose report is the sub-agent's own last message.
 */
export function subagentResult(agent: Subagent): string | undefined {
  const result = agent.result?.trim();
  if (!result) return undefined;
  if (/^<(persisted|truncated)-output>/.test(result))
    return (agent.messages ?? [])
      .map((message) => message.text.trim())
      .filter(Boolean)
      .at(-1);
  return framedReport(result) ?? result;
}

// The frame: notes for the model, a header line, each line of the report indented by two
// spaces, then the agent's id and its usage at column zero. A report that only quotes a frame
// has its own lines indented and names no agent after them.
function framedReport(text: string): string | undefined {
  const lines = text.split('\n');
  const header = lines.findIndex((line) => line.startsWith('[Subagent hand-back]'));
  if (header < 0) return undefined;
  const report: string[] = [];
  for (const line of lines.slice(header + 1)) {
    if (line.startsWith('  ')) report.push(line.slice(2));
    else if (!line.trim()) report.push('');
    else return line.startsWith('agentId: ') ? report.join('\n').trim() : undefined;
  }
}
