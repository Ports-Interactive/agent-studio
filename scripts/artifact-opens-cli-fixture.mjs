// The Claude Code and the Codex of scripts/artifact-opens-native-smoke.mjs, which puts this module
// on the app's PATH as both: no login, no network and no model. It answers what Agent Studio asks
// of either CLI, and its reply to a message holding [steps:report] does what the check writes to
// STUDIO_FIXTURE/report/1.json, 2.json and so on, until one of them ends it. One that ends it
// `parked` leaves Claude Code going on by itself with the steps after it, as
// scripts/monitored-chats-native-smoke.mjs needs.
import { randomUUID } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';

const args = process.argv.slice(2);
const emit = (value) => process.stdout.write(`${JSON.stringify(value)}\n`);
const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
const hence = (hours) => new Date(Date.now() + hours * 3_600_000);

/** What the check has the reply to `message` do, one step at a time. */
async function* steps(message) {
  const name = [...JSON.stringify(message).matchAll(/\[steps:([a-z]+)\]/g)].at(-1)?.[1];
  if (!name) return yield { end: 'Nothing to do.' };
  for (let n = 1; ; n++) {
    const file = join(process.env.STUDIO_FIXTURE, name, `${n}.json`);
    while (!existsSync(file)) await new Promise((resolve) => setTimeout(resolve, 30));
    yield JSON.parse(readFileSync(file, 'utf8'));
  }
}

export async function claude() {
  if (args.includes('--version')) return console.log('2.1.340 (Claude Code)');
  if (args[0] === 'auth')
    return console.log(JSON.stringify({ loggedIn: true, email: 'qa@example.com' }));
  // Its plugins, MCP servers and updates: none.
  if (!args[0]?.startsWith('-')) return console.log('[]');
  const session = option('--session-id') ?? option('--resume') ?? randomUUID();
  const model = 'claude-opus-5-5';
  const usage = { input_tokens: 2400, output_tokens: 120 };
  const limit = (utilization, hours) => ({ utilization, resets_at: hence(hours).toISOString() });
  const answers = {
    get_context_usage: { model },
    get_usage: {
      rate_limits_available: true,
      rate_limits: { five_hour: limit(12, 3), seven_day: limit(31, 90) },
    },
  };
  const line = (value) =>
    emit({ session_id: session, uuid: randomUUID(), parent_tool_use_id: null, ...value });
  const says = (content) =>
    line({
      type: 'assistant',
      message: { id: `msg_${randomUUID()}`, role: 'assistant', model, content: [content], usage },
    });
  const replay = ({ uuid, message }) => line({ type: 'user', uuid, isReplay: true, message });
  let running = false;
  async function reply(input) {
    running = true;
    line({ type: 'system', subtype: 'init', model, permissionMode: 'bypassPermissions' });
    replay(input);
    // A title, which no conversation keeps.
    const work = args.includes('--no-session-persistence')
      ? [{ end: 'Artifacts in a worktree' }]
      : steps(input.message);
    for await (const step of work) {
      for (const value of step.lines ?? []) line(value);
      if (step.say) says({ type: 'text', text: step.say });
      if (step.publish) {
        const id = `toolu_${randomUUID()}`;
        const { path } = step.publish;
        says({ type: 'tool_use', id, name: 'Artifact', input: { file_path: path } });
        const content = [{ type: 'tool_result', tool_use_id: id, content: 'Published' }];
        line({ type: 'user', message: { role: 'user', content }, tool_use_result: step.publish });
      }
      if (step.end) {
        says({ type: 'text', text: step.end });
        line({ type: 'result', subtype: 'success', num_turns: 1, result: step.end, usage });
        if (!step.parked) break;
        running = false;
      }
    }
    running = false;
  }
  for await (const text of createInterface({ input: process.stdin })) {
    const input = JSON.parse(text);
    if (input.type === 'control_request') {
      const response = answers[input.request.subtype] ?? {};
      const { request_id } = input;
      emit({ type: 'control_response', response: { subtype: 'success', request_id, response } });
    } else if (input.type === 'user' && input.shouldQuery !== false) {
      // A message sent while it replies joins the reply.
      if (running) replay(input);
      else void reply(input);
    }
  }
  process.exit(0);
}

export async function codex() {
  if (args.includes('--version')) return console.log('codex-cli 0.170.0');
  if (args[0] === 'login') return console.log('Logged in using ChatGPT');
  const lines = createInterface({ input: process.stdin });
  if (!args.includes('app-server')) {
    for await (const line of lines) void line;
    const text = 'A page from Codex';
    return emit({ type: 'item.completed', item: { id: 'title', type: 'agent_message', text } });
  }
  const threadId = randomUUID();
  const model = 'gpt-6-sol';
  const reasoningEffort = 'medium';
  const thread = { thread: { id: threadId }, model, reasoningEffort };
  const limit = (usedPercent, windowDurationMins, hours) => ({
    usedPercent,
    windowDurationMins,
    resetsAt: Math.floor(hence(hours) / 1000),
  });
  const answers = {
    initialize: {},
    'config/read': { config: {} },
    'model/list': {
      data: [
        {
          model,
          displayName: 'GPT-6 Sol',
          isDefault: true,
          defaultReasoningEffort: reasoningEffort,
          supportedReasoningEfforts: [{ reasoningEffort }],
        },
      ],
    },
    'thread/start': thread,
    'thread/resume': thread,
    'account/rateLimits/read': {
      rateLimits: { primary: limit(20, 300, 3), secondary: limit(44, 10080, 90) },
    },
  };
  const notify = (method, params) => emit({ method, params: { threadId, ...params } });
  const calls = new Map();
  async function reply(turnId, input) {
    notify('turn/started', { turn: { id: turnId } });
    for await (const step of steps(input)) {
      if (step.show) {
        const id = randomUUID();
        const call = { callId: id, tool: 'show_artifact', namespace: null, arguments: step.show };
        emit({ id, method: 'item/tool/call', params: { threadId, turnId, ...call } });
        await new Promise((resolve) => calls.set(id, resolve));
      }
      if (step.end) {
        const item = { id: randomUUID(), type: 'agentMessage', phase: 'final_answer' };
        notify('item/completed', { turnId, item: { ...item, text: step.end } });
        notify('turn/completed', { turn: { id: turnId, status: 'completed' } });
        break;
      }
    }
  }
  for await (const line of lines) {
    const { id, method, params } = JSON.parse(line);
    if (!method) calls.get(id)?.();
    else if (method === 'turn/start') {
      const turn = { id: randomUUID() };
      emit({ id, result: { turn } });
      void reply(turn.id, params.input);
    } else if (id !== undefined)
      emit(
        answers[method]
          ? { id, result: answers[method] }
          : { id, error: { code: -32601, message: 'Not supported' } },
      );
  }
  process.exit(0);
}
