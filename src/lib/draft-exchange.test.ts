import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { relayDrafts, sentDraftSchema } from '../../relay/drafts';
import { createDraftExchange, RefusedImage } from './draft-exchange';
import {
  knownAt,
  nextStamp,
  readClearedDrafts,
  readSavedDrafts,
  savedDraftsFile,
  type DraftEntry,
} from './drafts';
import type { StoredImage } from './images';

let directory = '';
beforeEach(() => {
  directory = mkdtempSync(join(tmpdir(), 'agent-studio-exchange-'));
  vi.useFakeTimers({ now: Date.parse('2026-12-10T12:00:00Z') });
});
afterEach(() => {
  vi.useRealTimers();
  rmSync(directory, { recursive: true, force: true });
});

const key = `chat:${crypto.randomUUID()}`;
const copy = <T>(value: T): T => JSON.parse(JSON.stringify(value));
type Relay = ReturnType<typeof relayDrafts>;
const day = 24 * 60 * 60_000;
const hashOf = (name: string) =>
  Array.from({ length: 64 }, (_, at) => (name.charCodeAt(at % name.length) % 16).toString(16)).join(
    '',
  );
const picture = (name: string): StoredImage => ({
  id: crypto.randomUUID(),
  name,
  mediaType: 'image/png',
  hash: hashOf(name),
  bytes: 8,
});
const namesOf = (images?: unknown[]) => (images as StoredImage[] | undefined)?.map((i) => i.name);

/**
 * The relay's image store, by the time each image came or stopped being named, with its drafts,
 * which hold on to those they name: it lets go of another a day later, as relay/images.ts does.
 */
function imageStore(directory: string) {
  const held = new Map<string, number>();
  const drafts = relayDrafts(directory, Date.now, (hashes) => {
    for (const hash of hashes) if (held.has(hash)) held.set(hash, Date.now());
  });
  return {
    held,
    drafts,
    sweep() {
      const named = new Set(drafts.entries().flatMap((e) => e.images?.map((i) => i.hash) ?? []));
      for (const [hash, at] of held)
        if (!named.has(hash) && Date.now() - at > day) held.delete(hash);
    },
  };
}

/** A device as the page is one: its drafts, what it saves of them, and their exchange. */
function device(relay: () => Relay, skew = 0, pictures?: Map<string, number>) {
  type Held = { text: string; images: StoredImage[]; updatedAt: number };
  const drafts = new Map<string, Held>();
  const cleared = new Map<string, number>();
  let exchange = connect();
  // The store as its last answer named it, which a poll of the relay brings up to date.
  let named: (ReturnType<Relay['state']> & { images?: boolean }) | undefined;
  const it = {
    online: true,
    /** The relay takes what it is sent, and its answer never arrives. */
    losesAnswers: false,
    /** Runs while a write is on its way. */
    meanwhile: async () => {},
    /** Runs while an image is on its way, which fails where this does. */
    uploading: async () => {},
    /** Runs as the relay took one, before this device hears of it. */
    arrived: () => {},
    /** Runs while the relay is asked which images it lacks. */
    lacking: async () => {},
    /** The images it sent, by name, whether they arrived or not. */
    uploads: [] as string[],
    text: (k = key) => drafts.get(k)?.text ?? '',
    images: (k = key) => namesOf(drafts.get(k)?.images) ?? [],
    stamp: (k = key) => drafts.get(k)?.updatedAt,
    write(text: string, k = key) {
      put(k, text, drafts.get(k)?.images ?? []);
    },
    attach(name: string, k = key) {
      put(k, it.text(k), [...(drafts.get(k)?.images ?? []), picture(name)]);
    },
    remove(name: string, k = key) {
      put(k, it.text(k), drafts.get(k)?.images.filter((image) => image.name !== name) ?? []);
    },
    /** Its message goes out, or it is discarded. */
    send(k = key) {
      put(k, '', []);
    },
    run(polled = true) {
      if (polled) named = { ...relay().state(), images: !!pictures };
      return exchange.run();
    },
    /** Runs until the images on their way arrived, and the drafts that name them too. */
    async settle() {
      for (let round = 0; round < 4; round++) {
        await it.run();
        await vi.advanceTimersByTimeAsync(0);
      }
    },
    /** The app closes and opens again with what it saved. */
    restart() {
      const agreed = (k: string) => exchange.agreed(k);
      const file = copy(
        savedDraftsFile(
          [...drafts].map(([k, { images, ...d }]) => ({
            key: k,
            ...d,
            ...(images.length ? { images } : {}),
            shared: agreed(k)?.updatedAt,
            sharedImages: agreed(k)?.images?.length ? agreed(k)!.images : undefined,
          })),
          [...cleared].map(([k, updatedAt]) => ({
            key: k,
            updatedAt,
            shared: agreed(k)?.updatedAt,
          })),
        ),
      );
      exchange.reset();
      drafts.clear();
      cleared.clear();
      exchange = connect();
      const saved = readSavedDrafts(file);
      const gone = readClearedDrafts(file);
      for (const [k, { text, images = [], updatedAt }] of saved)
        drafts.set(k, { text, images, updatedAt });
      for (const [k, { updatedAt }] of gone) cleared.set(k, updatedAt);
      exchange.restore(saved.values(), gone.values());
    },
  };
  function put(k: string, text: string, images: StoredImage[]) {
    const at = nextStamp(knownAt(drafts.get(k), cleared.get(k)), Date.now() + skew);
    if (text || images.length) drafts.set(k, { text, images, updatedAt: at });
    else if (drafts.delete(k)) cleared.set(k, at);
    exchange.change(k, at);
  }
  function connect() {
    return createDraftExchange({
      store: () => (it.online ? named : undefined),
      read: async (since) => {
        if (!it.online) throw new Error('Relay connection lost.');
        const answer = copy(relay().read(since));
        named = { ...named, id: answer.id, revision: answer.revision };
        return answer;
      },
      write: async (since, sent) => {
        await it.meanwhile();
        if (!it.online) throw new Error('Relay connection lost.');
        const body = copy(sent).map((draft) => sentDraftSchema.parse(draft));
        const answer = copy(relay().write(body, since));
        if (it.losesAnswers) throw new Error('Relay connection lost.');
        named = { ...named, id: answer.id, revision: answer.revision };
        return answer;
      },
      keys: () => [...drafts.keys(), ...cleared.keys()],
      entry: (k): DraftEntry | undefined => {
        const draft = drafts.get(k);
        // As the page gives it: made anew each time, and without images it has none of.
        if (draft?.images.length) return { key: k, ...copy(draft) };
        if (draft) return { key: k, text: draft.text, updatedAt: draft.updatedAt };
        const at = cleared.get(k);
        return at === undefined ? undefined : { key: k, updatedAt: at, cleared: true };
      },
      take: ({ key: k }, { text, images, updatedAt }) => {
        if (text || images.length) drafts.set(k, { text, images, updatedAt });
        else {
          drafts.delete(k);
          cleared.set(k, updatedAt);
        }
      },
      agreed: () => {},
      pictured: () => [...drafts].flatMap(([k, d]) => (d.images.length ? [k] : [])),
      restamp: (k, updatedAt) => drafts.set(k, { ...drafts.get(k)!, updatedAt }),
      lacking: async (hashes) => {
        await it.lacking();
        if (!it.online) throw new Error('Relay connection lost.');
        return hashes.filter((hash) => !pictures!.has(hash));
      },
      upload: async (image) => {
        it.uploads.push(image.name);
        await it.uploading();
        if (!it.online) throw new Error('Relay connection lost.');
        pictures!.set(image.hash, Date.now());
        it.arrived();
      },
    });
  }
  return it;
}

describe('drafts between devices', () => {
  it('show on the others, which go on with them, and are cleared everywhere once sent', async () => {
    const relay = relayDrafts(directory, Date.now);
    const desktop = device(() => relay);
    const phone = device(() => relay);
    desktop.write('Build the importer');
    await desktop.run();
    await phone.run();
    expect(phone.text()).toBe('Build the importer');
    // The phone's clock is an hour behind: what it writes still follows what it had seen.
    const behind = device(() => relay, -3_600_000);
    await behind.run();
    behind.write('Build the importer and its tests');
    await behind.run();
    await desktop.run();
    expect(desktop.text()).toBe('Build the importer and its tests');
    desktop.write('');
    await desktop.run();
    for (const other of [phone, behind]) {
      await other.run();
      expect(other.text()).toBe('');
    }
    // One whose app was closed meanwhile does not bring it back.
    const revision = relay.state().revision;
    phone.restart();
    await phone.run();
    expect(phone.text()).toBe('');
    expect(relay.state().revision).toBe(revision);
  });

  it('keep both texts when two write before either hears of the other', async () => {
    const relay = relayDrafts(directory, Date.now);
    const desktop = device(() => relay);
    const phone = device(() => relay);
    desktop.write('Typed at the desk');
    phone.write('Typed on the phone');
    await phone.run();
    await desktop.run();
    expect(desktop.text()).toBe('Typed on the phone\n\nTyped at the desk');
    await desktop.run();
    await phone.run();
    expect(phone.text()).toBe(desktop.text());

    // So they do when the relay hears of one while the other's is on its way.
    phone.write('From the phone');
    await phone.run();
    await desktop.run();
    desktop.write('From the phone, at the desk');
    desktop.meanwhile = async () => {
      desktop.meanwhile = async () => {};
      phone.write('From the phone, on the move');
      await phone.run();
    };
    await desktop.run();
    expect(desktop.text()).toBe('From the phone, on the move\n\nFrom the phone, at the desk');
    await desktop.run();
    await phone.run();
    expect(phone.text()).toBe(desktop.text());
  });

  it('follow what a device went on writing when an answer is lost, or its app closes', async () => {
    const relay = relayDrafts(directory, Date.now);
    const desktop = device(() => relay);
    const phone = device(() => relay);
    phone.losesAnswers = true;
    phone.write('Fix the login bug');
    await phone.run();
    phone.losesAnswers = false;
    // The relay took it. What replaces it here is no other device's text.
    phone.write('Fix the sign-in page');
    await phone.run();
    expect(phone.text()).toBe('Fix the sign-in page');
    await phone.run();
    await desktop.run();
    expect(desktop.text()).toBe('Fix the sign-in page');

    // Edited offline and closed: the older text the relay holds does not join it.
    phone.online = false;
    phone.write('Rework the sign-in page');
    phone.restart();
    phone.online = true;
    await phone.run();
    expect(phone.text()).toBe('Rework the sign-in page');
    await desktop.run();
    expect(desktop.text()).toBe('Rework the sign-in page');

    // Sent offline and closed: the text it sent does not come back.
    phone.online = false;
    phone.write('');
    phone.restart();
    phone.online = true;
    await phone.run();
    await desktop.run();
    expect([phone.text(), desktop.text()]).toEqual(['', '']);

    // Sent offline while another device wrote on: that text stays.
    phone.write('One');
    await phone.run();
    await desktop.run();
    phone.online = false;
    phone.write('');
    desktop.write('One and two');
    await desktop.run();
    phone.restart();
    phone.online = true;
    await phone.run();
    expect(phone.text()).toBe('One and two');
  });

  it('compare everything with a store that was replaced, or put back on a backup', async () => {
    let relay = relayDrafts(directory, Date.now);
    const desktop = device(() => relay);
    const phone = device(() => relay);
    desktop.write('Kept on the desktop');
    await desktop.run();
    await phone.run();
    relay = relayDrafts(mkdtempSync(join(directory, 'other-')), Date.now);
    await phone.run();
    expect(relay.read(0).drafts).toEqual([
      expect.objectContaining({ key, text: 'Kept on the desktop' }),
    ]);
    const revision = relay.state().revision;
    await desktop.run();
    expect(relay.state().revision).toBe(revision);

    // The backup is of before the last change, which the device that made it sends again.
    const backup = mkdtempSync(join(directory, 'backup-'));
    const before = relayDrafts(backup, Date.now);
    before.write([{ key, text: 'An hour ago', updatedAt: 1 }], 0);
    desktop.write('Kept on the desktop, and more');
    await desktop.run();
    await phone.run();
    const { id } = relay.state();
    const put = { ...before, state: () => ({ ...before.state(), id }) };
    relay = {
      ...put,
      read: (since) => ({ ...before.read(since), id }),
      write: (sent, since) => ({ ...before.write(sent, since), id }),
    };
    await desktop.run();
    await phone.run();
    expect(desktop.text()).toBe('Kept on the desktop, and more');
    expect(phone.text()).toBe('Kept on the desktop, and more');
    expect(before.read(0).drafts).toEqual([
      expect.objectContaining({ text: 'Kept on the desktop, and more' }),
    ]);
  });

  it('name an image to the others once the relay holds it, their text waiting for none', async () => {
    const { drafts: relay, held } = imageStore(directory);
    const desktop = device(() => relay, 0, held);
    const phone = device(() => relay, 0, held);
    let arrive = () => {};
    phone.uploading = () => new Promise<void>((done) => (arrive = done));
    phone.write('What is in this photo?');
    phone.attach('photo');
    await phone.settle();
    await desktop.settle();
    expect([desktop.text(), desktop.images()]).toEqual(['What is in this photo?', []]);
    // So does one written as its page is left, which may have no time for more than that.
    phone.write('What is in this photo of mine?');
    phone.attach('another');
    phone.lacking = () => new Promise(() => {});
    void phone.run();
    await vi.advanceTimersByTimeAsync(0);
    expect(relay.read(0).drafts[0].text).toBe('What is in this photo of mine?');
    phone.remove('another');
    phone.restart();
    phone.lacking = async () => {};
    await phone.settle();
    phone.write('What is in this photo?');
    await phone.settle();
    await desktop.settle();
    // Edited on the desktop meanwhile, which takes nothing from the phone.
    desktop.write('What is in this photo? In one line.');
    await desktop.settle();
    await phone.settle();
    expect(phone.text()).toBe('What is in this photo? In one line.');
    expect(phone.images()).toEqual(['photo']);
    arrive();
    await phone.settle();
    await desktop.settle();
    expect(desktop.images()).toEqual(['photo']);
    expect(desktop.text()).toBe('What is in this photo? In one line.');
    // It went once, however often the draft did, and one removed before its turn does not go.
    phone.uploads.length = 0;
    phone.write('And who took it?');
    await phone.settle();
    expect(phone.uploads).toEqual([]);
    phone.attach('slow');
    phone.attach('wrong one');
    await phone.settle();
    phone.remove('wrong one');
    phone.uploading = async () => {};
    arrive();
    await phone.settle();
    expect(phone.uploads).toEqual(['slow']);

    // Sent from the desktop, it leaves the phone with its text, also where its app was closed.
    phone.restart();
    await desktop.settle();
    desktop.send();
    await desktop.settle();
    await phone.settle();
    expect([phone.text(), phone.images()]).toEqual(['', []]);
    expect(relay.read(0).drafts).toEqual([
      { key, updatedAt: expect.any(Number), cleared: true, images: [] },
    ]);
  });

  it('of an image alone show on the others, and one removed or added on either side follows', async () => {
    const { drafts: relay, held } = imageStore(directory);
    const desktop = device(() => relay, 0, held);
    const phone = device(() => relay, 0, held);
    desktop.attach('one');
    await desktop.settle();
    await phone.settle();
    expect([phone.text(), phone.images()]).toEqual(['', ['one']]);
    // To an app from before images in drafts it is a cleared draft.
    expect(relay.read(0).drafts).toEqual([
      expect.objectContaining({
        cleared: true,
        images: [expect.objectContaining({ name: 'one' })],
      }),
    ]);
    phone.attach('two');
    await phone.settle();
    await desktop.settle();
    expect(desktop.images()).toEqual(['one', 'two']);
    expect(desktop.uploads).toEqual(['one']);
    // Two devices at once: what each attached stays, what either removed goes.
    desktop.remove('one');
    desktop.attach('three');
    phone.attach('four');
    phone.write('All of these');
    await phone.settle();
    await desktop.settle();
    await phone.settle();
    for (const own of [desktop, phone]) {
      expect(own.images()).toEqual(['two', 'four', 'three']);
      expect(own.text()).toBe('All of these');
    }
    // Sent on one while the other adds to it: what was sent goes, and the rest stays.
    desktop.send();
    phone.attach('five');
    await desktop.settle();
    await phone.settle();
    await desktop.settle();
    for (const own of [desktop, phone]) expect([own.text(), own.images()]).toEqual(['', ['five']]);
  });

  it('take back an image they named without hearing that the relay took it as the one it is', async () => {
    const { drafts: relay, held } = imageStore(directory);
    const desktop = device(() => relay, 0, held);
    const phone = device(() => relay, 0, held);
    let arrive = () => {};
    phone.uploading = () => new Promise<void>((done) => (arrive = done));
    phone.write('Look');
    phone.attach('photo');
    await phone.settle();
    // The answer to the draft that names it is lost, and the app closes before it looks again.
    phone.losesAnswers = true;
    arrive();
    await vi.advanceTimersByTimeAsync(0);
    expect(namesOf(relay.read(0).drafts[0].images)).toEqual(['photo']);
    phone.restart();
    phone.losesAnswers = false;
    await desktop.settle();
    desktop.write('Look, seen');
    await desktop.settle();
    await phone.settle();
    for (const own of [desktop, phone]) {
      expect(own.images()).toEqual(['photo']);
      expect(own.text()).toBe('Look, seen');
    }
  });

  it('keep their images where an app or a relay knows of none in drafts', async () => {
    const { drafts: relay, held } = imageStore(directory);
    const desktop = device(() => relay, 0, held);
    const phone = device(() => relay, 0, held);
    phone.write('Look');
    phone.attach('photo');
    await phone.settle();
    await desktop.settle();
    // An earlier app writes on, and then empties it, with no word of its image.
    const edit = async (draft: object) => {
      const [{ updatedAt }] = relay.read(0).drafts;
      relay.write([{ key, updatedAt: updatedAt + 1, base: updatedAt, ...draft }], 0);
      for (const own of [phone, desktop, phone, desktop]) await own.settle();
    };
    await edit({ text: 'Look at this' });
    for (const own of [desktop, phone])
      expect([own.text(), own.images()]).toEqual(['Look at this', ['photo']]);
    expect(namesOf(relay.read(0).drafts[0].images)).toEqual(['photo']);
    await edit({ cleared: true });
    for (const own of [desktop, phone]) expect([own.text(), own.images()]).toEqual(['', ['photo']]);
    // One removed here as it writes goes, though the version it wrote said nothing of it.
    const [{ updatedAt }] = relay.read(0).drafts;
    desktop.remove('photo');
    relay.write([{ key, text: 'Never mind', updatedAt: updatedAt + 1, base: updatedAt }], 0);
    for (const own of [desktop, phone, desktop, phone]) await own.settle();
    for (const own of [desktop, phone])
      expect([own.text(), own.images()]).toEqual(['Never mind', []]);

    // A relay from before them is told of none, and they stay on their device.
    const before = relayDrafts(mkdtempSync(join(directory, 'before-')), Date.now);
    const [old, other] = [device(() => before), device(() => before)];
    old.write('Stays here');
    old.attach('photo');
    await old.settle();
    await other.settle();
    expect([other.text(), other.images()]).toEqual(['Stays here', []]);
    expect(JSON.stringify(before.read(0))).not.toContain('images');
    other.write('');
    await other.settle();
    await old.settle();
    expect([old.text(), old.images()]).toEqual(['', ['photo']]);
    expect(old.uploads).toEqual([]);
  });

  it('keep their images on the relay when an app that knows of none writes, for a device that never saw them', async () => {
    const { drafts: relay, held } = imageStore(directory);
    const phone = device(() => relay, 0, held);
    phone.write('Look');
    phone.attach('photo');
    await phone.settle();
    // An earlier app writes on while no device that saw the image is there.
    let [{ updatedAt }] = relay.read(0).drafts;
    relay.write([{ key, text: 'Look at this', updatedAt: updatedAt + 1, base: updatedAt }], 0);
    expect(namesOf(relay.read(0).drafts[0].images)).toEqual(['photo']);
    // A device that never saw it shows it, and so does the draft that app empties.
    const fresh = device(() => relay, 0, held);
    await fresh.settle();
    expect([fresh.text(), fresh.images()]).toEqual(['Look at this', ['photo']]);
    ({ updatedAt } = relay.read(0).drafts[0]);
    relay.write([{ key, cleared: true, updatedAt: updatedAt + 1, base: updatedAt }], 0);
    expect(relay.read(0).drafts[0]).toMatchObject({
      cleared: true,
      images: [expect.objectContaining({ name: 'photo' })],
    });
    // Only a list says which stay, an empty one none.
    ({ updatedAt } = relay.read(0).drafts[0]);
    relay.write([{ key, cleared: true, images: [], updatedAt: updatedAt + 1, base: updatedAt }], 0);
    expect(relay.read(0).drafts[0].images ?? []).toEqual([]);
  });

  it('try an image that fails again ever later, one the relay refuses not at all', async () => {
    const { drafts: relay, held } = imageStore(directory);
    const desktop = device(() => relay, 0, held);
    const phone = device(() => relay, 0, held);
    phone.uploading = async () => {
      throw new Error('Relay connection lost.');
    };
    phone.write('Look');
    phone.attach('photo');
    await phone.settle();
    const after: number[] = [];
    const started = Date.now();
    for (let step = 0; step < 3600; step++) {
      const before = phone.uploads.length;
      await vi.advanceTimersByTimeAsync(1000);
      // Writing on does not bring it forward.
      if (step % 50 === 0) phone.write(`Look ${step}`);
      if (phone.uploads.length > before) after.push(Math.round((Date.now() - started) / 1000));
    }
    expect(after.slice(0, 6)).toEqual([10, 30, 70, 150, 310, 630]);
    const gaps = after.map((at, index) => at - (after[index - 1] ?? 0));
    expect(Math.max(...gaps)).toBeLessThanOrEqual(600);
    phone.uploading = async () => {};
    await vi.advanceTimersByTimeAsync(601_000);
    await desktop.settle();
    expect(desktop.images()).toEqual(['photo']);

    // Two that fail are each tried in their own time.
    const tries: string[] = [];
    const from = Date.now();
    phone.uploading = async () => {
      tries.push(`${phone.uploads.at(-1)} ${Math.round((Date.now() - from) / 1000)}`);
      throw new Error('Relay connection lost.');
    };
    phone.attach('third');
    await vi.advanceTimersByTimeAsync(305_000);
    phone.attach('fourth');
    await vi.advanceTimersByTimeAsync(60_000);
    expect(tries).toEqual([
      ...[1, 11, 31, 71, 151].map((at) => `third ${at}`),
      ...['fourth 306', 'third 311', 'fourth 316', 'fourth 336'],
    ]);
    phone.remove('third');
    phone.remove('fourth');

    phone.uploading = async () => {
      throw new RefusedImage('Too large.');
    };
    phone.attach('huge');
    await phone.settle();
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(phone.uploads.filter((name) => name === 'huge')).toHaveLength(1);
    // It stays where it was attached.
    expect(phone.images()).toEqual(['photo', 'huge']);
    await desktop.settle();
    expect(desktop.images()).toEqual(['photo']);
  });

  it('have the relay hold an image again before they name it long after, or to a new one', async () => {
    const store = imageStore(directory);
    const desktop = device(() => store.drafts, 0, store.held);
    const phone = device(() => store.drafts, 0, store.held);
    // The phone sleeps between the image's arrival and the draft that names it.
    let arrive = () => {};
    phone.uploading = () => new Promise<void>((done) => (arrive = done));
    phone.write('Look');
    phone.attach('photo');
    await phone.settle();
    phone.uploading = async () => {};
    phone.arrived = () => (phone.online = false);
    arrive();
    await vi.advanceTimersByTimeAsync(2 * day);
    expect(store.held.size).toBe(1);
    store.sweep();
    expect(store.held.size).toBe(0);
    phone.arrived = () => {};
    phone.online = true;
    await phone.settle();
    await desktop.settle();
    expect(desktop.images()).toEqual(['photo']);
    expect(store.held.size).toBe(1);
    // While a draft names it, it stays there, and for a day after it was sent.
    await vi.advanceTimersByTimeAsync(5 * day);
    store.sweep();
    expect(store.held.size).toBe(1);
    phone.send();
    await phone.settle();
    store.sweep();
    expect(store.held.size).toBe(1);
    await vi.advanceTimersByTimeAsync(day + 1000);
    store.sweep();
    expect(store.held.size).toBe(0);

    // The app closed once the image was there, before its draft named it.
    phone.write('And this');
    await phone.settle();
    phone.attach('second');
    phone.arrived = () => {
      phone.arrived = () => {};
      phone.restart();
    };
    await phone.run();
    await vi.advanceTimersByTimeAsync(0);
    expect([store.held.size, namesOf(store.drafts.read(0).drafts[0].images)]).toEqual([1, []]);
    await phone.settle();
    expect(phone.uploads).toEqual(['photo', 'photo', 'second']);
    await desktop.settle();
    expect(desktop.images()).toEqual(['second']);
    // A relay that lost its images gets them again from a device that has them.
    store.held.clear();
    phone.restart();
    await phone.settle();
    expect(store.held.size).toBe(1);
    expect([phone.images(), desktop.images()]).toEqual([['second'], ['second']]);
  });

  it('are asked of the relay only when its store moved, and sent a second after a change', async () => {
    const relay = relayDrafts(directory, Date.now);
    const calls: string[] = [];
    const drafts = new Map<string, string>();
    let at = 0;
    let fails = false;
    const exchange = createDraftExchange({
      store: relay.state,
      read: async (since) => {
        calls.push(`read ${since}`);
        if (fails) throw new Error('Relay connection lost.');
        return copy(relay.read(since));
      },
      write: async (since, sent) => {
        calls.push(`write ${sent.map((d) => ('text' in d ? d.text : 'cleared')).join()}`);
        if (fails) throw new Error('Relay connection lost.');
        return copy(relay.write(sent, since));
      },
      keys: () => drafts.keys(),
      entry: (k) => ({ key: k, text: drafts.get(k)!, updatedAt: at }),
      take: () => {},
      agreed: () => {},
      pictured: () => [],
      restamp: () => {},
      lacking: async () => [],
      upload: async () => {},
    });
    const write = (text: string) => {
      drafts.set(key, text);
      exchange.change(key, (at = nextStamp(at)));
    };
    await exchange.run();
    await exchange.run();
    expect(calls.splice(0)).toEqual(['read 0']);
    write('a');
    await vi.advanceTimersByTimeAsync(600);
    write('ab');
    await vi.advanceTimersByTimeAsync(399);
    expect(calls).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls.splice(0)).toEqual(['write ab']);
    // Its own write is nothing to read.
    await exchange.run();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
    // One that fails is tried again in ten seconds, reading first what the store took after all.
    fails = true;
    write('abc');
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls.splice(0)).toEqual(['write abc']);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(calls.splice(0)).toEqual(['read 0']);
    fails = false;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(calls.splice(0)).toEqual(['read 0', 'write abc']);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
    // Drafts of other kinds stay on the device.
    exchange.change('folder:desktop/a', 5);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
    // Another workspace's drafts start over.
    write('abcd');
    exchange.reset();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(calls).toEqual([]);
  });

  it('end up the same on every device without losing a word or an image, whatever happens on the way', async () => {
    for (let seed = 1; seed <= 12; seed++) {
      let state = seed * 2_654_435_761;
      const random = (below: number) => {
        state = (Math.imul(state ^ (state >>> 15), 2_246_822_519) + 0x6d2b79f5) >>> 0;
        return (state >>> 7) % below;
      };
      const store = imageStore(mkdtempSync(join(directory, 'run-')));
      const { drafts: relay, held: pictures, sweep } = store;
      const devices = [0, -90_000, 45_000].map((skew) => device(() => relay, skew, pictures));
      const written: string[] = [];
      const attached: string[] = [];
      // Words and images a reader took out of a draft they saw, or sent.
      const gone = new Set<string>();
      const words = (text: string) => text.split(/\s+/).filter(Boolean);
      const act = (own: (typeof devices)[number]) => {
        const text = own.text();
        // None is part of another, as w1 is of w10, which a merge takes for the same text.
        const word = `w${String(written.length).padStart(3, '0')}`;
        const kind = random(14);
        if (kind === 0) {
          for (const w of [...words(text), ...own.images()]) gone.add(w);
          own.send();
          return;
        }
        if (kind > 11) {
          attached.push(`image-${attached.length}`);
          own.attach(attached.at(-1)!);
          return;
        }
        if (kind > 9) {
          const images = own.images();
          if (!images.length) return;
          const image = images[random(images.length)];
          gone.add(image);
          own.remove(image);
          return;
        }
        written.push(word);
        if (kind === 1 && text) {
          // A word replaced, as an edit in the middle does.
          const old = words(text)[random(words(text).length)];
          gone.add(old);
          own.write(text.replace(new RegExp(`\\b${old}\\b`), word));
        } else if (kind === 2) own.write(`${word}\n\n${text}`.trim());
        else own.write(text ? `${text} ${word}` : word);
      };
      for (const own of devices)
        own.uploading = async () => {
          const kind = random(6);
          if (kind === 0) throw new Error('Relay connection lost.');
          if (kind < 4) await new Promise((done) => setTimeout(done, random(3000)));
        };
      for (let step = 0; step < 90; step++) {
        // Now and then everyone sleeps, for hours or days.
        await vi.advanceTimersByTimeAsync(random(40) === 0 ? random(60) * 3_600_000 : random(700));
        sweep();
        const own = devices[random(devices.length)];
        const other = devices[random(devices.length)];
        const kind = random(12);
        if (kind < 5) act(own);
        else if (kind === 5) own.online = !own.online;
        else if (kind === 6) own.restart();
        else {
          own.losesAnswers = random(5) === 0;
          const during = random(3);
          own.meanwhile = async () => {
            own.meanwhile = async () => {};
            if (during === 1) act(own);
            else if (during === 2 && other !== own) {
              act(other);
              await other.run();
            }
          };
          await own.run(random(3) > 0);
          own.losesAnswers = false;
          own.meanwhile = async () => {};
        }
      }
      for (const own of devices) {
        own.online = true;
        own.uploading = async () => {};
      }
      for (let round = 0; round < 10; round++) {
        for (const own of devices) await own.run();
        // An image that failed waits for ten minutes at most.
        await vi.advanceTimersByTimeAsync(round < 5 ? 600_000 : 0);
        sweep();
      }
      const texts = devices.map((own) => own.text());
      const [held] = relay.read(0).drafts;
      const last = !held || held.cleared ? '' : held.text;
      expect(texts, `seed ${seed}`).toEqual([last, last, last]);
      const shown = devices.map((own) => own.images());
      const named = namesOf(held?.images) ?? [];
      expect(shown, `seed ${seed}`).toEqual([named, named, named]);
      // Every device can read what it shows.
      expect(held?.images?.filter((image) => !pictures.has(image.hash)) ?? []).toEqual([]);
      const left = new Set([...words(texts[0]), ...named]);
      const lost = [...written, ...attached].filter((item) => !gone.has(item) && !left.has(item));
      expect(lost, `seed ${seed}: ${texts[0]} ${named}`).toEqual([]);
      // Nothing is left to say: another exchange changes nothing.
      const { revision } = relay.state();
      for (const own of devices) await own.run();
      expect(relay.state().revision).toBe(revision);
    }
  });
});
