// The relay keeps each conversation in a file of its own (relay/saved-state.ts).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  utimesSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { savedState, type RelayState } from '../../relay/saved-state.ts';
import { createRelay } from '../../relay/server.ts';
import { runningReplies } from '../../scripts/vps/update.ts';
import { emptyShared } from './sync';

type Chat = RelayState['workspace']['conversations'][number];
const minute = 60_000;
let directory: string;
let time: number;
const cleanup: (() => unknown)[] = [];
beforeEach(() => {
  directory = mkdtempSync(join(tmpdir(), 'studio-saved-state-'));
  time = Date.now();
  cleanup.push(() => rmSync(directory, { recursive: true, force: true }));
});
afterEach(async () => {
  for (const close of cleanup.splice(0).reverse()) await close();
});

const open = (from = directory) => savedState(from, () => time);
const file = (chat: Chat | string, from = directory) =>
  join(from, 'chats', `${typeof chat === 'string' ? chat : chat.id}.json`);
const chatFiles = () => readdirSync(join(directory, 'chats')).sort();
const list = (from = directory) => JSON.parse(readFileSync(join(from, 'workspace.json'), 'utf8'));
const message = (text: string, status: 'complete' | 'running' = 'complete') => ({
  id: crypto.randomUUID(),
  role: 'assistant' as const,
  blocks: [{ type: 'markdown' as const, text }],
  status,
  createdAt: '2026-12-07',
});
const chat = (title: string, messages: Chat['messages'] = [message(title)]): Chat => ({
  id: crypto.randomUUID(),
  title,
  createdAt: '2026-12-07',
  updatedAt: '2026-12-07',
  settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
  messages,
});
const first = (chats: Chat[]): RelayState => ({
  instanceId: crypto.randomUUID(),
  version: 2,
  revision: 1,
  workspace: { ...emptyShared(), conversations: chats },
  chatRevisions: Object.fromEntries(chats.map(({ id }) => [id, 1])),
  metaRevision: 1,
});
/** The state after a device changed, added or removed conversations. */
const next = (state: RelayState, changed: Chat[], gone: Chat[] = []): RelayState => {
  const revision = state.revision + 1;
  const ids = new Set(gone.map(({ id }) => id));
  const conversations = state.workspace.conversations.filter(({ id }) => !ids.has(id));
  const chatRevisions = { ...state.chatRevisions };
  for (const id of ids) delete chatRevisions[id];
  for (const chat of changed) {
    const at = conversations.findIndex(({ id }) => id === chat.id);
    if (at < 0) conversations.push(chat);
    else conversations[at] = chat;
    chatRevisions[chat.id] = revision;
  }
  return { ...state, revision, chatRevisions, workspace: { ...state.workspace, conversations } };
};
const renamed = (chat: Chat, title: string): Chat => ({ ...chat, title });
const titles = (state?: RelayState) => state?.workspace.conversations.map(({ title }) => title);

describe('what a save writes', () => {
  it('writes the conversations that changed and no others', () => {
    const [a, b, c] = ['A', 'B', 'C'].map((title) => chat(title));
    const saved = open();
    expect(saved.read()).toBeUndefined();
    let state = first([a, b, c]);
    saved.save(state);
    expect(chatFiles()).toEqual([a, b, c].map(({ id }) => `${id}.json`).sort());
    /** The files written by the saves since it was last asked. */
    const old = new Date('2026-01-01');
    const written = () => {
      const paths = ['workspace.json', ...chatFiles().map((name) => join('chats', name))];
      const fresh = paths.filter((path) => statSync(join(directory, path)).mtime > old);
      for (const path of paths) utimesSync(join(directory, path), old, old);
      return fresh.map((path) => path.replaceAll('\\', '/')).sort();
    };
    written();
    const b2 = renamed(b, 'B2');
    saved.save((state = next(state, [b2])));
    expect(written()).toEqual([`chats/${b.id}.json`, 'workspace.json']);
    // Everything else alone.
    state = { ...state, revision: 3, metaRevision: 3 };
    saved.save(state);
    expect(written()).toEqual(['workspace.json']);
    // After a start, too.
    const again = open();
    const read = again.read()!;
    expect(read).toEqual({ state, whole: false });
    const d = chat('D');
    again.save((state = next(read.state, [d], [a])));
    expect(written()).toEqual([`chats/${d.id}.json`, 'workspace.json']);
    expect(titles(open().read()!.state)).toEqual(['B2', 'C', 'D']);
    expect(open().read()!.state).toEqual(state);
  });

  it('names the conversations in its list and holds none of them there', () => {
    const [a, b] = [chat('Private title A'), chat('Private title B')];
    open().save(first([a, b]));
    const text = readFileSync(join(directory, 'workspace.json'), 'utf8');
    // Releases up to 1.5.0 read versions 1 and 2, and refuse another without writing over it.
    expect(text.startsWith('{"version":3,')).toBe(true);
    expect(text).not.toContain('Private title');
    expect(list().chats).toEqual({ [a.id]: 1, [b.id]: 1 });
    if (process.platform !== 'win32') {
      expect(statSync(file(a)).mode & 0o777).toBe(0o600);
      expect(statSync(join(directory, 'chats')).mode & 0o777).toBe(0o700);
    }
  });

  it('keeps the file of a conversation that was removed until no copy can need it', () => {
    const [a, b] = [chat('A'), chat('B')];
    const saved = open();
    let state = first([a, b]);
    saved.save(state);
    saved.save((state = next(state, [], [a, b])));
    time += 9 * minute;
    saved.tidy();
    expect(chatFiles()).toHaveLength(2);
    // One comes back meanwhile, as an edit that a device made does.
    saved.save((state = next(state, [renamed(b, 'B again')])));
    time += 2 * minute;
    saved.tidy();
    expect(chatFiles()).toEqual([`${b.id}.json`]);
    time += 60 * minute;
    saved.tidy();
    expect(titles(open().read()!.state)).toEqual(['B again']);
    // A start finds what it left.
    saved.save((state = next(state, [], [b])));
    expect(chatFiles()).toHaveLength(1);
    expect(titles(open().read()!.state)).toEqual([]);
    expect(chatFiles()).toEqual([]);
  });

  it('tells the VPS updater how many replies run', () => {
    const idle = chat('Idle');
    const busy = chat('Busy', [
      message('Done'),
      message('One', 'running'),
      message('Two', 'running'),
    ]);
    const member = join(directory, 'workspaces', crypto.randomUUID());
    mkdirSync(member, { recursive: true });
    const saved = open();
    let state = first([idle, busy]);
    saved.save(state);
    open(member).save(first([chat('Theirs', [message('Three', 'running')])]));
    expect(runningReplies(directory)).toBe(3);
    const ended = renamed(busy, 'Ended');
    ended.messages = busy.messages.map((m) => ({ ...m, status: 'complete' as const }));
    saved.save((state = next(state, [ended])));
    expect(runningReplies(directory)).toBe(1);
  });
});

describe('a workspace.json that holds its conversations', () => {
  const whole = (version: 1 | 2, chats: Chat[]) => {
    const { version: _, chatRevisions, metaRevision, ...state } = first(chats);
    return {
      ...state,
      version,
      revision: 7,
      ...(version === 2 ? { chatRevisions, metaRevision: 5 } : {}),
    };
  };

  it('gives each conversation a file with the next save', () => {
    const chats = [chat('A'), chat('B', [message('Reply', 'running')])];
    for (const version of [1, 2] as const) {
      const from = join(directory, String(version));
      mkdirSync(from);
      const before = whole(version, chats);
      writeFileSync(join(from, 'workspace.json'), JSON.stringify(before));
      const saved = open(from);
      const { state, whole: was } = saved.read()!;
      expect(was).toBe(true);
      expect(state).toEqual({
        instanceId: before.instanceId,
        version: 2,
        revision: 7,
        workspace: before.workspace,
        // A file from before these revisions holds nothing older than its own.
        chatRevisions: Object.fromEntries(chats.map(({ id }) => [id, version === 2 ? 1 : 7])),
        metaRevision: version === 2 ? 5 : 7,
      });
      expect(existsSync(join(from, 'chats'))).toBe(false);
      expect(runningReplies(from)).toBe(1);
      saved.save(state);
      expect(open(from).read()).toEqual({ state, whole: false });
      expect(runningReplies(from)).toBe(1);
      // None of them was just added.
      expect(list(from).added).toBeUndefined();
    }
  });

  it('reads one laid out by hand, and one whose revisions leave a conversation out', () => {
    const chats = [chat('A'), chat('B')];
    const { chatRevisions, ...rest } = whole(2, chats) as RelayState;
    const value = { ...rest, chatRevisions: { [chats[0].id]: chatRevisions[chats[0].id] } };
    const text = JSON.stringify(value, null, 2);
    for (const same of [text, text.replace('"conversations"', String.raw`"\u0063onversations"`)]) {
      writeFileSync(join(directory, 'workspace.json'), same);
      const { state } = open().read()!;
      expect(titles(state)).toEqual(['A', 'B']);
      expect(state.chatRevisions).toEqual({ [chats[0].id]: 1, [chats[1].id]: 7 });
    }
  });

  it('goes on from a first save that was cut short', () => {
    const chats = [chat('A'), chat('B')];
    const text = JSON.stringify(whole(2, chats));
    writeFileSync(join(directory, 'workspace.json'), text);
    mkdirSync(join(directory, 'chats'));
    writeFileSync(file(chats[0]), '{"revision":1,"conv');
    const saved = open();
    const { state, whole: was } = saved.read()!;
    expect(was).toBe(true);
    expect(readFileSync(join(directory, 'workspace.json'), 'utf8')).toBe(text);
    saved.save(state);
    expect(open().read()).toEqual({ state, whole: false });
  });
});

describe('a save that was cut short or failed', () => {
  it('leaves conversations newer than the list, which stand', () => {
    const [a, b] = [chat('A'), chat('B')];
    const saved = open();
    const state = first([a, b]);
    saved.save(state);
    const before = readFileSync(join(directory, 'workspace.json'));
    // A device changed one and added another, and the relay ended before its list was saved.
    const later = next(state, [renamed(a, 'A2'), chat('C')]);
    saved.save(later);
    writeFileSync(join(directory, 'workspace.json'), before);
    writeFileSync(`${file(b)}.tmp`, '{"revision":2,"conv');
    const read = open().read()!.state;
    expect(titles(read)).toEqual(['A2', 'B']);
    expect(read.revision).toBe(2);
    expect(read.chatRevisions).toEqual({ [a.id]: 2, [b.id]: 1 });
    expect(chatFiles()).toEqual([a, b].map(({ id }) => `${id}.json`).sort());
  });

  it('changes nothing the relay holds, and the next one writes what it holds', () => {
    const [a, b] = [chat('A'), chat('B')];
    const saved = open();
    let state = first([a, b]);
    saved.save(state);
    // Its list cannot be written, after a conversation was.
    mkdirSync(join(directory, 'workspace.json.tmp'));
    expect(() => saved.save(next(state, [renamed(a, 'Never')]))).toThrow();
    rmSync(join(directory, 'workspace.json.tmp'), { recursive: true });
    expect(list().revision).toBe(1);
    // The next is about another conversation.
    saved.save((state = next(state, [renamed(b, 'B2')])));
    expect(open().read()).toEqual({ state, whole: false });
    expect(titles(state)).toEqual(['A', 'B2']);
    // One of two whose conversation cannot be written leaves the list, and nothing unfinished.
    const c = chat('C');
    mkdirSync(file(c));
    const later = next(state, [renamed(a, 'A3'), c]);
    expect(() => saved.save(later)).toThrow();
    expect(chatFiles().filter((name) => name.endsWith('.tmp'))).toEqual([]);
    expect(list().revision).toBe(2);
    // The same once more.
    rmSync(file(c), { recursive: true });
    saved.save(later);
    expect(open().read()).toEqual({ state: later, whole: false });
  });

  it('leaves nothing of a conversation the list never named, and keeps other files', () => {
    const a = chat('A');
    open().save(first([a]));
    const stray = crypto.randomUUID();
    for (const name of [
      `${stray}.json`,
      `${stray}.json.tmp`,
      'notes.json',
      'README',
      `${stray}.txt`,
    ])
      writeFileSync(join(directory, 'chats', name), '{');
    expect(titles(open().read()!.state)).toEqual(['A']);
    const kept = [`${a.id}.json`, 'notes.json', 'README', `${stray}.txt`];
    expect(chatFiles()).toEqual([...kept].sort());
    // One that cannot be removed keeps no relay from starting.
    mkdirSync(join(directory, 'chats', `${stray}.json`));
    expect(titles(open().read()!.state)).toEqual(['A']);
  });
});

describe('files that were lost', () => {
  const unread = (from = directory) => {
    const names = () =>
      readdirSync(from, { recursive: true })
        .map(String)
        .filter((name) => !/workspaces|sessions|web-push/.test(name))
        .sort();
    const before = names();
    expect(() => open(from).read()).toThrow();
    // Through the relay: it does not start, and preserves what is there.
    const token = 'synthetic-saved-state-pairing-key-'.repeat(2);
    expect(() => createRelay({ token, directory: from })).toThrow('preserved');
    expect(names()).toEqual(before);
  };

  it('keep the relay from starting, since every device would delete what they held', () => {
    const [a, b] = [chat('A'), chat('B')];
    const saved = open();
    let state = first([a, b]);
    saved.save(state);
    // Long after they were added.
    time += 11 * minute;
    saved.save((state = { ...state, revision: 2 }));
    expect(list().added).toBeUndefined();
    const text = readFileSync(file(a));
    for (const damage of ['{', '{}', '[]', '', text.toString().replace(a.id, b.id)]) {
      writeFileSync(file(a), damage);
      writeFileSync(join(directory, 'chats', `${crypto.randomUUID()}.json`), '{');
      unread();
    }
    rmSync(file(a));
    unread();
    rmSync(join(directory, 'chats'), { recursive: true });
    unread();
    // Put back, they are there again.
    mkdirSync(join(directory, 'chats'));
    for (const chat of [a, b])
      writeFileSync(file(chat), JSON.stringify({ revision: 1, conversation: chat }));
    expect(open().read()!.state).toEqual(state);
  });

  it('include the list: conversations without it are no new workspace', () => {
    const a = chat('A');
    open().save(first([a]));
    rmSync(join(directory, 'workspace.json'));
    unread();
    // A folder without conversations is one.
    rmSync(file(a));
    expect(open().read()).toBeUndefined();
  });
});

describe('a copy made while the relay saves', () => {
  /** Copies the files in the order given, with a device's changes after each. */
  const copied = (order: ('workspace.json' | 'chats')[], meanwhile: () => void) => {
    const to = join(directory, 'copy');
    mkdirSync(to);
    for (const name of order) {
      cpSync(join(directory, name), join(to, name), { recursive: true });
      meanwhile();
    }
    return open(to).read()!.state;
  };

  for (const order of [
    ['workspace.json', 'chats'],
    ['chats', 'workspace.json'],
  ] as ('workspace.json' | 'chats')[][])
    it(`can be read, ${order.join(' before ')}`, () => {
      const [a, b, c] = ['A', 'B', 'C'].map((title) => chat(title));
      const saved = open();
      let state = first([a, b, c]);
      saved.save(state);
      time += 60 * minute;
      let turn = 0;
      const read = copied(order, () => {
        turn++;
        // One changes, one goes and one comes.
        saved.save((state = next(state, [renamed(a, `A${turn}`), chat(`New ${turn}`)], [b])));
        saved.tidy();
      });
      const found = titles(read)!;
      // Every conversation there all along, whole, whichever save it is from.
      expect(found).toContain('C');
      expect(found.filter((title) => /^A/.test(title))).toHaveLength(1);
      expect(read.revision).toBeGreaterThan(0);
    });
});

describe('the relay', () => {
  const token = 'synthetic-saved-state-pairing-key-'.repeat(2);
  async function start(from = directory) {
    const server = createRelay({ token, directory: from, now: () => time });
    await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
    const stop = async () => {
      server.closeAllConnections();
      await new Promise<void>((done) => server.close(() => done()));
    };
    cleanup.push(stop);
    const { port } = server.address() as { port: number };
    const call = async (method: string, path: string, body?: unknown) => {
      const response = await fetch(`http://127.0.0.1:${port}/v1/${path}`, {
        method,
        headers: {
          authorization: `Bearer ${token}`,
          'x-environment-id': crypto.randomUUID(),
          'x-studio-images': '1',
          'content-type': 'application/json',
        },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
      return { status: response.status, body: (await response.json()) as any };
    };
    return { call, stop };
  }

  it('holds after a restart what it held before', async () => {
    const [a, b, c] = ['A', 'B', 'C'].map((title) => chat(title));
    let relay = await start();
    expect((await relay.call('POST', 'state/patch', { revision: 0, upsert: [a, b] })).status).toBe(
      200,
    );
    const meta = { fleet: { ...emptyShared().fleet }, claudeInstructions: 'Be brief.' };
    const all = { revision: 1, meta, upsert: [renamed(a, 'A2'), c], remove: [b.id] };
    expect((await relay.call('POST', 'state/patch', all)).status).toBe(200);
    // A whole upload that changes one of them, as earlier apps send.
    const { workspace } = (await relay.call('GET', 'state')).body;
    workspace.conversations[1].title = 'C2';
    const a2 = statSync(file(a)).mtimeMs;
    expect((await relay.call('PUT', 'state', { revision: 2, workspace })).status).toBe(200);
    expect(statSync(file(a)).mtimeMs).toBe(a2);
    const read = async () => ({
      state: (await relay.call('GET', 'state')).body,
      manifest: (await relay.call('GET', 'state/manifest')).body,
    });
    const before = await read();
    expect(titles(before.state)).toEqual(['A2', 'C2']);
    expect(before.manifest.chats).toEqual({ [a.id]: 2, [c.id]: 3 });
    await relay.stop();
    relay = await start();
    expect(await read()).toEqual(before);
    // And goes on from there.
    expect((await relay.call('POST', 'state/patch', { revision: 2, upsert: [b] })).status).toBe(
      409,
    );
    expect((await relay.call('POST', 'state/patch', { revision: 3, upsert: [b] })).status).toBe(
      200,
    );
    expect(titles((await relay.call('GET', 'state')).body)).toEqual(['A2', 'C2', 'B']);
  });

  it('gives the conversations of earlier releases files as it starts', async () => {
    const chats = [chat('A'), chat('B')];
    const before = { ...first(chats), revision: 9 };
    writeFileSync(join(directory, 'workspace.json'), JSON.stringify(before));
    const relay = await start();
    expect(chatFiles()).toEqual(chats.map(({ id }) => `${id}.json`).sort());
    expect((await relay.call('GET', 'state')).body).toEqual({ ...before, workspaceId: 'owner' });
  });

  it('takes a device on from an upload it ended before answering', async () => {
    const [a, b] = [chat('A'), chat('B')];
    let relay = await start();
    expect((await relay.call('POST', 'state/patch', { revision: 0, upsert: [a, b] })).status).toBe(
      200,
    );
    const before = readFileSync(join(directory, 'workspace.json'));
    const upload = { revision: 1, upsert: [renamed(a, 'A2')] };
    expect((await relay.call('POST', 'state/patch', upload)).status).toBe(200);
    await relay.stop();
    // As if it had ended between the conversation and the list.
    writeFileSync(join(directory, 'workspace.json'), before);
    relay = await start();
    // The device, which heard nothing, sends it again, and is told what moved.
    const refused = await relay.call('POST', 'state/patch', upload);
    expect(refused.status).toBe(409);
    expect(refused.body).toMatchObject({ revision: 2, chats: { [a.id]: 2, [b.id]: 1 } });
    const { chats } = (await relay.call('POST', 'state/chats', { ids: [a.id] })).body;
    expect(chats).toEqual(upload.upsert);
    expect((await relay.call('POST', 'state/patch', { ...upload, revision: 2 })).status).toBe(200);
  });

  it('forgets a conversation’s file some minutes after it was removed', async () => {
    const [a, b] = [chat('A'), chat('B')];
    const relay = await start();
    await relay.call('POST', 'state/patch', { revision: 0, upsert: [a, b] });
    await relay.call('POST', 'state/patch', { revision: 1, remove: [a.id] });
    expect(chatFiles()).toHaveLength(2);
    time += 11 * minute;
    await relay.call('GET', 'state/revision');
    expect(chatFiles()).toEqual([`${b.id}.json`]);
  });
});
