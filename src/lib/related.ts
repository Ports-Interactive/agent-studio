import { activityDisplayStatus, toolElapsed, toolOf } from './activity.ts';
import { providerIds, type Conversation, type Message } from './domain.ts';
import { formatModelName } from './replies.ts';
import { runTime } from './run-time.ts';
import { standing, type Standing } from './started-chats.ts';
import { ownedChats, type WorkflowSummary } from './workflow-model.ts';

/**
 * Everything the agent of a chat started, at work or ended (requested 2026-12-24: "it should have a
 * way to see the history of all related workflows, chats and sub-agents so I can still see previous
 * related chats if I wanted"), which Sub-chats in the chat's toolbar lists, since the sidebar shows
 * under the chat's row only what works now: the chats it started with chat_start and those they
 * started, the workflows it or they started, each with its chats, and the chat's own sub-agents.
 * Whatever lay under the row is listed here for as long as it exists.
 */
export type Related = {
  /** Tells it from the others: `chat:`, `run:` or `agent:`, and its ids. */
  key: string;
  group: (typeof relatedGroups)[number];
  name: string;
  state: RelatedState;
  /** Since when it runs, else when it ended, in milliseconds since 1970, where that is known. */
  at?: number;
  /** A chat of the workflow listed above it. */
  within?: boolean;
} & (
  | { kind: 'chat'; chat: string }
  | { kind: 'run'; run: string; dynamic: boolean }
  | {
      kind: 'agent';
      message: string;
      agent: string;
      provider: (typeof providerIds)[number];
      /** Its model as a reply names it, and the account its reply ran on. */
      model?: string;
      connection?: string;
    }
);
export const relatedGroups = ['Chats', 'Workflows', 'Sub-agents'] as const;

/** How each stands, in the words the list says it with. */
const states = {
  running: 'Running',
  asking: 'Waiting for you',
  paused: 'Paused',
  complete: 'Finished',
  error: 'Failed',
  cancelled: 'Stopped',
  limited: 'Usage limit',
  // Nobody said how it ended.
  unknown: 'Unconfirmed',
  // A chat no reply was made in yet.
  idle: '',
};
export type RelatedState = keyof typeof states;
const goesOn = (state: RelatedState) => state === 'running' || state === 'asking';

/** How one stands, and how long it has run or when it ended, on one line. */
export function relatedDetail({ state, at }: Pick<Related, 'state' | 'at'>, now: number): string {
  const when =
    at === undefined
      ? ''
      : goesOn(state)
        ? toolElapsed(Math.max(0, now - at))
        : runTime(new Date(at).toISOString(), new Date(now));
  return [states[state], when].filter(Boolean).join(' · ');
}

const time = (at?: string) => {
  const ms = Date.parse(at ?? '');
  return Number.isFinite(ms) ? ms : undefined;
};
const ofStanding = (now: Standing): RelatedState => (now === 'working' ? 'running' : now);
const ofRun = (run: WorkflowSummary): RelatedState =>
  run.questions
    ? 'asking'
    : run.status === 'running' || run.status === 'paused'
      ? run.status
      : run.status === 'completed'
        ? 'complete'
        : run.status === 'failed'
          ? 'error'
          : 'cancelled';
const ofAgent = (status: ReturnType<typeof activityDisplayStatus>): RelatedState =>
  status === 'background'
    ? 'running'
    : status === 'blocked'
      ? 'error'
      : status === 'left'
        ? 'unknown'
        : status;

/** What goes on first, then what ended last. */
const newest = (a: Related, b: Related) =>
  Number(goesOn(b.state)) - Number(goesOn(a.state)) || (b.at ?? 0) - (a.at ?? 0);

/** Whether a message is a reply that ran sub-agents, read without going through its other calls. */
export const ranAgents = (message: Message) =>
  message.role === 'assistant' &&
  providerIds.some((provider) => !!toolOf(message, `${provider}:agents`)?.agents.length);

/**
 * All of it, by group, each with what goes on first and then what ended last. `caller` tells the
 * chat whose agent started a run (`WorkflowClient.caller`).
 */
export function relatedTo({
  chat,
  chats,
  runs,
  caller = (run) => run.caller,
}: {
  chat: Pick<Conversation, 'id' | 'messages'>;
  chats: readonly Conversation[];
  runs: Iterable<WorkflowSummary>;
  caller?: (run: WorkflowSummary) => string | undefined;
}): Related[] {
  const byId = new Map(chats.map((c) => [c.id, c]));
  const listed = new Set<string>([chat.id]);
  const entry = (c: Conversation, group: Related['group'], within = false): Related => {
    const state = ofStanding(standing(c));
    const reply = c.messages.findLast((m) => m.role === 'assistant' && !m.idleCompact);
    const began = time(reply?.createdAt) ?? time(c.createdAt);
    const at = began !== undefined && !goesOn(state) ? began + (reply?.durationMs ?? 0) : began;
    return {
      kind: 'chat',
      key: `chat:${c.id}`,
      chat: c.id,
      group,
      name: c.title,
      state,
      ...(at === undefined ? {} : { at }),
      ...(within ? { within } : {}),
    };
  };

  // The chats its agent started, and those theirs started, but for one that stands apart, whose
  // own are its own.
  const started: Related[] = [];
  const callers = new Set([chat.id]);
  const follow = (id: string) => {
    for (const c of chats) {
      if (c.startedBy?.chatId !== id || listed.has(c.id)) continue;
      listed.add(c.id);
      started.push(entry(c, 'Chats'));
      if (c.startedBy.apart) continue;
      callers.add(c.id);
      follow(c.id);
    }
  };
  follow(chat.id);

  // The workflows they started, each with its chats and the workflows it started in turn.
  const all = [...runs].filter((run) => run.kind === 'run');
  const seen = new Set<string>();
  const workflows: Related[] = [];
  const ofWorkflow = (run: WorkflowSummary): Related => {
    const state = ofRun(run);
    const at = goesOn(state) || state === 'paused' ? time(run.createdAt) : time(run.endedAt);
    const known = at ?? time(run.updatedAt);
    return {
      kind: 'run',
      key: `run:${run.id}`,
      run: run.id,
      dynamic: run.mode === 'dynamic',
      group: 'Workflows',
      name: run.title,
      state,
      ...(known === undefined ? {} : { at: known }),
    };
  };
  const add = (run: WorkflowSummary) => {
    if (seen.has(run.id)) return;
    seen.add(run.id);
    workflows.push(ofWorkflow(run));
    const own = ownedChats(run);
    for (const id of own) {
      const c = byId.get(id);
      // A chat a step keeps for every run about its subject is listed with the first of them.
      if (!c || listed.has(id)) continue;
      listed.add(id);
      workflows.push(entry(c, 'Workflows', true));
    }
    for (const child of all)
      if (child.parent === run.id || own.includes(caller(child) ?? '')) add(child);
  };
  all
    .filter((run) => callers.has(caller(run) ?? ''))
    .sort((a, b) => newest(ofWorkflow(a), ofWorkflow(b)))
    .forEach(add);

  const agents: Related[] = [];
  for (const message of chat.messages) {
    if (message.role !== 'assistant') continue;
    const began = time(message.createdAt);
    for (const provider of providerIds)
      for (const agent of toolOf(message, `${provider}:agents`)?.agents ?? []) {
        const state = ofAgent(activityDisplayStatus(agent, message.status));
        const from = began === undefined ? undefined : began + (agent.startMs ?? 0);
        const at = from !== undefined && !goesOn(state) ? from + (agent.elapsedMs ?? 0) : from;
        const model = agent.model?.trim();
        agents.push({
          kind: 'agent',
          key: `agent:${message.id}:${agent.id}`,
          message: message.id,
          agent: agent.id,
          provider,
          group: 'Sub-agents',
          name: agent.name,
          state,
          ...(at === undefined ? {} : { at }),
          ...(model ? { model: formatModelName(model) } : {}),
          ...(message.settings?.connectionId ? { connection: message.settings.connectionId } : {}),
        });
      }
  }
  return [...started.sort(newest), ...workflows, ...agents.sort(newest)];
}

/** Whether any of them goes on, whose time the list then counts. */
export const relatedGoesOn = (related: readonly Related[]) =>
  related.some((one) => goesOn(one.state));
