// Chats name the pieces of their work and pages, which the relay keeps once (relay/pieces.ts).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { createHash } from 'node:crypto';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { canonical, cutChat } from '../../relay/pieces.ts';
import { pushService } from '../../relay/push.ts';
import { createRelay } from '../../relay/server.ts';
import { lightChat } from './light-chats';
import {
  MissingPiece,
  isPiece,
  namesOf,
  readNaming,
  wholeChat,
  type NamingChat,
  type NamingMessage,
  type Piece,
} from './pieces';
import type { Conversation, Message } from './domain';
import { emptyShared, sharedChatSchema } from './sync';

const sha256 = (text: string) => createHash('sha256').update(text).digest('hex');
const at = '2027-01-01T12:00:00.000Z';
const uuid = (n: number) => `a0000000-0000-4000-8000-${String(n).padStart(12, '0')}`;

/** What a case is made of: a block of so many letters or an answer, edits and pages of so many letters. */
type Made = {
  status?: Message['status'];
  blocks?: (number | string)[];
  edits?: number[];
  pages?: number[];
};
const letters = (count: number, from = 0) =>
  Array.from({ length: count }, (_, i) => String.fromCharCode(97 + ((from + i) % 26))).join('');
/** A reply as a case describes it. The core builds the same one (relay_sync/pieces.rs). */
const reply = (made: Made, id = uuid(2)): Message =>
  ({
    id,
    role: 'assistant',
    blocks: (made.blocks ?? []).map((block, index) =>
      typeof block === 'string'
        ? { type: 'markdown', text: block }
        : { type: 'activity', text: letters(block, index), order: index },
    ),
    status: made.status ?? 'complete',
    createdAt: at,
    ...(made.edits
      ? {
          fileChanges: {
            revision: 1,
            edits: made.edits.map((size, index) => ({
              id: `edit-${index}`,
              files: [{ path: letters(size, index), kind: 'modified' }],
            })),
          },
        }
      : {}),
    ...(made.pages
      ? {
          artifacts: made.pages.map((size, index) => ({
            id: `page-${index}`,
            revision: 1,
            title: 'A page',
            language: 'html',
            source: letters(size, index),
          })),
        }
      : {}),
  }) as Message;
const asked: Message = {
  id: uuid(1),
  role: 'user',
  blocks: [{ type: 'markdown', text: 'Go on.' }],
  status: 'complete',
  createdAt: at,
};
const chat = (...messages: Message[]): Conversation => ({
  id: uuid(0),
  title: 'A chat',
  createdAt: at,
  updatedAt: at,
  settings: { provider: 'codex', model: '', reasoning: '', instructions: '' },
  messages: [asked, ...messages],
});
/** A chat cut into pieces as the relay cuts it, and the pieces. */
function cut(whole: NamingChat, ...copies: NamingChat[]) {
  const pieces = new Map<string, string>();
  const named = cutChat(whole, copies, (hash, text) => void pieces.set(hash, text));
  return {
    named,
    pieces,
    read: (hash: string) => pieces.has(hash) && JSON.parse(pieces.get(hash)!),
  };
}
/** How a message has its work: what it names, by the blocks it stands for, and what it holds itself. */
const shape = ({ blocks }: NamingMessage) =>
  blocks.map((block) => (isPiece(block) ? block.count : block.type));

describe('cutting a chat into pieces', () => {
  it('writes the same data as the same text, whatever the order of its fields', () => {
    expect(canonical({ b: [1, { d: undefined, c: null }], a: 'é\n\u2028"\\\u001f' })).toBe(
      '{"a":"é\\n\u2028\\"\\\\\\u001f","b":[1,{"c":null}]}',
    );
    expect(canonical([1.0, -0, 1e21, 1e-7, 0.1, 123456789012345680000])).toBe(
      '[1,0,1e+21,1e-7,0.1,123456789012345680000]',
    );
    // By UTF-16 units, where an emoji comes before what Unicode counts before it.
    expect(canonical({ '\uff61': 1, '\u{1f600}': 2 })).toBe('{"\u{1f600}":2,"\uff61":1}');
  });

  it('names a run of work once it is long, and keeps answers, short runs and an open end', () => {
    const work = (...blocks: (number | string)[]) =>
      shape(cut(chat(reply({ blocks }))).named.messages[1]);
    expect(work(40_000, 40_000, 40_000, 'Done.')).toEqual([2, 1, 'markdown']);
    expect(work(100, 'So far.', 3000, 'Done.')).toEqual(['activity', 'markdown', 1, 'markdown']);
    const open = (...blocks: (number | string)[]) =>
      shape(cut(chat(reply({ status: 'running', blocks }))).named.messages[1]);
    expect(open(40_000, 40_000, 40_000)).toEqual([2, 'activity']);
    expect(open(3000, 'So far.', 3000)).toEqual([1, 'markdown', 'activity']);
    // However short its runs are, a chat is small beside what was done in it.
    const often = chat(
      reply({ blocks: Array.from({ length: 1000 }, (_, n) => (n % 2 ? 'So far.' : 1300)) }),
    );
    expect(JSON.stringify(often).length).toBeGreaterThan(650_000);
    expect(JSON.stringify(cut(often).named).length).toBeLessThan(80_000);
  });

  it('names edits and pages too, those a rewind took out included, and comes back whole', () => {
    const made = reply({ blocks: [70_000, 'Done.'], edits: [30_000, 40_000, 9], pages: [5000, 9] });
    const whole: Conversation = {
      ...chat(made),
      rewind: { removed: [reply({ blocks: [3000] }, uuid(3))], createdAt: at },
    };
    const { named, pieces, read } = cut(whole);
    const message = named.messages[1];
    expect(message.fileChanges!.edits.map(isPiece)).toEqual([true, false]);
    expect(message.artifacts!.map(({ source }) => isPiece(source))).toEqual([true, false]);
    expect(shape(named.rewind!.removed[0])).toEqual([1]);
    for (const { piece, bytes } of namesOf(named)) {
      expect(sha256(pieces.get(piece)!)).toBe(piece);
      expect(Buffer.byteLength(pieces.get(piece)!)).toBe(bytes);
    }
    expect(wholeChat(named, read)).toEqual(whole);
    // What was asked names nothing and stays the object it is.
    expect(named.messages[0]).toBe(whole.messages[0]);
    expect(() => wholeChat(named, () => undefined)).toThrow(MissingPiece);
    // Cut once more it is as it was, and one that names nothing is its own.
    expect(cut(named).named).toBe(named);
    const short = chat(reply({ blocks: ['Hi.'] }));
    expect(cut(short).named).toBe(short);
  });

  it('cuts only the piece in which something changed, and those after it stand', () => {
    const blocks = Array.from({ length: 40 }, () => 10_000);
    const before = cut(chat(reply({ status: 'running', blocks }))).named;
    const names = [...namesOf(before)].map(({ piece }) => piece);
    expect(names.length).toBeGreaterThan(4);
    // A command that had gone on since an early piece ends, and a new one begins.
    const whole = chat(reply({ status: 'running', blocks: [...blocks, 500] }));
    whole.messages[1].blocks[9] = { type: 'activity', text: 'It ended at last.', order: 9 };
    const after = cut(whole, before);
    const now = [...namesOf(after.named)].map(({ piece }) => piece);
    expect(now).toHaveLength(names.length);
    expect(now.filter((name) => !names.includes(name))).toHaveLength(1);
    // Without the copy everything after it would have moved.
    expect(
      [...namesOf(cut(whole).named)].filter(({ piece }) => !names.includes(piece)).length,
    ).toBe(names.length - 1);
  });

  it('names the same data as a copy does, by whatever rule that one was cut', () => {
    const whole = chat(
      reply({ blocks: [3000, 3000, 3000, 'Done.', 100], pages: [3000], edits: [3000] }),
    );
    const [first, second, third, ...rest] = whole.messages[1].blocks;
    const piece = (value: unknown, count: number): Piece => ({
      piece: sha256(canonical(value)),
      count,
      bytes: canonical(value).length,
    });
    const copy: NamingChat = {
      ...whole,
      messages: [
        whole.messages[0],
        { ...whole.messages[1], blocks: [piece([first], 1), piece([second, third], 2), ...rest] },
      ],
    };
    expect(cut(whole, copy).named.messages[1]).toBe(copy.messages[1]);
    // So it is where the copy names nothing. Another text of the same length is another piece.
    expect(cut(whole, whole).named).toBe(whole);
    const changed = structuredClone(whole);
    (changed.messages[1].blocks[2] as { text: string }).text = 'z'.repeat(3000);
    const named = cut(changed, copy).named.messages[1];
    expect(named.blocks[0]).toEqual(copy.messages[1].blocks[0]);
    expect(named.blocks[1]).toMatchObject({ count: 2 });
    expect(named.blocks[1]).not.toEqual(copy.messages[1].blocks[1]);
    expect(wholeChat(cut(changed, copy).named, cut(changed, copy).read)).toEqual(changed);
  });

  it('comes back whole after any change, whatever copies it was cut by', () => {
    // A small generator, so that a case that fails is the same one the next time.
    let seed = 7;
    const random = (below: number) => {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
      return Math.floor((seed / 2 ** 32) * below);
    };
    const size = () => [5, 300, 2500, 30_000, 70_000][random(5)];
    for (let round = 0; round < 150; round++) {
      let whole = chat(
        reply({
          status: random(2) ? 'running' : 'complete',
          blocks: Array.from({ length: random(9) }, () => (random(5) ? size() : 'Said.')),
          ...(random(2) ? { edits: Array.from({ length: random(6) }, size) } : {}),
          ...(random(3) ? {} : { pages: [size()] }),
        }),
      );
      let copy = cut(whole).named;
      const kept = new Map(cut(whole).pieces);
      for (let step = 0; step < 4; step++) {
        whole = structuredClone(whole);
        const message = whole.messages[1];
        const change = random(4);
        if (change === 0) message.status = message.status === 'running' ? 'complete' : 'running';
        else if (change === 1 && message.blocks.length)
          message.blocks[random(message.blocks.length)] = {
            type: 'activity',
            text: letters(size()),
          };
        else if (change === 2)
          message.blocks.push({ type: 'activity', text: letters(size(), step) });
        else message.blocks.splice(random(message.blocks.length + 1), 1);
        // Whoever has a copy that names a piece has the piece.
        const another = cut(whole);
        const next = cut(
          whole,
          ...(random(4) ? [copy] : []),
          ...(random(2) ? [another.named] : []),
        );
        for (const [hash, text] of [...another.pieces, ...next.pieces]) kept.set(hash, text);
        expect(wholeChat(next.named, (hash) => JSON.parse(kept.get(hash)!))).toEqual(whole);
        // The same once more is the same: nothing would be sent.
        expect(cut(whole, next.named).named).toEqual(next.named);
        expect(cut(whole, next.named).named.messages[1]).toBe(next.named.messages[1]);
        expect(readNaming(JSON.parse(JSON.stringify(next.named)))).toEqual(next.named);
        copy = next.named;
      }
    }
  });

  it('reads a chat with names as it reads any other, and takes no name for a part of one', () => {
    const { named } = cut(
      chat(reply({ blocks: [3000, 'Done.', 3000], edits: [3000], pages: [3000] })),
    );
    const written = JSON.parse(JSON.stringify(named));
    expect(readNaming(written)).toEqual(named);
    // A field nobody knows goes, as in every chat, and what is no chat is refused.
    expect(readNaming({ ...written, unknown: 1 })).toEqual(named);
    const { messages, ...rest } = written;
    for (const broken of [
      ...[null, 'text', {}, { ...written, title: 1 }, { ...written, messages: [3] }],
      // One without its messages is no empty chat.
      ...[rest, { ...rest, messages: null }, { ...rest, messages: { 0: messages[0] } }],
      ...[
        { ...written, rewind: { createdAt: at } },
        { ...written, rewind: null },
      ],
    ])
      expect(() => readNaming(broken), JSON.stringify(broken)?.slice(0, 80)).toThrow();
    const wrong = structuredClone(written);
    wrong.messages[1].blocks[0].piece = 'nothing';
    expect(() => readNaming(wrong)).toThrow();
    // What shows or saves a chat never takes one that is not whole.
    expect(sharedChatSchema.safeParse(written).success).toBe(false);
  });
});

/**
 * The core cuts its chats by the same rules (src-tauri/core/src/relay_sync/pieces.rs), and a test there
 * goes through these cases. `UPDATE_PIECE_CASES=1 npx vitest run src/lib/relay-pieces.test.ts` writes them
 * anew. A change that alters one makes devices of two versions send each other the same work again.
 */
describe('the cases the core is held to', () => {
  const file = 'src-tauri/core/src/relay_sync/pieces.cases.json';
  const texts = [
    '{"b":1,"a":{"d":[],"c":{}},"\\uff61":2,"\\ud83d\\ude00":3,"Z":4,"é":5}',
    '[1,1.0,-0,-0.0,0.1,1e3,1e21,1e+21,123456789012345680000,1e-6,1e-7,-1.5e-9,1.7976931348623157e308]',
    '[9007199254740991,9007199254740993,12345678901234567890,-9223372036854775808,5e-324,100000000000000000000000]',
    '"\\u0000\\u0001\\b\\t\\n\\u000b\\f\\r\\u001f \\"\\\\\\/\\u007f\\u0080\\u2028\\u2029\\ufffe"',
    '[true,false,null,"",[[]],[{}]]',
  ];
  const steps: Made[][] = [
    [{ blocks: [40_000, 40_000, 40_000, 'Done.'] }],
    [{ blocks: [65_000, 500, 40, 'Said.', 2000, 1900, 100] }],
    [{ status: 'running', blocks: [3000, 'Said.', 70_000, 3000, 20], edits: [70_000, 10, 2500] }],
    [{ blocks: [1, 2, 3], edits: [300], pages: [509, 510, 511, 90_000] }],
    // A reply that goes on, ends, and hears once more of something it had begun.
    [
      { status: 'running', blocks: [30_000, 30_000, 30_000, 30_000] },
      { status: 'running', blocks: [30_000, 30_000, 30_000, 30_000, 30_000, 30_000, 100] },
      { blocks: [30_000, 30_000, 30_000, 30_000, 30_000, 30_000, 100, 'Done.'], edits: [5000] },
      { blocks: [30_000, 31_000, 30_000, 30_000, 30_000, 30_000, 100, 'Done.', 9], edits: [5000] },
      { blocks: [30_000, 31_000, 30_000, 30_000, 30_000, 30_000, 100, 'Done.', 9], edits: [5000] },
    ],
  ];
  it('are as this cuts them', () => {
    const cases = {
      texts: texts.map((text) => {
        const written = canonical(JSON.parse(text));
        return { text, canonical: written, hash: sha256(written) };
      }),
      chats: steps.map((made) => {
        let copy: NamingChat | undefined;
        return made.map((step) => {
          copy = cut(chat(reply(step)), ...(copy ? [copy] : [])).named;
          const { blocks, fileChanges, artifacts } = copy.messages[1];
          const names = (items: unknown[] = []) => items.map((i) => (isPiece(i) ? i : null));
          return {
            ...step,
            named: {
              blocks: names(blocks),
              edits: names(fileChanges?.edits),
              pages: names(artifacts?.map(({ source }) => source)),
            },
          };
        });
      }),
    };
    const generated = `${JSON.stringify(cases, null, 1)}\n`;
    if (process.env.UPDATE_PIECE_CASES) writeFileSync(file, generated);
    expect(readFileSync(file, 'utf8').replace(/\r\n/g, '\n')).toBe(generated);
  });
});

describe('a relay that keeps the pieces', () => {
  let directory: string;
  let time: number;
  const cleanup: (() => unknown)[] = [];
  beforeEach(() => {
    directory = mkdtempSync(join(tmpdir(), 'studio-pieces-'));
    time = Date.now();
    cleanup.push(() => rmSync(directory, { recursive: true, force: true }));
  });
  afterEach(async () => {
    for (const close of cleanup.splice(0).reverse()) await close();
  });
  const token = 'synthetic-test-pairing-key-'.repeat(2);
  async function start(answer?: number) {
    const server = createRelay({ token, directory, now: () => time, limits: { answer } });
    await new Promise<void>((ready) => server.listen(0, '127.0.0.1', ready));
    const { port } = server.address() as { port: number };
    const call = async (method: string, path: string, body?: unknown) => {
      const response = await fetch(`http://127.0.0.1:${port}/v1/${path}`, {
        method,
        headers: {
          authorization: `Bearer ${token}`,
          'x-environment-id': uuid(99),
          'x-studio-images': '1',
          'content-type': 'application/json',
        },
        body: body ? JSON.stringify(body) : undefined,
      });
      return { status: response.status, body: (await response.json()) as any };
    };
    const stop = () => new Promise((closed) => server.close(closed));
    cleanup.push(stop);
    return {
      call,
      stop: async () => {
        cleanup.splice(cleanup.indexOf(stop), 1);
        await stop();
      },
      whole: async (id = uuid(0)) =>
        (await call('POST', 'state/chats', { ids: [id] })).body.chats[0] as Conversation,
      named: async (id = uuid(0)) =>
        (await call('POST', 'state/chats', { ids: [id], pieces: true })).body
          .chats[0] as NamingChat,
    };
  }
  const saved = (id = uuid(0)) =>
    JSON.parse(readFileSync(join(directory, 'chats', `${id}.json`), 'utf8'));
  const files = () =>
    existsSync(join(directory, 'pieces'))
      ? readdirSync(join(directory, 'pieces'), { recursive: true, withFileTypes: true })
          .filter((entry) => entry.isFile())
          .map((entry) => entry.name)
          .sort()
      : [];
  const long = () =>
    chat(reply({ blocks: [70_000, 3000, 'Done.'], edits: [3000], pages: [200_000] }));

  it('cuts what an app from before pieces sends, and gives it its chats whole', async () => {
    const relay = await start();
    const sent = long();
    const put = await relay.call('POST', 'state/patch', { revision: 0, upsert: [sent] });
    expect(put.status).toBe(200);
    // The chat itself got small, in its file and in what an app that knows of pieces reads.
    expect(statSync(join(directory, 'chats', `${uuid(0)}.json`)).size).toBeLessThan(2000);
    const named = await relay.named();
    expect(shape(named.messages[1])).toEqual([1, 1, 'markdown']);
    expect(saved().conversation).toEqual(named);
    expect(files()).toEqual([...namesOf(named)].map(({ piece }) => piece).sort());
    // And whole for every other, in each of the ways they read it.
    expect(await relay.whole()).toEqual(sent);
    expect((await relay.call('GET', 'state')).body.workspace.conversations).toEqual([sent]);
    const light = (body: object) =>
      relay.call('POST', 'state/chats', { ids: [sent.id], light: true, ...body });
    expect((await light({})).body.chats).toEqual([lightChat(sent)]);
    expect((await light({ pages: true })).body.chats).toEqual([lightChat(sent, undefined, true)]);
    expect((await light({ pages: true, full: [sent.id] })).body.chats).toEqual([sent]);
    expect((await relay.call('GET', 'state?light=1')).body.workspace.conversations).toEqual([
      lightChat(sent),
    ]);
    // The same once more moves nothing, and neither does a light copy of it.
    for (const copy of [sent, lightChat(sent), lightChat(sent, undefined, true)]) {
      const { revision } = (await relay.call('GET', 'state/revision')).body;
      const again = await relay.call('POST', 'state/patch', { revision, upsert: [copy] });
      expect(again.body).toMatchObject({ revision: revision + 1, chats: { [sent.id]: 1 } });
    }
    expect(files()).toHaveLength(4);
  });

  it('takes each piece once from an app that cuts its chats itself', async () => {
    const relay = await start();
    const { named, pieces } = cut(long());
    const hashes = [...pieces.keys()];
    expect((await relay.call('POST', 'pieces/missing', { hashes })).body).toEqual({
      missing: hashes,
    });
    // A chat that names what the relay does not have is refused, and says which that is.
    const patch = { revision: 0, pieces: true, upsert: [named] };
    const refused = await relay.call('POST', 'state/patch', patch);
    expect(refused.status).toBe(422);
    expect(refused.body.lacks.sort()).toEqual([...hashes].sort());
    expect((await relay.call('GET', 'state/revision')).body.revision).toBe(0);
    // So is a piece that is not what its name says, with all that came with it after it.
    const sent = Object.fromEntries([...pieces].map(([hash, text]) => [hash, JSON.parse(text)]));
    const wrong = await relay.call('POST', 'pieces/keep', { pieces: { [hashes[0]]: 'another' } });
    expect(wrong.status).toBe(400);
    expect(files()).toEqual([]);
    expect((await relay.call('POST', 'pieces/keep', { pieces: sent })).status).toBe(200);
    expect((await relay.call('POST', 'pieces/missing', { hashes })).body).toEqual({ missing: [] });
    expect((await relay.call('POST', 'state/patch', patch)).status).toBe(200);
    expect(await relay.named()).toEqual(named);
    expect(await relay.whole()).toEqual(long());
    // A change of the chat carries none of them, and another chat can name them as well.
    const renamed = { ...named, title: 'Renamed' };
    const copy = { ...named, id: uuid(8) };
    const next = { revision: 1, pieces: true, upsert: [renamed, copy] };
    expect(JSON.stringify(next).length).toBeLessThan(4000);
    expect((await relay.call('POST', 'state/patch', next)).status).toBe(200);
    expect(await relay.whole()).toEqual({ ...long(), title: 'Renamed' });
    expect(await relay.whole(uuid(8))).toEqual({ ...long(), id: uuid(8) });
    expect(files()).toHaveLength(hashes.length);
  });

  it('keeps a chat as its computer cut it, by whatever rule', async () => {
    const relay = await start();
    const whole = chat(reply({ blocks: [3000, 3000, 'Done.'] }));
    const [first, second, answer] = whole.messages[1].blocks;
    const name = (value: unknown) => ({
      piece: sha256(canonical(value)),
      count: 1,
      bytes: canonical(value).length,
    });
    const pieces = { [name([first]).piece]: [first], [name([second]).piece]: [second] };
    const named = {
      ...whole,
      messages: [
        whole.messages[0],
        { ...whole.messages[1], blocks: [name([first]), name([second]), answer] },
      ],
    };
    await relay.call('POST', 'pieces/keep', { pieces });
    await relay.call('POST', 'state/patch', { revision: 0, pieces: true, upsert: [named] });
    expect(await relay.named()).toEqual(named);
    // An app from before pieces that changes its title leaves it so.
    await relay.call('POST', 'state/patch', { revision: 1, upsert: [{ ...whole, title: 'New' }] });
    expect(await relay.named()).toEqual({ ...named, title: 'New' });
  });

  it('answers pieces within a budget, names the rest, and says which are gone', async () => {
    const relay = await start(5000);
    const sent = chat(reply({ blocks: [3000, 'A.', 3001, 'B.', 3002, 'C.'] }));
    await relay.call('POST', 'state/patch', { revision: 0, upsert: [sent] });
    const hashes = [...namesOf(await relay.named())].map(({ piece }) => piece);
    const unknown = 'f'.repeat(64);
    const first = (await relay.call('POST', 'pieces', { hashes: [unknown, ...hashes] })).body;
    expect(Object.keys(first.pieces)).toEqual(hashes.slice(0, 2));
    expect(first).toMatchObject({ gone: [unknown], rest: hashes.slice(2) });
    const second = (await relay.call('POST', 'pieces', { hashes: first.rest })).body;
    expect({ ...first.pieces, ...second.pieces }).toEqual(
      Object.fromEntries(hashes.map((hash, n) => [hash, [sent.messages[1].blocks[n * 2]]])),
    );
  });

  it('puts the work back into what a device leaves out, or says otherwise', async () => {
    const relay = await start();
    const sent = long();
    await relay.call('POST', 'state/patch', { revision: 0, upsert: [sent] });
    const named = await relay.named();
    // A phone renames it, forks it, and holds another answer of it.
    const light = lightChat(sent, undefined, true);
    const fork = { ...light, id: uuid(8), title: 'Fork' };
    await relay.call('POST', 'state/patch', {
      revision: 1,
      upsert: [{ ...light, title: 'New' }, fork],
    });
    expect(await relay.named()).toEqual({ ...named, title: 'New' });
    expect(await relay.named(uuid(8))).toEqual({ ...named, id: uuid(8), title: 'Fork' });
    const longer = structuredClone(light);
    longer.messages[1].blocks = [{ type: 'markdown', text: 'Done, and more.' }];
    await relay.call('POST', 'state/patch', { revision: 2, upsert: [longer] });
    const merged = (await relay.whole()).messages[1].blocks;
    expect(merged).toHaveLength(3);
    expect(merged).toEqual(
      expect.arrayContaining([
        ...sent.messages[1].blocks.slice(0, 2),
        longer.messages[1].blocks[0],
      ]),
    );
  });

  it('puts nothing together with work of which a part is lost', async () => {
    const relay = await start();
    const sent = long();
    await relay.call('POST', 'state/patch', { revision: 0, upsert: [sent] });
    const named = await relay.named();
    const [lost] = [...namesOf(named)];
    take(lost);
    // A light copy with other words would leave the chat without that work for good.
    const longer = lightChat(sent, undefined, true);
    longer.messages[1].blocks = [{ type: 'markdown', text: 'Done, and more.' }];
    const patch = { revision: 1, upsert: [longer] };
    const refused = await relay.call('POST', 'state/patch', patch);
    expect(refused.status).toBe(400);
    expect(refused.body.error).toContain('The relay has lost a part of “A chat”.');
    expect(await relay.named()).toEqual(named);
    await relay.call('POST', 'pieces/keep', { pieces: { [lost.piece]: [worked(sent)] } });
    expect((await relay.call('POST', 'state/patch', patch)).status).toBe(200);
    expect((await relay.whole()).messages[1].blocks).toEqual(
      expect.arrayContaining([worked(sent), longer.messages[1].blocks[0]]),
    );
  });

  it('lets a piece go an hour after the last chat that named it', async () => {
    const relay = await start();
    const sent = long();
    await relay.call('POST', 'state/patch', {
      revision: 0,
      upsert: [sent, { ...sent, id: uuid(8) }],
    });
    const all = files();
    const gone = sent.messages[1].blocks.splice(0, 1);
    expect(gone).toHaveLength(1);
    await relay.call('POST', 'state/patch', { revision: 1, upsert: [sent] });
    const later = async (minutes: number) => {
      time += minutes * 60_000;
      await relay.call('GET', 'state/revision');
    };
    await later(120);
    // The other chat names them still.
    expect(files()).toEqual(expect.arrayContaining(all));
    // It goes right before the relay looks again, and its pieces have their hour from then on.
    time += 60 * 60_000 - 1;
    await relay.call('POST', 'state/patch', { revision: 2, remove: [uuid(8)] });
    for (const minutes of [1, 30, 29]) {
      await later(minutes);
      expect(files()).toEqual(expect.arrayContaining(all));
    }
    // One that is about to be named again begins anew.
    const hashes = all.slice(0, 1);
    await relay.call('POST', 'pieces/missing', { hashes });
    await later(120);
    expect(files()).toEqual(expect.arrayContaining(hashes));
    await later(120);
    expect(files()).toEqual([...namesOf(await relay.named())].map(({ piece }) => piece).sort());
    // So does one that a chat named again in between.
    const { named, pieces } = cut({ ...long(), id: uuid(9) });
    const kept = Object.fromEntries([...pieces].map(([hash, text]) => [hash, JSON.parse(text)]));
    await relay.call('POST', 'pieces/keep', { pieces: kept });
    await later(61);
    time += 60 * 60_000 - 10;
    const { revision } = (await relay.call('GET', 'state/manifest')).body;
    const upsert = [named];
    await relay.call('POST', 'state/patch', { revision, pieces: true, upsert });
    await relay.call('POST', 'state/patch', { revision: revision + 1, remove: [uuid(9)] });
    time += 10;
    await relay.call('GET', 'state/revision');
    expect(files()).toEqual(expect.arrayContaining(all));
    await later(120);
    await later(120);
    expect(files()).toEqual([...namesOf(await relay.named())].map(({ piece }) => piece).sort());
    expect(await relay.whole()).toEqual(sent);
    // One that was only sent goes as well, and what was left half written goes with the next start.
    writeFileSync(join(directory, 'pieces', files()[0].slice(0, 2), 'x.tmp'), 'half');
    await relay.stop();
    const again = await start();
    expect(files()).toHaveLength([...namesOf(await again.named())].length);
    expect(await again.whole()).toEqual(sent);
  });

  it('cuts the chats of a relay from before pieces while it answers, and moves none', async () => {
    const chats = Array.from({ length: 30 }, (_, n) => ({
      ...long(),
      id: uuid(100 + n),
      title: `Chat ${n}`,
    }));
    mkdirSync(join(directory, 'chats'), { recursive: true });
    for (const [n, conversation] of chats.entries())
      writeFileSync(
        join(directory, 'chats', `${conversation.id}.json`),
        JSON.stringify({ revision: n + 1, conversation }),
      );
    const { conversations: _, ...meta } = emptyShared();
    const list = {
      version: 3,
      instanceId: uuid(77),
      revision: 30,
      metaRevision: 1,
      chats: Object.fromEntries(chats.map(({ id }, n) => [id, n + 1])),
      workspace: { ...meta, conversations: [] },
    };
    writeFileSync(join(directory, 'workspace.json'), JSON.stringify(list));
    const relay = await start();
    // Whole for whoever asks, cut already or not, and a change meanwhile stands.
    expect(await relay.whole(chats[7].id)).toEqual(chats[7]);
    const renamed = { ...chats[29], title: 'Renamed' };
    await relay.call('POST', 'state/patch', { revision: 30, upsert: [renamed] });
    await expect
      .poll(() => JSON.parse(readFileSync(join(directory, 'workspace.json'), 'utf8')).cut)
      .toBe(true);
    for (const { id } of chats) expect(JSON.stringify(saved(id)).length).toBeLessThan(2000);
    const manifest = (await relay.call('GET', 'state/manifest')).body;
    expect(manifest.revision).toBe(31);
    expect(manifest.chats).toEqual({ ...list.chats, [renamed.id]: 31 });
    const held = (await relay.call('GET', 'state')).body.workspace.conversations;
    expect(held).toEqual([...chats.slice(0, 29), renamed]);
    // They share their pieces, and a start after that finds them so.
    expect(files()).toHaveLength(4);
    await relay.stop();
    const again = await start();
    expect((await again.call('GET', 'state')).body.workspace.conversations).toEqual(held);
  });

  /** The file of a piece, and what becomes of a relay whose disk loses or damages it. */
  const pieceFile = ({ piece }: Piece) => join(directory, 'pieces', piece.slice(0, 2), piece);
  const take = (piece: Piece) => rmSync(pieceFile(piece));
  const worked = (of: Conversation) => of.messages[1].blocks[0];

  it('never passes a chat off as whole whose piece is lost, and gets that again', async () => {
    const relay = await start();
    const sent = long();
    const other = { ...chat(reply({ blocks: ['Hi.'] })), id: uuid(8) };
    await relay.call('POST', 'state/patch', { revision: 0, upsert: [sent, other] });
    const named = await relay.named();
    const [lost] = [...namesOf(named)];
    take(lost);
    // An app from before pieces takes a chat that is left out for the one it has, and sends its own older
    // copy over the newer one. So that one is yet to come, and the app hears why once nothing else is.
    for (const more of [{}, { light: true, full: [sent.id] }]) {
      const ask = (ids: string[]) => relay.call('POST', 'state/chats', { ids, ...more });
      const answer = (await ask([sent.id, other.id])).body;
      expect(answer.chats).toEqual([other]);
      expect(answer.rest).toEqual([sent.id]);
      const alone = await ask([sent.id]);
      expect(alone.status).toBe(400);
      expect(alone.body.error).toContain('The relay has lost a part of “A chat”.');
    }
    // Left out of the whole state it would count as deleted.
    expect((await relay.call('GET', 'state')).status).toBe(400);
    // Who knows of pieces has the chat, hears which one is gone, and sends it with a change of the chat.
    expect(await relay.named()).toEqual(named);
    expect((await relay.call('POST', 'pieces', { hashes: [lost.piece] })).body.gone).toEqual([
      lost.piece,
    ]);
    const patch = { revision: 1, pieces: true, upsert: [{ ...named, title: 'New' }] };
    expect((await relay.call('POST', 'state/patch', patch)).body.lacks).toEqual([lost.piece]);
    // A phone, which could not, is not held back by it.
    const light = lightChat(sent, undefined, true);
    const renamed = await relay.call('POST', 'state/patch', {
      revision: 1,
      upsert: [{ ...light, title: 'From the phone' }],
    });
    expect(renamed.status).toBe(200);
    await relay.call('POST', 'pieces/keep', { pieces: { [lost.piece]: [worked(sent)] } });
    expect(await relay.whole()).toEqual({ ...sent, title: 'From the phone' });
  });

  it('gets a lost or a damaged piece back from any computer that changes the chat', async () => {
    const relay = await start();
    const sent = long();
    await relay.call('POST', 'state/patch', { revision: 0, upsert: [sent] });
    const names = [...namesOf(await relay.named())];
    expect(names).toHaveLength(4);
    let revision = 1;
    for (const name of names) {
      const file = pieceFile(name);
      const text = readFileSync(file, 'utf8');
      const hashes = [name.piece];
      const gone = async () => (await relay.call('POST', 'pieces', { hashes })).body.gone.length;
      const missing = async () =>
        (await relay.call('POST', 'pieces/missing', { hashes })).body.missing.length;
      // Another text is not what the name says, however well it reads. One that is as long is found as it is read.
      writeFileSync(file, text.replace(/[a-z]{9}/, 'different'));
      expect(await missing()).toBe(0);
      expect(await gone()).toBe(1);
      expect(await missing()).toBe(1);
      expect((await relay.call('POST', 'state/chats', { ids: [sent.id] })).status).toBe(400);
      // One from before pieces sends the chat whole, which is where the piece comes from.
      const renamed = { ...sent, title: `Named ${revision}` };
      const patch = { revision: revision++, upsert: [renamed] };
      expect((await relay.call('POST', 'state/patch', patch)).status).toBe(200);
      expect(await relay.whole()).toEqual(renamed);
      expect(readFileSync(file, 'utf8')).toBe(text);
      // Somebody can put it back as well, in place of what is damaged too.
      for (const before of [undefined, text.replace(/[a-z]{9}/, 'different')]) {
        rmSync(file);
        if (before) writeFileSync(file, before);
        expect(await gone()).toBe(1);
        writeFileSync(file, text);
        expect(await missing()).toBe(0);
        expect(await relay.whole()).toEqual(renamed);
      }
      // One that was cut short is found at once, and one that nobody read yet goes for what a device sends.
      writeFileSync(file, text.slice(0, 20));
      const named = await relay.named();
      const again = { revision, pieces: true, upsert: [named] };
      expect((await relay.call('POST', 'state/patch', again)).body.lacks).toEqual(hashes);
      for (const before of [text.slice(0, 20), text.replace(/[a-z]{9}/, 'different')]) {
        writeFileSync(file, before);
        const pieces = { [name.piece]: JSON.parse(text) };
        expect((await relay.call('POST', 'pieces/keep', { pieces })).status).toBe(200);
        expect(readFileSync(file, 'utf8')).toBe(text);
      }
    }
  });

  it('takes no whole workspace that it could not answer', async () => {
    const relay = await start();
    const sent = long();
    const put = (conversations: unknown[]) =>
      relay.call('PUT', 'state', { revision: 1, workspace: { ...emptyShared(), conversations } });
    await relay.call('POST', 'state/patch', { revision: 0, upsert: [sent] });
    const named = await relay.named();
    const untouched = async () => {
      expect((await relay.call('GET', 'state/revision')).body.revision).toBe(1);
      expect(await relay.named()).toEqual(named);
    };
    // Who sends one knows of no pieces, and names none.
    const unknown = { ...sent.messages[1], blocks: [{ ...[...namesOf(named)][0] }] };
    expect((await put([{ ...sent, title: 'New', messages: [asked, unknown] }])).status).toBe(400);
    expect((await put([{ ...named, title: 'New' }])).status).toBe(400);
    await untouched();
    // A light one gets back what the relay has, of which a part is gone.
    take([...namesOf(named)][0]);
    expect((await put([{ ...lightChat(sent), title: 'New' }])).status).toBe(400);
    await untouched();
    // So is one of which a part is damaged as nobody noticed yet, also as the whole chat is sent: it is read
    // before anything is saved, and then the relay knows.
    const file = pieceFile([...namesOf(named)][1]);
    writeFileSync(file, readFileSync(file, 'utf8').replace(/[a-z]{9}/, 'different'));
    expect((await put([{ ...sent, title: 'New' }])).status).toBe(400);
    await untouched();
    const whole = await put([{ ...sent, title: 'New' }]);
    expect(whole.status).toBe(200);
    expect(whole.body.workspace.conversations).toEqual([{ ...sent, title: 'New' }]);
  });

  it('tells a phone what a reply says or asks, also where that came as a piece', async () => {
    const said: { title: string; body: string }[] = [];
    const pieces = new Map<string, unknown>();
    let reads = 0;
    const push = pushService({
      directory,
      token,
      now: () => time,
      sessionActive: () => true,
      send: async (_, payload) => void said.push(JSON.parse(payload)),
      work: ({ blocks }, except) =>
        blocks.flatMap((block) => {
          if (!isPiece(block)) return [block];
          const known = except?.blocks.some((b) => isPiece(b) && b.piece === block.piece);
          if (!known) reads++;
          return known ? [] : (pieces.get(block.piece) as Message['blocks']);
        }),
    });
    push.subscribe(
      'session',
      uuid(99),
      {
        endpoint: 'https://fcm.googleapis.com/fcm/send/x',
        keys: {
          p256dh: Buffer.concat([Buffer.from([4]), Buffer.alloc(64, 1)]).toString('base64url'),
          auth: Buffer.alloc(16, 1).toString('base64url'),
        },
      },
      'https://studio.example.com',
    );
    const run = uuid(50);
    const working = (blocks: Message['blocks'], more: Partial<Message> = {}): NamingChat => {
      const message = { ...reply({ status: 'running' }), createdAt: new Date(time).toISOString() };
      const whole = {
        ...chat({ ...message, runId: run, blocks, ...more }),
        updatedAt: message.createdAt,
      };
      const made = cut(whole);
      for (const [hash, text] of made.pieces) pieces.set(hash, JSON.parse(text));
      return made.named;
    };
    const workspace = (one: NamingChat) => ({ ...emptyShared(), conversations: [one] });
    const question = {
      type: 'activity' as const,
      text: 'Asked',
      tool: {
        id: 'ask',
        revision: 1,
        category: 'tool' as const,
        name: 'AskUserQuestion',
        status: 'running' as const,
        facts: [],
        sources: [],
        agents: [],
      },
    };
    const filler = { type: 'activity' as const, text: letters(70_000) };
    const before = working([{ type: 'activity', text: 'Began.' }]);
    // The question is the first of a piece that closed with what came after it.
    const asking = working([question, filler]);
    expect(shape(asking.messages[1])).toEqual([2]);
    push.changed(workspace(before), workspace(asking));
    time += 20_001;
    await push.drain();
    expect(said).toHaveLength(1);
    expect(said[0].body).toBe('Your agent asked for your input.');
    // It is stopped, and says the last it wrote, which is in a piece as well.
    const comment = {
      type: 'activity' as const,
      text: 'Halfway there.',
      progress: { id: 'c', revision: 1 },
    };
    const stopped = working([question, filler, comment, filler], { status: 'cancelled' });
    push.changed(workspace(asking), workspace(stopped));
    time += 20_001;
    await push.drain();
    expect(said.at(-1)!.body).toBe('Stopped: Halfway there.');
    // What it did is not looked into where its own words tell it.
    reads = 0;
    const answered = [question, filler, { type: 'markdown' as const, text: 'All done.' }];
    push.changed(
      workspace(working([], { runId: uuid(51) })),
      workspace(working(answered, { runId: uuid(51), status: 'complete' })),
    );
    time += 20_001;
    await push.drain();
    expect(said.at(-1)!.body).toBe('All done.');
    expect(reads).toBe(0);
  });
});
