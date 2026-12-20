import { describe, expect, it } from 'vitest';
import {
  clearedKept,
  draftImageHashes,
  draftKey,
  hasDraft,
  knownAt,
  mergeDraftImages,
  mergeDrafts,
  mergeSavedDrafts,
  nextStamp,
  readClearedDrafts,
  readDraftEntries,
  readSavedDrafts,
  restoredDraft,
  sharedDraft,
  sameDraft,
  savedDraft,
  savedDraftsFile,
  savedScratch,
  scratchIdOf,
  scratchTitle,
  sentDraft,
  type Draft,
  type DraftChange,
  type SavedDraft,
  type SavedScratch,
} from './drafts';
import { storedImage, type DraftImage, type StoredImage } from './images';
import { locationKey } from './locations';
import type { Mention } from './mentions';

// An attached image, whose bytes stay in memory until its message is sent.
const image = (name: string): DraftImage => ({
  id: crypto.randomUUID(),
  name,
  mediaType: 'image/png',
  hash: 'a'.repeat(64),
  bytes: 8,
  blob: new Blob([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])]),
});
const file: Mention = {
  kind: 'file',
  name: 'src/app.ts',
  path: 'C:\\Projects\\studio\\src\\app.ts',
  token: '@src/app.ts',
};
const app: Mention = { kind: 'app', name: 'Demo App', path: 'app://demo', token: '$demo-app' };
const draft = (text: string, extra: Partial<Draft> = {}): Draft => ({
  text,
  images: [],
  mentions: [],
  staleMentions: [],
  mentionScope: '',
  updatedAt: 1000,
  ...extra,
});
const saved = (key: string, text: string, updatedAt: number): SavedDraft => ({
  key,
  text,
  updatedAt,
});
const location = {
  computerId: '22222222-2222-4222-8222-222222222222',
  environmentId: '11111111-1111-4111-8111-111111111111',
  path: 'C:\\Projects\\studio',
};
const place: SavedScratch = {
  computerId: location.computerId,
  location,
  settings: {
    provider: 'claude',
    model: 'claude-opus-5-5',
    reasoning: 'high',
    instructions: 'Answer briefly.',
    connectionId: '55555555-5555-4555-8555-555555555555',
  },
  createdAt: 5,
};
const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

describe('composer drafts', () => {
  it('keys chats and scratch chats separately and names scratch chats by their first line', () => {
    const id = crypto.randomUUID();
    expect(draftKey.chat(id)).toBe(`chat:${id}`);
    expect(draftKey.scratch(id)).toBe(`scratch:${id}`);
    expect(scratchIdOf(draftKey.scratch(id))).toBe(id);
    expect(scratchIdOf(draftKey.chat(id))).toBeUndefined();
    expect(hasDraft(draft(''))).toBe(false);
    expect(hasDraft(draft(' '))).toBe(true);
    expect(hasDraft(draft('', { images: [image('only.png')] }))).toBe(true);
    expect(scratchTitle(draft('\n  Plan the release  \nThen ship it'))).toBe('Plan the release');
    expect(scratchTitle(draft('x'.repeat(200)))).toHaveLength(120);
    expect(scratchTitle(draft(' \n', { images: [image('only.png')] }))).toBe('Image conversation');
    expect(scratchTitle(draft(''))).toBe('');
  });

  it('saves text, current mention identity and references to its images', () => {
    const screen = image('screen.png');
    const value = draft(`Review ${file.token} with ${app.token}`, {
      images: [screen],
      mentions: [file, app, { ...file, token: '@gone.ts', name: 'gone.ts' }],
      staleMentions: ['$old-app', '$old-app', '@removed.ts'],
      mentionScope: 'scope',
    });
    value.text += ' and $old-app';
    expect(savedDraft('chat:a', value)).toEqual({
      key: 'chat:a',
      text: value.text,
      // Its bytes are kept apart.
      images: [storedImage(screen)],
      mentions: [file, app],
      staleMentions: ['$old-app'],
      mentionScope: 'scope',
      updatedAt: 1000,
    });
    expect(savedDraft('chat:a', draft('Plain', { mentionScope: 'scope' }))).toEqual(
      saved('chat:a', 'Plain', 1000),
    );
    // A draft of images alone is one too.
    const only = draft('', { images: [screen, image('only.png')] });
    expect(savedDraft('chat:a', only)).toEqual({
      key: 'chat:a',
      text: '',
      images: only.images.map(storedImage),
      updatedAt: 1000,
    });
    expect(savedDraft('chat:a', { ...only, images: [] })).toBeUndefined();
    expect(savedDraft('chat:a', undefined)).toBeUndefined();
    expect(savedDraft('chat:a', draft('x'.repeat(500_000)))?.text).toHaveLength(500_000);
    expect(savedDraft('other:a', draft('Unknown key'))).toBeUndefined();
    // A scratch chat's draft also records its computer, folder and settings; a chat's never does.
    const id = crypto.randomUUID();
    expect(savedDraft(draftKey.scratch(id), draft('Idea'), place)).toEqual({
      key: `scratch:${id}`,
      text: 'Idea',
      scratch: place,
      updatedAt: 1000,
    });
    expect(savedDraft('chat:a', draft('Plain'), place)).toEqual(saved('chat:a', 'Plain', 1000));
  });

  it('restores drafts with the images this device keeps, by reference', () => {
    const [one, two] = ['one.png', 'two.png'].map(image);
    const chat = savedDraft('chat:a', draft('Look at these', { images: [one, two] }))!;
    const alone = savedDraft('scratch:b', draft('', { images: [two], updatedAt: 900 }))!;
    const copy = JSON.parse(JSON.stringify(savedDraftsFile([chat, alone])));
    const read = readSavedDrafts(copy);
    expect(restoredDraft(read.get('chat:a')!)).toEqual(
      draft('Look at these', { images: [one, two].map(storedImage) }),
    );
    const back = restoredDraft(read.get('scratch:b')!);
    expect(back).toEqual(draft('', { images: [storedImage(two)], updatedAt: 900 }));
    expect(scratchTitle(back)).toBe('Image conversation');
    // As it was saved, so nothing is written or sent again when its chat opens.
    expect(sameDraft(draft('', { images: [two] }), back)).toBe(true);
    expect(savedDraft('scratch:b', back)).toEqual(alone);
    expect([...draftImageHashes(read.values())]).toEqual([one.hash]);
    // One that cannot be read takes neither the text nor the others with it.
    const damaged = { ...chat, images: [{ ...storedImage(one), hash: '../one' }, storedImage(two)] };
    const lenient = readSavedDrafts({
      version: 1,
      drafts: [
        damaged,
        { ...chat, key: 'chat:c', images: 'none' },
        { ...alone, key: 'chat:d', images: [{}] },
      ],
    });
    expect(lenient.get('chat:a')).toEqual({ ...chat, images: [storedImage(two)] });
    expect(lenient.get('chat:c')).toEqual({ ...chat, key: 'chat:c', images: undefined });
    expect(lenient.has('chat:d')).toBe(false);
  });

  it('reads saved drafts leniently', () => {
    expect(readSavedDrafts(null).size).toBe(0);
    expect(readSavedDrafts({ version: 2, drafts: [saved('chat:a', 'Later format', 1)] }).size).toBe(
      0,
    );
    const drafts = readSavedDrafts({
      version: 1,
      drafts: [
        saved('chat:a', 'Older', 1),
        saved('chat:a', 'Newer', 5),
        saved('chat:a', 'Stale copy', 3),
        { key: 'chat:b', text: 'Keeps its text', mentions: [{ kind: 'file' }], updatedAt: 2 },
        { key: 'chat:c', text: '', updatedAt: 2 },
        { key: 'unknown:d', text: 'Wrong key', updatedAt: 2 },
        'not a draft',
        {
          key: 'scratch:e',
          text: 'Keeps its place',
          scratch: { ...place, settings: { provider: 'future' } },
          updatedAt: 2,
        },
        { key: 'scratch:f', text: 'Keeps its text', scratch: { computerId: 5 }, updatedAt: 2 },
      ],
    });
    expect([...drafts.keys()]).toEqual(['chat:a', 'chat:b', 'scratch:e', 'scratch:f']);
    expect(drafts.get('chat:a')?.text).toBe('Newer');
    expect(drafts.get('chat:b')).toEqual(saved('chat:b', 'Keeps its text', 2));
    const { settings: _settings, ...placed } = place;
    expect(drafts.get('scratch:e')?.scratch).toEqual(placed);
    expect(drafts.get('scratch:f')).toEqual(saved('scratch:f', 'Keeps its text', 2));
    const withMentions = savedDraft(
      'chat:m',
      draft(file.token, { mentions: [file], mentionScope: 'scope' }),
    )!;
    expect(
      restoredDraft(readSavedDrafts({ version: 1, drafts: [withMentions] }).get('chat:m')!),
    ).toEqual(draft(file.token, { mentions: [file], mentionScope: 'scope' }));
  });

  it('keeps every draft, however many and large, the newest first', () => {
    const many = Array.from({ length: 150 }, (_, i) => saved(`chat:${i}`, `Draft ${i}`, i));
    const kept = savedDraftsFile(many).drafts;
    expect(kept).toHaveLength(150);
    expect(kept[0].key).toBe('chat:149');
    expect(kept.at(-1)!.key).toBe('chat:0');
    const large = saved('chat:large', 'x'.repeat(3_000_000), 10);
    const result = savedDraftsFile([large, saved('chat:small', 'Still saved', 1)]).drafts;
    expect(result.map((d) => d.key)).toEqual(['chat:large', 'chat:small']);
    expect(readSavedDrafts({ version: 1, drafts: result }).get('chat:large')?.text).toHaveLength(
      3_000_000,
    );
  });

  it('merges this window’s changes without dropping or replacing newer saves elsewhere', () => {
    const stored = new Map<string, SavedDraft>([
      ['chat:other-tab', saved('chat:other-tab', 'Typed in another tab', 50)],
      ['chat:sent', saved('chat:sent', 'Sent from here', 10)],
      ['chat:edited-later', saved('chat:edited-later', 'Newer elsewhere', 90)],
      ['chat:cleared-later', saved('chat:cleared-later', 'Retyped elsewhere', 90)],
    ]);
    const changes = new Map<string, DraftChange>([
      ['chat:new', { at: 60, draft: saved('chat:new', 'New here', 60) }],
      ['chat:sent', { at: 70 }],
      ['chat:edited-later', { at: 80, draft: saved('chat:edited-later', 'Older here', 80) }],
      ['chat:cleared-later', { at: 80 }],
    ]);
    const merged = mergeSavedDrafts(stored, changes);
    expect(Object.fromEntries(merged.drafts.map((d) => [d.key, d.text]))).toEqual({
      'chat:other-tab': 'Typed in another tab',
      'chat:new': 'New here',
      'chat:edited-later': 'Newer elsewhere',
      'chat:cleared-later': 'Retyped elsewhere',
    });
    expect(merged.version).toBe(1);
    expect(merged.drafts.map((d) => d.updatedAt)).toEqual([90, 90, 60, 50]);
  });

  it('restores scratch chats and turns earlier per-folder drafts into scratch chats in place', () => {
    const id = crypto.randomUUID();
    expect(savedScratch({ ...saved(draftKey.scratch(id), 'Idea', 9), scratch: place })).toEqual({
      id,
      ...place,
    });
    // Without its saved place, a scratch chat still keeps its text.
    expect(savedScratch(saved(draftKey.scratch(id), 'Idea', 9))).toEqual({
      id,
      computerId: '',
      createdAt: 9,
    });
    expect(savedScratch(saved('scratch:not-an-id', 'Idea', 9))).toBeUndefined();
    expect(savedScratch(saved('chat:a', 'A reply', 9))).toBeUndefined();
    // Earlier releases keyed one new-chat draft by folder, with `locationKey`, or by computer.
    const legacy = (key: string) => savedScratch(saved(key, 'Earlier idea', 7));
    const folder = legacy(`folder:${locationKey(location)}`);
    expect(folder).toEqual({
      id: expect.stringMatching(uuid),
      computerId: location.computerId,
      location,
      createdAt: 7,
    });
    expect(legacy(`folder:${locationKey(location)}`)?.id).not.toBe(folder?.id);
    const wsl = {
      ...location,
      environmentId: '33333333-3333-4333-8333-333333333333',
      executionEnvironmentId: location.environmentId,
      path: '/home/test/studio',
    };
    expect(legacy(`folder:${locationKey(wsl)}`)?.location).toEqual(wsl);
    const standalone = { ...location, path: '' };
    expect(legacy(`folder:${locationKey(standalone)}`)?.location).toEqual(standalone);
    expect(legacy(`computer:${location.computerId}`)).toEqual({
      id: expect.stringMatching(uuid),
      computerId: location.computerId,
      createdAt: 7,
    });
    expect(legacy('folder:not/a/location')).toBeUndefined();
  });

  it('remembers cleared drafts for a month, until a later draft of their chat replaces them', () => {
    const now = 100 * 86_400_000;
    const [a, b, c, d] = Array.from({ length: 4 }, () => draftKey.chat(crypto.randomUUID()));
    const stored = new Map([[a, saved(a, 'Sent from here', 10)]]);
    const merged = mergeSavedDrafts(
      stored,
      new Map<string, DraftChange>([
        // With the version of it the relay was last known to hold.
        [a, { at: now - 5, shared: 10 }],
        [b, { at: now - 4 }],
        // Earlier releases' new-chat drafts are no one else's: they leave nothing behind.
        ['folder:desktop/a', { at: now - 3 }],
      ]),
      new Map([
        [c, { key: c, updatedAt: now - clearedKept - 1 }],
        [d, { key: d, updatedAt: now - 9, shared: now - 9 }],
      ]),
      now,
    );
    const cleared = [
      { key: b, updatedAt: now - 4 },
      { key: a, updatedAt: now - 5, shared: 10 },
      { key: d, updatedAt: now - 9, shared: now - 9 },
    ];
    expect(merged).toEqual({ version: 1, drafts: [], cleared });
    expect([...readClearedDrafts(merged, now).values()]).toEqual(cleared);
    expect(readClearedDrafts(merged, now + clearedKept - 8).has(d)).toBe(false);
    expect(readClearedDrafts({ version: 1, drafts: [] }).size).toBe(0);
    // A change older than the clearing does not bring the draft back; a later one does.
    const kept = new Map([[a, { key: a, updatedAt: now - 5 }]]);
    expect(
      mergeSavedDrafts(
        new Map(),
        new Map([[a, { at: now - 6, draft: saved(a, 'Old', now - 6) }]]),
        kept,
        now,
      ),
    ).toEqual({ version: 1, drafts: [], cleared: [{ key: a, updatedAt: now - 5 }] });
    expect(
      mergeSavedDrafts(
        new Map(),
        new Map([[a, { at: now - 1, draft: saved(a, 'Again', now - 1) }]]),
        kept,
        now,
      ),
    ).toEqual({ version: 1, drafts: [saved(a, 'Again', now - 1)] });
  });

  it('reads the drafts the relay sends, and stamps changes after every version known', () => {
    const chat = draftKey.chat(crypto.randomUUID());
    const scratch = draftKey.scratch(crypto.randomUUID());
    expect(sharedDraft(chat) && sharedDraft(scratch)).toBe(true);
    expect(sharedDraft('chat:a') || sharedDraft(`folder:${location.computerId}`)).toBe(false);
    expect(
      readDraftEntries([
        { key: chat, text: 'Typed on the phone', updatedAt: 5, later: 'dropped' },
        { key: scratch, text: 'Idea', scratch: place, updatedAt: 6 },
        { key: chat, updatedAt: 7, cleared: true, text: 'dropped' },
        { key: 'chat:a', text: 'Not a chat of a workspace', updatedAt: 8 },
        { key: chat, text: '', updatedAt: 9 },
        { key: chat, updatedAt: -1, cleared: true },
        null,
      ]),
    ).toEqual([
      saved(chat, 'Typed on the phone', 5),
      { ...saved(scratch, 'Idea', 6), scratch: place },
      { key: chat, updatedAt: 7, cleared: true },
    ]);
    expect(readDraftEntries({})).toEqual([]);
    expect(knownAt(undefined, undefined)).toBe(-1);
    expect(knownAt({ updatedAt: 5 }, 9)).toBe(9);
    expect(nextStamp(-1, 100)).toBe(100);
    // A device whose clock is behind still writes after what it received.
    expect(nextStamp(500, 100)).toBe(501);
  });

  it('sends and reads the images of drafts, and tells none from no word of them', () => {
    const chat = draftKey.chat(crypto.randomUUID());
    const scratch = draftKey.scratch(crypto.randomUUID());
    const images = ['a.png', 'b.png'].map((name) => storedImage(image(name)));
    const through = (entry: Parameters<typeof sentDraft>[0]) =>
      readDraftEntries([JSON.parse(JSON.stringify(sentDraft(entry)))])[0];
    const told = [
      { ...saved(chat, 'Look', 5), images },
      { ...saved(chat, 'Look', 6), images: [] },
      { key: chat, updatedAt: 7, cleared: true as const, images: [] },
      { ...saved(scratch, '', 8), images, scratch: place },
      // From an app that knows of none.
      saved(chat, 'Look', 9),
      { key: chat, updatedAt: 10, cleared: true as const },
    ];
    for (const entry of told) {
      expect(through(entry)).toEqual(entry);
      expect('images' in through(entry)).toBe('images' in entry);
    }
    // One of images alone is cleared to such an app, which then reads it as it always did.
    expect(sentDraft(told[3])).toEqual({
      key: scratch,
      updatedAt: 8,
      cleared: true,
      images,
      scratch: place,
    });
    // An image that cannot be read takes neither the text nor the others with it.
    const odd = { ...told[0], images: [{ ...images[0], mediaType: 'image/later' }, images[1]] };
    expect(readDraftEntries([odd])).toEqual([{ ...told[0], images: [images[1]] }]);
  });

  it('puts the images two devices attached together, without those either removed', () => {
    const [a, b, c, d] = ['a', 'b', 'c', 'd'].map((name) => storedImage(image(name)));
    const merge = (both: StoredImage[] | undefined, theirs: StoredImage[], mine: StoredImage[]) => {
      const before = both?.map((image) => image.id);
      return mergeDraftImages(before, theirs, mine).map((image) => image.name);
    };
    expect(merge([], [a], [b])).toEqual(['a', 'b']);
    expect(merge([a], [a, c], [a, d])).toEqual(['a', 'c', 'd']);
    // Removed on one side, or sent there.
    expect(merge([a, b], [b], [a, b])).toEqual(['b']);
    expect(merge([a, b], [a, b], [a])).toEqual(['a']);
    expect(merge([a, b], [], [a, b, c])).toEqual(['c']);
    expect(merge([a, b], [a, c], [b, d])).toEqual(['c', 'd']);
    // Where this device no longer knows what both had, none is lost.
    expect(merge(undefined, [a], [b])).toEqual(['a', 'b']);
    expect(merge(undefined, [a, b], [b, c])).toEqual(['a', 'b', 'c']);
  });

  it('puts together what two devices made of a draft before either saw the other’s', () => {
    // What only one of them changed stands.
    expect(mergeDrafts('Before', 'Theirs', 'Before')).toBe('Theirs');
    expect(mergeDrafts('Before', 'Before', 'Mine')).toBe('Mine');
    expect(mergeDrafts('Before', '', 'Before')).toBe('');
    expect(mergeDrafts('Before', 'Same', 'Same')).toBe('Same');
    // Of two changes both stay, theirs first, unless one holds the other.
    expect(mergeDrafts('', 'On the phone', 'Typed here')).toBe('On the phone\n\nTyped here');
    expect(mergeDrafts('Before', 'Theirs\n', '\n Mine ')).toBe('Theirs\n\nMine ');
    expect(mergeDrafts('Fix', 'Fix the login bug', 'Fix the login')).toBe('Fix the login bug');
    expect(mergeDrafts('Fix', 'Fix the login', 'Fix the login bug ')).toBe('Fix the login bug ');
    // A draft cleared by one gives way to what the other wrote.
    expect(mergeDrafts('Before', '', 'Before and after')).toBe('Before and after');
    expect(mergeDrafts('Before', 'Before and after', '')).toBe('Before and after');
    // So they do where this device no longer knows what both had.
    expect(mergeDrafts(undefined, 'Theirs', 'Mine')).toBe('Theirs\n\nMine');
    expect(mergeDrafts(undefined, 'Theirs', '')).toBe('Theirs');
    expect(mergeDrafts(undefined, 'Same', 'Same')).toBe('Same');
    // A text put ahead of what both had stays ahead of what the other made of that.
    expect(mergeDrafts('Before', 'Queued\n\nBefore', 'Before and after ')).toBe(
      'Queued\n\nBefore and after ',
    );
    expect(mergeDrafts('Before', 'Before and after', 'Queued\n\nBefore')).toBe(
      'Queued\n\nBefore and after',
    );
    expect(mergeDrafts('Before', 'One\n\nBefore', 'Two\n\nBefore')).toBe('One\n\nTwo\n\nBefore');
    // What the other sent does not come back with it.
    expect(mergeDrafts('Before', 'Queued\n\nBefore', '')).toBe('Queued');
    expect(mergeDrafts('Before', '', 'Queued\n\nBefore')).toBe('Queued');
  });

  it('compares drafts by content and image identity', () => {
    const [one, two, three] = ['1', '2', '3'].map((n) => image(`${n}.png`));
    const value = draft('Text', { images: [one, two], mentions: [file], mentionScope: 'scope' });
    expect(sameDraft(value, { ...value, images: [...value.images] })).toBe(true);
    expect(sameDraft(value, { ...value, text: 'changed' })).toBe(false);
    expect(sameDraft(value, { ...value, images: [one, three] })).toBe(false);
    expect(sameDraft(value, { ...value, mentions: [app] })).toBe(false);
    expect(sameDraft(value, { ...value, mentionScope: 'elsewhere' })).toBe(false);
    const plain = draft('Text', { mentionScope: 'scope' });
    expect(sameDraft(plain, { ...plain, mentionScope: '' })).toBe(true);
  });
});
