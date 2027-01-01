import { z } from 'zod';
import {
  providerIds,
  providers,
  reasoningSchema,
  type ChatLocation,
  type ChatSettings,
  type Conversation,
  type ProviderId,
} from './domain';
import { reasoningName } from './models';
import { resultText, standing, starterInstructions, type StartedBy } from './started-chats';
import type { WorkflowCall } from './transport';
import type { UsageSnapshot } from './usage';
import type { Readiness, WorkflowHost } from './workflow-engine';
import { exhaustedUntil, usageReport } from './workflow-usage';

/**
 * The tools an agent starts other chats with (src-tauri/core/src/providers/chat_calls.rs), as the
 * window of the computer running the agent answers them: which account, model, reasoning and folder
 * a chat starts with, what came of it, and what can be started (docs/promises/agents-and-chats.md).
 * Only the chats an agent started itself are its to read, message or stop here: any other of the user's
 * the app alone finds, reads and writes to (src-tauri/core/src/started_chats/), whose agents are the only
 * ones offered it.
 */

export const chatTools = [
  'chat_start',
  'chat_wait',
  'chat_read',
  'chat_stop',
  'chat_accounts',
  'chat_message',
] as const;
export type ChatTool = (typeof chatTools)[number];
export const isChatTool = (tool: string): tool is ChatTool =>
  (chatTools as readonly string[]).includes(tool);

/** A model as an agent chooses it: by its id or the name its picker shows. */
export type ChatModel = { id: string; name: string; levels: string[] };
/** What a chat an agent starts begins with. */
export type StartSpec = {
  id: string;
  title: string;
  location?: ChatLocation;
  worktree?: Conversation['worktree'];
  settings: ChatSettings;
  text: string;
  startedBy: StartedBy;
};

/** What the page offers these tools, beside what it offers workflows. */
export interface ChatHost extends Pick<
  WorkflowHost,
  'self' | 'now' | 'conversation' | 'conversations' | 'computers' | 'accounts' | 'usage'
> {
  /** The accounts a chat at a location can use, as its Agent picker lists them. */
  connections(location: ChatLocation, provider: ProviderId): { id: string; name: string }[];
  /**
   * The account a new chat there starts on, as Settings has new chats choose it, else another that
   * can answer; `starter` is the account of the chat that starts it.
   */
  newAccount(
    provider: ProviderId,
    location: ChatLocation,
    model: string,
    starter?: string,
  ): string | undefined;
  /** The model and reasoning last chosen for a provider, or a model's reasoning last chosen. */
  remembered(provider: ProviderId, model?: string): Pick<ChatSettings, 'model' | 'reasoning'>;
  /** An account's models, and whether its CLI listed them, or an earlier list stands in. */
  models(
    provider: ProviderId,
    connectionId: string | undefined,
  ): Promise<{ models: ChatModel[]; listed: boolean }>;
  readiness(settings: ChatSettings, location?: ChatLocation): Readiness;
  /** Reads the usage of accounts again where it is not recent, waiting a little for the answers. */
  freshUsage(connectionIds: string[]): Promise<void>;
  /** Whether nothing wakes a chat's agent once its reply ended, as in the chats of a workflow. */
  neverWoken(id: string): boolean;
  start(spec: StartSpec): Promise<void>;
  /** Sends an idle chat its next message, as the agent of `from` wrote it. */
  send(id: string, text: string, from: Conversation, settings: ChatSettings): Promise<void>;
  stop(id: string): Promise<void>;
}

/** What each tool takes, which the app reads its calls by too (src/lib/workflow-schema.test.ts). */
export const inputs = {
  chat_start: z
    .object({
      title: z.string().trim().min(1),
      message: z.string().trim().min(1),
      provider: z.enum(providerIds).optional(),
      account: z.string().optional(),
      model: z.string().optional(),
      reasoning: z.string().optional(),
      computer: z.string().optional(),
      folder: z.string().optional(),
      separate: z.boolean().optional(),
    })
    .strict(),
  chat_wait: z.object({ chats: z.array(z.string().min(1)).optional() }).strict(),
  chat_read: z
    .object({
      chat: z.string().optional(),
      count: z.number().int().positive().optional(),
      // The user's chats rather than those the agent started.
      list: z.enum(['chats', 'history']).optional(),
      search: z.string().optional(),
    })
    .strict(),
  chat_stop: z.object({ chat: z.string().min(1) }).strict(),
  chat_accounts: z.object({}).loose(),
  // `text` too, as an agent may name the message.
  chat_message: z
    .object({
      chat: z.string().min(1),
      message: z.string().optional(),
      text: z.string().optional(),
      // Where what the chat answers goes, for one that the agent did not start.
      answer_goes: z.enum(['here', 'there', 'nowhere']).optional(),
      // The number of the message this answers, as that names it.
      answers: z.number().int().positive().optional(),
      hand_over: z.boolean().optional(),
      account: z.string().optional(),
      model: z.string().optional(),
      reasoning: z.string().optional(),
    })
    .strict(),
};
type Input<T extends ChatTool> = z.infer<(typeof inputs)[T]>;
function read<T extends ChatTool>(tool: T, raw: unknown): Input<T> {
  const parsed = inputs[tool].safeParse(raw ?? {});
  if (parsed.success) return parsed.data as Input<T>;
  throw new Error(
    `Invalid ${tool} input: ${parsed.error.issues.map((i) => `${i.path.join('.') || 'input'} ${i.message}`).join('; ')}`,
  );
}

/** A call as its answer reads it: its id, the run of the reply that made it, and what it asks. */
type Call = Pick<WorkflowCall, 'id' | 'runId' | 'input'>;

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
const given = (text: string | undefined) => text?.trim() || undefined;
const list = (names: string[]) => names.join(', ');

/** The chats an agent started, the oldest first. */
export const startedChats = (host: Pick<ChatHost, 'conversations'>, starter: string) =>
  host
    .conversations()
    .filter((c) => c.startedBy?.chatId === starter)
    .sort((a, b) => a.createdAt.localeCompare(b.createdAt));

/** The chat an agent names by its id, the start of it, or its title, among those it started. */
function named(host: ChatHost, starter: string, text: string): Conversation {
  const chats = startedChats(host, starter);
  // As Agent Studio names chats: the chat "Title" (id 1a2b3c4d).
  const id = (/\(id ([0-9a-f-]+)\)/i.exec(text)?.[1] ?? text).trim().toLowerCase();
  const title = text.replace(/^the chat /i, '').replace(/^["'“‘]|["'”’]$/g, '');
  const found = [
    chats.filter((c) => c.id === id),
    chats.filter((c) => id.length >= 4 && c.id.startsWith(id)),
    chats.filter((c) => same(c.title, title)),
  ].find((matches) => matches.length);
  if (found?.length === 1) return found[0];
  if (found)
    throw new Error(
      `Several chats you started are called "${title}": ${list(found.map((c) => c.id))}. Name one by its id.`,
    );
  throw new Error(
    chats.length
      ? `No chat you started is called "${text}". You started ${list(chats.map((c) => `"${c.title}" (${c.id})`))}.`
      : `This chat started no other chat. chat_start starts one.`,
  );
}

const accountName = (host: ChatHost, connectionId: string | undefined) =>
  host.accounts().find((a) => a.connectionId === connectionId)?.name;
const clock = (at: number) => new Date(at).toISOString();
/** What became of a started chat, as its starter's agent reads it. */
export const reportOf = (host: ChatHost, chat: Conversation) =>
  resultText(
    chat,
    accountName(
      host,
      chat.messages.findLast((m) => m.role === 'assistant')?.settings?.connectionId ??
        chat.settings.connectionId,
    ),
  );
/** What became of several, one after the other. */
export const reportsOf = (host: ChatHost, chats: readonly Conversation[]) =>
  chats.map((chat) => reportOf(host, chat)).join('\n\n---\n\n');

/** The account an agent names, among those a chat at a location can use. */
function findAccount(
  host: ChatHost,
  text: string,
  provider: ProviderId,
  location: ChatLocation,
  place: string,
) {
  const here = host.connections(location, provider);
  const found = here.find((c) => c.id === text.trim()) ?? here.find((c) => same(c.name, text));
  if (found) return found.id;
  const elsewhere = host
    .accounts()
    .find((a) => a.provider === provider && (a.connectionId === text.trim() || same(a.name, text)));
  const name = providers[provider].name;
  throw new Error(
    elsewhere
      ? `The ${name} account ${elsewhere.name} is on ${host.computers().find((c) => c.environmentId === elsewhere.environmentId)?.name ?? 'another computer'}, not on ${place}: name that computer, and a folder there.`
      : `No ${name} account on ${place} is called ${text}.${here.length ? ` It has ${list(here.map((c) => c.name))}.` : ''}`,
  );
}

/** Says why an account cannot take a reply now, if anything keeps it. */
function refuse(
  host: ChatHost,
  settings: ChatSettings,
  location: ChatLocation | undefined,
  place: string,
) {
  const ready = host.readiness(settings, location);
  if (!ready.ready)
    throw new Error(
      `It cannot start on ${place} now: ${ready.reason}. chat_accounts lists the accounts that can answer.`,
    );
  const until = exhaustedUntil(
    host.usage(settings.connectionId, settings.provider),
    { provider: settings.provider, model: settings.model },
    host.now(),
  );
  if (until)
    throw new Error(
      `The account ${accountName(host, settings.connectionId) ?? 'it would use'} is at its usage limit until ${clock(until)}. Name another: chat_accounts lists them with their usage.`,
    );
}

/** The model and reasoning an agent asks for, over what the chat has or would start with. */
async function choose(
  host: ChatHost,
  provider: ProviderId,
  connectionId: string | undefined,
  base: Pick<ChatSettings, 'model' | 'reasoning'>,
  asked: { model?: string; reasoning?: string },
): Promise<Pick<ChatSettings, 'model' | 'reasoning'>> {
  const model = given(asked.model);
  const level = given(asked.reasoning)?.toLowerCase();
  if (!model && !level) return { model: base.model, reasoning: base.reasoning };
  const { models, listed } = await host.models(provider, connectionId);
  let found = model
    ? (models.find((m) => m.id && m.id === model) ??
      models.find((m) => m.id && same(m.name, model)))
    : models.find((m) => m.id === base.model);
  if (model && !found) {
    // A list no CLI confirmed may lack a model the account has: the CLI says so itself then.
    if (listed)
      throw new Error(
        `${providers[provider].name} offers no model called ${model} here. It offers ${list(models.filter((m) => m.id).map((m) => `${m.name} (${m.id})`))}.`,
      );
    found = { id: model, name: model, levels: [] };
  }
  const chosen = found?.id ?? base.model;
  if (!level)
    return {
      model: chosen,
      reasoning:
        chosen === base.model ? base.reasoning : host.remembered(provider, chosen).reasoning,
    };
  const known = reasoningSchema.safeParse(level);
  const levels = found?.levels ?? [];
  if (!known.success || (levels.length && !levels.includes(level)))
    throw new Error(
      `${found?.name || 'That model'} has no reasoning level called ${asked.reasoning}.${levels.length ? ` It has ${list(levels)}.` : ''}`,
    );
  return { model: chosen, reasoning: known.data };
}

const modelName = (models: ChatModel[], id: string) =>
  models.find((m) => m.id === id)?.name || id || 'the CLI’s default model';

/** What the reply that made a call runs on. A reply another device asked for may reach the chat later. */
const settingsOf = (starter: Conversation, { runId }: Pick<WorkflowCall, 'runId'>) =>
  starter.messages.find((m) => m.role === 'assistant' && m.runId === runId)?.settings ??
  starter.settings;

async function start(host: ChatHost, call: Call, starter: Conversation) {
  const { id } = call;
  const input = read('chat_start', call.input);
  // The call was answered to a window that went before it could say so.
  const already = host.conversation(id);
  if (already) return `The chat "${already.title}" (id ${id}) started.`;
  const own = settingsOf(starter, call);
  if (own.planMode)
    throw new Error(
      'This chat is in Plan mode, which changes nothing yet: start chats once its plan is approved.',
    );
  const self = host.self();
  const computers = host.computers();
  const computer = given(input.computer);
  const target = computer
    ? (computers.find((c) => c.environmentId === computer || c.computerId === computer) ??
      computers.find((c) => same(c.name, computer)))
    : undefined;
  if (computer && !target)
    throw new Error(
      `No computer is called ${computer}. There ${computers.length === 1 ? 'is' : 'are'} ${list(computers.map((c) => c.name))}.`,
    );
  const home: ChatLocation = starter.location ?? {
    computerId: self.computerId,
    environmentId: self.environmentId,
    path: '',
  };
  // Where this chat runs, whose paths its agent names.
  const homeEnvironment = home.executionEnvironmentId ?? home.environmentId;
  const where = target ?? computers.find((c) => c.environmentId === homeEnvironment);
  const atHome = !target || target.environmentId === homeEnvironment;
  const folder = input.folder?.trim();
  // This chat's folder, with the worktree it may be, else the one named, on the computer named.
  const shared = atHome && (folder === undefined || folder === home.path);
  const location: ChatLocation = shared
    ? { ...home }
    : {
        computerId: where?.computerId ?? home.computerId,
        environmentId: where?.environmentId ?? homeEnvironment,
        path: folder ?? '',
      };
  const place = where?.name ?? self.name;
  const provider = input.provider ?? own.provider;
  if (!host.connections(location, provider).length)
    throw new Error(
      `${place} has no ${providers[provider].name} account. chat_accounts lists the accounts of each computer.`,
    );
  // This chat's own model goes with its own provider; another starts as a new chat of it would.
  const base =
    provider === own.provider
      ? { model: own.model, reasoning: own.reasoning }
      : host.remembered(provider);
  const account = given(input.account);
  const connectionId = account
    ? findAccount(host, account, provider, location, place)
    : host.newAccount(
        provider,
        location,
        given(input.model) ?? base.model,
        provider === own.provider ? own.connectionId : undefined,
      );
  const chosen = await choose(host, provider, connectionId, base, input);
  const settings: ChatSettings = {
    provider,
    ...(connectionId ? { connectionId } : {}),
    ...chosen,
    instructions: input.separate ? '' : starterInstructions(starter),
  };
  refuse(host, settings, location, place);
  await host.start({
    id,
    title: input.title,
    location,
    ...(shared && starter.worktree ? { worktree: starter.worktree } : {}),
    settings,
    text: input.message,
    startedBy: {
      chatId: starter.id,
      runId: call.runId,
      ...(input.separate ? { apart: true as const } : {}),
    },
  });
  const { models } = await host.models(provider, connectionId);
  const name = accountName(host, connectionId);
  return [
    `Started the chat "${input.title}" (id ${id}) with ${providers[provider].name}, ${modelName(models, settings.model)}${settings.reasoning ? `, ${reasoningName(settings.reasoning)} reasoning` : ''}${name ? `, on the account ${name}` : ''}, ${location.path ? `in ${location.path}` : 'in a Standalone folder of its own'} on ${place}.`,
    input.separate
      ? 'It is listed among the user’s chats. chat_wait or chat_read reads its reply.'
      : host.neverWoken(starter.id)
        ? 'Nothing tells you of its end once your reply has ended: call chat_wait for its reply first.'
        : 'It shows under this chat. Its reply comes back to you as a message once both it and your reply have ended; to go on with it in this reply, call chat_wait once nothing else is left to do.',
  ].join(' ');
}

/** A chat in one line, as the list of an agent's chats gives it. */
function line(host: ChatHost, chat: Conversation) {
  const now = standing(chat);
  const reply = chat.messages.findLast((m) => m.role === 'assistant');
  const settings = reply?.settings ?? chat.settings;
  const state = {
    working: 'working',
    asking: 'waits for the user’s answer',
    idle: 'not started',
    complete: 'finished',
    error: 'failed',
    cancelled: 'stopped',
    limited: 'stopped at a usage limit',
  }[now];
  return `- "${chat.title}" (id ${chat.id}): ${state}, ${[
    providers[settings.provider].name,
    reply?.modelName || settings.model,
    accountName(host, settings.connectionId),
  ]
    .filter(Boolean)
    .join(', ')}`;
}

function readChat(host: ChatHost, starter: string, raw: unknown) {
  const input = read('chat_read', raw);
  const chat = given(input.chat);
  if (!chat) {
    const chats = startedChats(host, starter);
    return {
      text: chats.length
        ? `The chats you started:\n${chats.map((c) => line(host, c)).join('\n')}`
        : 'This chat started no other chat. chat_start starts one.',
      heard: [],
    };
  }
  const found = named(host, starter, chat);
  // What it read of one that ended needs no telling again.
  const heard = ['working', 'asking'].includes(standing(found)) ? [] : [found.id];
  if (!input.count) return { text: reportOf(host, found), heard };
  const messages = found.messages.slice(-input.count).map((m) => {
    const text = m.blocks
      .filter((b) => b.type === 'markdown')
      .map((b) => b.text)
      .join('\n\n')
      .trim();
    const who = m.role === 'assistant' ? 'Its agent' : m.senders ? 'A chat’s agent' : 'The user';
    return `${who}${m.status === 'running' ? ' (still writing)' : ''}:\n${text || '(nothing written)'}`;
  });
  return { text: `${line(host, found)}\n\n${messages.join('\n\n---\n\n')}`, heard };
}

async function accounts(host: ChatHost, call: Call, starter: Conversation) {
  const all = host.accounts();
  await host.freshUsage(all.filter((a) => a.ready).map((a) => a.connectionId));
  const own = settingsOf(starter, call).connectionId;
  const computers = host.computers();
  const limits = (connectionId: string, provider: ProviderId) => {
    const snapshot: UsageSnapshot | undefined = host.usage(connectionId, provider);
    const until = exhaustedUntil(snapshot, { provider, model: '' }, host.now());
    return {
      ...(until ? { atItsLimitUntil: clock(until) } : {}),
      // Claude's weekly limit of Fable alone too, which only a Fable chat runs into.
      limits: snapshot
        ? usageReport(
            snapshot,
            { provider, model: provider === 'claude' ? 'fable' : '' },
            host.now(),
          )
        : 'not read yet',
    };
  };
  // Each provider's models, as an account of it that can answer lists them.
  const models: Record<string, unknown> = {};
  for (const provider of providerIds) {
    const account =
      all.find((a) => a.connectionId === own && a.provider === provider) ??
      all.find((a) => a.provider === provider && a.ready);
    if (!account) continue;
    const { models: offered } = await host.models(provider, account.connectionId);
    models[provider] = offered
      .filter((m) => m.id)
      .map((m) => ({
        id: m.id,
        name: m.name,
        ...(m.levels.length ? { reasoning: m.levels } : {}),
      }));
  }
  return JSON.stringify(
    {
      accounts: all.map((a) => ({
        name: a.name,
        id: a.connectionId,
        provider: a.provider,
        computer: computers.find((c) => c.environmentId === a.environmentId)?.name,
        ...(a.connectionId === own ? { thisChat: true } : {}),
        ready: a.ready,
        ...(a.ready ? limits(a.connectionId, a.provider) : { detail: a.detail }),
      })),
      models,
      computers: computers.map((c) => ({
        name: c.name,
        id: c.environmentId,
        platform: c.platform,
        online: c.online ?? 'unknown',
        providers: c.providers,
        recentFolders: c.folders,
      })),
    },
    null,
    2,
  );
}

async function message(host: ChatHost, starter: Conversation, raw: unknown) {
  const input = read('chat_message', raw);
  const text = given(input.message) ?? given(input.text);
  if (!text) throw new Error('Write the message.');
  if (!startedChats(host, starter.id).length)
    throw new Error(
      `The chat "${input.chat}" is not replying now, so it cannot read messages. Only a chat you started with chat_start takes one while idle.`,
    );
  const chat = named(host, starter.id, input.chat);
  const now = standing(chat);
  if (now === 'working' || now === 'asking')
    throw new Error(
      `"${chat.title}" is replying on another computer, where it reads a message only once its reply has ended: wait for it with chat_wait, or stop it with chat_stop.`,
    );
  const { settings, location } = chat;
  const { provider } = settings;
  const environment = location && (location.executionEnvironmentId ?? location.environmentId);
  const place =
    host.computers().find((c) => c.environmentId === environment)?.name ?? host.self().name;
  const account = given(input.account);
  const connectionId =
    account && location
      ? findAccount(host, account, provider, location, place)
      : settings.connectionId;
  const chosen = await choose(host, provider, connectionId, settings, input);
  const next: ChatSettings = { ...settings, ...(connectionId ? { connectionId } : {}), ...chosen };
  refuse(host, next, location, place);
  await host.send(chat.id, text, starter, next);
  const name = connectionId !== settings.connectionId && accountName(host, connectionId);
  return `Sent: "${chat.title}" works on it now${name ? `, on the account ${name}` : ''}. ${
    chat.startedBy?.apart || host.neverWoken(starter.id)
      ? 'Read its reply with chat_wait.'
      : 'Its reply comes back to you as its first does.'
  }`;
}

/** What a call answered at once says, and the ended chats it told the agent about. */
export type ChatAnswer = { text: string; heard: string[] };
/**
 * Answers a call of the agent of `starter`, but for a wait (`waitedChats`). The call's id is the
 * id of the chat it starts: one a reloaded window takes up again never starts it twice.
 */
export async function chatCall(
  host: ChatHost,
  tool: Exclude<ChatTool, 'chat_wait'>,
  call: Call,
  starter: Conversation,
): Promise<ChatAnswer> {
  switch (tool) {
    case 'chat_start':
      return { text: await start(host, call, starter), heard: [] };
    case 'chat_read':
      return readChat(host, starter.id, call.input);
    case 'chat_stop': {
      const chat = named(host, starter.id, read('chat_stop', call.input).chat);
      if (!['working', 'asking'].includes(standing(chat)))
        return { text: `"${chat.title}" is not replying now.`, heard: [] };
      await host.stop(chat.id);
      return { text: `Stopped "${chat.title}".`, heard: [chat.id] };
    }
    case 'chat_accounts':
      return { text: await accounts(host, call, starter), heard: [] };
    case 'chat_message':
      return { text: await message(host, starter, call.input), heard: [] };
  }
}

/**
 * The chats a chat_wait waits for: those it names, else every one still at work and every one whose
 * reply the agent has not heard (`unheard`). Nothing to wait for is said at once.
 */
export function waitedChats(
  host: ChatHost,
  raw: unknown,
  starter: string,
  unheard: (id: string) => boolean,
): string[] {
  const { chats } = read('chat_wait', raw);
  if (chats?.length) return [...new Set(chats.map((chat) => named(host, starter, chat).id))];
  const started = startedChats(host, starter);
  const waited = started.filter(
    (c) => ['working', 'asking'].includes(standing(c)) || unheard(c.id),
  );
  if (!waited.length)
    throw new Error(
      started.length
        ? 'No chat you started works now, and you have heard from each. chat_read reads one again.'
        : 'This chat started no other chat. chat_start starts one.',
    );
  return waited.map((c) => c.id);
}
